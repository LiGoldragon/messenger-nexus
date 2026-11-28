//! The pending file, the undecrypted set and the reached time, across runs: no network.

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

use communication_hearing::{
    pending::{Entry, Pending, Reached, UndecryptedSet},
    translation::{Observation, Observed},
};
use messenger_core::EventId;

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("communication-hearing-pending-{}-{name}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn observed(event_id: &str, timestamp: u64) -> Observed {
    Observed {
        event_id: EventId(event_id.into()),
        sender: "@li:matrix.org".into(),
        timestamp,
        observation: Observation::Text { thread: None, text: "a body never written".into() },
    }
}

#[test]
fn the_pending_file_keeps_ids_and_times_in_order_and_no_body() {
    let scratch = Scratch::new("order");
    let path = scratch.0.join("pending");
    let mut pending = Pending::load(&path).unwrap();
    pending.push(Entry::observed(observed("$b", 20), None));
    pending.push(Entry::observed(observed("$a", 10), None));
    pending.push(Entry::observed(observed("$b", 20), None));
    pending.save().unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert_eq!(text, "$a 10\n$b 20\n");
    assert!(!text.contains("body"));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);

    let mut again = Pending::load(&path).unwrap();
    assert_eq!(again.unobserved(), vec![EventId("$a".into()), EventId("$b".into())]);
    again.push(Entry::observed(observed("$a", 10), None));
    assert_eq!(again.unobserved(), vec![EventId("$b".into())], "a fetch fills the entry it was for");
    assert_eq!(again.entries().len(), 2);
}

#[test]
fn what_waits_too_long_is_let_go() {
    let mut pending = Pending::in_memory();
    pending.push(Entry::observed(observed("$old", 10), None));
    pending.push(Entry::observed(observed("$new", 1_000), None));
    let expired = pending.expire(1_050, 100);
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].event_id, EventId("$old".into()));
    assert!(pending.contains(&EventId("$new".into())));

    let mut undecrypted = UndecryptedSet::in_memory();
    undecrypted.insert(EventId("$u".into()), 10, "{}");
    assert_eq!(undecrypted.expire(1_050, 100), vec![EventId("$u".into())]);
}

#[test]
fn the_undecrypted_set_survives_a_restart() {
    let scratch = Scratch::new("undecrypted");
    let path = scratch.0.join("undecrypted");
    let mut set = UndecryptedSet::load(&path).unwrap();
    set.insert(EventId("$u".into()), 42, "{\"content\": {\"ciphertext\": \"a b\"}}");
    set.insert(EventId("$u".into()), 42, "{}");
    set.save().unwrap();
    let again = UndecryptedSet::load(&path).unwrap();
    assert_eq!(again.events().len(), 1);
    assert_eq!(again.events()[0].timestamp, 42);
    assert_eq!(again.events()[0].encrypted, r#"{"content":{"ciphertext":"a b"}}"#);
}

#[test]
fn the_reached_time_only_moves_forward_and_starts_at_the_login() {
    let scratch = Scratch::new("reached");
    let path = scratch.0.join("reached");
    let mut reached = Reached::load(&path, 100).unwrap();
    assert_eq!(reached.timestamp(), 100);
    reached.advance(50).unwrap();
    assert_eq!(reached.timestamp(), 100);
    reached.advance(500).unwrap();
    assert_eq!(Reached::load(&path, 100).unwrap().timestamp(), 500);
}
