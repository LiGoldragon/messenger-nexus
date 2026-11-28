//! An event heard becomes a Signal input run through the core operation in
//! this process, with a stub flow client and a stub commander for its two
//! emissions: no network. What was admitted is remembered in the Memory.

use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};

use communication_commander::{Answer, Fault, OneShot};
use communication_hearing::{
    listen::{Processor, Settled, read_configuration, refusal_is_final, refusal_kind, settle_answer, told},
    pending::{Entry, Pending, UndecryptedSet},
    translation::{Observation, Observed, Translator},
};
use messenger_core::{
    EventId, FlowFailure, MatrixFailure, Reason, Refusal, ThreadId,
    memory::{Admission, Admitted, EventTime, Since, Waiting},
    meta_signal_schema::Input as MetaInput,
    signal::Output,
};

const LOGIN_TIME: u64 = 1_000;

/// A stub written and run while another thread forks may meet a busy text
/// file; each test that writes a stub holds this lock for its whole run.
static STUBS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_stub_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    STUBS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("communication-hearing-process-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A program that records its arguments in `argv` beside itself, then runs the body.
fn stub(directory: &Path, name: &str, body: &str) -> PathBuf {
    let program = directory.join(name);
    fs::write(&program, format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done >> \"{}.argv\"\n{body}\n", program.display())).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    program
}

const LIVING: &str = "@li:matrix.org";

fn said(event_id: &str, thread: Option<&str>, body: &str, timestamp: u64) -> Observed {
    Observed {
        event_id: EventId(event_id.into()),
        sender: LIVING.into(),
        timestamp,
        observation: Observation::Text {
            thread: thread.map(|root| ThreadId(root.into())),
            text: body.into(),
        },
    }
}

fn text(event_id: &str, thread: Option<&str>) -> Observed {
    said(event_id, thread, "Use it an hour before it expires.", LOGIN_TIME + 1)
}

fn never() -> bool {
    false
}

fn unreadable(event_id: &str) -> Observed {
    Observed {
        observation: Observation::Undecryptable,
        ..text(event_id, None)
    }
}

fn configure(state: &Path, commander: &Path, flow: &Path) {
    let one_shot = OneShot::new(state);
    for datom in [
        "Configure.Homeserver.«https://matrix.org»".to_owned(),
        "Configure.RoomId.«!room:matrix.org»".to_owned(),
        format!("Configure.CommanderPath.«{}»", commander.display()),
        "Configure.Communicator.{ Psyche core Fable }".to_owned(),
        format!("Configure.FlowClientPath.«{}»", flow.display()),
        format!("Configure.LivingUserId.«{LIVING}»"),
        format!("Configure.CredentialsPath.«{}»", state.join("sending/credentials.json").display()),
        format!("Configure.StorePath.«{}»", state.join("sending/store").display()),
    ] {
        let input: MetaInput = OneShot::read(&datom).unwrap();
        assert_eq!(one_shot.meta_input(input).unwrap().text, "Configured");
    }
}

fn processor(state: &Path) -> Processor {
    Processor::new(Translator::new("@nexus:matrix.org", LIVING, LOGIN_TIME), OneShot::new(state))
}

fn waiting(state: &Path) -> Vec<Waiting> {
    OneShot::new(state).hearing().unwrap().waiting_vector
}

fn admitted(state: &Path) -> Vec<Admitted> {
    OneShot::new(state).hearing().unwrap().admitted_vector
}

fn argv(program: &Path) -> String {
    fs::read_to_string(format!("{}.argv", program.display())).unwrap_or_default()
}

#[test]
fn a_heard_message_is_delivered_once_to_the_communicator() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("heard");
    let state = scratch.0.join("state");
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$root\"}'");
    configure(&state, &commander, &flow);

    let mut first = processor(&state);
    first.process(&text("$a", None));
    first.process(&text("$a", None));
    let delivered = argv(&flow);
    assert_eq!(delivered.matches("Send.{ { Psyche core Fable }").count(), 1, "{delivered}");
    assert!(delivered.contains("«outside any thread»"));

    // A second run on the same Memory hears nothing again.
    let mut second = processor(&state);
    second.process(&text("$a", None));
    assert_eq!(argv(&flow).matches("Send.{").count(), 1);
    assert_eq!(
        admitted(&state),
        vec![Admitted { admission: Admission::Heard, event_id: EventId("$a".into()) }]
    );
}

#[test]
fn a_refused_heard_is_not_remembered() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("refused");
    let state = scratch.0.join("state");
    // Nothing is configured: the operation refuses, for a reason that may pass.
    let mut refusing = processor(&state);
    assert_eq!(refusing.process(&text("$a", None)), Settled::Transient);
    assert!(admitted(&state).is_empty());
}

#[test]
fn an_event_refused_for_a_passing_reason_waits_and_is_heard_on_the_next_run() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("waits");
    let state = scratch.0.join("state");
    let mut pending = Pending::recall(OneShot::new(&state)).unwrap();
    pending.push(Entry::observed(text("$a", None), None));
    pending.save().unwrap();

    // Unconfigured: kept, in the Memory too.
    let mut first = processor(&state);
    assert!(!first.drain(&mut pending, &mut UndecryptedSet::in_memory(), &never));
    assert_eq!(waiting(&state), vec![Waiting { event_id: EventId("$a".into()), event_time: EventTime(1_001) }]);
    assert!(admitted(&state).is_empty(), "nothing is remembered admitted before it is accepted");

    // The next run recalls the pending events; the event waits to be fetched.
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$root\"}'");
    configure(&state, &commander, &flow);
    let mut second = processor(&state);
    let mut restarted = Pending::recall(OneShot::new(&state)).unwrap();
    assert_eq!(restarted.unobserved(), vec![EventId("$a".into())]);
    assert!(!second.drain(&mut restarted, &mut UndecryptedSet::in_memory(), &never), "an unfetched event holds the queue");
    assert_eq!(argv(&flow), "");

    // Fetched again, it is heard once, and leaves the pending events.
    restarted.push(Entry::observed(text("$a", None), None));
    assert!(second.drain(&mut restarted, &mut UndecryptedSet::in_memory(), &never));
    assert_eq!(argv(&flow).matches("Send.{").count(), 1);
    assert!(waiting(&state).is_empty());
    assert_eq!(admitted(&state), vec![Admitted { admission: Admission::Heard, event_id: EventId("$a".into()) }]);
}

#[test]
fn a_flow_that_fails_holds_the_queue_in_the_order_spoken() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("order");
    let state = scratch.0.join("state");
    let ready = scratch.0.join("ready");
    let flow = stub(
        &scratch.0,
        "flow",
        &format!("[ -f '{}' ] || exit 1\necho 'SendAccepted.{{ m2x9 0 Queued }}'", ready.display()),
    );
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$root\"}'");
    configure(&state, &commander, &flow);
    let mut processor = processor(&state);
    let mut pending = Pending::in_memory();
    // Pushed out of order; kept in the order of their time.
    pending.push(Entry::observed(said("$second", None, "Second.", LOGIN_TIME + 2), None));
    pending.push(Entry::observed(said("$first", None, "First.", LOGIN_TIME + 1), None));

    assert!(!processor.drain(&mut pending, &mut UndecryptedSet::in_memory(), &never));
    assert_eq!(argv(&flow).matches("Send.{").count(), 1, "the second waits behind the first");
    assert_eq!(pending.entries().len(), 2);

    fs::write(&ready, "").unwrap();
    assert!(processor.drain(&mut pending, &mut UndecryptedSet::in_memory(), &never));
    let delivered = argv(&flow);
    let (first, second) = (delivered.rfind("First.").unwrap(), delivered.rfind("Second.").unwrap());
    assert!(first < second, "heard in the order spoken: {delivered}");
}

#[test]
fn a_reply_to_an_unknown_thread_is_settled_for_good() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("unknown");
    let state = scratch.0.join("state");
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$root\"}'");
    configure(&state, &commander, &flow);
    let mut processor = processor(&state);
    let mut pending = Pending::in_memory();
    pending.push(Entry::observed(text("$reply", Some("$nowhere")), None));
    pending.push(Entry::observed(said("$next", None, "Next.", LOGIN_TIME + 2), None));
    assert!(processor.drain(&mut pending, &mut UndecryptedSet::in_memory(), &never));
    assert_eq!(argv(&flow).matches("Send.{").count(), 1, "the next is heard; the unknown thread is not retried");
    assert!(!processor.admitted().contains(&EventId("$reply".into())));
}

#[test]
fn a_stop_leaves_every_event_pending() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("stop");
    let state = scratch.0.join("state");
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$root\"}'");
    configure(&state, &commander, &flow);
    let mut processor = processor(&state);
    let mut pending = Pending::recall(OneShot::new(&state)).unwrap();
    pending.push(Entry::observed(text("$a", None), None));
    pending.save().unwrap();
    assert!(!processor.drain(&mut pending, &mut UndecryptedSet::in_memory(), &|| true));
    assert_eq!(argv(&flow), "");
    assert_eq!(Pending::recall(OneShot::new(&state)).unwrap().unobserved(), vec![EventId("$a".into())]);
}

#[test]
fn an_unread_waits_for_its_key_and_is_heard_when_it_decrypts() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("late-key");
    let state = scratch.0.join("state");
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$notice\"}'");
    configure(&state, &commander, &flow);
    let mut processor = processor(&state);
    let mut undecrypted = UndecryptedSet::recall(OneShot::new(&state)).unwrap();
    let mut pending = Pending::in_memory();
    pending.push(Entry::observed(unreadable("$late"), Some("{\n \"ciphertext\": \"sealed\" }".into())));
    assert!(processor.drain(&mut pending, &mut undecrypted, &never));
    assert_eq!(argv(&commander).matches("-m").count(), 1, "the notice is posted");
    let kept = UndecryptedSet::recall(OneShot::new(&state)).unwrap();
    assert_eq!(kept.events().len(), 1);
    assert_eq!(kept.events()[0].encrypted, r#"{"ciphertext":"sealed"}"#, "kept on one line");

    // Its key came: the decrypted event is heard, and leaves the set.
    pending.push(Entry::observed(text("$late", None), None));
    assert!(processor.drain(&mut pending, &mut undecrypted, &never));
    assert_eq!(argv(&flow).matches("Send.{").count(), 1);
    assert!(UndecryptedSet::recall(OneShot::new(&state)).unwrap().events().is_empty());
    assert!(OneShot::new(&state).hearing().unwrap().undecrypted_vector.is_empty());
}

#[test]
fn which_refusals_are_final() {
    let answer = |output: Output| Ok::<_, Fault>(Answer { text: OneShot::write(&output), refused: true });
    for (refusal, final_) in [
        (Refusal::UnknownThread(ThreadId("$x".into())), true),
        (Refusal::UnsupportedContent, true),
        (Refusal::MatrixFailure(MatrixFailure::Unobserved), true),
        (Refusal::Unconfigured, false),
        (Refusal::Memory(Reason("unreadable".into())), false),
        (Refusal::MatrixFailure(MatrixFailure::Unreachable), false),
        (Refusal::MatrixFailure(MatrixFailure::Forbidden), false),
        (Refusal::FlowFailure(FlowFailure::Unrecognised("".into())), true),
        (Refusal::FlowFailure(FlowFailure::Signalled), false),
        (Refusal::FlowFailure(FlowFailure::Exited(messenger_core::ExitStatus(1))), false),
        (Refusal::FlowFailure(FlowFailure::Refused("SendRefused".into())), false),
    ] {
        assert_eq!(refusal_is_final(&refusal), final_, "{refusal:?}");
        let settled = settle_answer(&answer(Output::Refused(refusal.clone())));
        assert_eq!(settled, if final_ { Settled::Final } else { Settled::Transient }, "{refusal:?}");
    }
    assert_eq!(settle_answer(&Err(Fault::State("locking".into()))), Settled::Transient);
    assert_eq!(settle_answer(&Err(Fault::Memory("unwritable".into()))), Settled::Transient);
    assert_eq!(settle_answer(&Err(Fault::Datom("bad".into()))), Settled::Final);
    assert!(matches!(
        settle_answer(&Ok(Answer { text: OneShot::write(&Output::HeardAccepted), refused: false })),
        Settled::Accepted(_)
    ));
}

#[test]
fn the_living_is_read_from_the_configuration() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("living");
    let state = scratch.0.join("state");
    assert_eq!(read_configuration(&state).unwrap().living_user_id_option, None);
    let flow = stub(&scratch.0, "flow", "true");
    configure(&state, &flow, &flow);
    let configuration = read_configuration(&state).unwrap();
    assert_eq!(configuration.living_user_id_option.unwrap().0, LIVING);
}

#[test]
fn unreadable_events_make_one_notice_until_the_living_is_heard() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("unread");
    let state = scratch.0.join("state");
    let flow = stub(&scratch.0, "flow", "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let commander = stub(&scratch.0, "commander", "echo '{\"event_id\":\"$notice\"}'");
    configure(&state, &commander, &flow);
    let mut processor = processor(&state);

    processor.process(&unreadable("$u1"));
    processor.process(&unreadable("$u2"));
    assert_eq!(argv(&commander).matches("-m").count(), 1, "one notice for two events");

    processor.process(&text("$heard", None));
    processor.process(&unreadable("$u3"));
    assert_eq!(argv(&commander).matches("-m").count(), 2, "the notice is allowed again after a Heard");
}

#[test]
fn a_refusal_is_logged_by_its_kind_and_never_with_the_words_given_back() {
    let echoed = "SendRefused.{ the living's words echoed back }";
    for refusal in [
        Refusal::FlowFailure(FlowFailure::Refused(echoed.into())),
        Refusal::FlowFailure(FlowFailure::Unrecognised(echoed.into())),
        Refusal::MatrixFailure(MatrixFailure::Other(echoed.into())),
    ] {
        let answer = Answer { text: OneShot::write(&Output::Refused(refusal)), refused: true };
        let told = told(&answer);
        assert!(told.starts_with("Refused."), "{told}");
        assert!(!told.contains("echoed"), "{told}");
    }
    let accepted = Answer { text: OneShot::write(&Output::HeardAccepted), refused: false };
    assert_eq!(told(&accepted), accepted.text);
    assert_eq!(
        refusal_kind(&Refusal::FlowFailure(FlowFailure::Signalled)),
        "FlowFailure.Signalled"
    );
}

#[test]
fn the_login_time_is_remembered_in_the_memory() {
    let scratch = Scratch::new("since");
    let state = scratch.0.join("state");
    assert_eq!(OneShot::new(&state).hearing().unwrap().since_option, None);
    OneShot::new(&state).begin_hearing(Since(1_234)).unwrap();
    assert_eq!(OneShot::new(&state).hearing().unwrap().since_option, Some(Since(1_234)));
}
