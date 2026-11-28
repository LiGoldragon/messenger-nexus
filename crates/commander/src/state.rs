//! The Place's state directory and what the translator keeps in it.

use std::{
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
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
    /// The state directory's mode: its owner's alone.
    pub const DIRECTORY_MODE: u32 = 0o700;
    /// The mode of each file the translator writes in it: its owner's alone.
    pub const FILE_MODE: u32 = 0o600;

    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Makes the directory the lock and the memory live in, readable by its
    /// owner alone (700), whatever the umask or an earlier run left.
    pub fn prepare(&self) -> io::Result<()> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(Self::DIRECTORY_MODE)
            .create(&self.root)?;
        std::fs::set_permissions(&self.root, std::fs::Permissions::from_mode(Self::DIRECTORY_MODE))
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
