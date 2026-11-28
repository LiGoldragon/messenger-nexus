//! The Communication Nexus held as an organism. Generated, by hand, as
//! ethos-zero would generate it from the four files of Proposal 9 of
//! { Psyche messaging Fable }, every name tentative. Nothing here is written
//! by hand in the real system: the bodies are in `bodies.rs`, and the emit of
//! each emission, the translator's part, in `translator.rs`.
//!
//! ```ethos sketch
//! Library
//! [ :flow:[ Address ] ]
//! [ Subject.String
//!   Text.String
//!   FilePath.String
//!   ThreadId.Integer
//!   PostId.Integer
//!   EventId.String
//!   Homeserver.String
//!   Room.String
//!   CommanderPath.String
//!   Content.[ Text
//!             Image.FilePath ]
//!   Channel.{ Homeserver Room CommanderPath }
//!   MatrixFailure.[ Unreachable
//!                   Forbidden
//!                   UnknownRoom
//!                   Encryption
//!                   Other.String ]
//!   State.[ Waiting
//!           Flying
//!           Posted.EventId
//!           Refused.MatrixFailure
//!           Unobserved
//!           Rootless ]
//!   Post.{ PostId Content State }
//!   Thread.{ ThreadId Address Subject ⟦Post⟧ }
//!   Notice.[ Quiet Announced ]
//!   Configuration.{ Option<Channel>
//!                   Communicator.Option<Address> } ]
//! []
//! []
//! ```
//!
//! ```ethos sketch
//! Signal
//! [ :flow:[ Address ]
//!   :communication:[ Subject Content ThreadId PostId EventId Thread ] ]
//! [ Open.{ Address Subject Content }
//!   Say.{ ThreadId Content }
//!   Show.ThreadId
//!   Heard.{ Option<EventId> Content }
//!   Unread ]
//! [ Opened.{ ThreadId PostId }
//!   Said.PostId
//!   Shown.Thread
//!   HeardAccepted
//!   UnreadAccepted
//!   Refused.[ UnknownThread.ThreadId
//!             Unconfigured
//!             UnsupportedContent ] ]
//! []
//! ```
//!
//! `emission.ethos`, written as a Signal today:
//!
//! ```ethos sketch
//! Signal
//! [ :communication:[ Subject Content PostId EventId Channel MatrixFailure ] ]
//! [ PostRoot.{ PostId Channel Subject Content }
//!   PostInThread.{ PostId Channel Root.EventId Content }
//!   PostUnreadable.Channel ]
//! [ Rooting.[ Rooted.{ PostId EventId }
//!             Unrooted.{ PostId MatrixFailure } ]
//!   Posting.[ Posted.{ PostId EventId }
//!             Unposted.{ PostId MatrixFailure } ]
//!   Announcing.[ Announced
//!                Unannounced.MatrixFailure ] ]
//! []
//! ```
//!
//! ```ethos sketch
//! Matrix
//! [ :communication:[ Thread Configuration Notice ThreadId PostId ] ]
//! [ Threads.⟦Thread⟧
//!   Configuration
//!   Notice
//!   NextThread.ThreadId
//!   NextPost.PostId ]
//! ```
//!
//! ```ethos sketch
//! Organism
//! [ :communication:signal ]
//! [ :communication:emission ]
//! [ :communication:matrix ]
//! []
//! ```

#![allow(non_camel_case_types)]

mod bodies;
mod translator;

pub use flow::Address;

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Subject(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Text(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct FilePath(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct ThreadId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct PostId(pub i64);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct EventId(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Homeserver(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Room(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct CommanderPath(pub String);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub enum Content {
    Text(Text),
    Image(FilePath),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Channel {
    pub homeserver: Homeserver,
    pub room: Room,
    pub commander_path: CommanderPath,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub enum MatrixFailure {
    Unreachable,
    Forbidden,
    UnknownRoom,
    Encryption,
    Other(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub enum State {
    Waiting,
    Flying,
    Posted(EventId),
    Refused(MatrixFailure),
    Unobserved,
    Rootless,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Post {
    pub post_id: PostId,
    pub content: Content,
    pub state: State,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Thread {
    pub thread_id: ThreadId,
    pub address: Address,
    pub subject: Subject,
    pub post_vector: Vec<Post>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub enum Notice {
    Quiet,
    Announced,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Communicator(pub Option<Address>);

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(
    feature = "datom",
    derive(datom_codec::Datomizable, datom_codec::Composing)
)]
pub struct Configuration {
    pub channel_option: Option<Channel>,
    pub communicator: Communicator,
}

pub mod signal {
    use super::{Address, Content, EventId, PostId, Subject, Thread, ThreadId};

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Open_Data {
        pub address: Address,
        pub subject: Subject,
        pub content: Content,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Say_Data {
        pub thread_id: ThreadId,
        pub content: Content,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Heard_Data {
        pub event_id_option: Option<EventId>,
        pub content: Content,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub enum Input {
        Open(Open_Data),
        Say(Say_Data),
        Show(ThreadId),
        Heard(Heard_Data),
        Unread,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Opened_Data {
        pub thread_id: ThreadId,
        pub post_id: PostId,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub enum Refused_Data {
        UnknownThread(ThreadId),
        Unconfigured,
        UnsupportedContent,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub enum Output {
        Opened(Opened_Data),
        Said(PostId),
        Shown(Thread),
        HeardAccepted,
        UnreadAccepted,
        Refused(Refused_Data),
    }
}

pub mod emission {
    use organic_runtime::Emittable;

    use super::{Channel, Content, EventId, MatrixFailure, PostId, Subject};

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Root(pub EventId);

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PostRoot_Data {
        pub post_id: PostId,
        pub channel: Channel,
        pub subject: Subject,
        pub content: Content,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PostInThread_Data {
        pub post_id: PostId,
        pub channel: Channel,
        pub root: Root,
        pub content: Content,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Input {
        PostRoot(PostRoot_Data),
        PostInThread(PostInThread_Data),
        PostUnreadable(Channel),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Rooted_Data {
        pub post_id: PostId,
        pub event_id: EventId,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Unrooted_Data {
        pub post_id: PostId,
        pub matrix_failure: MatrixFailure,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Rooting_Data {
        Rooted(Rooted_Data),
        Unrooted(Unrooted_Data),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Posted_Data {
        pub post_id: PostId,
        pub event_id: EventId,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct Unposted_Data {
        pub post_id: PostId,
        pub matrix_failure: MatrixFailure,
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Posting_Data {
        Posted(Posted_Data),
        Unposted(Unposted_Data),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Announcing_Data {
        Announced,
        Unannounced(MatrixFailure),
    }

    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum Output {
        Rooting(Rooting_Data),
        Posting(Posting_Data),
        Announcing(Announcing_Data),
    }

    /// The emission PostUnreadable carries its Channel alone; its emit is
    /// written on this type, the one emission that has no fields of its own.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct PostUnreadable_Data(pub Channel);

    /// Each emission is emitted by its own emit, written by hand.
    impl Emittable for Input {
        type Outcome = Output;
        fn emit(&self) -> Output {
            match self {
                Input::PostRoot(post_root) => Output::Rooting(post_root.emit()),
                Input::PostInThread(post_in_thread) => Output::Posting(post_in_thread.emit()),
                Input::PostUnreadable(channel) => {
                    Output::Announcing(PostUnreadable_Data(channel.clone()).emit())
                }
            }
        }
    }
}

pub mod matrix {
    use super::{PostId, Thread, ThreadId};

    pub use super::{Configuration, Notice};

    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Threads(pub Vec<Thread>);

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct NextThread(pub ThreadId);

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct NextPost(pub PostId);

    /// The whole of the Matrix file: its five records.
    #[derive(Debug, Clone, PartialEq, Eq)]
    #[cfg_attr(
        feature = "datom",
        derive(datom_codec::Datomizable, datom_codec::Composing)
    )]
    pub struct Memory {
        pub threads: Threads,
        pub configuration: Configuration,
        pub notice: Notice,
        pub next_thread: NextThread,
        pub next_post: NextPost,
    }
}
pub mod organism {
    #[cfg(feature = "trace")]
    use organic_runtime::trace::{Organ, Step, Trace, Witness};
    use organic_runtime::{Body, Bound, Carrier, Death, Deliverable, End, Unobserved};
    use tokio::sync::{mpsc, oneshot};
    use tokio::task::JoinHandle;

    use super::ThreadId;
    use super::emission;
    use super::matrix::Memory;
    use super::signal::{Heard_Data, Input, Open_Data, Output, Say_Data};

    pub struct Seed {
        pub memory: Memory,
        pub bound: Bound,
        pub emission: Bound,
        #[cfg(feature = "trace")]
        pub trace: Trace,
    }

    /// The ends of the emitter, the only thing of it a body is handed.
    pub struct Emitter {
        pub emission: End<emission::Input>,
    }

    struct Carriers {
        emission: Carrier,
    }

    pub enum Reception {
        Asked {
            input: Input,
            answer: oneshot::Sender<Output>,
        },
        Emission(emission::Output),
        EmissionUnobserved(emission::Input, Unobserved),
    }

    impl Deliverable<emission::Input> for Reception {
        fn observed(outcome: emission::Output) -> Self {
            Reception::Emission(outcome)
        }

        fn unobserved(sent: emission::Input, unobserved: Unobserved) -> Self {
            Reception::EmissionUnobserved(sent, unobserved)
        }
    }

    pub struct Organism {
        receptor: mpsc::Receiver<Reception>,
        stopped: oneshot::Receiver<()>,
        emitter: Emitter,
        carriers: Carriers,
        memory: Memory,
        #[cfg(feature = "trace")]
        memory_witness: Witness,
        #[cfg(feature = "trace")]
        trace: Trace,
    }

    #[derive(Clone)]
    pub struct Handle {
        sender: mpsc::Sender<Reception>,
    }

    #[derive(Debug, PartialEq, Eq)]
    pub struct Dead;

    pub struct Life {
        stop: Option<oneshot::Sender<()>>,
        task: JoinHandle<Death>,
        death: Option<Death>,
        #[cfg(feature = "trace")]
        trace: Trace,
    }

    /// The bodies: one for each input and one for each return, written by
    /// hand on the memory, handed the ends of the emitter. A body for a
    /// return answers nobody.
    pub trait Receptive {
        fn open(
            &mut self,
            emitter: &Emitter,
            open: Open_Data,
        ) -> impl std::future::Future<Output = Output> + Send;
        fn say(
            &mut self,
            emitter: &Emitter,
            say: Say_Data,
        ) -> impl std::future::Future<Output = Output> + Send;
        fn show(
            &mut self,
            emitter: &Emitter,
            thread_id: ThreadId,
        ) -> impl std::future::Future<Output = Output> + Send;
        fn heard(
            &mut self,
            emitter: &Emitter,
            heard: Heard_Data,
        ) -> impl std::future::Future<Output = Output> + Send;
        fn unread(&mut self, emitter: &Emitter)
        -> impl std::future::Future<Output = Output> + Send;
        fn emission_rooting(
            &mut self,
            emitter: &Emitter,
            rooting: emission::Rooting_Data,
        ) -> impl std::future::Future<Output = ()> + Send;
        fn emission_posting(
            &mut self,
            emitter: &Emitter,
            posting: emission::Posting_Data,
        ) -> impl std::future::Future<Output = ()> + Send;
        fn emission_announcing(
            &mut self,
            emitter: &Emitter,
            announcing: emission::Announcing_Data,
        ) -> impl std::future::Future<Output = ()> + Send;
        fn emission_unobserved(
            &mut self,
            emitter: &Emitter,
            emission: emission::Input,
            unobserved: Unobserved,
        ) -> impl std::future::Future<Output = ()> + Send;
    }

    impl Organism {
        pub fn start(seed: Seed) -> (Handle, Life) {
            let (sender, receptor) = mpsc::channel(seed.bound.room());
            let (emission, emission_carrier) = Carrier::start(
                seed.emission,
                sender.downgrade(),
                #[cfg(feature = "trace")]
                seed.trace.clone(),
                #[cfg(feature = "trace")]
                Organ::Communication,
            );
            let (stop, stopped) = oneshot::channel();
            let organism = Self {
                receptor,
                stopped,
                emitter: Emitter { emission },
                carriers: Carriers {
                    emission: emission_carrier,
                },
                memory: seed.memory,
                #[cfg(feature = "trace")]
                memory_witness: seed
                    .trace
                    .witness(Organ::Communication, Step::MemoryDropped),
                #[cfg(feature = "trace")]
                trace: seed.trace.clone(),
            };
            let task = tokio::spawn(organism.live());
            (
                Handle { sender },
                Life {
                    stop: Some(stop),
                    task,
                    death: None,
                    #[cfg(feature = "trace")]
                    trace: seed.trace,
                },
            )
        }

        async fn live(mut self) -> Death {
            let death = loop {
                tokio::select! {
                    biased;
                    _ = &mut self.stopped => break Death::Stopped,
                    _ = self.carriers.emission.ended() => break Death::Failed,
                    reception = self.receptor.recv() => match reception {
                        None => break Death::Stopped,
                        Some(Reception::Asked { input, answer }) => {
                            #[cfg(feature = "trace")]
                            self.trace.record(Organ::Communication, Step::Received);
                            let output = match input {
                                Input::Open(open) => Body::new(self.memory.open(&self.emitter, open)).run().await,
                                Input::Say(say) => Body::new(self.memory.say(&self.emitter, say)).run().await,
                                Input::Show(thread_id) => Body::new(self.memory.show(&self.emitter, thread_id)).run().await,
                                Input::Heard(heard) => Body::new(self.memory.heard(&self.emitter, heard)).run().await,
                                Input::Unread => Body::new(self.memory.unread(&self.emitter)).run().await,
                            };
                            match output {
                                Ok(output) => {
                                    let _ = answer.send(output);
                                    #[cfg(feature = "trace")]
                                    self.trace.record(Organ::Communication, Step::Answered);
                                }
                                Err(death) => break death,
                            }
                        }
                        Some(Reception::Emission(outcome)) => {
                            #[cfg(feature = "trace")]
                            self.trace.record(Organ::Communication, Step::Received);
                            let returned = match outcome {
                                emission::Output::Rooting(rooting) => Body::new(self.memory.emission_rooting(&self.emitter, rooting)).run().await,
                                emission::Output::Posting(posting) => Body::new(self.memory.emission_posting(&self.emitter, posting)).run().await,
                                emission::Output::Announcing(announcing) => Body::new(self.memory.emission_announcing(&self.emitter, announcing)).run().await,
                            };
                            if let Err(death) = returned {
                                break death;
                            }
                        }
                        Some(Reception::EmissionUnobserved(post, unobserved)) => {
                            #[cfg(feature = "trace")]
                            self.trace.record(Organ::Communication, Step::Received);
                            if let Err(death) = Body::new(self.memory.emission_unobserved(&self.emitter, post, unobserved)).run().await {
                                break death;
                            }
                        }
                    },
                }
            };
            self.receptor.close();
            #[cfg(feature = "trace")]
            self.trace
                .record(Organ::Communication, Step::ReceptorClosed);
            let mut drained = 0;
            while self.receptor.try_recv().is_ok() {
                drained += 1;
            }
            #[cfg(feature = "trace")]
            self.trace
                .record(Organ::Communication, Step::Drained(drained));
            #[cfg(not(feature = "trace"))]
            let _ = drained;
            self.carriers.emission.close().await;
            #[cfg(feature = "trace")]
            self.trace.record(Organ::Communication, Step::EndsClosed);
            drop(self.memory);
            #[cfg(feature = "trace")]
            drop(self.memory_witness);
            #[cfg(feature = "trace")]
            self.trace
                .record(Organ::Communication, Step::DeathYielded(death));
            death
        }
    }

    impl Handle {
        pub async fn ask(&self, input: Input) -> Result<Output, Dead> {
            let (answer, answered) = oneshot::channel();
            self.sender
                .send(Reception::Asked { input, answer })
                .await
                .map_err(|_| Dead)?;
            answered.await.map_err(|_| Dead)
        }
    }

    impl Life {
        pub async fn dead(&mut self) {
            if self.death.is_none() {
                let death = (&mut self.task).await.unwrap_or(Death::Failed);
                #[cfg(feature = "trace")]
                self.trace
                    .record(Organ::Communication, Step::DeathObserved(death));
                self.death = Some(death);
            }
        }

        pub async fn stop(mut self) -> Death {
            if let Some(stop) = self.stop.take() {
                let _ = stop.send(());
            }
            self.dead().await;
            self.death.take().unwrap_or(Death::Failed)
        }
    }
}
