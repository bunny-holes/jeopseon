//! Emulation on macOS: Core Graphics events from an event source of this module's own, posted at the HID location as
//! if they came from a device.

use std::time::{Duration, Instant};

use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation,
    CGEventType, CGMouseButton, CGScrollEventUnit,
};

use super::Displays;
use crate::input::edge;
use crate::input::emulator::{Backend, Outcome};
use crate::input::held::{Held, Pressed};
use crate::input::secure::SecureDesktop;
use crate::input::{Button, Edge, Error, Input, Key, MARK, Permission, key};

/// How soon a click after a click of the same button is a double click, as the system's default has it.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// How long after a move the system may not yet show the cursor where it was put: far longer than it takes, far
/// shorter than a person takes to use this computer's own mouse in between.
const MOVE_SETTLES: Duration = Duration::from_millis(50);

/// How far apart, in points, two clicks of a double click may be.
const CLICK_SLOP: f64 = 4.0;

/// Puts input in through Core Graphics.
pub(crate) struct Emulate {
    source: CFRetained<CGEventSource>,
    displays: Displays,
    last_move: LastMove,
    waiting_for_direction: bool,
    /// The last click, which the next one may follow as a double click.
    click: Option<Click>,
    /// A wheel turned by less than a line, in 120ths.
    wheel: (i32, i32),
    /// Smooth scrolling of less than a point.
    scroll: (f64, f64),
}

/// Where the last move put the cursor, and when. The system may not have moved it yet when the next input asks where it
/// is, and motions come in runs, all at once after the way between two computers stalled: each would start from the
/// same place and undo the one before it (#50). So what comes soon after a move goes on from there.
#[derive(Default)]
struct LastMove(Option<((f64, f64), Instant)>);

impl LastMove {
    fn put(&mut self, at: (f64, f64), now: Instant) {
        self.0 = Some((at, now));
    }

    /// Where the cursor is `now`: where it was last put, or once that has settled, where `system` says.
    fn cursor(&self, now: Instant, system: impl FnOnce() -> (f64, f64)) -> (f64, f64) {
        self.0
            .filter(|(_, when)| now.duration_since(*when) < MOVE_SETTLES)
            .map_or_else(system, |(at, _)| at)
    }
}

struct Click {
    button: Button,
    at: (f64, f64),
    when: Instant,
    count: i64,
}

impl Emulate {
    pub(crate) fn new(_: SecureDesktop) -> Result<Emulate, Error> {
        if !super::permitted(Permission::Accessibility) {
            return Err(Error::Permission(Permission::Accessibility));
        }
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .ok_or_else(|| Error::Failed("the system would not make an event source".into()))?;
        // Each event from this source carries the mark, and holds back none of this computer's own input: by default
        // the system holds it back for a quarter second after each event put in.
        CGEventSource::set_user_data(Some(&source), i64::from(MARK));
        CGEventSource::set_local_events_suppression_interval(Some(&source), 0.0);
        Ok(Emulate {
            source,
            displays: Displays::default(),
            last_move: LastMove::default(),
            waiting_for_direction: false,
            click: None,
            wheel: (0, 0),
            scroll: (0.0, 0.0),
        })
    }

    /// Where the cursor is, a move just posted counted in.
    fn cursor(&self) -> (f64, f64) {
        self.last_move
            .cursor(Instant::now(), || super::pointer().unwrap_or((0.0, 0.0)))
    }

    /// Posts `event`, with the modifiers `held` says are down and the mark.
    fn post(event: Option<CFRetained<CGEvent>>, held: &Held) -> bool {
        let Some(event) = event else {
            return false;
        };
        let event = Some(&*event);
        // The keypad's and Fn's flags, which the system sets on the keys that have them, stay.
        let kept = CGEvent::flags(event).0
            & (CGEventFlags::MaskNumericPad.0
                | CGEventFlags::MaskSecondaryFn.0
                | CGEventFlags::MaskHelp.0);
        CGEvent::set_flags(event, CGEventFlags(kept | modifiers(held)));
        CGEvent::set_integer_value_field(event, CGEventField::EventSourceUserData, i64::from(MARK));
        CGEvent::post(CGEventTapLocation::HIDEventTap, event);
        true
    }

    fn motion(&mut self, dx: f64, dy: f64, held: &Held) -> bool {
        let (x, y) = self.cursor();
        let to = (x + dx, y + dy);
        let to = edge::onto(self.displays.get(), to).unwrap_or(to);
        self.move_to(to, (dx, dy), held)
    }

    /// Moves the cursor to `to`, a motion by `(dx, dy)`, as a drag of what `held` holds down.
    fn move_to(&mut self, to: (f64, f64), (dx, dy): (f64, f64), held: &Held) -> bool {
        let (kind, button, number) = drag(held);
        let event =
            CGEvent::new_mouse_event(Some(&self.source), kind, CGPoint::new(to.0, to.1), button);
        if let Some(event) = event.as_deref() {
            CGEvent::set_double_value_field(Some(event), CGEventField::MouseEventDeltaX, dx);
            CGEvent::set_double_value_field(Some(event), CGEventField::MouseEventDeltaY, dy);
            CGEvent::set_integer_value_field(
                Some(event),
                CGEventField::MouseEventButtonNumber,
                number,
            );
        }
        let posted = Self::post(event, held);
        if posted {
            self.last_move.put(to, Instant::now());
        }
        posted
    }

    fn button(&mut self, button: Button, down: bool, held: &Held) -> bool {
        let at = self.cursor();
        let (kind, cg) = match (button, down) {
            (Button::Left, true) => (CGEventType::LeftMouseDown, CGMouseButton::Left),
            (Button::Left, false) => (CGEventType::LeftMouseUp, CGMouseButton::Left),
            (Button::Right, true) => (CGEventType::RightMouseDown, CGMouseButton::Right),
            (Button::Right, false) => (CGEventType::RightMouseUp, CGMouseButton::Right),
            (_, true) => (CGEventType::OtherMouseDown, CGMouseButton::Center),
            (_, false) => (CGEventType::OtherMouseUp, CGMouseButton::Center),
        };
        let count = self.count(button, down, at);
        let event =
            CGEvent::new_mouse_event(Some(&self.source), kind, CGPoint::new(at.0, at.1), cg);
        if let Some(event) = event.as_deref() {
            CGEvent::set_integer_value_field(
                Some(event),
                CGEventField::MouseEventClickState,
                count,
            );
            CGEvent::set_integer_value_field(
                Some(event),
                CGEventField::MouseEventButtonNumber,
                number(button),
            );
        }
        Self::post(event, held)
    }

    /// Which click of a run of clicks this down is, and the up the same as its down.
    fn count(&mut self, button: Button, down: bool, at: (f64, f64)) -> i64 {
        let last = self.click.as_ref().filter(|click| click.button == button);
        if !down {
            return last.map_or(1, |click| click.count);
        }
        let count = match last {
            Some(click)
                if click.when.elapsed() <= DOUBLE_CLICK
                    && (click.at.0 - at.0).abs() <= CLICK_SLOP
                    && (click.at.1 - at.1).abs() <= CLICK_SLOP =>
            {
                click.count + 1
            }
            _ => 1,
        };
        self.click = Some(Click {
            button,
            at,
            when: Instant::now(),
            count,
        });
        count
    }

    fn key(&self, key: Key, down: bool, repeat: bool, held: &Held) -> Outcome {
        if repeat && !repeats(key) {
            tracing::trace!(?key, "a repeat of a key the Mac does not repeat, left out");
            return Outcome::Nothing;
        }
        let Some(code) = key::to_mac(key) else {
            tracing::debug!(?key, "the Mac has no such key");
            return Outcome::Nothing;
        };
        let event = CGEvent::new_keyboard_event(Some(&self.source), code, down);
        if repeat && let Some(event) = event.as_deref() {
            CGEvent::set_integer_value_field(Some(event), CGEventField::KeyboardEventAutorepeat, 1);
        }
        Outcome::of_posting(Self::post(event, held))
    }

    /// A wheel's 120ths, as lines: a notch is a line, and what is less than a line waits for more.
    fn wheel(&mut self, dx: i32, dy: i32, held: &Held) -> bool {
        self.wheel = (
            self.wheel.0.saturating_add(dx),
            self.wheel.1.saturating_add(dy),
        );
        let lines = (self.wheel.0 / 120, self.wheel.1 / 120);
        self.wheel = (self.wheel.0 % 120, self.wheel.1 % 120);
        if lines == (0, 0) {
            return true;
        }
        // The second wheel is positive to the left.
        let event = CGEvent::new_scroll_wheel_event2(
            Some(&self.source),
            CGScrollEventUnit::Line,
            2,
            lines.1,
            lines.0.saturating_neg(),
            0,
        );
        Self::post(event, held)
    }

    /// Smooth scrolling, in whole points: what is less than a point waits for more.
    fn scroll(&mut self, dx: f64, dy: f64, held: &Held) -> bool {
        self.scroll = (self.scroll.0 + dx, self.scroll.1 + dy);
        let points = (self.scroll.0.trunc(), self.scroll.1.trunc());
        self.scroll = (self.scroll.0 - points.0, self.scroll.1 - points.1);
        if points == (0.0, 0.0) {
            return true;
        }
        let event = CGEvent::new_scroll_wheel_event2(
            Some(&self.source),
            CGScrollEventUnit::Pixel,
            2,
            whole(points.1),
            whole(-points.0),
            0,
        );
        if let Some(event) = event.as_deref() {
            CGEvent::set_integer_value_field(
                Some(event),
                CGEventField::ScrollWheelEventIsContinuous,
                1,
            );
        }
        Self::post(event, held)
    }
}

impl Backend for Emulate {
    fn put(&mut self, input: Input, held: &Held) -> Outcome {
        let posted = match input {
            Input::KeyDown { key, repeat } => return self.key(key, true, repeat, held),
            Input::KeyUp(key) => return self.key(key, false, false, held),
            Input::Motion { dx, dy } => self.motion(dx, dy, held),
            Input::ButtonDown(button) => self.button(button, true, held),
            Input::ButtonUp(button) => self.button(button, false, held),
            Input::Wheel { dx, dy } => self.wheel(dx, dy, held),
            Input::Scroll { dx, dy } => self.scroll(dx, dy, held),
            Input::Gesture(step) => super::gesture::post(
                &self.source,
                step,
                modifiers(held),
                &mut self.waiting_for_direction,
            ),
        };
        Outcome::of_posting(posted)
    }

    fn enter(&mut self, edge: Edge, along: f64, held: &Held) -> Outcome {
        let to = edge::entry(self.displays.get(), edge, along);
        Outcome::of_posting(to.is_some_and(|to| self.move_to(to, (0.0, 0.0), held)))
    }
}

/// The event a motion is with `held` buttons down: a drag of the left button, else the right, else another.
fn drag(held: &Held) -> (CGEventType, CGMouseButton, i64) {
    let down = |button| held.contains(Pressed::Button(button));
    if down(Button::Left) {
        (CGEventType::LeftMouseDragged, CGMouseButton::Left, 0)
    } else if down(Button::Right) {
        (CGEventType::RightMouseDragged, CGMouseButton::Right, 1)
    } else if let Some(other) = held.buttons().next() {
        (
            CGEventType::OtherMouseDragged,
            CGMouseButton::Center,
            number(other),
        )
    } else {
        (CGEventType::MouseMoved, CGMouseButton::Left, 0)
    }
}

/// The system's number for a button.
fn number(button: Button) -> i64 {
    match button {
        Button::Left => 0,
        Button::Right => 1,
        Button::Middle => 2,
        Button::Back => 3,
        Button::Forward => 4,
    }
}

/// Whether the Mac repeats `key` while it is held. A modifier and Caps Lock come as one change of the flags, never
/// repeated; Windows repeats them, and a repeat of one put in here would be another change of the flags, which Caps
/// Lock and a shortcut of modifiers alone may take for another press.
fn repeats(key: Key) -> bool {
    !matches!(key.usage(), 0x39 | 0xE0..=0xE7)
}

/// The modifier flags for the keys `held`, and Caps Lock as it is on this computer.
fn modifiers(held: &Held) -> u64 {
    let here = CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState);
    held_flags(held) | (here.0 & CGEventFlags::MaskAlphaShift.0)
}

/// The flags of the modifier keys `held`: the flag of each modifier and the bit of its side, from `IOLLEvent.h` in
/// the I/O Kit.
fn held_flags(held: &Held) -> u64 {
    let mut flags = CGEventFlags::MaskNonCoalesced.0;
    for key in held.keys() {
        flags |= match key.usage() {
            0xE0 => CGEventFlags::MaskControl.0 | 0x0001,
            0xE1 => CGEventFlags::MaskShift.0 | 0x0002,
            0xE2 => CGEventFlags::MaskAlternate.0 | 0x0020,
            0xE3 => CGEventFlags::MaskCommand.0 | 0x0008,
            0xE4 => CGEventFlags::MaskControl.0 | 0x2000,
            0xE5 => CGEventFlags::MaskShift.0 | 0x0004,
            0xE6 => CGEventFlags::MaskAlternate.0 | 0x0040,
            0xE7 => CGEventFlags::MaskCommand.0 | 0x0010,
            _ => 0,
        };
    }
    flags
}

/// Whole points, which the claims' bounds keep far inside an `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the claims' bounds keep it small, and the cast saturates"
)]
fn whole(points: f64) -> i32 {
    points as i32
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use objc2_core_graphics::CGEventFlags;

    use super::{LastMove, MOVE_SETTLES, held_flags, repeats};
    use crate::input::held::{Held, Pressed};
    use crate::input::{Button, Key};

    fn key(usage: u16) -> Key {
        Key::from_usage(usage).expect("a usage the keyboard page has")
    }

    #[test]
    fn motions_that_come_together_add_up_though_the_system_still_shows_the_old_place() {
        let now = Instant::now();
        let mut last = LastMove::default();
        for _ in 0..10 {
            let (x, y) = last.cursor(now, || (100.0, 40.0));
            last.put((x + 12.0, y), now);
        }
        assert_eq!(last.cursor(now, || (100.0, 40.0)), (220.0, 40.0));
    }

    #[test]
    fn a_settled_move_leaves_the_place_to_the_system() {
        let now = Instant::now();
        let mut last = LastMove::default();
        last.put((220.0, 40.0), now);
        assert_eq!(
            last.cursor(now + MOVE_SETTLES, || (300.0, 50.0)),
            (300.0, 50.0),
            "this computer's own mouse moved it since"
        );
    }

    #[test]
    fn a_modifier_or_caps_lock_is_never_repeated() {
        for usage in [0x39, 0xE0, 0xE1, 0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7] {
            assert!(!repeats(key(usage)), "{usage:#X}");
        }
        for usage in [0x04, 0x28, 0x2C, 0x4F, 0x3A] {
            assert!(repeats(key(usage)), "{usage:#X}");
        }
    }

    #[test]
    fn each_modifier_held_sets_its_flag_and_its_side() {
        let none = CGEventFlags::MaskNonCoalesced.0;
        let mut held = Held::default();
        assert_eq!(held_flags(&held), none);
        held.press(Pressed::Key(key(0x04)));
        held.press(Pressed::Button(Button::Left));
        assert_eq!(held_flags(&held), none, "a letter and a button set none");
        held.press(Pressed::Key(key(0xE1)));
        held.press(Pressed::Key(key(0xE7)));
        let both = none | CGEventFlags::MaskShift.0 | 0x0002 | CGEventFlags::MaskCommand.0 | 0x0010;
        assert_eq!(held_flags(&held), both, "left Shift and right Command");
        held.press(Pressed::Key(key(0xE5)));
        assert_eq!(
            held_flags(&held),
            both | 0x0004,
            "both Shifts: one flag, two sides"
        );
        held.lift(Pressed::Key(key(0xE1)));
        assert_eq!(
            held_flags(&held),
            none | CGEventFlags::MaskShift.0 | 0x0004 | CGEventFlags::MaskCommand.0 | 0x0010,
            "the right Shift still holds the flag"
        );
        let mut each = Held::default();
        for (usage, flag) in [
            (0xE0, CGEventFlags::MaskControl.0 | 0x0001),
            (0xE2, CGEventFlags::MaskAlternate.0 | 0x0020),
            (0xE3, CGEventFlags::MaskCommand.0 | 0x0008),
            (0xE4, CGEventFlags::MaskControl.0 | 0x2000),
            (0xE6, CGEventFlags::MaskAlternate.0 | 0x0040),
        ] {
            each.press(Pressed::Key(key(usage)));
            assert_eq!(held_flags(&each), none | flag, "{usage:#X}");
            each.lift(Pressed::Key(key(usage)));
        }
    }
}
