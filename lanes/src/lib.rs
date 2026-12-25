//! The nodes of a graph in lanes, one row for each: which lane a node is in, and which lanes pass it, come to it and go on from it. So a row
//! can be drawn by itself, from the end of the one above to the beginning of the one below, however many there are.
//!
//! ```
//! use jeopseon_lanes::rows;
//!
//! // The newest first, each with those it came from.
//! let rows = rows([("merge", vec!["main", "topic"]), ("topic", vec!["first"]), ("main", vec!["first"]), ("first", vec![])]);
//! assert_eq!(rows[0].to, [0, 1]);
//! assert_eq!(rows[1].at, 1);
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here, with no dependency. It takes the nodes in the order they are shown, each before those it leads to,
//! as a history is listed. A node that comes before one that leads to it is laid out too, without the line between them.

#![forbid(unsafe_code)]

/// The most lanes there are. Whoever writes a history can have a node lead to as many others as they like, and every row below has all lanes that
/// are open: a line beyond these is not drawn.
pub const WIDEST: usize = 128;

/// The row of a node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Row {
    /// The lane of the node, from 0.
    pub at: usize,
    /// The lanes that pass it.
    pub by: Vec<usize>,
    /// The lanes that come to it from above.
    pub from: Vec<usize>,
    /// The lanes that go on from it below, to the nodes it leads to.
    pub to: Vec<usize>,
}

impl Row {
    /// How many lanes the row has room for.
    #[must_use]
    pub fn width(&self) -> usize {
        let all = self.by.iter().chain(&self.from).chain(&self.to);
        all.copied().fold(self.at, usize::max) + 1
    }
}

/// The rows of `nodes`, each a name with the names it leads to, in [`WIDEST`] lanes at most.
pub fn rows<Name, To>(nodes: impl IntoIterator<Item = (Name, To)>) -> Vec<Row>
where
    Name: PartialEq,
    To: IntoIterator<Item = Name>,
{
    // The name that each lane goes to.
    let mut lanes: Vec<Option<Name>> = Vec::new();
    let mut rows = Vec::new();
    for (name, to) in nodes {
        let mut row = Row {
            // Where all are taken it stands on the last, and nothing comes to it.
            at: going(&lanes, &name)
                .or_else(|| free(&mut lanes))
                .unwrap_or(WIDEST - 1),
            ..Row::default()
        };
        for (lane, goes) in lanes.iter_mut().enumerate() {
            match goes {
                Some(to) if *to == name => {
                    row.from.push(lane);
                    *goes = None;
                }
                Some(_) => row.by.push(lane),
                None => {}
            }
        }
        for (which, next) in to.into_iter().enumerate() {
            let straight = lanes.get(row.at).is_none_or(Option::is_none);
            let lane = going(&lanes, &next).or_else(|| {
                // The first goes on straight below.
                if which == 0 && straight {
                    Some(row.at)
                } else {
                    free(&mut lanes)
                }
            });
            let Some(lane) = lane else {
                continue;
            };
            if lanes.len() <= lane {
                lanes.resize_with(lane + 1, || None);
            }
            lanes[lane] = Some(next);
            if !row.to.contains(&lane) {
                row.to.push(lane);
            }
        }
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        rows.push(row);
    }
    rows
}

/// The lane that goes to `name`.
fn going<Name: PartialEq>(lanes: &[Option<Name>], name: &Name) -> Option<usize> {
    lanes.iter().position(|to| to.as_ref() == Some(name))
}

/// A lane that nothing is in, when there is one.
fn free<Name>(lanes: &mut Vec<Option<Name>>) -> Option<usize> {
    let empty = lanes.iter().position(Option::is_none);
    empty.or_else(|| {
        (lanes.len() < WIDEST).then(|| {
            lanes.push(None);
            lanes.len() - 1
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(at: usize, by: &[usize], from: &[usize], to: &[usize]) -> Row {
        Row {
            at,
            by: by.to_vec(),
            from: from.to_vec(),
            to: to.to_vec(),
        }
    }

    #[test]
    fn a_node_that_leads_to_very_many_is_drawn_with_some() {
        let many: Vec<usize> = (1..=40_000).collect();
        let nodes =
            std::iter::once((0, many)).chain((1..=300).map(|node| (node, vec![node + 50_000])));
        let rows = rows(nodes);
        assert_eq!(rows.len(), 301);
        assert_eq!(rows[0].to.len(), WIDEST);
        assert!(rows.iter().all(|row| row.width() <= WIDEST));
    }

    #[test]
    fn a_branch_leaves_its_lane_and_comes_back() {
        let nodes = [
            ("merge", vec!["main", "topic"]),
            ("topic", vec!["first"]),
            ("main", vec!["first"]),
            ("other", vec!["first"]),
            ("first", vec![]),
        ];
        assert_eq!(
            rows(nodes),
            [
                row(0, &[], &[], &[0, 1]),
                row(1, &[0], &[1], &[1]),
                row(0, &[1], &[0], &[1]),
                row(0, &[1], &[], &[1]),
                row(1, &[], &[1], &[]),
            ]
        );
    }

    #[test]
    fn nodes_that_lead_nowhere_have_a_row_too() {
        let rows = rows([("a", vec![]), ("b", vec![])]);
        assert_eq!(rows, [row(0, &[], &[], &[]), row(0, &[], &[], &[])]);
        assert_eq!(rows[1].width(), 1);
    }

    #[test]
    fn a_name_that_comes_twice_ends_no_lane_twice() {
        let rows = rows([("a", vec!["b", "b"]), ("b", vec!["a"]), ("a", vec![])]);
        assert_eq!(rows[0].to, [0]);
        assert_eq!(rows[2].from, [0]);
    }
}
