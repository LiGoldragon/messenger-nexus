//! The hearing side of the Communication Nexus.
//!
//! A matrix-sdk listener, a device of its own, that turns what it hears in one
//! room into the core's Signal inputs `Heard` and `Unread`, and runs each
//! through the core operation in-process by the commander crate.
//!
//! # Where the library may ask for cross-signing, authentication or recovery
//!
//! This device never creates cross-signing keys, a backup or a recovery key.
//! matrix-sdk 0.19.1 reaches for them in these places:
//!
//! - `Encryption::bootstrap_cross_signing_if_needed`, run by the initialization
//!   task that follows a login or a session restore, only where
//!   `EncryptionSettings::auto_enable_cross_signing` is true. It is false here.
//!   Were it true, the upload of the signing keys would answer with a
//!   user-interactive-authentication (UIA) response, which an SSO login cannot
//!   answer: the sdk's login path translates only a password login into
//!   authentication data.
//! - `Encryption::bootstrap_cross_signing`, `Encryption::reset_cross_signing`,
//!   `Recovery::enable`, `Recovery::reset_key` and `Backups::create` run only
//!   when called. This crate calls none of them.
//! - The initialization task always runs `Backups::setup_and_resume` and
//!   `Recovery::setup`: they resume a backup and a recovery state that already
//!   exist and register handlers for secrets another device sends after a
//!   verification. With `auto_enable_backups` false they create nothing.
//!
//! Anywhere a call of the sdk answers with a UIA response, [`stop::Stop`] ends
//! the run with a plain message and the exit status 3.

pub mod listen;
pub mod login;
pub mod pending;
pub mod saved;
pub mod secret;
pub mod seen;
pub mod state;
pub mod stop;
pub mod translation;

use matrix_sdk::encryption::{BackupDownloadStrategy, EncryptionSettings};

/// The name the homeserver shows for this device.
pub const DEVICE_DISPLAY_NAME: &str = "Communication Nexus hearing";

/// The encryption settings of the hearing device: nothing is created for it.
pub fn encryption_settings() -> EncryptionSettings {
    EncryptionSettings {
        auto_enable_cross_signing: false,
        backup_download_strategy: BackupDownloadStrategy::Manual,
        auto_enable_backups: false,
    }
}

/// One line on standard error: event ids and outcomes, never a message body or a secret.
pub fn log(line: impl AsRef<str>) {
    eprintln!("communication-hearing: {}", line.as_ref());
}
