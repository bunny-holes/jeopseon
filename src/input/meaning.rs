//! A trackpad gesture put in by what it means, where the OS takes no trackpad gesture put in. Windows has no touchpad
//! a program can put input into (`CreateSyntheticPointerDevice` makes touch and pen devices only), so each gesture goes
//! in as the keys and the wheel that do there what a Windows precision touchpad does for the same intent. Plain code,
//! so the mapping is tested on every host; `docs/input.md`, "Windows", says why each gesture maps as it does.

use super::{Gesture, Key, Phase, SystemMotion};

/// The wheel's 120ths for a magnification of one: a notch for each tenth, the step most programs zoom by for a notch
/// of Ctrl and the wheel.
const WHEEL_PER_MAGNIFICATION: f64 = 1200.0;

/// A notch of the wheel. Ctrl and the wheel go in a notch at a time: many programs zoom a step for each message,
/// whatever its delta, so finer deltas would zoom them many times too far.
const NOTCH: f64 = 120.0;

/// How long, in seconds, a system swipe that ended is taken to go on at the speed the fingers lifted with.
const FLING: f64 = 0.25;

/// How far, in transitions, a system swipe must reach to do what it means: half of one, as far as a desktop must
/// slide before it is the one that stays.
const REACH: f64 = 0.5;

/// Windows' shortcuts for what the system gestures do, from Microsoft's "Keyboard shortcuts in Windows": Task View,
/// the desktop on the right and on the left, the desktop shown and hidden, and the Start menu. Win+Tab only opens Task
/// View (measured on Windows 11 25H2: pressed again it stays open), so Escape closes it.
const TASK_VIEW: &[Key] = &[Key::LEFT_GUI, Key::TAB];
const CLOSE_TASK_VIEW: &[Key] = &[Key::ESCAPE];
const DESKTOP_RIGHT: &[Key] = &[Key::LEFT_GUI, Key::LEFT_CONTROL, Key::RIGHT_ARROW];
const DESKTOP_LEFT: &[Key] = &[Key::LEFT_GUI, Key::LEFT_CONTROL, Key::LEFT_ARROW];
const SHOW_DESKTOP: &[Key] = &[Key::LEFT_GUI, Key::D];
const START: &[Key] = &[Key::LEFT_GUI];

/// One thing to put in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// A key goes down.
    Down(Key),
    /// A key goes up.
    Up(Key),
    /// The vertical wheel turns by this many 120ths, away from the user.
    Wheel(i32),
}

/// What a system gesture opened, which the reverse gesture closes again while nothing else came between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    TaskView,
    Desktop,
}

/// Turns gesture steps into keys and the wheel, keeping what a gesture leaves open.
#[derive(Debug, Default)]
pub(crate) struct Meaning {
    /// The Control key this pressed for the open magnification, let go of as it ends.
    zoom_key: Option<Key>,
    /// What the open magnification has turned the wheel by, less than a notch, in 120ths.
    zoom: f64,
    /// What the last system gesture opened.
    shown: Option<View>,
}

impl Meaning {
    /// Adds to `out` what to put in for `step`. `held` says whether a key is held down already: a key held is neither
    /// pressed nor let go, so a key the user holds stays held.
    pub(crate) fn step(&mut self, step: Gesture, held: impl Fn(Key) -> bool, out: &mut Vec<Act>) {
        match step {
            Gesture::Magnify { phase, delta } => self.magnify(phase, delta, &held, out),
            // Windows' shortcuts follow no fingers: a system swipe does what it means once they lift.
            Gesture::System {
                motion,
                phase: Phase::Ended,
                progress,
                velocity,
            } => {
                if let Some(keys) =
                    reached(progress, velocity).and_then(|up| self.system(motion, up))
                {
                    tap(keys, &held, out);
                }
            }
            // A Windows touchpad neither rotates nor zooms smartly: nothing, rather than a surprise.
            Gesture::System { .. } | Gesture::Rotate { .. } | Gesture::SmartZoom => {}
        }
    }

    /// A key or a button went in. What a system gesture opened may be closed by it, as a click in Task View closes
    /// it, so the next gesture no longer reverses it.
    pub(crate) fn other_input(&mut self) {
        self.shown = None;
    }

    /// A pinch: Ctrl held for the gesture and the wheel turned at the pointer, as Windows' default handling of a zoom
    /// gesture sends a wheel message with Ctrl down.
    fn magnify(
        &mut self,
        phase: Phase,
        delta: f64,
        held: &impl Fn(Key) -> bool,
        out: &mut Vec<Act>,
    ) {
        if phase == Phase::Began {
            self.zoom = 0.0;
            self.zoom_key = None;
            if !held(Key::LEFT_CONTROL) && !held(Key::RIGHT_CONTROL) {
                out.push(Act::Down(Key::LEFT_CONTROL));
                self.zoom_key = Some(Key::LEFT_CONTROL);
            }
        }
        if phase != Phase::Cancelled {
            self.zoom += delta * WHEEL_PER_MAGNIFICATION;
            let notches = (self.zoom / NOTCH).trunc();
            if notches != 0.0 {
                self.zoom -= notches * NOTCH;
                out.push(Act::Wheel(in_120ths(notches * NOTCH)));
            }
        }
        if matches!(phase, Phase::Ended | Phase::Cancelled) {
            self.zoom = 0.0;
            if let Some(key) = self.zoom_key.take()
                && !held(key)
            {
                out.push(Act::Up(key));
            }
        }
    }

    /// The shortcut for a system gesture that went far enough, `up` when the way it went is the positive one.
    fn system(&mut self, motion: SystemMotion, up: bool) -> Option<&'static [Key]> {
        use SystemMotion::{Horizontal, Pinch, Vertical};
        use View::{Desktop, TaskView};
        let (keys, shown) = match (motion, up, self.shown) {
            // Spaces: the desktop on that side.
            (Horizontal, true, _) => (Some(DESKTOP_RIGHT), None),
            (Horizontal, false, _) => (Some(DESKTOP_LEFT), None),
            // Mission Control: Task View, opened once; down again closes it, as it closes Mission Control.
            (Vertical, true, Some(TaskView)) => (None, Some(TaskView)),
            (Vertical, true, _) => (Some(TASK_VIEW), Some(TaskView)),
            (Vertical, false, Some(TaskView)) => (Some(CLOSE_TASK_VIEW), None),
            // App Exposé: Windows has no view of one program's windows.
            (Vertical, false, shown) => (None, shown),
            // Spreading shows the desktop, pinching hides it again; otherwise pinching is Launchpad: Start.
            (Pinch, true, Some(Desktop)) => (None, Some(Desktop)),
            (Pinch, true, _) => (Some(SHOW_DESKTOP), Some(Desktop)),
            (Pinch, false, Some(Desktop)) => (Some(SHOW_DESKTOP), None),
            (Pinch, false, _) => (Some(START), None),
        };
        self.shown = shown;
        keys
    }
}

/// Whether a system swipe that ended went far enough to do what it means, and whether that way is the positive one:
/// it went far enough when what it travelled, and what it would travel in [`FLING`] at the speed it ended with, reach
/// half a transition. A swipe flicked back reaches less than it travelled.
fn reached(progress: f64, velocity: f64) -> Option<bool> {
    let up = if progress == 0.0 {
        velocity > 0.0
    } else {
        progress > 0.0
    };
    let sign = if up { 1.0 } else { -1.0 };
    (sign * (progress + velocity * FLING) >= REACH).then_some(up)
}

/// Presses `keys` in order and lets them go last first, leaving alone those held already.
fn tap(keys: &[Key], held: &impl Fn(Key) -> bool, out: &mut Vec<Act>) {
    let pressed: Vec<Key> = keys.iter().copied().filter(|&key| !held(key)).collect();
    out.extend(pressed.iter().map(|&key| Act::Down(key)));
    out.extend(pressed.iter().rev().map(|&key| Act::Up(key)));
}

/// Whole 120ths, which the claims' bounds on a magnification keep far inside an `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a whole number of notches, bounded by the claims"
)]
fn in_120ths(value: f64) -> i32 {
    value as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOTHING_HELD: fn(Key) -> bool = |_| false;
    const NONE: [Act; 0] = [];

    fn acts(meaning: &mut Meaning, steps: &[Gesture]) -> Vec<Act> {
        let mut out = Vec::new();
        for &step in steps {
            meaning.step(step, NOTHING_HELD, &mut out);
        }
        out
    }

    fn swipe(motion: SystemMotion, phase: Phase, progress: f64, velocity: f64) -> Gesture {
        Gesture::System {
            motion,
            phase,
            progress,
            velocity,
        }
    }

    /// A whole swipe: begun, moved to `progress`, and lifted there at `velocity`.
    fn whole(motion: SystemMotion, progress: f64, velocity: f64) -> [Gesture; 3] {
        [
            swipe(motion, Phase::Began, 0.0, 0.0),
            swipe(motion, Phase::Changed, progress, 0.0),
            swipe(motion, Phase::Ended, progress, velocity),
        ]
    }

    fn shortcut(keys: &[Key]) -> Vec<Act> {
        let mut out = Vec::new();
        tap(keys, &NOTHING_HELD, &mut out);
        out
    }

    #[test]
    fn a_shortcut_goes_down_in_order_and_up_last_first() {
        assert_eq!(
            shortcut(DESKTOP_RIGHT),
            [
                Act::Down(Key::LEFT_GUI),
                Act::Down(Key::LEFT_CONTROL),
                Act::Down(Key::RIGHT_ARROW),
                Act::Up(Key::RIGHT_ARROW),
                Act::Up(Key::LEFT_CONTROL),
                Act::Up(Key::LEFT_GUI),
            ]
        );
    }

    #[test]
    fn a_swipe_between_spaces_switches_the_desktop_once_the_fingers_lift() {
        let mut meaning = Meaning::default();
        let began_and_moved = acts(
            &mut meaning,
            &whole(SystemMotion::Horizontal, 0.8, 0.0)[..2],
        );
        assert_eq!(began_and_moved, NONE, "nothing before the lift");
        assert_eq!(
            acts(
                &mut meaning,
                &[swipe(SystemMotion::Horizontal, Phase::Ended, 0.8, 0.0)]
            ),
            shortcut(DESKTOP_RIGHT)
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Horizontal, -0.6, -1.0)),
            shortcut(DESKTOP_LEFT)
        );
    }

    #[test]
    fn a_swipe_goes_far_enough_by_its_travel_or_by_a_flick() {
        assert_eq!(reached(0.5, 0.0), Some(true));
        assert_eq!(reached(0.49, 0.0), None);
        assert_eq!(reached(0.2, 1.2), Some(true), "flicked on");
        assert_eq!(reached(0.9, -2.0), None, "flicked back");
        assert_eq!(reached(-0.3, -1.0), Some(false));
        assert_eq!(
            reached(0.0, -3.0),
            Some(false),
            "a flick with no travel yet"
        );
        assert_eq!(reached(0.0, 0.0), None);
    }

    #[test]
    fn a_cancelled_or_short_swipe_does_nothing() {
        let mut meaning = Meaning::default();
        let cancelled = [
            swipe(SystemMotion::Horizontal, Phase::Began, 0.0, 0.0),
            swipe(SystemMotion::Horizontal, Phase::Changed, 0.9, 0.0),
            swipe(SystemMotion::Horizontal, Phase::Cancelled, 0.9, 0.0),
        ];
        assert_eq!(acts(&mut meaning, &cancelled), NONE);
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, 0.2, 0.0)),
            NONE
        );
    }

    #[test]
    fn mission_control_opens_task_view_and_down_closes_it_again() {
        let mut meaning = Meaning::default();
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, 1.0, 0.0)),
            shortcut(TASK_VIEW)
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, 1.0, 0.0)),
            NONE,
            "up again leaves it open"
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, -1.0, 0.0)),
            shortcut(CLOSE_TASK_VIEW),
            "down closes it with Escape: Win+Tab again leaves it open"
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, -1.0, 0.0)),
            NONE,
            "App Exposé has no counterpart"
        );
    }

    #[test]
    fn a_click_or_a_key_ends_what_the_reverse_gesture_would_close() {
        let mut meaning = Meaning::default();
        acts(&mut meaning, &whole(SystemMotion::Vertical, 1.0, 0.0));
        meaning.other_input();
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, -1.0, 0.0)),
            NONE
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Vertical, 1.0, 0.0)),
            shortcut(TASK_VIEW)
        );
    }

    #[test]
    fn spreading_shows_the_desktop_and_pinching_hides_it_or_opens_start() {
        let mut meaning = Meaning::default();
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Pinch, -1.0, 0.0)),
            shortcut(START)
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Pinch, 1.0, 0.0)),
            shortcut(SHOW_DESKTOP)
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Pinch, 1.0, 0.0)),
            NONE
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Pinch, -1.0, 0.0)),
            shortcut(SHOW_DESKTOP)
        );
        assert_eq!(
            acts(&mut meaning, &whole(SystemMotion::Pinch, -1.0, 0.0)),
            shortcut(START)
        );
    }

    #[test]
    fn a_pinch_holds_ctrl_and_turns_the_wheel_a_notch_for_each_tenth() {
        let mut meaning = Meaning::default();
        let magnify = |phase, delta| Gesture::Magnify { phase, delta };
        let out = acts(
            &mut meaning,
            &[
                magnify(Phase::Began, 0.0),
                magnify(Phase::Changed, 0.04),
                magnify(Phase::Changed, 0.07),
                magnify(Phase::Changed, 0.25),
                magnify(Phase::Changed, -0.09),
                magnify(Phase::Ended, -0.3),
            ],
        );
        assert_eq!(
            out,
            [
                Act::Down(Key::LEFT_CONTROL),
                Act::Wheel(120),
                Act::Wheel(240),
                Act::Wheel(-360),
                Act::Up(Key::LEFT_CONTROL),
            ]
        );
    }

    #[test]
    fn a_cancelled_pinch_lets_ctrl_go_and_turns_no_more() {
        let mut meaning = Meaning::default();
        let magnify = |phase, delta| Gesture::Magnify { phase, delta };
        let out = acts(
            &mut meaning,
            &[magnify(Phase::Began, 0.05), magnify(Phase::Cancelled, 0.0)],
        );
        assert_eq!(
            out,
            [Act::Down(Key::LEFT_CONTROL), Act::Up(Key::LEFT_CONTROL)]
        );
    }

    #[test]
    fn a_key_the_user_holds_is_neither_pressed_nor_let_go() {
        let mut meaning = Meaning::default();
        let ctrl_held = |key| key == Key::LEFT_CONTROL;
        let mut out = Vec::new();
        for step in [
            Gesture::Magnify {
                phase: Phase::Began,
                delta: 0.1,
            },
            Gesture::Magnify {
                phase: Phase::Ended,
                delta: 0.0,
            },
        ] {
            meaning.step(step, ctrl_held, &mut out);
        }
        assert_eq!(out, [Act::Wheel(120)]);
        out.clear();
        for step in whole(SystemMotion::Horizontal, 1.0, 0.0) {
            meaning.step(step, ctrl_held, &mut out);
        }
        assert_eq!(
            out,
            [
                Act::Down(Key::LEFT_GUI),
                Act::Down(Key::RIGHT_ARROW),
                Act::Up(Key::RIGHT_ARROW),
                Act::Up(Key::LEFT_GUI),
            ]
        );
    }

    #[test]
    fn ctrl_the_user_presses_during_a_pinch_stays_down() {
        let mut meaning = Meaning::default();
        let mut out = Vec::new();
        meaning.step(
            Gesture::Magnify {
                phase: Phase::Began,
                delta: 0.0,
            },
            NOTHING_HELD,
            &mut out,
        );
        meaning.step(
            Gesture::Magnify {
                phase: Phase::Ended,
                delta: 0.0,
            },
            |key| key == Key::LEFT_CONTROL,
            &mut out,
        );
        assert_eq!(out, [Act::Down(Key::LEFT_CONTROL)]);
    }

    #[test]
    fn rotation_and_smart_zoom_put_nothing_in() {
        let mut meaning = Meaning::default();
        let out = acts(
            &mut meaning,
            &[
                Gesture::Rotate {
                    phase: Phase::Began,
                    degrees: 10.0,
                },
                Gesture::Rotate {
                    phase: Phase::Ended,
                    degrees: 30.0,
                },
                Gesture::SmartZoom,
            ],
        );
        assert_eq!(out, NONE);
    }
}
