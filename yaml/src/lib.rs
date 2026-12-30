//! YAML 1.1 as Ruby reads and writes it: what `YAML.safe_load` and `to_yaml` of Psych 5.1.2 on libyaml 0.2.5 give.
//!
//! - [`read`] makes a [`Value`] of the first document of a text. YAML 1.1 has its surprises, and Psych its own: `yes`
//!   is true, `012` is ten, `1:30` is 5400, `:name` is a symbol and `<<` merges a mapping into another. A text Psych
//!   refuses is refused, and [`Error`] says why in its words.
//! - [`write()`] makes the text of a [`Value`], with the quotes, styles and line breaks of Psych.
//! - [`Options`] allows tags of the app; no other class is allowed but symbols.
//!
//! ```
//! use jeopseon_yaml::{Options, Value, read, write};
//!
//! let options = Options::new().tag("!file", "Example::File");
//! let value = read("on: yes\nat: 1:30\nfrom: !file a.txt\n", &options)?;
//! let hash = value.as_hash().expect("the text is a mapping");
//!
//! assert_eq!(hash.at(&Value::Bool(true)), Some(&Value::Bool(true)));
//! assert_eq!(hash.at(&Value::str("at")), Some(&Value::Int(5400)));
//! let Some(Value::Tagged(file)) = hash.at(&Value::str("from")) else {
//!     panic!("the tag is allowed");
//! };
//! assert_eq!(file.scalar.as_deref(), Some("a.txt"));
//!
//! assert_eq!(write(&Value::array(vec!["yes".into(), "no way".into()]))?, "---\n- 'yes'\n- no way\n");
//! # Ok::<(), jeopseon_yaml::Error>(())
//! ```
//!
//! # What it wraps
//!
//! [`libyaml-safer`](https://crates.io/crates/libyaml-safer) is a Rust implementation: libyaml's scanner and parser in
//! safe Rust, with no C library. What Psych makes of what it reads, and the writing, are a Rust implementation written
//! here, ported from Psych and from libyaml's emitter (both MIT; each file names its origin). None of the wrapped
//! crate's types is in this crate's API.
//!
//! # Whom it is for
//!
//! An app that must read a file as a Ruby program does, or write one a Ruby program is to find unchanged. It is not a
//! reader of YAML 1.2, where `yes` is a text and `012` is twelve: an app with files of its own takes another crate.
//!
//! # What is not here
//!
//! - `!!binary`, `!omap`, and numbers of more than 2000 digits are [`Error::Unsupported`]: Psych reads them.
//! - A text may grow only as far as [`Options::max_size`] and [`Options::max_depth`] say. Psych has no such limits.
//! - A tagged value is read, and written only when it is a mapping. A collection as a key is read, and not written.

#![forbid(unsafe_code)]

mod emit;
mod read;
mod scalar;
mod value;
mod write;

use std::collections::HashMap;
use std::sync::Arc;

pub use read::read;
pub use value::{Hash, Tagged, Value, float};
pub use write::write;

/// What [`read`] allows: tags of the app, and how far a document may go.
#[derive(Debug, Clone)]
pub struct Options {
    /// Each tag with its class.
    tags: HashMap<Arc<str>, Arc<str>>,
    max_size: usize,
    max_depth: usize,
    dates_as_text: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            tags: HashMap::new(),
            max_size: 64 << 20,
            max_depth: Self::DEEPEST,
            dates_as_text: false,
        }
    }
}

impl Options {
    /// The deepest a document may go, whatever the app asks: a value is walked and dropped by recursion.
    const DEEPEST: usize = 128;

    /// No tag of the app's, a size of 64 MiB at most, and a depth of 128.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows a tag, such as `!name`, on a scalar, a sequence or a mapping, as `Psych.add_tag` does: it is read as
    /// [`Value::Tagged`]. The class is the name of what it stands for, which [`Value::inspect`] shows. A tag given
    /// again takes the new class.
    #[must_use]
    pub fn tag(mut self, tag: &str, class: &str) -> Self {
        self.tags.insert(tag.into(), class.into());
        self
    }

    /// The largest a document may be, in bytes, about as it would take in memory with every alias written out: 64 for
    /// each value and key, and the bytes of the text of each scalar. What an alias or `<<` stands for counts each time,
    /// so a small text cannot unfold into a large value. More is [`Error::TooLarge`].
    #[must_use]
    pub fn max_size(mut self, bytes: usize) -> Self {
        self.max_size = bytes;
        self
    }

    /// Reads a date or a time that is written plain as the text it is: [`Value::Str`]. Psych makes a `Date` or a `Time` of
    /// it, which is not allowed otherwise.
    #[must_use]
    pub fn dates_as_text(mut self) -> Self {
        self.dates_as_text = true;
        self
    }

    /// How many collections there may be in one another, those that aliases put there among them. `[[]]` has two. More
    /// is [`Error::TooDeep`]. At most 128, whatever is asked.
    #[must_use]
    pub fn max_depth(mut self, collections: usize) -> Self {
        self.max_depth = collections.min(Self::DEEPEST);
        self
    }
}

/// Why a text is not read, or a value not written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The text is not YAML. It is shown as `Psych::SyntaxError` shows it for a text with no file name:
    /// `(<unknown>): did not find expected key while parsing a block mapping at line 1 column 3`.
    #[error("(<unknown>): {problem}{} at line {line} column {column}", after_space(context.as_deref()))]
    Syntax {
        /// What is wrong, in libyaml's words.
        problem: String,
        /// What was being read, in libyaml's words, when it says so.
        context: Option<String>,
        /// The line Psych names, from 1: where what was being read began, which may be before the problem, or 1 when
        /// libyaml names no such place.
        line: u64,
        /// The column Psych names, from 1, in characters.
        column: u64,
    },
    /// The text is YAML with something that is not allowed: a class, such as a date, or an alias of nothing. Says what,
    /// in the words of Psych.
    #[error("{0}")]
    Disallowed(String),
    /// The text has something in the form of a number that is none, for which Ruby raises an `ArgumentError`.
    #[error("invalid value for a number")]
    Number,
    /// The text has collections in one another without end, or deeper than [`Options::max_depth`].
    #[error("collections too deep in one another")]
    TooDeep,
    /// The text grows to more than [`Options::max_size`].
    #[error("the document grows too large")]
    TooLarge,
    /// Psych can do it, and this crate cannot. Says what.
    #[error("not supported: {0}")]
    Unsupported(String),
}

fn after_space(context: Option<&str>) -> String {
    context.map_or_else(String::new, |context| format!(" {context}"))
}
