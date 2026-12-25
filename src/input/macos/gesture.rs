//! Session events for the Dock and the app under the pointer. See docs/input.md for private fields and sources.

use objc2_core_foundation::{CFData, CFRetained};
use objc2_core_graphics::{CGEvent, CGEventField, CGEventSource, CGEventTapLocation, CGEventType};

use super::sys;
use crate::input::gesture::Open;
use crate::input::{Event, Gesture, Input, MARK, Phase, SystemMotion};

const APP: u32 = 29;
const DOCK: u32 = 30;
const ROTATE: i64 = 5;
const MAGNIFY: i64 = 8;
const SMART: i64 = 22;
const SYSTEM: i64 = 23;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Session {
    Disabled,
    Companion,
    Step(Gesture),
}

fn positive_next() -> bool {
    objc2::available!(macos = 26.0) && !objc2::available!(macos = 27.0)
}

/// Only a beginning seen while captured lets us take the rest, including the last paired marker.
#[derive(Default)]
pub(super) struct Gestures {
    open: Open,
    companion: bool,
}

impl Gestures {
    pub(super) fn take(&mut self, captured: bool, event: Session, out: &mut Vec<Event>) -> bool {
        if !captured {
            return false;
        }
        let companion = std::mem::take(&mut self.companion);
        match event {
            Session::Step(step) if step.valid() && self.open.accept(step) => {
                self.companion = matches!(step, Gesture::System { .. });
                out.push(Event::Input(Input::Gesture(step)));
                true
            }
            Session::Companion => companion,
            _ => false,
        }
    }

    pub(super) fn end(&mut self, out: &mut Vec<Event>) {
        self.companion = false;
        if let Some(cancel) = self.open.cancel() {
            out.push(Event::Input(Input::Gesture(cancel)));
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Fields {
    subtype: i64,
    axis: u16,
    phase: u8,
    amount: f64,
    velocity: f64,
}

impl Fields {
    fn sign(&self, positive_next: bool) -> f64 {
        if self.axis == 1 && !positive_next {
            -1.0
        } else {
            1.0
        }
    }

    fn decode(&self, positive_next: bool) -> Option<Gesture> {
        if self.subtype == SMART {
            return Some(Gesture::SmartZoom);
        }
        let phase = match self.phase {
            1 => Phase::Began,
            2 => Phase::Changed,
            4 => Phase::Ended,
            8 => Phase::Cancelled,
            _ => return None,
        };
        Some(match self.subtype {
            SYSTEM => Gesture::System {
                motion: match self.axis {
                    1 => SystemMotion::Horizontal,
                    2 => SystemMotion::Vertical,
                    3 => SystemMotion::Pinch,
                    _ => return None,
                },
                phase,
                progress: self.amount * self.sign(positive_next),
                velocity: self.velocity * self.sign(positive_next),
            },
            MAGNIFY => Gesture::Magnify {
                phase,
                delta: self.amount,
            },
            ROTATE => Gesture::Rotate {
                phase,
                degrees: self.amount,
            },
            _ => return None,
        })
    }

    fn encode(step: Gesture, positive_next: bool) -> Self {
        let mut fields = Self {
            phase: match step.phase() {
                Some(Phase::Began) => 1,
                Some(Phase::Changed) => 2,
                Some(Phase::Ended) => 4,
                Some(Phase::Cancelled) => 8,
                None => 0,
            },
            ..Self::default()
        };
        match step {
            Gesture::System {
                motion,
                progress,
                velocity,
                ..
            } => {
                fields.subtype = SYSTEM;
                fields.axis = match motion {
                    SystemMotion::Horizontal => 1,
                    SystemMotion::Vertical => 2,
                    SystemMotion::Pinch => 3,
                };
                fields.amount = progress * fields.sign(positive_next);
                fields.velocity = velocity * fields.sign(positive_next);
            }
            Gesture::Magnify { delta, .. } => {
                fields.subtype = MAGNIFY;
                fields.amount = delta;
            }
            Gesture::Rotate { degrees, .. } => {
                fields.subtype = ROTATE;
                fields.amount = degrees;
            }
            Gesture::SmartZoom => fields.subtype = SMART,
        }
        fields
    }

    /// The IOHID queue record required by the Dock since macOS 27. Only our own bounded numbers go in.
    /// The Quartz field header is big endian. The queue and its one or two events are native endian.
    fn append_hid(&self, bytes: &mut Vec<u8>, timestamp: u64) {
        let release = self.phase == 4 || self.velocity != 0.0;
        let size: u16 = if release { 96 } else { 68 };
        bytes.extend(size.to_be_bytes());
        bytes.extend(4205_u16.to_be_bytes());
        bytes.extend(timestamp.to_ne_bytes());
        let mut word = |n: u32| bytes.extend(n.to_ne_bytes());
        for n in [0, 0, 0, 0, if release { 2 } else { 1 }] {
            word(n);
        }
        // Fluid gesture header, position and mask, motion and Dock flavor, 16.16 progress.
        for n in [
            40,
            23,
            u32::from(self.phase) << 24,
            0,
            0,
            0,
            0,
            0,
            3 << 16 | u32::from(self.axis),
            fixed(self.amount),
        ] {
            word(n);
        }
        if release {
            let speed = fixed(self.velocity);
            // Velocity child at depth one, x for horizontal and y otherwise.
            let (x, y) = if self.axis == 1 {
                (speed, 0)
            } else {
                (0, speed)
            };
            for n in [28, 9, 0, 1, x, y, 0] {
                word(n);
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "validated progress and speed fit in signed 16.16"
)]
fn fixed(value: f64) -> u32 {
    ((value * 65536.0).round() as i32).cast_unsigned()
}

pub(super) fn read(kind: u32, event: &CGEvent) -> Option<Session> {
    let int = |field| CGEvent::integer_value_field(Some(event), CGEventField(field));
    let float = |field| CGEvent::double_value_field(Some(event), CGEventField(field));
    if CGEvent::integer_value_field(Some(event), CGEventField::EventSourceUserData)
        == i64::from(MARK)
    {
        return None;
    }
    let subtype = int(110);
    let mut fields = Fields {
        subtype,
        phase: u8::try_from(int(132)).ok()?,
        ..Fields::default()
    };
    match (kind, subtype) {
        (APP, 0 | SYSTEM) => return Some(Session::Companion),
        (DOCK, SYSTEM) => {
            fields.axis = u16::try_from(int(123)).ok()?;
            fields.amount = float(124);
            fields.velocity = float(if fields.axis == 1 { 129 } else { 130 });
        }
        (APP, MAGNIFY) => fields.amount = float(113),
        (APP, ROTATE) => fields.amount = float(114),
        (APP, SMART) => {}
        _ => return None,
    }
    fields.decode(positive_next()).map(Session::Step)
}

fn make(source: &CGEventSource, fields: &Fields) -> Option<CFRetained<CGEvent>> {
    let event = CGEvent::new(Some(source))?;
    let dock = fields.subtype == SYSTEM;
    CGEvent::set_type(Some(&event), CGEventType(if dock { DOCK } else { APP }));
    let int =
        |field, value| CGEvent::set_integer_value_field(Some(&event), CGEventField(field), value);
    let float =
        |field, value| CGEvent::set_double_value_field(Some(&event), CGEventField(field), value);
    int(110, fields.subtype);
    int(132, i64::from(fields.phase));
    match fields.subtype {
        SYSTEM => {
            int(123, i64::from(fields.axis));
            int(134, i64::from(fields.phase));
            float(124, fields.amount);
            float(if fields.axis == 1 { 129 } else { 130 }, fields.velocity);
            if objc2::available!(macos = 27.0) {
                int(138, 3);
                let mut data = CGEvent::new_data(None, Some(&event))?.to_vec();
                fields.append_hid(&mut data, sys::ticks());
                return CGEvent::from_data(None, Some(&CFData::from_bytes(&data)));
            }
            // Older Dock versions also read these bit patterns through aliases.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "the alias holds single precision progress"
            )]
            let bits = (fields.amount as f32).to_bits();
            int(135, i64::from(bits));
            int(165, i64::from(fields.axis));
            let axis = f64::from(f32::from_bits(fields.axis.into()));
            float(119, axis);
            float(139, axis);
        }
        MAGNIFY => float(113, fields.amount),
        ROTATE => float(114, fields.amount),
        _ => {}
    }
    Some(event)
}

/// The Dock chooses the direction at the beginning. A zero first frame can leave Mission Control idle.
pub(super) fn post(source: &CGEventSource, step: Gesture, flags: u64, waiting: &mut bool) -> bool {
    directed(Fields::encode(step, positive_next()), waiting, |fields| {
        send(source, fields, flags)
    })
}

fn directed(fields: Fields, waiting: &mut bool, mut emit: impl FnMut(&Fields) -> bool) -> bool {
    if fields.subtype == SYSTEM {
        if fields.phase == 1 {
            *waiting = fields.amount == 0.0;
            if *waiting {
                return true;
            }
        } else if *waiting {
            if fields.phase == 2 && fields.amount == 0.0 {
                return true;
            }
            *waiting = false;
            if fields.phase == 8 || (fields.amount == 0.0 && fields.velocity == 0.0) {
                return true;
            }
            let begin = Fields {
                phase: 1,
                amount: if fields.amount == 0.0 {
                    fields.velocity / 120.0
                } else {
                    fields.amount
                },
                velocity: 0.0,
                ..fields
            };
            if !emit(&begin) {
                return false;
            }
            if fields.phase == 2 {
                return true;
            }
        }
    }
    emit(&fields)
}

fn send(source: &CGEventSource, fields: &Fields, flags: u64) -> bool {
    let Some(event) = make(source, fields) else {
        return false;
    };
    let companion = if fields.subtype == SYSTEM {
        let Some(marker) = make(source, &Fields::default()) else {
            return false;
        };
        Some(marker)
    } else {
        None
    };
    for e in std::iter::once(event).chain(companion) {
        CGEvent::set_flags(Some(&e), objc2_core_graphics::CGEventFlags(flags));
        CGEvent::set_integer_value_field(
            Some(&e),
            CGEventField::EventSourceUserData,
            i64::from(MARK),
        );
        CGEvent::post(CGEventTapLocation::SessionEventTap, Some(&e));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_motion_keeps_both_signs_across_versions() {
        for (motion, axis) in [
            (SystemMotion::Horizontal, 1),
            (SystemMotion::Vertical, 2),
            (SystemMotion::Pinch, 3),
        ] {
            for positive_next in [false, true] {
                let sign = if axis == 1 && !positive_next {
                    -1.0
                } else {
                    1.0
                };
                for (phase, code) in [
                    (Phase::Began, 1),
                    (Phase::Changed, 2),
                    (Phase::Ended, 4),
                    (Phase::Cancelled, 8),
                ] {
                    let step = Gesture::System {
                        motion,
                        phase,
                        progress: -0.5,
                        velocity: 1.25,
                    };
                    let fields = Fields {
                        subtype: 23,
                        axis,
                        phase: code,
                        amount: -0.5 * sign,
                        velocity: 1.25 * sign,
                    };
                    assert_eq!(Fields::encode(step, positive_next), fields);
                    assert_eq!(fields.decode(positive_next), Some(step));
                }
            }
        }
    }

    #[test]
    fn only_a_captured_beginning_takes_the_steps_and_their_markers() {
        let mut gestures = Gestures::default();
        let mut out = Vec::new();
        let step = |phase| Gesture::System {
            motion: SystemMotion::Vertical,
            phase,
            progress: 0.25,
            velocity: 0.0,
        };
        assert!(!gestures.take(false, Session::Step(step(Phase::Began)), &mut out));
        for phase in [Phase::Changed, Phase::Ended] {
            assert!(!gestures.take(true, Session::Step(step(phase)), &mut out));
            assert!(!gestures.take(true, Session::Companion, &mut out));
        }
        for phase in [Phase::Began, Phase::Changed, Phase::Ended, Phase::Began] {
            assert!(gestures.take(true, Session::Step(step(phase)), &mut out));
            assert!(gestures.take(true, Session::Companion, &mut out));
            assert!(!gestures.take(true, Session::Companion, &mut out));
        }
        gestures.end(&mut out);
        gestures.end(&mut out);
        assert_eq!(
            out,
            [
                Phase::Began,
                Phase::Changed,
                Phase::Ended,
                Phase::Began,
                Phase::Cancelled
            ]
            .map(|p| Event::Input(Input::Gesture(step(p))))
        );
    }

    #[test]
    fn the_first_movement_gives_the_dock_its_direction() {
        let mut waiting = false;
        let mut sent = Vec::new();
        for (phase, amount) in [
            (1, 0.0),
            (8, 0.0),
            (1, 0.0),
            (2, 0.0),
            (2, -0.125),
            (2, -0.25),
            (4, -0.25),
        ] {
            let fields = Fields {
                subtype: SYSTEM,
                axis: 2,
                phase,
                amount,
                velocity: 0.0,
            };
            assert!(directed(fields, &mut waiting, |f| {
                sent.push((f.phase, f.amount));
                true
            }));
        }
        assert_eq!(sent, [(1, -0.125), (2, -0.25), (4, -0.25)]);
        assert!(!waiting);
    }

    #[test]
    fn dock_record_has_a_velocity_child_on_release() {
        let mut bytes = Vec::new();
        let mut fields = Fields {
            subtype: SYSTEM,
            axis: 1,
            phase: 1,
            amount: -0.5,
            velocity: 0.0,
        };
        fields.append_hid(&mut bytes, 123);
        assert_eq!(bytes.len(), 72);
        assert_eq!(&bytes[0..4], &[0, 68, 16, 109]);
        assert_eq!(&bytes[68..72], &(-32768_i32).to_ne_bytes());
        fields.phase = 4;
        fields.velocity = 2.0;
        bytes.clear();
        fields.append_hid(&mut bytes, 124);
        assert_eq!(bytes.len(), 100);
        assert_eq!(&bytes[88..92], &131_072_i32.to_ne_bytes());
    }

    #[test]
    #[ignore = "posts and cancels a small Dock swipe, needs a Mac desktop and Accessibility"]
    fn post_and_cancel_a_swipe() {
        use crate::input::emulator::{Backend, Outcome};
        use crate::input::{held::Held, macos::Emulate, secure::SecureDesktop};
        use std::{thread, time::Duration};
        let mut emulator =
            Emulate::new(SecureDesktop::Served).expect("Accessibility permits posting");
        for (phase, progress) in [
            (Phase::Began, 0.0),
            (Phase::Changed, 0.03),
            (Phase::Cancelled, 0.03),
        ] {
            let step = Gesture::System {
                motion: SystemMotion::Vertical,
                phase,
                progress,
                velocity: 0.0,
            };
            assert_eq!(
                emulator.put(Input::Gesture(step), &Held::default()),
                Outcome::Posted
            );
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    #[ignore = "requires Quartz on macOS, only creates events without posting or capturing them"]
    fn quartz_keeps_the_fields_and_mark() {
        use objc2_core_graphics::CGEventSourceStateID;
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .expect("Quartz makes a source");
        let phase = Phase::Ended;
        for step in [
            Gesture::System {
                motion: SystemMotion::Horizontal,
                phase,
                progress: 0.5,
                velocity: -1.25,
            },
            Gesture::System {
                motion: SystemMotion::Pinch,
                phase,
                progress: -0.5,
                velocity: 1.25,
            },
            Gesture::Magnify { phase, delta: 0.25 },
            Gesture::Rotate {
                phase,
                degrees: -5.0,
            },
            Gesture::SmartZoom,
        ] {
            let fields = Fields::encode(step, positive_next());
            let event = make(&source, &fields).expect("Quartz makes the gesture");
            let kind = CGEvent::r#type(Some(&event)).0;
            assert_eq!(read(kind, &event), Some(Session::Step(step)));
            CGEvent::set_integer_value_field(
                Some(&event),
                CGEventField::EventSourceUserData,
                i64::from(MARK),
            );
            assert_eq!(read(kind, &event), None);
        }
    }
}
