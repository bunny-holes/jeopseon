//! The values of a document as Ruby has them, and what Ruby makes of them: `eql?`, `to_s`, `inspect`.

use std::fmt::{self, Write as _};
use std::hash::{Hash as StdHash, Hasher};
use std::sync::Arc;

use indexmap::{Equivalent, IndexMap};

/// A value of a document. Cloning one is cheap: texts and collections are shared.
///
/// Values are equal as `eql?` has it, the way Ruby compares the keys of a hash: `1` is not `1.0`, a `NaN` is itself,
/// and a tagged value is equal only to itself and its clones. `to_string` is Ruby's `to_s`.
#[derive(Debug, Clone)]
pub enum Value {
    /// `nil`: `~`, `null` or nothing.
    Nil,
    /// `true` or `false`, also written `yes`, `no`, `on` and `off`.
    Bool(bool),
    /// An integer.
    Int(i64),
    /// An integer that does not fit [`Value::Int`], in decimal.
    BigInt(Arc<str>),
    /// A number with a fraction, an infinity or `NaN`.
    Float(f64),
    /// A string.
    Str(Arc<str>),
    /// A symbol, written `:name`: its name, without the colon.
    Sym(Arc<str>),
    /// A sequence.
    Array(Arc<Vec<Value>>),
    /// A mapping.
    Hash(Arc<Hash>),
    /// A value with a tag the app allows ([`Options::tag`](super::Options::tag)).
    Tagged(Arc<Tagged>),
}

/// A value with a tag of the app, as Psych's coder has it: one of `scalar`, `seq` and `map` has what the tag stands
/// before, and the other two are empty. The text of a scalar is as it is written, whatever it looks like.
#[derive(Debug, Clone)]
pub struct Tagged {
    /// The tag, such as `!name`.
    pub tag: Arc<str>,
    /// The class the app gave for the tag, which [`Value::inspect`] shows.
    pub class: Arc<str>,
    /// The text of a scalar.
    pub scalar: Option<Arc<str>>,
    /// The values of a sequence.
    pub seq: Vec<Value>,
    /// The pairs of a mapping.
    pub map: Hash,
}

/// A Ruby hash: its keys in the order they came in. Most methods take the name of a symbol key; [`Hash::at`],
/// [`Hash::at_mut`] and [`Hash::insert`] take a key of any kind.
#[derive(Debug, Clone, Default)]
pub struct Hash(IndexMap<Value, Value>);

/// A symbol to look up in a hash without making a value of it.
#[derive(Clone, Copy)]
struct Symbol<'a>(&'a str);

impl StdHash for Symbol<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u8(SYMBOL);
        self.0.hash(state);
    }
}

impl Equivalent<Value> for Symbol<'_> {
    fn equivalent(&self, key: &Value) -> bool {
        matches!(key, Value::Sym(name) if **name == *self.0)
    }
}

const SYMBOL: u8 = 6;

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nil, Self::Nil) => true,
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => a.to_bits() == b.to_bits(),
            (Self::BigInt(a), Self::BigInt(b))
            | (Self::Str(a), Self::Str(b))
            | (Self::Sym(a), Self::Sym(b)) => a == b,
            (Self::Array(a), Self::Array(b)) => a == b,
            (Self::Hash(a), Self::Hash(b)) => a.0 == b.0,
            (Self::Tagged(a), Self::Tagged(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

impl Eq for Value {}

impl StdHash for Value {
    fn hash<H: Hasher>(&self, state: &mut H) {
        let kind = match self {
            Self::Nil => 0,
            Self::Bool(_) => 1,
            Self::Int(_) => 2,
            Self::BigInt(_) => 3,
            Self::Float(_) => 4,
            Self::Str(_) => 5,
            Self::Sym(_) => SYMBOL,
            Self::Array(_) => 7,
            Self::Hash(_) => 8,
            Self::Tagged(_) => 9,
        };
        state.write_u8(kind);
        match self {
            Self::Nil | Self::Tagged(_) => {}
            Self::Bool(value) => value.hash(state),
            Self::Int(value) => value.hash(state),
            Self::Float(value) => value.to_bits().hash(state),
            Self::BigInt(value) | Self::Str(value) | Self::Sym(value) => (**value).hash(state),
            Self::Array(values) => values.hash(state),
            Self::Hash(hash) => hash.len().hash(state),
        }
    }
}

impl Value {
    /// A string.
    pub fn str(text: impl AsRef<str>) -> Self {
        Self::Str(text.as_ref().into())
    }

    /// A symbol, by its name.
    pub fn sym(name: impl AsRef<str>) -> Self {
        Self::Sym(name.as_ref().into())
    }

    /// A sequence of these values.
    pub fn array(values: Vec<Self>) -> Self {
        Self::Array(Arc::new(values))
    }

    /// A mapping.
    pub fn hash(hash: Hash) -> Self {
        Self::Hash(Arc::new(hash))
    }

    /// Whether it is [`Value::Nil`].
    pub fn is_nil(&self) -> bool {
        matches!(self, Self::Nil)
    }

    /// The text of a string, and of nothing else.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    /// The values of a sequence.
    pub fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(values) => Some(values),
            _ => None,
        }
    }

    /// The mapping, if it is one.
    pub fn as_hash(&self) -> Option<&Hash> {
        match self {
            Self::Hash(hash) => Some(hash),
            _ => None,
        }
    }

    /// The value of a symbol key, or nothing where this is no hash or has no such key.
    pub fn get(&self, key: &str) -> Option<&Self> {
        self.as_hash()?.get(key)
    }

    /// Whether Ruby takes it for true.
    pub fn truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    /// `inspect`, as Ruby 3.3 writes it. A tagged value is shown by its class alone.
    pub fn inspect(&self) -> String {
        let mut text = String::new();
        self.write_inspect(&mut text);
        text
    }

    fn write_inspect(&self, text: &mut String) {
        match self {
            Self::Nil => text.push_str("nil"),
            Self::Str(value) => write_quoted(value, text),
            Self::Sym(name) => {
                text.push(':');
                if is_plain_symbol(name) {
                    text.push_str(name);
                } else {
                    write_quoted(name, text);
                }
            }
            Self::Array(values) => {
                text.push('[');
                for (at, value) in values.iter().enumerate() {
                    text.push_str(if at == 0 { "" } else { ", " });
                    value.write_inspect(text);
                }
                text.push(']');
            }
            Self::Hash(hash) => {
                text.push('{');
                for (at, (key, value)) in hash.iter().enumerate() {
                    text.push_str(if at == 0 { "" } else { ", " });
                    key.write_inspect(text);
                    text.push_str("=>");
                    value.write_inspect(text);
                }
                text.push('}');
            }
            Self::Bool(_) | Self::Int(_) | Self::BigInt(_) | Self::Float(_) => {
                text.push_str(&self.to_string());
            }
            Self::Tagged(tagged) => {
                text.push_str("#<");
                text.push_str(&tagged.class);
                text.push('>');
            }
        }
    }
}

/// `to_s`.
impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nil => Ok(()),
            Self::Bool(value) => value.fmt(f),
            Self::Int(value) => value.fmt(f),
            Self::BigInt(text) | Self::Str(text) | Self::Sym(text) => f.write_str(text),
            Self::Float(value) => f.write_str(&float(*value)),
            Self::Array(_) | Self::Hash(_) | Self::Tagged(_) => f.write_str(&self.inspect()),
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::str(text)
    }
}

impl From<Hash> for Value {
    fn from(hash: Hash) -> Self {
        Self::hash(hash)
    }
}

impl From<Vec<Value>> for Value {
    fn from(values: Vec<Value>) -> Self {
        Self::array(values)
    }
}

impl Hash {
    /// A hash with no keys.
    pub fn new() -> Self {
        Self::default()
    }

    /// How many keys it has.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether it has no keys.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The value of a symbol key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(&Symbol(key))
    }

    /// Whether it has a symbol key.
    pub fn contains(&self, key: &str) -> bool {
        self.0.contains_key(&Symbol(key))
    }

    /// The value of any key.
    pub fn at(&self, key: &Value) -> Option<&Value> {
        self.0.get(key)
    }

    /// The value of any key, to change it.
    pub fn at_mut(&mut self, key: &Value) -> Option<&mut Value> {
        self.0.get_mut(key)
    }

    /// The value of a symbol key, to change it.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.0.get_mut(&Symbol(key))
    }

    /// Sets a key: one that is there already keeps its place.
    pub fn insert(&mut self, key: Value, value: Value) {
        self.0.insert(key, value);
    }

    /// Sets a key, and gives its place.
    pub(super) fn place(&mut self, key: Value, value: Value) -> usize {
        self.0.insert_full(key, value).0
    }

    /// Sets a symbol key.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.0.insert(Value::sym(key), value.into());
    }

    /// Takes a symbol key out, and gives its value. The keys after it keep their order.
    pub fn remove(&mut self, key: &str) -> Option<Value> {
        self.0.shift_remove(&Symbol(key))
    }

    /// The keys and their values, in order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (&Value, &Value)> {
        self.0.iter()
    }

    /// The keys, in order.
    pub fn keys(&self) -> impl ExactSizeIterator<Item = &Value> {
        self.0.keys()
    }

    /// The values, in the order of their keys.
    pub fn values(&self) -> impl ExactSizeIterator<Item = &Value> {
        self.0.values()
    }

    /// Sets every key of another hash, as `merge!`: a key that is there already keeps its place.
    pub fn merge(&mut self, other: &Self) {
        for (key, value) in other.iter() {
            self.insert(key.clone(), value.clone());
        }
    }
}

impl FromIterator<(Value, Value)> for Hash {
    fn from_iter<T: IntoIterator<Item = (Value, Value)>>(pairs: T) -> Self {
        Self(pairs.into_iter().collect())
    }
}

/// A number as Ruby writes it, `Float#to_s`: `1.0`, `1.0e+16`, `Infinity`.
pub fn float(value: f64) -> String {
    if value.is_nan() {
        return "NaN".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.to_owned();
    }
    let sign = if value.is_sign_negative() { "-" } else { "" };
    if value == 0.0 {
        return format!("{sign}0.0");
    }
    let shortest = format!("{:e}", value.abs());
    let (mantissa, exponent) = shortest.split_once('e').unwrap_or((&shortest, "0"));
    let digits = mantissa.replace('.', "");
    // Where the point goes, counted from the first digit.
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let size = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    let body = if (-3..=16).contains(&point) {
        if point <= 0 {
            format!("0.{}{digits}", "0".repeat(point.unsigned_abs() as usize))
        } else if point >= size {
            format!(
                "{digits}{}.0",
                "0".repeat((point - size).unsigned_abs() as usize)
            )
        } else {
            let (whole, rest) = digits.split_at(point.unsigned_abs() as usize);
            format!("{whole}.{rest}")
        }
    } else {
        let (first, rest) = digits.split_at(1);
        let rest = if rest.is_empty() { "0" } else { rest };
        let exponent = point - 1;
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{first}.{rest}e{sign}{:02}", exponent.abs())
    };
    format!("{sign}{body}")
}

/// `String#inspect`.
fn write_quoted(value: &str, text: &mut String) {
    text.push('"');
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\\' => text.extend(['\\', c]),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            '\x0c' => text.push_str("\\f"),
            '\x0b' => text.push_str("\\v"),
            '\x08' => text.push_str("\\b"),
            '\x07' => text.push_str("\\a"),
            '\x1b' => text.push_str("\\e"),
            '#' if matches!(chars.peek(), Some('{' | '$' | '@')) => text.push_str("\\#"),
            c if c.is_ascii_control() => {
                // Writing to a string cannot fail.
                let _ = write!(text, "\\x{:02X}", u32::from(c));
            }
            c if is_printable(c) => text.push(c),
            c if u32::from(c) > 0xFFFF => {
                let _ = write!(text, "\\u{{{:X}}}", u32::from(c));
            }
            c => {
                let _ = write!(text, "\\u{:04X}", u32::from(c));
            }
        }
    }
    text.push('"');
}

/// Whether Ruby writes a character as it is: close to its tables, not the same: the characters that
/// Unicode has not given a meaning are written as they are.
fn is_printable(c: char) -> bool {
    !(c.is_control()
        || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FFFE}' | '\u{FFFF}')
        || matches!(u32::from(c), 0xE000..=0xF8FF | 0xF_0000..))
}

/// Whether `inspect` writes a symbol without quotes.
fn is_plain_symbol(name: &str) -> bool {
    const OPERATORS: [&str; 28] = [
        "[]", "[]=", "!", "!=", "!~", "+", "-", "*", "**", "/", "%", "<", "<=", "<=>", ">", ">=",
        "==", "===", "=~", "<<", ">>", "&", "|", "^", "~", "+@", "-@", "`",
    ];
    if OPERATORS.contains(&name) {
        return true;
    }
    let bare = name
        .strip_prefix("@@")
        .or_else(|| name.strip_prefix(['@', '$']))
        .unwrap_or(name);
    let word = if bare.len() == name.len() {
        bare.strip_suffix(['?', '!', '=']).unwrap_or(bare)
    } else {
        bare
    };
    word.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic() || !c.is_ascii())
        && word
            .chars()
            .all(|c| c == '_' || c.is_ascii_alphanumeric() || !c.is_ascii())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_are_written_as_ruby_does() {
        for (value, text) in [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (0.0001, "0.0001"),
            (0.00001, "1.0e-05"),
            (1e15, "1000000000000000.0"),
            (1e16, "1.0e+16"),
            (123_456.789, "123456.789"),
            (-2.5e-7, "-2.5e-07"),
            (-0.0, "-0.0"),
        ] {
            assert_eq!(float(value), text);
        }
    }

    #[test]
    fn inspect_is_that_of_ruby() {
        let mut hash = Hash::new();
        hash.set("a", Value::str("x\"#{y}\n"));
        hash.insert(Value::str("b-c"), Value::Nil);
        hash.set("b-c", Value::array(vec![Value::Int(1), Value::sym("ok?")]));
        assert_eq!(
            Value::hash(hash).inspect(),
            r#"{:a=>"x\"\#{y}\n", "b-c"=>nil, :"b-c"=>[1, :ok?]}"#
        );
    }
}
