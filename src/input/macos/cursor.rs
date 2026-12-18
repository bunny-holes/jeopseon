//! The cursor while captured: held where it crossed and hidden, put back whenever a motion finds it moved, and given
//! back as it was however the capture ends.

use core_graphics::display::CGDisplay;
use core_graphics::geometry::CGPoint;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};

use super::hold::{Found, Hold, Tally};
use super::sys;

/// What the system does with the cursor. Each says whether the system took the call; none says what is on screen.
pub(crate) trait Pointer {
    /// Joins the mouse to the cursor (`true`), or parts them (`false`), so the mouse moves no cursor.
    fn associate(&mut self, joined: bool) -> bool;
    /// Hides the cursor: one more on the system's count of hides.
    fn hide(&mut self) -> bool;
    /// Shows the cursor: one less on the count, shown when it is none.
    fn show(&mut self) -> bool;
    /// Where the cursor is now, not where the last event found it before a correction.
    fn position(&self) -> Option<(f64, f64)>;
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

    fn position(&self) -> Option<(f64, f64)> {
        super::pointer()
    }

    fn warp(&mut self, to: (f64, f64)) -> bool {
        // The tap's callback must be Send but a Quartz source is not. Keep one on the capture thread, not a new
        // source for every motion of a trackpad that moves the cursor even while captured.
        thread_local! {
            static SESSION: Option<CFRetained<CGEventSource>> =
                CGEventSource::new(CGEventSourceStateID::CombinedSessionState);
        }
        SESSION.with(|source| {
            let _interval = source.as_deref().map(WarpInterval::zero);
            CGDisplay::warp_mouse_cursor_position(CGPoint::new(to.0, to.1)).is_ok()
        })
    }

    fn hide_from_behind(&mut self, on: bool) -> bool {
        sys::sets_cursor_in_background(on)
    }
}

/// A correction just before release can otherwise hold back the rest of a stroke. On macOS the combined-session
/// setter also reaches the window server, though a warp takes no source. Treat that as best effort, not a reason
/// to skip a necessary correction. Restore the same source on success, refusal or unwind.
struct WarpInterval<'a> {
    source: &'a CGEventSource,
    previous: f64,
}

impl<'a> WarpInterval<'a> {
    fn zero(source: &'a CGEventSource) -> Self {
        let previous = CGEventSource::local_events_suppression_interval(Some(source));
        CGEventSource::set_local_events_suppression_interval(Some(source), 0.0);
        Self { source, previous }
    }
}

impl Drop for WarpInterval<'_> {
    fn drop(&mut self) {
        CGEventSource::set_local_events_suppression_interval(Some(self.source), self.previous);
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
    /// as the capture lasts, however far it ran.
    pub(crate) fn keep(&mut self, at: (f64, f64), delta: (f64, f64)) {
        let Some(held) = self.held.as_mut() else {
            return;
        };
        match held.hold.see(at, delta) {
            Found::Held => return,
            Found::Moved => {}
            Found::Away => {
                tracing::debug!("the cursor is farther than the mouse moved it; putting it back");
            }
        }
        // Parted again in case the system joined them; it costs one call where it never parts them.
        if !self.pointer.associate(false) {
            held.hold.refused();
        }
        if !self.pointer.warp(held.hold.at()) {
            held.hold.refused();
            tracing::debug!("the cursor could not be put back");
        }
    }

    /// Gives the cursor back, if held: where it was held or, with `to`, there. Even a warp to the same point can
    /// interrupt a stroke. Check the cursor once at release: the system may have applied the last correction since the
    /// event that asked for it.
    pub(crate) fn give_back(&mut self, to: Option<(f64, f64)>) -> Option<Tally> {
        let held = self.held.take()?;
        let at = to.unwrap_or_else(|| held.hold.at());
        let in_place = self
            .pointer
            .position()
            .is_some_and(|p| super::same_point(p, at));
        if !in_place && !self.pointer.warp(at) {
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
        self.give_back(None);
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{self, AssertUnwindSafe};
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use objc2_core_graphics::{CGEventSource, CGEventSourceStateID};

    use super::{Cursor, Pointer, WarpInterval};

    #[test]
    #[ignore = "requires Quartz; changes only a private event source, without posting input"]
    fn a_correction_restores_its_source_interval_even_on_unwind() {
        let source = CGEventSource::new(CGEventSourceStateID::Private).expect("an event source");
        let interval = || CGEventSource::local_events_suppression_interval(Some(&source));
        CGEventSource::set_local_events_suppression_interval(Some(&source), 0.125);
        for unwind in [false, true] {
            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                let _interval = WarpInterval::zero(&source);
                assert!(interval().abs() < f64::EPSILON);
                assert!(!unwind, "a panic during a warp");
            }));
            assert_eq!(result.is_err(), unwind);
            assert!((interval() - 0.125).abs() < f64::EPSILON);
        }
    }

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

        fn position(&self) -> Option<(f64, f64)> {
            None
        }

        fn warp(&mut self, to: (f64, f64)) -> bool {
            self.call(Call::Warp(to))
        }

        fn hide_from_behind(&mut self, on: bool) -> bool {
            self.call(Call::Behind(on))
        }
    }

    const AT: (f64, f64) = (1439.0, 400.0);

    /// A motion of no size.
    const STILL: (f64, f64) = (0.0, 0.0);

    #[test]
    fn a_cursor_that_moves_with_the_mouse_is_parted_and_put_back() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.keep((5.0, 5.0), STILL);
        assert_eq!(fake.calls(), [], "not held: nothing to keep");
        cursor.hold(AT);
        cursor.keep(AT, (-3.0, 0.0));
        cursor.keep((AT.0 - 1.5, AT.1 + 2.0), (-1.5, 2.0));
        assert_eq!(
            fake.calls().len(),
            2,
            "nothing more while it holds, within the slop"
        );
        cursor.keep((AT.0 - 40.0, AT.1), (-40.0, 0.0));
        assert_eq!(
            fake.calls()[2..],
            [Call::Associate(false), Call::Warp(AT)],
            "parted again and put back where it crossed"
        );
        assert_eq!(fake.hidden(), 1, "no hide again: the count stays one");
        let tally = cursor.give_back(None).expect("held");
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
        cursor.keep((AT.0 - 9.0, AT.1), (-9.0, 0.0));
        assert_eq!(
            fake.calls(),
            [
                Call::Associate(false),
                Call::Hide,
                Call::Associate(false),
                Call::Warp(AT),
            ]
        );
        assert_eq!(cursor.give_back(None).map(|tally| tally.refused), Some(2));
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

        fn position(&self) -> Option<(f64, f64)> {
            Some(self.screen().cursor)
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

    /// Ten seconds of strokes, left, right, up and down, slow and fast, at 125 motions a second.
    fn strokes(model: &Model, cursor: &mut Cursor<Model>) {
        for step in 0..1250_u32 {
            let speed = f64::from(step % 40) + 3.0;
            let delta = match (step / 40) % 4 {
                0 => (-speed, 1.0),
                1 => (speed, -2.0),
                2 => (0.5, -speed),
                _ => (-1.0, speed),
            };
            let found = model.motion(delta);
            cursor.keep(found, delta);
        }
    }

    #[test]
    fn a_cursor_the_system_parts_from_the_mouse_stays_with_no_warp() {
        let model = Model::new(true, true);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        strokes(&model, &mut cursor);
        assert_eq!(model.screen().warped, 0);
        let tally = cursor.give_back(None).expect("held");
        assert_eq!((tally.motions, tally.put_back), (1250, 0));
        assert_eq!(model.screen().warped, 0, "no warp on release either");
        assert_eq!(model.motion((-7.0, 1.0)), (AT.0 - 7.0, AT.1 + 1.0));
    }

    /// The report: the system does not part them for this process, and the capture ended within a second. Each motion
    /// moves the cursor, and each is put back: held for as long as the capture lasts.
    #[test]
    fn a_cursor_the_system_will_not_part_is_put_back_for_as_long_as_the_capture_lasts() {
        let model = Model::new(false, true);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        strokes(&model, &mut cursor);
        assert_eq!(model.screen().cursor, AT, "back where it crossed");
        let tally = cursor.give_back(None).expect("held");
        assert_eq!(tally.motions, 1250);
        assert!(tally.put_back > 1000, "{tally:?}");
        assert_eq!(
            tally.put_back,
            model.screen().warped,
            "the last correction already put it back"
        );
        assert_eq!(model.motion((-7.0, 1.0)), (AT.0 - 7.0, AT.1 + 1.0));
        assert!(
            tally.farthest < 45.0,
            "never farther than one motion: {tally:?}"
        );
    }

    #[test]
    fn movement_after_the_last_captured_event_is_corrected_before_rejoining() {
        let model = Model::new(false, true);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        cursor.keep(AT, (2.0, 0.0));
        model.motion((-32.0, 2.0));
        cursor.give_back(None);
        assert_eq!(model.screen().warped, 1);
        assert_eq!(model.motion((-7.0, 1.0)), (AT.0 - 7.0, AT.1 + 1.0));
    }

    /// Neither parted nor put back: the cursor runs with the mouse here too. The hold goes on, parting and putting it
    /// back on every motion that found it moved, for as long as the capture lasts.
    #[test]
    fn a_cursor_that_runs_away_though_put_back_is_put_back_for_as_long_as_the_capture_lasts() {
        let model = Model::new(false, false);
        let mut cursor = Cursor::new(model.clone());
        cursor.hold(AT);
        strokes(&model, &mut cursor);
        let tally = cursor.give_back(None).expect("still held");
        assert_eq!(tally.motions, 1250);
        assert!(tally.put_back > 1000, "{tally:?}");
        assert!(tally.farthest > 100.0, "{tally:?}");
    }

    #[test]
    fn a_hold_whose_cursor_ran_away_is_given_back_whole() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        let far = (AT.0 - 700.0, AT.1);
        for _ in 0..40 {
            cursor.keep(far, (-5.0, 0.0));
        }
        let tries = fake.calls().len();
        assert_eq!(tries, 2 + 40 * 2, "parted and put back on every motion");
        cursor.give_back(None);
        assert_eq!(
            fake.calls()[tries..],
            [Call::Warp(AT), Call::Associate(true), Call::Show],
            "and given back whole"
        );
        assert_eq!(fake.hidden(), 0);
    }

    #[test]
    fn a_hold_given_back_elsewhere_puts_the_cursor_there() {
        let fake = Fake::default();
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        let calls = fake.calls().len();
        cursor.give_back(Some((1439.0, 0.0)));
        assert_eq!(
            fake.calls()[calls..],
            [Call::Warp((1439.0, 0.0)), Call::Associate(true), Call::Show]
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
        cursor.give_back(None);
        cursor.give_back(None);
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
        cursor.give_back(None);
        drop(cursor);
        assert_eq!(fake.calls(), []);
    }

    #[test]
    fn a_refused_hide_gets_no_show() {
        let fake = Fake::refusing(&[Call::Hide]);
        let mut cursor = Cursor::new(fake.clone());
        cursor.hold(AT);
        cursor.give_back(None);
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
        cursor.give_back(None);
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
        cursor.give_back(None);
        cursor.hold((0.0, 10.0));
        assert_eq!(fake.hidden(), 1);
        cursor.give_back(None);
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
        cursor.give_back(None);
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
        cursor.give_back(None);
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
        cursor.give_back(None);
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
        cursor.give_back(None);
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
        cursor.give_back(None);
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
