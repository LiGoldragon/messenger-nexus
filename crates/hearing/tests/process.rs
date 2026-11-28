//! An event heard becomes a Signal input run through the core operation in
//! this process, with a stub flow client and a stub commander for its two
//! emissions: no network. What was admitted is remembered in the Memory.

use std::{fs, os::unix::fs::PermissionsExt, path::{Path, PathBuf}};

use communication_commander::OneShot;
use communication_hearing::{
    listen::Processor,
    translation::{Observation, Observed, Translator},
};
use messenger_core::{
    EventId, ThreadId,
    memory::{Admission, Admitted, Since},
    meta_signal_schema::Input as MetaInput,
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

fn text(event_id: &str, thread: Option<&str>) -> Observed {
    Observed {
        event_id: EventId(event_id.into()),
        sender: "@li:matrix.org".into(),
        timestamp: LOGIN_TIME + 1,
        observation: Observation::Text {
            thread: thread.map(|root| ThreadId(root.into())),
            text: "Use it an hour before it expires.".into(),
        },
    }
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
        format!("Configure.CredentialsPath.«{}»", state.join("sending/credentials.json").display()),
        format!("Configure.StorePath.«{}»", state.join("sending/store").display()),
    ] {
        let input: MetaInput = OneShot::read(&datom).unwrap();
        assert_eq!(one_shot.meta_input(input).unwrap().text, "Configured");
    }
}

fn processor(state: &Path) -> Processor {
    Processor::new(Translator::new("@nexus:matrix.org", LOGIN_TIME), OneShot::new(state))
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
    // Nothing is configured: the operation refuses.
    let mut refusing = processor(&state);
    refusing.process(&text("$a", Some("$root")));
    assert!(admitted(&state).is_empty());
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
fn the_login_time_is_remembered_in_the_memory() {
    let scratch = Scratch::new("since");
    let state = scratch.0.join("state");
    assert_eq!(OneShot::new(&state).hearing().unwrap().since_option, None);
    OneShot::new(&state).begin_hearing(Since(1_234)).unwrap();
    assert_eq!(OneShot::new(&state).hearing().unwrap().since_option, Some(Since(1_234)));
}
