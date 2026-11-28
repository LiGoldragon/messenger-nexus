//! The hearing device's own directory inside the Place's state.

use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

/// ```text
/// <state>/hearing/session.json   the homeserver and the session of the device
/// <state>/hearing/store          the sqlite store, encrypted by the passphrase
/// <state>/hearing/sso-url        the SSO URL, while a login waits for its redirect
/// <state>/hearing/seen           the event ids already admitted, one per line
/// <state>/hearing/since          the unix milliseconds of the login
/// <state>/hearing/pending        the events heard and not accepted yet: id and time
/// <state>/hearing/undecrypted    the encrypted events admitted as Unread, kept
///                                (ciphertext only) until their key arrives
/// <state>/hearing/reached        the newest event time processed, where a backfill stops
/// ```
///
/// Directories are mode 700 and files 600: the process holds no umask of its
/// own to set (unsafe code is forbidden), so each file and directory is made
/// with its mode and [`HearingDirectory::harden`] fixes what a library made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HearingDirectory {
    root: PathBuf,
}

impl HearingDirectory {
    pub fn new(state: impl AsRef<Path>) -> Self {
        Self {
            root: state.as_ref().join("hearing"),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn session_path(&self) -> PathBuf {
        self.root.join("session.json")
    }

    pub fn store_path(&self) -> PathBuf {
        self.root.join("store")
    }

    pub fn sso_url_path(&self) -> PathBuf {
        self.root.join("sso-url")
    }

    pub fn seen_path(&self) -> PathBuf {
        self.root.join("seen")
    }

    pub fn since_path(&self) -> PathBuf {
        self.root.join("since")
    }

    pub fn pending_path(&self) -> PathBuf {
        self.root.join("pending")
    }

    pub fn undecrypted_path(&self) -> PathBuf {
        self.root.join("undecrypted")
    }

    pub fn reached_path(&self) -> PathBuf {
        self.root.join("reached")
    }

    /// Makes the directory and its store directory, mode 700.
    pub fn prepare(&self) -> io::Result<()> {
        let mut builder = DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(self.store_path())
    }

    /// Writes a file of mode 600, replacing what stood there.
    pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        // A file that stood already keeps its old mode through `open`.
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    /// Replaces a file of mode 600 whole: written beside it, then renamed over
    /// it, so a reader sees the old file or the new and never half of either.
    pub fn replace_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".writing");
        let writing = path.with_file_name(name);
        Self::write_private(&writing, bytes)?;
        fs::rename(&writing, path)
    }

    /// Appends a line to a file of mode 600, making it if it is not there.
    pub fn append_private(path: &Path, line: &str) -> io::Result<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(format!("{line}\n").as_bytes())?;
        file.sync_all()
    }

    /// Every directory under the root to mode 700 and every file to 600.
    pub fn harden(&self) -> io::Result<()> {
        Self::harden_path(&self.root)
    }

    fn harden_path(path: &Path) -> io::Result<()> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.file_type().is_symlink() {
            return Ok(());
        }
        if metadata.is_dir() {
            fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            for entry in fs::read_dir(path)? {
                Self::harden_path(&entry?.path())?;
            }
        } else {
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}
