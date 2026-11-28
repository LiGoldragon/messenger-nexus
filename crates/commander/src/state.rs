//! The state of the Place and what the translator keeps in it: the lock and
//! the file Memory, nothing else. The sending device's credentials and store
//! are the Matrix client program's, at the paths the Configuration gives; they
//! may lie under this directory, but the translator does not keep them.

use std::{
    io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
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
}

impl From<&Place> for StateDirectory {
    /// The State of the Place: its state path.
    fn from(place: &Place) -> Self {
        Self::new(&place.state_path.0)
    }
}
