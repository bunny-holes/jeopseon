//! The capture's state: whether it has the input, what it reported down, what this computer's programs saw go down,
//! and what each event of this computer's mouse and keyboard comes to.

use super::edge::{self, Rect};
use super::held::{Held, Pressed};
use super::{Button, Edge, Event, Input, Key};

/// An event of this computer's mouse or keyboard, as the tap or the hooks saw it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Raw {
    /// The pointer moved by `(dx, dy)` points, to `at` in the screen's coordinates.
    Motion { at: (f64, f64), dx: f64, dy: f64 },
    /// A button went down or up; `None` for a button with no name here.
    Button { button: Option<Button>, down: bool },
    /// A key went down or up; `None` for a key with no usage. `repeat` when the OS marks it as its repeat.
    Key {
        key: Option<Key>,
        down: bool,
        repeat: bool,
    },
    /// A wheel turned, in 120ths.
    Wheel { dx: i32, dy: i32 },
    /// Smooth scrolling, in points.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        expect(dead_code, reason = "Windows' hooks see wheels only")
    )]
    Scroll { dx: f64, dy: f64 },
}

impl Raw {
    fn is_up(self) -> bool {
        matches!(
            self,
            Raw::Button { down: false, .. } | Raw::Key { down: false, .. }
        )
    }
}

/// What to do with an event.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Verdict {
    /// Let it reach this computer's programs.
    Pass,
    /// Keep it from them.
    Swallow,
    /// Keep it from them, and capture: hold the pointer where it is, at `at`.
    Capture { at: (f64, f64) },
}

/// A capture's state.
#[derive(Debug)]
pub(crate) struct Grab {
    edges: Vec<Edge>,
    watch_own: bool,
    /// The watched edge input put in here pushed through last, until the pointer leaves it or comes in anew.
    reached: Option<Edge>,
    /// The emulator's entries seen so far.
    entries: u64,
    /// Keys and buttons this computer's own input put down, which its programs saw go down.
    local: Held,
    /// Set while captured.
    captured: Option<Captured>,
}

#[derive(Debug)]
struct Captured {
    /// Where the pointer crossed, and is held.
    at: (f64, f64),
    /// What was reported down, and not yet up.
    held: Held,
}

impl Grab {
    pub(crate) fn new(edges: &[Edge]) -> Grab {
        Grab {
            edges: edges.to_vec(),
            watch_own: false,
            reached: None,
            entries: 0,
            local: Held::default(),
            captured: None,
        }
    }

    pub(crate) fn watch(&mut self, edges: &[Edge]) {
        edges.clone_into(&mut self.edges);
    }

    /// Notes how many entries an emulator of this process has made: after a new one, the pointer has come in anew,
    /// and reaching the edge it stands at is told again.
    pub(crate) fn entries(&mut self, entries: u64) {
        if entries != self.entries {
            self.entries = entries;
            self.reached = None;
        }
    }

    pub(crate) fn watch_own_input(&mut self, on: bool) {
        self.watch_own = on;
    }

    #[cfg(any(target_os = "macos", test))]
    pub(super) fn is_captured(&self) -> bool {
        self.captured.is_some()
    }

    /// What to do with `raw`, an event this computer's OS saw, `marked` when this module put it in. What it comes to
    /// for the app goes in `out`.
    pub(crate) fn see(
        &mut self,
        raw: Raw,
        marked: bool,
        displays: &[Rect],
        out: &mut Vec<Event>,
    ) -> Verdict {
        if self.captured.is_some() {
            return if marked {
                Verdict::Pass
            } else {
                self.take(raw, out)
            };
        }
        if let Raw::Motion { at, .. } = raw
            && let Some(edge) = self.reached
            && !edge::at_edge(displays, at, edge)
        {
            self.reached = None;
        }
        if marked {
            if let Raw::Motion { at, dx, dy } = raw
                && let Some(edge) = edge::pushed(displays, at, (dx, dy), &self.edges)
                && self.reached != Some(edge)
            {
                self.reached = Some(edge);
                out.push(Event::Reached {
                    edge,
                    along: edge::along(displays, at, edge),
                });
            }
            return Verdict::Pass;
        }
        if self.watch_own && !raw.is_up() {
            self.watch_own = false;
            out.push(Event::OwnInput);
        }
        match raw {
            Raw::Key {
                key: Some(key),
                down,
                ..
            } => self.note(Pressed::Key(key), down),
            Raw::Button {
                button: Some(button),
                down,
            } => self.note(Pressed::Button(button), down),
            Raw::Motion { at, dx, dy } => {
                // A drag stays here: crossing with a button down would leave it down for the programs here.
                if self.local.buttons().next().is_none()
                    && let Some(edge) = edge::pushed(displays, at, (dx, dy), &self.edges)
                {
                    self.captured = Some(Captured {
                        at,
                        held: Held::default(),
                    });
                    self.reached = None;
                    out.push(Event::Crossed {
                        edge,
                        along: edge::along(displays, at, edge),
                    });
                    return Verdict::Capture { at };
                }
            }
            Raw::Key { key: None, .. }
            | Raw::Button { button: None, .. }
            | Raw::Wheel { .. }
            | Raw::Scroll { .. } => {}
        }
        Verdict::Pass
    }

    /// Notes what this computer's programs see go down or up.
    fn note(&mut self, pressed: Pressed, down: bool) {
        if down {
            self.local.press(pressed);
        } else {
            self.local.lift(pressed);
        }
    }

    /// While captured: `raw` goes to the app, and not to this computer's programs, but for the up of what they saw go
    /// down before.
    fn take(&mut self, raw: Raw, out: &mut Vec<Event>) -> Verdict {
        let Some(captured) = self.captured.as_mut() else {
            return Verdict::Pass;
        };
        let input = match raw {
            Raw::Motion { dx, dy, .. } => {
                (dx != 0.0 || dy != 0.0).then_some(Input::Motion { dx, dy })
            }
            Raw::Wheel { dx, dy } => (dx != 0 || dy != 0).then_some(Input::Wheel { dx, dy }),
            Raw::Scroll { dx, dy } => (dx != 0.0 || dy != 0.0).then_some(Input::Scroll { dx, dy }),
            Raw::Key {
                key: None, down, ..
            }
            | Raw::Button { button: None, down } => {
                // No name to report it by: its down is kept from both computers, its up goes where it may be owed.
                return if down {
                    Verdict::Swallow
                } else {
                    Verdict::Pass
                };
            }
            Raw::Key {
                key: Some(key),
                down: true,
                repeat,
            } => {
                let pressed = Pressed::Key(key);
                if captured.held.contains(pressed) {
                    Some(Input::KeyDown { key, repeat: true })
                } else if repeat || self.local.contains(pressed) {
                    // The repeat of a key that went down here before the capture: kept from both.
                    None
                } else {
                    captured.held.press(pressed);
                    Some(Input::KeyDown { key, repeat: false })
                }
            }
            Raw::Button {
                button: Some(button),
                down: true,
            } => {
                let pressed = Pressed::Button(button);
                (!self.local.contains(pressed) && captured.held.press(pressed))
                    .then_some(Input::ButtonDown(button))
            }
            Raw::Key {
                key: Some(key),
                down: false,
                ..
            } => {
                return Self::up(captured, &mut self.local, Pressed::Key(key), out);
            }
            Raw::Button {
                button: Some(button),
                down: false,
            } => {
                return Self::up(captured, &mut self.local, Pressed::Button(button), out);
            }
        };
        if let Some(input) = input {
            out.push(Event::Input(input));
        }
        Verdict::Swallow
    }

    /// An up while captured: reported when its down was, or else let through to the programs here, which may have seen
    /// it go down.
    fn up(
        captured: &mut Captured,
        local: &mut Held,
        pressed: Pressed,
        out: &mut Vec<Event>,
    ) -> Verdict {
        if captured.held.lift(pressed) {
            out.push(Event::Input(pressed.up()));
            Verdict::Swallow
        } else {
            local.lift(pressed);
            Verdict::Pass
        }
    }

    /// Ends the capture: reports up what it reported down and not up, last down first up, then
    /// [`Event::Released`]. Returns where the pointer crossed, to put it back there; `None` when not captured.
    pub(crate) fn end(&mut self, out: &mut Vec<Event>) -> Option<(f64, f64)> {
        let mut captured = self.captured.take()?;
        while let Some(pressed) = captured.held.pop() {
            out.push(Event::Input(pressed.up()));
        }
        out.push(Event::Released);
        Some(captured.at)
    }
}

#[cfg(test)]
mod tests {
    use super::{Grab, Raw, Verdict};
    use crate::input::edge::Rect;
    use crate::input::{Button, Edge, Event, Input, Key};

    const SCREEN: [Rect; 1] = [Rect {
        x: 0.0,
        y: 0.0,
        width: 1440.0,
        height: 900.0,
    }];

    fn key(usage: u16) -> Key {
        Key::from_usage(usage).expect("a usage the keyboard page has")
    }

    fn press(usage: u16, down: bool) -> Raw {
        Raw::Key {
            key: Some(key(usage)),
            down,
            repeat: false,
        }
    }

    fn see(grab: &mut Grab, raw: Raw, marked: bool) -> (Verdict, Vec<Event>) {
        let mut out = Vec::new();
        let verdict = grab.see(raw, marked, &SCREEN, &mut out);
        (verdict, out)
    }

    /// Pushes the pointer out through the right edge.
    /// Where (1439, 400) is along the right edge of [`SCREEN`].
    const ALONG: f64 = 400.0 / 899.0;

    const OUT: Raw = Raw::Motion {
        at: (1439.0, 400.0),
        dx: 6.0,
        dy: 0.0,
    };

    #[test]
    fn crossing_a_watched_edge_captures() {
        let mut grab = Grab::new(&[Edge::Right]);
        let along = Raw::Motion {
            at: (1439.0, 400.0),
            dx: 0.0,
            dy: 3.0,
        };
        assert_eq!(see(&mut grab, along, false), (Verdict::Pass, vec![]));
        assert_eq!(
            see(&mut grab, OUT, false),
            (
                Verdict::Capture {
                    at: (1439.0, 400.0)
                },
                vec![Event::Crossed {
                    edge: Edge::Right,
                    along: ALONG
                }]
            )
        );
        assert!(grab.is_captured());
        let moved = Raw::Motion {
            at: (1439.0, 400.0),
            dx: 2.5,
            dy: -1.0,
        };
        assert_eq!(
            see(&mut grab, moved, false),
            (
                Verdict::Swallow,
                vec![Event::Input(Input::Motion { dx: 2.5, dy: -1.0 })]
            )
        );
        let scrolled = Raw::Scroll { dx: 0.0, dy: 12.0 };
        assert_eq!(
            see(&mut grab, scrolled, false),
            (
                Verdict::Swallow,
                vec![Event::Input(Input::Scroll { dx: 0.0, dy: 12.0 })]
            )
        );
        let still = Raw::Wheel { dx: 0, dy: 0 };
        assert_eq!(
            see(&mut grab, still, false),
            (Verdict::Swallow, vec![]),
            "nothing to report"
        );
    }

    #[test]
    fn the_end_reports_up_what_went_down_then_released() {
        let mut grab = Grab::new(&[Edge::Right]);
        see(&mut grab, OUT, false);
        see(&mut grab, press(0xE1, true), false);
        see(
            &mut grab,
            Raw::Button {
                button: Some(Button::Left),
                down: true,
            },
            false,
        );
        see(&mut grab, press(0x04, true), false);
        let (verdict, out) = see(&mut grab, press(0x04, true), false);
        assert_eq!(verdict, Verdict::Swallow);
        assert_eq!(
            out,
            [Event::Input(Input::KeyDown {
                key: key(0x04),
                repeat: true
            })],
            "a down again is a repeat"
        );
        see(&mut grab, press(0x04, false), false);
        let mut out = Vec::new();
        assert_eq!(grab.end(&mut out), Some((1439.0, 400.0)));
        assert_eq!(
            out,
            [
                Event::Input(Input::ButtonUp(Button::Left)),
                Event::Input(Input::KeyUp(key(0xE1))),
                Event::Released,
            ]
        );
        assert!(!grab.is_captured());
        assert_eq!(grab.end(&mut out), None, "once");
    }

    #[test]
    fn a_key_held_here_before_the_capture_stays_here() {
        let mut grab = Grab::new(&[Edge::Right]);
        assert_eq!(see(&mut grab, press(0xE1, true), false).0, Verdict::Pass);
        see(&mut grab, OUT, false);
        let repeat = Raw::Key {
            key: Some(key(0xE1)),
            down: true,
            repeat: true,
        };
        assert_eq!(
            see(&mut grab, repeat, false),
            (Verdict::Swallow, vec![]),
            "its repeat is kept from both"
        );
        assert_eq!(
            see(&mut grab, press(0xE1, true), false),
            (Verdict::Swallow, vec![]),
            "Windows' repeat too"
        );
        assert_eq!(
            see(&mut grab, press(0xE1, false), false),
            (Verdict::Pass, vec![]),
            "its up goes here"
        );
        let mut out = Vec::new();
        grab.end(&mut out);
        assert_eq!(out, [Event::Released]);
    }

    #[test]
    fn a_key_with_no_usage_goes_down_nowhere_and_up_here() {
        let mut grab = Grab::new(&[Edge::Right]);
        see(&mut grab, OUT, false);
        let nameless = |down| Raw::Key {
            key: None,
            down,
            repeat: false,
        };
        assert_eq!(
            see(&mut grab, nameless(true), false),
            (Verdict::Swallow, vec![])
        );
        assert_eq!(
            see(&mut grab, nameless(false), false),
            (Verdict::Pass, vec![])
        );
        assert_eq!(
            see(&mut grab, press(0x05, false), false),
            (Verdict::Pass, vec![]),
            "an up owed to no one"
        );
    }

    #[test]
    fn a_drag_does_not_cross() {
        let mut grab = Grab::new(&[Edge::Right]);
        see(
            &mut grab,
            Raw::Button {
                button: Some(Button::Left),
                down: true,
            },
            false,
        );
        assert_eq!(see(&mut grab, OUT, false), (Verdict::Pass, vec![]));
        see(
            &mut grab,
            Raw::Button {
                button: Some(Button::Left),
                down: false,
            },
            false,
        );
        assert_eq!(
            see(&mut grab, OUT, false).1,
            [Event::Crossed {
                edge: Edge::Right,
                along: ALONG
            }]
        );
    }

    #[test]
    fn input_put_in_here_reaches_an_edge_and_never_crosses() {
        let mut grab = Grab::new(&[Edge::Right]);
        assert_eq!(
            see(&mut grab, OUT, true),
            (
                Verdict::Pass,
                vec![Event::Reached {
                    edge: Edge::Right,
                    along: ALONG
                }]
            )
        );
        assert_eq!(
            see(&mut grab, OUT, true),
            (Verdict::Pass, vec![]),
            "once while it stays there"
        );
        let back = Raw::Motion {
            at: (1300.0, 400.0),
            dx: -139.0,
            dy: 0.0,
        };
        see(&mut grab, back, true);
        assert_eq!(
            see(&mut grab, OUT, true).1,
            [Event::Reached {
                edge: Edge::Right,
                along: ALONG
            }],
            "again once it left"
        );
        assert!(!grab.is_captured());
        see(&mut grab, OUT, false);
        let marked = Raw::Key {
            key: Some(key(0x04)),
            down: true,
            repeat: false,
        };
        assert_eq!(
            see(&mut grab, marked, true),
            (Verdict::Pass, vec![]),
            "captured, what is put in still goes in"
        );
    }

    #[test]
    fn own_input_is_told_once_when_watched() {
        let mut grab = Grab::new(&[]);
        let moved = Raw::Motion {
            at: (10.0, 10.0),
            dx: 1.0,
            dy: 0.0,
        };
        assert_eq!(see(&mut grab, moved, false).1, []);
        grab.watch_own_input(true);
        assert_eq!(
            see(&mut grab, moved, true).1,
            [],
            "not for input put in here"
        );
        assert_eq!(
            see(&mut grab, press(0x04, false), false).1,
            [],
            "nor for an up"
        );
        assert_eq!(see(&mut grab, moved, false).1, [Event::OwnInput]);
        assert_eq!(see(&mut grab, moved, false).1, [], "once");
        grab.watch_own_input(true);
        grab.watch(&[Edge::Right]);
        assert_eq!(
            see(&mut grab, OUT, false).1,
            [
                Event::OwnInput,
                Event::Crossed {
                    edge: Edge::Right,
                    along: ALONG
                }
            ]
        );
        grab.watch_own_input(true);
        assert_eq!(
            see(&mut grab, moved, false).1,
            [Event::Input(Input::Motion { dx: 1.0, dy: 0.0 })],
            "never while captured"
        );
    }

    #[test]
    fn an_entry_tells_reaching_the_same_edge_again() {
        let mut grab = Grab::new(&[Edge::Right]);
        assert_eq!(
            see(&mut grab, OUT, true).1,
            [Event::Reached {
                edge: Edge::Right,
                along: ALONG
            }]
        );
        assert_eq!(see(&mut grab, OUT, true).1, [], "once while it stays");
        grab.entries(0);
        assert_eq!(see(&mut grab, OUT, true).1, [], "no new entry");
        grab.entries(1);
        assert_eq!(
            see(&mut grab, OUT, true).1,
            [Event::Reached {
                edge: Edge::Right,
                along: ALONG
            }],
            "came in anew"
        );
    }
}
