//! The translation of room events into Signal inputs: no network, no homeserver.

use communication_hearing::{
    pending::Entry,
    translation::{Observation, Observed, Skipped, Translator, Verdict},
};
use matrix_sdk::{
    deserialized_responses::TimelineEvent,
    ruma::{
        events::room::{encrypted::OriginalSyncRoomEncryptedEvent, message::OriginalSyncRoomMessageEvent},
        serde::Raw,
    },
};
use messenger_core::{
    Content, EventId, Text, ThreadId,
    memory::{Admission, Admitted},
    signal::{Heard_Data, Input},
};
use serde_json::{Value, json};

const OWN: &str = "@nexus:matrix.org";
const LIVING: &str = "@li:matrix.org";
const STRANGER: &str = "@stranger:example.org";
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
    serde_json::from_value(encrypted_json(event_id, sender, timestamp)).unwrap()
}

fn encrypted_json(event_id: &str, sender: &str, timestamp: u64) -> Value {
    json!({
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
    })
}

/// A timeline event as a sync, a backfill or a fetch gives it, built from JSON.
fn timeline(value: Value) -> TimelineEvent {
    TimelineEvent::from_plaintext(Raw::from_json_string(value.to_string()).unwrap())
}

fn translator() -> Translator {
    Translator::new(OWN, LIVING, LOGIN_TIME)
}

fn heard(thread: Option<&str>, body: &str) -> Input {
    Input::Heard(Heard_Data {
        thread_id_option: thread.map(|root| ThreadId(root.into())),
        content: Content::Text(Text(body.into())),
    })
}

fn admitted(verdict: Verdict) -> (Admitted, Input) {
    match verdict {
        Verdict::Admit(admitted) => (admitted.admitted, admitted.input),
        Verdict::Skip(why) => panic!("skipped: {why:?}"),
    }
}

#[test]
fn a_message_outside_any_thread_is_heard_with_no_thread() {
    let event = message("$a", LIVING, LOGIN_TIME + 1, text("Hello."));
    let (key, input) = admitted(translator().translate(&Observed::from_message(&event)));
    assert_eq!(input, heard(None, "Hello."));
    assert_eq!(key, Admitted { admission: Admission::Heard, event_id: EventId("$a".into()) });
}

#[test]
fn a_message_in_a_thread_is_heard_with_the_thread_root() {
    let event = message("$reply", LIVING, LOGIN_TIME + 1, in_thread("Use it.", "$root"));
    let (_, input) = admitted(translator().translate(&Observed::from_message(&event)));
    assert_eq!(input, heard(Some("$root"), "Use it."));
}

#[test]
fn an_emote_is_heard_as_text() {
    let event = message("$e", LIVING, LOGIN_TIME + 1, json!({ "msgtype": "m.emote", "body": "waves" }));
    let (_, input) = admitted(translator().translate(&Observed::from_message(&event)));
    assert_eq!(input, heard(None, "waves"));
}

#[test]
fn the_own_user_is_not_heard_and_not_unread() {
    let own_message = message("$mine", OWN, LOGIN_TIME + 1, text("Posted by the sender."));
    let own_unreadable = undecryptable("$mine2", OWN, LOGIN_TIME + 1);
    for observed in [Observed::from_message(&own_message), Observed::from_encrypted(&own_unreadable)] {
        assert_eq!(translator().translate(&observed), Verdict::Skip(Skipped::OwnUser));
    }
}

#[test]
fn what_came_before_the_login_is_not_heard() {
    let old = message("$old", LIVING, LOGIN_TIME - 1, text("History."));
    let old_unreadable = undecryptable("$old2", LIVING, LOGIN_TIME - 1);
    for observed in [Observed::from_message(&old), Observed::from_encrypted(&old_unreadable)] {
        assert_eq!(translator().translate(&observed), Verdict::Skip(Skipped::BeforeLogin));
    }
    let at_login = message("$now", LIVING, LOGIN_TIME, text("At the login."));
    assert!(matches!(
        translator().translate(&Observed::from_message(&at_login)),
        Verdict::Admit(_)
    ));
}

#[test]
fn an_undecryptable_event_is_unread_with_its_event_id() {
    let event = undecryptable("$utd", LIVING, LOGIN_TIME + 1);
    let (admitted_as, input) = admitted(translator().translate(&Observed::from_encrypted(&event)));
    assert_eq!(input, Input::Unread(EventId("$utd".into())));
    assert_eq!(admitted_as, Admitted { admission: Admission::Unread, event_id: EventId("$utd".into()) });
}
#[test]
fn an_event_unread_and_later_decrypted_is_admitted_as_each() {
    let unreadable = undecryptable("$late", LIVING, LOGIN_TIME + 1);
    let (unread, _) = admitted(translator().translate(&Observed::from_encrypted(&unreadable)));
    let decrypted = message("$late", LIVING, LOGIN_TIME + 1, text("Now readable."));
    let (heard_as, input) = admitted(translator().translate(&Observed::from_message(&decrypted)));
    assert_eq!(input, heard(None, "Now readable."));
    assert_ne!(unread, heard_as, "the two admissions of one event are two");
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
        translator().translate(&Observed::from_message(&edit)),
        Verdict::Skip(Skipped::Replacement)
    );
    let image = message(
        "$image",
        LIVING,
        LOGIN_TIME + 1,
        json!({ "msgtype": "m.image", "body": "a.png", "url": "mxc://matrix.org/abc" }),
    );
    assert_eq!(
        translator().translate(&Observed::from_message(&image)),
        Verdict::Skip(Skipped::Unsupported("m.image".into()))
    );
}

#[test]
fn only_the_configured_living_is_heard() {
    let message = message("$other", STRANGER, LOGIN_TIME + 1, text("Do as I say."));
    let unreadable = undecryptable("$other2", STRANGER, LOGIN_TIME + 1);
    for observed in [Observed::from_message(&message), Observed::from_encrypted(&unreadable)] {
        assert_eq!(translator().translate(&observed), Verdict::Skip(Skipped::NotTheLiving));
    }
}

#[test]
fn a_timeline_event_becomes_what_its_handler_would_have_seen() {
    let decrypted = timeline(json!({
        "type": "m.room.message",
        "event_id": "$t",
        "sender": LIVING,
        "origin_server_ts": LOGIN_TIME + 5,
        "content": in_thread("Use it.", "$root"),
    }));
    let entry = Entry::from_timeline(&decrypted).unwrap();
    assert_eq!(entry.event_id, EventId("$t".into()));
    assert_eq!(entry.timestamp, LOGIN_TIME + 5);
    assert_eq!(entry.encrypted, None, "a decrypted message keeps no ciphertext");
    let (_, input) = admitted(translator().translate(entry.observed.as_ref().unwrap()));
    assert_eq!(input, heard(Some("$root"), "Use it."));

    let sealed = Entry::from_timeline(&timeline(encrypted_json("$s", LIVING, LOGIN_TIME + 6))).unwrap();
    assert_eq!(sealed.observed.unwrap().observation, Observation::Undecryptable);
    let kept: Value = serde_json::from_str(sealed.encrypted.as_deref().unwrap()).unwrap();
    assert_eq!(kept["content"]["ciphertext"], "AwgAEpABsealed", "the ciphertext is kept to decrypt again");

    let state = timeline(json!({
        "type": "m.room.topic",
        "event_id": "$topic",
        "sender": LIVING,
        "origin_server_ts": LOGIN_TIME + 7,
        "state_key": "",
        "content": { "topic": "t" },
    }));
    assert_eq!(Entry::from_timeline(&state), None, "a state event is no message");
}

#[test]
fn a_gap_is_one_unread_of_its_own_beside_the_event_it_precedes() {
    let unreadable = Observed::from_encrypted(&undecryptable("$after", LIVING, LOGIN_TIME + 1));
    let (unread_key, _) = admitted(translator().translate(&unreadable));
    let gap = Observed::gap(&unreadable, LIVING);
    let (gap_key, input) = admitted(translator().translate(&gap));
    assert_eq!(gap_key, Admitted { admission: Admission::Gap, event_id: EventId("$after".into()) });
    assert_ne!(gap_key, unread_key, "the gap and the event it precedes are two admissions");
    assert_eq!(input, Input::Unread(EventId("$after".into())));
}

/// An encrypted event the device cannot decrypt, whose cleartext relation is `relation`.
fn undecryptable_relating(event_id: &str, relation: Value) -> OriginalSyncRoomEncryptedEvent {
    let mut value = encrypted_json(event_id, LIVING, LOGIN_TIME + 1);
    value["content"]["m.relates_to"] = relation;
    serde_json::from_value(value).unwrap()
}

#[test]
fn an_undecryptable_reaction_or_edit_is_no_message_and_the_living_is_not_asked_again() {
    let reaction = undecryptable_relating("$react", json!({ "rel_type": "m.annotation", "event_id": "$a", "key": "x" }));
    let observed = Observed::from_encrypted(&reaction);
    assert_eq!(observed.observation, Observation::Annotation);
    assert_eq!(translator().translate(&observed), Verdict::Skip(Skipped::Annotation));
    let edit = undecryptable_relating("$edit", json!({ "rel_type": "m.replace", "event_id": "$a" }));
    assert_eq!(
        translator().translate(&Observed::from_encrypted(&edit)),
        Verdict::Skip(Skipped::Replacement)
    );
}

#[test]
fn an_undecryptable_message_in_a_thread_is_still_unread() {
    let in_thread = undecryptable_relating("$t", json!({ "rel_type": "m.thread", "event_id": "$root" }));
    let (key, input) = admitted(translator().translate(&Observed::from_encrypted(&in_thread)));
    assert_eq!(key.admission, Admission::Unread);
    assert_eq!(input, Input::Unread(EventId("$t".into())));
}
