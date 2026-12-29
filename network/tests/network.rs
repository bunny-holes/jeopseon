//! The contract on this computer's own network, which it only reads. It needs one with a router, so these tests are
//! ignored; `cargo nextest run -p jeopseon-network --run-ignored only` runs them. A change of network has to be made by
//! hand: `cargo run -p jeopseon-network --example watch` says what is told.

#![cfg(any(target_os = "macos", windows))]

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use jeopseon_network::{Event, Router, Watcher};

/// Longer than the watch waits before it says there is no router.
const PATIENCE: Duration = Duration::from_secs(10);

fn first(events: &Receiver<Event>) -> Router {
    match events.recv_timeout(PATIENCE) {
        Ok(Event::Settled(Some(router))) => router,
        other => panic!("expected a network with a router first, got {other:?}"),
    }
}

#[test]
#[ignore = "needs a network with a router"]
fn two_watchers_tell_the_same_network_and_then_nothing() {
    let (one, ones) = Watcher::start().expect("the system tells of the network");
    let (two, twos) = Watcher::start().expect("a second watcher starts beside the first");

    assert_eq!(first(&ones), first(&twos));
    assert_eq!(
        ones.recv_timeout(Duration::from_secs(2)),
        Err(RecvTimeoutError::Timeout),
        "a network that stays is told once"
    );
    drop((one, two));
}

#[test]
#[ignore = "needs a network with a router"]
fn dropping_the_watcher_closes_the_channel() {
    let (watcher, events) = Watcher::start().expect("the system tells of the network");
    let _ = first(&events);

    drop(watcher);

    assert_eq!(
        events.recv_timeout(PATIENCE),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "opens the system's store or notices many times"]
fn a_watcher_dropped_as_it_starts_ends() {
    for _ in 0..50 {
        let (watcher, events) = Watcher::start().expect("the system tells of the network");
        drop(watcher);
        // It may have told the network before it ended.
        while events.recv_timeout(PATIENCE).is_ok() {}
    }
}
