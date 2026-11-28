//! One lock over the Place's state for the whole of a call.
//!
//! Two flows may call at once; neither the file Memory nor the sending store
//! bears two. The lock is an exclusive `flock(2)` on the lock file, taken
//! before the memory is recalled and kept until the last write and the
//! Matrix Commander call are done. A second caller waits.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io,
};

use crate::state::StateDirectory;

/// Held while this value lives; dropping it closes the file, which releases the lock.
#[derive(Debug)]
pub struct StateLock {
    /// Kept open: the lock is the open file's, and ends with it.
    _file: File,
}

impl StateLock {
    fn open(state: &StateDirectory) -> io::Result<File> {
        state.prepare()?;
        OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(state.lock_path())
    }

    /// Waits until no other holder remains, then holds the lock.
    pub fn acquire(state: &StateDirectory) -> io::Result<Self> {
        let file = Self::open(state)?;
        file.lock()?;
        Ok(Self { _file: file })
    }

    /// Holds the lock if it is free now, and says `None` if another holds it.
    pub fn try_acquire(state: &StateDirectory) -> io::Result<Option<Self>> {
        let file = Self::open(state)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}
