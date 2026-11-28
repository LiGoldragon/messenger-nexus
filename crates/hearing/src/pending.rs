//! What is heard and not accepted yet, the Unread events whose key may still
//! arrive, and how far the hearing has reached: each remembered in the Memory
//! of the Place (its `Hearing`), under the state lock, so neither a shutdown
//! nor a refusal loses an event.
//!
//! matrix-sdk saves the sync token before a sync's events are looked at, so
//! the homeserver never sends an event twice. An event is therefore
//! remembered in [`Pending`] as soon as its sync returns, and leaves it only
//! once the operation accepted it or refused it for good. Only ids, times and
//! ciphertext are remembered: no message body is kept outside the encrypted
//! store.

use communication_commander::{Fault, OneShot};
use matrix_sdk::deserialized_responses::TimelineEvent;
use messenger_core::{
    EventId,
    memory::{Ciphertext, EventTime, Reached as ReachedTime, Undecrypted as Remembered, Waiting},
};

use crate::translation::{Observation, Observed};

/// An event time as the Memory holds it.
fn event_time(timestamp: u64) -> EventTime {
    EventTime(i64::try_from(timestamp).unwrap_or(i64::MAX))
}

fn timestamp(time: &EventTime) -> u64 {
    u64::try_from(time.0).unwrap_or(0)
}

/// How long an event not accepted is tried again, in milliseconds: a week.
pub const PENDING_LIFETIME: u64 = 7 * 24 * 60 * 60 * 1000;

/// How long an Unread event waits for its key, in milliseconds: a day.
pub const UNDECRYPTED_LIFETIME: u64 = 24 * 60 * 60 * 1000;

/// One event heard and not accepted yet. What was observed of it is held in
/// this run only; after a restart it is fetched again by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub event_id: EventId,
    /// Unix milliseconds the homeserver stamped on the event.
    pub timestamp: u64,
    pub observed: Option<Observed>,
    /// The encrypted event as the homeserver sent it, where it was not decrypted.
    pub encrypted: Option<String>,
}

impl Entry {
    /// A timeline event that is a message or could not be decrypted; an
    /// undecryptable one keeps its ciphertext, to be decrypted again later.
    pub fn from_timeline(event: &TimelineEvent) -> Option<Self> {
        let observed = Observed::from_timeline(event)?;
        let encrypted = (observed.observation == Observation::Undecryptable).then(|| event.raw().json().get().to_owned());
        Some(Self::observed(observed, encrypted))
    }

    pub fn observed(observed: Observed, encrypted: Option<String>) -> Self {
        Self {
            event_id: observed.event_id.clone(),
            timestamp: observed.timestamp,
            observed: Some(observed),
            encrypted,
        }
    }
}

/// The events not accepted yet, oldest first, with the Memory they are
/// remembered in, or none in a test.
#[derive(Default)]
pub struct Pending {
    entries: Vec<Entry>,
    memory: Option<OneShot>,
}

impl Pending {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Recalls the events waiting in the Memory, without what was observed.
    pub fn recall(memory: OneShot) -> Result<Self, Fault> {
        let entries = memory
            .hearing()?
            .waiting_vector
            .into_iter()
            .map(|waiting| Entry {
                timestamp: timestamp(&waiting.event_time),
                event_id: waiting.event_id,
                observed: None,
                encrypted: None,
            })
            .collect();
        Ok(Self {
            entries,
            memory: Some(memory),
        })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, event_id: &EventId) -> bool {
        self.entries.iter().any(|entry| &entry.event_id == event_id)
    }

    /// Adds an event in the order of its time, after every event of the same
    /// time or older, or gives what was observed to the entry of the same id
    /// that waits without it. Not written yet: see [`Pending::save`].
    pub fn push(&mut self, entry: Entry) {
        match self.entries.iter_mut().find(|held| held.event_id == entry.event_id) {
            Some(held) => {
                if held.observed.is_none() {
                    held.observed = entry.observed;
                }
                if held.encrypted.is_none() {
                    held.encrypted = entry.encrypted;
                }
            }
            None => {
                let at = self.entries.partition_point(|held| held.timestamp <= entry.timestamp);
                self.entries.insert(at, entry);
            }
        }
    }

    /// The ids of the entries held without what was observed of them.
    pub fn unobserved(&self) -> Vec<EventId> {
        self.entries
            .iter()
            .filter(|entry| entry.observed.is_none())
            .map(|entry| entry.event_id.clone())
            .collect()
    }

    /// Takes the entry out. Not written yet: see [`Pending::save`].
    pub fn remove(&mut self, event_id: &EventId) -> Option<Entry> {
        let index = self.entries.iter().position(|entry| &entry.event_id == event_id)?;
        Some(self.entries.remove(index))
    }

    /// Takes out the entries older than `lifetime` at `now`, and gives them back.
    pub fn expire(&mut self, now: u64, lifetime: u64) -> Vec<Entry> {
        let (expired, kept) = std::mem::take(&mut self.entries)
            .into_iter()
            .partition(|entry| entry.timestamp.saturating_add(lifetime) < now);
        self.entries = kept;
        expired
    }

    /// Remembers the events waiting, ids and times, in the Memory where there is one.
    pub fn save(&self) -> Result<(), Fault> {
        let Some(memory) = &self.memory else { return Ok(()) };
        let waiting: Vec<Waiting> = self
            .entries
            .iter()
            .map(|entry| Waiting {
                event_id: entry.event_id.clone(),
                event_time: event_time(entry.timestamp),
            })
            .collect();
        memory.remember_hearing(|hearing| hearing.waiting_vector = waiting)
    }
}

/// An encrypted event admitted as Unread, kept until it decrypts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Undecrypted {
    pub event_id: EventId,
    pub timestamp: u64,
    /// The encrypted event's JSON, on one line: ciphertext, no body.
    pub encrypted: String,
}

/// The encrypted events admitted as Unread whose key may still arrive, with
/// the Memory they are remembered in, or none in a test.
#[derive(Default)]
pub struct UndecryptedSet {
    events: Vec<Undecrypted>,
    memory: Option<OneShot>,
}

impl UndecryptedSet {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Recalls the undecrypted events the Memory holds.
    pub fn recall(memory: OneShot) -> Result<Self, Fault> {
        let events = memory
            .hearing()?
            .undecrypted_vector
            .into_iter()
            .map(|held| Undecrypted {
                timestamp: timestamp(&held.event_time),
                event_id: held.event_id,
                encrypted: held.ciphertext.0,
            })
            .collect();
        Ok(Self {
            events,
            memory: Some(memory),
        })
    }

    pub fn events(&self) -> &[Undecrypted] {
        &self.events
    }

    /// Keeps an event, its JSON made one line. Not written yet: see [`UndecryptedSet::save`].
    pub fn insert(&mut self, event_id: EventId, timestamp: u64, encrypted: &str) {
        if self.events.iter().any(|held| held.event_id == event_id) {
            return;
        }
        let encrypted = serde_json::from_str::<serde_json::Value>(encrypted)
            .map(|value| value.to_string())
            .unwrap_or_else(|_| encrypted.replace('\n', " "));
        self.events.push(Undecrypted {
            event_id,
            timestamp,
            encrypted,
        });
    }

    pub fn remove(&mut self, event_id: &EventId) {
        self.events.retain(|held| &held.event_id != event_id);
    }

    /// Takes out the events older than `lifetime` at `now`, and gives back their ids.
    pub fn expire(&mut self, now: u64, lifetime: u64) -> Vec<EventId> {
        let (expired, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.events)
            .into_iter()
            .partition(|held| held.timestamp.saturating_add(lifetime) < now);
        self.events = kept;
        expired.into_iter().map(|held| held.event_id).collect()
    }

    /// Remembers the undecrypted events in the Memory where there is one.
    pub fn save(&self) -> Result<(), Fault> {
        let Some(memory) = &self.memory else { return Ok(()) };
        let remembered: Vec<Remembered> = self
            .events
            .iter()
            .map(|held| Remembered {
                event_id: held.event_id.clone(),
                event_time: event_time(held.timestamp),
                ciphertext: Ciphertext(held.encrypted.clone()),
            })
            .collect();
        memory.remember_hearing(|hearing| hearing.undecrypted_vector = remembered)
    }
}

/// The newest event time processed: a backfill after a limited sync goes back
/// no further than this.
pub struct Reached {
    timestamp: u64,
    memory: Option<OneShot>,
}

impl Reached {
    pub fn in_memory(timestamp: u64) -> Self {
        Self { timestamp, memory: None }
    }

    /// Recalls it from the Memory, or starts at `since`, the login time,
    /// where the Memory holds none.
    pub fn recall(memory: OneShot, since: u64) -> Result<Self, Fault> {
        let timestamp = memory
            .hearing()?
            .reached_option
            .map_or(since, |reached| u64::try_from(reached.0).unwrap_or(since));
        Ok(Self {
            timestamp: timestamp.max(since),
            memory: Some(memory),
        })
    }

    pub fn timestamp(&self) -> u64 {
        self.timestamp
    }

    /// Moves forward to `timestamp`, remembering it where it moved.
    pub fn advance(&mut self, timestamp: u64) -> Result<(), Fault> {
        if timestamp <= self.timestamp {
            return Ok(());
        }
        self.timestamp = timestamp;
        match &self.memory {
            Some(memory) => memory.remember_hearing(|hearing| {
                hearing.reached_option = Some(ReachedTime(i64::try_from(timestamp).unwrap_or(i64::MAX)));
            }),
            None => Ok(()),
        }
    }
}
