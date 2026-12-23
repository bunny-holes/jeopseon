//! Code as tokens to color, as the Ruby gem Rouge 5.1.0 cuts it: its 234 languages, their names and the CSS classes of
//! their tokens, which are those of Pygments.
//!
//! [`Language::named`] finds a language by the name people write after a code fence, and [`Language::lex`] cuts code
//! into [`Token`]s. The HTML around them, and the colors, are the app's.
//!
//! ```
//! use jeopseon_highlight::Language;
//!
//! let ruby = Language::named("rb").expect("Rouge knows it");
//! assert_eq!(ruby.tag(), "ruby");
//!
//! let tokens = ruby.lex("def a # b", None)?;
//! let shown: Vec<_> = tokens.iter().map(|token| (token.class, token.text.as_str())).collect();
//! assert_eq!(shown, [("k", "def"), ("", " "), ("nf", "a"), ("", " "), ("c1", "# b")]);
//! # Ok::<(), jeopseon_highlight::Error>(())
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here: Rouge's lexers are data (`data/rouge.jsonl`), their patterns, their states and
//! the blocks of Ruby in them as trees, and this crate runs them, with as much Ruby as they use. The patterns run on
//! `regex-automata`, and those with lookaround or references back on `fancy-regex`. None of their types is in this
//! crate's API. The data is compiled in, about 1.5 MB.
//!
//! # What is not here
//!
//! - Guessing the language from a file's name or its text. A block of code inside a text whose language Rouge would
//!   guess is [`Error::Unsupported`], unless nothing about it looks like any.
//! - What a few lexers ask of Ruby: code in `addmusick`, `j`, `openedge`, `rocq` and `wollok` may be, and in `escape`
//!   always is, [`Error::Unsupported`]. The app shows it plain.
//! - Rouge's options for a lexer, such as the prompt of `console`.
//!
//! # Code from outside
//!
//! Some lexers take time that grows faster than the code. [`Language::lex`] takes the moment to stop at; an app that
//! colors what others wrote gives one, and bounds the length of the code.

#![forbid(unsafe_code)]

mod console;
mod interpret;
mod pattern;
mod value;

use std::time::Instant;

use console::Console;
use interpret::{Lexer, Out, Stop};

/// A kind of token by its CSS class.
type Class = &'static str;

/// A language Rouge has a lexer for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Language(Class);

impl Language {
    /// The language of a name: the tag of a lexer, such as `ruby`, or another of its names, such as `rb`. Names are in
    /// lower case. `None` for a name Rouge does not know.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        interpret::tag(name).map(Self)
    }

    /// The main name of its lexer.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        self.0
    }

    /// Cuts code into tokens. Together their texts are the code, and no two of one class stand side by side. What the
    /// language has no rule for is a token of the class `err`.
    ///
    /// At `until` it stops with [`Error::Late`], a little later if it is at one long pattern then. `None` lets it end.
    ///
    /// # Errors
    ///
    /// [`Error::Failed`] when Rouge's own lexer raises an error at this code, [`Error::Unsupported`] when the lexer
    /// needs what this crate does not have, and [`Error::Late`].
    pub fn lex(self, code: &str, until: Option<Instant>) -> Result<Vec<Token>, Error> {
        let out = Out::default();
        out.borrow_mut().until = until;
        let lexed = match self.0 {
            "plaintext" => {
                out.borrow_mut().push("", code);
                Ok(())
            }
            "console" | "irb" => Console::new(self.0, &out).and_then(|console| console.lex(code)),
            tag => Lexer::new(tag, &out).and_then(|lexer| lexer.lex(code)),
        };
        match lexed {
            Ok(()) => Ok(std::mem::take(&mut out.borrow_mut().all)),
            Err(Stop::Raise) => Err(Error::Failed),
            Err(Stop::Late) => Err(Error::Late),
            Err(_) => Err(Error::Unsupported(self.0)),
        }
    }
}

/// A piece of code of one kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Its CSS class in Rouge's and Pygments' style sheets, such as `k` for a keyword or `s2` for a string in double
    /// quotes. Empty for plain text.
    pub class: &'static str,
    /// The code itself.
    pub text: String,
}

/// Why code is not cut into tokens. The app can show it plain.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// Rouge's lexer raises an error at this code.
    #[error("the lexer fails at this code")]
    Failed,
    /// The lexer of this tag needs something of Rouge or Ruby that this crate does not have.
    #[error("not supported: this code in {0}")]
    Unsupported(&'static str),
    /// The moment to stop at came first.
    #[error("no time left")]
    Late,
}

/// Code as tokens. Two of a class side by side are one.
#[derive(Debug, Default)]
struct Tokens {
    all: Vec<Token>,
    /// When all lexers together have to stop.
    until: Option<Instant>,
}

impl Tokens {
    fn push(&mut self, class: Class, text: &str) {
        if text.is_empty() {
            return;
        }
        match self.all.last_mut() {
            Some(last) if last.class == class => last.text.push_str(text),
            _ => self.all.push(Token {
                class,
                text: text.to_owned(),
            }),
        }
    }
}

/// `String#strip`: without the ASCII space at both ends.
fn strip(text: &str) -> &str {
    text.trim_matches(['\0', '\t', '\n', '\x0b', '\x0c', '\r', ' '])
}
