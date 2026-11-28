//! The Communication Nexus held as an organism, its translator the Commander
//! of communication-commander, with the program it runs a fake and its state
//! a temporary directory of each test's own, its process's and its test's:
//! nothing is posted anywhere. The fake is one fixed file,
//! `tests/fixtures/matrix-commander`, never written while a test runs, so no
//! child spawned meanwhile holds it open for writing. It reads its rehearsal
//! from the first word of the post's last line: `slow <seconds>`, `refuse`,
//! `lose`, `printed` (an event id, then a failing exit); anything else is
//! posted at once. It takes the post from `--message=<text>`, or from the
//! Matrix event on its standard input with `--event=-`, records the call in
//! the test's directory, found from the `--store=` it is given, and prints
//! the post's event id as the commander's JSON output does, at the root and
//! in a thread alike.

use std::path::PathBuf;
use std::time::Duration;

use communication::emission::{
    Announcing_Data, Input as Emission, Output as Outcome, PostRoot_Data,
};
use communication::organism::{Organ, Organism, Probes, Translators};
use communication::signal::{Input, Open_Data, Opened_Data, Output, Refused_Data, Say_Data};
use communication::{
    Address, Channel, CommanderPath, Communicator, Configuration, Content, EventId, Homeserver,
    MatrixFailure, Post, PostId, RoomId, State, Subject, Text, Thread, ThreadId, Translator,
};
use communication_commander::{StateDirectory, StateLock};
use organic_runtime::trace::{Event, Record, Step};
use organic_runtime::{Bound, Death, Rejection, Translated, Translating};
use tokio::time::Instant;

/// The longest a test waits for the organism to move: past it the organism
/// hangs. A test waits on what the organism did, never on the clock, so a
/// slow or stalled machine only makes it slower.
const HANG: Duration = Duration::from_secs(60);

/// One test's directory, holding its record of calls and its state, and the
/// record of the organism's trace. The directory is removed when the test
/// ends.
struct Probe {
    directory: PathBuf,
    trace: Record<Organ>,
}

impl Probe {
    fn new(name: &str) -> Self {
        let directory =
            std::env::temp_dir().join(format!("communication-test-{}-{name}", std::process::id()));
        // Only a dead process of the same id can have left it.
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir(&directory).expect("the test directory is made");
        Self {
            directory,
            trace: Record::default(),
        }
    }

    /// The test's own state, beside its fake: its translator's alone.
    fn state_directory(&self) -> StateDirectory {
        StateDirectory::new(self.directory.join("state"))
    }

    /// The test's own translator, on the test's own state.
    fn translators(&self) -> Translators<Translator> {
        Translators {
            emission: Translator::new(self.state_directory().root()),
        }
    }

    /// The organism started on the test's seed and translator.
    fn start(
        &self,
    ) -> (
        communication::organism::Handle,
        communication::organism::Life,
    ) {
        self.start_with(self.seed())
    }

    /// The organism started on a seed of the test's making.
    fn start_with(
        &self,
        seed: communication::organism::Seed,
    ) -> (
        communication::organism::Handle,
        communication::organism::Life,
    ) {
        Organism::start(
            seed,
            self.translators(),
            Probes {
                trace: self.trace.trace(),
            },
        )
    }

    fn channel(&self) -> Channel {
        Channel {
            homeserver: Homeserver("https://matrix.example".to_owned()),
            room_id: RoomId("#room:matrix.example".to_owned()),
            commander_path: Self::commander_path(),
        }
    }

    /// The fixed fake, in the crate's source: a test runs in its crate's
    /// directory, under cargo and under the Nix check alike.
    fn commander_path() -> CommanderPath {
        let fake = std::env::current_dir()
            .expect("the test runs in its crate's directory")
            .join("tests/fixtures/matrix-commander");
        CommanderPath(fake.display().to_string())
    }

    fn seed(&self) -> communication::organism::Seed {
        communication::organism::Seed {
            memory: communication::matrix::Memory {
                threads: communication::matrix::Threads(Vec::new()),
                configuration: Configuration {
                    channel_option: Some(self.channel()),
                    communicator: Communicator(Some(Self::address())),
                },
                notice: communication::matrix::Notice::Quiet,
                next_thread: communication::matrix::NextThread(ThreadId(1)),
                next_post: communication::matrix::NextPost(PostId(1)),
            },
            bound: Bound::new(64).expect("a bound the queue takes"),
            emission: Bound::new(4).expect("a bound the queue takes"),
        }
    }

    fn address() -> Address {
        Address {
            aspect: flow::Aspect::Psyche,
            topic: flow::Topic("core".to_owned()),
            model: flow::Model::Fable,
        }
    }

    fn text(text: &str) -> Content {
        Content::Text(Text(text.to_owned()))
    }

    /// The calls the fake was given, each the post's last line and the root.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.directory.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    async fn open(handle: &communication::organism::Handle, text: &str) -> Opened_Data {
        match handle
            .ask(Input::Open(Open_Data {
                address: Self::address(),
                subject: Subject("A test".to_owned()),
                content: Self::text(text),
            }))
            .await
        {
            Ok(Output::Opened(opened)) => opened,
            other => panic!("Open was answered {other:?}"),
        }
    }

    async fn say(
        handle: &communication::organism::Handle,
        thread_id: ThreadId,
        text: &str,
    ) -> Output {
        handle
            .ask(Input::Say(Say_Data {
                thread_id,
                content: Self::text(text),
            }))
            .await
            .expect("the organism is alive")
    }

    async fn show(handle: &communication::organism::Handle, thread_id: ThreadId) -> Thread {
        match handle.ask(Input::Show(thread_id)).await {
            Ok(Output::Shown(thread)) => thread,
            other => panic!("Show was answered {other:?}"),
        }
    }

    async fn state(
        handle: &communication::organism::Handle,
        thread_id: ThreadId,
        post_id: PostId,
    ) -> State {
        Self::show(handle, thread_id)
            .await
            .post_vector
            .into_iter()
            .find(|post| post.post_id == post_id)
            .expect("the post is in its thread")
            .state
    }

    /// Waits until the post is neither Waiting nor Flying. Between two
    /// Shows it waits for the organism to take one more reception than it
    /// had taken when it answered the last: a post not landed at a Show
    /// lands only by a reception taken after it.
    async fn landed(
        &self,
        handle: &communication::organism::Handle,
        thread_id: ThreadId,
        post_id: PostId,
    ) -> State {
        let landing = async {
            loop {
                let state = Self::state(handle, thread_id, post_id).await;
                if !matches!(state, State::Waiting | State::Flying) {
                    return state;
                }
                self.trace
                    .reached_times(
                        Self::event(Step::Received),
                        self.received_by_last_answer() + 1,
                    )
                    .await;
            }
        };
        tokio::time::timeout(HANG, landing)
            .await
            .unwrap_or_else(|_| panic!("post {post_id:?} never landed"))
    }

    /// The receptions the organism had taken when it last answered. The test
    /// asks one thing at a time, so that answer is the one it last read.
    fn received_by_last_answer(&self) -> usize {
        let events = self.trace.events();
        let answered = events
            .iter()
            .rposition(|event| *event == Self::event(Step::Answered))
            .unwrap_or_default();
        events[..answered]
            .iter()
            .filter(|event| **event == Self::event(Step::Received))
            .count()
    }

    /// Waits until the organism has taken the step `times` times.
    async fn reached(&self, step: Step, times: usize) {
        tokio::time::timeout(HANG, self.trace.reached_times(Self::event(step), times))
            .await
            .unwrap_or_else(|_| panic!("{step:?} was not reached {times} times"));
    }

    /// What the translator yields of one emission, run as the carrier runs
    /// it, on a blocking thread.
    async fn translated(translator: Translator, emission: Emission) -> Translated<Outcome> {
        tokio::task::spawn_blocking(move || translator.translate(&emission))
            .await
            .expect("the translation ran")
    }

    fn post_root(&self, text: &str) -> Emission {
        Emission::PostRoot(PostRoot_Data {
            post_id: PostId(1),
            channel: self.channel(),
            subject: Subject("A test".to_owned()),
            content: Self::text(text),
        })
    }

    fn event(step: Step) -> Event<Organ> {
        Event {
            organ: Organ::Communication,
            step,
        }
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// Open answers Opened before any outcome exists.
#[tokio::test]
async fn open_answers_opened_before_any_outcome() {
    let probe = Probe::new("open_answers_opened_before_any_outcome");
    let (handle, life) = probe.start();
    let asked = Instant::now();
    let opened = Probe::open(&handle, "slow 0.4").await;
    assert!(asked.elapsed() < Duration::from_millis(100));
    assert_eq!(
        opened,
        Opened_Data {
            thread_id: ThreadId(1),
            post_id: PostId(1)
        }
    );
    assert_eq!(
        Probe::state(&handle, ThreadId(1), PostId(1)).await,
        State::Flying
    );
    assert_eq!(probe.trace.count(Probe::event(Step::Carried)), 0);
    assert!(matches!(
        probe.landed(&handle, ThreadId(1), PostId(1)).await,
        State::Posted(_)
    ));
    assert_eq!(life.stop().await, Death::Stopped);
}

/// Rooted sets the post Posted with its EventId; Show answers the thread.
#[tokio::test]
async fn rooted_sets_the_post_posted_and_show_answers_the_thread() {
    let probe = Probe::new("rooted_sets_the_post_posted");
    let (handle, life) = probe.start();
    Probe::open(&handle, "The reset rule is published.").await;
    let State::Posted(event_id) = probe.landed(&handle, ThreadId(1), PostId(1)).await else {
        panic!("the root was not posted");
    };
    assert!(
        event_id.0.starts_with("$fake-"),
        "the EventId the fake gave: {event_id:?}"
    );
    assert_eq!(
        Probe::say(&handle, ThreadId(1), "The module is landed.").await,
        Output::Said(PostId(2))
    );
    let State::Posted(in_thread) = probe.landed(&handle, ThreadId(1), PostId(2)).await else {
        panic!("the post in the thread was not posted");
    };
    assert!(
        in_thread.0.starts_with("$fake-") && in_thread != event_id,
        "a post in a thread is Posted with its own EventId: {in_thread:?}"
    );
    assert_eq!(
        Probe::show(&handle, ThreadId(1)).await,
        Thread {
            thread_id: ThreadId(1),
            address: Probe::address(),
            subject: Subject("A test".to_owned()),
            post_vector: vec![
                Post {
                    post_id: PostId(1),
                    content: Probe::text("The reset rule is published."),
                    state: State::Posted(event_id.clone()),
                },
                Post {
                    post_id: PostId(2),
                    content: Probe::text("The module is landed."),
                    state: State::Posted(in_thread.clone()),
                },
            ],
        }
    );
    assert_eq!(
        probe.calls(),
        vec![
            "The reset rule is published.|".to_owned(),
            format!("The module is landed.|{}", event_id.0),
        ],
        "the Say was posted in the thread of its root"
    );
    assert_eq!(
        handle.ask(Input::Show(ThreadId(9))).await,
        Ok(Output::Refused(Refused_Data::UnknownThread(ThreadId(9))))
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// A Say before its root is Posted waits; when its root is Refused it is
/// Rootless at once, and a later Say to that thread is admitted Rootless.
#[tokio::test]
async fn a_say_waits_for_its_root() {
    let probe = Probe::new("a_say_waits_for_its_root");
    let (handle, life) = probe.start();
    // Waits, then goes.
    Probe::open(&handle, "slow 0.3").await;
    assert_eq!(
        Probe::say(&handle, ThreadId(1), "after the root").await,
        Output::Said(PostId(2))
    );
    assert_eq!(
        Probe::state(&handle, ThreadId(1), PostId(2)).await,
        State::Waiting
    );
    assert!(matches!(
        probe.landed(&handle, ThreadId(1), PostId(2)).await,
        State::Posted(_)
    ));
    // Rootless with its refused root.
    Probe::open(&handle, "slow 0.2").await;
    let refused_root = Probe::open(&handle, "refuse").await;
    Probe::say(&handle, refused_root.thread_id, "before the refusal").await;
    assert_eq!(
        Probe::state(&handle, refused_root.thread_id, PostId(5)).await,
        State::Waiting
    );
    assert_eq!(
        probe
            .landed(&handle, refused_root.thread_id, refused_root.post_id)
            .await,
        State::Refused(MatrixFailure::Other(
            "the commander exited with status 1: Forbidden".to_owned()
        ))
    );
    assert_eq!(
        Probe::state(&handle, refused_root.thread_id, PostId(5)).await,
        State::Rootless
    );
    assert_eq!(
        Probe::say(&handle, refused_root.thread_id, "after the refusal").await,
        Output::Said(PostId(6)),
        "a Say to a rootless thread is admitted"
    );
    assert_eq!(
        Probe::state(&handle, refused_root.thread_id, PostId(6)).await,
        State::Rootless
    );
    assert!(
        !probe
            .calls()
            .iter()
            .any(|call| call.contains("the refusal")),
        "no post of a rootless thread was sent"
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// An Unobserved root leaves its thread Rootless too: the posts waiting in
/// it, and every later Say.
#[tokio::test]
async fn an_unobserved_root_leaves_its_thread_rootless() {
    let probe = Probe::new("an_unobserved_root_leaves_its_thread_rootless");
    let (handle, life) = probe.start();
    let lost = Probe::open(&handle, "lose").await;
    Probe::say(&handle, lost.thread_id, "before the loss").await;
    assert_eq!(
        probe.landed(&handle, lost.thread_id, lost.post_id).await,
        State::Unobserved
    );
    assert_eq!(
        Probe::state(&handle, lost.thread_id, PostId(2)).await,
        State::Rootless
    );
    assert_eq!(
        Probe::say(&handle, lost.thread_id, "after the loss").await,
        Output::Said(PostId(3))
    );
    assert_eq!(
        Probe::state(&handle, lost.thread_id, PostId(3)).await,
        State::Rootless
    );
    let next = Probe::open(&handle, "another thread").await;
    assert!(matches!(
        probe.landed(&handle, next.thread_id, next.post_id).await,
        State::Posted(_)
    ));
    assert!(
        !probe.calls().iter().any(|call| call.contains("the loss")),
        "no post of a rootless thread was sent"
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// One post in flight at a time, the oldest first.
#[tokio::test]
async fn one_post_in_flight() {
    let probe = Probe::new("one_post_in_flight");
    let (handle, life) = probe.start();
    let first = Probe::open(&handle, "slow 0.05 first").await;
    let second = Probe::open(&handle, "slow 0.05 second").await;
    Probe::say(&handle, first.thread_id, "slow 0.05 third").await;
    for (thread_id, post_id) in [
        (first.thread_id, first.post_id),
        (second.thread_id, second.post_id),
        (first.thread_id, PostId(3)),
    ] {
        assert!(matches!(
            probe.landed(&handle, thread_id, post_id).await,
            State::Posted(_)
        ));
    }
    let carrying: Vec<Step> = probe
        .trace
        .events()
        .into_iter()
        .filter(|event| matches!(event.step, Step::Carrying | Step::Carried))
        .map(|event| event.step)
        .collect();
    assert_eq!(carrying, [Step::Carrying, Step::Carried].repeat(3));
    let lines: Vec<String> = probe
        .calls()
        .iter()
        .map(|call| call.split('|').next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(
        lines,
        ["slow 0.05 first", "slow 0.05 second", "slow 0.05 third"]
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// Unobserved is not sent twice, and what follows goes on.
#[tokio::test]
async fn unobserved_is_not_sent_twice() {
    let probe = Probe::new("unobserved_is_not_sent_twice");
    let (handle, life) = probe.start();
    let lost = Probe::open(&handle, "lose").await;
    let next = Probe::open(&handle, "after the lost one").await;
    assert_eq!(
        probe.landed(&handle, lost.thread_id, lost.post_id).await,
        State::Unobserved
    );
    assert!(matches!(
        probe.landed(&handle, next.thread_id, next.post_id).await,
        State::Posted(_)
    ));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        probe
            .calls()
            .iter()
            .filter(|call| call.starts_with("lose"))
            .count(),
        1
    );
    assert_eq!(
        Probe::state(&handle, lost.thread_id, lost.post_id).await,
        State::Unobserved
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// A printed event id is the post's, however the call then ended: the post
/// is Posted with it, and its thread goes on.
#[tokio::test]
async fn a_printed_event_id_is_the_posts() {
    let probe = Probe::new("a_printed_event_id_is_the_posts");
    let (handle, life) = probe.start();
    let opened = Probe::open(&handle, "printed").await;
    let State::Posted(root) = probe
        .landed(&handle, opened.thread_id, opened.post_id)
        .await
    else {
        panic!("a root whose event id was printed is Posted");
    };
    assert!(root.0.starts_with("$fake-"), "the printed id: {root:?}");
    Probe::say(&handle, opened.thread_id, "printed in the thread").await;
    let State::Posted(in_thread) = probe.landed(&handle, opened.thread_id, PostId(2)).await else {
        panic!("a post in a thread whose event id was printed is Posted");
    };
    assert_ne!(in_thread, root);
    assert_eq!(probe.calls().len(), 2);
    assert_eq!(life.stop().await, Death::Stopped);
}

/// Unread sends one notice while Quiet; Heard quiets it again.
#[tokio::test]
async fn one_notice_for_what_could_not_be_read() {
    let probe = Probe::new("one_notice_for_what_could_not_be_read");
    let (handle, life) = probe.start();
    assert_eq!(handle.ask(Input::Unread).await, Ok(Output::UnreadAccepted));
    assert_eq!(handle.ask(Input::Unread).await, Ok(Output::UnreadAccepted));
    probe.reached(Step::Carried, 1).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(probe.calls().len(), 1, "one notice for two unread messages");
    assert_eq!(
        handle
            .ask(Input::Heard(communication::signal::Heard_Data {
                event_id_option: Some(EventId("$unknown".to_owned())),
                content: Probe::text("a word from him"),
            }))
            .await,
        Ok(Output::HeardAccepted)
    );
    assert_eq!(handle.ask(Input::Unread).await, Ok(Output::UnreadAccepted));
    probe.reached(Step::Carried, 2).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(probe.calls().len(), 2, "heard quiets the notice");
    assert_eq!(life.stop().await, Death::Stopped);
}

/// The emission waits for the lock over the state, which a one-shot call
/// holds for the whole of its call, and goes when it is released.
#[tokio::test]
async fn an_emission_waits_for_the_state_lock() {
    let probe = Probe::new("an_emission_waits_for_the_state_lock");
    let (handle, life) = probe.start();
    let held = StateLock::acquire(&probe.state_directory()).expect("the test holds the state lock");
    let opened = Probe::open(&handle, "while the lock is held").await;
    probe.reached(Step::Carrying, 1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(
        Probe::state(&handle, opened.thread_id, opened.post_id).await,
        State::Flying
    );
    assert!(
        probe.calls().is_empty(),
        "nothing was posted under a held lock"
    );
    drop(held);
    assert!(matches!(
        probe
            .landed(&handle, opened.thread_id, opened.post_id)
            .await,
        State::Posted(_)
    ));
    assert_eq!(probe.calls().len(), 1);
    assert_eq!(life.stop().await, Death::Stopped);
}

/// Two organisms in one process, each with its own translator on its own
/// state: a lock held over the one's state holds nothing of the other's.
#[tokio::test]
async fn two_translators_share_no_state() {
    let held_probe = Probe::new("two_translators_share_no_state_held");
    let free_probe = Probe::new("two_translators_share_no_state_free");
    let (held_handle, held_life) = held_probe.start();
    let (free_handle, free_life) = free_probe.start();
    let held = StateLock::acquire(&held_probe.state_directory())
        .expect("the test holds the one state's lock");
    let waiting = Probe::open(&held_handle, "while its lock is held").await;
    let going = Probe::open(&free_handle, "while the other lock is held").await;
    assert!(matches!(
        free_probe
            .landed(&free_handle, going.thread_id, going.post_id)
            .await,
        State::Posted(_)
    ));
    assert_eq!(
        Probe::state(&held_handle, waiting.thread_id, waiting.post_id).await,
        State::Flying
    );
    assert!(held_probe.calls().is_empty());
    drop(held);
    assert!(matches!(
        held_probe
            .landed(&held_handle, waiting.thread_id, waiting.post_id)
            .await,
        State::Posted(_)
    ));
    assert_eq!(held_probe.calls().len(), 1);
    assert_eq!(free_probe.calls().len(), 1);
    assert_eq!(held_life.stop().await, Death::Stopped);
    assert_eq!(free_life.stop().await, Death::Stopped);
}

/// A commander killed before it printed an event id is Unanswered, not a
/// panic: the post may have been made.
#[tokio::test]
async fn a_killed_commander_is_unanswered() {
    let probe = Probe::new("a_killed_commander_is_unanswered");
    let translator = Translator::new(probe.state_directory().root());
    assert_eq!(
        Probe::translated(translator, probe.post_root("lose")).await,
        Translated::Unanswered
    );
    assert_eq!(probe.calls(), vec!["lose|".to_owned()]);
}

/// A state lock that cannot be taken is Rejected, Unadmitted, and no call
/// is made: here the state is a file, where no directory can be made.
#[tokio::test]
async fn an_untakeable_lock_is_rejected() {
    let probe = Probe::new("an_untakeable_lock_is_rejected");
    let state = probe.directory.join("state");
    std::fs::write(&state, "not a directory").expect("the state is a file");
    let translator = Translator::new(&state);
    assert_eq!(
        Probe::translated(translator, probe.post_root("never posted")).await,
        Translated::Rejected(Rejection::Unadmitted)
    );
    assert!(probe.calls().is_empty(), "no call under no lock");
}

/// In the organism, a post whose lock is not taken is Rejected with its
/// rejection, never Refused nor Unobserved, and its thread is not Rootless:
/// the post after it in its thread waits for it.
#[tokio::test]
async fn a_rejected_post_shows_rejected() {
    let probe = Probe::new("a_rejected_post_shows_rejected");
    std::fs::write(probe.directory.join("state"), "not a directory").expect("the state is a file");
    let (handle, life) = probe.start();
    let rejected = Probe::open(&handle, "never posted").await;
    assert_eq!(
        probe
            .landed(&handle, rejected.thread_id, rejected.post_id)
            .await,
        State::Rejected(Rejection::Unadmitted)
    );
    assert_eq!(probe.trace.count(Probe::event(Step::Carried)), 1);
    Probe::say(&handle, rejected.thread_id, "after the rejection").await;
    assert_eq!(
        Probe::state(&handle, rejected.thread_id, PostId(2)).await,
        State::Waiting
    );
    assert!(probe.calls().is_empty(), "nothing was posted");
    assert_eq!(life.stop().await, Death::Stopped);
}

/// A Rejected post is emitted again at the next event, in its place: a
/// younger post does not pass it, a lock still untakeable rejects it again,
/// and once the lock is taken it lands Posted, the younger after it. Its
/// own rejection does not emit it again.
#[tokio::test]
async fn a_rejected_post_goes_again_in_its_place() {
    let probe = Probe::new("a_rejected_post_goes_again_in_its_place");
    let state = probe.directory.join("state");
    std::fs::write(&state, "not a directory").expect("the state is a file");
    let (handle, life) = probe.start();
    let first = Probe::open(&handle, "first").await;
    assert_eq!(
        probe.landed(&handle, first.thread_id, first.post_id).await,
        State::Rejected(Rejection::Unadmitted)
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        probe.trace.count(Probe::event(Step::Carrying)),
        1,
        "the rejection emits nothing of itself"
    );
    let second = Probe::open(&handle, "second").await;
    assert_eq!(
        Probe::state(&handle, second.thread_id, second.post_id).await,
        State::Waiting,
        "the younger post does not pass the rejected one"
    );
    assert_eq!(
        probe.landed(&handle, first.thread_id, first.post_id).await,
        State::Rejected(Rejection::Unadmitted)
    );
    assert_eq!(probe.trace.count(Probe::event(Step::Carrying)), 2);
    assert_eq!(
        Probe::state(&handle, second.thread_id, second.post_id).await,
        State::Waiting
    );
    std::fs::remove_file(&state).expect("the state is a file no more");
    let third = Probe::open(&handle, "third").await;
    for (thread_id, post_id) in [
        (first.thread_id, first.post_id),
        (second.thread_id, second.post_id),
        (third.thread_id, third.post_id),
    ] {
        assert!(matches!(
            probe.landed(&handle, thread_id, post_id).await,
            State::Posted(_)
        ));
    }
    let lines: Vec<String> = probe
        .calls()
        .iter()
        .map(|call| call.split('|').next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(lines, ["first", "second", "third"]);
    assert_eq!(life.stop().await, Death::Stopped);
}

/// An Unanswered post stays Unobserved: no later event emits it again.
#[tokio::test]
async fn an_unanswered_post_is_not_emitted_again() {
    let probe = Probe::new("an_unanswered_post_is_not_emitted_again");
    let (handle, life) = probe.start();
    let lost = Probe::open(&handle, "lose").await;
    assert_eq!(
        probe.landed(&handle, lost.thread_id, lost.post_id).await,
        State::Unobserved
    );
    let next = Probe::open(&handle, "an event after").await;
    assert!(matches!(
        probe.landed(&handle, next.thread_id, next.post_id).await,
        State::Posted(_)
    ));
    Probe::say(&handle, next.thread_id, "another event after").await;
    assert!(matches!(
        probe.landed(&handle, next.thread_id, PostId(3)).await,
        State::Posted(_)
    ));
    assert_eq!(
        Probe::state(&handle, lost.thread_id, lost.post_id).await,
        State::Unobserved
    );
    assert_eq!(
        probe
            .calls()
            .iter()
            .filter(|call| call.starts_with("lose"))
            .count(),
        1
    );
    assert_eq!(life.stop().await, Death::Stopped);
}

/// A post the end has no room for stays Waiting, not Flying, and goes when
/// a notice returning frees the end, with no Open or Say after it.
#[tokio::test]
async fn a_saturated_post_goes_when_the_end_is_freed() {
    let probe = Probe::new("a_saturated_post_goes_when_the_end_is_freed");
    let mut seed = probe.seed();
    seed.emission = Bound::new(1).expect("a bound the queue takes");
    let (handle, life) = probe.start_with(seed);
    let held = StateLock::acquire(&probe.state_directory()).expect("the test holds the state lock");
    assert_eq!(handle.ask(Input::Unread).await, Ok(Output::UnreadAccepted));
    probe.reached(Step::Carrying, 1).await;
    assert_eq!(
        handle
            .ask(Input::Heard(communication::signal::Heard_Data {
                event_id_option: None,
                content: Probe::text("a word from him"),
            }))
            .await,
        Ok(Output::HeardAccepted)
    );
    assert_eq!(handle.ask(Input::Unread).await, Ok(Output::UnreadAccepted));
    let saturated = Probe::open(&handle, "behind the notices").await;
    assert_eq!(
        Probe::state(&handle, saturated.thread_id, saturated.post_id).await,
        State::Waiting,
        "a post the end did not take is not Flying"
    );
    drop(held);
    assert!(matches!(
        probe
            .landed(&handle, saturated.thread_id, saturated.post_id)
            .await,
        State::Posted(_)
    ));
    assert_eq!(probe.calls().len(), 3);
    assert_eq!(life.stop().await, Death::Stopped);
}

/// The room notice keeps the EventId Matrix gave it.
#[tokio::test]
async fn the_notice_keeps_its_event_id() {
    let probe = Probe::new("the_notice_keeps_its_event_id");
    let translator = Translator::new(probe.state_directory().root());
    let Translated::Observed(Outcome::Announcing(Announcing_Data::Announced(event_id))) =
        Probe::translated(translator, Emission::PostUnreadable(probe.channel())).await
    else {
        panic!("the notice was not announced");
    };
    assert!(
        event_id.0.starts_with("$fake-"),
        "the EventId the fake gave: {event_id:?}"
    );
}
