//! What is held down, in the order it went down.

use super::{Button, Input, Key};

/// A key or a button, which goes down and comes up.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Pressed {
    Key(Key),
    Button(Button),
}

impl Pressed {
    /// What `input` presses or lifts, and whether it goes down; `None` for motion, scrolling and gestures.
    pub(crate) fn of(input: Input) -> Option<(Pressed, bool)> {
        match input {
            Input::KeyDown { key, .. } => Some((Pressed::Key(key), true)),
            Input::KeyUp(key) => Some((Pressed::Key(key), false)),
            Input::ButtonDown(button) => Some((Pressed::Button(button), true)),
            Input::ButtonUp(button) => Some((Pressed::Button(button), false)),
            Input::Motion { .. }
            | Input::Wheel { .. }
            | Input::Scroll { .. }
            | Input::Gesture(_) => None,
        }
    }

    /// The input that lets go of it.
    pub(crate) fn up(self) -> Input {
        match self {
            Pressed::Key(key) => Input::KeyUp(key),
            Pressed::Button(button) => Input::ButtonUp(button),
        }
    }
}

/// Keys and buttons held down, each once, in the order they went down. A keyboard has a few hundred keys at most, so
/// it stays small.
#[derive(Default, Debug)]
pub(crate) struct Held(Vec<Pressed>);

impl Held {
    pub(crate) fn contains(&self, pressed: Pressed) -> bool {
        self.0.contains(&pressed)
    }

    /// Holds `pressed`; false when it is held already.
    pub(crate) fn press(&mut self, pressed: Pressed) -> bool {
        let new = !self.contains(pressed);
        if new {
            self.0.push(pressed);
        }
        new
    }

    /// Lets go of `pressed`; false when it was not held.
    pub(crate) fn lift(&mut self, pressed: Pressed) -> bool {
        let held = self.0.iter().position(|each| *each == pressed);
        if let Some(at) = held {
            self.0.remove(at);
        }
        held.is_some()
    }

    /// Lets go of what went down last, and returns it.
    pub(crate) fn pop(&mut self) -> Option<Pressed> {
        self.0.pop()
    }

    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// The keys held, in the order they went down.
    #[cfg_attr(
        not(any(target_os = "macos", test)),
        expect(
            dead_code,
            reason = "only the Mac sets the modifiers on each event, and the tests look"
        )
    )]
    pub(crate) fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.0.iter().filter_map(|pressed| match pressed {
            Pressed::Key(key) => Some(*key),
            Pressed::Button(_) => None,
        })
    }

    /// The buttons held, in the order they went down.
    #[cfg_attr(
        not(any(target_os = "macos", windows, test)),
        expect(dead_code, reason = "only a capture or the Mac's emulator asks")
    )]
    pub(crate) fn buttons(&self) -> impl Iterator<Item = Button> + '_ {
        self.0.iter().filter_map(|pressed| match pressed {
            Pressed::Button(button) => Some(*button),
            Pressed::Key(_) => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Held, Pressed};
    use crate::input::{Button, Key};

    fn key(usage: u16) -> Pressed {
        Pressed::Key(Key::from_usage(usage).expect("a usage the keyboard page has"))
    }

    #[test]
    fn each_is_held_once_and_let_go_in_reverse() {
        let mut held = Held::default();
        assert!(held.press(key(0xE1)));
        assert!(held.press(Pressed::Button(Button::Left)));
        assert!(held.press(key(0x04)));
        assert!(!held.press(key(0x04)), "held already");
        assert!(held.lift(Pressed::Button(Button::Left)));
        assert!(!held.lift(Pressed::Button(Button::Left)), "not held");
        assert_eq!(held.pop(), Some(key(0x04)));
        assert_eq!(held.pop(), Some(key(0xE1)));
        assert_eq!(held.pop(), None);
    }
}
