//! The edge to the flows: one run of the Flow client per heard message.
//!
//! This is the one place the communication translator speaks to the Flow Nexus.
//! When the edge becomes the Flow Nexus's own Signal, `FlowClient::deliver` is
//! replaced and nothing else changes. The emission carries the client's path;
//! the translator keeps none.
//!
//! The edge is still text. The Send request and its replies (`SendRequest`,
//! `SendAccepted.VisibleSendAcceptance`, `SendRefused.VisibleRefusal`,
//! `Failed.VisibleSendFailure`) are signal-flow's, not flow-ethos's at the rev
//! this workspace pins, so the reply is read here by its heads, and a reply
//! that is none of them, or none at all, is reported as `Unrecognised` with
//! what came back: never taken as delivered.

use std::process::{Command, Stdio};

use datom_codec::{Datom, Datomizable, Form};
use messenger_core::{
    ExitStatus, FlowFailure,
    emission::{About, Deliver_Data, Delivery_Data},
};
use protos::{Protosizable, Textualizable};

use crate::time_limit::{Bounded, TimeLimit, Waiting};

/// What a message heard outside every thread is said to be about. Tentative.
pub const OUTSIDE_ANY_THREAD: &str = "outside any thread";

/// The head of the reply to an admitted Send, then the delivery states it can
/// carry: those where the message goes on toward its recipient, and those
/// where it never reaches it.
const ACCEPTED_HEAD: &str = "SendAccepted";
const ONGOING_STATES: [&str; 7] = [
    "Queued",
    "Attempting",
    "Retryable",
    "Uncertain",
    "Delivered",
    "Read",
    "Archived",
];
const ENDED_STATES: [&str; 2] = ["Failed", "Withdrawn"];

/// The heads of the replies to a Send Flow refused or failed; the client
/// prints the reply and still exits 0.
const REFUSAL_HEADS: [&str; 2] = ["SendRefused", "Failed"];

/// A Flow client's reply on status 0, as read by its heads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Admitted, and going on toward the recipient.
    Accepted,
    /// Refused, failed, or admitted in a state that never reaches it.
    Refused,
    /// Empty, or no Send reply Flow gives.
    Unrecognised,
}

impl Reply {
    /// The name at the head of a datom: up to its first `.`, space, brace or
    /// bracket.
    fn head(text: &str) -> &str {
        let end = text
            .find(|character: char| {
                character == '.' || character.is_whitespace() || "{}[]".contains(character)
            })
            .unwrap_or(text.len());
        &text[..end]
    }

    pub fn read(reply: &str) -> Self {
        let head = Self::head(reply);
        if REFUSAL_HEADS.contains(&head) {
            Self::Refused
        } else if head == ACCEPTED_HEAD {
            Self::acceptance(&reply[head.len()..])
        } else {
            Self::Unrecognised
        }
    }

    /// `.{ RequestId DeliveryCursor VisibleDeliveryState }`, after the head.
    fn acceptance(body: &str) -> Self {
        let Some(inner) = body
            .strip_prefix(".{")
            .and_then(|rest| rest.trim_end().strip_suffix('}'))
        else {
            return Self::Unrecognised;
        };
        let mut fields = inner.split_whitespace();
        let request_id = fields.next().unwrap_or_default();
        let cursor = fields.next().unwrap_or_default();
        let state = Self::head(fields.next().unwrap_or_default());
        let request_id_reads = request_id.len() == 4
            && request_id
                .chars()
                .all(|character| character.is_ascii_digit() || character.is_ascii_lowercase());
        if !request_id_reads || cursor.parse::<i64>().is_err() {
            Self::Unrecognised
        } else if ONGOING_STATES.contains(&state) {
            Self::Accepted
        } else if ENDED_STATES.contains(&state) {
            Self::Refused
        } else {
            Self::Unrecognised
        }
    }
}

/// The Flow client's edge, each run bounded by its time limit.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlowClient {
    time_limit: TimeLimit,
}

impl FlowClient {
    pub fn new(time_limit: TimeLimit) -> Self {
        Self { time_limit }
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
        let address = request
            .address
            .datomize(Vec::new())
            .protosize()
            .textualize();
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

    /// Runs the client within its time limit. Past it the client is killed
    /// and awaited: the Send may have been admitted, and the end is
    /// `Signalled`, as for any client a signal ended.
    pub fn deliver(&self, request: Deliver_Data) -> Delivery_Data {
        let mut command = Command::new(&request.flow_client_path.0);
        command.arg(Self::argument(&request)).stdin(Stdio::null());
        let output = match self.time_limit.run(command).map(Waiting::wait) {
            Err(error) => Err(error),
            Ok(Ok(Bounded::Ended(output))) => Ok(output),
            Ok(Ok(Bounded::Expired) | Err(_)) => {
                return Delivery_Data::Undelivered(FlowFailure::Signalled);
            }
        };
        match output {
            Err(error) => Delivery_Data::Undelivered(FlowFailure::Unstarted(error.to_string())),
            Ok(output) if !output.status.success() => {
                Delivery_Data::Undelivered(match output.status.code() {
                    Some(code) => FlowFailure::Exited(ExitStatus(i64::from(code))),
                    None => FlowFailure::Signalled,
                })
            }
            Ok(output) => {
                let reply = String::from_utf8_lossy(&output.stdout);
                let reply = reply.trim().to_owned();
                match Reply::read(&reply) {
                    Reply::Accepted => Delivery_Data::Delivered,
                    Reply::Refused => Delivery_Data::Undelivered(FlowFailure::Refused(reply)),
                    Reply::Unrecognised => {
                        Delivery_Data::Undelivered(FlowFailure::Unrecognised(reply))
                    }
                }
            }
        }
    }
}
