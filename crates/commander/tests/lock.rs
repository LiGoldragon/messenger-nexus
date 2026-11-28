//! The one lock over the state: a second holder waits.

mod support;

use std::{sync::mpsc, thread, time::Duration};

use communication_commander::{StateDirectory, StateLock};
use support::Scratch;

#[test]
fn a_held_lock_is_not_given_again_until_it_is_dropped() {
    let scratch = Scratch::new("lock-try");
    let state = StateDirectory::new(scratch.path());
    let held = StateLock::acquire(&state).unwrap();
    assert!(StateLock::try_acquire(&state).unwrap().is_none());
    drop(held);
    let again = StateLock::try_acquire(&state).unwrap();
    assert!(again.is_some());
}

#[test]
fn a_second_locker_waits_for_the_first() {
    let scratch = Scratch::new("lock-wait");
    let state = StateDirectory::new(scratch.path());
    let held = StateLock::acquire(&state).unwrap();
    let (acquired, waiting) = mpsc::channel();
    let second = StateDirectory::new(scratch.path());
    let waiter = thread::spawn(move || {
        let lock = StateLock::acquire(&second).unwrap();
        acquired.send(()).unwrap();
        drop(lock);
    });
    assert!(
        waiting.recv_timeout(Duration::from_millis(400)).is_err(),
        "the second locker must wait while the first holds the lock"
    );
    drop(held);
    waiting
        .recv_timeout(Duration::from_secs(10))
        .expect("the second locker takes the lock once the first lets go");
    waiter.join().unwrap();
}
