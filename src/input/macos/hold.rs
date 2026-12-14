//! Whether the cursor a capture holds stays held: the decision, apart from the system calls that hold it.
//!
//! While captured, each motion of this computer's own mouse finds the cursor somewhere. Where the system parts the mouse
//! from the cursor, that is where it is held. Where it does not, as for a process that is not in front, the motion has
//! moved the cursor by its own delta, and the capture puts it back. A warp may be taken a few motions late, so a cursor
//! found no farther than the last few motions could have moved it is held all the same. Only a cursor that runs away
//! though it is put back, farther than those motions explain, on every motion for a while, is lost: then the capture
//! ends rather than move the cursor here and the other computer's both.

use std::time::{Duration, Instant};

/// How far, in points, the cursor may be found beyond what the motions explain: positions come in fractions of a
/// point, and deltas rounded.
const SLOP: f64 = 2.0;

/// How many of the last motions may have moved the cursor before the warp that puts it back is taken.
const LATE: usize = 8;

/// For how many motions in a row, and for at least how long, the cursor must run away before the hold is given up: a
/// few stray samples never end a capture, and a quarter second of the system holding local events back after a warp
/// is ridden out.
const ESCAPE_MOTIONS: u32 = 8;
const ESCAPE_TIME: Duration = Duration::from_millis(300);

/// Where a capture holds the cursor, and what the motions have found.
#[derive(Debug)]
pub(crate) struct Hold {
    at: (f64, f64),
    /// The size of the last motions on each axis, in points: a ring, the next to be written at `next`.
    recent: [(f64, f64); LATE],
    next: usize,
    /// Since when, and for how many motions in a row, the cursor has run away.
    running: Option<Running>,
    tally: Tally,
}

#[derive(Debug, Clone, Copy)]
struct Running {
    since: Instant,
    motions: u32,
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
    /// The cursor farther than the last motions take it, not yet for long: it is to be put back.
    Away,
    /// The cursor ran away though it was put back, for long enough: the hold is to be given up.
    Lost(Lost),
}

/// How the cursor ran away from a hold given up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lost {
    /// The motions in a row that found it farther than they explain.
    pub(crate) motions: u32,
    /// From the first of them to the last.
    pub(crate) over: Duration,
    /// How far, in points, the last of them found it.
    pub(crate) away: f64,
}

impl Hold {
    /// A hold of the cursor at `at`, where it crossed.
    pub(crate) fn new(at: (f64, f64)) -> Hold {
        Hold {
            at,
            recent: [(0.0, 0.0); LATE],
            next: 0,
            running: None,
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

    /// What a motion of this computer's own mouse by `delta` found: the cursor at `found`, at `now`.
    pub(crate) fn see(&mut self, found: (f64, f64), delta: (f64, f64), now: Instant) -> Found {
        self.recent[self.next] = (delta.0.abs(), delta.1.abs());
        self.next = (self.next + 1) % LATE;
        let off = ((found.0 - self.at.0).abs(), (found.1 - self.at.1).abs());
        let away = off.0.hypot(off.1);
        self.tally.motions = self.tally.motions.saturating_add(1);
        self.tally.farthest = self.tally.farthest.max(away);
        if off.0 <= SLOP && off.1 <= SLOP {
            self.running = None;
            return Found::Held;
        }
        let reach = self
            .recent
            .iter()
            .fold((SLOP, SLOP), |(x, y), (dx, dy)| (x + dx, y + dy));
        if off.0 <= reach.0 && off.1 <= reach.1 {
            self.running = None;
            self.tally.put_back = self.tally.put_back.saturating_add(1);
            return Found::Moved;
        }
        let running = self.running.get_or_insert(Running {
            since: now,
            motions: 0,
        });
        running.motions = running.motions.saturating_add(1);
        let over = now.saturating_duration_since(running.since);
        if running.motions >= ESCAPE_MOTIONS && over >= ESCAPE_TIME {
            return Found::Lost(Lost {
                motions: running.motions,
                over,
                away,
            });
        }
        self.tally.put_back = self.tally.put_back.saturating_add(1);
        Found::Away
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{ESCAPE_MOTIONS, ESCAPE_TIME, Found, Hold, LATE, Lost};

    /// The right edge of a display 1440 points wide, where the pointer crossed.
    const AT: (f64, f64) = (1439.0, 400.0);

    /// Motions of a mouse, one every `every`: what each found, and its delta.
    struct Motions {
        hold: Hold,
        now: Instant,
        every: Duration,
    }

    impl Motions {
        fn new(every: Duration) -> Motions {
            Motions {
                hold: Hold::new(AT),
                now: Instant::now(),
                every,
            }
        }

        fn see(&mut self, found: (f64, f64), delta: (f64, f64)) -> Found {
            self.now += self.every;
            self.hold.see(found, delta, self.now)
        }

        /// A motion by `delta` that moved the cursor from where it is held by that much, as when the system does not
        /// part them and the last warp was taken.
        fn moved(&mut self, delta: (f64, f64)) -> Found {
            self.see((AT.0 + delta.0, AT.1 + delta.1), delta)
        }
    }

    const EIGHT_MS: Duration = Duration::from_millis(8);

    #[test]
    fn a_cursor_the_system_parts_from_the_mouse_is_held() {
        let mut motions = Motions::new(EIGHT_MS);
        for step in 0..1000 {
            let delta = (f64::from(step % 30) - 15.0, 7.0);
            assert_eq!(motions.see(AT, delta), Found::Held);
        }
        let tally = motions.hold.tally();
        assert_eq!(tally.motions, 1000);
        assert_eq!(tally.put_back, 0, "nothing to put back");
        assert!(tally.farthest.abs() < f64::EPSILON);
    }

    /// What the field saw: the system does not part them, so every motion moves the cursor by its delta and the warp
    /// puts it back. The rule before gave the hold up on the 9th motion over 2 points in a row; it is held for good.
    #[test]
    fn a_cursor_each_motion_moves_and_each_warp_puts_back_is_held_for_good() {
        let mut motions = Motions::new(EIGHT_MS);
        // Ten seconds of strokes left, right, up and down, slow and fast, at 125 motions a second.
        for step in 0..1250 {
            let speed = f64::from(step % 40) + 3.0;
            let delta = match (step / 40) % 4 {
                0 => (-speed, 1.0),
                1 => (speed, -2.0),
                2 => (0.5, -speed),
                _ => (-1.0, speed),
            };
            assert_eq!(motions.moved(delta), Found::Moved, "motion {step}");
        }
        let tally = motions.hold.tally();
        assert_eq!(tally.put_back, 1250);
        assert!(tally.farthest > 40.0);
    }

    #[test]
    fn a_fast_flick_is_held() {
        let mut motions = Motions::new(Duration::from_millis(1));
        // Pointer acceleration can make one motion hundreds of points.
        for delta in [-30.0, -120.0, -400.0, -380.0, -150.0, -40.0, -6.0, -3.0] {
            assert_eq!(motions.moved((delta, 0.0)), Found::Moved);
        }
    }

    /// The warp is taken some motions late: each motion finds the cursor moved by itself and those before it.
    #[test]
    fn a_warp_taken_late_is_held() {
        let mut motions = Motions::new(Duration::from_millis(1));
        let late = LATE - 1;
        let mut deltas = Vec::new();
        for step in 0..3000_u32 {
            let delta = (-f64::from(step % 25) - 2.0, f64::from(step % 3));
            deltas.push(delta);
            let since = deltas.iter().rev().take(late);
            let found = since.fold(AT, |(x, y), (dx, dy)| (x + dx, y + dy));
            let seen = motions.see(found, delta);
            assert!(
                matches!(seen, Found::Held | Found::Moved),
                "motion {step}: {seen:?}"
            );
        }
    }

    #[test]
    fn a_stray_sample_far_away_does_not_end_the_hold() {
        let mut motions = Motions::new(EIGHT_MS);
        assert_eq!(motions.moved((-4.0, 0.0)), Found::Moved);
        assert_eq!(motions.see((200.0, 30.0), (-3.0, 0.0)), Found::Away);
        assert_eq!(
            motions.see(AT, (-3.0, 0.0)),
            Found::Held,
            "back: the run starts over"
        );
        for _ in 0..ESCAPE_MOTIONS - 1 {
            assert_eq!(motions.see((200.0, 30.0), (-3.0, 0.0)), Found::Away);
        }
        assert_eq!(motions.moved((-3.0, 0.0)), Found::Moved, "and over again");
    }

    /// The warps are not taken: the cursor runs with the mouse, here as well as there.
    #[test]
    fn a_cursor_that_runs_away_though_put_back_gives_the_hold_up() {
        let mut motions = Motions::new(EIGHT_MS);
        let mut cursor = AT;
        let mut first_away = None;
        for step in 1..=200_u32 {
            let delta = (-6.0, 0.5);
            cursor = (cursor.0 + delta.0, cursor.1 + delta.1);
            match motions.see(cursor, delta) {
                Found::Held | Found::Moved => assert!(first_away.is_none(), "motion {step}"),
                Found::Away => {
                    first_away.get_or_insert(step);
                }
                Found::Lost(lost) => {
                    let first = first_away.expect("away before lost");
                    assert_eq!(
                        first, 9,
                        "54 points: farther than the last 8 motions of 6 points and the slop"
                    );
                    // 300 ms at a motion every 8 ms, from the first away: the 39th motion away.
                    assert_eq!(lost.motions, 39);
                    assert_eq!(step, first + 38);
                    assert_eq!(lost.over, Duration::from_millis(304));
                    let away = (AT.0 - cursor.0).hypot(cursor.1 - AT.1);
                    assert!((lost.away - away).abs() < 1e-9);
                    return;
                }
            }
        }
        panic!("never given up");
    }

    #[test]
    fn giving_up_takes_both_the_motions_and_the_time() {
        let far = (AT.0 - 900.0, AT.1);
        // Many motions, a short time: not yet.
        let mut motions = Motions::new(Duration::from_millis(1));
        for _ in 0..250 {
            assert_eq!(motions.see(far, (-2.0, 0.0)), Found::Away);
        }
        // A long time, few motions, as when the mouse rests between them: not yet.
        let mut motions = Motions::new(ESCAPE_TIME);
        for _ in 0..ESCAPE_MOTIONS - 1 {
            assert_eq!(motions.see(far, (-2.0, 0.0)), Found::Away);
        }
        assert!(matches!(
            motions.see(far, (-2.0, 0.0)),
            Found::Lost(Lost {
                motions: ESCAPE_MOTIONS,
                ..
            })
        ));
    }

    #[test]
    fn a_cursor_stuck_at_the_far_edge_is_lost() {
        let mut motions = Motions::new(Duration::from_millis(50));
        let far_edge = (0.0, 400.0);
        let lost = (0..ESCAPE_MOTIONS)
            .map(|_| motions.see(far_edge, (-12.0, 0.0)))
            .last();
        assert!(matches!(lost, Some(Found::Lost(Lost { away, .. })) if (away - AT.0).abs() < 1e-9));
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
