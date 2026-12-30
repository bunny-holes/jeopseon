//! Ported from Psych 5.1.2 (`lib/psych/visitors/to_ruby.rb`; MIT, Copyright 2009 Aaron Patterson, et al.): the first
//! document of a text as `YAML.safe_load` gives it, with symbols and the tags the app allows.

use std::collections::HashMap;
use std::io::{BufReader, Chain, Read as _};
use std::sync::Arc;

use libyaml_safer::{Encoding, ErrorKind, EventData, Parser, ScalarStyle};

use super::scalar::{Scalar, scan};
use super::value::{Hash, Tagged, Value};
use super::{Error, Options};

/// How much of a text libyaml looks at before it reads on: a character it does not allow is an error as soon as it is
/// there.
const BUFFER: usize = 16384;

/// The characters that end a line.
const BREAKS: [char; 5] = ['\n', '\r', '\u{85}', '\u{2028}', '\u{2029}'];

/// Reads the first document of a text, as `YAML.safe_load` with aliases and symbols allowed. A text with none is
/// [`Value::Nil`]; what comes after the first document is not read.
///
/// The text is a claim: [`Options::max_size`] and [`Options::max_depth`] bound what it grows to, with what aliases and
/// `<<` repeat counted each time, though the value shares it.
///
/// # Errors
///
/// [`Error::Syntax`] when the text is no YAML, [`Error::Disallowed`], [`Error::Number`], [`Error::TooDeep`] or
/// [`Error::TooLarge`] when it is YAML that is not taken, and [`Error::Unsupported`] for what Psych reads and this
/// crate does not.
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
        worked: 0,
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
    /// Whether a line break was added to the end of the text: `libyaml-safer` panics on a block scalar that ends
    /// without one.
    added: bool,
    anchors: HashMap<String, Anchor>,
    /// How many collections with an anchor there were.
    opened: usize,
    /// How much was put into hashes under keys, by size: keys that come again and what `<<` copies cost time and memory
    /// that the size of the value does not show.
    worked: usize,
    /// The first thing in the document that is not allowed. The whole document has to be YAML before that counts.
    error: Option<Error>,
}

enum Anchor {
    /// A collection that has not ended.
    Open(usize),
    Value(Value, Extent, Pairs),
}

/// How far a value goes, with what its aliases stand for.
#[derive(Clone, Copy, Default)]
struct Extent {
    /// How many collections there are in one another, this one among them.
    height: usize,
    /// As [`Options::max_size`] counts it.
    size: usize,
}

impl Extent {
    /// Of a value with nothing in it but a text of this many bytes.
    fn of(text: usize) -> Self {
        Self {
            height: 0,
            size: VALUE.saturating_add(text),
        }
    }

    /// Of a collection of these.
    fn around(inner: impl IntoIterator<Item = Self>) -> Self {
        let inner = inner.into_iter().fold(Self::default(), Self::and);
        Self {
            height: inner.height + 1,
            size: inner.size.saturating_add(VALUE),
        }
    }

    fn and(self, other: Self) -> Self {
        Self {
            height: self.height.max(other.height),
            size: self.size.saturating_add(other.size),
        }
    }
}

/// What a value counts beside the bytes of its text: about what it takes in memory.
const VALUE: usize = 64;

/// The extents of the pairs of a hash, in their order; none for what is no hash.
type Pairs = Arc<Vec<Pair>>;

#[derive(Clone, Copy)]
struct Pair {
    key: Extent,
    value: Extent,
}

/// A value, and what Psych knows of it when it is the value of `<<`.
struct Node {
    value: Value,
    extent: Extent,
    kind: Kind,
    /// Whether it says to be a string: `<<` is then a key like any other.
    is_str: bool,
}

impl Node {
    /// In place of what is not taken.
    fn nothing() -> Self {
        Self {
            value: Value::Nil,
            extent: Extent::of(0),
            kind: Kind::Scalar,
            is_str: false,
        }
    }
}

enum Kind {
    Scalar,
    /// With the pairs of each value in it.
    Sequence(Vec<Pairs>),
    MappingOrAlias(Pairs),
}

/// A hash that is being read.
#[derive(Default)]
struct Building {
    hash: Hash,
    pairs: Vec<Pair>,
}

impl Building {
    fn set(&mut self, key: Value, value: Value, pair: Pair) {
        let at = self.hash.place(key, value);
        match self.pairs.get_mut(at) {
            // The key that was there stays.
            Some(known) => known.value = pair.value,
            None => self.pairs.push(pair),
        }
    }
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

    /// An error of libyaml in the words of `Psych::SyntaxError`. It gives the place of the context, not that of the
    /// problem.
    fn syntax_error(&self, error: &libyaml_safer::Error) -> Error {
        let place = match error.kind() {
            // Without a context the scanner gives the same place for both.
            ErrorKind::Scanner => error.context_mark().or_else(|| error.problem_mark()),
            _ => error.context_mark(),
        };
        let (line, column) = place.map_or((0, 0), |mark| (mark.line, mark.column));
        let mut problem = error.problem();
        let mut context = error.context();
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
            context = Some("while parsing a quoted scalar");
        }
        Error::Syntax {
            problem: problem.to_owned(),
            context: context.map(str::to_owned),
            line: line + 1,
            column: column + 1,
        }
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
        if begins(&event) && depth >= self.options.max_depth {
            self.fail(Error::TooDeep);
            self.skip(&event)?;
            return Ok(Some(Node::nothing()));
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
                let extent = Extent::of(value.len());
                let value = self.scalar(value, tag.as_deref(), quoted_implicit);
                if let Some(anchor) = anchor.filter(|_| !is_tagged) {
                    let known = Anchor::Value(value.clone(), extent, Pairs::default());
                    self.anchors.insert(anchor, known);
                }
                let node = Node {
                    value,
                    extent,
                    kind: Kind::Scalar,
                    is_str,
                };
                self.bounded(node)
            }
            EventData::Alias { anchor } => self.alias(&anchor, depth),
            EventData::SequenceStart { anchor, tag, .. } => {
                let made = self.sequence_tag(tag.as_deref());
                let open = self.open(anchor, &made);
                let mut values = Vec::new();
                let mut extents = Vec::new();
                let mut pairs = Vec::new();
                loop {
                    let event = self.next()?;
                    let Some(node) = self.node(event, depth + 1)? else {
                        break;
                    };
                    extents.push(node.extent);
                    pairs.push(match node.kind {
                        Kind::MappingOrAlias(pairs) => pairs,
                        Kind::Scalar | Kind::Sequence(_) => Pairs::default(),
                    });
                    values.push(node.value);
                }
                let value = match made {
                    Made::Plain => Value::array(values),
                    Made::Tagged(tag) => tag.value(None, values, Hash::new()),
                };
                let node = self.bounded(Node {
                    value,
                    extent: Extent::around(extents),
                    kind: Kind::Sequence(pairs),
                    is_str: false,
                });
                self.close(open, &node);
                node
            }
            EventData::MappingStart { anchor, tag, .. } => {
                let made = self.mapping_tag(tag.as_deref());
                let open = self.open(anchor, &made);
                let mut building = Building::default();
                loop {
                    let event = self.next()?;
                    let Some(key) = self.node(event, depth + 1)? else {
                        break;
                    };
                    let event = self.next()?;
                    let Some(value) = self.node(event, depth + 1)? else {
                        break;
                    };
                    self.insert(&mut building, key, value);
                }
                let Building { hash, pairs } = building;
                let value = match made {
                    Made::Plain => Value::hash(hash),
                    Made::Tagged(tag) => tag.value(None, Vec::new(), hash),
                };
                let node = self.bounded(Node {
                    value,
                    extent: Extent::around(pairs.iter().map(|pair| pair.key.and(pair.value))),
                    kind: Kind::MappingOrAlias(Arc::new(pairs)),
                    is_str: false,
                });
                self.close(open, &node);
                node
            }
            _ => return Ok(None),
        }))
    }

    /// The node, unless it is larger than the app allows.
    fn bounded(&mut self, node: Node) -> Node {
        if node.extent.size <= self.options.max_size {
            return node;
        }
        self.fail(Error::TooLarge);
        Node::nothing()
    }

    /// Whether this much more may be put into hashes.
    fn may_work(&mut self, size: usize) -> bool {
        self.worked = self.worked.saturating_add(size);
        let may = self.worked <= self.options.max_size;
        if !may {
            self.fail(Error::TooLarge);
        }
        may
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

    /// Remembers a collection by its anchor before what is in it, which may refer to it. A value with a tag of the app
    /// has no anchor.
    fn open(&mut self, anchor: Option<String>, made: &Made) -> Option<(String, usize)> {
        let anchor = anchor.filter(|_| matches!(made, Made::Plain))?;
        self.opened += 1;
        self.anchors
            .insert(anchor.clone(), Anchor::Open(self.opened));
        Some((anchor, self.opened))
    }

    /// Gives an anchor its value, unless something in the collection took the anchor.
    fn close(&mut self, open: Option<(String, usize)>, node: &Node) {
        if let Some((anchor, id)) = open
            && let Some(known) = self.anchors.get_mut(&anchor)
            && matches!(known, Anchor::Open(open) if *open == id)
        {
            let pairs = match &node.kind {
                Kind::MappingOrAlias(pairs) => Arc::clone(pairs),
                Kind::Scalar | Kind::Sequence(_) => Pairs::default(),
            };
            *known = Anchor::Value(node.value.clone(), node.extent, pairs);
        }
    }

    /// What an alias stands for.
    fn alias(&mut self, anchor: &str, depth: usize) -> Node {
        match self.anchors.get(anchor) {
            Some(Anchor::Value(value, extent, pairs))
                if depth + extent.height <= self.options.max_depth =>
            {
                return Node {
                    value: value.clone(),
                    extent: *extent,
                    kind: Kind::MappingOrAlias(Arc::clone(pairs)),
                    is_str: false,
                };
            }
            Some(Anchor::Value(..) | Anchor::Open(_)) => self.fail(Error::TooDeep),
            None => self.fail(Error::Disallowed(format!(
                "An alias referenced an unknown anchor: {anchor}"
            ))),
        }
        Node::nothing()
    }

    /// Sets a key of a hash, or merges what `<<` has into it.
    fn insert(&mut self, into: &mut Building, key: Node, value: Node) {
        if !key.is_str && key.value.as_str() == Some("<<") {
            match (&value.kind, &value.value) {
                (Kind::MappingOrAlias(pairs), Value::Hash(other)) => {
                    return self.merge(into, other, pairs);
                }
                (Kind::Sequence(pairs), Value::Array(values))
                    if values.iter().all(|value| value.as_hash().is_some()) =>
                {
                    // The first of them counts most.
                    let mut merged = Building::default();
                    for (other, pairs) in values.iter().zip(pairs).rev() {
                        if let Some(other) = other.as_hash() {
                            self.merge(&mut merged, other, pairs);
                        }
                    }
                    return self.merge(into, &merged.hash, &merged.pairs);
                }
                _ => {}
            }
        }
        if self.may_work(key.extent.size) {
            let pair = Pair {
                key: key.extent,
                value: value.extent,
            };
            into.set(key.value, value.value, pair);
        }
    }

    fn merge(&mut self, into: &mut Building, other: &Hash, pairs: &[Pair]) {
        for ((key, value), pair) in other.iter().zip(pairs) {
            if !self.may_work(pair.key.size + VALUE) {
                return;
            }
            into.set(key.clone(), value.clone(), *pair);
        }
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
            Scalar::Time(_) | Scalar::Date(_) if self.options.dates_as_text => {
                return Value::Str(text.into());
            }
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
