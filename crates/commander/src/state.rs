//! The state of the Place and what the translator keeps in it: the lock and
//! the file Memory, nothing else. The sending device's credentials and store
//! are the Matrix client program's, at the paths the Configuration gives; they
//! may lie under this directory, but the translator does not keep them.

use std::{
    io,
    path::{Path, PathBuf},
};

use messenger_core::Place;

/// The State of a Place: the one directory the translator reads and writes.
///
/// ```text
/// <state>/lock     the one lock over the memory and every Matrix Commander call
/// <state>/memory   the file Memory
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDirectory {
    root: PathBuf,
}

impl StateDirectory {
    const LOCK: &'static str = "lock";
    const MEMORY: &'static str = "memory";

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Makes the directory the lock and the memory live in.
    pub fn prepare(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.root)
    }

    pub fn lock_path(&self) -> PathBuf {
        self.root.join(Self::LOCK)
    }

    pub fn memory_path(&self) -> PathBuf {
        self.root.join(Self::MEMORY)
    }
}

impl From<&Place> for StateDirectory {
    /// The State of the Place: its state path.
    fn from(place: &Place) -> Self {
        Self::new(&place.state_path.0)
    }
}
