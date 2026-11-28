//! Written by hand: the translator of the organism's one end, here in the
//! same process where the translator program will stand. It is a value,
//! made by whoever starts the organism and given at start in `Translators`;
//! the end's carrier holds it. Each emission it takes is one call of the
//! Commander of the crate communication-commander, the one code that runs
//! Matrix Commander, under its StateLock.
//!
//! The translator is made with the state of its Place: the sending device's
//! credentials and store are found there, and the lock over them. An
//! emission carries everything else. Two translators on two states share
//! nothing.
//!
//! The lock is taken around each emission and released when its call is done,
//! not held for the life of the process: the one-shot command of the same
//! crate holds it for the whole of its call, and the two may share one state,
//! so a lock held for a life would keep every one-shot caller waiting. The
//! carrier runs one emission at a time, so the organism never waits on its
//! own lock; a one-shot call in progress holds the next emission until it is
//! done.
//!
//! The Commander speaks messenger-core's emissions, and the Communication
//! Nexus its own: the Nexus names a post by its PostId and the root of a
//! thread by its EventId, where messenger-core names that root a ThreadId.
//! The two meet here alone. A call the Commander says may have posted had no
//! outcome that was observed: the translation panics, which the carrier
//! returns as Unanswered with its emission.

use std::future::Future;
use std::io;
use std::path::PathBuf;

use communication_commander::commander::MAY_HAVE_POSTED;
use communication_commander::{Commander, StateDirectory, StateLock};
use messenger_core::emission as commanded;
use messenger_core::operations::Emitting;
use organic_runtime::Translating;

use crate::emission::{
    Announcing_Data, Input, Output, PostInThread_Data, PostRoot_Data, Posting_Data, Rooted_Data,
    Rooting_Data, Unposted_Data, Unrooted_Data,
};
use crate::{Channel, EventId, MatrixFailure};

/// The translator of the emission end: the state of the Place it was made
/// with.
#[derive(Debug)]
pub struct Translator {
    state: StateDirectory,
}

impl Translator {
    /// The translator on the state of a Place.
    pub fn new(state: impl Into<PathBuf>) -> Self {
        Self {
            state: StateDirectory::new(state),
        }
    }

    /// One call of the Commander under the lock, or why none was made.
    fn call<Called>(
        &self,
        call: impl FnOnce(Commander) -> Called,
    ) -> Result<Called::Output, MatrixFailure>
    where
        Called: Future,
    {
        let _lock = StateLock::acquire(&self.state).map_err(|error: io::Error| {
            MatrixFailure::Other(format!(
                "the state lock of {} was not taken: {error}",
                self.state.root().display()
            ))
        })?;
        let called = call(Commander::new(&self.state));
        Ok(tokio::runtime::Handle::current().block_on(called))
    }

    /// A failure the Commander says may have posted is no outcome at all.
    fn observed(failure: MatrixFailure) -> MatrixFailure {
        match failure {
            MatrixFailure::Other(said) if said.starts_with(MAY_HAVE_POSTED) => {
                panic!("{said}")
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
        let rooted = self.call(|mut commander| async move { commander.post_root(request).await });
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
        let posted =
            self.call(|mut commander| async move { commander.post_in_thread(request).await });
        match posted {
            Ok(commanded::Posting_Data::Posted) => Posting_Data::Posted(post_in_thread.post_id),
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
        let announced =
            self.call(|mut commander| async move { commander.post_unreadable(request).await });
        match announced {
            Ok(commanded::Announcing_Data::Posted) => Announcing_Data::Announced,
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
