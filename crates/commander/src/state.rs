//! The Place's state directory and what the translator keeps in it.

use std::{
    io,
    path::{Path, PathBuf},
};

/// The state of a Place: the one directory the translator reads and writes.
///
/// ```text
/// <state>/lock                       the one lock over everything below
/// <state>/memory                     the file Memory
/// <state>/sending/credentials.json   the sending device's credentials
/// <state>/sending/store              the sending device's crypto store
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDirectory {
    root: PathBuf,
}

impl StateDirectory {
    const LOCK: &'static str = "lock";
    const MEMORY: &'static str = "memory";
    const SENDING: &'static str = "sending";
    const CREDENTIALS: &'static str = "credentials.json";
    const STORE: &'static str = "store";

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

    pub fn credentials_path(&self) -> PathBuf {
        self.root.join(Self::SENDING).join(Self::CREDENTIALS)
    }

    pub fn store_path(&self) -> PathBuf {
        self.root.join(Self::SENDING).join(Self::STORE)
    }
}
