//! The values of Ruby that the lexers of Rouge use, and what they can be asked.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use super::interpret::{Closure, Lexer, Stop, pattern};
use super::pattern::{Groups, Pattern};
use super::{Class, strip};

type Done<T> = Result<T, Stop>;

/// A value of Ruby.
#[derive(Debug, Clone)]
pub(crate) enum Value {
    Nil,
    Bool(bool),
    Int(i64),
    Text(Rc<str>),
    Symbol(Rc<str>),
    Token(Class),
    List(Rc<RefCell<Vec<Value>>>),
    Words(&'static Words),
    Map(Rc<RefCell<Vec<(Value, Value)>>>),
    Pattern(PatternRef),
    Match(Rc<Groups>),
    /// The lexer that runs.
    Itself,
    /// A lexer that makes one token of all.
    Plain(Class),
    /// A class of lexers, by its place in the data.
    Class(usize),
    /// Another class of Ruby.
    Other(&'static str),
    Lexer(Rc<Lexer>),
    Range(i64, Option<i64>, bool),
    Closure(Rc<Closure>),
}

#[derive(Debug, Clone)]
pub(crate) enum PatternRef {
    Shared(usize),
    Own(Rc<Pattern>),
}

/// A constant list or set of words.
#[derive(Debug)]
pub(crate) struct Words {
    pub(crate) list: Vec<&'static str>,
    pub(crate) set: HashSet<&'static str>,
}

impl PatternRef {
    pub(crate) fn get(&self) -> Done<&Pattern> {
        match self {
            Self::Shared(at) => pattern(*at),
            Self::Own(pattern) => Ok(pattern),
        }
    }

    fn find(&self, text: &str) -> Done<Option<Groups>> {
        self.get()?.find(text).map_err(|()| Stop::Unknown)
    }
}

impl Value {
    pub(crate) fn text(text: &str) -> Self {
        Self::Text(text.into())
    }

    pub(crate) fn list(items: Vec<Self>) -> Self {
        Self::List(Rc::new(RefCell::new(items)))
    }

    fn of_length(length: usize) -> Done<Self> {
        i64::try_from(length)
            .map(Self::Int)
            .map_err(|_| Stop::Unknown)
    }

    pub(crate) fn truthy(&self) -> bool {
        !matches!(self, Self::Nil | Self::Bool(false))
    }

    pub(crate) fn int(&self) -> Done<i64> {
        match self {
            Self::Int(value) => Ok(*value),
            Self::Nil => Err(Stop::Raise),
            _ => Err(Stop::Unknown),
        }
    }

    pub(crate) fn str(&self) -> Done<Rc<str>> {
        match self {
            Self::Text(text) => Ok(text.clone()),
            // `nil` has none of the methods of a text.
            Self::Nil => Err(Stop::Raise),
            _ => Err(Stop::Unknown),
        }
    }

    /// The name of a state, as a symbol or a text.
    pub(crate) fn name(&self) -> Done<Rc<str>> {
        match self {
            Self::Symbol(name) => Ok(name.clone()),
            other => other.str(),
        }
    }

    /// As `#{…}` puts it into a text.
    pub(crate) fn shown(&self) -> Done<String> {
        Ok(match self {
            Self::Nil => String::new(),
            Self::Bool(value) => value.to_string(),
            Self::Int(value) => value.to_string(),
            Self::Text(text) | Self::Symbol(text) => text.to_string(),
            _ => return Err(Stop::Unknown),
        })
    }

    pub(crate) fn items(&self) -> Done<Vec<Self>> {
        match self {
            Self::List(list) => Ok(list.borrow().clone()),
            Self::Words(words) => Ok(words.list.iter().map(|word| Self::text(word)).collect()),
            Self::Map(map) => {
                let pair =
                    |(key, value): &(Self, Self)| Self::list(vec![key.clone(), value.clone()]);
                Ok(map.borrow().iter().map(pair).collect())
            }
            _ => Err(Stop::Unknown),
        }
    }

    /// `==`.
    fn equals(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Nil, Self::Nil) => true,
            (Self::Bool(one), Self::Bool(other)) => one == other,
            (Self::Int(one), Self::Int(other)) => one == other,
            (Self::Text(one), Self::Text(other)) | (Self::Symbol(one), Self::Symbol(other)) => {
                one == other
            }
            (Self::Token(one), Self::Token(other)) | (Self::Other(one), Self::Other(other)) => {
                one == other
            }
            (Self::List(one), Self::List(other)) => {
                let (one, other) = (one.borrow(), other.borrow());
                one.len() == other.len()
                    && one
                        .iter()
                        .zip(&*other)
                        .all(|(one, other)| one.equals(other))
            }
            _ => false,
        }
    }

    /// `===`, as `when` asks it.
    pub(crate) fn matches(&self, subject: &Self) -> Done<bool> {
        match (self, subject) {
            (Self::Pattern(pattern), Self::Text(text)) => Ok(pattern.find(text)?.is_some()),
            (Self::Pattern(_), Self::Nil) => Ok(false),
            (Self::Words(words), Self::Text(text)) => Ok(words.set.contains(&**text)),
            (Self::Pattern(_) | Self::Words(_) | Self::Closure(_) | Self::Other(_), _) => {
                Err(Stop::Unknown)
            }
            (Self::Range(..), subject) => Ok(self
                .call("include?", std::slice::from_ref(subject))?
                .truthy()),
            _ => Ok(self.equals(subject)),
        }
    }

    /// Calls a method without a block.
    pub(crate) fn call(&self, name: &str, given: &[Self]) -> Done<Self> {
        let first = given.first();
        match (name, first) {
            ("nil?" | "!", None) if name == "nil?" => {
                return Ok(Self::Bool(matches!(self, Self::Nil)));
            }
            ("!", None) => return Ok(Self::Bool(!self.truthy())),
            // What `&.` asks before it calls.
            ("nil!", None) => return Ok(Self::Bool(!matches!(self, Self::Nil))),
            ("==", Some(other)) => return Ok(Self::Bool(self.equals(other))),
            ("!=", Some(other)) => return Ok(Self::Bool(!self.equals(other))),
            ("===", Some(other)) => return self.matches(other).map(Self::Bool),
            ("clone" | "dup" | "freeze" | "tap", None)
                if !matches!(self, Self::List(_) | Self::Map(_)) =>
            {
                return Ok(self.clone());
            }
            _ => {}
        }
        match self {
            // Whether a token is a kind of name, all that is asked of one.
            Self::Token(token) if name == "<=" => match first {
                Some(Self::Token("n")) => Ok(Self::Bool(NAMES.contains(token))),
                _ => Err(Stop::Unknown),
            },
            // A call on `nil`, which Ruby answers with an error, but for a few.
            Self::Nil => match name {
                "to_s" => Ok(Self::text("")),
                "=~" => Ok(Self::Nil),
                _ => Err(Stop::Raise),
            },
            Self::Text(text) => text_call(text, name, given),
            Self::Symbol(symbol) => match name {
                "to_s" | "name" => Ok(Self::Text(symbol.clone())),
                "to_sym" => Ok(self.clone()),
                _ => Err(Stop::Unknown),
            },
            Self::Int(value) => int_call(*value, name, given),
            Self::Match(groups) => match_call(groups, name, first),
            Self::Words(words) => match (name, first) {
                ("include?" | "member?" | "key?" | "has_key?", Some(Self::Text(word))) => {
                    Ok(Self::Bool(words.set.contains(&**word)))
                }
                ("include?", Some(_)) => Ok(Self::Bool(false)),
                ("size" | "length", None) => Self::of_length(words.list.len()),
                ("empty?", None) => Ok(Self::Bool(words.list.is_empty())),
                _ => Self::list(self.items()?).call(name, given),
            },
            Self::List(list) => list_call(list, name, given),
            Self::Map(map) => map_call(map, name, given),
            Self::Pattern(pattern) => match (name, first) {
                ("=~" | "match" | "match?", Some(Self::Nil)) => Ok(if name == "match?" {
                    Self::Bool(false)
                } else {
                    Self::Nil
                }),
                ("match", Some(text)) => {
                    let found = pattern.find(&text.str()?)?;
                    Ok(found.map_or(Self::Nil, |found| Self::Match(Rc::new(found))))
                }
                ("match?", Some(text)) => Ok(Self::Bool(pattern.find(&text.str()?)?.is_some())),
                ("=~", Some(text)) => found_at(pattern, &text.str()?),
                _ => Err(Stop::Unknown),
            },
            Self::Range(start, end, open) => match (name, first) {
                ("include?" | "cover?" | "member?", Some(Self::Int(value))) => {
                    let below =
                        end.is_none_or(|end| if *open { *value < end } else { *value <= end });
                    Ok(Self::Bool(start <= value && below))
                }
                _ => Err(Stop::Unknown),
            },
            Self::Plain(_) if name == "reset!" => Ok(Self::Nil),
            Self::Other("Regexp") if matches!(name, "escape" | "quote") => {
                Ok(Self::text(&escaped(&first.ok_or(Stop::Raise)?.str()?)))
            }
            Self::Other("Set" | "Array") if name == "new" => match first {
                None => Ok(Self::list(Vec::new())),
                Some(items) => items.items().map(Self::list),
            },
            _ => Err(Stop::Unknown),
        }
    }
}

/// The tokens that are names (`Token::Tokens::Name` and what is in it).
const NAMES: [&str; 21] = [
    "n", "na", "nb", "bp", "nc", "no", "nd", "ni", "ne", "nf", "fm", "py", "nl", "nn", "nx", "nt",
    "nv", "vc", "vg", "vi", "vm",
];

/// `Regexp.escape`.
fn escaped(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\x0b' => out.push_str("\\v"),
            '\x0c' => out.push_str("\\f"),
            c if " #$()*+-.?[\\]^{|}".contains(c) => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

/// `=~`: where the match is, in characters.
fn found_at(pattern: &PatternRef, text: &str) -> Done<Value> {
    let found = pattern.find(text)?;
    found.map_or(Ok(Value::Nil), |found| {
        let start = found.end
            - found
                .all
                .first()
                .and_then(Option::as_ref)
                .map_or(0, String::len);
        Value::of_length(text[..start].chars().count())
    })
}

fn match_call(groups: &Groups, name: &str, first: Option<&Value>) -> Done<Value> {
    let value = |at: usize| {
        let group = groups.all.get(at).cloned().flatten();
        group.map_or(Value::Nil, |group| Value::text(&group))
    };
    match (name, first) {
        ("[]", Some(Value::Int(at))) => Ok(usize::try_from(*at).map_or(Value::Nil, value)),
        ("[]", Some(of @ (Value::Text(_) | Value::Symbol(_)))) => {
            let of = of.name()?;
            let at = groups.names.iter().find(|(name, _)| **name == *of);
            at.map(|(_, at)| value(*at)).ok_or(Stop::Raise)
        }
        ("captures", None) => Ok(Value::list((1..groups.all.len()).map(value).collect())),
        ("to_s", None) => Ok(value(0)),
        _ => Err(Stop::Unknown),
    }
}

fn int_call(value: i64, name: &str, given: &[Value]) -> Done<Value> {
    let other = || given.first().ok_or(Stop::Raise)?.int();
    Ok(match name {
        "+" => Value::Int(value + other()?),
        "-" => Value::Int(value - other()?),
        "<" => Value::Bool(value < other()?),
        "<=" => Value::Bool(value <= other()?),
        ">" => Value::Bool(value > other()?),
        ">=" => Value::Bool(value >= other()?),
        "zero?" => Value::Bool(value == 0),
        "to_i" => Value::Int(value),
        "to_s" => Value::text(&value.to_string()),
        _ => return Err(Stop::Unknown),
    })
}

/// The part of `length` things a range or a number of Ruby means, with those from the end counted back.
fn span(at: &Value, length: usize) -> Done<Option<(usize, usize)>> {
    let length = i64::try_from(length).map_err(|_| Stop::Unknown)?;
    let from_end = |at: i64| if at < 0 { at + length } else { at };
    let (start, end) = match at {
        Value::Int(at) => {
            let at = from_end(*at);
            if at >= length {
                return Ok(None);
            }
            (at, at + 1)
        }
        Value::Range(start, end, open) => {
            let end = end.map_or(length, |end| from_end(end) + i64::from(!open));
            (from_end(*start), end.min(length))
        }
        _ => return Err(Stop::Unknown),
    };
    if start < 0 || start > length {
        return Ok(None);
    }
    let place = |at: i64| usize::try_from(at).unwrap_or_default();
    Ok(Some((place(start), place(end.max(start)))))
}

#[expect(clippy::too_many_lines, reason = "one arm for each method of a text")]
fn text_call(text: &Rc<str>, name: &str, given: &[Value]) -> Done<Value> {
    let first = given.first();
    let argument = || first.ok_or(Stop::Raise)?.str();
    let space = ['\0', '\t', '\n', '\x0b', '\x0c', '\r', ' '];
    Ok(match name {
        "[]" => {
            if let Some(Value::Text(part)) = first {
                return Ok(if text.contains(&**part) {
                    Value::Text(part.clone())
                } else {
                    Value::Nil
                });
            }
            if given.len() != 1 {
                return Err(Stop::Unknown);
            }
            let chars: Vec<char> = text.chars().collect();
            let span = span(first.ok_or(Stop::Raise)?, chars.len())?;
            span.map_or(Value::Nil, |(start, end)| {
                Value::Text(chars[start..end].iter().collect::<String>().into())
            })
        }
        "downcase" => Value::text(&text.to_lowercase()),
        "upcase" => Value::text(&text.to_uppercase()),
        "strip" => Value::text(strip(text)),
        "lstrip" => Value::text(text.trim_start_matches(space)),
        "rstrip" => Value::text(text.trim_end_matches(space)),
        "chomp" => match first {
            None => Value::text(text.strip_suffix("\n").unwrap_or(text)),
            Some(end) => Value::text(text.strip_suffix(&*end.str()?).unwrap_or(text)),
        },
        "size" | "length" => Value::of_length(text.chars().count())?,
        "empty?" => Value::Bool(text.is_empty()),
        "include?" => Value::Bool(text.contains(&*argument()?)),
        "start_with?" | "end_with?" => {
            let mut any = false;
            for part in given {
                let part = part.str()?;
                any |= if name == "start_with?" {
                    text.starts_with(&*part)
                } else {
                    text.ends_with(&*part)
                };
            }
            Value::Bool(any)
        }
        "+" => Value::text(&format!("{text}{}", argument()?)),
        "to_s" | "to_str" => Value::Text(text.clone()),
        "to_sym" => Value::Symbol(text.clone()),
        "to_i" => {
            let digits = text.trim_start_matches(space);
            let (minus, digits) = match digits.strip_prefix('-') {
                Some(digits) => (-1, digits),
                None => (1, digits.strip_prefix('+').unwrap_or(digits)),
            };
            let end = digits
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(digits.len());
            Value::Int(minus * digits[..end].parse::<i64>().unwrap_or_default())
        }
        "casecmp" => {
            let (one, other) = (text.to_ascii_lowercase(), argument()?.to_ascii_lowercase());
            Value::Int(one.cmp(&other) as i64)
        }
        "=~" => match first {
            Some(Value::Pattern(pattern)) => found_at(pattern, text)?,
            _ => return Err(Stop::Unknown),
        },
        "match" | "match?" => match first {
            Some(pattern @ Value::Pattern(_)) => {
                pattern.call(name, &[Value::Text(text.clone())])?
            }
            _ => return Err(Stop::Unknown),
        },
        "split" => {
            let by = argument()?;
            if by.is_empty() || &*by == " " {
                return Err(Stop::Unknown);
            }
            let mut parts: Vec<Value> = match given.get(1) {
                Some(Value::Int(most)) if *most > 0 => {
                    let most = usize::try_from(*most).map_err(|_| Stop::Unknown)?;
                    text.splitn(most, &*by).map(Value::text).collect()
                }
                None => text.split(&*by).map(Value::text).collect(),
                _ => return Err(Stop::Unknown),
            };
            if given.len() == 1 || text.is_empty() {
                while matches!(parts.last(), Some(Value::Text(last)) if last.is_empty()) {
                    parts.pop();
                }
            }
            Value::list(parts)
        }
        "gsub" => match (first, given.get(1)) {
            (Some(Value::Pattern(pattern)), Some(Value::Text(by))) if !by.contains('\\') => {
                let mut out = String::new();
                let mut rest = &**text;
                while let Some(found) = pattern.find(rest)? {
                    let whole = found
                        .all
                        .first()
                        .and_then(Option::as_ref)
                        .map_or(0, String::len);
                    out.push_str(&rest[..found.end - whole]);
                    out.push_str(by);
                    rest = &rest[found.end..];
                    if whole == 0 {
                        let Some(c) = rest.chars().next() else {
                            break;
                        };
                        out.push(c);
                        rest = &rest[c.len_utf8()..];
                    }
                }
                Value::text(&(out + rest))
            }
            _ => return Err(Stop::Unknown),
        },
        "squeeze" if first.is_none() => {
            let mut chars: Vec<char> = text.chars().collect();
            chars.dedup();
            Value::Text(chars.into_iter().collect::<String>().into())
        }
        "partition" => {
            let by = argument()?;
            let (before, by, after) = match text.split_once(&*by) {
                Some((before, after)) => (before, &*by, after),
                None => (&**text, "", ""),
            };
            Value::list([before, by, after].map(Value::text).to_vec())
        }
        _ => return Err(Stop::Unknown),
    })
}

fn list_call(list: &Rc<RefCell<Vec<Value>>>, name: &str, given: &[Value]) -> Done<Value> {
    let first = given.first();
    let same = || Value::List(list.clone());
    let argument = || first.cloned().ok_or(Stop::Raise);
    Ok(match name {
        "[]" => {
            let list = list.borrow();
            let span = span(first.ok_or(Stop::Raise)?, list.len())?;
            match (span, first) {
                (None, _) => Value::Nil,
                (Some((start, _)), Some(Value::Int(_))) => list[start].clone(),
                (Some((start, end)), _) => Value::list(list[start..end].to_vec()),
            }
        }
        "<<" | "push" | "add" => {
            list.borrow_mut().push(argument()?);
            same()
        }
        // What the lexers of Python and Meson keep of the strings that are open.
        "register" => {
            let options = argument()?;
            let get = |key: &str| options.call("[]", &[Value::Symbol(key.into())]);
            let pair = Value::list(vec![get("type")?, get("delim")?]);
            list.borrow_mut().push(pair);
            same()
        }
        "delim?" | "type?" => {
            let open = list.borrow().last().cloned().ok_or(Stop::Raise)?;
            if name == "delim?" {
                Value::Bool(open.call("[]", &[Value::Int(1)])?.equals(&argument()?))
            } else {
                open.call("[]", &[Value::Int(0)])?.call("include?", given)?
            }
        }
        "pop" | "remove" if first.is_none() => list.borrow_mut().pop().unwrap_or(Value::Nil),
        "shift" if first.is_none() => {
            let mut list = list.borrow_mut();
            if list.is_empty() {
                Value::Nil
            } else {
                list.remove(0)
            }
        }
        "first" if first.is_none() => list.borrow().first().cloned().unwrap_or(Value::Nil),
        "last" if first.is_none() => list.borrow().last().cloned().unwrap_or(Value::Nil),
        "size" | "length" => Value::of_length(list.borrow().len())?,
        "empty?" => Value::Bool(list.borrow().is_empty()),
        "any?" => Value::Bool(list.borrow().iter().any(Value::truthy)),
        "include?" => {
            let wanted = argument()?;
            Value::Bool(list.borrow().iter().any(|item| item.equals(&wanted)))
        }
        "join" => {
            let by = first.map_or(Ok("".into()), Value::str)?;
            let parts: Done<Vec<String>> = list.borrow().iter().map(Value::shown).collect();
            Value::text(&parts?.join(&by))
        }
        "clone" | "dup" | "to_a" => Value::list(list.borrow().clone()),
        "merge" | "concat" => {
            let more = argument()?.items()?;
            list.borrow_mut().extend(more);
            same()
        }
        "+" => Value::list([list.borrow().clone(), argument()?.items()?].concat()),
        "|" | "uniq" => {
            let more = if name == "|" {
                argument()?.items()?
            } else {
                Vec::new()
            };
            let mut kept: Vec<Value> = Vec::new();
            for item in list.borrow().iter().chain(&more) {
                if !kept.iter().any(|known| known.equals(item)) {
                    kept.push(item.clone());
                }
            }
            Value::list(kept)
        }
        _ => return Err(Stop::Unknown),
    })
}

fn map_call(map: &Rc<RefCell<Vec<(Value, Value)>>>, name: &str, given: &[Value]) -> Done<Value> {
    let get = |key: &Value| {
        let map = map.borrow();
        let found = map.iter().find(|(known, _)| known.equals(key));
        found.map(|(_, value)| value.clone())
    };
    let copy = |pairs: Vec<(Value, Value)>| Value::Map(Rc::new(RefCell::new(pairs)));
    Ok(match (name, given) {
        ("[]", [key]) => get(key)
            .or_else(|| get(&Value::Other("default")))
            .unwrap_or(Value::Nil),
        ("[]=", [key, value]) => {
            let mut map = map.borrow_mut();
            match map.iter_mut().find(|(known, _)| known.equals(key)) {
                Some((_, known)) => *known = value.clone(),
                None => map.push((key.clone(), value.clone())),
            }
            value.clone()
        }
        ("fetch", [key, or @ ..]) => get(key)
            .or_else(|| or.first().cloned())
            .ok_or(Stop::Raise)?,
        ("key?" | "has_key?" | "include?", [key]) => Value::Bool(get(key).is_some()),
        ("values", []) => Value::list(
            map.borrow()
                .iter()
                .map(|(_, value)| value.clone())
                .collect(),
        ),
        ("keys", []) => Value::list(map.borrow().iter().map(|(key, _)| key.clone()).collect()),
        ("empty?", []) => Value::Bool(map.borrow().is_empty()),
        ("clone" | "dup", []) => copy(map.borrow().clone()),
        ("merge", [Value::Map(more)]) => {
            let merged = copy(map.borrow().clone());
            for (key, value) in more.borrow().iter() {
                merged.call("[]=", &[key.clone(), value.clone()])?;
            }
            merged
        }
        _ => return Err(Stop::Unknown),
    })
}
