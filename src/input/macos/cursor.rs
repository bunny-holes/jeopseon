//! The cursor while captured: held where it crossed and hidden, and given back as it was however the capture ends.

use core_graphics::display::CGDisplay;
use core_graphics::geometry::CGPoint;

/// How far, in points, the cursor may be from where it is held before it is taken to move with the mouse again.
const SLOP: f64 = 2.0;

/// How many motions in a row may find the cursor moving with the mouse, each parting them again, before the hold is
/// given up.
const LOOSE_MOST: u32 = 8;

/// What the system does with the cursor. Each says whether the system took the call; none says what is on screen.
pub(crate) trait Pointer {
    /// Joins the mouse to the cursor (`true`), or parts them (`false`), so the mouse moves no cursor.
    fn associate(&mut self, joined: bool) -> bool;
    /// Hides the cursor: one more on the system's count of hides.
    fn hide(&mut self) -> bool;
    /// Shows the cursor: one less on the count, shown when it is none.
    fn show(&mut self) -> bool;
    /// Puts the cursor at `to`, in global points.
    fn warp(&mut self, to: (f64, f64)) -> bool;
}

/// The system's cursor, through Core Graphics.
pub(crate) struct System;

impl Pointer for System {
    fn associate(&mut self, joined: bool) -> bool {
        CGDisplay::associate_mouse_and_mouse_cursor_position(joined).is_ok()
    }

    fn hide(&mut self) -> bool {
        CGDisplay::main().hide_cursor().is_ok()
    }

    fn show(&mut self) -> bool {
        CGDisplay::main().show_cursor().is_ok()
    }

    fn warp(&mut self, to: (f64, f64)) -> bool {
        CGDisplay::warp_mouse_cursor_position(CGPoint::new(to.0, to.1)).is_ok()
    }
}

/// The cursor a capture holds. It gives back what it took, once: the cursor where it crossed, the mouse joined to it
/// again, and one show for the hide the system took, none for one it refused, so the count of hides comes back to
/// where it was. Dropping it gives it back too, as on a panic that unwinds the capture's thread.
pub(crate) struct Cursor<P: Pointer> {
    pointer: P,
    held: Option<Held>,
}

/// What a hold took.
struct Held {
    at: (f64, f64),
    hidden: bool,
    /// Motions in a row that found the cursor away from `at`.
    loose: u32,
}

impl<P: Pointer> Cursor<P> {
    pub(crate) fn new(pointer: P) -> Cursor<P> {
        Cursor {
            pointer,
            held: None,
        }
    }

    /// Holds the cursor at `at`, where it crossed: the mouse moves it no more, and it is hidden as far as the system
    /// lets this process. Once: a second hold before the cursor is given back does nothing.
    pub(crate) fn hold(&mut self, at: (f64, f64)) {
        if self.held.is_some() {
            return;
        }
        if !self.pointer.associate(false) {
            tracing::warn!("the pointer could not be held");
        }
        let hidden = self.pointer.hide();
        if !hidden {
            tracing::debug!("the cursor could not be hidden");
        }
        self.held = Some(Held {
            at,
            hidden,
            loose: 0,
        });
    }

    /// Checks the hold on a motion of this computer's own mouse that found the cursor at `at`. Parted, the mouse moves
    /// no cursor, and each motion finds it where it is held. The system may join them again without being asked, or
    /// may not part them for a process it does not count as in front though it says it did: then the cursor moves here
    /// as the input goes to the other computer. A cursor found away is parted from the mouse again and put back.
    /// Returns false once that has failed [`LOOSE_MOST`] motions in a row: the system will not hold it, and the
    /// capture is to end rather than move both cursors.
    pub(crate) fn keep(&mut self, at: (f64, f64)) -> bool {
        let Some(held) = self.held.as_mut() else {
            return true;
        };
        if (at.0 - held.at.0).abs() <= SLOP && (at.1 - held.at.1).abs() <= SLOP {
            held.loose = 0;
            return true;
        }
        held.loose += 1;
        if held.loose > LOOSE_MOST {
            tracing::warn!(
                "the cursor moves with the mouse though it was held again and again; giving it up"
            );
            return false;
        }
        tracing::debug!(
            loose = held.loose,
            "the cursor moved with the mouse; holding it again"
        );
        if !self.pointer.associate(false) {
            tracing::warn!("the pointer could not be held");
        }
        if !self.pointer.warp(held.at) {
            tracing::debug!("the cursor could not be put back");
        }
        true
    }

    /// Gives the cursor back, if held: puts it where it crossed, joins the mouse to it, and shows it if the hide was
    /// taken. Warping first, then joining, spares the quarter second the system holds the mouse after a warp.
    pub(crate) fn give_back(&mut self) {
        let Some(held) = self.held.take() else {
            return;
        };
        if !self.pointer.warp(held.at) {
            tracing::debug!("the cursor could not be put back");
        }
        // Joining is not counted: join again even when parting was refused, so the mouse moves the cursor.
        if !self.pointer.associate(true) {
            tracing::warn!("the pointer could not be let go");
        }
        if held.hidden && !self.pointer.show() {
            tracing::debug!("the cursor could not be shown");
        }
    }
}

impl<P: Pointer> Drop for Cursor<P> {
    fn drop(&mut self) {
        self.give_back();
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{self, AssertUnwindSafe};
    use std::sync::{Arc, Mutex, PoisonError};

    use super::{Cursor, LOOSE_MOST, Pointer};

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Call {
        Associate(bool),
        Hide,
        Show,
        Warp((f64, f64)),
    }

    /// A system that writes down each call, and refuses the ones it is told to.
    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        refuse: Vec<Call>,
    }

    impl Fake {
        fn refusing(refuse: &[Call]) -> Fake {
            Fake {
                refuse: refuse.to_vec(),
                ..Fake::default()
            }
        }

        fn calls(&self) -> Vec<Call> {
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        /// The system's count of hides, from the calls it took.
        fn hidden(&self) -> i32 {
            let refused = |call| self.refuse.contains(&call);
            self.calls()
                .into_iter()
                .map(|call| match call {
                    Call::Hide if !refused(Call::Hide) => 1,
                    Call::Show if !refused(Call::Show) => -1,
                    _ => 0,
                })
                .sum()
        }

        fn call(&mut self, call: Call) -> bool {
            self.calls
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(call);
            !self.refuse.contains(&call)
        }
    }

    impl Pointer for Fake {
        fn associate(&mut self, joined: bool) -> bool {
            self.call(Call::Associate(joined))
        }

        fn hide(&mut self) -> bool {
            self.call(Call::Hide)
        }

        fn show(&mut self) -> bool {
            self.call(Call::Show)
        }

        fn warp(&mut self, to: (f64, f64)) -> bool {
            self.call(Call::Warp(to))
        }
    }

    const AT: (f64, f64) = (1439.0, 400.0);

    #[test]
    fn a_cursor_that_moves_with_the_mouse_is_parted_and_put_back() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        assert!(cursor.keep((5.0, 5.0)), "not held: nothing to keep");
        assert_eq!(fake.calls(), []);
        cursor.hold(AT);
        assert!(cursor.keep(AT));
        assert!(cursor.keep((AT.0 - 1.5, AT.1 + 2.0)), "within the slop");
        assert_eq!(fake.calls().len(), 2, "nothing more while it holds");
        assert!(cursor.keep((AT.0 - 40.0, AT.1)));
        assert_eq!(
            fake.calls()[2..],
            [Call::Associate(false), Call::Warp(AT)],
            "parted again and put back where it crossed"
        );
        assert_eq!(fake.hidden(), 1, "no hide again: the count stays one");
        cursor.give_back();
        assert_eq!(fake.hidden(), 0);
        assert_eq!(fake.calls().last(), Some(&Call::Show));
        assert_eq!(
            fake.calls()[4..],
            [Call::Warp(AT), Call::Associate(true), Call::Show]
        );
    }

    #[test]
    fn a_cursor_the_system_will_not_hold_gives_the_capture_up() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        let away = (AT.0 - 40.0, AT.1);
        for _ in 0..LOOSE_MOST {
            assert!(cursor.keep(away));
        }
        assert!(cursor.keep(AT), "held again: the count starts over");
        for _ in 0..LOOSE_MOST {
            assert!(cursor.keep(away));
        }
        assert!(!cursor.keep(away), "one more in a row: given up");
        let tries = fake.calls().len();
        cursor.give_back();
        assert_eq!(
            fake.calls()[tries..],
            [Call::Warp(AT), Call::Associate(true), Call::Show],
            "and given back whole"
        );
        assert_eq!(fake.hidden(), 0);
    }

    #[test]
    fn holding_again_goes_on_when_the_system_refuses_it() {
        let fake = Fake::refusing(&[Call::Associate(false), Call::Warp(AT)]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        assert!(cursor.keep((0.0, 0.0)));
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Associate(false),
                Call::Warp(AT),
            ]
        );
    }

    #[test]
    fn a_hold_is_given_back_once_with_one_show_for_its_hide() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        assert_eq!(fake.hidden(), 1);
        cursor.hold(AT);
        assert_eq!(fake.hidden(), 1, "held once");
        cursor.give_back();
        cursor.give_back();
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
            ]
        );
        assert_eq!(fake.hidden(), 0);
        drop(cursor);
        assert_eq!(fake.calls().len(), 5, "nothing more to give back");
    }

    #[test]
    fn nothing_held_nothing_given_back() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.give_back();
        drop(cursor);
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn a_refused_hide_gets_no_show() {
        let fake = Fake::refusing(&[Call::Hide]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        cursor.give_back();
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Warp(AT),
                Call::Associate(true),
            ]
        );
        assert_eq!(fake.hidden(), 0, "a show would take one hide too many");
    }

    #[test]
    fn what_the_system_refuses_on_the_way_back_does_not_stop_the_rest() {
        let fake = Fake::refusing(&[
            Call::Associate(false),
            Call::Warp(AT),
            Call::Associate(true),
            Call::Show,
        ]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        cursor.give_back();
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
            ],
            "joined again though parting was refused, and shown though the warp was refused"
        );
    }

    #[test]
    fn a_hold_after_a_give_back_is_a_new_one() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        cursor.give_back();
        cursor.hold((0.0, 10.0));
        assert_eq!(fake.hidden(), 1);
        cursor.give_back();
        assert_eq!(fake.hidden(), 0);
        assert_eq!(
            fake.calls()[7],
            Call::Warp((0.0, 10.0)),
            "back where it crossed this time"
        );
    }

    #[test]
    fn dropped_while_held_or_on_a_panic_it_is_given_back() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        drop(cursor);
        assert_eq!(fake.hidden(), 0);
        assert_eq!(fake.calls().last(), Some(&Call::Show));

        let fake = Fake::default();
        let held = fake.clone();
        let panicked = panic::catch_unwind(AssertUnwindSafe(move || {
            let mut cursor = Cursor::new(held);
            cursor.hold(AT);
            panic!("the capture's thread panics while captured");
        }));
        assert!(panicked.is_err());
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
            ]
        );
        assert_eq!(fake.hidden(), 0);
    }
}
