//! Emulation on Windows: `SendInput`, keys by scan code, motion as absolute moves, and trackpad gestures by what they
//! mean (`input::meaning`).

use std::time::{Duration, Instant};

use super::sys::{self, Desktop, InputDesktop, Put};
use crate::input::edge::{self, Rect};
use crate::input::emulator::{Backend, Outcome};
use crate::input::held::{Held, Pressed};
use crate::input::meaning::{Act, Meaning};
use crate::input::secure::SecureDesktop;
use crate::input::{Edge, Error, Gesture, Input, Key, key};

/// How long the displays read last are taken as they are.
const DISPLAYS_STALE: Duration = Duration::from_secs(1);

/// How often, at most, the emulator looks whether another desktop takes input, as the capture does at each tick. It
/// looks at once when Windows refuses an input.
const DESKTOP_STALE: Duration = Duration::from_millis(250);

/// A wheel's 120ths for a point of smooth scrolling: a notch, 120, scrolls about 40 points.
const WHEEL_PER_POINT: f64 = 3.0;

/// What moving the pointer in counts as.
const ENTRY: Input = Input::Motion { dx: 0.0, dy: 0.0 };

/// The virtual keys of Pause and Num Lock: Windows reads their scan code, 0x45 for both, as Num Lock's.
const VK_PAUSE: u16 = 0x13;
const VK_NUMLOCK: u16 = 0x90;

/// Puts input in through `SendInput`, from the desktop that takes input when this process may open it.
pub(crate) struct Emulate {
    /// What the gestures put in so far leave open: Ctrl held for a pinch, the view a swipe opened.
    meaning: Meaning,
    /// What a gesture step puts in, kept for the next step.
    acts: Vec<Act>,
    displays: Vec<Rect>,
    read: Option<Instant>,
    /// When the emulator last looked for the desktop that takes input.
    looked: Option<Instant>,
    /// The desktop this thread moved to, kept open while it is there. None while it is on the one it started on.
    desktop: Option<Desktop>,
    /// Whether the desktop this thread is on is the secure one.
    on_secure: bool,
    /// What it puts in there.
    secure: SecureDesktop,
    /// Whether Windows refused `MouseKeys` already, said once.
    mouse_keys_refused: bool,
    /// What is left of a motion below a pixel.
    motion: (f64, f64),
    /// What is left of smooth scrolling below a 120th.
    scroll: (f64, f64),
}

impl Emulate {
    #[expect(
        clippy::unnecessary_wraps,
        reason = "the emulators of the other platforms can fail to start"
    )]
    pub(crate) fn new(secure: SecureDesktop) -> Result<Emulate, Error> {
        if !sys::see_physical_pixels() {
            tracing::debug!("the emulator's thread could not see the displays in physical pixels");
        }
        Ok(Emulate {
            meaning: Meaning::default(),
            acts: Vec::new(),
            displays: Vec::new(),
            read: None,
            looked: None,
            desktop: None,
            on_secure: sys::on_secure_desktop(),
            secure,
            mouse_keys_refused: false,
            motion: (0.0, 0.0),
            scroll: (0.0, 0.0),
        })
    }

    /// Moves this thread to the desktop that takes input when it is another this process may open, as the secure
    /// desktop is to a process running as SYSTEM in the session. True when it moved. The thread has no hook and no
    /// window, so Windows lets it move.
    fn follow_input_desktop(&mut self) -> bool {
        self.looked = Some(Instant::now());
        let InputDesktop::There(other) = InputDesktop::now() else {
            return false;
        };
        let secure = other.is_secure();
        match other.enter() {
            // The desktop it was on before is closed as it is dropped here.
            Ok(entered) => {
                self.desktop = Some(entered);
                self.on_secure = secure;
                tracing::info!("emulation follows the desktop that takes input");
                true
            }
            Err(why) => {
                tracing::warn!(why, "emulation stays on its desktop");
                false
            }
        }
    }

    /// Makes Windows draw the pointer this puts in when it counts no mouse, as on a computer only ever driven from
    /// another, by turning `MouseKeys` on. Left on, as Deskflow leaves it: turning it off again lost the pointer for
    /// good there. A mouse plugged in later finds it on and changes nothing.
    fn show_pointer(&mut self) {
        if sys::mouse_present() {
            return;
        }
        match sys::turn_mouse_keys_on() {
            Ok(true) => tracing::info!(
                "MouseKeys turned on: Windows counts no mouse here and would draw no pointer"
            ),
            Err(error) if !self.mouse_keys_refused => {
                self.mouse_keys_refused = true;
                tracing::warn!(%error, "MouseKeys could not be turned on: the pointer put in may not be drawn");
            }
            Ok(false) | Err(_) => {}
        }
    }

    /// Looks for the desktop that takes input again, when it was last looked for a while ago.
    fn follow_when_stale(&mut self) {
        if self
            .looked
            .is_none_or(|looked| looked.elapsed() >= DESKTOP_STALE)
        {
            self.follow_input_desktop();
            self.show_pointer();
        }
    }

    /// Whether the desktop this thread is on is one it puts `input` in on.
    fn takes(&self, input: Input) -> bool {
        !self.on_secure || self.secure.takes(input)
    }

    /// Whether it is one it puts this part of a gesture in on.
    fn takes_act(&self, act: Act) -> bool {
        !self.on_secure || self.secure.takes_act(act)
    }

    /// Puts something in with `put`, from the desktop that takes input. Refused, it looks again for that desktop at once
    /// and, when it moved, puts the same in once more: what came as the desktop changed is not lost.
    fn put_once_more_if_it_moved(&mut self, put: impl Fn(&mut Self) -> Outcome) -> Outcome {
        match put(self) {
            Outcome::Refused if self.follow_input_desktop() => put(self),
            outcome => outcome,
        }
    }

    /// Puts `input` in from the desktop this thread is on, unless that one is left alone. A gesture goes in as what
    /// [`Emulate::gesture`] made of it.
    fn put_here(&mut self, input: Input) -> Outcome {
        if !self.takes(input) {
            return Outcome::Nothing;
        }
        match input {
            Input::Motion { dx, dy } => Outcome::of_posting(self.motion(dx, dy)),
            Input::ButtonDown(button) => {
                Outcome::of_posting(sys::send(Put::Button { button, down: true }))
            }
            Input::ButtonUp(button) => Outcome::of_posting(sys::send(Put::Button {
                button,
                down: false,
            })),
            // Windows repeats a key by its down again.
            Input::KeyDown { key, .. } => press(key, false),
            Input::KeyUp(key) => press(key, true),
            Input::Wheel { dx, dy } => Outcome::of_posting(wheel(dx, dy)),
            Input::Scroll { dx, dy } => Outcome::of_posting(self.scroll(dx, dy)),
            Input::Gesture(_) => self.acts(),
        }
    }

    /// Turns a gesture step into keys and the wheel, once: what it leaves open changes with each step, so the step is
    /// not taken twice when it goes in again from another desktop.
    fn gesture(&mut self, step: Gesture, held: &Held) {
        self.acts.clear();
        self.meaning
            .step(step, |key| held.contains(Pressed::Key(key)), &mut self.acts);
    }

    /// Puts in the keys and the wheel of the last gesture step, every one even after a refusal, so no key it pressed
    /// stays down for a refused one. On a desktop that is left alone only what lets go goes in, so what the step was to
    /// open is not open.
    fn acts(&mut self) -> Outcome {
        if !self.acts.iter().all(|act| self.takes_act(*act)) {
            self.meaning.other_input();
        }
        let taken = self.acts.iter().filter(|act| self.takes_act(**act));
        taken.fold(Outcome::Nothing, |outcome, act| {
            let put = match *act {
                Act::Down(key) => press(key, false),
                Act::Up(key) => press(key, true),
                Act::Wheel(delta) => Outcome::of_posting(wheel(0, delta)),
            };
            match (outcome, put) {
                (Outcome::Refused, _) | (_, Outcome::Refused) => Outcome::Refused,
                (Outcome::Posted, _) | (_, Outcome::Posted) => Outcome::Posted,
                (Outcome::Nothing, Outcome::Nothing) => Outcome::Nothing,
            }
        })
    }

    fn displays(&mut self) -> &[Rect] {
        if self
            .read
            .is_none_or(|read| read.elapsed() >= DISPLAYS_STALE)
        {
            self.displays = sys::displays();
            self.read = Some(Instant::now());
        }
        &self.displays
    }

    /// Moves the pointer by `(dx, dy)` points from where it is, to the pixel there, as an absolute move: Windows
    /// applies no acceleration to it, so the motion is what the other computer's own acceleration made of it.
    fn motion(&mut self, dx: f64, dy: f64) -> bool {
        let Some(from) = sys::cursor() else {
            return false;
        };
        let scale = sys::scale(from);
        let want = (
            f64::from(from.0) + dx * scale + self.motion.0,
            f64::from(from.1) + dy * scale + self.motion.1,
        );
        let displays = self.displays();
        let on_screen = displays.iter().any(|display| display.contains(want));
        let to = edge::onto(displays, want).unwrap_or(want);
        let to = (to.0.round(), to.1.round());
        // What is less than a pixel waits for the next motion, unless the edge of the screen stopped it.
        self.motion = if on_screen {
            (want.0 - to.0, want.1 - to.1)
        } else {
            (0.0, 0.0)
        };
        self.move_to(to)
    }

    /// Moves the pointer onto a display at `edge`, `along` it: where it comes in from another computer. It sets the
    /// cursor there rather than putting a move in, which a capture here would see as input pushing at that edge.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "a pixel of a display, far inside an i32"
    )]
    fn enter_here(&mut self, edge: Edge, along: f64) -> bool {
        let Some(to) = edge::entry(self.displays(), edge, along) else {
            return false;
        };
        self.motion = (0.0, 0.0);
        sys::set_cursor((to.0.round() as i32, to.1.round() as i32))
    }

    /// Moves the pointer to the pixel `to`, as an absolute move over the desk.
    fn move_to(&mut self, to: (f64, f64)) -> bool {
        let Some(desk) = edge::desk(self.displays()) else {
            return false;
        };
        sys::send(Put::MoveTo {
            x: across(to.0, desk.x, desk.width),
            y: across(to.1, desk.y, desk.height),
        })
    }

    /// Smooth scrolling as a wheel's 120ths, which Windows' programs take below a notch.
    fn scroll(&mut self, dx: f64, dy: f64) -> bool {
        self.scroll = (
            self.scroll.0 + dx * WHEEL_PER_POINT,
            self.scroll.1 + dy * WHEEL_PER_POINT,
        );
        let whole = (self.scroll.0.trunc(), self.scroll.1.trunc());
        self.scroll = (self.scroll.0 - whole.0, self.scroll.1 - whole.1);
        wheel(sixteenths(whole.0), sixteenths(whole.1))
    }
}

impl Backend for Emulate {
    /// Puts `input` in, from the desktop that takes input.
    fn put(&mut self, input: Input, held: &Held) -> Outcome {
        self.follow_when_stale();
        match input {
            Input::Gesture(step) => self.gesture(step, held),
            Input::KeyDown { .. } | Input::KeyUp(_) | Input::ButtonDown(_) | Input::ButtonUp(_) => {
                self.meaning.other_input();
            }
            Input::Motion { .. } | Input::Wheel { .. } | Input::Scroll { .. } => {}
        }
        let presses = match input {
            Input::KeyDown { .. } | Input::ButtonDown(_) => true,
            Input::Gesture(_) => self.acts.iter().any(|act| matches!(act, Act::Down(_))),
            _ => false,
        };
        if presses && self.secure == SecureDesktop::LeftAlone {
            // What presses is kept off the secure desktop by looking first, not by Windows refusing it.
            self.follow_input_desktop();
        }
        self.put_once_more_if_it_moved(|emulate| emulate.put_here(input))
    }

    /// Moves the pointer in, from the desktop that takes input, as [`Backend::put`] does.
    fn enter(&mut self, edge: Edge, along: f64, _: &Held) -> Outcome {
        self.follow_when_stale();
        self.put_once_more_if_it_moved(|emulate| {
            if emulate.takes(ENTRY) {
                Outcome::of_posting(emulate.enter_here(edge, along))
            } else {
                Outcome::Nothing
            }
        })
    }
}

/// A key down or up: by its scan code, which no layout changes, or Pause and Num Lock by their virtual key.
fn press(key: Key, up: bool) -> Outcome {
    let put = match key.usage() {
        0x48 => Put::VirtualKey {
            vk: VK_PAUSE,
            extended: false,
            up,
        },
        0x53 => Put::VirtualKey {
            vk: VK_NUMLOCK,
            extended: true,
            up,
        },
        _ => {
            let Some(code) = key::to_windows(key) else {
                tracing::debug!(?key, "Windows has no scan code here for the key");
                return Outcome::Nothing;
            };
            Put::Key {
                scan: code & 0xFF,
                extended: code >> 8 == 0xE0,
                up,
            }
        }
    };
    Outcome::of_posting(sys::send(put))
}

/// A wheel turned by `(dx, dy)` 120ths: one input for each wheel that turned.
fn wheel(dx: i32, dy: i32) -> bool {
    let vertical = dy == 0
        || sys::send(Put::Wheel {
            delta: dy,
            horizontal: false,
        });
    let horizontal = dx == 0
        || sys::send(Put::Wheel {
            delta: dx,
            horizontal: true,
        });
    vertical && horizontal
}

/// A pixel's place on the scale of 0 to 65535 that spans `size` pixels from `origin`: the least value Windows
/// takes back to that pixel, as it takes a value to `value * size / 65536`, rounded down.
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped to 0 to 65535 first"
)]
fn across(pixel: f64, origin: f64, size: f64) -> i32 {
    if size <= 0.0 {
        return 0;
    }
    ((pixel - origin) * 65536.0 / size)
        .ceil()
        .clamp(0.0, 65535.0) as i32
}

/// Whole 120ths, which the claims' bounds keep far inside an `i32`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the claims' bounds keep it small, and the cast saturates"
)]
fn sixteenths(value: f64) -> i32 {
    value as i32
}

#[cfg(test)]
mod tests {
    use super::{Emulate, across, sys};
    use crate::input::emulator::{Backend, Outcome};
    use crate::input::held::Held;
    use crate::input::secure::SecureDesktop;
    use crate::input::{Gesture, Input, Phase, SystemMotion};

    #[test]
    #[ignore = "opens Task View and closes it again, needs an interactive Windows desktop"]
    fn mission_control_opens_task_view_and_down_closes_it_again() {
        use std::{thread, time::Duration};
        let mut emulate = Emulate::new(SecureDesktop::Served).expect("the emulator starts");
        let held = Held::default();
        let mut swipe = |sign: f64| {
            for (phase, progress) in [
                (Phase::Began, 0.0),
                (Phase::Changed, sign * 0.3),
                (Phase::Ended, sign * 0.3),
            ] {
                let step = Gesture::System {
                    motion: SystemMotion::Vertical,
                    phase,
                    progress,
                    velocity: if phase == Phase::Ended {
                        sign * 4.0
                    } else {
                        0.0
                    },
                };
                let put = emulate.put(Input::Gesture(step), &held);
                let want = if phase == Phase::Ended {
                    Outcome::Posted
                } else {
                    Outcome::Nothing
                };
                assert_eq!(put, want, "{phase:?}");
            }
            thread::sleep(Duration::from_millis(1200));
        };
        let before = sys::foreground();
        swipe(1.0);
        let opened = sys::foreground();
        swipe(-1.0);
        assert_ne!(opened, before, "Task View comes in front");
        assert_eq!(sys::foreground(), before, "and goes again");
    }

    #[test]
    fn each_pixel_has_a_place_that_comes_back_to_it() {
        for size in [1024.0, 1920.0, 2560.0, 3840.0 + 1920.0, 7680.0] {
            for pixel in [0.0, 1.0, 17.0, size / 2.0, size - 1.0] {
                let value = f64::from(across(pixel, 0.0, size));
                assert_eq!((value * size / 65536.0).floor(), pixel, "{pixel} of {size}");
            }
        }
        assert_eq!(
            across(-1920.0, -1920.0, 3840.0),
            0,
            "from a display left of the main one"
        );
        assert_eq!(across(5000.0, 0.0, 1920.0), 65535, "off the desk");
    }
}
