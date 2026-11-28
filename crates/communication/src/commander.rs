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
//! Nexus its own: the Nexus names a post by its PostId and the root of a
//! thread by its EventId, where messenger-core names that root a ThreadId.
//! The two meet here alone. A call the Commander answers Unobserved had no
//! outcome that was observed, and the post may have been made: the
//! translation panics, which the carrier returns as Unanswered with its
//! emission.

use std::future::Future;
use std::io;
use std::path::PathBuf;

use communication_commander::{Commander, StateDirectory, StateLock};
use messenger_core::emission as commanded;
use messenger_core::operations::Emitting;
use organic_runtime::Translating;

use crate::emission::{
    Announcing_Data, Input, Output, PostInThread_Data, PostRoot_Data, Posted_Data, Posting_Data,
    Rooted_Data, Rooting_Data, Unposted_Data, Unrooted_Data,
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
    pub fn new(state: impl Into<PathBuf>) -> Self {
        Self {
            state: StateDirectory::new(state),
        }
    }

    /// One call of the Commander under the lock, which the Commander gives
    /// to the program it runs, or why none was made.
    fn call<Called>(
        &self,
        call: impl FnOnce(&mut Commander<'_>) -> Called,
    ) -> Result<Called, MatrixFailure> {
        let lock = StateLock::acquire(&self.state).map_err(|error: io::Error| {
            MatrixFailure::Other(format!(
                "the state lock of {} was not taken: {error}",
                self.state.root().display()
            ))
        })?;
        let mut commander = Commander::new(&self.state, &lock);
        Ok(call(&mut commander))
    }

    /// The Commander's futures, run to their end on this blocking thread.
    fn finished<Called: Future>(called: Called) -> Called::Output {
        tokio::runtime::Handle::current().block_on(called)
    }

    /// A call the Commander answers Unobserved is no outcome at all.
    fn observed(failure: MatrixFailure) -> MatrixFailure {
        match failure {
            // Until the runtime's typed Translated comes, in the next wave,
            // Unobserved is yielded by the panic the carrier returns as
            // Unanswered.
            MatrixFailure::Unobserved => {
                panic!("the commander's call ended unobserved; the post may have been made")
            }
            failure => failure,
        }
    }

    fn post_root(&self, post_root: &PostRoot_Data) -> Rooting_Data {
        let request = commanded::PostRoot_Data {
            channel: post_root.channel.clone(),
            subject: post_root.subject.clone(),
            content: post_root.content.clone(),
        };
        let rooted = self.call(|commander| Self::finished(commander.post_root(request)));
        match rooted {
            Ok(commanded::Rooting_Data::Rooted(root)) => Rooting_Data::Rooted(Rooted_Data {
                post_id: post_root.post_id,
                event_id: EventId(root.0),
            }),
            Ok(commanded::Rooting_Data::Unrooted(failure)) | Err(failure) => {
                Rooting_Data::Unrooted(Unrooted_Data {
                    post_id: post_root.post_id,
                    matrix_failure: Self::observed(failure),
                })
            }
        }
    }

    fn post_in_thread(&self, post_in_thread: &PostInThread_Data) -> Posting_Data {
        let request = commanded::PostInThread_Data {
            channel: post_in_thread.channel.clone(),
            thread_id: messenger_core::ThreadId(post_in_thread.root.0.0.clone()),
            content: post_in_thread.content.clone(),
        };
        let posted = self.call(|commander| Self::finished(commander.post_in_thread(request)));
        match posted {
            Ok(commanded::Posting_Data::Posted(event_id)) => Posting_Data::Posted(Posted_Data {
                post_id: post_in_thread.post_id,
                event_id: EventId(event_id.0),
            }),
            Ok(commanded::Posting_Data::Unposted(failure)) | Err(failure) => {
                Posting_Data::Unposted(Unposted_Data {
                    post_id: post_in_thread.post_id,
                    matrix_failure: Self::observed(failure),
                })
            }
        }
    }

    fn post_unreadable(&self, channel: &Channel) -> Announcing_Data {
        let request = commanded::PostUnreadable_Data {
            channel: channel.clone(),
        };
        let announced = self.call(|commander| Self::finished(commander.post_unreadable(request)));
        match announced {
            // The notice's event id stays with the Commander: Announced is bare.
            Ok(commanded::Announcing_Data::Posted(_)) => Announcing_Data::Announced,
            Ok(commanded::Announcing_Data::Unposted(failure)) | Err(failure) => {
                Announcing_Data::Unannounced(Self::observed(failure))
            }
        }
    }
}

/// Each emission is one call of the Commander.
impl Translating<Input> for Translator {
    type Outcome = Output;

    fn translate(&self, sent: &Input) -> Output {
        match sent {
            Input::PostRoot(post_root) => Output::Rooting(self.post_root(post_root)),
            Input::PostInThread(post_in_thread) => {
                Output::Posting(self.post_in_thread(post_in_thread))
            }
            Input::PostUnreadable(channel) => Output::Announcing(self.post_unreadable(channel)),
        }
    }
}
