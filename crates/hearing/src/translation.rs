//! What an event heard in the room becomes: a Signal input, or a reason it is
//! left out. Nothing here touches the network.

use messenger_core::{
    Content, EventId, Text, ThreadId,
    signal::{Heard_Data, Input},
};
use matrix_sdk::ruma::events::room::{
    encrypted::OriginalSyncRoomEncryptedEvent,
    message::{MessageType, OriginalSyncRoomMessageEvent, Relation},
};

use crate::seen::{Admission, Key, Seen};

/// What was heard of one event of the room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Observation {
    /// A message whose text was read; `thread` is the thread root's event id.
    Text { thread: Option<ThreadId>, text: String },
    /// An edit of an earlier message: the edit is no new message.
    Replacement,
    /// A message of a kind not heard yet, such as an image.
    Unsupported { message_type: String },
    /// An event the device could not decrypt.
    Undecryptable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub event_id: EventId,
    pub sender: String,
    /// Unix milliseconds the homeserver stamped on the event.
    pub timestamp: u64,
    pub observation: Observation,
}

impl Observed {
    /// An m.room.message the device decrypted.
    pub fn from_message(event: &OriginalSyncRoomMessageEvent) -> Self {
        let (thread, replacement) = match &event.content.relates_to {
            Some(Relation::Thread(thread)) => (Some(ThreadId(thread.event_id.to_string())), false),
            Some(Relation::Replacement(_)) => (None, true),
            _ => (None, false),
        };
        let observation = if replacement {
            Observation::Replacement
        } else {
            match &event.content.msgtype {
                MessageType::Text(text) => Observation::Text {
                    thread,
                    text: text.body.clone(),
                },
                MessageType::Emote(emote) => Observation::Text {
                    thread,
                    text: emote.body.clone(),
                },
                other => Observation::Unsupported {
                    message_type: other.msgtype().to_owned(),
                },
            }
        };
        Self {
            event_id: EventId(event.event_id.to_string()),
            sender: event.sender.to_string(),
            timestamp: u64::from(event.origin_server_ts.get()),
            observation,
        }
    }

    /// An m.room.encrypted the device could not decrypt.
    pub fn from_encrypted(event: &OriginalSyncRoomEncryptedEvent) -> Self {
        Self {
            event_id: EventId(event.event_id.to_string()),
            sender: event.sender.to_string(),
            timestamp: u64::from(event.origin_server_ts.get()),
            observation: Observation::Undecryptable,
        }
    }
}

/// Why an event is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skipped {
    OwnUser,
    BeforeLogin,
    AlreadySeen,
    Replacement,
    Unsupported(String),
}

/// A Signal input and the key that remembers it was admitted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub key: Key,
    pub input: Input,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Admit(Admitted),
    Skip(Skipped),
}

/// Turns events into Signal inputs for one user, who is the device's own, and
/// one login time, before which nothing is heard: a new device's first sync
/// carries the room's history.
#[derive(Clone, Debug)]
pub struct Translator {
    own_user: String,
    since: u64,
}

impl Translator {
    pub fn new(own_user: impl Into<String>, since: u64) -> Self {
        Self {
            own_user: own_user.into(),
            since,
        }
    }

    pub fn translate(&self, observed: &Observed, seen: &Seen) -> Verdict {
        if observed.sender == self.own_user {
            return Verdict::Skip(Skipped::OwnUser);
        }
        if observed.timestamp < self.since {
            return Verdict::Skip(Skipped::BeforeLogin);
        }
        let (admission, input) = match &observed.observation {
            Observation::Replacement => return Verdict::Skip(Skipped::Replacement),
            Observation::Unsupported { message_type } => {
                return Verdict::Skip(Skipped::Unsupported(message_type.clone()));
            }
            Observation::Text { thread, text } => (
                Admission::Heard,
                Input::Heard(Heard_Data {
                    thread_id_option: thread.clone(),
                    content: Content::Text(Text(text.clone())),
                }),
            ),
            Observation::Undecryptable => {
                (Admission::Unread, Input::Unread(observed.event_id.clone()))
            }
        };
        let key = Key {
            admission,
            event_id: observed.event_id.clone(),
        };
        if seen.contains(&key) {
            return Verdict::Skip(Skipped::AlreadySeen);
        }
        Verdict::Admit(Admitted { key, input })
    }
}
