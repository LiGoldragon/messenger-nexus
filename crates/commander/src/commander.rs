//! The Emission to Matrix: each post is one typed call of Matrix Commander.
//!
//! The channel an emission carries names the commander executable and the room;
//! the sending device's credentials and store are found in the state of the
//! Place the translator was started with. The caller holds the state lock, so
//! no second call runs on the same store, and the commander is given the locked
//! file as its standard input, so it holds the lock to its own end.
//!
//! Every value is passed joined to its long option, `--message=<text>`: a value
//! that begins with `-` is then never read as an option.
//!
//! An image is two calls: an encrypted upload, which prints its content URI
//! and decryption keys, then the `m.image` event carrying them, at the root or
//! with the thread relation.

use std::{
    ffi::OsString,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};

use messenger_core::{
    Channel, Content, EventId, FilePath, MatrixFailure, RoomId, Subject, ThreadId,
    emission::{
        Announcing_Data, PostInThread_Data, PostRoot_Data, PostUnreadable_Data, Posting_Data,
        Rooting_Data,
    },
    operations::Emitting,
};
use nexus::Unobserved;
use serde_json::{Map, Value, json};

use crate::{flow_client::FlowClient, lock::StateLock, state::StateDirectory};

/// The words posted at room level when a message could not be read. Tentative.
pub const UNREADABLE_NOTICE: &str = "A message could not be read; please say it again.";

/// One argument of Matrix Commander: one word, a long option joined by `=` to
/// its value where it has one.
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
    pub fn word(&self) -> OsString {
        match self {
            Self::Credentials(path) => Self::joined("--credentials", path.as_os_str()),
            Self::Store(path) => Self::joined("--store", path.as_os_str()),
            Self::Room(room) => Self::joined("--room", room.0.as_ref()),
            Self::Message(text) => Self::joined("--message", text.as_ref()),
            Self::EventFromStandardInput => Self::joined("--event", "-".as_ref()),
            Self::Upload(path) => Self::joined("--upload", path.as_os_str()),
            Self::PrintEventId => "--print-event-id".into(),
            Self::JsonOutput => Self::joined("--output", "json".as_ref()),
        }
    }

    /// `--option=value`: argparse takes all after the `=` as the value.
    fn joined(option: &str, value: &std::ffi::OsStr) -> OsString {
        let mut word = OsString::from(option);
        word.push("=");
        word.push(value);
        word
    }
}

/// A command line as a typed value: the program, its arguments and what it is
/// told on standard input, which is the locked file holding it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommanderCall {
    pub program: PathBuf,
    pub arguments: Vec<Argument>,
    pub standard_input: Option<String>,
}

/// How a call ends that leaves no post to show: Matrix Commander's own failure,
/// in which nothing was posted, or Unobserved, its outcome never seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfinished {
    Failed(MatrixFailure),
    Unobserved(Unobserved),
}

impl From<MatrixFailure> for Unfinished {
    fn from(failure: MatrixFailure) -> Self {
        Self::Failed(failure)
    }
}

impl From<Unfinished> for Rooting_Data {
    fn from(unfinished: Unfinished) -> Self {
        match unfinished {
            Unfinished::Failed(failure) => Self::Unrooted(failure),
            Unfinished::Unobserved(unobserved) => Self::Unobserved(unobserved),
        }
    }
}

impl From<Unfinished> for Posting_Data {
    fn from(unfinished: Unfinished) -> Self {
        match unfinished {
            Unfinished::Failed(failure) => Self::Unposted(failure),
            Unfinished::Unobserved(unobserved) => Self::Unobserved(unobserved),
        }
    }
}

impl From<Unfinished> for Announcing_Data {
    fn from(unfinished: Unfinished) -> Self {
        match unfinished {
            Unfinished::Failed(failure) => Self::Unposted(failure),
            Unfinished::Unobserved(unobserved) => Self::Unobserved(unobserved),
        }
    }
}

/// What a call left: its two output streams and how it ended.
struct Ended {
    standard_output: String,
    standard_error: String,
    status: ExitStatus,
}

impl CommanderCall {
    pub fn words(&self) -> Vec<OsString> {
        self.arguments.iter().map(Argument::word).collect()
    }

    /// Runs the call with the locked file as its standard input: the commander
    /// holds the lock until it ends, whether or not this process outlives it.
    ///
    /// A commander that did not start is its own failure, Unstarted, carrying
    /// the cause: nothing was posted. One whose end could not be awaited may
    /// have posted: Unanswered.
    fn run(&self, lock: &StateLock) -> Result<Ended, Unfinished> {
        let input = lock
            .standard_input(self.standard_input.as_deref().unwrap_or_default())
            .map_err(|error| {
                MatrixFailure::Other(format!("the commander's input could not be written: {error}"))
            })?;
        let child = Command::new(&self.program)
            .args(self.words())
            .stdin(Stdio::from(input))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                MatrixFailure::Unstarted(format!("{}: {error}", self.program.display()))
            })?;
        let output = child
            .wait_with_output()
            .map_err(|_| Unfinished::Unobserved(Unobserved::Unanswered))?;
        // What it was told has been read; emptying the file only keeps it off
        // the disk, and the call's end stands whether or not that succeeds.
        let _ = lock.empty();
        Ok(Ended {
            standard_output: String::from_utf8_lossy(&output.stdout).into_owned(),
            standard_error: String::from_utf8_lossy(&output.stderr).into_owned(),
            status: output.status,
        })
    }

    /// The standard output of the call, if it ended with status 0.
    fn standard_output(&self, lock: &StateLock) -> Result<String, Unfinished> {
        self.run(lock)?.standard_output()
    }

    /// The event id of the post, from the first output line that is a JSON
    /// object carrying one. Matrix Commander prints it only once the post is
    /// made, so a printed event id is the post's, however the call then ended.
    /// Without one, status 0 or a kill leaves the post possibly made:
    /// Unanswered.
    fn posted_event_id(&self, lock: &StateLock) -> Result<EventId, Unfinished> {
        let ended = self.run(lock)?;
        match event_id(&ended.standard_output) {
            Some(event_id) => Ok(EventId(event_id)),
            None => {
                ended.standard_output()?;
                Err(Unfinished::Unobserved(Unobserved::Unanswered))
            }
        }
    }

    /// The content URI and decryption keys of an upload. Nothing is posted by
    /// an upload, so a failure here leaves the room as it was.
    fn uploaded(&self, lock: &StateLock) -> Result<Upload, Unfinished> {
        let output = self.standard_output(lock)?;
        Upload::from_output(&output).ok_or_else(|| {
            Unfinished::Failed(MatrixFailure::Other(
                "the commander ended its upload with status 0 and printed no content URI and decryption keys"
                    .to_owned(),
            ))
        })
    }
}

impl Ended {
    /// How the call ended, in words: its exit status and what it said on
    /// standard error, or the signal that killed it.
    fn end(&self) -> String {
        match (self.status.code(), self.status.signal()) {
            (Some(code), _) => format!(
                "exited with status {code}: {}",
                self.standard_error.trim()
            ),
            (None, signal) => format!(
                "was killed by signal {}",
                signal.map_or_else(|| "unknown".to_owned(), |number| number.to_string())
            ),
        }
    }

    /// The standard output of a call that ended with status 0.
    ///
    /// Killed by a signal, the commander has no exit status and may have
    /// posted: Unanswered. Ending with a status other than 0 is a failure in
    /// which Matrix Commander raised its send error before it ended.
    fn standard_output(self) -> Result<String, Unfinished> {
        match self.status.code() {
            Some(0) => Ok(self.standard_output),
            Some(_) => Err(MatrixFailure::Other(format!("the commander {}", self.end())).into()),
            None => Err(Unfinished::Unobserved(Unobserved::Unanswered)),
        }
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

/// The Emission of the communication translator, under the lock over the state.
pub struct Commander<'lock> {
    credentials: PathBuf,
    store: PathBuf,
    lock: &'lock StateLock,
    flow_client: FlowClient,
}

impl<'lock> Commander<'lock> {
    pub fn new(state: &StateDirectory, lock: &'lock StateLock) -> Self {
        Self {
            credentials: state.credentials_path(),
            store: state.store_path(),
            lock,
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
    fn post_image(&self, channel: &Channel, path: &FilePath, place: ImagePlace<'_>) -> Result<EventId, Unfinished> {
        let image = Image::read(path)?;
        let upload = self
            .device_call(
                channel,
                vec![Argument::Upload(image.path.clone()), Argument::JsonOutput],
                None,
            )
            .uploaded(self.lock)?;
        self.event_call(channel, image_event(&upload, &image, place))
            .posted_event_id(self.lock)
    }
}

impl Emitting for Commander<'_> {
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
                .posted_event_id(self.lock),
            Content::Image(path) => {
                self.post_image(&request.channel, path, ImagePlace::Root(&request.subject))
            }
        };
        match posted {
            Ok(EventId(event_id)) => Rooting_Data::Rooted(ThreadId(event_id)),
            Err(unfinished) => unfinished.into(),
        }
    }

    async fn post_in_thread(&mut self, request: PostInThread_Data) -> Posting_Data {
        let posted = match &request.content {
            Content::Text(text) => self
                .event_call(&request.channel, thread_event(&request.thread_id, &text.0))
                .posted_event_id(self.lock),
            Content::Image(path) => {
                self.post_image(&request.channel, path, ImagePlace::InThread(&request.thread_id))
            }
        };
        match posted {
            Ok(event_id) => Posting_Data::Posted(event_id),
            Err(unfinished) => unfinished.into(),
        }
    }

    async fn deliver(&mut self, request: messenger_core::emission::Deliver_Data) -> messenger_core::emission::Delivery_Data {
        self.flow_client.deliver(request)
    }

    async fn post_unreadable(&mut self, request: PostUnreadable_Data) -> Announcing_Data {
        let call = self.call(
            &request.channel,
            vec![
                Argument::Message(UNREADABLE_NOTICE.to_owned()),
                Argument::PrintEventId,
                Argument::JsonOutput,
            ],
            None,
        );
        match call.posted_event_id(self.lock) {
            Ok(event_id) => Announcing_Data::Posted(event_id),
            Err(unfinished) => unfinished.into(),
        }
    }
}
