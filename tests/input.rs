//! The input contract on a real computer: a capture and an emulator of this module, on this computer's own mouse and
//! keyboard. It needs a desktop, and on macOS the Accessibility and Input Monitoring permissions for the program that
//! runs it (the terminal), so it is ignored; `cargo nextest run --all-features --run-ignored only` runs it. It takes
//! about two seconds, its steps one after the other, as they share the one pointer. It moves the pointer to the right
//! edge of the screen and part of the way back, three times, and to the right edge's bottom, top and middle; on a Mac it
//! captures there for half a second and presses F19 and sends three Dock swipes while captured, and captures again to
//! give the cursor back at the top. It presses no button. Leave the mouse and keyboard alone while it runs: a
//! person's input is what it checks is not there.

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

/// What `events` tells within `patience`, stopping as soon as `last` arrives or the channel closes.
fn heard(events: &Receiver<Event>, patience: Duration, last: Option<Event>) -> Vec<Event> {
    let deadline = Instant::now() + patience;
    let mut heard = Vec::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(event) = events.recv_timeout(left) else {
            break;
        };
        heard.push(event);
        if last == Some(event) {
            break;
        }
    }
    heard
}

/// The whole contract, step after step: each step moves the one pointer, or holds the one capture a process may run,
/// so no two may run at once.
#[test]
#[ignore = "moves the pointer and on a Mac captures, presses F19 and posts Dock swipes. Needs a desktop, and on macOS Accessibility and Input Monitoring"]
fn the_contract_on_this_desktop() {
    permitted();
    one_capture_runs_at_a_time_and_ends_when_dropped();
    input_put_in_reaches_an_edge_and_is_neither_a_crossing_nor_own_input();
    an_entry_puts_the_pointer_at_its_place_along_the_edge();
    motions_put_in_together_all_count();
    #[cfg(target_os = "macos")]
    own_input_crosses_and_what_went_down_comes_up_before_the_release();
    #[cfg(target_os = "macos")]
    a_release_to_a_place_gives_the_cursor_back_there();
}

/// Where along `edge` the first [`Event::Reached`] in `heard` says the pointer is.
fn reached_along(heard: &[Event], edge: Edge) -> Option<f64> {
    heard.iter().find_map(|event| match *event {
        Event::Reached { edge: at, along } if at == edge => Some(along),
        _ => None,
    })
}

fn an_entry_puts_the_pointer_at_its_place_along_the_edge() {
    let (capture, events) = Capture::start(&[Edge::Right]).expect("a capture starts");
    let emulator = Emulator::start().expect("an emulator starts");
    for place in [1.0, 0.0, 0.5] {
        emulator.put(Input::Motion { dx: -50.0, dy: 0.0 });
        emulator.enter(Edge::Right, place);
        emulator.put(Input::Motion { dx: 5.0, dy: 0.0 });
        let heard = heard(&events, Duration::from_millis(300), None);
        let along = reached_along(&heard, Edge::Right);
        assert!(
            along.is_some_and(|along| (along - place).abs() < 0.01),
            "entered at {place}, reached at {along:?}: {heard:?}"
        );
    }
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
}

/// Runs of motions, each put in at once as after a stall of the network: 390 points back from the right edge and 395
/// toward it come to the edge again, and only when none of them is lost.
fn motions_put_in_together_all_count() {
    let (capture, events) = Capture::start(&[Edge::Right]).expect("a capture starts");
    let emulator = Emulator::start().expect("an emulator starts");
    emulator.enter(Edge::Right, 0.5);
    let _ = heard(&events, Duration::from_millis(100), None);
    for _ in 0..30 {
        emulator.put(Input::Motion { dx: -13.0, dy: 0.0 });
    }
    let away = heard(&events, Duration::from_millis(200), None);
    assert_eq!(
        reached_along(&away, Edge::Right),
        None,
        "moving away from the edge reaches nothing: {away:?}"
    );
    for _ in 0..30 {
        emulator.put(Input::Motion { dx: 13.0, dy: 0.0 });
    }
    emulator.put(Input::Motion { dx: 5.0, dy: 0.0 });
    let back = heard(&events, Duration::from_millis(300), None);
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
    assert!(
        reached_along(&back, Edge::Right).is_some(),
        "as far back as it went, and 5 points more: {back:?}"
    );
}

#[cfg(target_os = "macos")]
fn a_release_to_a_place_gives_the_cursor_back_there() {
    let (capture, events) = Capture::start(&[Edge::Right]).expect("a capture starts");
    let emulator = Emulator::start().expect("an emulator starts");
    emulator.enter(Edge::Right, 0.5);
    let _ = heard(&events, Duration::from_millis(100), None);
    let at = own::pointer();
    own::motion(at, (5.0, 0.0));
    let crossed = events.recv_timeout(Duration::from_secs(1));
    assert!(
        matches!(crossed, Ok(Event::Crossed { edge: Edge::Right, along }) if (along - 0.5).abs() < 0.01),
        "{crossed:?}"
    );
    capture.release_to(Edge::Right, 0.0);
    let released = heard(&events, Duration::from_secs(1), Some(Event::Released));
    assert_eq!(released.last(), Some(&Event::Released));
    emulator.put(Input::Motion { dx: 5.0, dy: 0.0 });
    let heard = heard(&events, Duration::from_millis(300), None);
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
    let along = reached_along(&heard, Edge::Right);
    assert!(
        along.is_some_and(|along| along < 0.01),
        "given back at the top of the right edge, reached at {along:?}: {heard:?}"
    );
}

fn one_capture_runs_at_a_time_and_ends_when_dropped() {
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

fn input_put_in_reaches_an_edge_and_is_neither_a_crossing_nor_own_input() {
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
    let heard = heard(&events, Duration::from_millis(300), None);
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
    let reached_right = |event: &&Event| {
        matches!(
            event,
            Event::Reached {
                edge: Edge::Right,
                ..
            }
        )
    };
    assert!(heard.iter().any(|event| reached_right(&event)), "{heard:?}");
    assert_eq!(
        heard.iter().filter(reached_right).count(),
        1,
        "once while it stays there: {heard:?}"
    );
    assert!(
        !heard
            .iter()
            .any(|event| matches!(event, Event::Crossed { .. } | Event::OwnInput)),
        "input put in is marked; was the mouse used meanwhile? {heard:?}"
    );
}

/// This computer's own input on a Mac: events from no source of this module's, so with no mark.
#[cfg(target_os = "macos")]
mod own {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{
        CGEvent, CGEventField, CGEventTapLocation, CGEventType, CGMouseButton,
    };

    /// Where the cursor is.
    pub(super) fn pointer() -> (f64, f64) {
        let event = CGEvent::new(None).expect("the system makes an event");
        let at = CGEvent::location(Some(&event));
        (at.x, at.y)
    }

    /// The mouse moving by `delta`, the cursor at `at`.
    pub(super) fn motion(at: (f64, f64), delta: (f64, f64)) {
        let event = CGEvent::new_mouse_event(
            None,
            CGEventType::MouseMoved,
            CGPoint::new(at.0, at.1),
            CGMouseButton::Left,
        )
        .expect("the system makes a mouse event");
        CGEvent::set_double_value_field(Some(&event), CGEventField::MouseEventDeltaX, delta.0);
        CGEvent::set_double_value_field(Some(&event), CGEventField::MouseEventDeltaY, delta.1);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }

    /// A key going down or up, by its virtual key code.
    pub(super) fn key(code: u16, down: bool) {
        let event =
            CGEvent::new_keyboard_event(None, code, down).expect("the system makes a key event");
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }

    /// A vertical swipe as it reaches the session tap. A person still checks the physical trackpad and Dock.
    pub(super) fn swipe(end: i64) {
        for phase in [1, 2, end] {
            let event = CGEvent::new(None).expect("the system makes an event");
            CGEvent::set_type(Some(&event), CGEventType(30));
            for (field, value) in [(110, 23), (123, 2), (132, phase)] {
                CGEvent::set_integer_value_field(Some(&event), CGEventField(field), value);
            }
            CGEvent::set_double_value_field(Some(&event), CGEventField(124), 0.75);
            CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&event));
        }
    }
}

#[cfg(target_os = "macos")]
fn own_input_crosses_and_what_went_down_comes_up_before_the_release() {
    use jeopseon::input::{Gesture, Key, Phase, SystemMotion};

    /// F19: its virtual key code on a Mac, and its usage.
    const F19: (u16, u16) = (0x50, 0x6E);

    let f19 = Key::from_usage(F19.1).expect("F19 has a usage");
    let (capture, events) = Capture::start(&[Edge::Right]).expect("a capture starts");
    let emulator = Emulator::start().expect("an emulator starts");
    emulator.put(Input::Motion {
        dx: 10_000.0,
        dy: 0.0,
    });
    let reached = heard(&events, Duration::from_millis(200), None);
    let at = own::pointer();
    own::motion(at, (5.0, 0.0));
    assert!(matches!(
        events.recv_timeout(Duration::from_secs(1)),
        Ok(Event::Crossed {
            edge: Edge::Right,
            ..
        })
    ));
    let step = |phase| {
        Event::Input(Input::Gesture(Gesture::System {
            motion: SystemMotion::Vertical,
            phase,
            progress: 0.75,
            velocity: 0.0,
        }))
    };
    for (code, finish) in [(8, Phase::Cancelled), (4, Phase::Ended)] {
        own::swipe(code);
        for phase in [Phase::Began, Phase::Changed, finish] {
            assert_eq!(events.recv_timeout(Duration::from_secs(1)), Ok(step(phase)));
        }
    }
    own::swipe(2);
    for phase in [Phase::Began, Phase::Changed, Phase::Changed] {
        assert_eq!(events.recv_timeout(Duration::from_secs(1)), Ok(step(phase)));
    }
    own::key(F19.0, true);
    own::motion((at.0 - 5.0, at.1), (-5.0, 0.0));
    // Release only after the tap has seen the last captured motion, then continue as soon as it reports release.
    let motion = Event::Input(Input::Motion { dx: -5.0, dy: 0.0 });
    let mut captured = heard(&events, Duration::from_secs(1), Some(motion));
    capture.watch_own_input(true);
    capture.release();
    captured.extend(heard(
        &events,
        Duration::from_secs(1),
        Some(Event::Released),
    ));
    // Its up, after the release, goes to the programs here, which never saw it go down.
    own::key(F19.0, false);
    assert_eq!(captured.last(), Some(&Event::Released));
    let back = own::pointer();
    // Continue immediately, not after waiting out a possible suppression interval. One unmarked move should
    // reach the local desktop, not the capture. A posted event checks the hand-off, not hardware suppression.
    let continued = (at.0 - 8.0, at.1);
    own::motion(continued, (-8.0, 0.0));
    let resumed = events.recv_timeout(Duration::from_secs(1));
    // The HID tap sees the move before the window server applies it.
    let deadline = Instant::now() + Duration::from_secs(1);
    while (own::pointer().0 - continued.0).abs() >= 1.0 && Instant::now() < deadline {
        thread::yield_now();
    }
    let moved = own::pointer();
    emulator.put(Input::Motion {
        dx: -400.0,
        dy: 0.0,
    });
    thread::sleep(Duration::from_millis(50));
    drop(emulator);
    drop(capture);
    assert!(
        matches!(
            reached[..],
            [Event::Reached {
                edge: Edge::Right,
                ..
            }]
        ),
        "{reached:?}"
    );
    assert_eq!(resumed, Ok(Event::OwnInput));
    assert!(
        (moved.0 - continued.0).abs() < 1.0 && (moved.1 - continued.1).abs() < 1.0,
        "one local motion moved the cursor from the crossing"
    );
    assert_eq!(
        captured,
        [
            Event::Input(Input::KeyDown {
                key: f19,
                repeat: false
            }),
            motion,
            step(Phase::Cancelled),
            Event::Input(Input::KeyUp(f19)),
            Event::Released,
        ],
        "was the mouse or the keyboard used meanwhile?"
    );
    assert!(
        (back.0 - at.0).abs() < 1.0 && (back.1 - at.1).abs() < 1.0,
        "the cursor is back where it crossed: {back:?}, not {at:?}"
    );
}
