//! Ported from Psych 5.1.2 (`lib/psych/visitors/to_ruby.rb`; MIT, Copyright 2009 Aaron Patterson, et al.): the first
//! document of a text as `YAML.safe_load` gives it, with symbols and the tags the app allows.

use std::collections::HashMap;
use std::io::{BufReader, Chain, Read as _};
use std::sync::Arc;

use libyaml_safer::{Encoding, ErrorKind, EventData, Parser, ScalarStyle};

use super::scalar::{Scalar, scan};
use super::value::{Hash, Tagged, Value};
use super::{Error, Options};

/// How many collections in one another are read, those that aliases put there among them. So a value can be walked and
/// dropped by recursion.
const MAX_DEPTH: usize = 128;

/// How much of a text libyaml looks at before it reads on: a character it does not allow is an error as soon as it is there.
const BUFFER: usize = 16384;

/// The characters that end a line.
const BREAKS: [char; 5] = ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'];

/// Reads the first document of a text, as `YAML.safe_load` with aliases and symbols allowed. A text with none is
/// [`Value::Nil`]; what comes after the first document is not read.
///
/// A collection that aliases repeat is shared, so the value takes little memory. Written out or walked, it can be far
/// larger than the text: an app that reads a text it does not trust bounds that itself.
///
/// # Errors
///
/// [`Error::Syntax`] when the text is no YAML, [`Error::Disallowed`], [`Error::Number`] or [`Error::TooDeep`] when it is
/// YAML that is not taken, and [`Error::Unsupported`] for what Psych reads and this crate does not.
pub fn read(text: &str, options: &Options) -> Result<Value, Error> {
    let mut parser = Parser::new();
    parser.set_encoding(Encoding::Utf8);
    let ended = text.ends_with(BREAKS) || text.is_empty();
    let rest: &[u8] = if ended { b"" } else { b"\n" };
    parser.set_input(BufReader::with_capacity(
        BUFFER,
        text.as_bytes().chain(rest),
    ));
    let mut reader = Reader {
        parser,
        text,
        options,
        added: !ended,
        anchors: HashMap::new(),
        opened: 0,
        error: None,
    };
    let value = reader.document()?;
    match reader.error {
        Some(error) => Err(error),
        None => Ok(value),
    }
}

struct Reader<'a> {
    parser: Parser<BufReader<Chain<&'a [u8], &'a [u8]>>>,
    text: &'a str,
    options: &'a Options,
    /// Whether a line break was added to the end of the text: `libyaml-safer` panics on a block scalar that ends without one.
    added: bool,
    anchors: HashMap<String, Anchor>,
    /// How many collections with an anchor there were.
    opened: usize,
    /// The first thing in the document that is not allowed. The whole document has to be YAML before that counts.
    error: Option<Error>,
}

enum Anchor {
    /// A collection that has not ended.
    Open(usize),
    /// A value and its height.
    Value(Value, usize),
}

/// A value, and what Psych knows of it when it is the value of `<<`.
struct Node {
    value: Value,
    /// How many collections there are in one another, this one among them.
    height: usize,
    kind: Kind,
    /// Whether it says to be a string: `<<` is then a key like any other.
    is_str: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Scalar,
    Sequence,
    MappingOrAlias,
}

/// What a tag makes of a collection.
enum Made {
    Plain,
    Tagged(Tag),
}

/// A tag the app allows, and the class it stands for.
#[derive(Clone)]
struct Tag {
    name: Arc<str>,
    class: Arc<str>,
}

impl Tag {
    fn value(self, scalar: Option<Arc<str>>, seq: Vec<Value>, map: Hash) -> Value {
        Value::Tagged(Arc::new(Tagged {
            tag: self.name,
            class: self.class,
            scalar,
            seq,
            map,
        }))
    }
}

impl Reader<'_> {
    fn document(&mut self) -> Result<Value, Error> {
        loop {
            match self.next()? {
                EventData::StreamEnd => return Ok(Value::Nil),
                EventData::DocumentStart { .. } => break,
                _ => {}
            }
        }
        let event = self.next()?;
        let node = self.node(event, 0)?;
        // What is after the document is not looked at, but its end is.
        self.next()?;
        Ok(node.map_or(Value::Nil, |node| node.value))
    }

    fn next(&mut self) -> Result<EventData, Error> {
        let mut event = self
            .parser
            .parse()
            .map_err(|error| self.syntax_error(&error))?;
        if let EventData::Scalar {
            value,
            style: ScalarStyle::Literal | ScalarStyle::Folded,
            ..
        } = &mut event.data
            && self.added
            && reaches(event.end_mark.index, self.text.len() + 1)
        {
            let start = usize::try_from(event.start_mark.index).unwrap_or(0);
            self.without_added_break(start, value);
        }
        Ok(event.data)
    }

    /// Takes the line break added to the text out of the block scalar at its end, where it got into it.
    fn without_added_break(&mut self, start: usize, value: &mut String) {
        let last_line = self.text.rsplit(BREAKS).next().unwrap_or("");
        let block = self.text.get(start..).unwrap_or("");
        let (header, lines) = block.split_once('\n').unwrap_or((block, ""));
        let header = header.split('#').next().unwrap_or("");
        let spaces = |line: &str| line.len() - line.trim_start_matches(' ').len();
        let is_content = if last_line.trim_start_matches(' ').is_empty() {
            // Spaces are content where they go on after the indentation of the first line that has more.
            if header.contains(|c: char| c.is_ascii_digit()) {
                self.fail(Error::Unsupported("YAML that ends in spaces".to_owned()));
            }
            lines
                .split('\n')
                .find(|line| !line.trim_start_matches(' ').is_empty())
                .is_some_and(|line| spaces(last_line) > spaces(line))
        } else {
            true
        };
        if (is_content || header.contains('+')) && value.ends_with('\n') {
            value.pop();
        }
    }

    /// An error of libyaml in the words of `Psych::SyntaxError`. It gives the place of the context, not that of the problem.
    fn syntax_error(&self, error: &libyaml_safer::Error) -> Error {
        let place = match error.kind() {
            // Without a context the scanner gives the same place for both.
            ErrorKind::Scanner => error.context_mark().or_else(|| error.problem_mark()),
            _ => error.context_mark(),
        };
        let (line, column) = place.map_or((0, 0), |mark| (mark.line, mark.column));
        let mut problem = error.problem();
        let mut context = error.context().unwrap_or("");
        let is_double_quoted = place.is_some_and(|mark| {
            usize::try_from(mark.index).is_ok_and(|at| self.text.as_bytes().get(at) == Some(&b'"'))
        });
        if self.added
            && is_double_quoted
            && problem == "found unexpected end of stream"
            && self
                .text
                .bytes()
                .rev()
                .take_while(|byte| *byte == b'\\')
                .count()
                % 2
                == 1
        {
            // The last character escapes nothing, and not the line break added after it.
            problem = "found unknown escape character";
            context = "while parsing a quoted scalar";
        }
        let space = if context.is_empty() { "" } else { " " };
        Error::Syntax(format!(
            "(<unknown>): {problem}{space}{context} at line {} column {}",
            line + 1,
            column + 1
        ))
    }

    /// The tag, if it is one the app allows.
    fn allowed(&self, tag: Option<&str>) -> Option<Tag> {
        let (name, class) = self.options.tags.get_key_value(tag?)?;
        Some(Tag {
            name: Arc::clone(name),
            class: Arc::clone(class),
        })
    }

    fn fail(&mut self, error: Error) {
        self.error.get_or_insert(error);
    }

    fn disallow(&mut self, class: &str) {
        self.fail(Error::Disallowed(format!(
            "Tried to load unspecified class: {class}"
        )));
    }

    /// The node an event begins, or nothing if it is the end of a collection.
    fn node(&mut self, event: EventData, depth: usize) -> Result<Option<Node>, Error> {
        if depth > MAX_DEPTH {
            self.fail(Error::TooDeep);
            self.skip(&event)?;
            let ended = matches!(event, EventData::SequenceEnd | EventData::MappingEnd);
            return Ok((!ended).then_some(Node {
                value: Value::Nil,
                height: 0,
                kind: Kind::Scalar,
                is_str: false,
            }));
        }
        Ok(Some(match event {
            EventData::Scalar {
                anchor,
                tag,
                value,
                quoted_implicit,
                ..
            } => {
                let is_str = tag.as_deref() == Some("tag:yaml.org,2002:str");
                let is_tagged = self.allowed(tag.as_deref()).is_some();
                let value = self.scalar(value, tag.as_deref(), quoted_implicit);
                if let Some(anchor) = anchor.filter(|_| !is_tagged) {
                    self.anchors.insert(anchor, Anchor::Value(value.clone(), 0));
                }
                Node {
                    value,
                    height: 0,
                    kind: Kind::Scalar,
                    is_str,
                }
            }
            EventData::Alias { anchor } => {
                let (value, height) = self.alias(&anchor, depth);
                Node {
                    value,
                    height,
                    kind: Kind::MappingOrAlias,
                    is_str: false,
                }
            }
            EventData::SequenceStart { anchor, tag, .. } => {
                let made = self.sequence_tag(tag.as_deref());
                let open = self.open(anchor, &made);
                let mut values = Vec::new();
                let mut inner = 0;
                loop {
                    let event = self.next()?;
                    let Some(node) = self.node(event, depth + 1)? else {
                        break;
                    };
                    inner = inner.max(node.height);
                    values.push(node.value);
                }
                let value = match made {
                    Made::Plain => Value::array(values),
                    Made::Tagged(tag) => tag.value(None, values, Hash::new()),
                };
                let height = inner + 1;
                self.close(open, &value, height);
                Node {
                    value,
                    height,
                    kind: Kind::Sequence,
                    is_str: false,
                }
            }
            EventData::MappingStart { anchor, tag, .. } => {
                let made = self.mapping_tag(tag.as_deref());
                let open = self.open(anchor, &made);
                let mut hash = Hash::new();
                let mut inner = 0;
                loop {
                    let event = self.next()?;
                    let Some(key) = self.node(event, depth + 1)? else {
                        break;
                    };
                    let event = self.next()?;
                    let Some(value) = self.node(event, depth + 1)? else {
                        break;
                    };
                    inner = inner.max(insert(&mut hash, key, value));
                }
                let value = match made {
                    Made::Plain => Value::hash(hash),
                    Made::Tagged(tag) => tag.value(None, Vec::new(), hash),
                };
                let height = inner + 1;
                self.close(open, &value, height);
                Node {
                    value,
                    height,
                    kind: Kind::MappingOrAlias,
                    is_str: false,
                }
            }
            _ => return Ok(None),
        }))
    }

    /// Reads past a collection.
    fn skip(&mut self, event: &EventData) -> Result<(), Error> {
        let mut open = usize::from(begins(event));
        while open > 0 {
            let event = self.next()?;
            if begins(&event) {
                open += 1;
            } else if matches!(event, EventData::SequenceEnd | EventData::MappingEnd) {
                open -= 1;
            }
        }
        Ok(())
    }

    /// Remembers a collection by its anchor before what is in it, which may refer to it. A value with a tag of the app has
    /// no anchor.
    fn open(&mut self, anchor: Option<String>, made: &Made) -> Option<(String, usize)> {
        let anchor = anchor.filter(|_| matches!(made, Made::Plain))?;
        self.opened += 1;
        self.anchors
            .insert(anchor.clone(), Anchor::Open(self.opened));
        Some((anchor, self.opened))
    }

    /// Gives an anchor its value, unless something in the collection took the anchor.
    fn close(&mut self, open: Option<(String, usize)>, value: &Value, height: usize) {
        if let Some((anchor, id)) = open
            && let Some(known) = self.anchors.get_mut(&anchor)
            && matches!(known, Anchor::Open(open) if *open == id)
        {
            *known = Anchor::Value(value.clone(), height);
        }
    }

    /// What an alias stands for, and its height.
    fn alias(&mut self, anchor: &str, depth: usize) -> (Value, usize) {
        match self.anchors.get(anchor) {
            Some(Anchor::Value(value, height)) if depth + height <= MAX_DEPTH => {
                return (value.clone(), *height);
            }
            Some(Anchor::Value(..) | Anchor::Open(_)) => self.fail(Error::TooDeep),
            None => self.fail(Error::Disallowed(format!(
                "An alias referenced an unknown anchor: {anchor}"
            ))),
        }
        (Value::Nil, 0)
    }

    fn scalar(&mut self, text: String, tag: Option<&str>, quoted: bool) -> Value {
        if let Some(tag) = self.allowed(tag) {
            return tag.value(Some(text.into()), Vec::new(), Hash::new());
        }
        if quoted {
            return Value::Str(text.into());
        }
        let Some(tag) = tag else {
            return self.plain(&text);
        };
        match tag {
            "tag:yaml.org,2002:str" => return Value::Str(text.into()),
            "!binary" | "tag:yaml.org,2002:binary" | "!ruby/encoding" => {
                self.fail(Error::Unsupported(format!("YAML with {tag}")));
            }
            "!ruby/object:BigDecimal" => self.disallow("BigDecimal"),
            "!ruby/object:DateTime" => self.disallow("DateTime"),
            "!ruby/object:Complex" => self.disallow("Complex"),
            "!ruby/object:Rational" => self.disallow("Rational"),
            "!ruby/regexp" => self.disallow("Regexp"),
            "!ruby/range" => self.disallow("Range"),
            "!ruby/class" | "!ruby/module" if !text.is_empty() => self.disallow(&text),
            "!ruby/class" | "!ruby/module" => {}
            "tag:yaml.org,2002:float" | "!float" => match self.plain(&text) {
                Value::Float(value) => return Value::Float(value),
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "Ruby makes a float of an integer in the same way"
                )]
                Value::Int(value) => return Value::Float(value as f64),
                Value::Str(_) => self.fail(Error::Number),
                _ => self.fail(Error::Unsupported(format!("YAML with {tag}"))),
            },
            _ => {
                if let Some(class) = after(tag, &["!str", "!ruby/string"]) {
                    return self.classed(class, Value::Str(text.into()));
                }
                if tag.starts_with("!ruby/sym") {
                    return Value::Sym(text.into());
                }
                return self.plain(&text);
            }
        }
        Value::Nil
    }

    fn plain(&mut self, text: &str) -> Value {
        match scan(text) {
            Scalar::Value(value) => return value,
            Scalar::Time(_) => self.disallow("Time"),
            Scalar::Date(_) => self.disallow("Date"),
            Scalar::BadNumber => self.fail(Error::Number),
            Scalar::TooLarge => self.fail(Error::Unsupported(
                "YAML with a very large number".to_owned(),
            )),
        }
        Value::Nil
    }

    /// A value whose tag names a class after a colon: none is allowed.
    fn classed(&mut self, class: &str, value: Value) -> Value {
        if !class.is_empty() {
            self.disallow(class);
        }
        value
    }

    fn sequence_tag(&mut self, tag: Option<&str>) -> Made {
        if let Some(tag) = self.allowed(tag) {
            return Made::Tagged(tag);
        }
        match tag {
            Some(tag @ ("!omap" | "tag:yaml.org,2002:omap")) => {
                self.fail(Error::Unsupported(format!("YAML with {tag}")));
            }
            Some(tag) => {
                let class = tag
                    .strip_prefix("!seq:")
                    .or_else(|| tag.strip_prefix("!ruby/array:"));
                self.classed(class.unwrap_or(""), Value::Nil);
            }
            None => {}
        }
        Made::Plain
    }

    fn mapping_tag(&mut self, tag: Option<&str>) -> Made {
        if let Some(tag) = self.allowed(tag) {
            return Made::Tagged(tag);
        }
        let Some(tag) = tag else { return Made::Plain };
        match tag {
            "!set" | "tag:yaml.org,2002:set" => self.disallow("Psych::Set"),
            "!omap" | "tag:yaml.org,2002:omap" => self.disallow("Psych::Omap"),
            "!ruby/range" => self.disallow("Range"),
            "!ruby/object:Hash" | "!ruby/object: Hash" => {}
            _ => {
                if let Some(class) = after(tag, &["!ruby/object"]) {
                    self.disallow(if class.is_empty() { "Object" } else { class });
                } else if let Some(class) = after(tag, &["!ruby/struct"]) {
                    self.disallow(if class.is_empty() { "Struct" } else { class });
                } else if let Some(class) =
                    ["!map:", "!ruby/hash:", "!ruby/array:", "!ruby/marshalable:"]
                        .iter()
                        .find_map(|start| tag.strip_prefix(start))
                {
                    self.classed(class, Value::Nil);
                } else if tag.starts_with("!ruby/")
                    || after(tag, &["!str"]).is_some()
                    || tag == "tag:yaml.org,2002:str"
                {
                    self.fail(Error::Unsupported(format!("YAML with {tag}")));
                }
            }
        }
        Made::Plain
    }
}

fn begins(event: &EventData) -> bool {
    matches!(
        event,
        EventData::SequenceStart { .. } | EventData::MappingStart { .. }
    )
}

/// What a tag has after one of these names and a colon: nothing if there is only the name.
fn after<'a>(tag: &'a str, names: &[&str]) -> Option<&'a str> {
    names.iter().find_map(|name| {
        let rest = tag.strip_prefix(name)?;
        if rest.is_empty() {
            Some("")
        } else {
            rest.strip_prefix(':')
        }
    })
}

/// Whether a place in the text is at its end or after it.
fn reaches(index: u64, end: usize) -> bool {
    usize::try_from(index).is_ok_and(|at| at >= end)
}

/// Sets a key of a hash, or merges what `<<` has into it. Gives the height of what the hash has from it.
fn insert(hash: &mut Hash, key: Node, value: Node) -> usize {
    if key.is_str || key.value.as_str() != Some("<<") {
        hash.insert(key.value, value.value);
        return key.height.max(value.height);
    }
    match (value.kind, &value.value) {
        (Kind::MappingOrAlias, Value::Hash(other)) => {
            hash.merge(other);
            value.height - 1
        }
        (Kind::Sequence, Value::Array(values))
            if values.iter().all(|value| value.as_hash().is_some()) =>
        {
            // The first of them counts most.
            let mut merged = Hash::new();
            for other in values.iter().rev().filter_map(Value::as_hash) {
                merged.merge(other);
            }
            hash.merge(&merged);
            value.height.saturating_sub(2)
        }
        _ => {
            hash.insert(key.value, value.value);
            value.height
        }
    }
}
