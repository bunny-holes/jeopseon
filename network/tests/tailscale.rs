//! The contract on this computer's own Tailscale, which it only reads: whether it is there or not, and on or off. Turning
//! it on and off has to be done by hand: `cargo run -p jeopseon-network --example tailscale` says what is told.

#![cfg(any(target_os = "macos", windows))]

use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use jeopseon_network::tailscale::{Status, Watcher};

const PATIENCE: Duration = Duration::from_secs(5);

#[test]
#[ignore = "reads this computer's own interfaces"]
fn two_watchers_tell_the_same_at_once_and_then_nothing() {
    let (one, ones) = Watcher::start().expect("the system tells of its addresses");
    let (two, twos) = Watcher::start().expect("a second watcher starts beside the first");

    let status = ones
        .recv_timeout(PATIENCE)
        .expect("the first status comes at once");
    assert_eq!(twos.recv_timeout(PATIENCE), Ok(status));
    if let Status::On(addresses) = status {
        assert!(
            addresses.iter().next().is_some(),
            "on, it has an address at least"
        );
    }
    assert_eq!(
        ones.recv_timeout(Duration::from_secs(2)),
        Err(RecvTimeoutError::Timeout),
        "one that stays as it is is told once"
    );
    drop((one, two));
}

#[test]
#[ignore = "opens the system's store or notices many times"]
fn dropping_the_watcher_closes_the_channel() {
    for _ in 0..50 {
        let (watcher, statuses) = Watcher::start().expect("the system tells of its addresses");
        drop(watcher);
        // It may have told the first before it ended.
        while statuses.recv_timeout(PATIENCE).is_ok() {}
        assert_eq!(
            statuses.recv_timeout(PATIENCE),
            Err(RecvTimeoutError::Disconnected)
        );
    }
}
