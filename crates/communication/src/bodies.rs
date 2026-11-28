//! Written by hand: the bodies of the Communication Nexus, as the table of
//! Proposal 9 has them, and nothing else. No body waits on anything outside
//! the organism: every answer is decided from the memory when the input is
//! taken, and the posts wait in the memory, one in flight at a time. What
//! returns is matched by the emission it returns with: the post is the one
//! that emission carried, found by its PostId.
//!
//! The posts that may be emitted are the Waiting and the Rejected, as one
//! set, the oldest first: a Rejected post keeps its place, and nothing
//! younger passes it. It is emitted again at the next event, an Open, a Say
//! or an outcome returning, and at no other time: no timer, no count, no
//! limit. Every return that frees the end sends the next, save the
//! rejection's own, which would send the same post again at once.

use organic_runtime::{Unobserved, Unsent};

use crate::emission::{
    Announcing_Data, Input as Emission, PostInThread_Data, PostRoot_Data, Posting_Data, Root,
    Rooting_Data,
};
use crate::matrix::{Memory, NextPost, NextThread, Notice};
use crate::organism::{Emitter, Receptive};
use crate::signal::{Heard_Data, Open_Data, Opened_Data, Output, Refused_Data, Say_Data};
use crate::{Content, Post, PostId, State, Thread, ThreadId};

impl Receptive for Memory {
    async fn open(&mut self, emitter: &Emitter, open: Open_Data) -> Output {
        if let Some(refused) = self.unpostable(&open.content) {
            return Output::Refused(refused);
        }
        let thread_id = self.mint_thread();
        let post_id = self.mint_post();
        self.threads.0.push(Thread {
            thread_id,
            address: open.address,
            subject: open.subject,
            post_vector: vec![Post {
                post_id,
                content: open.content,
                state: State::Waiting,
            }],
        });
        self.fly_next(emitter);
        Output::Opened(Opened_Data { thread_id, post_id })
    }

    async fn say(&mut self, emitter: &Emitter, say: Say_Data) -> Output {
        if !self
            .threads
            .0
            .iter()
            .any(|thread| thread.thread_id == say.thread_id)
        {
            return Output::Refused(Refused_Data::UnknownThread(say.thread_id));
        }
        if let Some(refused) = self.unpostable(&say.content) {
            return Output::Refused(refused);
        }
        let post_id = self.mint_post();
        let thread = self
            .threads
            .0
            .iter_mut()
            .find(|thread| thread.thread_id == say.thread_id)
            .expect("the thread was found above");
        let rootless = matches!(
            thread.post_vector.first().map(|root| &root.state),
            Some(State::Refused(_) | State::Unobserved)
        );
        thread.post_vector.push(Post {
            post_id,
            content: say.content,
            state: if rootless {
                State::Rootless
            } else {
                State::Waiting
            },
        });
        self.fly_next(emitter);
        Output::Said(post_id)
    }

    async fn show(&mut self, _emitter: &Emitter, thread_id: ThreadId) -> Output {
        match self
            .threads
            .0
            .iter()
            .find(|thread| thread.thread_id == thread_id)
        {
            Some(thread) => Output::Shown(thread.clone()),
            None => Output::Refused(Refused_Data::UnknownThread(thread_id)),
        }
    }

    /// Finds the thread by its root's EventId; what it was told goes nowhere
    /// yet, since Deliver is not built. A word from him quiets the notice.
    async fn heard(&mut self, _emitter: &Emitter, heard: Heard_Data) -> Output {
        let _thread = heard.event_id_option.as_ref().and_then(|event_id| {
            self.threads.0.iter().find(|thread| {
                thread.post_vector.first().map(|root| &root.state)
                    == Some(&State::Posted(event_id.clone()))
            })
        });
        self.notice = Notice::Quiet;
        Output::HeardAccepted
    }

    async fn unread(&mut self, emitter: &Emitter) -> Output {
        if self.notice == Notice::Quiet
            && let Some(channel) = self.configuration.channel_option.clone()
            && emitter
                .emission
                .send(Emission::PostUnreadable(channel))
                .is_ok()
        {
            self.notice = Notice::Announced;
        }
        Output::UnreadAccepted
    }

    /// The root returned is the post its emission carried.
    async fn emission_rooting(
        &mut self,
        emitter: &Emitter,
        emission: Emission,
        rooting: Rooting_Data,
    ) {
        if let Some(post_id) = emission.post_id() {
            match rooting {
                Rooting_Data::Rooted(event_id) => self.land(post_id, State::Posted(event_id)),
                Rooting_Data::Unrooted(matrix_failure) => {
                    self.land(post_id, State::Refused(matrix_failure));
                    self.unroot_followers(post_id);
                }
            }
        }
        self.fly_next(emitter);
    }

    /// The post returned is the one its emission carried.
    async fn emission_posting(
        &mut self,
        emitter: &Emitter,
        emission: Emission,
        posting: Posting_Data,
    ) {
        if let Some(post_id) = emission.post_id() {
            match posting {
                Posting_Data::Posted(event_id) => self.land(post_id, State::Posted(event_id)),
                Posting_Data::Unposted(matrix_failure) => {
                    self.land(post_id, State::Refused(matrix_failure))
                }
            }
        }
        self.fly_next(emitter);
    }

    /// The notice's EventId comes back with it; nothing reads it yet. The
    /// end is freed, and the next post goes.
    async fn emission_announcing(
        &mut self,
        emitter: &Emitter,
        _emission: Emission,
        announcing: Announcing_Data,
    ) {
        if let Announcing_Data::Unannounced(_) = announcing {
            self.notice = Notice::Quiet;
        }
        self.fly_next(emitter);
    }

    /// Unanswered, the post may have been made: it is Unobserved, sent no
    /// second time, and a root's thread Rootless; the next post goes.
    /// Rejected, it was not made: it is Rejected with the rejection it was
    /// given, in its place, and the next event emits it again. Unsubmitted,
    /// no translator took it: it waits again, in its place. A notice
    /// unobserved stays Announced, and the next post goes.
    async fn emission_unobserved(
        &mut self,
        emitter: &Emitter,
        emission: Emission,
        unobserved: Unobserved,
    ) {
        match (emission.post_id(), unobserved) {
            (Some(post_id), Unobserved::Unanswered) => {
                self.land(post_id, State::Unobserved);
                self.unroot_followers(post_id);
                self.fly_next(emitter);
            }
            (Some(post_id), Unobserved::Rejected(rejection)) => {
                self.land(post_id, State::Rejected(rejection));
            }
            (Some(post_id), Unobserved::Unsubmitted) => {
                self.land(post_id, State::Waiting);
            }
            (None, _) => self.fly_next(emitter),
        }
    }
}

impl Emission {
    /// The post an emission carries; the notice carries none.
    fn post_id(&self) -> Option<PostId> {
        match self {
            Emission::PostRoot(post_root) => Some(post_root.post_id),
            Emission::PostInThread(post_in_thread) => Some(post_in_thread.post_id),
            Emission::PostUnreadable(_) => None,
        }
    }
}

impl Memory {
    /// The ids exhausted, no Integer follows the next: the body dies, a
    /// deliberate death the same in every build, and the organism dies
    /// Failed. No id is given out twice.
    fn mint_thread(&mut self) -> ThreadId {
        let thread_id = self.next_thread.0;
        let Some(next) = thread_id.0.checked_add(1) else {
            panic!(
                "the thread ids are exhausted: no Integer follows {}",
                thread_id.0
            );
        };
        self.next_thread = NextThread(ThreadId(next));
        thread_id
    }

    /// As `mint_thread`, for the posts.
    fn mint_post(&mut self) -> PostId {
        let post_id = self.next_post.0;
        let Some(next) = post_id.0.checked_add(1) else {
            panic!(
                "the post ids are exhausted: no Integer follows {}",
                post_id.0
            );
        };
        self.next_post = NextPost(PostId(next));
        post_id
    }

    fn unpostable(&self, content: &Content) -> Option<Refused_Data> {
        if self.configuration.channel_option.is_none() {
            return Some(Refused_Data::Unconfigured);
        }
        match content {
            Content::Text(_) => None,
            Content::Image(_) => Some(Refused_Data::UnsupportedContent),
        }
    }

    /// Sets a Flying post to what its outcome says.
    fn land(&mut self, post_id: PostId, state: State) {
        if let Some(post) = self
            .threads
            .0
            .iter_mut()
            .flat_map(|thread| thread.post_vector.iter_mut())
            .find(|post| post.post_id == post_id && post.state == State::Flying)
        {
            post.state = state;
        }
    }

    /// A thread whose root was Refused or Unobserved has no root to post in:
    /// the posts waiting in it are Rootless, so nothing waits on what can
    /// never arrive.
    fn unroot_followers(&mut self, root: PostId) {
        if let Some(thread) = self
            .threads
            .0
            .iter_mut()
            .find(|thread| thread.post_vector.first().map(|post| post.post_id) == Some(root))
        {
            for post in thread.post_vector.iter_mut().skip(1) {
                if post.state == State::Waiting {
                    post.state = State::Rootless;
                }
            }
        }
    }

    /// Sends the oldest post that may be emitted and can go, if none is
    /// Flying: a Waiting or a Rejected post, a root or one whose root is
    /// Posted. What the end does not take stays as it was, Waiting or
    /// Rejected, in its place, and goes at the next event: so nothing is
    /// lost.
    fn fly_next(&mut self, emitter: &Emitter) {
        let Some(channel) = self.configuration.channel_option.clone() else {
            return;
        };
        let posts = self
            .threads
            .0
            .iter()
            .flat_map(|thread| thread.post_vector.iter());
        if posts.clone().any(|post| post.state == State::Flying) {
            return;
        }
        let mut next: Option<(PostId, Emission)> = None;
        for thread in &self.threads.0 {
            let root_event = match thread.post_vector.first().map(|root| &root.state) {
                Some(State::Posted(event_id)) => Some(event_id.clone()),
                _ => None,
            };
            for (position, post) in thread.post_vector.iter().enumerate() {
                if !post.state.emittable()
                    || next
                        .as_ref()
                        .is_some_and(|(older, _)| *older < post.post_id)
                {
                    continue;
                }
                let emission = if position == 0 {
                    Emission::PostRoot(PostRoot_Data {
                        post_id: post.post_id,
                        channel: channel.clone(),
                        subject: thread.subject.clone(),
                        content: post.content.clone(),
                    })
                } else if let Some(event_id) = &root_event {
                    Emission::PostInThread(PostInThread_Data {
                        post_id: post.post_id,
                        channel: channel.clone(),
                        root: Root(event_id.clone()),
                        content: post.content.clone(),
                    })
                } else {
                    continue;
                };
                next = Some((post.post_id, emission));
            }
        }
        let Some((post_id, emission)) = next else {
            return;
        };
        match emitter.emission.send(emission) {
            Ok(()) => self.fly(post_id),
            Err(Unsent::Saturated(_) | Unsent::Dead(_)) => {}
        }
    }

    /// Sets a post the end took Flying.
    fn fly(&mut self, post_id: PostId) {
        if let Some(post) = self
            .threads
            .0
            .iter_mut()
            .flat_map(|thread| thread.post_vector.iter_mut())
            .find(|post| post.post_id == post_id && post.state.emittable())
        {
            post.state = State::Flying;
        }
    }
}

impl State {
    /// Waiting and Rejected are one set: the posts that may be emitted.
    fn emittable(&self) -> bool {
        matches!(self, State::Waiting | State::Rejected(_))
    }
}
