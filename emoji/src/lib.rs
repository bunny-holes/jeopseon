//! Emoji by the names people write between colons, such as `:smile:`, and where a text has them, as the Ruby gems
//! `tanuki_emoji` 0.13.0 and `unicode-emoji` 4.0.4 have it.
//!
//! - [`Emoji::named`] gives the emoji of a name, [`Emoji::of`] what is known of one written as itself.
//! - [`find`] finds the emoji in a text.
//!
//! ```
//! use jeopseon_emoji::{Emoji, find};
//!
//! let smile = Emoji::named("smile").expect("it is in the index");
//! assert_eq!((smile.text, smile.description), ("😄", "grinning face with smiling eyes"));
//!
//! let text = "done 👍🏽!";
//! let found: Vec<_> = find(text).map(|place| Emoji::of(&text[place]).map(|emoji| emoji.name)).collect();
//! assert_eq!(found, [Some("thumbsup_tone3")]);
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here around two pieces of data: the index of `tanuki_emoji`, 3782 emoji with their
//! names (`data/emoji.tsv`), and the pattern with which `unicode-emoji` finds one (`data/emoji.regex`), made of
//! Unicode's data. The pattern runs on `fancy-regex`, whose types are not in this crate's API. Nothing here can fail,
//! so there is no error type.
//!
//! Names are those of that index: most are the ones people know from chats and code hosting, but they are no standard.
//! Finding `:name:` in a text, and the picture or the element an emoji is shown with, are the app's.

#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::{Regex, RegexInput};

/// An emoji of the index.
#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Emoji {
    /// The emoji itself, in the form a text should have it.
    pub text: &'static str,
    /// Its main name, without colons: `thumbsup`.
    pub name: &'static str,
    /// The version of Unicode it is of, such as `6.0`.
    pub version: &'static str,
    /// What it shows, in English.
    pub description: &'static str,
}

struct Index {
    all: Vec<Emoji>,
    names: HashMap<&'static str, usize>,
    forms: HashMap<&'static str, usize>,
}

/// On each line of the data: the emoji, its name, its version, what it shows, its other names, its other forms.
static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut index = Index {
        all: Vec::new(),
        names: HashMap::new(),
        forms: HashMap::new(),
    };
    for (at, line) in include_str!("../data/emoji.tsv").lines().enumerate() {
        let mut parts = line.split('\t');
        let mut part = || parts.next().unwrap_or_default();
        let (text, name, version, description) = (part(), part(), part(), part());
        let names = part().split_terminator(' ').chain([name]);
        index.names.extend(names.map(|name| (name, at)));
        let forms = part().split_terminator(' ').chain([text]);
        index.forms.extend(forms.map(|form| (form, at)));
        index.all.push(Emoji {
            text,
            name,
            version,
            description,
        });
    }
    index
});

static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(include_str!("../data/emoji.regex")).expect("the pattern is data that compiles")
});

impl Emoji {
    /// The emoji of a name, its main one or another, written without colons.
    #[must_use]
    pub fn named(name: &str) -> Option<&'static Self> {
        INDEX.names.get(name).map(|&at| &INDEX.all[at])
    }

    /// The emoji this text is, in its main form or another, such as one without the character that asks for a picture.
    /// `None` for a text that is anything else, and for an emoji the index does not have.
    #[must_use]
    pub fn of(text: &str) -> Option<&'static Self> {
        INDEX.forms.get(text).map(|&at| &INDEX.all[at])
    }
}

/// The places of the emoji in a text, in bytes, one after another. What counts is what the pattern `unicode-emoji`
/// calls `REGEX_VALID_INCLUDE_TEXT` takes: every valid emoji, also one the index does not have, and characters that are
/// shown as text unless told otherwise, such as `©` and `™`. A digit is one only before the characters that make it a
/// key.
pub fn find(text: &str) -> impl Iterator<Item = Range<usize>> {
    let mut from = 0;
    std::iter::from_fn(move || {
        let found = next(text, from)?;
        from = found.end;
        Some(found)
    })
}

/// The first emoji from a place on. The pattern is slow, so it is tried only at what can begin one.
fn next(text: &str, from: usize) -> Option<Range<usize>> {
    let begins = |c: char| {
        matches!(c, '#' | '*' | '0'..='9' | '\u{a9}' | '\u{ae}' | '\u{200d}'..='\u{33ff}')
            || c >= '\u{1f000}'
    };
    text[from..].match_indices(begins).find_map(|(at, _)| {
        let here = RegexInput::new(text).from_pos(from + at).anchored(true);
        let found = PATTERN.find_input(here).ok()??;
        Some(found.start()..found.end())
    })
}
