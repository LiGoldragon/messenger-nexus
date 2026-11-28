//! One lock over the Place's state for the whole of a call.
//!
//! Two flows may call at once; neither the file Memory nor the sending store
//! bears two. The lock is an exclusive `flock(2)` on the lock file, taken
//! before the memory is recalled and kept until the last write and the
//! Matrix Commander call are done. A second caller waits.
//!
//! A `flock` belongs to the open file description, not to one process: every
//! descriptor that refers to it holds the lock, and the lock ends when the
//! last of them closes. Matrix Commander is given the locked file as its
//! standard input, so the store is never free while a commander runs, even
//! when the caller that started it is killed.

use std::{
    fs::{File, OpenOptions, Permissions, TryLockError},
    io::{self, Seek, SeekFrom, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
};

use crate::state::StateDirectory;

/// Held while this value lives and while any commander given its file runs;
/// dropping it closes this process's descriptor.
#[derive(Debug)]
pub struct StateLock {
    /// Kept open: the lock is the open file's, and ends with its last descriptor.
    file: File,
}

impl StateLock {
    fn open(state: &StateDirectory) -> io::Result<File> {
        state.prepare()?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(StateDirectory::FILE_MODE)
            .open(state.lock_path())?;
        // What a commander is told passes through this file: its owner's alone.
        file.set_permissions(Permissions::from_mode(StateDirectory::FILE_MODE))?;
        Ok(file)
    }

    /// Waits until no other holder remains, then holds the lock.
    pub fn acquire(state: &StateDirectory) -> io::Result<Self> {
        let file = Self::open(state)?;
        file.lock()?;
        Ok(Self { file })
    }

    /// Holds the lock if it is free now, and says `None` if another holds it.
    pub fn try_acquire(state: &StateDirectory) -> io::Result<Option<Self>> {
        let file = Self::open(state)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// The locked file holding `input` alone and read from its start: the
    /// standard input of a commander, which holds the lock for as long as it
    /// keeps the descriptor, its whole life.
    pub fn standard_input(&self, input: &str) -> io::Result<File> {
        let mut file = self.file.try_clone()?;
        file.set_len(0)?;
        file.seek(SeekFrom::Start(0))?;
        file.write_all(input.as_bytes())?;
        file.seek(SeekFrom::Start(0))?;
        Ok(file)
    }

    /// Empties the locked file, so what a commander was told is not kept on disk.
    pub fn empty(&self) -> io::Result<()> {
        self.file.set_len(0)
    }
}
