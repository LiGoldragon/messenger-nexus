//! The translation of room events into Signal inputs: no network, no homeserver.

use communication_hearing::{
    seen::{Admission, Key, Seen},
    translation::{Observed, Skipped, Translator, Verdict},
};
use matrix_sdk::ruma::events::room::{
    encrypted::OriginalSyncRoomEncryptedEvent, message::OriginalSyncRoomMessageEvent,
};
use messenger_core::{
    Content, EventId, Text, ThreadId,
    signal::{Heard_Data, Input},
};
use serde_json::{Value, json};

const OWN: &str = "@nexus:matrix.org";
const LIVING: &str = "@li:matrix.org";
const LOGIN_TIME: u64 = 1_000_000;

fn message(event_id: &str, sender: &str, timestamp: u64, content: Value) -> OriginalSyncRoomMessageEvent {
    serde_json::from_value(json!({
        "type": "m.room.message",
        "event_id": event_id,
        "sender": sender,
        "origin_server_ts": timestamp,
        "content": content,
    }))
    .unwrap()
}

fn text(body: &str) -> Value {
    json!({ "msgtype": "m.text", "body": body })
}

fn in_thread(body: &str, root: &str) -> Value {
    json!({
        "msgtype": "m.text",
        "body": body,
        "m.relates_to": {
            "rel_type": "m.thread",
            "event_id": root,
            "is_falling_back": true,
            "m.in_reply_to": { "event_id": root },
        },
    })
}

fn undecryptable(event_id: &str, sender: &str, timestamp: u64) -> OriginalSyncRoomEncryptedEvent {
    serde_json::from_value(json!({
        "type": "m.room.encrypted",
        "event_id": event_id,
        "sender": sender,
        "origin_server_ts": timestamp,
        "content": {
            "algorithm": "m.megolm.v1.aes-sha2",
            "ciphertext": "AwgAEpABsealed",
            "device_id": "ABCDEFGH",
            "sender_key": "sendersendersender",
            "session_id": "sessionsession",
        },
    }))
    .unwrap()
}

fn translator() -> Translator {
    Translator::new(OWN, LOGIN_TIME)
}

fn heard(thread: Option<&str>, body: &str) -> Input {
    Input::Heard(Heard_Data {
        thread_id_option: thread.map(|root| ThreadId(root.into())),
        content: Content::Text(Text(body.into())),
    })
}

fn admitted(verdict: Verdict) -> (Key, Input) {
    match verdict {
        Verdict::Admit(admitted) => (admitted.key, admitted.input),
        Verdict::Skip(why) => panic!("skipped: {why:?}"),
    }
}

#[test]
fn a_message_outside_any_thread_is_heard_with_no_thread() {
    let event = message("$a", LIVING, LOGIN_TIME + 1, text("Hello."));
    let (key, input) = admitted(translator().translate(&Observed::from_message(&event), &Seen::in_memory()));
    assert_eq!(input, heard(None, "Hello."));
    assert_eq!(key, Key { admission: Admission::Heard, event_id: EventId("$a".into()) });
}

#[test]
fn a_message_in_a_thread_is_heard_with_the_thread_root() {
    let event = message("$reply", LIVING, LOGIN_TIME + 1, in_thread("Use it.", "$root"));
    let (_, input) = admitted(translator().translate(&Observed::from_message(&event), &Seen::in_memory()));
    assert_eq!(input, heard(Some("$root"), "Use it."));
}

#[test]
fn an_emote_is_heard_as_text() {
    let event = message("$e", LIVING, LOGIN_TIME + 1, json!({ "msgtype": "m.emote", "body": "waves" }));
    let (_, input) = admitted(translator().translate(&Observed::from_message(&event), &Seen::in_memory()));
    assert_eq!(input, heard(None, "waves"));
}

#[test]
fn the_own_user_is_not_heard_and_not_unread() {
    let own_message = message("$mine", OWN, LOGIN_TIME + 1, text("Posted by the sender."));
    let own_unreadable = undecryptable("$mine2", OWN, LOGIN_TIME + 1);
    for observed in [Observed::from_message(&own_message), Observed::from_encrypted(&own_unreadable)] {
        assert_eq!(translator().translate(&observed, &Seen::in_memory()), Verdict::Skip(Skipped::OwnUser));
    }
}

#[test]
fn what_came_before_the_login_is_not_heard() {
    let old = message("$old", LIVING, LOGIN_TIME - 1, text("History."));
    let old_unreadable = undecryptable("$old2", LIVING, LOGIN_TIME - 1);
    for observed in [Observed::from_message(&old), Observed::from_encrypted(&old_unreadable)] {
        assert_eq!(translator().translate(&observed, &Seen::in_memory()), Verdict::Skip(Skipped::BeforeLogin));
    }
    let at_login = message("$now", LIVING, LOGIN_TIME, text("At the login."));
    assert!(matches!(
        translator().translate(&Observed::from_message(&at_login), &Seen::in_memory()),
        Verdict::Admit(_)
    ));
}

#[test]
fn an_event_is_admitted_once() {
    let event = message("$a", LIVING, LOGIN_TIME + 1, text("Hello."));
    let observed = Observed::from_message(&event);
    let mut seen = Seen::in_memory();
    let (key, _) = admitted(translator().translate(&observed, &seen));
    seen.record(&key).unwrap();
    assert_eq!(translator().translate(&observed, &seen), Verdict::Skip(Skipped::AlreadySeen));
}

#[test]
fn an_undecryptable_event_is_unread_with_its_event_id_once() {
    let event = undecryptable("$utd", LIVING, LOGIN_TIME + 1);
    let observed = Observed::from_encrypted(&event);
    let mut seen = Seen::in_memory();
    let (key, input) = admitted(translator().translate(&observed, &seen));
    assert_eq!(input, Input::Unread(EventId("$utd".into())));
    assert_eq!(key.admission, Admission::Unread);
    seen.record(&key).unwrap();
    assert_eq!(translator().translate(&observed, &seen), Verdict::Skip(Skipped::AlreadySeen));
}

#[test]
fn an_event_unread_and_later_decrypted_is_heard() {
    let mut seen = Seen::in_memory();
    let unreadable = undecryptable("$late", LIVING, LOGIN_TIME + 1);
    let (key, _) = admitted(translator().translate(&Observed::from_encrypted(&unreadable), &seen));
    seen.record(&key).unwrap();
    let decrypted = message("$late", LIVING, LOGIN_TIME + 1, text("Now readable."));
    let (_, input) = admitted(translator().translate(&Observed::from_message(&decrypted), &seen));
    assert_eq!(input, heard(None, "Now readable."));
}

#[test]
fn an_edit_and_an_image_are_left_out() {
    let edit = message(
        "$edit",
        LIVING,
        LOGIN_TIME + 1,
        json!({
            "msgtype": "m.text",
            "body": "* fixed",
            "m.new_content": { "msgtype": "m.text", "body": "fixed" },
            "m.relates_to": { "rel_type": "m.replace", "event_id": "$a" },
        }),
    );
    assert_eq!(
        translator().translate(&Observed::from_message(&edit), &Seen::in_memory()),
        Verdict::Skip(Skipped::Replacement)
    );
    let image = message(
        "$image",
        LIVING,
        LOGIN_TIME + 1,
        json!({ "msgtype": "m.image", "body": "a.png", "url": "mxc://matrix.org/abc" }),
    );
    assert_eq!(
        translator().translate(&Observed::from_message(&image), &Seen::in_memory()),
        Verdict::Skip(Skipped::Unsupported("m.image".into()))
    );
}

#[test]
fn the_seen_file_survives_a_second_run() {
    let directory = std::env::temp_dir().join(format!("communication-hearing-seen-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("seen");
    let key = Key { admission: Admission::Heard, event_id: EventId("$kept".into()) };
    let mut first = Seen::load(&path).unwrap();
    assert!(!first.contains(&key));
    first.record(&key).unwrap();
    let second = Seen::load(&path).unwrap();
    assert!(second.contains(&key));
    let mode = std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions());
    assert_eq!(mode & 0o777, 0o600);
    std::fs::remove_dir_all(&directory).unwrap();
}
