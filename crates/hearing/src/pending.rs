//! What is heard and not accepted yet, the Unread events whose key may still
//! arrive, and how far the hearing has reached: each kept in a file of the
//! hearing directory, so neither a shutdown nor a refusal loses an event.
//!
//! matrix-sdk saves the sync token before a sync's events are looked at, so
//! the homeserver never sends an event twice. An event is therefore written
//! to [`Pending`] as soon as its sync returns, and leaves it only once the
//! operation accepted it or refused it for good. Only ids and times are
//! written: no message body is kept outside the encrypted store.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use matrix_sdk::deserialized_responses::TimelineEvent;
use messenger_core::EventId;

use crate::{
    state::HearingDirectory,
    translation::{Observation, Observed},
};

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

/// The events not accepted yet, oldest first, with the file they are kept in,
/// or none in a test.
#[derive(Debug, Default)]
pub struct Pending {
    entries: Vec<Entry>,
    path: Option<PathBuf>,
}

impl Pending {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Reads the file, which may not be there yet: `<event id> <unix ms>` a line.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let entries = text
            .lines()
            .filter_map(|line| {
                let (event_id, timestamp) = line.split_once(' ')?;
                Some(Entry {
                    event_id: EventId(event_id.to_owned()),
                    timestamp: timestamp.parse().ok()?,
                    observed: None,
                    encrypted: None,
                })
            })
            .collect();
        Ok(Self {
            entries,
            path: Some(path),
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

    /// Writes the file whole, where there is one.
    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let text: String = self
            .entries
            .iter()
            .map(|entry| format!("{} {}\n", entry.event_id.0, entry.timestamp))
            .collect();
        HearingDirectory::replace_private(path, text.as_bytes())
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

/// The encrypted events admitted as Unread whose key may still arrive.
#[derive(Debug, Default)]
pub struct UndecryptedSet {
    events: Vec<Undecrypted>,
    path: Option<PathBuf>,
}

impl UndecryptedSet {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Reads the file, which may not be there yet: `<event id> <unix ms> <json>` a line.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
            Err(error) => return Err(error),
        };
        let events = text
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, ' ');
                Some(Undecrypted {
                    event_id: EventId(parts.next()?.to_owned()),
                    timestamp: parts.next()?.parse().ok()?,
                    encrypted: parts.next()?.to_owned(),
                })
            })
            .collect();
        Ok(Self {
            events,
            path: Some(path),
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

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        let text: String = self
            .events
            .iter()
            .map(|held| format!("{} {} {}\n", held.event_id.0, held.timestamp, held.encrypted))
            .collect();
        HearingDirectory::replace_private(path, text.as_bytes())
    }
}

/// The newest event time processed: a backfill after a limited sync goes back
/// no further than this.
#[derive(Debug)]
pub struct Reached {
    timestamp: u64,
    path: Option<PathBuf>,
}

impl Reached {
    pub fn in_memory(timestamp: u64) -> Self {
        Self { timestamp, path: None }
    }

    /// Reads the file, or starts at `since`, the login time, where it is not there.
    pub fn load(path: impl AsRef<Path>, since: u64) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let timestamp = match fs::read_to_string(&path) {
            Ok(text) => text.trim().parse().unwrap_or(since),
            Err(error) if error.kind() == io::ErrorKind::NotFound => since,
            Err(error) => return Err(error),
        };
        Ok(Self {
            timestamp: timestamp.max(since),
            path: Some(path),
        })
    }

    pub fn timestamp(&self) -> u64 {
        self.timestamp
    }

    /// Moves forward to `timestamp`, writing the file where it moved.
    pub fn advance(&mut self, timestamp: u64) -> io::Result<()> {
        if timestamp <= self.timestamp {
            return Ok(());
        }
        self.timestamp = timestamp;
        match &self.path {
            Some(path) => HearingDirectory::replace_private(path, timestamp.to_string().as_bytes()),
            None => Ok(()),
        }
    }
}
