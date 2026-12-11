//! The input contract on a real computer: a capture and an emulator of this module, on this computer's own mouse and
//! keyboard. They need a desktop, and on macOS the Accessibility and Input Monitoring permissions for the program that
//! runs them (the terminal), so they are ignored; `cargo nextest run --all-features --run-ignored only` runs them.
//! Each takes a second or less. One moves the pointer to the right edge of the screen and part of the way back; none
//! presses a key or a button. Leave the mouse and keyboard alone while they run: a person's input is what one of them
//! checks is not there.

#![cfg(any(target_os = "macos", windows))]

use std::sync::mpsc::Receiver;
use std::thread;
use std::time::{Duration, Instant};

use jeopseon::input::{self, Capture, Edge, Emulator, Error, Event, Input, Permission};

/// Fails, saying what to give, when the program running the tests may not capture or put in input.
fn permitted() {
    for permission in [Permission::Accessibility, Permission::InputMonitoring] {
        assert!(
            input::permitted(permission),
            "the program running the tests needs {permission:?}: System Settings › Privacy & Security"
        );
    }
}

/// What `events` tells within `patience`, or until it closes.
fn heard(events: &Receiver<Event>, patience: Duration) -> Vec<Event> {
    let deadline = Instant::now() + patience;
    let mut heard = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(event) = events.recv_timeout(left) else {
            break;
        };
        heard.push(event);
    }
    heard
}

#[test]
#[ignore = "needs a desktop, and on macOS Accessibility and Input Monitoring"]
fn one_capture_runs_at_a_time_and_ends_when_dropped() {
    permitted();
    let (capture, events) = Capture::start(&[]).expect("a capture starts");
    assert!(
        matches!(Capture::start(&[]), Err(Error::Invalid(_))),
        "a second one waits for the first"
    );
    capture.release();
    drop(capture);
    assert!(
        events.recv().is_err(),
        "nothing was captured, and the channel closed"
    );
    let (again, _events) = Capture::start(&[]).expect("another starts once the first is dropped");
    drop(again);
}

#[test]
#[ignore = "moves the pointer to the right edge and back; needs a desktop, and on macOS Accessibility and Input Monitoring"]
fn input_put_in_reaches_an_edge_and_is_neither_a_crossing_nor_own_input() {
    permitted();
    let (capture, events) = Capture::start(&[Edge::Right]).expect("a capture starts");
    capture.watch_own_input(true);
    let emulator = Emulator::start().expect("an emulator starts");
    for _ in 0..3 {
        emulator.put(Input::Motion {
            dx: 10_000.0,
            dy: 0.0,
        });
        thread::sleep(Duration::from_millis(50));
    }
    let heard = heard(&events, Duration::from_millis(300));
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
    assert!(heard.contains(&Event::Reached(Edge::Right)), "{heard:?}");
    assert_eq!(
        heard
            .iter()
            .filter(|event| **event == Event::Reached(Edge::Right))
            .count(),
        1,
        "once while it stays there: {heard:?}"
    );
    assert!(
        !heard
            .iter()
            .any(|event| matches!(event, Event::Crossed(_) | Event::OwnInput)),
        "input put in is marked; was the mouse used meanwhile? {heard:?}"
    );
}
