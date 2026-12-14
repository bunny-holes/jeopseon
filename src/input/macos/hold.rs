//! Whether the cursor a capture holds stays held: the decision, apart from the system calls that hold it.
//!
//! While captured, each motion of this computer's own mouse finds the cursor somewhere. Where the system parts the mouse
//! from the cursor, that is where it is held. Where it does not, as for a process that is not in front, the motion has
//! moved the cursor by its own delta, and the capture puts it back. A warp may be taken a few motions late, so a cursor
//! found no farther than the last few motions could have moved it is held all the same. A cursor farther than those
//! motions explain is put back too, for as long as the capture lasts: the capture never ends for it, since dropping the
//! other computer in the middle of what the user does is far worse than a hidden cursor drifting here.

/// How far, in points, the cursor may be found beyond what the motions explain: positions come in fractions of a
/// point, and deltas rounded.
const SLOP: f64 = 2.0;

/// How many of the last motions may have moved the cursor before the warp that puts it back is taken.
const LATE: usize = 8;

/// Where a capture holds the cursor, and what the motions have found.
#[derive(Debug)]
pub(crate) struct Hold {
    at: (f64, f64),
    /// The size of the last motions on each axis, in points: a ring, the next to be written at `next`.
    recent: [(f64, f64); LATE],
    next: usize,
    tally: Tally,
}

/// What the motions of one hold found, for the line that says why the capture ended.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Tally {
    /// The motions of this computer's own mouse while held.
    pub(crate) motions: u32,
    /// The motions that found the cursor moved, and put it back: none where the system parts mouse and cursor.
    pub(crate) put_back: u32,
    /// The calls to part them again or put the cursor back that the system refused.
    pub(crate) refused: u32,
    /// The farthest, in points, a motion found the cursor from where it is held.
    pub(crate) farthest: f64,
}

/// What a motion found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Found {
    /// The cursor where it is held.
    Held,
    /// The cursor moved, no farther than the last motions take it: the system did not part it from the mouse. It is to
    /// be put back.
    Moved,
    /// The cursor farther than the last motions take it: the system took a warp late or not at all. It is to be put
    /// back all the same.
    Away,
}

impl Hold {
    /// A hold of the cursor at `at`, where it crossed.
    pub(crate) fn new(at: (f64, f64)) -> Hold {
        Hold {
            at,
            recent: [(0.0, 0.0); LATE],
            next: 0,
            tally: Tally::default(),
        }
    }

    /// Where the cursor is held.
    pub(crate) fn at(&self) -> (f64, f64) {
        self.at
    }

    pub(crate) fn tally(&self) -> Tally {
        self.tally
    }

    /// Notes a call to part mouse and cursor, or to put the cursor back, that the system refused.
    pub(crate) fn refused(&mut self) {
        self.tally.refused = self.tally.refused.saturating_add(1);
    }

    /// What a motion of this computer's own mouse by `delta` found: the cursor at `found`.
    pub(crate) fn see(&mut self, found: (f64, f64), delta: (f64, f64)) -> Found {
        self.recent[self.next] = (delta.0.abs(), delta.1.abs());
        self.next = (self.next + 1) % LATE;
        let off = ((found.0 - self.at.0).abs(), (found.1 - self.at.1).abs());
        let away = off.0.hypot(off.1);
        self.tally.motions = self.tally.motions.saturating_add(1);
        self.tally.farthest = self.tally.farthest.max(away);
        if off.0 <= SLOP && off.1 <= SLOP {
            return Found::Held;
        }
        let reach = self
            .recent
            .iter()
            .fold((SLOP, SLOP), |(x, y), (dx, dy)| (x + dx, y + dy));
        self.tally.put_back = self.tally.put_back.saturating_add(1);
        if off.0 <= reach.0 && off.1 <= reach.1 {
            Found::Moved
        } else {
            Found::Away
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Found, Hold, LATE};

    /// The right edge of a display 1440 points wide, where the pointer crossed.
    const AT: (f64, f64) = (1439.0, 400.0);

    /// A motion by `delta` that moved the cursor from where it is held by that much, as when the system does not part
    /// them and the last warp was taken.
    fn moved(hold: &mut Hold, delta: (f64, f64)) -> Found {
        hold.see((AT.0 + delta.0, AT.1 + delta.1), delta)
    }

    #[test]
    fn a_cursor_the_system_parts_from_the_mouse_is_held() {
        let mut hold = Hold::new(AT);
        for step in 0..1000 {
            let delta = (f64::from(step % 30) - 15.0, 7.0);
            assert_eq!(hold.see(AT, delta), Found::Held);
        }
        let tally = hold.tally();
        assert_eq!(tally.motions, 1000);
        assert_eq!(tally.put_back, 0, "nothing to put back");
        assert!(tally.farthest.abs() < f64::EPSILON);
    }

    /// The system does not part them, so every motion moves the cursor by its delta and the warp puts it back.
    #[test]
    fn a_cursor_each_motion_moves_and_each_warp_puts_back_is_held_for_good() {
        let mut hold = Hold::new(AT);
        // Ten seconds of strokes left, right, up and down, slow and fast, at 125 motions a second.
        for step in 0..1250 {
            let speed = f64::from(step % 40) + 3.0;
            let delta = match (step / 40) % 4 {
                0 => (-speed, 1.0),
                1 => (speed, -2.0),
                2 => (0.5, -speed),
                _ => (-1.0, speed),
            };
            assert_eq!(moved(&mut hold, delta), Found::Moved, "motion {step}");
        }
        let tally = hold.tally();
        assert_eq!(tally.put_back, 1250);
        assert!(tally.farthest > 40.0);
    }

    #[test]
    fn a_fast_flick_is_held() {
        let mut hold = Hold::new(AT);
        // Pointer acceleration can make one motion hundreds of points.
        for delta in [-30.0, -120.0, -400.0, -380.0, -150.0, -40.0, -6.0, -3.0] {
            assert_eq!(moved(&mut hold, (delta, 0.0)), Found::Moved);
        }
    }

    /// The warp is taken some motions late: each motion finds the cursor moved by itself and those before it.
    #[test]
    fn a_warp_taken_late_is_held() {
        let mut hold = Hold::new(AT);
        let late = LATE - 1;
        let mut deltas = Vec::new();
        for step in 0..3000_u32 {
            let delta = (-f64::from(step % 25) - 2.0, f64::from(step % 3));
            deltas.push(delta);
            let since = deltas.iter().rev().take(late);
            let found = since.fold(AT, |(x, y), (dx, dy)| (x + dx, y + dy));
            let seen = hold.see(found, delta);
            assert!(
                matches!(seen, Found::Held | Found::Moved),
                "motion {step}: {seen:?}"
            );
        }
    }

    /// What the field saw that ended captures every second or two: the cursor 8 to 121 points off for a third of a
    /// second and more, as the system takes the warps late. It is put back on every motion, and the hold goes on.
    #[test]
    fn a_cursor_that_runs_away_is_put_back_for_as_long_as_the_hold_lasts() {
        let mut hold = Hold::new(AT);
        let far = (AT.0 - 121.0, AT.1 + 8.0);
        for step in 0..5000_u32 {
            assert_eq!(hold.see(far, (-2.0, 0.0)), Found::Away, "motion {step}");
        }
        assert_eq!(moved(&mut hold, (-3.0, 0.0)), Found::Moved, "and back");
        let tally = hold.tally();
        assert_eq!(tally.put_back, 5001);
        assert!((tally.farthest - 121.0_f64.hypot(8.0)).abs() < 1e-9);
    }

    #[test]
    fn a_cursor_stuck_at_the_far_edge_is_put_back() {
        let mut hold = Hold::new(AT);
        for _ in 0..100 {
            assert_eq!(hold.see((0.0, 400.0), (-12.0, 0.0)), Found::Away);
        }
        assert!((hold.tally().farthest - AT.0).abs() < 1e-9);
    }

    #[test]
    fn refusals_are_counted() {
        let mut hold = Hold::new(AT);
        hold.refused();
        hold.refused();
        assert_eq!(hold.tally().refused, 2);
        assert_eq!(hold.at(), AT);
    }
}
