//! Written by hand: the emit of each emission, the translator's part, here
//! in the same process where the translator program will stand. Each emit is
//! one call of the Commander of the crate communication-commander, the one
//! code that runs Matrix Commander, under its StateLock.
//!
//! The translator is started once in a process, with the state of its Place:
//! the sending device's credentials and store are found there, and the lock
//! over them. An emission carries everything else.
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
//! outcome that was observed: the emit panics, which the carrier returns as
//! Unanswered with its emission.

use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::OnceLock;

use communication_commander::commander::MAY_HAVE_POSTED;
use communication_commander::{Commander, StateDirectory, StateLock};
use messenger_core::emission as commanded;
use messenger_core::operations::Emitting;
use organic_runtime::Emittable;

use crate::emission::{
    Announcing_Data, PostInThread_Data, PostRoot_Data, PostUnreadable_Data, Posting_Data,
    Rooted_Data, Rooting_Data, Unposted_Data, Unrooted_Data,
};
use crate::{EventId, MatrixFailure};

/// The translator's part of this process: the state of the Place it was
/// started with.
#[derive(Debug)]
pub struct Translator {
    state: StateDirectory,
}

/// Why the translator could not be started.
#[derive(Debug, PartialEq, Eq)]
pub enum Unstartable {
    /// The process's translator was started with another state.
    Started(PathBuf),
}

static TRANSLATOR: OnceLock<Translator> = OnceLock::new();

impl Translator {
    /// Starts the translator of this process on the state of its Place. A
    /// second start on the same state is the same translator.
    pub fn start(state: impl Into<PathBuf>) -> Result<&'static Translator, Unstartable> {
        let state = StateDirectory::new(state);
        let translator = TRANSLATOR.get_or_init(|| Translator {
            state: state.clone(),
        });
        if translator.state == state {
            Ok(translator)
        } else {
            Err(Unstartable::Started(translator.state.root().to_path_buf()))
        }
    }

    /// One call of the Commander under the lock, or why none was made.
    fn call<Called>(call: impl FnOnce(Commander) -> Called) -> Result<Called::Output, MatrixFailure>
    where
        Called: Future,
    {
        let translator = TRANSLATOR.get().ok_or_else(|| {
            MatrixFailure::Other("no translator was started in this process".to_owned())
        })?;
        let _lock = StateLock::acquire(&translator.state).map_err(|error: io::Error| {
            MatrixFailure::Other(format!(
                "the state lock of {} was not taken: {error}",
                translator.state.root().display()
            ))
        })?;
        let called = call(Commander::new(&translator.state));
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
}

impl Emittable for PostRoot_Data {
    type Outcome = Rooting_Data;

    fn emit(&self) -> Rooting_Data {
        let request = commanded::PostRoot_Data {
            channel: self.channel.clone(),
            subject: self.subject.clone(),
            content: self.content.clone(),
        };
        let rooted =
            Translator::call(|mut commander| async move { commander.post_root(request).await });
        match rooted {
            Ok(commanded::Rooting_Data::Rooted(root)) => Rooting_Data::Rooted(Rooted_Data {
                post_id: self.post_id,
                event_id: EventId(root.0),
            }),
            Ok(commanded::Rooting_Data::Unrooted(failure)) | Err(failure) => {
                Rooting_Data::Unrooted(Unrooted_Data {
                    post_id: self.post_id,
                    matrix_failure: Translator::observed(failure),
                })
            }
        }
    }
}

impl Emittable for PostInThread_Data {
    type Outcome = Posting_Data;

    fn emit(&self) -> Posting_Data {
        let request = commanded::PostInThread_Data {
            channel: self.channel.clone(),
            thread_id: messenger_core::ThreadId(self.root.0.0.clone()),
            content: self.content.clone(),
        };
        let posted =
            Translator::call(
                |mut commander| async move { commander.post_in_thread(request).await },
            );
        match posted {
            Ok(commanded::Posting_Data::Posted) => Posting_Data::Posted(self.post_id),
            Ok(commanded::Posting_Data::Unposted(failure)) | Err(failure) => {
                Posting_Data::Unposted(Unposted_Data {
                    post_id: self.post_id,
                    matrix_failure: Translator::observed(failure),
                })
            }
        }
    }
}

impl Emittable for PostUnreadable_Data {
    type Outcome = Announcing_Data;

    fn emit(&self) -> Announcing_Data {
        let request = commanded::PostUnreadable_Data {
            channel: self.0.clone(),
        };
        let announced =
            Translator::call(
                |mut commander| async move { commander.post_unreadable(request).await },
            );
        match announced {
            Ok(commanded::Announcing_Data::Posted) => Announcing_Data::Announced,
            Ok(commanded::Announcing_Data::Unposted(failure)) | Err(failure) => {
                Announcing_Data::Unannounced(Translator::observed(failure))
            }
        }
    }
}
