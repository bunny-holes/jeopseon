//! A unified diff of one file, line by line: what each line is, its number in the old and in the new text, and what it says.
//!
//! ```
//! use jeopseon_diff::{Kind, counts, lines};
//!
//! let diff = "@@ -1,2 +1,2 @@ fn main() {\n same\n-old\n+new\n";
//! let added = lines(diff).find(|line| line.kind == Kind::Added);
//! assert_eq!(added.map(|line| (line.new, line.text)), Some((Some(2), "new")));
//! assert_eq!(counts(diff).removed, 1);
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here, with no dependency and nothing kept but the two numbers it is at. It reads the hunks of one file:
//! the lines `---`, `+++` and `diff` before them are for whoever has several. A line that no diff has is taken for one that is the same in
//! both, as people paste them.

#![forbid(unsafe_code)]

/// What a line of a diff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Kind {
    /// The head of a hunk, `@@ -1,3 +1,4 @@`. Its text is the whole line.
    Hunk,
    /// A line that both texts have.
    Same,
    /// A line that only the new text has.
    Added,
    /// A line that only the old text has.
    Removed,
    /// Something the diff says of the line before, `\ No newline at end of file`, without its backslash.
    Note,
}

/// A line of a diff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Line<'a> {
    /// What it is.
    pub kind: Kind,
    /// Its number in the old text, from 1, when it is there.
    pub old: Option<u64>,
    /// Its number in the new text, from 1, when it is there.
    pub new: Option<u64>,
    /// Where it stands: the numbers that the next line of the old and of the new text have there, which are its own where it has one. No other
    /// line of a diff but a note has the same two and is of the same kind.
    pub at: (u64, u64),
    /// What it says, without the sign before it.
    pub text: &'a str,
}

/// How many lines a diff adds and removes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Counts {
    /// The lines that only the new text has.
    pub added: usize,
    /// The lines that only the old text has.
    pub removed: usize,
}

/// The lines of `diff`.
pub fn lines(diff: &str) -> impl Iterator<Item = Line<'_>> {
    let (mut old, mut new) = (0_u64, 0_u64);
    diff.lines().map(move |line| {
        let mut at = (old, new);
        let (kind, numbers, text) = if let Some((left, right)) = starts(line) {
            (old, new) = (left, right);
            at = (left, right);
            (Kind::Hunk, (None, None), line)
        } else if let Some(text) = line.strip_prefix('+') {
            new = new.saturating_add(1);
            (Kind::Added, (None, Some(new - 1)), text)
        } else if let Some(text) = line.strip_prefix('-') {
            old = old.saturating_add(1);
            (Kind::Removed, (Some(old - 1), None), text)
        } else if let Some(text) = line.strip_prefix('\\') {
            (Kind::Note, (None, None), text.trim_start())
        } else {
            (old, new) = (old.saturating_add(1), new.saturating_add(1));
            let text = line.strip_prefix(' ').unwrap_or(line);
            (Kind::Same, (Some(old - 1), Some(new - 1)), text)
        };
        Line {
            kind,
            old: numbers.0,
            new: numbers.1,
            at,
            text,
        }
    })
}

/// A row of a diff that shows the two texts beside each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Beside<'a> {
    /// The head of a hunk or a note, which is of neither.
    Across(Line<'a>),
    /// A line of the old text and the one of the new text beside it. A line that is the same is on both sides, and one that has none beside
    /// it is alone.
    Sides(Option<Line<'a>>, Option<Line<'a>>),
}

/// The rows of `diff` with the old text beside the new: of lines that were removed and added in one place the first is beside the first.
#[must_use]
pub fn beside(diff: &str) -> Vec<Beside<'_>> {
    let mut rows = Vec::new();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for line in lines(diff) {
        match line.kind {
            Kind::Removed if added.is_empty() => {
                removed.push(line);
                continue;
            }
            Kind::Added => {
                added.push(line);
                continue;
            }
            _ => {}
        }
        // What says that a text has no last line end stands between the two texts.
        if line.kind == Kind::Note && !(removed.is_empty() && added.is_empty()) {
            continue;
        }
        settle(&mut removed, &mut added, &mut rows);
        match line.kind {
            Kind::Removed => removed.push(line),
            Kind::Same => rows.push(Beside::Sides(Some(line), Some(line))),
            _ => rows.push(Beside::Across(line)),
        }
    }
    settle(&mut removed, &mut added, &mut rows);
    rows
}

/// Puts the lines `removed` and `added` in one place beside each other, and has none of them then.
fn settle<'a>(removed: &mut Vec<Line<'a>>, added: &mut Vec<Line<'a>>, rows: &mut Vec<Beside<'a>>) {
    let many = removed.len().max(added.len());
    rows.extend(
        (0..many).map(|at| Beside::Sides(removed.get(at).copied(), added.get(at).copied())),
    );
    removed.clear();
    added.clear();
}

/// How many lines `diff` adds and removes.
#[must_use]
pub fn counts(diff: &str) -> Counts {
    lines(diff).fold(Counts::default(), |mut counts, line| {
        counts.added += usize::from(line.kind == Kind::Added);
        counts.removed += usize::from(line.kind == Kind::Removed);
        counts
    })
}

/// Where a hunk starts in the old and in the new text, when `line` is the head of one: `@@ -1,3 +1,4 @@ fn main()`.
fn starts(line: &str) -> Option<(u64, u64)> {
    let ranges = line.strip_prefix("@@ -")?.split(" @@").next()?;
    let (old, new) = ranges.split_once(" +")?;
    let first = |range: &str| range.split(',').next()?.parse().ok();
    Some((first(old)?, first(new)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str =
        "@@ -2,3 +2,4 @@ fn main() {\n a\n-b\n+c\n+d\n e\n\\ No newline at end of file\n";

    #[test]
    fn each_line_has_its_numbers() {
        let shown: Vec<_> = lines(DIFF)
            .map(
                |Line {
                     kind,
                     old,
                     new,
                     at,
                     text,
                 }| (kind, old, new, at, text),
            )
            .collect();
        assert_eq!(
            shown,
            [
                (
                    Kind::Hunk,
                    None,
                    None,
                    (2, 2),
                    "@@ -2,3 +2,4 @@ fn main() {"
                ),
                (Kind::Same, Some(2), Some(2), (2, 2), "a"),
                (Kind::Removed, Some(3), None, (3, 3), "b"),
                (Kind::Added, None, Some(3), (4, 3), "c"),
                (Kind::Added, None, Some(4), (4, 4), "d"),
                (Kind::Same, Some(4), Some(5), (4, 5), "e"),
                (Kind::Note, None, None, (5, 6), "No newline at end of file"),
            ]
        );
    }

    #[test]
    fn the_texts_stand_beside_each_other() {
        let diff =
            "@@ -1,5 +1,5 @@\n a\n-b\n-c\n+d\n e\n+f\n-g\n\\ No newline at end of file\n+h\n";
        let text = |line: Option<Line<'_>>| line.map_or("", |line| line.text).to_owned();
        let shown: Vec<_> = beside(diff)
            .into_iter()
            .map(|row| match row {
                Beside::Across(line) => (line.text.to_owned(), String::new()),
                Beside::Sides(old, new) => (text(old), text(new)),
            })
            .collect();
        let shown: Vec<_> = shown.iter().map(|(old, new)| (&**old, &**new)).collect();
        assert_eq!(
            shown,
            [
                ("@@ -1,5 +1,5 @@", ""),
                ("a", "a"),
                ("b", "d"),
                ("c", ""),
                ("e", "e"),
                ("", "f"),
                ("g", "h")
            ]
        );
        assert_eq!(beside(""), []);
    }

    #[test]
    fn lines_are_counted_by_what_they_are() {
        let told = counts(DIFF);
        assert_eq!((told.added, told.removed), (2, 1));
        assert_eq!(counts(""), Counts::default());
    }

    #[test]
    fn the_head_of_a_hunk_may_leave_out_a_length() {
        assert_eq!(starts("@@ -1 +1 @@"), Some((1, 1)));
        assert_eq!(starts("@@ -0,0 +1,9 @@"), Some((0, 1)));
        assert_eq!(starts("@@@ -1 -1 +1 @@@"), None);
    }

    #[test]
    fn numbers_from_outside_do_not_overflow() {
        let last = u64::MAX;
        let diff = format!("@@ -{last} +{last} @@\n a\n+b\n");
        assert_eq!(lines(&diff).count(), 3);
    }
}
