//! Traits precede every implementation. Transport admission and deduplication
//! belong to the translator; operations receive only admitted `Heard` content.

use crate::{
    Channel, Configuration, Content, EventId, Refusal, Setting, Thread,
    emission::{
        About, Announcing_Data, Deliver_Data, Delivery_Data, PostInThread_Data, PostRoot_Data,
        PostUnreadable_Data, Posting_Data, Rooting_Data,
    },
    memory::{Notice, State},
    operation::{
        Configuring_Data, Observing_Data, Operation, Operation_Hearing_Data,
        Operation_Opening_Data, Operation_Saying_Data, Outcome, Outcome_Hearing_Data,
        Outcome_Opening_Data, Outcome_Saying_Data, Unreadable_Data,
    },
};

impl Configuration {
    /// What the room is reached through, once every part of it is configured:
    /// an emission to the room carries it, the translator keeps none.
    pub fn channel(&self) -> Result<Channel, Refusal> {
        match (
            &self.homeserver_option,
            &self.room_id_option,
            &self.commander_path_option,
        ) {
            (Some(homeserver), Some(room_id), Some(commander_path)) => Ok(Channel {
                homeserver: homeserver.clone(),
                room_id: room_id.clone(),
                commander_path: commander_path.clone(),
            }),
            _ => Err(Refusal::Unconfigured),
        }
    }
}

/// The operation's sole route into its persisted domain state.
pub trait Remembering {
    fn recall(&mut self) -> Result<State, Refusal>;
    fn replace(&mut self, state: State) -> Result<(), Refusal>;
}

/// One external call per typed emission, with its observed outcome.
#[allow(async_fn_in_trait)]
pub trait Emitting {
    async fn post_root(&mut self, request: PostRoot_Data) -> Rooting_Data;
    async fn post_in_thread(&mut self, request: PostInThread_Data) -> Posting_Data;
    async fn deliver(&mut self, request: Deliver_Data) -> Delivery_Data;
    async fn post_unreadable(&mut self, request: PostUnreadable_Data) -> Announcing_Data;
}

#[allow(async_fn_in_trait)]
pub trait Opening {
    async fn open(&mut self, request: Operation_Opening_Data) -> Outcome_Opening_Data;
}
#[allow(async_fn_in_trait)]
pub trait Saying {
    async fn say(&mut self, request: Operation_Saying_Data) -> Outcome_Saying_Data;
}
#[allow(async_fn_in_trait)]
pub trait Hearing {
    async fn hear(&mut self, request: Operation_Hearing_Data) -> Outcome_Hearing_Data;
}
#[allow(async_fn_in_trait)]
pub trait Unreading {
    /// The event id names the message that could not be read; the notice is
    /// one for the whole room, so the id does not reach the Emission.
    async fn unread(&mut self, event_id: EventId) -> Unreadable_Data;
}
pub trait Configuring {
    fn configure(&mut self, setting: Setting) -> Configuring_Data;
}
pub trait Observing {
    fn observe(&mut self) -> Result<Configuration, Refusal>;
}

#[allow(async_fn_in_trait)]
pub trait Attempting: Opening + Saying + Hearing + Unreading + Configuring + Observing {
    async fn attempt(&mut self, operation: Operation) -> Outcome {
        match operation {
            Operation::Opening(request) => Outcome::Opening(self.open(request).await),
            Operation::Saying(request) => Outcome::Saying(self.say(request).await),
            Operation::Hearing(request) => Outcome::Hearing(self.hear(request).await),
            Operation::Unread(event_id) => Outcome::Unreadable(self.unread(event_id).await),
            Operation::Configuring(setting) => Outcome::Configuring(self.configure(setting)),
            Operation::Observing => match self.observe() {
                Ok(configuration) => Outcome::Observing(Observing_Data::Observed(configuration)),
                Err(refusal) => Outcome::Observing(Observing_Data::Refused(refusal)),
            },
        }
    }
}

/// The domain owner holds its two capabilities as independent data-bearing parts.
pub struct Messenger<Memory, Emission> {
    pub memory: Memory,
    pub emission: Emission,
}

impl<Memory: Remembering, Emission: Emitting> Opening for Messenger<Memory, Emission> {
    async fn open(&mut self, request: Operation_Opening_Data) -> Outcome_Opening_Data {
        let mut state = match self.memory.recall() {
            Ok(state) => state,
            Err(refusal) => return Outcome_Opening_Data::Refused(refusal),
        };
        let channel = match state.configuration.channel() {
            Ok(channel) => channel,
            Err(refusal) => return Outcome_Opening_Data::Refused(refusal),
        };
        let rooted = self
            .emission
            .post_root(PostRoot_Data {
                channel,
                subject: request.subject.clone(),
                content: request.content,
            })
            .await;
        match rooted {
            Rooting_Data::Rooted(thread_id) => {
                state.thread_vector.push(Thread {
                    thread_id: thread_id.clone(),
                    address: request.address,
                    subject: request.subject,
                });
                match self.memory.replace(state) {
                    Ok(()) => Outcome_Opening_Data::Opened(thread_id),
                    Err(refusal) => Outcome_Opening_Data::Refused(refusal),
                }
            }
            Rooting_Data::Unrooted(failure) => {
                Outcome_Opening_Data::Refused(Refusal::MatrixFailure(failure))
            }
            Rooting_Data::Unobserved(unobserved) => {
                Outcome_Opening_Data::Refused(Refusal::Unobserved(unobserved))
            }
        }
    }
}

impl<Memory: Remembering, Emission: Emitting> Saying for Messenger<Memory, Emission> {
    async fn say(&mut self, request: Operation_Saying_Data) -> Outcome_Saying_Data {
        let state = match self.memory.recall() {
            Ok(state) => state,
            Err(refusal) => return Outcome_Saying_Data::Refused(refusal),
        };
        if !state
            .thread_vector
            .iter()
            .any(|thread| thread.thread_id == request.thread_id)
        {
            return Outcome_Saying_Data::Refused(Refusal::UnknownThread(request.thread_id));
        }
        let channel = match state.configuration.channel() {
            Ok(channel) => channel,
            Err(refusal) => return Outcome_Saying_Data::Refused(refusal),
        };
        match self
            .emission
            .post_in_thread(PostInThread_Data {
                channel,
                thread_id: request.thread_id,
                content: request.content,
            })
            .await
        {
            Posting_Data::Posted(event_id) => Outcome_Saying_Data::Said(event_id),
            Posting_Data::Unposted(failure) => {
                Outcome_Saying_Data::Refused(Refusal::MatrixFailure(failure))
            }
            Posting_Data::Unobserved(unobserved) => {
                Outcome_Saying_Data::Refused(Refusal::Unobserved(unobserved))
            }
        }
    }
}

impl<Memory: Remembering, Emission: Emitting> Hearing for Messenger<Memory, Emission> {
    async fn hear(&mut self, request: Operation_Hearing_Data) -> Outcome_Hearing_Data {
        // Any admitted Heard lifts the unreadable-notice rule, before delivery:
        // the living did speak, whatever becomes of the message.
        let mut state = match self.memory.recall() {
            Ok(state) => state,
            Err(refusal) => return Outcome_Hearing_Data::Refused(refusal),
        };
        if state.notice == Notice::Announced {
            state.notice = Notice::Quiet;
            if let Err(refusal) = self.memory.replace(state.clone()) {
                return Outcome_Hearing_Data::Refused(refusal);
            }
        }
        let text = match request.content {
            Content::Text(text) => text,
            Content::Image(_) => return Outcome_Hearing_Data::Refused(Refusal::UnsupportedContent),
        };
        let flow_client_path = match state.configuration.flow_client_path_option.clone() {
            Some(path) => path,
            None => return Outcome_Hearing_Data::Refused(Refusal::Unconfigured),
        };
        let destination = match request.thread_id_option {
            Some(thread_id) => match state
                .thread_vector
                .into_iter()
                .find(|thread| thread.thread_id == thread_id)
            {
                Some(thread) => Deliver_Data {
                    flow_client_path,
                    address: thread.address,
                    about: About::Subject(thread.subject),
                    text,
                },
                None => return Outcome_Hearing_Data::Refused(Refusal::UnknownThread(thread_id)),
            },
            None => {
                let configuration = state.configuration;
                match configuration.address_option {
                    Some(address) => Deliver_Data {
                        flow_client_path,
                        address,
                        about: About::Outside,
                        text,
                    },
                    None => return Outcome_Hearing_Data::Refused(Refusal::Unconfigured),
                }
            }
        };
        match self.emission.deliver(destination).await {
            Delivery_Data::Delivered => Outcome_Hearing_Data::Delivered,
            Delivery_Data::Undelivered(failure) => {
                Outcome_Hearing_Data::Refused(Refusal::FlowFailure(failure))
            }
            Delivery_Data::Unobserved(unobserved) => {
                Outcome_Hearing_Data::Refused(Refusal::Unobserved(unobserved))
            }
        }
    }
}

impl<Memory: Remembering, Emission: Emitting> Unreading for Messenger<Memory, Emission> {
    async fn unread(&mut self, _event_id: EventId) -> Unreadable_Data {
        let mut state = match self.memory.recall() {
            Ok(state) => state,
            Err(refusal) => return Unreadable_Data::Refused(refusal),
        };
        if state.notice == Notice::Announced {
            return Unreadable_Data::Withheld;
        }
        let channel = match state.configuration.channel() {
            Ok(channel) => channel,
            Err(refusal) => return Unreadable_Data::Refused(refusal),
        };
        match self
            .emission
            .post_unreadable(PostUnreadable_Data { channel })
            .await
        {
            Announcing_Data::Posted(notice) => {
                state.notice = Notice::Announced;
                match self.memory.replace(state) {
                    Ok(()) => Unreadable_Data::Announced(notice),
                    Err(refusal) => Unreadable_Data::Refused(refusal),
                }
            }
            Announcing_Data::Unposted(failure) => {
                Unreadable_Data::Refused(Refusal::MatrixFailure(failure))
            }
            Announcing_Data::Unobserved(unobserved) => {
                Unreadable_Data::Refused(Refusal::Unobserved(unobserved))
            }
        }
    }
}

impl<Memory: Remembering, Emission> Configuring for Messenger<Memory, Emission> {
    fn configure(&mut self, setting: Setting) -> Configuring_Data {
        let mut state = match self.memory.recall() {
            Ok(state) => state,
            Err(refusal) => return Configuring_Data::Refused(refusal),
        };
        let configuration = &mut state.configuration;
        match setting {
            Setting::Homeserver(value) => configuration.homeserver_option = Some(value),
            Setting::RoomId(value) => configuration.room_id_option = Some(value),
            Setting::LivingUserId(value) => configuration.living_user_id_option = Some(value),
            Setting::CommanderPath(value) => configuration.commander_path_option = Some(value),
            Setting::Communicator(value) => configuration.address_option = Some(value),
            Setting::FlowClientPath(value) => configuration.flow_client_path_option = Some(value),
        }
        match self.memory.replace(state) {
            Ok(()) => Configuring_Data::Configured,
            Err(refusal) => Configuring_Data::Refused(refusal),
        }
    }
}

impl<Memory: Remembering, Emission> Observing for Messenger<Memory, Emission> {
    fn observe(&mut self) -> Result<Configuration, Refusal> {
        self.memory.recall().map(|state| state.configuration)
    }
}

impl<Memory: Remembering, Emission: Emitting> Attempting for Messenger<Memory, Emission> {}
