//! The Emission to Matrix: each post is one typed call of Matrix Commander.
//!
//! The channel an emission carries names the commander executable and the room;
//! the sending device's credentials and store are found in the state of the
//! Place the translator was started with. The caller holds the state lock, so
//! no second call runs on the same store.

use std::{
    ffi::OsString,
    io::{ErrorKind, Write},
    os::unix::process::ExitStatusExt,
    path::PathBuf,
    process::{Command, ExitStatus, Stdio},
};

use messenger_core::{
    Channel, Content, MatrixFailure, RoomId, ThreadId,
    emission::{
        Announcing_Data, PostInThread_Data, PostRoot_Data, PostUnreadable_Data, Posting_Data,
        Rooting_Data,
    },
    operations::Emitting,
};
use serde_json::{Value, json};

use crate::{flow_client::FlowClient, state::StateDirectory};

/// What a failure says when the commander may have posted before it failed.
pub const MAY_HAVE_POSTED: &str = "the post may have been made";

/// The words posted at room level when a message could not be read. Tentative.
pub const UNREADABLE_NOTICE: &str = "A message could not be read; please say it again.";

/// The words a refused image carries. Images follow later.
pub const IMAGE_REFUSED: &str = "images are not yet posted by the commander";

/// One argument of Matrix Commander, each a flag and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Argument {
    Credentials(PathBuf),
    Store(PathBuf),
    Room(RoomId),
    Message(String),
    /// A Matrix JSON event, read from standard input.
    EventFromStandardInput,
    PrintEventId,
    JsonOutput,
}

impl Argument {
    pub fn words(&self) -> Vec<OsString> {
        match self {
            Self::Credentials(path) => vec!["-c".into(), path.clone().into_os_string()],
            Self::Store(path) => vec!["-s".into(), path.clone().into_os_string()],
            Self::Room(room) => vec!["-r".into(), room.0.clone().into()],
            Self::Message(text) => vec!["-m".into(), text.clone().into()],
            Self::EventFromStandardInput => vec!["-e".into(), "-".into()],
            Self::PrintEventId => vec!["--print-event-id".into()],
            Self::JsonOutput => vec!["-o".into(), "json".into()],
        }
    }
}

/// A command line as a typed value: the program, its arguments and what it is
/// told on standard input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommanderCall {
    pub program: PathBuf,
    pub arguments: Vec<Argument>,
    pub standard_input: Option<String>,
}

/// What a call left: its two output streams and how it ended.
struct Ended {
    standard_output: String,
    standard_error: String,
    status: ExitStatus,
}

impl CommanderCall {
    pub fn words(&self) -> Vec<OsString> {
        self.arguments.iter().flat_map(Argument::words).collect()
    }

    fn run(&self) -> Result<Ended, MatrixFailure> {
        let mut child = Command::new(&self.program)
            .args(self.words())
            .stdin(if self.standard_input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                MatrixFailure::Other(format!(
                    "the commander {} did not start: {error}",
                    self.program.display()
                ))
            })?;
        if let (Some(input), Some(mut pipe)) = (&self.standard_input, child.stdin.take()) {
            // A commander that ended before reading breaks the pipe; its exit
            // status says why.
            match pipe.write_all(input.as_bytes()) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::BrokenPipe => {}
                Err(error) => {
                    return Err(MatrixFailure::Other(format!(
                        "the commander's input could not be written: {error}"
                    )));
                }
            }
        }
        let output = child.wait_with_output().map_err(|error| {
            MatrixFailure::Other(format!("the commander's end could not be awaited: {error}"))
        })?;
        Ok(Ended {
            standard_output: String::from_utf8_lossy(&output.stdout).into_owned(),
            standard_error: String::from_utf8_lossy(&output.stderr).into_owned(),
            status: output.status,
        })
    }

    /// The standard output of a call that ended with status 0.
    ///
    /// Killed by a signal, the commander has no exit status and may have
    /// posted: that failure says so. Ending with a status other than 0 is a
    /// failure in which Matrix Commander raised its send error before it ended.
    fn standard_output(&self) -> Result<String, MatrixFailure> {
        let ended = self.run()?;
        match (ended.status.code(), ended.status.signal()) {
            (Some(0), _) => Ok(ended.standard_output),
            (Some(code), _) => Err(MatrixFailure::Other(format!(
                "the commander exited with status {code}: {}",
                ended.standard_error.trim()
            ))),
            (None, signal) => Err(MatrixFailure::Other(format!(
                "{MAY_HAVE_POSTED}: the commander was killed by signal {}",
                signal.map_or_else(|| "unknown".to_owned(), |number| number.to_string())
            ))),
        }
    }

    /// The event id of the post, from the first output line that is a JSON
    /// object carrying one. Status 0 without one leaves the post possibly made.
    fn posted_event_id(&self) -> Result<String, MatrixFailure> {
        let output = self.standard_output()?;
        event_id(&output).ok_or_else(|| {
            MatrixFailure::Other(format!(
                "{MAY_HAVE_POSTED}: the commander ended with status 0 and printed no event id"
            ))
        })
    }
}

/// The event id in Matrix Commander's JSON output, one object to a line.
pub fn event_id(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        match serde_json::from_str::<Value>(line.trim()).ok()? {
            Value::Object(object) => object.get("event_id")?.as_str().map(str::to_owned),
            _ => None,
        }
    })
}

/// The Matrix JSON event that posts `text` in the thread rooted at `thread`.
pub fn thread_event(thread: &ThreadId, text: &str) -> String {
    json!({
        "type": "m.room.message",
        "content": {
            "msgtype": "m.text",
            "body": text,
            "m.relates_to": { "rel_type": "m.thread", "event_id": thread.0 },
        },
    })
    .to_string()
}

/// The words of a root post: the subject on the first line, then the content.
pub fn root_text(subject: &str, text: &str) -> String {
    format!("{subject}\n{text}")
}

/// The Emission of the communication translator.
pub struct Commander {
    credentials: PathBuf,
    store: PathBuf,
    flow_client: FlowClient,
}

impl Commander {
    pub fn new(state: &StateDirectory) -> Self {
        Self {
            credentials: state.credentials_path(),
            store: state.store_path(),
            flow_client: FlowClient,
        }
    }

    /// The call every post begins with: the sending device and the room.
    fn call(&self, channel: &Channel, rest: Vec<Argument>, standard_input: Option<String>) -> CommanderCall {
        let mut arguments = vec![
            Argument::Credentials(self.credentials.clone()),
            Argument::Store(self.store.clone()),
            Argument::Room(channel.room_id.clone()),
        ];
        arguments.extend(rest);
        CommanderCall {
            program: PathBuf::from(&channel.commander_path.0),
            arguments,
            standard_input,
        }
    }

    /// The text of a content, which only text is.
    fn text(content: &Content) -> Result<&str, MatrixFailure> {
        match content {
            Content::Text(text) => Ok(&text.0),
            Content::Image(_) => Err(MatrixFailure::Other(IMAGE_REFUSED.to_owned())),
        }
    }
}

impl Emitting for Commander {
    async fn post_root(&mut self, request: PostRoot_Data) -> Rooting_Data {
        let words = match Self::text(&request.content) {
            Ok(text) => root_text(&request.subject.0, text),
            Err(failure) => return Rooting_Data::Unrooted(failure),
        };
        let call = self.call(
            &request.channel,
            vec![Argument::Message(words), Argument::PrintEventId, Argument::JsonOutput],
            None,
        );
        match call.posted_event_id() {
            Ok(event_id) => Rooting_Data::Rooted(ThreadId(event_id)),
            Err(failure) => Rooting_Data::Unrooted(failure),
        }
    }

    async fn post_in_thread(&mut self, request: PostInThread_Data) -> Posting_Data {
        let text = match Self::text(&request.content) {
            Ok(text) => text,
            Err(failure) => return Posting_Data::Unposted(failure),
        };
        let call = self.call(
            &request.channel,
            vec![Argument::EventFromStandardInput, Argument::PrintEventId, Argument::JsonOutput],
            Some(thread_event(&request.thread_id, text)),
        );
        match call.posted_event_id() {
            Ok(_) => Posting_Data::Posted,
            Err(failure) => Posting_Data::Unposted(failure),
        }
    }

    async fn deliver(&mut self, request: messenger_core::emission::Deliver_Data) -> messenger_core::emission::Delivery_Data {
        self.flow_client.deliver(request)
    }

    async fn post_unreadable(&mut self, request: PostUnreadable_Data) -> Announcing_Data {
        let call = self.call(
            &request.channel,
            vec![Argument::Message(UNREADABLE_NOTICE.to_owned())],
            None,
        );
        match call.standard_output() {
            Ok(_) => Announcing_Data::Posted,
            Err(failure) => Announcing_Data::Unposted(failure),
        }
    }
}
