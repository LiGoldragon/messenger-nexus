//! `communication-hearing listen <state> <room alias> [--once]`.

use std::{path::Path, time::Duration};

use communication_commander::OneShot;
use matrix_sdk::{
    Client, Room,
    config::SyncSettings,
    ruma::{
        OwnedRoomId, RoomAliasId,
        events::room::{encrypted::OriginalSyncRoomEncryptedEvent, message::OriginalSyncRoomMessageEvent},
    },
};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::{
    encryption_settings, log,
    saved::{Saved, read_since},
    secret::SecretEntry,
    seen::Seen,
    state::HearingDirectory,
    stop::Stop,
    translation::{Observed, Translator, Verdict},
};

/// Runs each event's input through the core operation, in this process, by the
/// commander crate's one-shot under the state lock, and remembers what was
/// admitted.
pub struct Processor {
    translator: Translator,
    seen: Seen,
    one_shot: OneShot,
}

impl Processor {
    pub fn new(translator: Translator, seen: Seen, one_shot: OneShot) -> Self {
        Self {
            translator,
            seen,
            one_shot,
        }
    }

    /// Logs the event id and the outcome, never a message body.
    pub fn process(&mut self, observed: &Observed) {
        let id = &observed.event_id.0;
        match self.translator.translate(observed, &self.seen) {
            Verdict::Skip(why) => log(format!("{id}: skipped, {why:?}")),
            Verdict::Admit(admitted) => match self.one_shot.ordinary_input(admitted.input) {
                Ok(answer) => {
                    log(format!("{id}: {:?} -> {}", admitted.key.admission, answer.text));
                    if !answer.refused
                        && let Err(error) = self.seen.record(&admitted.key)
                    {
                        log(format!("{id}: the seen file was not written: {error}"));
                    }
                }
                Err(fault) => log(format!("{id}: {:?} -> fault: {fault}", admitted.key.admission)),
            },
        }
    }
}

pub async fn listen(state: &Path, alias: &str, once: bool) -> Result<(), Stop> {
    let directory = HearingDirectory::new(state);
    directory.harden().map_err(|error| Stop::Usage(format!("no hearing directory at {}: {error}", directory.root().display())))?;
    let saved = Saved::load(&directory)
        .map_err(|error| Stop::Usage(format!("no session to restore ({error}): log in first")))?;
    let since = read_since(&directory)
        .map_err(|error| Stop::Usage(format!("the login time is not readable: {error}")))?;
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

    let (sender, mut receiver) = unbounded_channel::<Observed>();
    install_handlers(&client, &room_id, &sender);
    client.encryption().wait_for_e2ee_initialization_tasks().await;

    let mut processor = Processor::new(
        Translator::new(own_user, since),
        Seen::load(directory.seen_path()).map_err(|error| Stop::failed(format!("reading the seen file: {error}")))?,
        OneShot::new(state),
    );
    let settled = if once {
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
        drop(sender);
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

fn install_handlers(client: &Client, room_id: &OwnedRoomId, sender: &UnboundedSender<Observed>) {
    {
        let (sender, wanted) = (sender.clone(), room_id.clone());
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
            let (sender, wanted) = (sender.clone(), wanted.clone());
            async move {
                if room.room_id() == wanted {
                    let _ = sender.send(Observed::from_message(&event));
                }
            }
        });
    }
    {
        let (sender, wanted) = (sender.clone(), room_id.clone());
        client.add_event_handler(move |event: OriginalSyncRoomEncryptedEvent, room: Room| {
            let (sender, wanted) = (sender.clone(), wanted.clone());
            async move {
                if room.room_id() == wanted {
                    let _ = sender.send(Observed::from_encrypted(&event));
                }
            }
        });
    }
}

/// The long sync, processed event by event, until interrupted or the sync ends.
async fn sync_and_process(
    client: &Client,
    receiver: &mut tokio::sync::mpsc::UnboundedReceiver<Observed>,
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
