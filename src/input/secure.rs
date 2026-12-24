//! The secure desktop of Windows, where it shows the lock screen, the sign-in screen, Ctrl+Alt+Del and, unless told not to
//! dim the desktop for them, elevation prompts; and what an emulator that is to stay out of it still puts in there.

#[cfg(any(windows, test))]
use super::{Input, Phase};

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
    pub(crate) fn takes(self, input: Input) -> bool {
        self == SecureDesktop::Served || lets_go(input)
    }
}

#[cfg(any(windows, test))]
fn lets_go(input: Input) -> bool {
    match input {
        Input::KeyUp(_) | Input::ButtonUp(_) => true,
        Input::Gesture(step) => step.phase() == Some(Phase::Cancelled),
        Input::KeyDown { .. }
        | Input::ButtonDown(_)
        | Input::Motion { .. }
        | Input::Wheel { .. }
        | Input::Scroll { .. } => false,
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
    use crate::input::{Button, Gesture, Input, Key, Phase, SystemMotion};

    #[test]
    fn left_alone_the_secure_desktop_takes_only_what_lets_go() {
        let key = Key::from_usage(0x28).expect("Enter");
        let swipe = |phase| {
            Input::Gesture(Gesture::System {
                motion: SystemMotion::Vertical,
                phase,
                progress: 0.0,
                velocity: 0.0,
            })
        };
        let does_something = [
            Input::KeyDown { key, repeat: false },
            Input::ButtonDown(Button::Left),
            Input::Motion { dx: 1.0, dy: 0.0 },
            Input::Scroll { dx: 0.0, dy: 1.0 },
            Input::Wheel { dx: 0, dy: 120 },
            swipe(Phase::Began),
            swipe(Phase::Ended),
        ];
        let lets_go = [
            Input::KeyUp(key),
            Input::ButtonUp(Button::Left),
            swipe(Phase::Cancelled),
        ];
        for input in does_something {
            assert!(!SecureDesktop::LeftAlone.takes(input), "{input:?}");
            assert!(SecureDesktop::Served.takes(input), "{input:?}");
        }
        for input in lets_go {
            assert!(SecureDesktop::LeftAlone.takes(input), "{input:?}");
        }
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
