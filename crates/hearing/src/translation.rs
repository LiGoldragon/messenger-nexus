//! What an event heard in the room becomes: a Signal input, or a reason it is
//! left out. Nothing here touches the network.

use messenger_core::{
    Content, EventId, Text, ThreadId,
    memory::{Admission, Admitted},
    signal::{Heard_Data, Input},
};
use matrix_sdk::{
    deserialized_responses::TimelineEvent,
    ruma::events::{
        AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
        room::{
            encrypted::{OriginalSyncRoomEncryptedEvent, Relation as EncryptedRelation},
            message::{MessageType, OriginalSyncRoomMessageEvent, Relation},
        },
    },
};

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
    /// An encrypted annotation, a reaction, the device could not decrypt: its
    /// relation is in the clear, and it is no message.
    Annotation,
    /// Messages may be missing before this event: the sync's timeline was
    /// limited and the backfill did not reach what was heard before. It is
    /// admitted as an Unread, so the living is asked to say it again.
    Gap,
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

    /// A timeline event of a sync, a backfill or a fetch, decrypted where the
    /// device holds its key: a message, an undecryptable event, or nothing
    /// heard (a state event, a reaction, a redacted message).
    pub fn from_timeline(event: &TimelineEvent) -> Option<Self> {
        match event.raw().deserialize().ok()? {
            AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(
                SyncMessageLikeEvent::Original(message),
            )) => Some(Self::from_message(&message)),
            AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomEncrypted(
                SyncMessageLikeEvent::Original(encrypted),
            )) => Some(Self::from_encrypted(&encrypted)),
            _ => None,
        }
    }

    /// The mark of a gap before the event `before`, said to be the living's.
    pub fn gap(before: &Observed, living_user: &str) -> Self {
        Self {
            event_id: before.event_id.clone(),
            sender: living_user.to_owned(),
            timestamp: before.timestamp,
            observation: Observation::Gap,
        }
    }

    /// An m.room.encrypted the device could not decrypt. Its relation is in
    /// the clear: an edit or a reaction is no new message, and the living is
    /// not asked to say it again; anything else may be one.
    pub fn from_encrypted(event: &OriginalSyncRoomEncryptedEvent) -> Self {
        let observation = match &event.content.relates_to {
            Some(EncryptedRelation::Replacement(_)) => Observation::Replacement,
            Some(EncryptedRelation::Annotation(_)) => Observation::Annotation,
            _ => Observation::Undecryptable,
        };
        Self {
            event_id: EventId(event.event_id.to_string()),
            sender: event.sender.to_string(),
            timestamp: u64::from(event.origin_server_ts.get()),
            observation,
        }
    }
}

/// Why an event is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skipped {
    OwnUser,
    /// A sender other than the configured LivingUserId: only the living is heard.
    NotTheLiving,
    BeforeLogin,
    /// The Memory had admitted the event as this already: asked under the lock
    /// of the call that would run it.
    AlreadyAdmitted,
    Replacement,
    /// A reaction, encrypted and not decrypted.
    Annotation,
    Unsupported(String),
}

/// A Signal input and what the Memory remembers of it once it is accepted.
/// Whether the Memory has admitted the event already is asked under the lock
/// of the call that runs it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmittedInput {
    pub admitted: Admitted,
    pub input: Input,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Admit(AdmittedInput),
    Skip(Skipped),
}

/// Turns events into Signal inputs. The device's own user is not heard; of
/// every other sender only the living, the configured LivingUserId, is heard;
/// and nothing before the login time is heard: a new device's first sync
/// carries the room's history.
#[derive(Clone, Debug)]
pub struct Translator {
    own_user: String,
    living_user: String,
    since: u64,
}

impl Translator {
    pub fn new(own_user: impl Into<String>, living_user: impl Into<String>, since: u64) -> Self {
        Self {
            own_user: own_user.into(),
            living_user: living_user.into(),
            since,
        }
    }

    pub fn living_user(&self) -> &str {
        &self.living_user
    }

    pub fn since(&self) -> u64 {
        self.since
    }

    pub fn translate(&self, observed: &Observed) -> Verdict {
        if observed.sender == self.own_user {
            return Verdict::Skip(Skipped::OwnUser);
        }
        if observed.sender != self.living_user {
            return Verdict::Skip(Skipped::NotTheLiving);
        }
        if observed.timestamp < self.since {
            return Verdict::Skip(Skipped::BeforeLogin);
        }
        let (admission, input) = match &observed.observation {
            Observation::Replacement => return Verdict::Skip(Skipped::Replacement),
            Observation::Annotation => return Verdict::Skip(Skipped::Annotation),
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
            Observation::Gap => (Admission::Gap, Input::Unread(observed.event_id.clone())),
        };
        let admitted = Admitted {
            admission,
            event_id: observed.event_id.clone(),
        };
        Verdict::Admit(AdmittedInput { admitted, input })
    }
}
