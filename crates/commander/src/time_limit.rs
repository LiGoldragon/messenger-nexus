//! The time a subprocess run under the state lock may take.
//!
//! Matrix Commander and the Flow client each run while the state lock is held,
//! so a call that never ends would hold every other caller, and the hearing
//! listener, behind it. Each is given a time limit: once it passes, the child
//! is killed and awaited, so the lock (which the commander holds through its
//! standard input) is let go only after the child is gone. A killed call may
//! already have made its post or its Send, so its end is reported as such:
//! `MatrixFailure.Unobserved` for the commander, `FlowFailure.Signalled` for
//! the Flow client.
//!
//! The limit is a constant for now; it is configuration to come, carried in
//! the emission like the commander's path.

use std::{
    io::{self, Read},
    process::{Child, Command, ExitStatus, Output},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// How long a subprocess run under the state lock may take before it is
/// killed. Two minutes: Matrix Commander restores its store, may sync its
/// keys and upload an image within one call. Configuration to come.
pub const SUBPROCESS_TIME_LIMIT: TimeLimit = TimeLimit(Duration::from_secs(120));

/// How often a running child is asked whether it has ended.
const POLL: Duration = Duration::from_millis(20);

/// The time a subprocess may take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeLimit(pub Duration);

impl Default for TimeLimit {
    fn default() -> Self {
        SUBPROCESS_TIME_LIMIT
    }
}

/// How a bounded run ended.
#[derive(Debug)]
pub enum Bounded {
    /// The child ended within the limit: its status and both outputs.
    Ended(Output),
    /// The limit passed: the child was killed and is gone.
    Expired,
}

impl TimeLimit {
    /// Starts the command with its standard output and standard error piped,
    /// and waits for it within the limit. The command, and every descriptor
    /// it was given, is dropped once the child has started. An error is a
    /// child that did not start.
    pub fn run(self, mut command: Command) -> io::Result<Waiting> {
        let child = command
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        drop(command);
        Ok(Waiting { child, limit: self })
    }
}

/// A started child, to be awaited within its limit.
pub struct Waiting {
    child: Child,
    limit: TimeLimit,
}

impl Waiting {
    /// Reads a pipe to its end on a thread of its own, sending what it held.
    fn gather(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
        let (sender, receiver) = mpsc::channel();
        if let Some(mut pipe) = pipe {
            thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe.read_to_end(&mut bytes);
                let _ = sender.send(bytes);
            });
        } else {
            let _ = sender.send(Vec::new());
        }
        receiver
    }

    /// Awaits the child. Within the limit its outputs are gathered; past it
    /// the child is killed and reaped before this returns. An error is a
    /// child whose end could not be awaited: it is killed and reaped too.
    pub fn wait(mut self) -> io::Result<Bounded> {
        let deadline = Instant::now() + self.limit.0;
        let standard_output = Self::gather(self.child.stdout.take());
        let standard_error = Self::gather(self.child.stderr.take());
        let status = loop {
            match self.child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    self.end()?;
                    return Ok(Bounded::Expired);
                }
                Ok(None) => thread::sleep(POLL),
                Err(error) => {
                    let _ = self.end();
                    return Err(error);
                }
            }
        };
        // A pipe still held by a grandchild is not waited on past the limit.
        let remaining = deadline.saturating_duration_since(Instant::now()).max(POLL);
        let stdout = standard_output.recv_timeout(remaining).unwrap_or_default();
        let stderr = standard_error.recv_timeout(POLL.max(remaining)).unwrap_or_default();
        Ok(Bounded::Ended(Output { status, stdout, stderr }))
    }

    /// Kills the child and waits until it is gone.
    fn end(&mut self) -> io::Result<ExitStatus> {
        match self.child.kill() {
            Ok(()) => {}
            // Already ended: it only waits to be reaped.
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => {}
            Err(error) => return Err(error),
        }
        self.child.wait()
    }
}
