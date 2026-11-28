//! Written by hand: the emit of each emission, the translator's part, here
//! in the same process where the translator program will stand. Provisional:
//! the real calls of Matrix Commander are those { Mind messaging Opus } is
//! landing in the crate communication-commander; until they are taken by
//! git, the emit runs the program the Channel names with arguments of this
//! file's own, and a test names a fake program there.
//!
//! The program is given the homeserver, the room, the thread's root where
//! there is one, and the text. It prints the EventId of what it posted on
//! its standard output and exits 0, or exits otherwise and names its failure
//! on its standard error. A program that dies by a signal gave no outcome:
//! the call may have been made, and the emit panics, which the carrier
//! returns as Unanswered with its emission.

use std::process::Command;

use organic_runtime::Emittable;

use crate::emission::{
    Announcing_Data, PostInThread_Data, PostRoot_Data, PostUnreadable_Data, Posted_Data,
    Posting_Data, Rooted_Data, Rooting_Data, Unposted_Data, Unrooted_Data,
};
use crate::{Channel, Content, EventId, MatrixFailure};

/// One call of the program a Channel names, and what came of it.
struct Call<'a> {
    channel: &'a Channel,
    root: Option<&'a EventId>,
    text: &'a str,
}

impl Call<'_> {
    fn run(&self) -> Result<EventId, MatrixFailure> {
        let mut command = Command::new(&self.channel.commander_path.0);
        command
            .arg("--homeserver")
            .arg(&self.channel.homeserver.0)
            .arg("--room")
            .arg(&self.channel.room.0);
        if let Some(root) = self.root {
            command.arg("--thread").arg(&root.0);
        }
        command.arg("--message").arg(self.text);
        let output = match command.output() {
            Ok(output) => output,
            Err(_) => return Err(MatrixFailure::Unreachable),
        };
        match output.status.code() {
            None => panic!("the program died by a signal; its outcome is unknown"),
            Some(0) => Ok(EventId(
                String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            )),
            Some(_) => Err(Self::failure(&String::from_utf8_lossy(&output.stderr))),
        }
    }

    fn failure(said: &str) -> MatrixFailure {
        match said.trim() {
            "Unreachable" => MatrixFailure::Unreachable,
            "Forbidden" => MatrixFailure::Forbidden,
            "UnknownRoom" => MatrixFailure::UnknownRoom,
            "Encryption" => MatrixFailure::Encryption,
            other => MatrixFailure::Other(other.to_owned()),
        }
    }

    fn text(content: &Content) -> &str {
        match content {
            Content::Text(text) => &text.0,
            Content::Image(file_path) => &file_path.0,
        }
    }
}

impl Emittable for PostRoot_Data {
    type Outcome = Rooting_Data;

    fn emit(&self) -> Rooting_Data {
        let text = format!("{}\n\n{}", self.subject.0, Call::text(&self.content));
        let call = Call {
            channel: &self.channel,
            root: None,
            text: &text,
        };
        match call.run() {
            Ok(event_id) => Rooting_Data::Rooted(Rooted_Data {
                post_id: self.post_id,
                event_id,
            }),
            Err(matrix_failure) => Rooting_Data::Unrooted(Unrooted_Data {
                post_id: self.post_id,
                matrix_failure,
            }),
        }
    }
}

impl Emittable for PostInThread_Data {
    type Outcome = Posting_Data;

    fn emit(&self) -> Posting_Data {
        let call = Call {
            channel: &self.channel,
            root: Some(&self.root.0),
            text: Call::text(&self.content),
        };
        match call.run() {
            Ok(event_id) => Posting_Data::Posted(Posted_Data {
                post_id: self.post_id,
                event_id,
            }),
            Err(matrix_failure) => Posting_Data::Unposted(Unposted_Data {
                post_id: self.post_id,
                matrix_failure,
            }),
        }
    }
}

impl Emittable for PostUnreadable_Data {
    type Outcome = Announcing_Data;

    fn emit(&self) -> Announcing_Data {
        let call = Call {
            channel: &self.0,
            root: None,
            text: "A message to the Communication Nexus could not be read.",
        };
        match call.run() {
            Ok(_) => Announcing_Data::Announced,
            Err(matrix_failure) => Announcing_Data::Unannounced(matrix_failure),
        }
    }
}
