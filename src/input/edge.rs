//! Where the edges of a screen of several displays are, and whether the pointer pushes out through one.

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
    use super::{Rect, at_edge, onto, pushed};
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
}
