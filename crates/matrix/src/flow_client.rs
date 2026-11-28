//! The edge to the flows: one run of the Flow client per heard message.
//!
//! This is the one place the Messenger speaks to the Flow Nexus. When the edge
//! becomes the Flow Nexus's own Signal, `FlowClient::deliver` is replaced and
//! nothing else changes.

use std::path::PathBuf;

use datom_codec::{Datom, Datomizable, Form};
use messenger_core::{
    FlowClientPath, FlowFailure,
    emission::{About, Deliver_Data, Delivery_Data},
};
use protos::{Protosizable, Textualizable};
use tokio::process::Command;

/// What a message heard outside every thread is said to be about. Tentative
/// wording, held here and not in the core.
pub const OUTSIDE_ANY_THREAD: &str = "outside any thread";

/// The words a Flow reply begins with when Flow refused the send; the client
/// prints the reply and still exits 0.
const REFUSAL_HEADS: [&str; 2] = ["SendRefused", "Failed"];

pub struct FlowClient {
    path: PathBuf,
}

impl FlowClient {
    pub fn new(path: FlowClientPath) -> Self {
        Self {
            path: PathBuf::from(path.0),
        }
    }

    /// A string as datom text: always in guillemets, escaped by the codec.
    fn guillemets(content: &str) -> String {
        Datom {
            path: Vec::new(),
            form: Form::String(content.to_owned()),
        }
        .protosize()
        .textualize()
    }

    /// The one argument: a MiddleAbrupt Living message, never Soft, to the
    /// address, about the subject or about nothing, saying the text.
    pub fn argument(request: &Deliver_Data) -> String {
        let address = request.address.datomize(Vec::new()).protosize().textualize();
        let about = match &request.about {
            About::Subject(subject) => subject.0.as_str(),
            About::Outside => OUTSIDE_ANY_THREAD,
        };
        format!(
            "Send.{{ {address} MiddleAbrupt.Living.{{ {} {} }} }}",
            Self::guillemets(about),
            Self::guillemets(&request.text.0),
        )
    }

    pub async fn deliver(&self, request: Deliver_Data) -> Delivery_Data {
        let output = Command::new(&self.path)
            .arg(Self::argument(&request))
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output()
            .await;
        match output {
            Err(error) => Delivery_Data::Undelivered(FlowFailure::Unstarted(error.to_string())),
            Ok(output) if !output.status.success() => {
                Delivery_Data::Undelivered(match output.status.code() {
                    Some(code) => FlowFailure::Exited(messenger_core::ExitStatus(i64::from(code))),
                    None => FlowFailure::Signalled,
                })
            }
            Ok(output) => {
                let reply = String::from_utf8_lossy(&output.stdout);
                let reply = reply.trim();
                if REFUSAL_HEADS.iter().any(|head| reply.starts_with(head)) {
                    Delivery_Data::Undelivered(FlowFailure::Refused(reply.to_owned()))
                } else {
                    Delivery_Data::Delivered
                }
            }
        }
    }
}
