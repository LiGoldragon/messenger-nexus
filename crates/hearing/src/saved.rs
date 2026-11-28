//! What a login leaves for the listener: the homeserver and the session.

use std::{fs, io};

use matrix_sdk::authentication::matrix::MatrixSession;
use serde::{Deserialize, Serialize};

use crate::state::HearingDirectory;

#[derive(Serialize, Deserialize)]
pub struct Saved {
    pub homeserver: String,
    /// The gopass entry of the store's passphrase: its name, not the passphrase.
    pub passphrase_entry: String,
    pub session: MatrixSession,
}

impl Saved {
    pub fn save(&self, directory: &HearingDirectory) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        HearingDirectory::write_private(&directory.session_path(), &bytes)
    }

    pub fn load(directory: &HearingDirectory) -> io::Result<Self> {
        let bytes = fs::read(directory.session_path())?;
        serde_json::from_slice(&bytes).map_err(io::Error::other)
    }
}

pub fn now_milliseconds() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
}
