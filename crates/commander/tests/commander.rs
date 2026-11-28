//! The Commander against stub executables written by the test: no network, no
//! Matrix. Each proves the exact argv, the standard input, and how the call's
//! end is mapped.

mod support;

use std::path::Path;

use communication_commander::{
    Commander, FlowClient, StateDirectory,
    commander::{
        ImageType, MAY_HAVE_POSTED, UNREADABLE_NOTICE, Upload, event_id, root_text, thread_event,
    },
    one_shot::block_on,
};
use messenger_core::{
    Content, ExitStatus, FilePath, FlowFailure, FlowClientPath, MatrixFailure, Subject, Text,
    ThreadId,
    emission::{
        About, Announcing_Data, Deliver_Data, Delivery_Data, PostInThread_Data, PostRoot_Data,
        PostUnreadable_Data, Posting_Data, Rooting_Data,
    },
    operations::Emitting,
};
use support::{ROOM, Scratch, Stub, channel, one_stub_at_a_time};

const STATE: &str = "/state";
const EVENT_LINE: &str = r#"printf '%s\n' '{"event_id":"$x","room_id":"!r"}'"#;

fn commander() -> Commander {
    Commander::new(&StateDirectory::new(STATE))
}

fn paths() -> [String; 4] {
    [
        "-c".into(),
        "/state/sending/credentials.json".into(),
        "-s".into(),
        "/state/sending/store".into(),
    ]
}

fn expected(rest: &[&str]) -> Vec<String> {
    let mut words: Vec<String> = paths().into();
    words.extend(["-r".to_owned(), ROOM.to_owned()]);
    words.extend(rest.iter().map(|word| (*word).to_owned()));
    words
}

fn text(words: &str) -> Content {
    Content::Text(Text(words.into()))
}

fn root(scratch: &Scratch, body: &str, words: &str) -> (Stub, Rooting_Data) {
    let stub = Stub::new(scratch, body);
    let rooted = block_on(commander().post_root(PostRoot_Data {
        channel: channel(&stub.program()),
        subject: Subject("The reset rule".into()),
        content: text(words),
    }));
    (stub, rooted)
}

#[test]
fn post_root_calls_the_commander_with_the_exact_argv() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("root");
    let (stub, rooted) = root(&scratch, EVENT_LINE, "Reset.2 is published.\nSay \"yes\" or no.");
    assert_eq!(rooted, Rooting_Data::Rooted(ThreadId("$x".into())));
    assert_eq!(
        stub.argv().unwrap(),
        expected(&[
            "-m",
            "The reset rule\nReset.2 is published.\nSay \"yes\" or no.",
            "--print-event-id",
            "-o",
            "json",
        ])
    );
    assert_eq!(stub.stdin(), "", "a root post sends nothing on standard input");
}

#[test]
fn the_root_text_is_the_subject_on_the_first_line_then_the_content() {
    assert_eq!(root_text("Subject", "one\ntwo"), "Subject\none\ntwo");
}

#[test]
fn post_in_thread_sends_the_thread_event_as_escaped_json_on_standard_input() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("thread");
    let stub = Stub::new(&scratch, EVENT_LINE);
    let words = "He said \"hi\"\nsecond line, a backslash \\ too";
    let posted = block_on(commander().post_in_thread(PostInThread_Data {
        channel: channel(&stub.program()),
        thread_id: ThreadId("$root:matrix.org".into()),
        content: text(words),
    }));
    assert_eq!(posted, Posting_Data::Posted);
    assert_eq!(
        stub.argv().unwrap(),
        expected(&["-e", "-", "--print-event-id", "-o", "json"])
    );
    let standard_input = stub.stdin();
    assert!(standard_input.contains(r#"\"hi\""#), "{standard_input}");
    assert!(standard_input.contains(r"\n"), "{standard_input}");
    assert!(!standard_input.contains('\n'), "one line of JSON: {standard_input}");
    let event: serde_json::Value = serde_json::from_str(&standard_input).unwrap();
    assert_eq!(
        event,
        serde_json::json!({
            "type": "m.room.message",
            "content": {
                "msgtype": "m.text",
                "body": words,
                "m.relates_to": { "rel_type": "m.thread", "event_id": "$root:matrix.org" },
            },
        })
    );
    assert_eq!(standard_input, thread_event(&ThreadId("$root:matrix.org".into()), words));
}

#[test]
fn post_unreadable_posts_the_notice_at_room_level() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("unreadable");
    let stub = Stub::new(&scratch, "exit 0");
    let announced = block_on(commander().post_unreadable(PostUnreadable_Data {
        channel: channel(&stub.program()),
    }));
    assert_eq!(announced, Announcing_Data::Posted);
    assert_eq!(stub.argv().unwrap(), expected(&["-m", UNREADABLE_NOTICE]));
}

#[test]
fn the_event_id_is_read_from_the_first_json_line_that_carries_one() {
    assert_eq!(
        event_id("a log line\n[1,2]\n{\"room_id\":\"!r\"}\n{\"event_id\":\"$a\",\"room_id\":\"!r\"}\n{\"event_id\":\"$b\"}\n"),
        Some("$a".to_owned())
    );
    assert_eq!(event_id("{\"event_id\":7}\n"), None);
    assert_eq!(event_id("no json here\n"), None);
    assert_eq!(event_id(""), None);
}

fn other(failure: &MatrixFailure) -> &str {
    match failure {
        MatrixFailure::Other(words) => words,
        refused => panic!("expected Other, found {refused:?}"),
    }
}

#[test]
fn exit_one_is_a_matrix_failure_with_its_status_and_its_words() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("exit-one");
    let (_, rooted) = root(&scratch, "echo 'E150: no room' >&2\nexit 1", "x");
    let Rooting_Data::Unrooted(failure) = rooted else {
        panic!("expected Unrooted, found {rooted:?}");
    };
    assert!(other(&failure).contains("status 1"), "{failure:?}");
    assert!(other(&failure).contains("E150: no room"), "{failure:?}");
    assert!(!other(&failure).contains(MAY_HAVE_POSTED), "{failure:?}");
}

#[test]
fn a_commander_killed_by_a_signal_may_have_posted() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("killed");
    let (_, rooted) = root(&scratch, "kill -9 $$", "x");
    let Rooting_Data::Unrooted(failure) = rooted else {
        panic!("expected Unrooted, found {rooted:?}");
    };
    assert!(other(&failure).contains(MAY_HAVE_POSTED), "{failure:?}");
    assert!(other(&failure).contains("signal 9"), "{failure:?}");
}

#[test]
fn an_exit_without_an_event_id_may_have_posted() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("no-event");
    let (_, rooted) = root(&scratch, "echo 'nothing to see'", "x");
    let Rooting_Data::Unrooted(failure) = rooted else {
        panic!("expected Unrooted, found {rooted:?}");
    };
    assert!(other(&failure).contains(MAY_HAVE_POSTED), "{failure:?}");

    let scratch = Scratch::new("no-event-thread");
    let stub = Stub::new(&scratch, "exit 0");
    let posted = block_on(commander().post_in_thread(PostInThread_Data {
        channel: channel(&stub.program()),
        thread_id: ThreadId("$root".into()),
        content: text("x"),
    }));
    let Posting_Data::Unposted(failure) = posted else {
        panic!("expected Unposted, found {posted:?}");
    };
    assert!(other(&failure).contains(MAY_HAVE_POSTED), "{failure:?}");
}

#[test]
fn a_commander_that_does_not_start_is_a_matrix_failure() {
    let scratch = Scratch::new("absent");
    let absent = scratch.path().join("no-such-commander");
    let rooted = block_on(commander().post_root(PostRoot_Data {
        channel: channel(&absent),
        subject: Subject("s".into()),
        content: text("x"),
    }));
    let Rooting_Data::Unrooted(failure) = rooted else {
        panic!("expected Unrooted, found {rooted:?}");
    };
    assert!(other(&failure).contains("did not start"), "{failure:?}");
}

const UPLOAD_LINE: &str = r#"{"content_uri": "mxc://matrix.org/up", "decryption_dict": {"v": "v2", "key": {"kty": "oct", "alg": "A256CTR", "ext": true, "k": "somekey", "key_ops": ["encrypt", "decrypt"]}, "iv": "someiv", "hashes": {"sha256": "someSHA"}}, "uuid": "", "start_time": 1.5, "end_time": 2.5, "timeout": 0}"#;

/// A commander that answers an upload with its URI and keys and any other call
/// with an event id.
fn image_commander_body() -> String {
    format!("if [ \"$5\" = --upload ]; then printf '%s\\n' '{UPLOAD_LINE}'; else {EVENT_LINE}; fi")
}

fn image(scratch: &Scratch, name: &str) -> String {
    let path = scratch.path().join(name);
    std::fs::write(&path, b"\x89PNG\r\n\x1a\n0123456789").unwrap();
    path.to_str().unwrap().to_owned()
}

fn encrypted_file() -> serde_json::Value {
    serde_json::json!({
        "url": "mxc://matrix.org/up",
        "v": "v2",
        "key": { "kty": "oct", "alg": "A256CTR", "ext": true, "k": "somekey", "key_ops": ["encrypt", "decrypt"] },
        "iv": "someiv",
        "hashes": { "sha256": "someSHA" },
    })
}

fn upload_words(path: &str) -> Vec<String> {
    let mut words: Vec<String> = paths().into();
    words.extend(["--upload".to_owned(), path.to_owned(), "-o".to_owned(), "json".to_owned()]);
    words
}

#[test]
fn a_root_image_is_an_encrypted_upload_then_an_image_event_captioned_by_the_subject() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("root-image");
    let stub = Stub::new(&scratch, &image_commander_body());
    let path = image(&scratch, "Picture.PNG");
    let rooted = block_on(commander().post_root(PostRoot_Data {
        channel: channel(&stub.program()),
        subject: Subject("The reset rule".into()),
        content: Content::Image(FilePath(path.clone())),
    }));
    assert_eq!(rooted, Rooting_Data::Rooted(ThreadId("$x".into())));
    assert_eq!(stub.runs(), 2);
    assert_eq!(stub.argv_of(1).unwrap(), upload_words(&path));
    assert_eq!(stub.stdin_of(1), "", "an upload sends nothing on standard input");
    assert_eq!(
        stub.argv_of(2).unwrap(),
        expected(&["-e", "-", "--print-event-id", "-o", "json"])
    );
    let event: serde_json::Value = serde_json::from_str(&stub.stdin_of(2)).unwrap();
    assert_eq!(
        event,
        serde_json::json!({
            "type": "m.room.message",
            "content": {
                "msgtype": "m.image",
                "body": "The reset rule",
                "filename": "Picture.PNG",
                "info": { "mimetype": "image/png", "size": 18 },
                "file": encrypted_file(),
            },
        })
    );
}

#[test]
fn an_image_in_a_thread_is_an_encrypted_upload_then_an_image_event_with_the_thread_relation() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("thread-image");
    let stub = Stub::new(&scratch, &image_commander_body());
    let path = image(&scratch, "photo.jpg");
    let posted = block_on(commander().post_in_thread(PostInThread_Data {
        channel: channel(&stub.program()),
        thread_id: ThreadId("$root:matrix.org".into()),
        content: Content::Image(FilePath(path.clone())),
    }));
    assert_eq!(posted, Posting_Data::Posted);
    assert_eq!(stub.runs(), 2);
    assert_eq!(stub.argv_of(1).unwrap(), upload_words(&path));
    assert_eq!(
        stub.argv_of(2).unwrap(),
        expected(&["-e", "-", "--print-event-id", "-o", "json"])
    );
    let standard_input = stub.stdin_of(2);
    assert!(!standard_input.contains('\n'), "one line of JSON: {standard_input}");
    let event: serde_json::Value = serde_json::from_str(&standard_input).unwrap();
    assert_eq!(
        event,
        serde_json::json!({
            "type": "m.room.message",
            "content": {
                "msgtype": "m.image",
                "body": "photo.jpg",
                "filename": "photo.jpg",
                "info": { "mimetype": "image/jpeg", "size": 18 },
                "file": encrypted_file(),
                "m.relates_to": { "rel_type": "m.thread", "event_id": "$root:matrix.org" },
            },
        })
    );
}

#[test]
fn an_upload_without_its_uri_and_keys_posts_nothing() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("upload-empty");
    let stub = Stub::new(&scratch, "echo 'nothing to see'");
    let path = image(&scratch, "picture.png");
    let posted = block_on(commander().post_in_thread(PostInThread_Data {
        channel: channel(&stub.program()),
        thread_id: ThreadId("$root".into()),
        content: Content::Image(FilePath(path)),
    }));
    let Posting_Data::Unposted(failure) = posted else {
        panic!("expected Unposted, found {posted:?}");
    };
    assert!(other(&failure).contains("no content URI"), "{failure:?}");
    assert!(!other(&failure).contains(MAY_HAVE_POSTED), "{failure:?}");
    assert_eq!(stub.runs(), 1, "no event was posted after the upload");
}

#[test]
fn an_image_that_is_absent_or_of_no_known_type_is_refused_without_a_call() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("image-refused");
    let stub = Stub::new(&scratch, &image_commander_body());
    let unknown = image(&scratch, "notes.txt");
    let absent = scratch.path().join("absent.png").to_str().unwrap().to_owned();
    for (path, words) in [(unknown, "is not a png"), (absent, "could not be read")] {
        let rooted = block_on(commander().post_root(PostRoot_Data {
            channel: channel(&stub.program()),
            subject: Subject("s".into()),
            content: Content::Image(FilePath(path)),
        }));
        let Rooting_Data::Unrooted(failure) = rooted else {
            panic!("expected Unrooted, found {rooted:?}");
        };
        assert!(other(&failure).contains(words), "{failure:?}");
    }
    assert_eq!(stub.runs(), 0, "the commander never ran");
}

#[test]
fn the_image_type_is_known_by_the_extension() {
    for (name, mimetype) in [
        ("a.png", Some("image/png")),
        ("a.JPG", Some("image/jpeg")),
        ("a.jpeg", Some("image/jpeg")),
        ("a.gif", Some("image/gif")),
        ("a.webp", Some("image/webp")),
        ("a.svg", None),
        ("a", None),
    ] {
        assert_eq!(ImageType::of(Path::new(name)).map(ImageType::mimetype), mimetype, "{name}");
    }
}

#[test]
fn the_upload_is_read_from_the_first_json_line_that_carries_a_uri_and_keys() {
    let upload = Upload::from_output(&format!("a log line\n{{\"content_uri\":\"mxc://a\"}}\n{UPLOAD_LINE}\n")).unwrap();
    assert_eq!(upload.content_uri, "mxc://matrix.org/up");
    assert_eq!(upload.encrypted_file(), encrypted_file());
    assert_eq!(Upload::from_output("{\"content_uri\":\"mxc://a\",\"decryption_dict\":null}\n"), None);
}

fn deliver_request(stub: &Stub, about: About) -> Deliver_Data {
    Deliver_Data {
        flow_client_path: FlowClientPath(stub.program().to_str().unwrap().into()),
        address: flow::Address {
            aspect: flow::Aspect::Psyche,
            topic: flow::Topic("core".into()),
            model: flow::Model::Fable,
        },
        about,
        text: Text("The answer \"yes\".".into()),
    }
}

#[test]
fn deliver_runs_the_flow_client_with_a_middle_abrupt_living_message() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("deliver");
    let stub = Stub::new(&scratch, "echo 'SendAccepted.{ m2x9 0 Queued }'");
    let request = deliver_request(&stub, About::Subject(Subject("The reset rule".into())));
    let delivered = block_on(commander().deliver(request));
    assert_eq!(delivered, Delivery_Data::Delivered);
    assert_eq!(
        stub.argv().unwrap(),
        vec![
            "Send.{ { Psyche core Fable } MiddleAbrupt.Living.{ «The reset rule» «The answer \"yes\".» } }"
                .to_owned()
        ]
    );
}

#[test]
fn deliver_outside_any_thread_says_so_in_one_place() {
    let scratch = Scratch::new("outside");
    let stub = Stub::new(&scratch, "exit 0");
    let request = deliver_request(&stub, About::Outside);
    assert_eq!(
        FlowClient::argument(&request),
        "Send.{ { Psyche core Fable } MiddleAbrupt.Living.{ «outside any thread» «The answer \"yes\".» } }"
    );
}

#[test]
fn deliver_maps_a_refusing_reply_and_an_exit_status() {
    let _one = one_stub_at_a_time();
    let scratch = Scratch::new("refused");
    let stub = Stub::new(&scratch, "echo 'SendRefused.Unknown'");
    let delivered = block_on(commander().deliver(deliver_request(&stub, About::Outside)));
    assert_eq!(
        delivered,
        Delivery_Data::Undelivered(FlowFailure::Refused("SendRefused.Unknown".into()))
    );
    let scratch = Scratch::new("exited");
    let stub = Stub::new(&scratch, "exit 3");
    let delivered = block_on(commander().deliver(deliver_request(&stub, About::Outside)));
    assert_eq!(
        delivered,
        Delivery_Data::Undelivered(FlowFailure::Exited(ExitStatus(3)))
    );
}
