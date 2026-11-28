//! Where the run ends rather than answer the library.

use std::fmt;

/// The end of a run, and the exit status it carries.
#[derive(Debug)]
pub enum Stop {
    /// The library asked for authentication that only the living can give
    /// (cross-signing, recovery): this device never answers it.
    Asked(String),
    Failed(String),
    Usage(String),
}

impl Stop {
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Failed(_) => 1,
            Self::Usage(_) => 2,
            Self::Asked(_) => 3,
        }
    }

    pub fn failed(error: impl fmt::Display) -> Self {
        Self::Failed(error.to_string())
    }

    /// A matrix-sdk error: a user-interactive-authentication response is the
    /// library asking for cross-signing, a password or a recovery key.
    pub fn of_matrix(context: &str, error: &matrix_sdk::Error) -> Self {
        if error.as_uiaa_response().is_some() {
            return Self::Asked(format!(
                "{context}: the homeserver asks for interactive authentication, as for cross-signing or recovery; this device never answers it. Stopped."
            ));
        }
        Self::Failed(format!("{context}: {error}"))
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asked(words) | Self::Failed(words) | Self::Usage(words) => {
                formatter.write_str(words)
            }
        }
    }
}

impl std::error::Error for Stop {}
