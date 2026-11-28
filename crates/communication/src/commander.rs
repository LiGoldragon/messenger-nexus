//! Written by hand: the translator of the organism's one end, here in the
//! same process where the translator program will stand. It is a value,
//! made by whoever starts the organism and given at start in `Translators`;
//! the end's carrier holds it. Each emission it takes is one call of the
//! Commander of the crate communication-commander, the one code that runs
//! Matrix Commander, under its StateLock.
//!
//! The translator is made with the state directory it is given: the sending
//! device's credentials and store are found there, and the lock over them.
//! An emission carries everything else. Two translators on two states share
//! nothing.
//!
//! The translator takes the lock around each emission, as the one-shot
//! command of the same crate does around its call, and gives it to the
//! Commander, which hands the locked file to Matrix Commander as its standard
//! input: the child holds the lock to its own end, and no second lock is
//! taken. The lock is released when the call is done, not held for the life
//! of the process, so a one-shot caller on the same state waits for one
//! emission at most. The carrier runs one emission at a time, so the
//! organism never waits on its own lock; a one-shot call in progress holds
//! the next emission until it is done.
//!
//! The Commander speaks messenger-core's emissions, and the Communication
//! Nexus its own: the Nexus names the root of a thread by its EventId,
//! where messenger-core names that root a ThreadId. The two meet here
//! alone. An outcome names no post: it returns with its emission.
//!
//! What it can foresee it yields, and panics for none of it. A state lock
//! not taken is Rejected, Unadmitted: no call was made. A call the
//! Commander answers Unobserved had no outcome that was observed, and the
//! post may have been made: it is Unanswered. Every other outcome is
//! Observed, the EventIds as the Commander returns them, the notice's too.

use std::future::Future;

use communication_commander::{Commander, StateDirectory, StateLock};
use messenger_core::emission as commanded;
use messenger_core::operations::Emitting;
use organic_runtime::{Rejection, Translated, Translating};

use crate::emission::{
    Announcing_Data, Input, Output, PostInThread_Data, PostRoot_Data, Posting_Data, Rooting_Data,
};
use crate::{Channel, EventId, MatrixFailure};

/// The translator of the emission end: the state directory it was made
/// with.
#[derive(Debug)]
pub struct Translator {
    state: StateDirectory,
}

impl Translator {
    /// The translator on a state directory.
    pub fn new(state: impl Into<std::path::PathBuf>) -> Self {
        Self {
            state: StateDirectory::new(state),
        }
    }

    /// One call of the Commander under the lock, which the Commander gives
    /// to the program it runs; a lock not taken admits no call.
    fn call<Called>(
        &self,
        call: impl FnOnce(&mut Commander<'_>) -> Called,
    ) -> Result<Called, Rejection> {
        let lock = StateLock::acquire(&self.state).map_err(|_| Rejection::Unadmitted)?;
        let mut commander = Commander::new(&self.state, &lock);
        Ok(call(&mut commander))
    }

    /// The Commander's futures, run to their end on this blocking thread.
    fn finished<Called: Future>(called: Called) -> Called::Output {
        tokio::runtime::Handle::current().block_on(called)
    }

    /// A failure the Commander observed is the outcome; Unobserved is none.
    fn failed(failure: MatrixFailure, outcome: fn(MatrixFailure) -> Output) -> Translated<Output> {
        match failure {
            MatrixFailure::Unobserved => Translated::Unanswered,
            failure => Translated::Observed(outcome(failure)),
        }
    }

    fn post_root(&self, post_root: &PostRoot_Data) -> Translated<Output> {
        let request = commanded::PostRoot_Data {
            channel: post_root.channel.clone(),
            subject: post_root.subject.clone(),
            content: post_root.content.clone(),
        };
        match self.call(|commander| Self::finished(commander.post_root(request))) {
            Err(rejection) => Translated::Rejected(rejection),
            Ok(commanded::Rooting_Data::Rooted(root)) => {
                Translated::Observed(Output::Rooting(Rooting_Data::Rooted(EventId(root.0))))
            }
            Ok(commanded::Rooting_Data::Unrooted(failure)) => Self::failed(failure, |failure| {
                Output::Rooting(Rooting_Data::Unrooted(failure))
            }),
        }
    }

    fn post_in_thread(&self, post_in_thread: &PostInThread_Data) -> Translated<Output> {
        let request = commanded::PostInThread_Data {
            channel: post_in_thread.channel.clone(),
            thread_id: messenger_core::ThreadId(post_in_thread.root.0.0.clone()),
            content: post_in_thread.content.clone(),
        };
        match self.call(|commander| Self::finished(commander.post_in_thread(request))) {
            Err(rejection) => Translated::Rejected(rejection),
            Ok(commanded::Posting_Data::Posted(event_id)) => {
                Translated::Observed(Output::Posting(Posting_Data::Posted(EventId(event_id.0))))
            }
            Ok(commanded::Posting_Data::Unposted(failure)) => Self::failed(failure, |failure| {
                Output::Posting(Posting_Data::Unposted(failure))
            }),
        }
    }

    fn post_unreadable(&self, channel: &Channel) -> Translated<Output> {
        let request = commanded::PostUnreadable_Data {
            channel: channel.clone(),
        };
        match self.call(|commander| Self::finished(commander.post_unreadable(request))) {
            Err(rejection) => Translated::Rejected(rejection),
            Ok(commanded::Announcing_Data::Posted(event_id)) => Translated::Observed(
                Output::Announcing(Announcing_Data::Announced(EventId(event_id.0))),
            ),
            Ok(commanded::Announcing_Data::Unposted(failure)) => Self::failed(failure, |failure| {
                Output::Announcing(Announcing_Data::Unannounced(failure))
            }),
        }
    }
}

/// Each emission is one call of the Commander.
impl Translating<Input> for Translator {
    type Outcome = Output;

    fn translate(&self, sent: &Input) -> Translated<Output> {
        match sent {
            Input::PostRoot(post_root) => self.post_root(post_root),
            Input::PostInThread(post_in_thread) => self.post_in_thread(post_in_thread),
            Input::PostUnreadable(channel) => self.post_unreadable(channel),
        }
    }
}
