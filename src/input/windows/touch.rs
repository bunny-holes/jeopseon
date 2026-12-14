//! Turn a gesture into simultaneous contacts. The display and the origin stay fixed until lift.

use super::sys;
use crate::input::edge::Rect;
use crate::input::{Gesture, Phase, SystemMotion};

type Point = (i32, i32);

pub(super) struct Contacts {
    device: sys::Touch,
    path: Path,
    last: Vec<Point>,
}

pub(super) fn put(active: &mut Option<Contacts>, step: Gesture) -> bool {
    let Some(phase) = step.phase() else {
        return false;
    };
    if matches!(
        step,
        Gesture::System {
            motion: SystemMotion::Pinch,
            ..
        }
    ) {
        return false;
    }
    if phase == Phase::Began {
        let Some(cursor) = sys::cursor() else {
            return false;
        };
        let at = (f64::from(cursor.0), f64::from(cursor.1));
        let Some(display) = sys::displays().into_iter().find(|d| d.contains(at)) else {
            return false;
        };
        let Some(device) = sys::Touch::new() else {
            return false;
        };
        let path = Path::new(display, at);
        let points = path.start(step);
        if !device.send(Phase::Began, &points) {
            return false;
        }
        *active = Some(Contacts {
            device,
            path,
            last: points,
        });
    }
    let Some(contacts) = active.as_mut() else {
        return false;
    };
    if phase != Phase::Cancelled {
        let points = contacts.path.advance(step);
        if points != contacts.last {
            if !contacts.device.send(Phase::Changed, &points) {
                *active = None;
                return false;
            }
            contacts.last = points;
        }
    }
    if matches!(phase, Phase::Ended | Phase::Cancelled) {
        // The up must use the exact coordinates of the last frame.
        let sent = contacts.device.send(phase, &contacts.last);
        *active = None;
        return sent;
    }
    true
}

struct Path {
    display: Rect,
    at: (f64, f64),
    radius: f64,
    angle: f64,
}

impl Path {
    fn new(display: Rect, at: (f64, f64)) -> Self {
        Self {
            display,
            at,
            radius: display.width.min(display.height) * 0.09,
            angle: 0.0,
        }
    }

    fn start(&self, step: Gesture) -> Vec<Point> {
        match step {
            Gesture::System { motion, .. } => self.swipe(motion, 0.0),
            _ => self.pair(),
        }
    }

    fn advance(&mut self, step: Gesture) -> Vec<Point> {
        match step {
            Gesture::System {
                motion, progress, ..
            } => return self.swipe(motion, progress),
            Gesture::Magnify { delta, .. } => {
                let size = self.display.width.min(self.display.height);
                self.radius = (self.radius * (1.0 + delta)).clamp(size * 0.015, size * 0.4);
            }
            Gesture::Rotate { degrees, .. } => self.angle -= degrees.to_radians(),
            Gesture::SmartZoom => return Vec::new(),
        }
        self.pair()
    }

    fn swipe(&self, motion: SystemMotion, progress: f64) -> Vec<Point> {
        let d = self.display;
        let (mut x, mut y) = d.middle();
        let p = progress.clamp(-1.0, 1.0);
        let count = if motion == SystemMotion::Horizontal {
            x -= p * d.width * 0.28;
            4
        } else {
            y -= p * d.height * 0.38;
            3
        };
        (0..count)
            .map(|i| self.point(x + f64::from(2 * i + 1 - count) * d.width * 0.032, y))
            .collect()
    }

    fn pair(&self) -> Vec<Point> {
        let (sin, cos) = self.angle.sin_cos();
        [-self.radius, self.radius]
            .map(|r| self.point(self.at.0 + r * cos, self.at.1 + r * sin))
            .to_vec()
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "display coordinates fit in a Windows POINT"
    )]
    fn point(&self, x: f64, y: f64) -> Point {
        let d = self.display;
        let inside = |v: f64, origin: f64, size: f64| {
            v.round()
                .clamp(origin + 4.0, (origin + size - 5.0).max(origin + 4.0)) as i32
        };
        (inside(x, d.x, d.width), inside(y, d.y, d.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DISPLAY: Rect = Rect {
        x: -1000.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };

    #[test]
    fn swipes_follow_progress_in_both_directions() {
        let path = Path::new(DISPLAY, (-300.0, 250.0));
        for p in [-1.0, 0.0, 0.5, 1.0] {
            let horizontal = path.swipe(SystemMotion::Horizontal, p);
            let vertical = path.swipe(SystemMotion::Vertical, p);
            assert_eq!(horizontal.len(), 4);
            assert_eq!(vertical.len(), 3);
            assert_eq!(horizontal[0], path.point(-596.0 - 280.0 * p, 500.0));
            assert_eq!(vertical[1], path.point(-500.0, 500.0 - 380.0 * p));
        }
    }

    #[test]
    fn pairs_follow_relative_scale_and_degrees_about_the_cursor() {
        let mut path = Path::new(DISPLAY, (-300.0, 250.0));
        let phase = Phase::Changed;
        assert_eq!(
            path.advance(Gesture::Magnify { phase, delta: 0.5 }),
            [(-435, 250), (-165, 250)]
        );
        assert_eq!(
            path.advance(Gesture::Rotate {
                phase,
                degrees: 90.0
            }),
            [(-300, 385), (-300, 115)]
        );
    }

    #[test]
    #[ignore = "injects and cancels four contacts at screen centre, needs an interactive Windows desktop"]
    fn windows_accepts_the_contacts_without_mouse_feedback() {
        use crate::input::Capture;
        use std::{thread, time::Duration};
        let (capture, events) = Capture::start(&[]).expect("a capture starts on this desktop");
        capture.watch_own_input(true);
        let pause = || thread::sleep(Duration::from_millis(30));
        pause();
        let mut active = None;
        for (phase, progress) in [
            (Phase::Began, 0.0),
            (Phase::Changed, 0.03),
            (Phase::Cancelled, 0.03),
        ] {
            assert!(put(
                &mut active,
                Gesture::System {
                    motion: SystemMotion::Horizontal,
                    phase,
                    progress,
                    velocity: 0.0
                }
            ));
            pause();
        }
        assert!(active.is_none());
        assert!(events.try_recv().is_err());
    }
}
