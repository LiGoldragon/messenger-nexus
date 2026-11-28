//! `communication-hearing 'ListenOnce.{ <Place> «<room alias>» }'` and
//! `communication-hearing 'ListenOn.{ <Place> «<room alias>» }'`.
//!
//! Each sync is one `sync_once`. What its timeline brings for the room is
//! remembered as pending in the Memory as soon as it returns, and only then run
//! through the core operation, oldest first. An event leaves the pending events
//! once the operation accepted it, or refused it for a reason trying again
//! cannot change; any other refusal or fault keeps it, and it and everything
//! after it are tried again after the next sync, or on the next run.
//!
//! The sync token is saved by matrix-sdk before a sync returns, so nothing is
//! ever sent twice: an event not written down is gone. Hence SIGINT and SIGTERM
//! are answered at the boundary of a sync and of an event, never in the middle
//! of either, and what waits is in the Memory when the run ends.

use std::{
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use communication_commander::{Admitting, Answer, Fault, FileMemory, OneShot, StateLock};
use matrix_sdk::{
    Client, Room,
    config::SyncSettings,
    room::MessagesOptions,
    ruma::{
        OwnedRoomId, RoomAliasId, UInt,
        api::client::{filter::FilterDefinition, sync::sync_events::v3::Filter},
        events::room::encrypted::OriginalSyncRoomEncryptedEvent,
        serde::Raw,
    },
    sync::SyncResponse,
};
use messenger_core::{
    Configuration, EventId, FlowFailure, MatrixFailure, Refusal,
    memory::Admission,
    operations::Remembering,
    signal::Output,
};
use tokio::{
    signal::unix::{SignalKind, signal},
    sync::watch,
};

use crate::{
    encryption_settings, log,
    pending::{Entry, PENDING_LIFETIME, Pending, Reached, UNDECRYPTED_LIFETIME, UndecryptedSet},
    saved::Saved,
    secret::SecretEntry,
    state::HearingDirectory,
    stop::Stop,
    translation::{Observation, Observed, Skipped, Translator, Verdict},
};

/// The long poll of one sync.
const POLL: Duration = Duration::from_secs(10);
/// How long a stop waits for a sync already asked, whose events would be lost
/// were it cut off after the token was saved.
const GRACE: Duration = Duration::from_secs(20);
/// How soon a queue held by a passing refusal is tried again.
const RETRY_INTERVAL: Duration = Duration::from_secs(30);
/// The events a sync's room timeline may carry, above the homeserver's default
/// of ten, so a limited timeline is rarer.
const TIMELINE_LIMIT: u32 = 100;
/// The pages of fifty events a backfill reads at most before it marks a gap.
const BACKFILL_PAGES: usize = 4;
const BACKFILL_PAGE: u32 = 50;

/// How long a listener listens: one sync, or until it is interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    Once,
    On,
}

/// How one event ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Settled {
    /// Left out by the translation: nothing to try again.
    Skipped(Skipped),
    /// The operation accepted it; the Memory remembers it admitted.
    Accepted(Admission),
    /// Refused for a reason trying again cannot change: [`refusal_is_final`].
    Final,
    /// Refused or faulted for a reason that may pass: kept, and tried again.
    Transient,
}

/// Whether a refusal ends an event for good.
///
/// Final: `UnknownThread` (the thread is not in memory, and replying to it
/// again finds it no more), `UnsupportedContent`, `MatrixFailure.Unobserved`
/// (the notice may have been posted; a second try could post it twice) and
/// `FlowFailure.Unrecognised` (the client ended well with a reply that is no
/// Send reply: the words may be delivered, and each try would deliver them
/// again). Every other refusal may pass, and its event is kept:
/// `Unconfigured` and `Memory` until the Place is set right, every other
/// `MatrixFailure` and every `FlowFailure` until the homeserver or the Flow
/// Nexus answers. A `FlowFailure.Signalled` may have delivered: it is tried
/// again, so the living's words are delivered twice rather than never.
pub fn refusal_is_final(refusal: &Refusal) -> bool {
    match refusal {
        Refusal::UnknownThread(_) | Refusal::UnsupportedContent => true,
        Refusal::MatrixFailure(MatrixFailure::Unobserved) => true,
        Refusal::FlowFailure(FlowFailure::Unrecognised(_)) => true,
        Refusal::MatrixFailure(_) | Refusal::FlowFailure(_) | Refusal::Unconfigured | Refusal::Memory(_) => false,
    }
}

/// How the operation's answer settles an event. A fault that locked nothing
/// is tried again; a datom or an outcome that does not read never will.
pub fn settle_answer(answered: &Result<Answer, Fault>) -> Settled {
    match answered {
        Ok(answer) if !answer.refused => Settled::Accepted(Admission::Heard),
        Ok(answer) => match OneShot::read::<Output>(&answer.text) {
            Ok(Output::Refused(refusal)) if refusal_is_final(&refusal) => Settled::Final,
            _ => Settled::Transient,
        },
        Err(Fault::State(_) | Fault::Memory(_)) => Settled::Transient,
        Err(Fault::Datom(_) | Fault::Unanswerable(_)) => Settled::Final,
    }
}

/// An answer as it is logged: an accepted answer whole, a refusal by its
/// kind, without the text a Flow client or Matrix Commander gave back, which
/// may echo what was said.
pub fn told(answer: &Answer) -> String {
    match OneShot::read::<Output>(&answer.text) {
        Ok(Output::Refused(refusal)) => format!("Refused.{}", refusal_kind(&refusal)),
        _ if !answer.refused => answer.text.clone(),
        _ => "a refusal that does not read".to_owned(),
    }
}

/// A refusal's kind, and only what carries no words given back: a memory
/// fault and a start failure are this machine's own words.
pub fn refusal_kind(refusal: &Refusal) -> String {
    match refusal {
        Refusal::UnknownThread(thread) => format!("UnknownThread {}", thread.0),
        Refusal::Unconfigured => "Unconfigured".to_owned(),
        Refusal::UnsupportedContent => "UnsupportedContent".to_owned(),
        Refusal::Memory(reason) => format!("Memory: {}", reason.0),
        Refusal::MatrixFailure(failure) => format!(
            "MatrixFailure.{}",
            match failure {
                MatrixFailure::Unreachable => "Unreachable",
                MatrixFailure::Forbidden => "Forbidden",
                MatrixFailure::UnknownRoom => "UnknownRoom",
                MatrixFailure::Encryption => "Encryption",
                MatrixFailure::Unobserved => "Unobserved",
                MatrixFailure::Other(_) => "Other",
            }
        ),
        Refusal::FlowFailure(failure) => match failure {
            FlowFailure::Exited(status) => format!("FlowFailure.Exited {}", status.0),
            FlowFailure::Signalled => "FlowFailure.Signalled".to_owned(),
            FlowFailure::Unstarted(error) => format!("FlowFailure.Unstarted: {error}"),
            FlowFailure::Refused(_) => "FlowFailure.Refused".to_owned(),
            FlowFailure::Unrecognised(_) => "FlowFailure.Unrecognised".to_owned(),
        },
    }
}

/// Runs each event's input through the core operation, in this process, by the
/// commander crate's one-shot under the state lock; the Memory remembers what
/// was accepted, under the same lock.
pub struct Processor {
    translator: Translator,
    one_shot: OneShot,
}

impl Processor {
    pub fn new(translator: Translator, one_shot: OneShot) -> Self {
        Self { translator, one_shot }
    }

    pub fn translator(&self) -> &Translator {
        &self.translator
    }

    /// What the translation makes of an event, without running it.
    pub fn verdict(&self, observed: &Observed) -> Verdict {
        self.translator.translate(observed)
    }

    /// The events the Memory remembers admitted as heard or unread, read once
    /// under the lock; where the Memory does not read, none.
    pub fn admitted(&self) -> Vec<EventId> {
        match self.one_shot.hearing() {
            Ok(hearing) => hearing
                .admitted_vector
                .into_iter()
                .filter(|admitted| admitted.admission != Admission::Gap)
                .map(|admitted| admitted.event_id)
                .collect(),
            Err(fault) => {
                log(format!("what the Memory admitted was not read: {fault}"));
                Vec::new()
            }
        }
    }

    /// One event. Logs the event id and the outcome, never a message body.
    pub fn process(&mut self, observed: &Observed) -> Settled {
        let id = &observed.event_id.0;
        let admitted = match self.verdict(observed) {
            Verdict::Skip(why) => {
                log(format!("{id}: skipped, {why:?}"));
                return Settled::Skipped(why);
            }
            Verdict::Admit(admitted) => admitted,
        };
        let admission = admitted.admitted.admission.clone();
        // The Memory is asked whether it admitted the event already, and
        // remembers it once accepted, under the lock of the call that runs it.
        let answered = match self.one_shot.admit(admitted.admitted, admitted.input) {
            Ok(Admitting::AlreadyAdmitted) => {
                log(format!("{id}: skipped, already admitted"));
                return Settled::Skipped(Skipped::AlreadyAdmitted);
            }
            Ok(Admitting::Answered(answer)) => Ok(answer),
            Err(fault) => Err(fault),
        };
        let settled = match settle_answer(&answered) {
            Settled::Accepted(_) => Settled::Accepted(admission.clone()),
            other => other,
        };
        match (&answered, &settled) {
            (Ok(answer), Settled::Accepted(_)) => log(format!("{id}: {admission:?} -> {}", told(answer))),
            (Ok(answer), Settled::Final) => log(format!("{id}: {admission:?} -> {}, refused for good", told(answer))),
            (Ok(answer), _) => log(format!("{id}: {admission:?} -> {}, kept to try again", told(answer))),
            (Err(fault), Settled::Final) => log(format!("{id}: {admission:?} -> fault: {fault}, for good")),
            (Err(fault), _) => log(format!("{id}: {admission:?} -> fault: {fault}, kept to try again")),
        }
        settled
    }

    /// Runs the pending events, oldest first, until one is kept to try again,
    /// one waits to be fetched, or `stopping` says so: the order the living
    /// spoke in is the order heard. Each settled event leaves the pending events
    /// at once; an accepted Unread joins the undecrypted set, and any other
    /// settled event leaves it. Answers whether the queue was emptied.
    pub fn drain(&mut self, pending: &mut Pending, undecrypted: &mut UndecryptedSet, stopping: &dyn Fn() -> bool) -> bool {
        loop {
            if stopping() {
                return pending.is_empty();
            }
            let Some(first) = pending.entries().first() else { return true };
            let Some(observed) = first.observed.clone() else { return false };
            let settled = self.process(&observed);
            if settled == Settled::Transient {
                return false;
            }
            if let Some(entry) = pending.remove(&observed.event_id) {
                match (&settled, &entry.encrypted) {
                    (Settled::Accepted(Admission::Unread), Some(encrypted)) => {
                        undecrypted.insert(entry.event_id.clone(), entry.timestamp, encrypted);
                    }
                    (Settled::Accepted(Admission::Unread), None) => {}
                    _ => undecrypted.remove(&entry.event_id),
                }
            }
            if let Err(error) = pending.save().and_then(|()| undecrypted.save()) {
                log(format!("{}: the pending events were not remembered: {error}", observed.event_id.0));
            }
        }
    }
}

/// The configuration the core holds, read under the state lock and never written.
pub fn read_configuration(state: &Path) -> Result<Configuration, Stop> {
    let one_shot = OneShot::new(state);
    let _lock = StateLock::acquire(one_shot.state())
        .map_err(|error| Stop::failed(format!("locking the state: {error}")))?;
    FileMemory::new(one_shot.state().memory_path())
        .recall()
        .map(|state| state.configuration)
        .map_err(|refusal| Stop::failed(format!("reading the configuration: {refusal:?}")))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// A stop asked by SIGINT or SIGTERM, answered at the next boundary.
#[derive(Clone)]
pub struct Stopping(watch::Receiver<bool>);

impl Stopping {
    /// Listens for SIGINT and SIGTERM from now on, each listener made once.
    pub fn listen() -> Result<Self, Stop> {
        let mut interrupt = signal(SignalKind::interrupt()).map_err(Stop::failed)?;
        let mut terminate = signal(SignalKind::terminate()).map_err(Stop::failed)?;
        let (sender, receiver) = watch::channel(false);
        tokio::spawn(async move {
            loop {
                let name = tokio::select! {
                    _ = interrupt.recv() => "interrupted",
                    _ = terminate.recv() => "terminated",
                };
                log(format!("{name}: stopping at the next boundary"));
                let _ = sender.send(true);
            }
        });
        Ok(Self(receiver))
    }

    pub fn asked(&self) -> bool {
        *self.0.borrow()
    }

    async fn wait(&mut self) {
        while !*self.0.borrow_and_update() {
            if self.0.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }
}

/// One run's hearing: the pending events, the undecrypted ones and how far it
/// reached, around the processor.
struct Hearing<'client> {
    client: &'client Client,
    room_id: OwnedRoomId,
    processor: Processor,
    pending: Pending,
    undecrypted: UndecryptedSet,
    reached: Reached,
    held_until: Option<Instant>,
}

impl Hearing<'_> {
    fn room(&self) -> Option<Room> {
        self.client.get_room(&self.room_id)
    }

    fn save(&self) {
        if let Err(error) = self.pending.save().and_then(|()| self.undecrypted.save()) {
            log(format!("the pending events were not remembered: {error}"));
        }
    }

    /// Writes down what a sync brought for the room, then, where its timeline
    /// was limited, fills the gap from the homeserver's history.
    async fn take(&mut self, response: &SyncResponse) {
        let Some(update) = response.rooms.joined.get(&self.room_id) else { return };
        let entries: Vec<Entry> = update.timeline.events.iter().filter_map(Entry::from_timeline).collect();
        let newest = entries.iter().map(|entry| entry.timestamp).max();
        let earliest = entries.first().and_then(|entry| entry.observed.clone());
        self.admit(entries);
        if update.timeline.limited
            && let Some(previous) = &update.timeline.prev_batch
        {
            self.backfill(previous, earliest).await;
        }
        if let Some(newest) = newest
            && let Err(error) = self.reached.advance(newest)
        {
            log(format!("the reached time was not remembered: {error}"));
        }
    }

    /// Keeps the entries the translation admits, and writes them down.
    fn admit(&mut self, entries: Vec<Entry>) {
        for entry in entries {
            let Some(observed) = &entry.observed else { continue };
            match self.processor.verdict(observed) {
                Verdict::Admit(_) => self.pending.push(entry),
                Verdict::Skip(why) => log(format!("{}: skipped, {why:?}", observed.event_id.0)),
            }
        }
        self.save();
    }

    /// Reads the room's history back from `previous` until it meets an event
    /// already heard, waiting, or older than what was reached; where it meets
    /// none within its pages, the living is told messages may be missing.
    async fn backfill(&mut self, previous: &str, earliest: Option<Observed>) {
        let Some(room) = self.room() else { return };
        let mut from = previous.to_owned();
        let mut gathered = Vec::new();
        let mut oldest = earliest;
        let mut met = false;
        let admitted = self.processor.admitted();
        'pages: for _ in 0..BACKFILL_PAGES {
            let mut options = MessagesOptions::backward().from(from.as_str());
            options.limit = UInt::from(BACKFILL_PAGE);
            let messages = match room.messages(options).await {
                Ok(messages) => messages,
                Err(error) => {
                    log(format!("the backfill was not read: {error}"));
                    break;
                }
            };
            for event in &messages.chunk {
                let timestamp = event.raw().get_field::<u64>("origin_server_ts").ok().flatten().unwrap_or(0);
                let known = event.event_id().is_some_and(|id| {
                    let id = EventId(id.to_string());
                    admitted.contains(&id) || self.pending.contains(&id)
                });
                if known || timestamp < self.reached.timestamp() {
                    met = true;
                    break 'pages;
                }
                if let Some(entry) = Entry::from_timeline(event) {
                    oldest = entry.observed.clone().or(oldest);
                    gathered.push(entry);
                }
            }
            match messages.end {
                Some(end) if !messages.chunk.is_empty() => from = end,
                _ => {
                    met = true;
                    break;
                }
            }
        }
        log(format!("a limited sync, {} events read back, {}", gathered.len(), if met { "the gap is closed" } else { "the gap stays" }));
        self.admit(gathered);
        if !met && let Some(oldest) = oldest {
            let gap = Observed::gap(&oldest, self.processor.translator().living_user());
            if self.processor.process(&gap) == Settled::Transient {
                log(format!("{}: the gap was not announced", gap.event_id.0));
            }
        }
    }

    /// Fetches the pending events a restart left without what was observed,
    /// tries the undecrypted ones again with the keys held now, and lets go of
    /// what waited too long.
    async fn retry(&mut self) {
        let now = now();
        for expired in self.pending.expire(now, PENDING_LIFETIME) {
            log(format!("{}: given up after a week not accepted", expired.event_id.0));
        }
        for expired in self.undecrypted.expire(now, UNDECRYPTED_LIFETIME) {
            log(format!("{}: no key came in a day; stays unread", expired.0));
        }
        let Some(room) = self.room() else {
            self.save();
            return;
        };
        for event_id in self.pending.unobserved() {
            let Ok(id) = matrix_sdk::ruma::OwnedEventId::try_from(event_id.0.as_str()) else {
                self.pending.remove(&event_id);
                continue;
            };
            match room.event(&id, None).await {
                Ok(event) => match Entry::from_timeline(&event) {
                    Some(entry) => self.pending.push(entry),
                    None => {
                        log(format!("{}: fetched, and no message any more", event_id.0));
                        self.pending.remove(&event_id);
                    }
                },
                Err(error) => {
                    log(format!("{}: not fetched, kept: {error}", event_id.0));
                    break;
                }
            }
        }
        let mut decrypted = Vec::new();
        for held in self.undecrypted.events() {
            let Ok(raw) = Raw::<OriginalSyncRoomEncryptedEvent>::from_json_string(held.encrypted.clone()) else {
                continue;
            };
            if let Ok(event) = room.decrypt_event(&raw, None).await
                && let Some(observed) = Observed::from_timeline(&event)
                && observed.observation != Observation::Undecryptable
            {
                log(format!("{}: its key came; heard now", held.event_id.0));
                decrypted.push(Entry::observed(observed, None));
            }
        }
        for entry in decrypted {
            self.pending.push(entry);
        }
        self.save();
    }

    /// Runs the queue, unless a passing refusal holds it and its wait is not over.
    fn drain(&mut self, stopping: &Stopping) {
        if self.held_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let emptied = self.processor.drain(&mut self.pending, &mut self.undecrypted, &|| stopping.asked());
        self.held_until = (!emptied && !stopping.asked()).then(|| Instant::now() + RETRY_INTERVAL);
        if !self.pending.is_empty() {
            log(format!("{} events wait to be tried again", self.pending.entries().len()));
        }
    }
}

/// The sync settings: a longer room timeline, and the long poll unless once.
fn sync_settings(listening: Listening) -> SyncSettings {
    let mut filter = FilterDefinition::empty();
    filter.room.timeline.limit = Some(UInt::from(TIMELINE_LIMIT));
    SyncSettings::default()
        .filter(Filter::FilterDefinition(filter))
        .timeout(match listening {
            Listening::Once => Duration::ZERO,
            Listening::On => POLL,
        })
}

pub async fn listen(state: &Path, alias: &str, listening: Listening) -> Result<(), Stop> {
    let once = listening == Listening::Once;
    let mut stopping = Stopping::listen()?;
    let directory = HearingDirectory::new(state);
    directory.harden().map_err(|error| Stop::Usage(format!("no hearing directory at {}: {error}", directory.root().display())))?;
    let saved = Saved::load(&directory)
        .map_err(|error| Stop::Usage(format!("no session to restore ({error}): log in first")))?;
    let one_shot = OneShot::new(state);
    let since = one_shot
        .hearing()
        .map_err(|fault| Stop::failed(format!("recalling what is remembered of hearing: {fault}")))?
        .since_option
        .ok_or_else(|| Stop::Usage("no login time is remembered: log in first".to_owned()))?;
    let since = u64::try_from(since.0).unwrap_or(0);
    let alias = RoomAliasId::parse(alias).map_err(|error| Stop::Usage(format!("the room alias: {error}")))?;
    let configuration = read_configuration(state)?;
    let living_user = configuration
        .living_user_id_option
        .ok_or_else(|| Stop::Usage("no LivingUserId is configured, and only the living is heard: Configure.LivingUserId first".to_owned()))?
        .0;
    let passphrase = SecretEntry::new(saved.passphrase_entry.clone())
        .read()
        .map_err(Stop::failed)?;
    let client = Client::builder()
        .homeserver_url(&saved.homeserver)
        .sqlite_store(directory.store_path(), Some(passphrase.reveal()))
        .with_encryption_settings(encryption_settings())
        .build()
        .await
        .map_err(|error| Stop::failed(format!("building the client: {error}")))?;
    client
        .restore_session(saved.session)
        .await
        .map_err(|error| Stop::of_matrix("restoring the session", &error))?;
    let own_user = client
        .user_id()
        .ok_or_else(|| Stop::Failed("the restored session has no user".to_owned()))?
        .to_string();
    let device = client.device_id().map(ToString::to_string).unwrap_or_default();
    let room_id = client
        .resolve_room_alias(&alias)
        .await
        .map_err(|error| Stop::failed(format!("resolving the room alias: {error}")))?
        .room_id;
    // The room heard and the room posted in are one fact held twice: both
    // must stand, and agree.
    let configured = configuration.room_id_option.as_ref().ok_or_else(|| {
        Stop::Usage("no RoomId is configured, and the room heard must be the room posted in: Configure.RoomId first".to_owned())
    })?;
    if configured.0 != room_id.as_str() && configured.0 != alias.as_str() {
        return Err(Stop::Usage(format!(
            "the alias {alias} names {room_id}, and the configured RoomId is {}, neither: they must agree",
            configured.0
        )));
    }
    log(format!("listening as {own_user} on device {device} in {room_id}, hearing {living_user}"));
    client.encryption().wait_for_e2ee_initialization_tasks().await;

    let mut hearing = Hearing {
        client: &client,
        room_id: room_id.clone(),
        processor: Processor::new(Translator::new(own_user, living_user, since), one_shot),
        pending: Pending::recall(OneShot::new(state))
            .map_err(|fault| Stop::failed(format!("recalling the pending events: {fault}")))?,
        undecrypted: UndecryptedSet::recall(OneShot::new(state))
            .map_err(|fault| Stop::failed(format!("recalling the undecrypted events: {fault}")))?,
        reached: Reached::recall(OneShot::new(state), since)
            .map_err(|fault| Stop::failed(format!("recalling the reached time: {fault}")))?,
        held_until: None,
    };
    hearing.retry().await;
    hearing.drain(&stopping);

    let settings = sync_settings(listening);
    let mut first = true;
    let settled = loop {
        if stopping.asked() {
            break Ok(());
        }
        let syncing = client.sync_once(settings.clone());
        tokio::pin!(syncing);
        let synced = tokio::select! {
            synced = &mut syncing => synced,
            () = stopping.wait() => match tokio::time::timeout(GRACE, &mut syncing).await {
                Ok(synced) => synced,
                Err(_) => {
                    log("the sync did not return in time; stopped without it");
                    break Ok(());
                }
            },
        };
        let response = match synced {
            Ok(response) => response,
            Err(error) => break Err(Stop::of_matrix("the sync", &error)),
        };
        if first && client.get_room(&room_id).is_none() {
            break Err(Stop::Failed(format!("this account has not joined {room_id}: it joins no room by itself")));
        }
        first = false;
        hearing.take(&response).await;
        hearing.retry().await;
        hearing.drain(&stopping);
        if once {
            break Ok(());
        }
    };
    hearing.save();
    let _ = directory.harden();
    let waiting = hearing.pending.entries().len();
    match settled {
        // A run that ends with events waiting has not heard all it was given:
        // a timer that runs it once is told so by its status.
        Ok(()) if once && waiting > 0 => Err(Stop::Failed(format!(
            "{waiting} events wait to be tried again on the next run"
        ))),
        other => other,
    }
}
