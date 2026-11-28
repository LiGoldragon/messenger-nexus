//! The one-shot command end to end against a stub commander and a stub flow
//! client, in a state directory of its own: the binaries as a person runs them.

mod support;

use std::{
    path::Path,
    process::{Command, Output},
};

use communication_commander::{FileMemory, OneShot};
use messenger_core::operations::Remembering;
use support::{Scratch, Stub, one_stub_at_a_time};

const COMMUNICATION: &str = env!("CARGO_BIN_EXE_communication");
const COMMUNICATION_META: &str = env!("CARGO_BIN_EXE_communication-meta");

fn run(program: &str, state: &Path, datom: &str) -> Output {
    Command::new(program).arg(state).arg(datom).output().unwrap()
}

fn out(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn configure(state: &Path, datom: &str) {
    let output = run(COMMUNICATION_META, state, datom);
    assert_eq!(out(&output), "Configured", "{datom}");
    assert_eq!(output.status.code(), Some(0));
}

#[test]
fn open_without_configuration_is_refused_and_exits_non_zero() {
    let scratch = Scratch::new("unconfigured");
    let state = scratch.path().join("state");
    let output = run(COMMUNICATION, &state, "Open.{ { Mind core Sol } «Subject» Text.«Words» }");
    assert_eq!(out(&output), "Refused.Unconfigured");
    assert_eq!(output.status.code(), Some(1));
}

#[test]
fn a_datom_that_does_not_read_exits_two_and_touches_nothing() {
    let scratch = Scratch::new("bad-datom");
    let state = scratch.path().join("state");
    let output = run(COMMUNICATION, &state, "Open.{ }");
    assert_eq!(output.status.code(), Some(2));
    assert!(!state.exists());
    let output = Command::new(COMMUNICATION).output().unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn configure_observe_open_say_and_hear_in_one_state() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("whole");
    let state = scratch.path().join("state");
    let commander = Stub::new(&scratch, r#"printf '%s\n' '{"event_id":"$root1","room_id":"!r"}'"#);
    let flow_scratch = Scratch::new("whole-flow");
    let flow_client = Stub::new(&flow_scratch, "echo 'SendAccepted.{ m2x9 0 Queued }'");

    configure(&state, "Configure.Homeserver.«https://matrix.org»");
    configure(&state, "Configure.RoomId.«#athena-communication-nexus:matrix.org»");
    configure(&state, "Configure.LivingUserId.«@li:matrix.org»");
    configure(&state, &format!("Configure.CommanderPath.«{}»", commander.program().display()));
    configure(&state, "Configure.Communicator.{ Psyche core Fable }");
    configure(&state, &format!("Configure.FlowClientPath.«{}»", flow_client.program().display()));

    let observed = run(COMMUNICATION_META, &state, "Observe");
    assert_eq!(observed.status.code(), Some(0));
    assert!(out(&observed).starts_with("Observed."), "{}", out(&observed));
    assert!(out(&observed).contains("https://matrix.org"));

    let opened = run(COMMUNICATION, &state, "Open.{ { Mind core Sol } «The reset rule» Text.«Reset.2 is published.» }");
    assert_eq!(out(&opened), "Opened.$root1", "{}", String::from_utf8_lossy(&opened.stderr));
    let argv = commander.argv().unwrap();
    assert_eq!(argv[..6], [
        "-c".to_owned(),
        state.join("sending/credentials.json").display().to_string(),
        "-s".to_owned(),
        state.join("sending/store").display().to_string(),
        "-r".to_owned(),
        "#athena-communication-nexus:matrix.org".to_owned(),
    ]);

    let said = run(COMMUNICATION, &state, "Say.{ $root1 Text.«Landed.» }");
    assert_eq!(out(&said), "Said", "{}", String::from_utf8_lossy(&said.stderr));
    let thread_event: serde_json::Value = serde_json::from_str(&commander.stdin()).unwrap();
    assert_eq!(thread_event["content"]["body"], "Landed.");

    let unknown = run(COMMUNICATION, &state, "Say.{ $nothing Text.«Lost.» }");
    assert_eq!(out(&unknown), "Refused.UnknownThread.$nothing");
    assert_eq!(unknown.status.code(), Some(1));

    let heard = run(COMMUNICATION, &state, "Heard.{ Some.$root1 Text.«Use it.» }");
    assert_eq!(out(&heard), "HeardAccepted", "{}", String::from_utf8_lossy(&heard.stderr));
    assert!(flow_client.argv().unwrap()[0].starts_with("Send.{ { Mind core Sol } MiddleAbrupt.Living.{ «The reset rule» «Use it.» } }"));

    let outside = run(COMMUNICATION, &state, "Heard.{ None Text.«Hello.» }");
    assert_eq!(out(&outside), "HeardAccepted");
    assert!(flow_client.argv().unwrap()[0].starts_with("Send.{ { Psyche core Fable } MiddleAbrupt.Living.{ «outside any thread» «Hello.» } }"));

    // An Unread carries the event id it could not read; one notice at room level.
    let unread = run(COMMUNICATION, &state, "Unread.$utd1");
    assert_eq!(out(&unread), "UnreadAccepted", "{}", String::from_utf8_lossy(&unread.stderr));
    let again = run(COMMUNICATION, &state, "Unread.$utd2");
    assert_eq!(out(&again), "UnreadAccepted");

    assert!(state.join("memory").exists());
    assert!(state.join("lock").exists());
}

#[test]
fn a_typed_input_runs_as_its_datom_does() {
    use messenger_core::{EventId, signal::Input};
    let scratch = Scratch::new("typed");
    let state = scratch.path().join("state");
    // Unconfigured: the notice is refused the same way by both routes.
    let typed = OneShot::new(&state).ordinary_input(Input::Unread(EventId("$utd".into()))).unwrap();
    let text = OneShot::new(&state).ordinary("Unread.$utd").unwrap();
    assert_eq!(typed, text);
    assert_eq!(typed.text, "Refused.Unconfigured");
    assert!(typed.refused);
}

#[test]
fn two_calls_at_once_each_see_the_other_whole() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("concurrent");
    let state = scratch.path().join("state");
    let commander = Stub::new(&scratch, "sleep 1\nprintf '%s\\n' '{\"event_id\":\"$e\"}'");
    for datom in [
        "Configure.Homeserver.«h»",
        "Configure.RoomId.«!r:h»",
        &format!("Configure.CommanderPath.«{}»", commander.program().display()),
    ] {
        let one_shot = OneShot::new(&state);
        assert_eq!(one_shot.meta(datom).unwrap().text, "Configured");
    }
    let handles: Vec<_> = (0..4)
        .map(|number| {
            let state = state.clone();
            std::thread::spawn(move || {
                let datom = format!("Open.{{ {{ Mind core Sol }} «Subject {number}» Text.«x» }}");
                OneShot::new(&state).ordinary(&datom).unwrap().text
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), "Opened.$e");
    }
    // The memory kept every opening: none was lost to another's write.
    let kept = FileMemory::new(state.join("memory")).recall().unwrap();
    assert_eq!(kept.thread_vector.len(), 4);
}
