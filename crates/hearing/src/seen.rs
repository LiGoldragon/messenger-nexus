//! The event ids already admitted, kept in a file so a second run does not
//! hear a message twice.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use messenger_core::EventId;

use crate::state::HearingDirectory;

/// What an event was admitted as. One event may be unread first and heard
/// later, when its key arrives, so each has its own line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Admission {
    Heard,
    Unread,
}

impl Admission {
    fn word(self) -> &'static str {
        match self {
            Self::Heard => "heard",
            Self::Unread => "unread",
        }
    }
}

/// An event id admitted as one thing.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub admission: Admission,
    pub event_id: EventId,
}

impl Key {
    fn line(&self) -> String {
        format!("{} {}", self.admission.word(), self.event_id.0)
    }
}

/// The set of keys, with the file it is appended to, or none in a test.
#[derive(Debug, Default)]
pub struct Seen {
    keys: HashSet<String>,
    path: Option<PathBuf>,
}

impl Seen {
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// Reads the file, which may not be there yet.
    pub fn load(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let keys = match fs::read_to_string(&path) {
            Ok(text) => text.lines().map(str::to_owned).collect(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => HashSet::new(),
            Err(error) => return Err(error),
        };
        Ok(Self {
            keys,
            path: Some(path),
        })
    }

    pub fn contains(&self, key: &Key) -> bool {
        self.keys.contains(&key.line())
    }

    /// Remembers the key, in the file first where there is one.
    pub fn record(&mut self, key: &Key) -> io::Result<()> {
        let line = key.line();
        if self.keys.contains(&line) {
            return Ok(());
        }
        if let Some(path) = &self.path {
            HearingDirectory::append_private(path, &line)?;
        }
        self.keys.insert(line);
        Ok(())
    }
}
