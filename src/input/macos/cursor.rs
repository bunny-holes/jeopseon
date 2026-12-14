//! The cursor while captured: held where it crossed and hidden, put back whenever a motion finds it moved, and given
//! back as it was however the capture ends.

use std::time::Instant;

use core_graphics::display::CGDisplay;
use core_graphics::geometry::CGPoint;

use super::hold::{Found, Hold, Lost, Tally};
use super::sys;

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
    /// Lets this process hide the cursor while another program is in front (`true`), through the window server's
    /// private property, or no longer (`false`).
    fn hide_from_behind(&mut self, on: bool) -> bool;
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

    fn hide_from_behind(&mut self, on: bool) -> bool {
        sys::sets_cursor_in_background(on)
    }
}

/// The cursor a capture holds. It gives back what it took, once: the cursor where it crossed, the mouse joined to it
/// again, and one show for the hide the system took, none for one it refused, so the count of hides comes back to
/// where it was. Dropping it gives it back too, as on a panic that unwinds the capture's thread, and clears the private
/// property if it set it.
pub(crate) struct Cursor<P: Pointer> {
    pointer: P,
    held: Option<Held>,
    /// The app allows hiding through the private property.
    private: bool,
    /// The property is set on this process's connection.
    set: bool,
}

/// What a hold took.
struct Held {
    hold: Hold,
    hidden: bool,
}

impl<P: Pointer> Cursor<P> {
    pub(crate) fn new(pointer: P) -> Cursor<P> {
        Cursor {
            pointer,
            held: None,
            private: false,
            set: false,
        }
    }

    /// With `true`, each hold from now on first sets the window server's private property that lets this process hide
    /// the cursor while another program is in front. With `false`, the property is cleared, once the cursor is shown
    /// again if it is held.
    pub(crate) fn allow_private_hiding(&mut self, on: bool) {
        self.private = on;
        if !on && self.held.is_none() {
            self.clear();
        }
    }

    fn clear(&mut self) {
        if std::mem::take(&mut self.set) && !self.pointer.hide_from_behind(false) {
            tracing::debug!("the private property for hiding the cursor could not be cleared");
        }
    }

    /// Holds the cursor at `at`, where it crossed: the mouse moves it no more, where the system parts them for this
    /// process, and it is hidden as far as the system lets this process. Once: a second hold before the cursor is
    /// given back does nothing.
    pub(crate) fn hold(&mut self, at: (f64, f64)) {
        if self.held.is_some() {
            return;
        }
        if self.private && !self.set {
            self.set = self.pointer.hide_from_behind(true);
            if !self.set {
                tracing::info!(
                    "the window server's private property for hiding the cursor from behind could not be set; \
                     the cursor may stay in sight"
                );
            }
        }
        if !self.pointer.associate(false) {
            tracing::warn!("the pointer could not be parted from the mouse");
        }
        let hidden = self.pointer.hide();
        if !hidden {
            tracing::debug!("the cursor could not be hidden");
        }
        self.held = Some(Held {
            hold: Hold::new(at),
            hidden,
        });
    }

    /// Keeps the hold on a motion of this computer's own mouse by `delta`, which found the cursor at `at`. Where the
    /// system parts mouse and cursor, each motion finds it where it is held. It may not part them for a process it
    /// does not count as in front, though it says it did, or may join them again without being asked: then the
    /// motion moved the cursor, which is parted from the mouse again and put back, motion after motion, for as long
    /// as the capture lasts. Returns how it ran away once the cursor has run away though put back, on every motion
    /// for a while (see [`Hold::see`]): the system will not hold it, and the capture is to end rather than move both
    /// cursors.
    pub(crate) fn keep(
        &mut self,
        at: (f64, f64),
        delta: (f64, f64),
        now: Instant,
    ) -> Result<(), Lost> {
        let Some(held) = self.held.as_mut() else {
            return Ok(());
        };
        match held.hold.see(at, delta, now) {
            Found::Held => return Ok(()),
            Found::Moved => {}
            Found::Away => {
                tracing::debug!("the cursor is farther than the mouse moved it; putting it back");
            }
            Found::Lost(lost) => return Err(lost),
        }
        // Parted again in case the system joined them; it costs one call where it never parts them.
        if !self.pointer.associate(false) {
            held.hold.refused();
        }
        if !self.pointer.warp(held.hold.at()) {
            held.hold.refused();
            tracing::debug!("the cursor could not be put back");
        }
        Ok(())
    }

    /// Gives the cursor back, if held: puts it where it crossed, joins the mouse to it, and shows it if the hide was
    /// taken. Warping first, then joining, spares the quarter second the system holds the mouse after a warp. Returns
    /// what the hold's motions found, `None` when nothing was held.
    pub(crate) fn give_back(&mut self) -> Option<Tally> {
        let held = self.held.take()?;
        let at = held.hold.at();
        if !self.pointer.warp(at) {
            tracing::debug!("the cursor could not be put back");
        }
        // Joining is not counted: join again even when parting was refused, so the mouse moves the cursor.
        if !self.pointer.associate(true) {
            tracing::warn!("the pointer could not be joined to the mouse again");
        }
        if held.hidden && !self.pointer.show() {
            tracing::debug!("the cursor could not be shown");
        }
        if !self.private {
            self.clear();
        }
        Some(held.hold.tally())
    }
}

impl<P: Pointer> Drop for Cursor<P> {
    fn drop(&mut self) {
        self.give_back();
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{self, AssertUnwindSafe};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::{Duration, Instant};

    use super::{Cursor, Lost, Pointer};

    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Call {
        Associate(bool),
        Hide,
        Show,
        Warp((f64, f64)),
        Behind(bool),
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

        fn hide_from_behind(&mut self, on: bool) -> bool {
            self.call(Call::Behind(on))
        }
    }

    const AT: (f64, f64) = (1439.0, 400.0);

    /// A motion of no account to the hold's timing.
    const STILL: (f64, f64) = (0.0, 0.0);

    #[test]
    fn a_cursor_that_moves_with_the_mouse_is_parted_and_put_back() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        let now = Instant::now();
        assert!(
            cursor.keep((5.0, 5.0), STILL, now).is_ok(),
            "not held: nothing to keep"
        );
        assert_eq!(fake.calls(), []);
        cursor.hold(AT);
        assert!(cursor.keep(AT, (-3.0, 0.0), now).is_ok());
        assert!(
            cursor
                .keep((AT.0 - 1.5, AT.1 + 2.0), (-1.5, 2.0), now)
                .is_ok(),
            "within the slop"
        );
        assert_eq!(fake.calls().len(), 2, "nothing more while it holds");
        assert!(cursor.keep((AT.0 - 40.0, AT.1), (-40.0, 0.0), now).is_ok());
        assert_eq!(
            fake.calls()[2..],
            [Call::Associate(false), Call::Warp(AT)],
            "parted again and put back where it crossed"
        );
        assert_eq!(fake.hidden(), 1, "no hide again: the count stays one");
        let tally = cursor.give_back().expect("held");
        assert_eq!((tally.motions, tally.put_back, tally.refused), (3, 1, 0));
        assert_eq!(fake.hidden(), 0);
        assert_eq!(
            fake.calls()[4..],
            [Call::Warp(AT), Call::Associate(true), Call::Show]
        );
    }

    #[test]
    fn holding_again_goes_on_when_the_system_refuses_it() {
        let fake = Fake::refusing(&[Call::Associate(false), Call::Warp(AT)]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        assert!(
            cursor
                .keep((AT.0 - 9.0, AT.1), (-9.0, 0.0), Instant::now())
                .is_ok()
        );
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Associate(false),
                Call::Warp(AT),
            ]
        );
        assert_eq!(cursor.give_back().map(|tally| tally.refused), Some(2));
    }

    /// A system that keeps a cursor: a motion of the mouse moves it while they are joined, a warp puts it where it is
    /// told. It says yes to every call, as the system does, but it may part them or take warps, or not.
    #[derive(Clone)]
    struct Model(Arc<Mutex<Screen>>);

    struct Screen {
        cursor: (f64, f64),
        joined: bool,
        parts: bool,
        warps: bool,
        warped: u32,
    }

    impl Model {
        fn new(parts: bool, warps: bool) -> Model {
            Model(Arc::new(Mutex::new(Screen {
                cursor: AT,
                joined: true,
                parts,
                warps,
                warped: 0,
            })))
        }

        fn screen(&self) -> MutexGuard<'_, Screen> {
            self.0.lock().unwrap_or_else(PoisonError::into_inner)
        }

        /// The mouse moves by `delta`, on a display 1440 points wide: where the motion finds the cursor.
        fn motion(&self, delta: (f64, f64)) -> (f64, f64) {
            let mut screen = self.screen();
            if screen.joined {
                screen.cursor = (
                    (screen.cursor.0 + delta.0).clamp(0.0, AT.0),
                    (screen.cursor.1 + delta.1).clamp(0.0, 899.0),
                );
            }
            screen.cursor
        }
    }

    impl Pointer for Model {
        fn associate(&mut self, joined: bool) -> bool {
            let mut screen = self.screen();
            if joined || screen.parts {
                screen.joined = joined;
            }
            true
        }

        fn hide(&mut self) -> bool {
            true
        }

        fn show(&mut self) -> bool {
            true
        }

        fn warp(&mut self, to: (f64, f64)) -> bool {
            let mut screen = self.screen();
            if screen.warps {
                screen.cursor = to;
                screen.warped += 1;
            }
            true
        }

        fn hide_from_behind(&mut self, _: bool) -> bool {
            true
        }
    }

    /// Ten seconds of strokes, left, right, up and down, slow and fast, a motion every 8 ms, while the hold lasts:
    /// returns how it ran away, if it did, and after how many motions.
    fn strokes(model: &Model, cursor: &mut Cursor<Model>) -> Option<(Lost, u32)> {
        let mut now = Instant::now();
        for step in 0..1250_u32 {
            let speed = f64::from(step % 40) + 3.0;
            let delta = match (step / 40) % 4 {
                0 => (-speed, 1.0),
                1 => (speed, -2.0),
                2 => (0.5, -speed),
                _ => (-1.0, speed),
            };
            now += Duration::from_millis(8);
            let found = model.motion(delta);
            if let Err(lost) = cursor.keep(found, delta, now) {
                return Some((lost, step + 1));
            }
        }
        None
    }

    #[test]
    fn a_cursor_the_system_parts_from_the_mouse_stays_with_no_warp() {
        let model = Model::new(true, true);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        assert!(strokes(&model, &mut cursor).is_none());
        assert_eq!(model.screen().warped, 0);
        let tally = cursor.give_back().expect("held");
        assert_eq!((tally.motions, tally.put_back), (1250, 0));
    }

    /// The report: the system does not part them for this process, and the capture ended within a second. Each motion
    /// moves the cursor, and each is put back: held for as long as the capture lasts.
    #[test]
    fn a_cursor_the_system_will_not_part_is_put_back_for_as_long_as_the_capture_lasts() {
        let model = Model::new(false, true);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        assert!(strokes(&model, &mut cursor).is_none());
        assert_eq!(model.screen().cursor, AT, "back where it crossed");
        let tally = cursor.give_back().expect("held");
        assert_eq!(tally.motions, 1250);
        assert!(tally.put_back > 1000, "{tally:?}");
        assert_eq!(
            tally.put_back,
            model.screen().warped - 1,
            "and once as it is given back"
        );
        assert!(
            tally.farthest < 45.0,
            "never farther than one motion: {tally:?}"
        );
    }

    /// Neither parted nor put back: the cursor runs with the mouse here too. The capture ends, a third of a second in.
    #[test]
    fn a_cursor_that_runs_away_though_put_back_ends_the_capture() {
        let model = Model::new(false, false);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        let (lost, after) = strokes(&model, &mut cursor).expect("given up");
        assert!(lost.motions >= 8, "{lost:?}");
        assert!(lost.over >= Duration::from_millis(300), "{lost:?}");
        assert!(after < 60, "after {after} motions");
        assert!(lost.away > 100.0, "{lost:?}");
    }

    #[test]
    fn a_hold_given_up_is_given_back_whole() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        let start = Instant::now();
        let far = (AT.0 - 700.0, AT.1);
        let lost = (1..=40_u32)
            .map(|step| {
                cursor.keep(
                    far,
                    (-5.0, 0.0),
                    start + Duration::from_millis(u64::from(step) * 10),
                )
            })
            .find_map(Result::err)
            .expect("given up");
        assert_eq!(
            lost.motions, 31,
            "300 ms at a motion every 10 ms, from the first"
        );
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

    #[test]
    fn the_private_property_is_set_only_when_the_app_allows_it() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        cursor.give_back();
        drop(cursor);
        assert!(
            !fake
                .calls()
                .iter()
                .any(|call| matches!(call, Call::Behind(_))),
            "off by default: {:?}",
            fake.calls()
        );
    }

    #[test]
    fn the_private_property_is_set_before_the_hide_and_cleared_after_the_show() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.allow_private_hiding(true);
        assert_eq!(fake.calls(), [], "nothing until a hold");
        cursor.hold(AT);
        cursor.give_back();
        cursor.hold(AT);
        assert_eq!(
            fake.calls(),
            [
                Call::Behind(true),
                Call::Associate(false),
                Call::Hide,
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
                Call::Associate(false),
                Call::Hide,
            ],
            "set once, and kept while allowed"
        );
        cursor.allow_private_hiding(false);
        assert_eq!(fake.calls().len(), 8, "held: kept until the show");
        cursor.give_back();
        assert_eq!(
            fake.calls()[8..],
            [
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
                Call::Behind(false),
            ]
        );
        assert_eq!(fake.hidden(), 0);
        drop(cursor);
        assert_eq!(fake.calls().len(), 12, "nothing left to clear");
    }

    #[test]
    fn dropping_the_cursor_clears_the_private_property() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.allow_private_hiding(true);
        cursor.hold(AT);
        drop(cursor);
        assert_eq!(
            fake.calls()[3..],
            [
                Call::Warp(AT),
                Call::Associate(true),
                Call::Show,
                Call::Behind(false),
            ]
        );
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.allow_private_hiding(true);
        cursor.hold(AT);
        cursor.give_back();
        cursor.allow_private_hiding(false);
        assert_eq!(
            fake.calls().last(),
            Some(&Call::Behind(false)),
            "not held: cleared at once"
        );
    }

    #[test]
    fn a_refused_private_property_does_not_stop_the_hold_and_is_asked_again() {
        let fake = Fake::refusing(&[Call::Behind(true)]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.allow_private_hiding(true);
        cursor.hold(AT);
        cursor.give_back();
        cursor.hold(AT);
        drop(cursor);
        let calls = fake.calls();
        assert_eq!(
            calls[..3],
            [Call::Behind(true), Call::Associate(false), Call::Hide]
        );
        assert_eq!(
            calls
                .iter()
                .filter(|call| **call == Call::Behind(true))
                .count(),
            2,
            "asked again at the next hold"
        );
        assert!(
            !calls.contains(&Call::Behind(false)),
            "never set: nothing to clear"
        );
        assert_eq!(fake.hidden(), 0);
    }
}
