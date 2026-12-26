//! The secure desktop of Windows, where it shows the lock screen, the sign-in screen, Ctrl+Alt+Del and, unless told not to
//! dim the desktop for them, elevation prompts; and what an emulator that is to stay out of it still puts in there.

#[cfg(any(windows, test))]
use super::Input;
#[cfg(any(windows, test))]
use super::meaning::Act;

/// Whether an emulator puts input in on the secure desktop, when its process may open it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SecureDesktop {
    Served,
    LeftAlone,
}

#[cfg(any(windows, test))]
impl SecureDesktop {
    /// Whether `input` is put in while the secure desktop takes input. What lets go always is: it ends what began before
    /// that desktop came and does nothing by itself, and left out it would leave a key down for whoever is here next.
    ///
    /// A gesture goes in as keys and the wheel, and each of these is asked about by itself
    /// ([`takes_act`](SecureDesktop::takes_act)): the step that ends a pinch lets go of the Ctrl it held.
    pub(crate) fn takes(self, input: Input) -> bool {
        self == SecureDesktop::Served || lets_go(input) || matches!(input, Input::Gesture(_))
    }

    /// Whether this part of a gesture is put in while the secure desktop takes input, as `takes` says of any input.
    pub(crate) fn takes_act(self, act: Act) -> bool {
        self == SecureDesktop::Served || matches!(act, Act::Up(_))
    }
}

#[cfg(any(windows, test))]
fn lets_go(input: Input) -> bool {
    match input {
        Input::KeyUp(_) | Input::ButtonUp(_) => true,
        Input::KeyDown { .. }
        | Input::ButtonDown(_)
        | Input::Motion { .. }
        | Input::Wheel { .. }
        | Input::Scroll { .. }
        | Input::Gesture(_) => false,
    }
}

/// Whether the desktop of this name is the secure one: Winlogon's. One whose name cannot be read counts as that.
#[cfg(any(windows, test))]
pub(crate) fn is_secure(name: Option<&str>) -> bool {
    name.is_none_or(|name| name.eq_ignore_ascii_case("Winlogon"))
}

#[cfg(test)]
mod tests {
    use super::{SecureDesktop, is_secure};
    use crate::input::meaning::{Act, Meaning};
    use crate::input::{Button, Gesture, Input, Key, Phase, SystemMotion};

    #[test]
    fn left_alone_the_secure_desktop_takes_only_what_lets_go() {
        let key = Key::from_usage(0x28).expect("Enter");
        let does_something = [
            Input::KeyDown { key, repeat: false },
            Input::ButtonDown(Button::Left),
            Input::Motion { dx: 1.0, dy: 0.0 },
            Input::Scroll { dx: 0.0, dy: 1.0 },
            Input::Wheel { dx: 0, dy: 120 },
        ];
        let lets_go = [Input::KeyUp(key), Input::ButtonUp(Button::Left)];
        for input in does_something {
            assert!(!SecureDesktop::LeftAlone.takes(input), "{input:?}");
            assert!(SecureDesktop::Served.takes(input), "{input:?}");
        }
        for input in lets_go {
            assert!(SecureDesktop::LeftAlone.takes(input), "{input:?}");
        }
    }

    /// What of these steps goes in on a secure desktop that is left alone.
    fn left_of(steps: &[Gesture]) -> Vec<Act> {
        let (mut meaning, mut acts) = (Meaning::default(), Vec::new());
        for &step in steps {
            assert!(SecureDesktop::LeftAlone.takes(Input::Gesture(step)));
            meaning.step(step, |_| false, &mut acts);
        }
        assert!(acts.iter().all(|act| SecureDesktop::Served.takes_act(*act)));
        acts.retain(|act| SecureDesktop::LeftAlone.takes_act(*act));
        acts
    }

    #[test]
    fn a_pinch_that_ends_on_the_secure_desktop_lets_go_of_ctrl_there() {
        let pinch = |phase, delta| Gesture::Magnify { phase, delta };

        assert_eq!(
            left_of(&[
                pinch(Phase::Began, 0.0),
                pinch(Phase::Changed, 0.5),
                pinch(Phase::Ended, 0.2)
            ]),
            [Act::Up(Key::LEFT_CONTROL)],
            "and neither presses it nor turns the wheel"
        );
    }

    #[test]
    fn no_shortcut_of_a_swipe_is_pressed_on_the_secure_desktop() {
        let swipe = |phase, progress| Gesture::System {
            motion: SystemMotion::Vertical,
            phase,
            progress,
            velocity: 0.0,
        };

        let left = left_of(&[swipe(Phase::Began, 0.0), swipe(Phase::Ended, 1.0)]);

        assert!(left.iter().all(|act| matches!(act, Act::Up(_))), "{left:?}");
    }

    #[test]
    fn the_secure_desktop_is_winlogons_or_one_nobody_can_name() {
        assert!(is_secure(Some("Winlogon")));
        assert!(is_secure(Some("winlogon")));
        assert!(is_secure(None));
        assert!(!is_secure(Some("Default")));
        assert!(!is_secure(Some("Screen-saver")));
    }
}
