//! Shared by the tests: a scratch directory and a stub executable that records
//! its argv and standard input and behaves as the test says.
#![allow(dead_code)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        Mutex, MutexGuard,
        atomic::{AtomicUsize, Ordering},
    },
};

use messenger_core::{Channel, CommanderPath, Homeserver, RoomId};

/// A stub that is written and run while another thread forks may meet a busy
/// text file; the tests that write a stub take this lock for their whole run.
static STUBS: Mutex<()> = Mutex::new(());

pub fn one_stub_at_a_time() -> MutexGuard<'static, ()> {
    STUBS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// A directory of its own, removed when the value is dropped.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(name: &str) -> Self {
        let number = COUNTER.fetch_add(1, Ordering::SeqCst);
        let path = std::env::temp_dir().join(format!(
            "communication-commander-{}-{number}-{name}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An executable that writes `argv` (arguments, each ended by a NUL byte) and
/// `stdin` beside itself, then runs the body it was given.
pub struct Stub {
    directory: PathBuf,
}

impl Stub {
    const PRELUDE: &'static str = "#!/bin/sh\n\
        here=\"${0%/*}\"\n\
        run=$(( $(cat \"$here/runs\" 2>/dev/null || echo 0) + 1 ))\n\
        echo \"$run\" > \"$here/runs\"\n\
        : > \"$here/argv\"\n\
        for argument in \"$@\"; do printf '%s\\0' \"$argument\" >> \"$here/argv\"; done\n\
        cat > \"$here/stdin\"\n\
        cp \"$here/argv\" \"$here/argv.$run\"\n\
        cp \"$here/stdin\" \"$here/stdin.$run\"\n";

    pub fn new(scratch: &Scratch, body: &str) -> Self {
        let directory = scratch.path().join("stub");
        fs::create_dir_all(&directory).unwrap();
        let program = directory.join("program");
        fs::write(&program, format!("{}{body}\n", Self::PRELUDE)).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        Self { directory }
    }

    pub fn program(&self) -> PathBuf {
        self.directory.join("program")
    }

    /// The arguments of the last run, or `None` if it never ran.
    pub fn argv(&self) -> Option<Vec<String>> {
        Self::arguments(&self.directory.join("argv"))
    }

    /// The arguments of the run numbered `run`, from 1.
    pub fn argv_of(&self, run: usize) -> Option<Vec<String>> {
        Self::arguments(&self.directory.join(format!("argv.{run}")))
    }

    /// The standard input of the run numbered `run`, from 1.
    pub fn stdin_of(&self, run: usize) -> String {
        fs::read_to_string(self.directory.join(format!("stdin.{run}"))).unwrap()
    }

    /// How many times the stub ran.
    pub fn runs(&self) -> usize {
        fs::read_to_string(self.directory.join("runs"))
            .map(|count| count.trim().parse().unwrap())
            .unwrap_or(0)
    }

    fn arguments(path: &Path) -> Option<Vec<String>> {
        let bytes = fs::read(path).ok()?;
        let mut arguments: Vec<String> = bytes
            .split(|byte| *byte == 0)
            .map(|word| String::from_utf8(word.to_vec()).unwrap())
            .collect();
        // The last NUL ends the last argument and leaves an empty tail.
        assert_eq!(arguments.pop().as_deref(), Some(""));
        Some(arguments)
    }

    pub fn stdin(&self) -> String {
        fs::read_to_string(self.directory.join("stdin")).unwrap()
    }
}

pub const ROOM: &str = "#athena-communication-nexus:matrix.org";

pub fn channel(program: &Path) -> Channel {
    Channel {
        homeserver: Homeserver("https://matrix.org".into()),
        room_id: RoomId(ROOM.into()),
        commander_path: CommanderPath(program.to_str().unwrap().into()),
    }
}
