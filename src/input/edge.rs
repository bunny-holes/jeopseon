//! Where the edges of a screen of several displays are, whether the pointer pushes out through one, and where along
//! one it is.

use super::Edge;

/// A display in the screen's coordinates: points on macOS, physical pixels on Windows, y growing down. It holds the
/// points from its origin up to, not including, its far sides.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Rect {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

impl Rect {
    pub(crate) fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    fn right(&self) -> f64 {
        self.x + self.width
    }

    fn bottom(&self) -> f64 {
        self.y + self.height
    }

    /// The point of this display nearest `at`, a whole unit inside its far sides.
    fn nearest(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            x.clamp(self.x, (self.right() - 1.0).max(self.x)),
            y.clamp(self.y, (self.bottom() - 1.0).max(self.y)),
        )
    }

    /// Its middle.
    #[cfg_attr(
        not(windows),
        expect(dead_code, reason = "only Windows holds the pointer in the middle")
    )]
    pub(crate) fn middle(&self) -> (f64, f64) {
        (
            (self.x + self.width / 2.0).floor(),
            (self.y + self.height / 2.0).floor(),
        )
    }
}

/// The rectangle of all displays together; `None` with no display.
pub(crate) fn desk(displays: &[Rect]) -> Option<Rect> {
    let left = displays.iter().map(|display| display.x).reduce(f64::min)?;
    let top = displays.iter().map(|display| display.y).reduce(f64::min)?;
    let right = displays.iter().map(Rect::right).reduce(f64::max)?;
    let bottom = displays.iter().map(Rect::bottom).reduce(f64::max)?;
    Some(Rect {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

/// How far along `edge` the point `at` lies, over all displays together: 0 at the top or left end, 1 at the bottom
/// or right end. The same fraction means the same place on screens of any size or unit. 0 with no display.
pub(crate) fn along(displays: &[Rect], (x, y): (f64, f64), edge: Edge) -> f64 {
    let Some(desk) = desk(displays) else {
        return 0.0;
    };
    let (at, start, length) = match edge {
        Edge::Left | Edge::Right => (y, desk.y, desk.height),
        Edge::Top | Edge::Bottom => (x, desk.x, desk.width),
    };
    // The last whole unit is the far end: a pointer stops a unit inside the far side.
    ((at - start) / (length - 1.0).max(1.0)).clamp(0.0, 1.0)
}

/// The point of a display at `edge`, `along` it as [`along`] measures: where the pointer comes in over that edge.
/// `along` outside 0 to 1 is taken as the nearer end; `None` with no display or an `along` that is not a number.
pub(crate) fn entry(displays: &[Rect], edge: Edge, along: f64) -> Option<(f64, f64)> {
    if along.is_nan() {
        return None;
    }
    let desk = desk(displays)?;
    let along = along.clamp(0.0, 1.0);
    let across = |start: f64, length: f64| start + along * (length - 1.0).max(0.0);
    let point = match edge {
        Edge::Left => (desk.x, across(desk.y, desk.height)),
        Edge::Right => (desk.right() - 1.0, across(desk.y, desk.height)),
        Edge::Top => (across(desk.x, desk.width), desk.y),
        Edge::Bottom => (across(desk.x, desk.width), desk.bottom() - 1.0),
    };
    onto(displays, point)
}

/// `at` as it is when a display holds it, or else the nearest point of a display; `None` with no display.
pub(crate) fn onto(displays: &[Rect], at: (f64, f64)) -> Option<(f64, f64)> {
    if displays.iter().any(|display| display.contains(at)) {
        return Some(at);
    }
    let away = |point: &(f64, f64)| (point.0 - at.0).powi(2) + (point.1 - at.1).powi(2);
    displays
        .iter()
        .map(|display| display.nearest(at))
        .min_by(|one, other| away(one).total_cmp(&away(other)))
}

/// Whether `at` is within a unit of `edge`'s side of the display that holds it, with no display beyond that side.
pub(crate) fn at_edge(displays: &[Rect], at: (f64, f64), edge: Edge) -> bool {
    let Some(display) = displays.iter().find(|display| display.contains(at)) else {
        return false;
    };
    let (x, y) = at;
    let (near, beyond) = match edge {
        Edge::Left => (x < display.x + 1.0, (display.x - 0.5, y)),
        Edge::Right => (x >= display.right() - 1.0, (display.right() + 0.5, y)),
        Edge::Top => (y < display.y + 1.0, (x, display.y - 0.5)),
        Edge::Bottom => (y >= display.bottom() - 1.0, (x, display.bottom() + 0.5)),
    };
    near && !displays.iter().any(|other| other.contains(beyond))
}

/// The first of `edges` the pointer at `at`, moving by `(dx, dy)`, pushes out through: it is at that edge and
/// moves out.
pub(crate) fn pushed(
    displays: &[Rect],
    at: (f64, f64),
    (dx, dy): (f64, f64),
    edges: &[Edge],
) -> Option<Edge> {
    edges.iter().copied().find(|edge| {
        let out = match edge {
            Edge::Left => dx < 0.0,
            Edge::Right => dx > 0.0,
            Edge::Top => dy < 0.0,
            Edge::Bottom => dy > 0.0,
        };
        out && at_edge(displays, at, *edge)
    })
}

#[cfg(test)]
mod tests {
    use super::{Rect, along, at_edge, desk, entry, onto, pushed};
    use crate::input::Edge;

    const ALL: [Edge; 4] = [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom];

    /// A laptop's display, and a larger one to its right with its top level with the laptop's.
    fn two() -> [Rect; 2] {
        [
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1440.0,
                height: 900.0,
            },
            Rect {
                x: 1440.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
        ]
    }

    #[test]
    fn an_edge_is_a_side_with_no_display_beyond() {
        let displays = two();
        assert!(at_edge(&displays, (0.0, 500.0), Edge::Left));
        assert!(
            !at_edge(&displays, (1439.0, 500.0), Edge::Right),
            "the other display lies beyond"
        );
        assert!(at_edge(&displays, (3359.0, 500.0), Edge::Right));
        assert!(
            at_edge(&displays, (700.0, 899.5), Edge::Bottom),
            "nothing below the laptop"
        );
        assert!(
            at_edge(&displays, (1440.0, 1000.0), Edge::Left),
            "nor left of the larger one's lower part"
        );
        assert!(!at_edge(&displays, (1440.0, 500.0), Edge::Left));
        assert!(
            !at_edge(&displays, (700.0, 500.0), Edge::Top),
            "a unit away from the side"
        );
        assert!(
            !at_edge(&displays, (5000.0, 500.0), Edge::Right),
            "on no display"
        );
    }

    #[test]
    fn the_pointer_pushes_through_an_edge_by_moving_out_at_it() {
        let displays = two();
        assert_eq!(
            pushed(&displays, (3359.0, 500.0), (4.0, 0.0), &ALL),
            Some(Edge::Right)
        );
        assert_eq!(
            pushed(&displays, (3359.0, 500.0), (0.0, 4.0), &ALL),
            None,
            "along it"
        );
        assert_eq!(
            pushed(&displays, (3359.0, 500.0), (4.0, 0.0), &[Edge::Left]),
            None,
            "not watched"
        );
        assert_eq!(
            pushed(&displays, (1439.0, 500.0), (4.0, 0.0), &ALL),
            None,
            "into the next display"
        );
        assert_eq!(
            pushed(&displays, (0.0, 0.0), (-1.0, -1.0), &ALL),
            Some(Edge::Left),
            "a corner: the first"
        );
    }

    #[test]
    fn a_point_off_the_screen_comes_onto_the_nearest_display() {
        let displays = two();
        assert_eq!(onto(&displays, (100.0, 100.0)), Some((100.0, 100.0)));
        assert_eq!(onto(&displays, (-30.0, 100.0)), Some((0.0, 100.0)));
        assert_eq!(onto(&displays, (3400.0, 2000.0)), Some((3359.0, 1079.0)));
        assert_eq!(onto(&displays, (700.0, 950.0)), Some((700.0, 899.0)));
        assert_eq!(onto(&[], (0.0, 0.0)), None);
    }

    #[test]
    fn the_desk_spans_every_display() {
        let displays = [
            Rect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            },
            Rect {
                x: -1280.0,
                y: 200.0,
                width: 1280.0,
                height: 1024.0,
            },
        ];
        assert_eq!(
            desk(&displays),
            Some(Rect {
                x: -1280.0,
                y: 0.0,
                width: 3200.0,
                height: 1224.0
            })
        );
        assert_eq!(desk(&[]), None);
    }

    #[test]
    fn along_an_edge_runs_from_the_top_or_left_end_to_the_bottom_or_right_end() {
        let displays = two();
        assert_eq!(along(&displays, (3359.0, 0.0), Edge::Right), 0.0);
        assert_eq!(along(&displays, (3359.0, 1079.0), Edge::Right), 1.0);
        assert_eq!(along(&displays, (0.0, 539.5), Edge::Left), 0.5);
        assert_eq!(along(&displays, (1679.5, 1079.0), Edge::Bottom), 0.5);
        assert_eq!(
            along(&displays, (0.0, 2000.0), Edge::Left),
            1.0,
            "past the end"
        );
        assert_eq!(along(&[], (0.0, 0.0), Edge::Left), 0.0);
    }

    #[test]
    fn the_pointer_comes_in_on_a_display_at_the_same_place_along_the_edge() {
        let displays = two();
        assert_eq!(entry(&displays, Edge::Right, 0.0), Some((3359.0, 0.0)));
        assert_eq!(entry(&displays, Edge::Right, 1.0), Some((3359.0, 1079.0)));
        assert_eq!(entry(&displays, Edge::Left, 0.5), Some((0.0, 539.5)));
        assert_eq!(
            entry(&displays, Edge::Left, 1.0),
            Some((0.0, 899.0)),
            "below the laptop: its nearest point"
        );
        assert_eq!(
            entry(&displays, Edge::Top, 2.0),
            Some((3359.0, 0.0)),
            "past the end"
        );
        assert_eq!(entry(&displays, Edge::Top, f64::NAN), None);
        assert_eq!(entry(&[], Edge::Top, 0.5), None);
    }

    #[test]
    fn a_place_along_an_edge_comes_back_to_itself() {
        let displays = two();
        for edge in ALL {
            for fraction in [0.0, 0.25, 0.5, 1.0] {
                let point = entry(&displays, edge, fraction).expect("there are displays");
                if edge != Edge::Left || fraction <= 0.8 {
                    assert!(
                        (along(&displays, point, edge) - fraction).abs() < 1e-9,
                        "{edge:?} {fraction}"
                    );
                }
            }
        }
    }
}
