//! The passphrase is read by running the secret program, and never shown.

use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

use communication_hearing::secret::{SecretEntry, SecretFault};

/// A stub written and run while another thread forks may meet a busy text
/// file; each test that writes a stub holds this lock for its whole run.
static STUBS: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_stub_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    STUBS.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn program(name: &str, body: &str) -> (PathBuf, PathBuf) {
    let directory = std::env::temp_dir().join(format!("communication-hearing-secret-{}-{name}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let program = directory.join("gopass");
    fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    (directory, program)
}

#[test]
fn the_first_line_of_show_dash_o_is_the_secret() {
    let _one = one_stub_at_a_time();
    let (directory, program) = program(
        "ok",
        "[ \"$1 $2 $3\" = \"show -o the/entry\" ] && printf 'pass phrase\\nsecond\\n'",
    );
    let secret = SecretEntry::with_program(&program, "the/entry").read().unwrap();
    assert_eq!(secret.reveal(), "pass phrase");
    assert_eq!(format!("{secret:?}"), "Secret(..)");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn a_failing_program_gives_a_fault_that_shows_no_output() {
    let _one = one_stub_at_a_time();
    let (directory, program) = program("fail", "echo leaked-secret; exit 1");
    let fault = SecretEntry::with_program(&program, "the/entry").read().unwrap_err();
    assert!(matches!(fault, SecretFault::Failed { .. }));
    assert!(!fault.to_string().contains("leaked-secret"));
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn an_empty_secret_is_a_fault() {
    let _one = one_stub_at_a_time();
    let (directory, program) = program("empty", "printf '\\n'");
    assert_eq!(
        SecretEntry::with_program(&program, "the/entry").read().unwrap_err(),
        SecretFault::Empty("the/entry".into())
    );
    fs::remove_dir_all(directory).unwrap();
}
