//! YAML 1.1 as Ruby reads and writes it: what `YAML.safe_load` and `to_yaml` of Psych 5.1.2 on libyaml 0.2.5 give.
//!
//! - [`read`] makes a [`Value`] of the first document of a text. YAML 1.1 has its surprises, and Psych its own: `yes` is
//!   true, `012` is ten, `1:30` is 5400, `:name` is a symbol and `<<` merges a mapping into another. A text Psych refuses
//!   is refused, and [`Error`] says why in its words.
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
//! [`libyaml-safer`](https://crates.io/crates/libyaml-safer) is a Rust implementation: libyaml's scanner and
//! parser in safe Rust, with no C library. What Psych makes of what it reads, and the writing, are a Rust implementation written here, ported from Psych
//! and from libyaml's emitter (both MIT; each file names its origin). None of the wrapped crate's types is in this crate's API.
//!
//! # What is not here
//!
//! - `!!binary`, `!omap`, and numbers of more than 2000 digits are [`Error::Unsupported`]: Psych reads them.
//! - Collections go into one another 128 deep at most, those that aliases put there among them; deeper is
//!   [`Error::TooDeep`]. Psych goes as deep as Ruby's stack does.
//! - A tagged value and a collection as a key are read, and not written.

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

/// What [`read`] allows beside what every document may have.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Each tag with its class.
    tags: HashMap<Arc<str>, Arc<str>>,
}

impl Options {
    /// Allows no tag of the app's.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows a tag, such as `!name`, on a scalar, a sequence or a mapping, as `Psych.add_tag` does: it is read as
    /// [`Value::Tagged`]. The class is the name of what it stands for, which [`Value::inspect`] shows. A tag given again
    /// takes the new class.
    #[must_use]
    pub fn tag(mut self, tag: &str, class: &str) -> Self {
        self.tags.insert(tag.into(), class.into());
        self
    }
}

/// Why a text is not read, or a value not written.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The text is not YAML. Says why and where, in the words of `Psych::SyntaxError`.
    #[error("{0}")]
    Syntax(String),
    /// The text is YAML with something that is not allowed: a class, such as a date, or an alias of nothing. Says what, in
    /// the words of Psych.
    #[error("{0}")]
    Disallowed(String),
    /// The text has something in the form of a number that is none, for which Ruby raises an `ArgumentError`.
    #[error("invalid value for a number")]
    Number,
    /// The text has collections in one another without end, or deeper than is read.
    #[error("collections too deep in one another")]
    TooDeep,
    /// Psych can do it, and this crate cannot. Says what.
    #[error("not supported: {0}")]
    Unsupported(String),
}
