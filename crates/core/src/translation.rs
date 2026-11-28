//! The words between the two Signals and the Operation: a Signal input becomes
//! the operation it asks for, and an operation's outcome becomes the Signal
//! output that answers it. No text is spoken here.

use crate::{
    Refusal,
    meta_signal_schema::{Input as MetaInput, Output as MetaOutput},
    operation::{
        Configuring_Data, Observing_Data, Operation, Operation_Hearing_Data,
        Operation_Opening_Data, Operation_Saying_Data, Outcome, Outcome_Hearing_Data,
        Outcome_Opening_Data, Outcome_Saying_Data, Unreadable_Data,
    },
    signal::{Input, Output},
};

impl From<Input> for Operation {
    fn from(input: Input) -> Self {
        match input {
            Input::Open(open) => Operation::Opening(Operation_Opening_Data {
                address: open.address,
                subject: open.subject,
                content: open.content,
            }),
            Input::Say(say) => Operation::Saying(Operation_Saying_Data {
                thread_id: say.thread_id,
                content: say.content,
            }),
            Input::Heard(heard) => Operation::Hearing(Operation_Hearing_Data {
                thread_id_option: heard.thread_id_option,
                content: heard.content,
            }),
            Input::Unread(event_id) => Operation::Unread(event_id),
        }
    }
}

impl From<MetaInput> for Operation {
    fn from(input: MetaInput) -> Self {
        match input {
            MetaInput::Configure(setting) => Operation::Configuring(setting),
            MetaInput::Observe => Operation::Observing,
        }
    }
}

/// An outcome the Signal asked about does not answer: the outcome of a
/// configuring or an observing operation to the ordinary Signal, or of any
/// other operation to the meta Signal.
#[derive(Debug, PartialEq, Eq)]
pub struct Unanswerable(pub Outcome);

impl TryFrom<Outcome> for Output {
    type Error = Unanswerable;

    fn try_from(outcome: Outcome) -> Result<Self, Unanswerable> {
        match outcome {
            Outcome::Opening(Outcome_Opening_Data::Opened(thread_id)) => {
                Ok(Output::Opened(thread_id))
            }
            Outcome::Opening(Outcome_Opening_Data::Refused(refusal)) => {
                Ok(Output::Refused(refusal))
            }
            Outcome::Saying(Outcome_Saying_Data::Said(event_id)) => Ok(Output::Said(event_id)),
            Outcome::Saying(Outcome_Saying_Data::Refused(refusal)) => Ok(Output::Refused(refusal)),
            Outcome::Hearing(Outcome_Hearing_Data::Delivered) => Ok(Output::HeardAccepted),
            Outcome::Hearing(Outcome_Hearing_Data::Refused(refusal)) => {
                Ok(Output::Refused(refusal))
            }
            // Announced or withheld, the Unread is accepted alike: the notice's
            // event id stays with the operation's outcome.
            Outcome::Unreadable(Unreadable_Data::Announced(_) | Unreadable_Data::Withheld) => {
                Ok(Output::UnreadAccepted)
            }
            Outcome::Unreadable(Unreadable_Data::Refused(refusal)) => Ok(Output::Refused(refusal)),
            other @ (Outcome::Configuring(_) | Outcome::Observing(_)) => Err(Unanswerable(other)),
        }
    }
}

impl From<Refusal> for crate::Reason {
    /// The meta Signal refuses with words, not a typed refusal; tentatively
    /// the refusal's debug form.
    fn from(refusal: Refusal) -> Self {
        crate::Reason(format!("{refusal:?}"))
    }
}

impl TryFrom<Outcome> for MetaOutput {
    type Error = Unanswerable;

    fn try_from(outcome: Outcome) -> Result<Self, Unanswerable> {
        match outcome {
            Outcome::Configuring(Configuring_Data::Configured) => Ok(MetaOutput::Configured),
            Outcome::Configuring(Configuring_Data::Refused(refusal)) => {
                Ok(MetaOutput::Refused(refusal.into()))
            }
            Outcome::Observing(Observing_Data::Observed(configuration)) => {
                Ok(MetaOutput::Observed(configuration))
            }
            Outcome::Observing(Observing_Data::Refused(refusal)) => {
                Ok(MetaOutput::Refused(refusal.into()))
            }
            other => Err(Unanswerable(other)),
        }
    }
}
