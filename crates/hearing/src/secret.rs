//! The passphrase of the sqlite store, read by the program itself.

use std::{
    fmt,
    path::PathBuf,
    process::{Command, Stdio},
};

/// A gopass entry holding a secret. The program runs `gopass show -o <entry>`
/// and keeps the first line of what it prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretEntry {
    program: PathBuf,
    entry: String,
}

/// Why the secret was not read. It names the entry and the exit status, never
/// any output of the program.
#[derive(Debug, PartialEq, Eq)]
pub enum SecretFault {
    Unstarted(String),
    Failed { entry: String, status: String },
    Empty(String),
    NotText(String),
}

impl fmt::Display for SecretFault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unstarted(why) => write!(formatter, "the secret program did not start: {why}"),
            Self::Failed { entry, status } => {
                write!(formatter, "the secret program failed for entry {entry}: {status}")
            }
            Self::Empty(entry) => write!(formatter, "the secret entry {entry} is empty"),
            Self::NotText(entry) => write!(formatter, "the secret entry {entry} is not text"),
        }
    }
}

impl std::error::Error for SecretFault {}

/// A secret held in memory, which its `Debug` does not show.
pub struct Secret(String);

impl Secret {
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

impl SecretEntry {
    pub fn new(entry: impl Into<String>) -> Self {
        Self::with_program("gopass", entry)
    }

    pub fn with_program(program: impl Into<PathBuf>, entry: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            entry: entry.into(),
        }
    }

    pub fn read(&self) -> Result<Secret, SecretFault> {
        let output = Command::new(&self.program)
            .args(["show", "-o", &self.entry])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|error| SecretFault::Unstarted(error.kind().to_string()))?;
        if !output.status.success() {
            return Err(SecretFault::Failed {
                entry: self.entry.clone(),
                status: output.status.to_string(),
            });
        }
        let text = String::from_utf8(output.stdout)
            .map_err(|_| SecretFault::NotText(self.entry.clone()))?;
        let first = text.lines().next().unwrap_or("").to_owned();
        if first.is_empty() {
            return Err(SecretFault::Empty(self.entry.clone()));
        }
        Ok(Secret(first))
    }
}

impl SecretEntry {
    /// The entry's name, which is no secret.
    pub fn entry(&self) -> &str {
        &self.entry
    }
}
