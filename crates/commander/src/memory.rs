//! The persisted domain state, kept in one file of the Place's state.

use std::{
    fmt::Display,
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

use messenger_core::{
    Configuration, Reason, Refusal,
    memory::{Hearing, Notice, State},
    operations::Remembering,
};

/// Memory held in one file, rewritten whole on every replacement: the new
/// state is written to a temporary file beside it, then renamed over it, so a
/// reader sees the old state or the new and never half of either. The file is
/// the rkyv archive of the generated `State`. The caller holds the state lock.
pub struct FileMemory {
    path: PathBuf,
}

impl FileMemory {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The state of a memory nothing has been remembered in yet.
    fn blank() -> State {
        State {
            thread_vector: Vec::new(),
            configuration: Configuration {
                homeserver_option: None,
                room_id_option: None,
                living_user_id_option: None,
                commander_path_option: None,
                address_option: None,
                flow_client_path_option: None,
                credentials_path_option: None,
                store_path_option: None,
            },
            notice: Notice::Quiet,
            hearing: Hearing {
                since_option: None,
                admitted_vector: Vec::new(),
            },
        }
    }

    fn temporary_path(&self) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".writing");
        self.path.with_file_name(name)
    }

    fn fault(action: &str, error: impl Display) -> Refusal {
        Refusal::Memory(Reason(format!("{action}: {error}")))
    }
}

impl Remembering for FileMemory {
    fn recall(&mut self) -> Result<State, Refusal> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::blank()),
            Err(error) => return Err(Self::fault("reading the memory file", error)),
        };
        rkyv::from_bytes::<State, rkyv::rancor::Error>(&bytes)
            .map_err(|error| Self::fault("decoding the memory file", error))
    }

    fn replace(&mut self, state: State) -> Result<(), Refusal> {
        let bytes = rkyv::to_bytes::<rkyv::rancor::Error>(&state)
            .map_err(|error| Self::fault("encoding the memory", error))?;
        let temporary = self.temporary_path();
        let mut file = fs::File::create(&temporary)
            .map_err(|error| Self::fault("creating the temporary memory file", error))?;
        file.write_all(&bytes)
            .and_then(|()| file.sync_all())
            .map_err(|error| Self::fault("writing the temporary memory file", error))?;
        fs::rename(&temporary, &self.path)
            .map_err(|error| Self::fault("renaming the temporary memory file", error))
    }
}
