//! Capture on macOS: a HID tap for the mouse and keyboard, a session tap for trackpad gestures.

use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use core_foundation::base::TCFType;
use core_foundation::runloop::CFRunLoop;
use core_foundation::string::CFString;
use core_graphics::event::{
    CGEvent, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};

use super::Displays;
use super::cursor::{Cursor, System};
use super::gesture::{Gestures, Session};
use super::hold::Tally;
use super::sys;
use crate::input::capture::{Command, ENDED};
use crate::input::grab::{Grab, Raw, Verdict};
use crate::input::{Button, Edge, Error, Event, MARK, Permission, key};
use crate::input::{edge, emulator};

/// How long the capture's thread runs its run loop before it looks at the app's commands; waking it cuts it short.
const SLICE: Duration = Duration::from_millis(50);

/// The Caps Lock key's virtual key code: it toggles, and comes as one change of the flags.
const CAPS_LOCK: u16 = 0x39;

/// The Fn key's virtual key code, and its flag.
const FUNCTION: (u16, u64) = (0x3F, 0x0080_0000);

/// The events the tap takes.
const KINDS: [CGEventType; 14] = [
    CGEventType::MouseMoved,
    CGEventType::LeftMouseDragged,
    CGEventType::RightMouseDragged,
    CGEventType::OtherMouseDragged,
    CGEventType::LeftMouseDown,
    CGEventType::LeftMouseUp,
    CGEventType::RightMouseDown,
    CGEventType::RightMouseUp,
    CGEventType::OtherMouseDown,
    CGEventType::OtherMouseUp,
    CGEventType::KeyDown,
    CGEventType::KeyUp,
    CGEventType::FlagsChanged,
    CGEventType::ScrollWheel,
];

/// Wakes the capture's thread to read the app's commands.
pub(crate) struct Wake(CFRunLoop);

impl Wake {
    pub(crate) fn wake(&self) {
        self.0.stop();
    }
}

pub(crate) fn capture(
    edges: Vec<Edge>,
    events: Sender<Event>,
    commands: Receiver<Command>,
) -> Result<(Wake, JoinHandle<()>), Error> {
    for permission in [Permission::InputMonitoring, Permission::Accessibility] {
        if !super::permitted(permission) {
            return Err(Error::Permission(permission));
        }
    }
    let (started, starting) = mpsc::sync_channel(1);
    let thread = thread::Builder::new()
        .name("jeopseon input capture".into())
        .spawn(move || run(&edges, events, &commands, &started))
        .map_err(|error| Error::Failed(format!("the capture's thread would not start: {error}")))?;
    match starting.recv() {
        Ok(Ok(run_loop)) => Ok((Wake(run_loop), thread)),
        Ok(Err(error)) => {
            let _ = thread.join();
            Err(error)
        }
        Err(_) => {
            let _ = thread.join();
            Err(Error::Failed(
                "the capture's thread ended as it started".into(),
            ))
        }
    }
}

/// The capture's thread: makes the tap, runs its run loop, and between runs takes the app's commands.
fn run(
    edges: &[Edge],
    events: Sender<Event>,
    commands: &Receiver<Command>,
    started: &SyncSender<Result<CFRunLoop, Error>>,
) {
    let tapped = Arc::new(Mutex::new(Tapped {
        grab: Grab::new(edges),
        events,
        out: Vec::new(),
        displays: Displays::default(),
        cursor: Cursor::new(System),
        returning: None,
        gestures: Gestures::default(),
        again: false,
    }));
    let in_tap = Arc::clone(&tapped);
    let tap = CGEventTap::new(
        CGEventTapLocation::HID,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        KINDS.to_vec(),
        move |_, kind, event| lock(&in_tap).see(kind, event),
    );
    let Ok(tap) = tap else {
        let _ = started.send(Err(Error::Failed(
            "the system would not make an event tap".into(),
        )));
        return;
    };
    let Ok(source) = tap.mach_port().create_runloop_source(0) else {
        let _ = started.send(Err(Error::Failed(
            "the event tap gave no run loop source".into(),
        )));
        return;
    };
    let run_loop = CFRunLoop::get_current();
    let mode = CFString::from_static_string("kCFRunLoopDefaultMode");
    run_loop.add_source(&source, mode.as_concrete_TypeRef());
    let in_dock = Arc::clone(&tapped);
    let dock = sys::Tap::listen(move |event| lock(&in_dock).dock(event));
    if dock.is_none() {
        tracing::warn!("the system would not make a session tap, gestures will stay here");
    }
    tap.enable();
    if started.send(Ok(run_loop.clone())).is_err() {
        return;
    }
    tracing::debug!(?edges, "capturing");
    loop {
        CFRunLoop::run_in_mode(mode.as_concrete_TypeRef(), SLICE, false);
        let mut tapped = lock(&tapped);
        if std::mem::take(&mut tapped.again) {
            tap.enable();
            if let Some(dock) = &dock {
                dock.enable();
            }
        }
        for command in commands.try_iter() {
            match command {
                Command::Watch(edges) => tapped.grab.watch(&edges),
                Command::Release(to) => tapped.end(Ended::Released, to),
                Command::WatchOwnInput(on) => tapped.grab.watch_own_input(on),
                Command::AllowPrivateCursorHiding(on) => tapped.cursor.allow_private_hiding(on),
                Command::Stop => {
                    tapped.end(Ended::Stopped, None);
                    run_loop.remove_source(&source, mode.as_concrete_TypeRef());
                    tracing::debug!("capture stopped");
                    return;
                }
            }
        }
    }
}

fn lock(tapped: &Mutex<Tapped>) -> MutexGuard<'_, Tapped> {
    // Only the capture's thread takes it, so a panic there ends the capture with it.
    tapped.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the tap's callback and the capture's thread share. The callback runs on that thread, in its run loop.
struct Tapped {
    grab: Grab,
    events: Sender<Event>,
    /// What the grab says, on its way to the app.
    out: Vec<Event>,
    displays: Displays,
    /// The cursor, held while captured and given back however the capture ends: as the capture is released, and as
    /// this is dropped when the thread ends, on a panic that unwinds too.
    cursor: Cursor<System>,
    /// Only for measuring the first movement after release. Never holds back an event.
    returning: Option<AfterRelease>,
    gestures: Gestures,
    /// The system turned the tap off: turn it on again.
    again: bool,
}

impl Tapped {
    /// A true answer removes this event before it reaches the Dock.
    fn dock(&mut self, event: Session) -> bool {
        if matches!(event, Session::Disabled) {
            self.turn_on_again();
            return false;
        }
        let taken = self
            .gestures
            .take(self.grab.is_captured(), event, &mut self.out);
        self.send();
        taken
    }

    /// What the tap does with `event`.
    fn see(&mut self, kind: CGEventType, event: &CGEvent) -> CallbackResult {
        match kind {
            CGEventType::TapDisabledByTimeout => {
                tracing::warn!(
                    "the system turned the event tap off, as it took too long; turning it on again"
                );
                return self.turn_on_again();
            }
            CGEventType::TapDisabledByUserInput => {
                tracing::info!(
                    "the system turned the event tap off for the user's input; turning it on again"
                );
                return self.turn_on_again();
            }
            _ => {}
        }
        let marked =
            event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA) == i64::from(MARK);
        let mut verdict = None;
        for raw in read(kind, event).into_iter().flatten() {
            if let Raw::Motion { at, dx, dy } = raw {
                self.motion(at, (dx, dy), marked);
            }
            let displays = self.displays.get();
            self.grab.entries(emulator::entries());
            let seen = self.grab.see(raw, marked, displays, &mut self.out);
            verdict.get_or_insert(seen);
        }
        self.send();
        match verdict {
            None | Some(Verdict::Pass) => CallbackResult::Keep,
            Some(Verdict::Swallow) => CallbackResult::Drop,
            Some(Verdict::Capture { at }) => {
                self.returning = None;
                self.cursor.hold(at);
                CallbackResult::Drop
            }
        }
    }

    fn motion(&mut self, at: (f64, f64), delta: (f64, f64), marked: bool) {
        if marked {
            // Input put in here can move the cursor too. It ends the measurement.
            self.returning = None;
            return;
        }
        self.cursor.keep(at, delta);
        if let Some(returning) = &mut self.returning
            && let Some((first, moved)) = returning.motion(at, delta, Instant::now())
        {
            self.returning = None;
            tracing::info!(
                target: ENDED,
                first_motion_us = first.as_micros(),
                moved_us = moved.as_micros(),
                "local motion after release"
            );
        }
    }

    fn turn_on_again(&mut self) -> CallbackResult {
        self.end(Ended::TapOff, None);
        self.again = true;
        // The thread turns it on as the run loop returns.
        CFRunLoop::get_current().stop();
        CallbackResult::Keep
    }

    fn send(&mut self) {
        for event in self.out.drain(..) {
            // The app may have stopped listening; the capture goes on until dropped.
            let _ = self.events.send(event);
        }
    }

    /// Ends the capture, if captured, gives the cursor back where it crossed or, with `to`, that far along that edge,
    /// and says why it ended.
    fn end(&mut self, why: Ended, to: Option<(Edge, f64)>) {
        self.gestures.end(&mut self.out);
        let crossed = self.grab.end(&mut self.out);
        let to = to.and_then(|(edge, along)| edge::entry(self.displays.get(), edge, along));
        let tally = self.cursor.give_back(to);
        self.send();
        if let Some(crossed) = crossed {
            self.returning = Some(AfterRelease::new(to.unwrap_or(crossed), Instant::now()));
            why.say(tally.unwrap_or_default());
        }
    }
}

/// A tap can see a nonzero delta before the reported location moves. Both times include any pause by the user.
struct AfterRelease {
    at: (f64, f64),
    released: Instant,
    first: Option<Duration>,
}

impl AfterRelease {
    fn new(at: (f64, f64), released: Instant) -> Self {
        Self {
            at,
            released,
            first: None,
        }
    }

    fn motion(
        &mut self,
        at: (f64, f64),
        (dx, dy): (f64, f64),
        now: Instant,
    ) -> Option<(Duration, Duration)> {
        if dx == 0.0 && dy == 0.0 {
            return None;
        }
        let elapsed = now.duration_since(self.released);
        let first = *self.first.get_or_insert(elapsed);
        (!super::same_point(at, self.at)).then_some((first, elapsed))
    }
}

/// Why a capture ended.
#[derive(Clone, Copy)]
enum Ended {
    /// The app released it.
    Released,
    /// The capture was dropped.
    Stopped,
    /// The system turned a tap off: the HID tap for the user's input, as when Secure Input comes on, or the session
    /// tap.
    TapOff,
}

impl Ended {
    /// One line under [`ENDED`], with what the hold's motions found: how many there were, how many found the cursor
    /// moved and put it back (none where the system parts mouse and cursor), how many calls the system refused, and
    /// the farthest, in points, one found it.
    fn say(self, tally: Tally) {
        let Tally {
            motions,
            put_back,
            refused,
            farthest,
        } = tally;
        let farthest = farthest.round();
        let why = match self {
            Ended::Released => "the app released it",
            Ended::Stopped => "the capture was stopped",
            Ended::TapOff => "the system turned the event tap off for the user's input",
        };
        tracing::info!(
            target: ENDED,
            motions,
            put_back,
            refused,
            farthest,
            "the capture ended: {why}"
        );
    }
}

/// What the tap's event is, as the grab reads it: one event, or two for Caps Lock, which comes as one change.
fn read(kind: CGEventType, event: &CGEvent) -> [Option<Raw>; 2] {
    let one = |raw| [Some(raw), None];
    let button = |button, down| {
        one(Raw::Button {
            button: Some(button),
            down,
        })
    };
    match kind {
        CGEventType::MouseMoved
        | CGEventType::LeftMouseDragged
        | CGEventType::RightMouseDragged
        | CGEventType::OtherMouseDragged => {
            let at = event.location();
            one(Raw::Motion {
                at: (at.x, at.y),
                dx: event.get_double_value_field(EventField::MOUSE_EVENT_DELTA_X),
                dy: event.get_double_value_field(EventField::MOUSE_EVENT_DELTA_Y),
            })
        }
        CGEventType::LeftMouseDown => button(Button::Left, true),
        CGEventType::LeftMouseUp => button(Button::Left, false),
        CGEventType::RightMouseDown => button(Button::Right, true),
        CGEventType::RightMouseUp => button(Button::Right, false),
        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
            let button = match event.get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER)
            {
                2 => Some(Button::Middle),
                3 => Some(Button::Back),
                4 => Some(Button::Forward),
                _ => None,
            };
            one(Raw::Button {
                button,
                down: matches!(kind, CGEventType::OtherMouseDown),
            })
        }
        CGEventType::KeyDown | CGEventType::KeyUp => one(Raw::Key {
            key: code(event).and_then(key::from_mac),
            down: matches!(kind, CGEventType::KeyDown),
            repeat: event.get_integer_value_field(EventField::KEYBOARD_EVENT_AUTOREPEAT) != 0,
        }),
        CGEventType::FlagsChanged => {
            let code = code(event);
            let key = code.and_then(key::from_mac);
            if code == Some(CAPS_LOCK) {
                let press = |down| {
                    Some(Raw::Key {
                        key,
                        down,
                        repeat: false,
                    })
                };
                return [press(true), press(false)];
            }
            let flags = event.get_flags().bits();
            let down = code.and_then(modifier).is_some_and(|bit| flags & bit != 0);
            one(Raw::Key {
                key,
                down,
                repeat: false,
            })
        }
        CGEventType::ScrollWheel => {
            let field = |field| event.get_integer_value_field(field);
            if field(EventField::SCROLL_WHEEL_EVENT_IS_CONTINUOUS) == 0 {
                let notches =
                    |field| small(event.get_integer_value_field(field)).saturating_mul(120);
                one(Raw::Wheel {
                    dx: notches(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_2).saturating_neg(),
                    dy: notches(EventField::SCROLL_WHEEL_EVENT_DELTA_AXIS_1),
                })
            } else {
                one(Raw::Scroll {
                    dx: -f64::from(small(field(
                        EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_2,
                    ))),
                    dy: f64::from(small(field(
                        EventField::SCROLL_WHEEL_EVENT_POINT_DELTA_AXIS_1,
                    ))),
                })
            }
        }
        _ => [None, None],
    }
}

/// The event's virtual key code.
fn code(event: &CGEvent) -> Option<u16> {
    u16::try_from(event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE)).ok()
}

/// The flag that says a modifier key is down, by its virtual key code: the bit for each side, from `IOLLEvent.h` in
/// the I/O Kit, and Fn's.
fn modifier(code: u16) -> Option<u64> {
    match code {
        0x3B => Some(0x0001), // left Control
        0x38 => Some(0x0002), // left Shift
        0x3C => Some(0x0004), // right Shift
        0x37 => Some(0x0008), // left Command
        0x36 => Some(0x0010), // right Command
        0x3A => Some(0x0020), // left Option
        0x3D => Some(0x0040), // right Option
        0x3E => Some(0x2000), // right Control
        code if code == FUNCTION.0 => Some(FUNCTION.1),
        _ => None,
    }
}

/// A count the system gives as 64 bits, which a person's scrolling keeps far smaller.
fn small(value: i64) -> i32 {
    i32::try_from(value.clamp(-100_000, 100_000)).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::{AfterRelease, Duration, Instant};

    #[test]
    fn a_delta_is_not_proof_that_the_cursor_moved() {
        let start = Instant::now();
        let edge = (1439.0, 80.0);
        let mut returning = AfterRelease::new(edge, start);
        let step = Duration::from_millis(8);
        let left = (-4.0, 0.0);
        assert_eq!(returning.motion(edge, (0.0, 0.0), start), None);
        assert_eq!(returning.motion(edge, left, start + step), None);
        assert_eq!(returning.motion(edge, left, start + step * 2), None);
        assert_eq!(
            returning.motion((1435.0, 80.0), left, start + step * 3),
            Some((step, step * 3))
        );
    }
}
