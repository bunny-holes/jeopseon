//! Ported from libyaml 0.2.5 (`src/emitter.c`; MIT, Copyright (c) 2017-2020 Ingy döt Net, Copyright (c) 2006-2016
//! Kirill Simonov), as much of its emitter as Psych needs for a document without anchors: collections in block style
//! and scalars. `libyaml-safer` has an emitter too, but it writes characters beyond U+FFFF as they are, which libyaml
//! takes for unprintable.

use std::fmt::Write as _;

/// The style a scalar is wanted in. The text and the place decide whether it can be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Style {
    Plain,
    SingleQuoted,
    DoubleQuoted,
    Literal,
}

/// Where a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The document itself, or an item of a sequence.
    Item,
    /// The value of a key.
    Value,
    Key,
}

/// A scalar with what it says of its type.
#[derive(Debug, Clone, Copy)]
pub(super) struct Scalar<'a> {
    pub(super) text: &'a str,
    pub(super) tag: Option<&'a str>,
    /// Whether a reader takes it for what it is when it is quoted. If not, it gets the tag `!`.
    pub(super) quotable: bool,
    pub(super) style: Style,
}

/// How far a level is indented.
const INDENT: usize = 2;
/// The column after which a line is broken at the next space.
const WIDTH: usize = 80;
/// The longest key that is written before its colon without `?`, in bytes.
const SIMPLE_KEY: usize = 128;

#[derive(Default)]
pub(super) struct Emitter {
    output: String,
    /// The indentation of the collection that is being written; none outside of the first.
    indent: Option<usize>,
    column: usize,
    /// Whether the last character was a space, or as good as one.
    whitespace: bool,
    /// Whether there is nothing but indentation and indicators on the line.
    indention: bool,
    /// Whether the last scalar kept its last line breaks, so that the document needs an explicit end.
    open_ended: bool,
}

impl Emitter {
    pub(super) fn begin(&mut self) {
        self.indicator("---", false, false, false);
    }

    /// Ends the document and gives the text.
    pub(super) fn end(mut self) -> String {
        self.write_indent();
        if self.open_ended {
            self.indicator("...", true, false, false);
            self.write_indent();
        }
        self.output
    }

    /// An empty collection: `[]` or `{}`.
    pub(super) fn empty(&mut self, open: &str, close: &str) {
        self.indicator(open, true, true, false);
        self.indicator(close, false, false, false);
    }

    /// Goes into a sequence, and gives what [`Self::leave`] needs.
    pub(super) fn enter_sequence(&mut self, place: Place) -> Option<usize> {
        // A sequence that is a value is not indented more than its key.
        let indentless = place == Place::Value && !self.indention;
        self.deepen(if indentless { 0 } else { INDENT }, 0)
    }

    pub(super) fn enter_mapping(&mut self) -> Option<usize> {
        self.deepen(INDENT, 0)
    }

    pub(super) fn leave(&mut self, outside: Option<usize>) {
        self.indent = outside;
    }

    pub(super) fn item(&mut self) {
        self.write_indent();
        self.indicator("-", true, false, true);
    }

    /// A key and its colon.
    pub(super) fn key(&mut self, key: Scalar<'_>) {
        self.write_indent();
        let tag = key.tag.map_or(0, str::len);
        if key.text.contains(is_break) || key.text.len() + tag > SIMPLE_KEY {
            self.indicator("?", true, false, true);
            self.scalar(key, Place::Value);
            self.write_indent();
            self.indicator(":", true, false, true);
        } else {
            self.scalar(key, Place::Key);
            self.indicator(":", false, false, false);
        }
    }

    pub(super) fn scalar(&mut self, scalar: Scalar<'_>, place: Place) {
        let text = scalar.text;
        let is_key = place == Place::Key;
        let style = allowed(text, scalar.style, is_key);
        if let Some(tag) = scalar.tag {
            self.tag(tag);
        } else if !scalar.quotable && style != Style::Plain {
            self.tag("!");
        }
        let outside = self.deepen(INDENT, INDENT);
        match style {
            Style::Plain => self.plain(text, !is_key),
            Style::SingleQuoted => self.single_quoted(text, !is_key),
            Style::DoubleQuoted => self.double_quoted(text, !is_key),
            Style::Literal => self.literal(text),
        }
        self.indent = outside;
    }

    fn deepen(&mut self, by: usize, first: usize) -> Option<usize> {
        self.indent
            .replace(self.indent.map_or(first, |indent| indent + by))
    }

    fn put(&mut self, c: char) {
        self.output.push(c);
        self.column += 1;
    }

    fn put_break(&mut self, c: char) {
        self.output.push(c);
        self.column = 0;
    }

    fn indicator(&mut self, text: &str, spaced: bool, whitespace: bool, indention: bool) {
        if spaced && !self.whitespace {
            self.put(' ');
        }
        for c in text.chars() {
            self.put(c);
        }
        self.whitespace = whitespace;
        self.indention &= indention;
    }

    fn write_indent(&mut self) {
        let indent = self.indent.unwrap_or(0);
        if !self.indention || self.column > indent || (self.column == indent && !self.whitespace) {
            self.put_break('\n');
        }
        while self.column < indent {
            self.put(' ');
        }
        self.whitespace = true;
        self.indention = true;
    }

    pub(super) fn tag(&mut self, tag: &str) {
        self.indicator(tag, true, false, false);
        self.indention = false;
    }

    fn plain(&mut self, text: &str, breakable: bool) {
        if !self.whitespace && !text.is_empty() {
            self.put(' ');
        }
        let mut after_space = false;
        for (at, c) in text.char_indices() {
            if c == ' ' {
                let more = text[at + 1..].starts_with(' ');
                if breakable && !after_space && self.column > WIDTH && !more {
                    self.write_indent();
                } else {
                    self.put(c);
                }
                after_space = true;
            } else {
                self.put(c);
                self.indention = false;
                after_space = false;
            }
        }
        self.whitespace = false;
        self.indention = false;
    }

    fn single_quoted(&mut self, text: &str, breakable: bool) {
        self.indicator("'", true, false, false);
        let mut after_space = false;
        let mut after_break = false;
        for (at, c) in text.char_indices() {
            if c == ' ' {
                let rest = &text[at + 1..];
                let inside = at > 0 && !rest.is_empty() && !rest.starts_with(' ');
                if breakable && !after_space && self.column > WIDTH && inside {
                    self.write_indent();
                } else {
                    self.put(c);
                }
                after_space = true;
            } else if is_break(c) {
                if !after_break && c == '\n' {
                    self.put_break('\n');
                }
                self.put_break(c);
                self.indention = true;
                after_break = true;
            } else {
                if after_break {
                    self.write_indent();
                }
                if c == '\'' {
                    self.put(c);
                }
                self.put(c);
                self.indention = false;
                after_space = false;
                after_break = false;
            }
        }
        if after_break {
            self.write_indent();
        }
        self.indicator("'", false, false, false);
        self.indention = false;
    }

    fn double_quoted(&mut self, text: &str, breakable: bool) {
        self.indicator("\"", true, false, false);
        let mut after_space = false;
        for (at, c) in text.char_indices() {
            if c == ' ' {
                let rest = &text[at + 1..];
                if breakable && !after_space && self.column > WIDTH && at > 0 && !rest.is_empty() {
                    self.write_indent();
                    if rest.starts_with(' ') {
                        self.put('\\');
                    }
                } else {
                    self.put(c);
                }
                after_space = true;
                continue;
            }
            after_space = false;
            if is_printable(c) && !is_break(c) && !matches!(c, '"' | '\\') {
                self.put(c);
            } else {
                let start = self.output.len();
                escape(c, &mut self.output);
                self.column += self.output.len() - start;
            }
        }
        self.indicator("\"", false, false, false);
        self.indention = false;
    }

    fn literal(&mut self, text: &str) {
        self.indicator("|", true, false, false);
        if text.starts_with(|c| c == ' ' || is_break(c)) {
            self.indicator("2", false, false, false);
        }
        self.open_ended = false;
        let mut last = text.chars().rev();
        if !last.next().is_some_and(is_break) {
            self.indicator("-", false, false, false);
        } else if last.next().is_none_or(is_break) {
            self.indicator("+", false, false, false);
            self.open_ended = true;
        }
        self.put_break('\n');
        self.indention = true;
        self.whitespace = true;
        let mut after_break = true;
        for c in text.chars() {
            if is_break(c) {
                self.put_break(c);
                self.indention = true;
                after_break = true;
            } else {
                if after_break {
                    self.write_indent();
                }
                self.put(c);
                self.indention = false;
                after_break = false;
            }
        }
    }
}

/// The style nearest to the wanted one that can hold a text (`yaml_emitter_analyze_scalar`,
/// `yaml_emitter_select_scalar_style`).
fn allowed(text: &str, wanted: Style, is_key: bool) -> Style {
    let is_space = |c: char| c == ' ';
    let pairs = || text.chars().zip(text.chars().skip(1));
    let breaks = text.contains(is_break);
    let special =
        !text.chars().all(is_printable) || pairs().any(|(a, b)| is_space(a) && is_break(b));
    let indented = pairs().any(|(a, b)| is_break(a) && is_space(b));
    let trailing_space = text.ends_with(' ');

    let plain = !(special
        || breaks
        || trailing_space
        || text.starts_with(' ')
        || has_indicators(text)
        || (text.is_empty() && is_key));
    let single = !(special || indented);
    let literal = !(special || trailing_space || is_key || text.is_empty());
    match wanted {
        _ if is_key && breaks => Style::DoubleQuoted,
        Style::Plain if plain => Style::Plain,
        Style::Plain | Style::SingleQuoted if single => Style::SingleQuoted,
        Style::Literal if literal => Style::Literal,
        _ => Style::DoubleQuoted,
    }
}

/// Whether a text has something that means more than itself outside of quotes.
fn has_indicators(text: &str) -> bool {
    if text.starts_with("---") || text.starts_with("...") {
        return true;
    }
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let ends = chars.peek().is_none_or(|next| is_blank_or_break(*next));
        let indicator = match (c, before) {
            (':', _) | ('?' | '-', None) => ends,
            ('#', Some(before)) => is_blank_or_break(before),
            (_, None) => "#,[]{}&*!|>'\"%@`".contains(c),
            _ => false,
        };
        if indicator {
            return true;
        }
        before = Some(c);
    }
    false
}

fn is_blank_or_break(c: char) -> bool {
    matches!(c, ' ' | '\t') || is_break(c)
}

pub(super) fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What libyaml writes as it is: nothing that takes four bytes.
fn is_printable(c: char) -> bool {
    matches!(c, '\n' | ' '..='~' | '\u{A0}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}')
        && c != '\u{FEFF}'
}

fn escape(c: char, output: &mut String) {
    let short = match c {
        '\0' => '0',
        '\x07' => 'a',
        '\x08' => 'b',
        '\t' => 't',
        '\n' => 'n',
        '\x0B' => 'v',
        '\x0C' => 'f',
        '\r' => 'r',
        '\x1B' => 'e',
        '"' | '\\' => c,
        '\u{85}' => 'N',
        '\u{A0}' => '_',
        '\u{2028}' => 'L',
        '\u{2029}' => 'P',
        _ => {
            let code = u32::from(c);
            // Writing to a string cannot fail.
            let _ = match code {
                ..=0xFF => write!(output, "\\x{code:02X}"),
                0x100..=0xFFFF => write!(output, "\\u{code:04X}"),
                _ => write!(output, "\\U{code:08X}"),
            };
            return;
        }
    };
    output.extend(['\\', short]);
}
