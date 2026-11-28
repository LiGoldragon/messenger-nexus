//! The edge to the flows: one run of the Flow client per heard message.
//!
//! This is the one place the communication translator speaks to the Flow Nexus.
//! The emission carries the client's path; the translator keeps none.
//!
//! The edge is typed both ways by signal-flow. The argument is a signal-flow
//! `Input`, a `Send` of the living's words as its `Living.{ Context Verbatim }`,
//! written by the datom codec; the reply the client prints is decoded as a
//! signal-flow `Output`. A reply that does not decode, or decodes to no Send
//! reply, is `Unrecognised` with what came back: never taken as delivered.

use std::process::{Command, Stdio};

use datom_codec::{Actualizing, Budget, Datomizable, Path, Potential};
use messenger_core::{
    ExitStatus, FlowFailure,
    emission::{About, Deliver_Data, Delivery_Data},
};
use protos::{Compactable, Protosizable, ReaderBudget};
use signal_flow::{
    Context, Input, Output, SendRequest, SendableMessage, SendableRequest,
    SendableRequest_Living_Data, Verbatim, VisibleDeliveryState, VisibleSendAcceptance,
};

use crate::time_limit::{Bounded, TimeLimit, Waiting};

/// What a message heard outside every thread is said to be about. Tentative.
pub const OUTSIDE_ANY_THREAD: &str = "outside any thread";

/// The most a reply is read for; a Send reply is one short datom.
const READING_LIMIT: usize = 65_536;

/// A Flow client's reply on status 0, decoded as signal-flow's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Admitted, and going on toward the recipient.
    Accepted(VisibleSendAcceptance),
    /// Refused, failed, or admitted in a state that never reaches it.
    Refused(Box<Output>),
    /// Undecodable, empty, or no Send reply.
    Unrecognised,
}

impl Reply {
    /// The reply text decoded as one signal-flow `Output`.
    fn decode(text: &str) -> Option<Output> {
        let mut budget = Budget {
            remaining: READING_LIMIT as i64,
            reader: ReaderBudget::try_from(READING_LIMIT).ok()?,
            depth: 0,
            maximum_depth: 1_024,
        };
        Potential::<Output>::from(text).actualize(&mut budget).ok()
    }

    pub fn read(text: &str) -> Self {
        match Self::decode(text) {
            Some(Output::SendAccepted(acceptance)) => match acceptance.visible_delivery_state {
                VisibleDeliveryState::Queued
                | VisibleDeliveryState::Attempting
                | VisibleDeliveryState::Retryable(_)
                | VisibleDeliveryState::Uncertain
                | VisibleDeliveryState::Delivered
                | VisibleDeliveryState::Read
                | VisibleDeliveryState::Archived => Self::Accepted(acceptance),
                VisibleDeliveryState::Failed(_)
                | VisibleDeliveryState::Withdrawn
                | VisibleDeliveryState::Abandoned => {
                    Self::Refused(Box::new(Output::SendAccepted(acceptance)))
                }
            },
            Some(reply @ (Output::SendRefused(_) | Output::Failed(_))) => {
                Self::Refused(Box::new(reply))
            }
            Some(_) | None => Self::Unrecognised,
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

    /// The Send: a MiddleAbrupt Living message, never Soft, to the address;
    /// its Context what the words were about, its Verbatim his words.
    pub fn request(request: &Deliver_Data) -> Input {
        let context = match &request.about {
            About::Subject(subject) => subject.0.clone(),
            About::Outside => OUTSIDE_ANY_THREAD.to_owned(),
        };
        Input::Send(SendRequest {
            address: request.address.clone(),
            sendable_message: SendableMessage::MiddleAbrupt(SendableRequest::Living(
                SendableRequest_Living_Data {
                    context: Context(context),
                    verbatim: Verbatim(request.text.0.clone()),
                },
            )),
        })
    }

    /// The one argument: the Send as datom text on one line, written by the
    /// codec as the flow client prints its replies.
    pub fn argument(request: &Deliver_Data) -> String {
        Self::request(request)
            .datomize(Path::new())
            .protosize()
            .compact()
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
                    Reply::Accepted(_) => Delivery_Data::Delivered,
                    Reply::Refused(_) => Delivery_Data::Undelivered(FlowFailure::Refused(reply)),
                    Reply::Unrecognised => {
                        Delivery_Data::Undelivered(FlowFailure::Unrecognised(reply))
                    }
                }
            }
        }
    }
}
