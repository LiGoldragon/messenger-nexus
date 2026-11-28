//! `communication-hearing 'ListenOnce.{ <Place> «<room alias>» }'` and
//! `communication-hearing 'ListenOn.{ <Place> «<room alias>» }'`.

use std::{path::Path, time::Duration};

use communication_commander::{Admitting, OneShot};
use matrix_sdk::{
    Client, Room,
    config::SyncSettings,
    event_handler::EventHandlerHandle,
    ruma::{
        OwnedRoomId, RoomAliasId,
        events::room::{encrypted::OriginalSyncRoomEncryptedEvent, message::OriginalSyncRoomMessageEvent},
    },
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{
    encryption_settings, log,
    saved::Saved,
    secret::SecretEntry,
    state::HearingDirectory,
    stop::Stop,
    translation::{Observed, Translator, Verdict},
};

/// How long a listener listens: one sync, or until it is interrupted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listening {
    Once,
    On,
}

/// Runs each event's input through the core operation, in this process, by the
/// commander crate's one-shot under the state lock; the Memory remembers what
/// was admitted, under the same lock.
pub struct Processor {
    translator: Translator,
    one_shot: OneShot,
}

impl Processor {
    pub fn new(translator: Translator, one_shot: OneShot) -> Self {
        Self {
            translator,
            one_shot,
        }
    }

    /// Logs the event id and the outcome, never a message body.
    pub fn process(&mut self, observed: &Observed) {
        let id = &observed.event_id.0;
        match self.translator.translate(observed) {
            Verdict::Skip(why) => log(format!("{id}: skipped, {why:?}")),
            Verdict::Admit(admitted) => {
                let admission = admitted.admitted.admission.clone();
                match self.one_shot.admit(admitted.admitted, admitted.input) {
                    Ok(Admitting::AlreadyAdmitted) => log(format!("{id}: skipped, already admitted")),
                    Ok(Admitting::Answered(answer)) => log(format!("{id}: {admission:?} -> {}", answer.text)),
                    Err(fault) => log(format!("{id}: {admission:?} -> fault: {fault}")),
                }
            }
        }
    }
}

pub async fn listen(state: &Path, alias: &str, listening: Listening) -> Result<(), Stop> {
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
    log(format!("listening as {own_user} on device {device} in {room_id}"));

    let (handlers, mut receiver) = Handlers::install(&client, &room_id);
    client.encryption().wait_for_e2ee_initialization_tasks().await;

    let mut processor = Processor::new(Translator::new(own_user, since), one_shot);
    let settled = if listening == Listening::Once {
        let settings = SyncSettings::default().timeout(Duration::ZERO);
        client
            .sync_once(settings)
            .await
            .map_err(|error| Stop::of_matrix("the sync", &error))?;
        if client.get_room(&room_id).is_none() {
            return Err(Stop::Failed(format!(
                "this account has not joined {room_id}: it joins no room by itself"
            )));
        }
        // The sync has run its handlers; removing them drops the last senders,
        // so the channel closes once what they sent is drained.
        handlers.remove(&client);
        while let Some(observed) = receiver.recv().await {
            processor.process(&observed);
        }
        Ok(())
    } else {
        sync_and_process(&client, &mut receiver, &mut processor).await
    };
    let _ = directory.harden();
    settled
}

/// The two event handlers that send what they hear in one room down a channel.
///
/// Each handler the client holds keeps a sender of that channel, so the channel
/// closes only when the handlers are removed: [`Handlers::remove`] removes them
/// and drops the sender kept here.
pub struct Handlers {
    handles: Vec<EventHandlerHandle>,
    sender: UnboundedSender<Observed>,
}

impl Handlers {
    pub fn install(client: &Client, room_id: &OwnedRoomId) -> (Self, UnboundedReceiver<Observed>) {
        let (sender, receiver) = unbounded_channel::<Observed>();
        let message = {
            let (sender, wanted) = (sender.clone(), room_id.clone());
            client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
                let (sender, wanted) = (sender.clone(), wanted.clone());
                async move {
                    if room.room_id() == wanted {
                        let _ = sender.send(Observed::from_message(&event));
                    }
                }
            })
        };
        let encrypted = {
            let (sender, wanted) = (sender.clone(), room_id.clone());
            client.add_event_handler(move |event: OriginalSyncRoomEncryptedEvent, room: Room| {
                let (sender, wanted) = (sender.clone(), wanted.clone());
                async move {
                    if room.room_id() == wanted {
                        let _ = sender.send(Observed::from_encrypted(&event));
                    }
                }
            })
        };
        let handlers = Self {
            handles: vec![message, encrypted],
            sender,
        };
        (handlers, receiver)
    }

    /// Removes the handlers from the client, and with them every sender.
    pub fn remove(self, client: &Client) {
        for handle in self.handles {
            client.remove_event_handler(handle);
        }
        drop(self.sender);
    }
}

/// The long sync, processed event by event, until interrupted or the sync ends.
async fn sync_and_process(
    client: &Client,
    receiver: &mut UnboundedReceiver<Observed>,
    processor: &mut Processor,
) -> Result<(), Stop> {
    let syncing = client.sync(SyncSettings::default());
    tokio::pin!(syncing);
    loop {
        tokio::select! {
            Some(observed) = receiver.recv() => processor.process(&observed),
            ended = &mut syncing => {
                return ended.map_err(|error| Stop::of_matrix("the sync", &error));
            }
            _ = tokio::signal::ctrl_c() => {
                log("interrupted");
                return Ok(());
            }
        }
    }
}
