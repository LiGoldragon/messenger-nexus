//! The Emission to Matrix: each post is one typed call of Matrix Commander.
//!
//! The channel an emission carries names the commander executable and the room;
//! the sending device's credentials and store are found in the state of the
//! Place the translator was started with. The caller holds the state lock, so
//! no second call runs on the same store.
//!
//! An image is two calls: an encrypted upload, which prints its content URI
//! and decryption keys, then the `m.image` event carrying them, at the root or
//! with the thread relation.

use std::{
    ffi::OsString,
    io::{ErrorKind, Write},
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use messenger_core::{
    Channel, Content, FilePath, MatrixFailure, RoomId, Subject, ThreadId,
    emission::{
        Announcing_Data, PostInThread_Data, PostRoot_Data, PostUnreadable_Data, Posting_Data,
        Rooting_Data,
    },
    operations::Emitting,
};
use serde_json::{Map, Value, json};

use crate::{flow_client::FlowClient, state::StateDirectory};

/// What a failure says when the commander may have posted before it failed.
pub const MAY_HAVE_POSTED: &str = "the post may have been made";

/// The words posted at room level when a message could not be read. Tentative.
pub const UNREADABLE_NOTICE: &str = "A message could not be read; please say it again.";

/// One argument of Matrix Commander, each a flag and its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Argument {
    Credentials(PathBuf),
    Store(PathBuf),
    Room(RoomId),
    Message(String),
    /// A Matrix JSON event, read from standard input.
    EventFromStandardInput,
    /// A file uploaded to the content repository, encrypted: Matrix Commander
    /// encrypts every upload unless it is told `--plain`.
    Upload(PathBuf),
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
            Self::Upload(path) => vec!["--upload".into(), path.clone().into_os_string()],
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

    /// The content URI and decryption keys of an upload. Nothing is posted by
    /// an upload, so a failure here leaves the room as it was.
    fn uploaded(&self) -> Result<Upload, MatrixFailure> {
        let output = self.standard_output()?;
        Upload::from_output(&output).ok_or_else(|| {
            MatrixFailure::Other(
                "the commander ended its upload with status 0 and printed no content URI and decryption keys"
                    .to_owned(),
            )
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

/// An image's media type, known by the extension of its file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageType {
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "gif" => Some(Self::Gif),
            "webp" => Some(Self::Webp),
            _ => None,
        }
    }

    pub fn mimetype(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }
}

/// An image file to be posted: its path, its media type and its size in bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub path: PathBuf,
    pub image_type: ImageType,
    pub size: u64,
}

impl Image {
    /// The image at a path, read before anything is uploaded.
    pub fn read(path: &FilePath) -> Result<Self, MatrixFailure> {
        let path = PathBuf::from(&path.0);
        let image_type = ImageType::of(&path).ok_or_else(|| {
            MatrixFailure::Other(format!(
                "{} is not a png, jpeg, gif or webp image",
                path.display()
            ))
        })?;
        let metadata = std::fs::metadata(&path).map_err(|error| {
            MatrixFailure::Other(format!("the image {} could not be read: {error}", path.display()))
        })?;
        if !metadata.is_file() {
            return Err(MatrixFailure::Other(format!("the image {} is not a file", path.display())));
        }
        Ok(Self { path, image_type, size: metadata.len() })
    }

    pub fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// What an encrypted upload leaves: the content URI and the keys that decrypt
/// what it holds (`v`, `key`, `iv`, `hashes`).
#[derive(Clone, Debug, PartialEq)]
pub struct Upload {
    pub content_uri: String,
    pub decryption: Map<String, Value>,
}

impl Upload {
    /// The upload in Matrix Commander's JSON output: the first line that is an
    /// object carrying `content_uri` and an object `decryption_dict`.
    pub fn from_output(output: &str) -> Option<Self> {
        output.lines().find_map(|line| {
            let Value::Object(object) = serde_json::from_str::<Value>(line.trim()).ok()? else {
                return None;
            };
            Some(Self {
                content_uri: object.get("content_uri")?.as_str()?.to_owned(),
                decryption: object.get("decryption_dict")?.as_object()?.clone(),
            })
        })
    }

    /// The encrypted file of an `m.image`: the decryption keys and the URL.
    pub fn encrypted_file(&self) -> Value {
        let mut file = self.decryption.clone();
        file.insert("url".to_owned(), Value::String(self.content_uri.clone()));
        Value::Object(file)
    }
}

/// Where an image is posted: as the root of a new thread, captioned by its
/// subject, or in the thread rooted at an event.
#[derive(Clone, Copy, Debug)]
pub enum ImagePlace<'a> {
    Root(&'a Subject),
    InThread(&'a ThreadId),
}

/// The Matrix JSON event that posts an uploaded image. At the root the subject
/// is the body, a caption beside the file name; in a thread the body is the
/// file name and the event carries the thread relation.
pub fn image_event(upload: &Upload, image: &Image, place: ImagePlace<'_>) -> String {
    let file_name = image.file_name();
    let mut content = json!({
        "msgtype": "m.image",
        "body": file_name,
        "filename": file_name,
        "info": { "mimetype": image.image_type.mimetype(), "size": image.size },
        "file": upload.encrypted_file(),
    });
    match place {
        ImagePlace::Root(subject) => {
            content["body"] = Value::String(subject.0.clone());
        }
        ImagePlace::InThread(thread) => {
            content["m.relates_to"] = json!({ "rel_type": "m.thread", "event_id": thread.0 });
        }
    }
    json!({ "type": "m.room.message", "content": content }).to_string()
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

    /// The call every use of the device begins with: its credentials and store.
    fn device_call(&self, channel: &Channel, rest: Vec<Argument>, standard_input: Option<String>) -> CommanderCall {
        let mut arguments = vec![
            Argument::Credentials(self.credentials.clone()),
            Argument::Store(self.store.clone()),
        ];
        arguments.extend(rest);
        CommanderCall {
            program: PathBuf::from(&channel.commander_path.0),
            arguments,
            standard_input,
        }
    }

    /// The call every post begins with: the sending device and the room.
    fn call(&self, channel: &Channel, rest: Vec<Argument>, standard_input: Option<String>) -> CommanderCall {
        let mut arguments = vec![Argument::Room(channel.room_id.clone())];
        arguments.extend(rest);
        self.device_call(channel, arguments, standard_input)
    }

    /// The call that posts one Matrix JSON event and prints its id.
    fn event_call(&self, channel: &Channel, event: String) -> CommanderCall {
        self.call(
            channel,
            vec![Argument::EventFromStandardInput, Argument::PrintEventId, Argument::JsonOutput],
            Some(event),
        )
    }

    /// Posts an image in two calls: the encrypted upload, then the `m.image`
    /// event that carries its URI and keys. Its event id is returned.
    fn post_image(&self, channel: &Channel, path: &FilePath, place: ImagePlace<'_>) -> Result<String, MatrixFailure> {
        let image = Image::read(path)?;
        let upload = self
            .device_call(
                channel,
                vec![Argument::Upload(image.path.clone()), Argument::JsonOutput],
                None,
            )
            .uploaded()?;
        self.event_call(channel, image_event(&upload, &image, place))
            .posted_event_id()
    }
}

impl Emitting for Commander {
    async fn post_root(&mut self, request: PostRoot_Data) -> Rooting_Data {
        let posted = match &request.content {
            Content::Text(text) => self
                .call(
                    &request.channel,
                    vec![
                        Argument::Message(root_text(&request.subject.0, &text.0)),
                        Argument::PrintEventId,
                        Argument::JsonOutput,
                    ],
                    None,
                )
                .posted_event_id(),
            Content::Image(path) => {
                self.post_image(&request.channel, path, ImagePlace::Root(&request.subject))
            }
        };
        match posted {
            Ok(event_id) => Rooting_Data::Rooted(ThreadId(event_id)),
            Err(failure) => Rooting_Data::Unrooted(failure),
        }
    }

    async fn post_in_thread(&mut self, request: PostInThread_Data) -> Posting_Data {
        let posted = match &request.content {
            Content::Text(text) => self
                .event_call(&request.channel, thread_event(&request.thread_id, &text.0))
                .posted_event_id(),
            Content::Image(path) => {
                self.post_image(&request.channel, path, ImagePlace::InThread(&request.thread_id))
            }
        };
        match posted {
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
