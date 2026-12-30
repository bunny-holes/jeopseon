//! Ruby's regular expressions on Rust's engines.

use std::fmt::Write as _;

use regex_automata::meta::Regex as Fast;
use regex_automata::{Anchored, Input};

/// A pattern tried at one place of a text.
#[derive(Debug)]
pub(crate) enum Pattern {
    /// Without lookaround and references back.
    Fast(Fast),
    Slow(Box<fancy_regex::Regex>),
}

/// What a pattern matched: the whole, then each group.
#[derive(Debug, Default)]
pub(crate) struct Groups {
    pub(crate) all: Vec<Option<String>>,
    pub(crate) names: Vec<(String, usize)>,
    pub(crate) end: usize,
}

/// Ruby's own numbers for the flags of a pattern.
const IGNORE_CASE: i64 = 1;
const EXTENDED: i64 = 2;
const DOT_ALL: i64 = 4;

impl Pattern {
    /// `None` when Rust cannot do what the pattern asks.
    pub(crate) fn new(source: &str, flags: i64) -> Option<Self> {
        let (rust, slow) = translate(source, flags)?;
        if !slow {
            let config = Fast::config().nfa_size_limit(None);
            if let Ok(fast) = Fast::builder().configure(config).build(&rust) {
                return Some(Self::Fast(fast));
            }
        }
        let slow = fancy_regex::Regex::new(&rust);
        slow.ok().map(|slow| Self::Slow(Box::new(slow)))
    }

    /// The match that begins at `at`. `Err` when it takes too long to find out.
    pub(crate) fn at(&self, text: &str, at: usize) -> Result<Option<Groups>, ()> {
        self.search(text, at, true)
    }

    /// The first match in `text` (`=~`).
    pub(crate) fn find(&self, text: &str) -> Result<Option<Groups>, ()> {
        self.search(text, 0, false)
    }

    /// The first match from `at` on, or only the one there.
    fn search(&self, text: &str, at: usize, here: bool) -> Result<Option<Groups>, ()> {
        match self {
            Self::Fast(pattern) => {
                let anchored = if here { Anchored::Yes } else { Anchored::No };
                let input = Input::new(text).range(at..).anchored(anchored);
                let mut found = pattern.create_captures();
                pattern.search_captures(&input, &mut found);
                let Some(whole) = found.get_match() else {
                    return Ok(None);
                };
                let all = found
                    .iter()
                    .map(|span| span.map(|span| text[span.range()].to_owned()));
                let names = found
                    .group_info()
                    .all_names()
                    .filter_map(|(_, at, name)| Some((name?.to_owned(), at)));
                Ok(Some(Groups {
                    all: all.collect(),
                    names: names.collect(),
                    end: whole.end(),
                }))
            }
            Self::Slow(pattern) => {
                let input = fancy_regex::RegexInput::new(text)
                    .from_pos(at)
                    .anchored(here);
                let Some(found) = pattern.captures_input(input).map_err(|_| ())? else {
                    return Ok(None);
                };
                let names = pattern.capture_names().enumerate();
                let names = names.filter_map(|(at, name)| Some((name?.to_owned(), at)));
                Ok(Some(Groups {
                    all: found
                        .iter()
                        .map(|group| group.map(|group| group.as_str().to_owned()))
                        .collect(),
                    names: names.collect(),
                    end: found.get(0).map_or(at, |whole| whole.end()),
                }))
            }
        }
    }
}

/// The pattern as Rust reads it, and whether only the slow engine can run it.
fn translate(source: &str, flags: i64) -> Option<(String, bool)> {
    let mut translation = Translation {
        source: source.chars().collect(),
        at: 0,
        out: String::from("(?m"),
        slow: false,
        named: has_named_group(source),
        groups: vec![flags & EXTENDED != 0],
        atom: None,
    };
    for (flag, letter) in [(IGNORE_CASE, 'i'), (DOT_ALL, 's')] {
        if flags & flag != 0 {
            translation.out.push(letter);
        }
    }
    translation.out.push(')');
    translation.run()?;
    Some((translation.out, translation.slow))
}

fn has_named_group(source: &str) -> bool {
    source.match_indices("(?<").any(|(at, start)| {
        source[at + start.len()..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
    })
}

struct Translation {
    source: Vec<char>,
    at: usize,
    out: String,
    slow: bool,
    /// With a named group, those without a name do not count.
    named: bool,
    /// Whether space is ignored in each open group.
    groups: Vec<bool>,
    /// Where in `out` what a quantifier repeats begins.
    atom: Option<usize>,
}

const WORD: &str = "0-9A-Za-z_";
const DIGIT: &str = "0-9";
const SPACE: &str = r"\t\n\x0B\x0C\r\x20";
const HEX: &str = "0-9A-Fa-f";

impl Translation {
    fn peek(&self, ahead: usize) -> Option<char> {
        self.source.get(self.at + ahead).copied()
    }

    fn starts(&self, with: &str) -> bool {
        with.chars()
            .enumerate()
            .all(|(ahead, c)| self.peek(ahead) == Some(c))
    }

    fn atom(&mut self, atom: &str) {
        self.atom = Some(self.out.len());
        self.out.push_str(atom);
    }

    fn run(&mut self) -> Option<()> {
        let mut starts = Vec::new();
        while let Some(c) = self.peek(0) {
            let extended = *self.groups.last()?;
            match c {
                '\\' => self.escape()?,
                '[' => {
                    self.atom = Some(self.out.len());
                    self.class()?;
                    continue;
                }
                '(' => {
                    starts.push(self.out.len());
                    self.group()?;
                    if self.groups.len() < starts.len() + 1 {
                        // Flags for the rest of the group, or a comment: nothing was opened.
                        starts.pop();
                    }
                    self.atom = None;
                    continue;
                }
                ')' => {
                    self.out.push(')');
                    self.groups.pop();
                    self.atom = starts.pop();
                }
                '*' | '+' | '?' => {
                    self.out.push(c);
                    self.at += 1;
                    self.quantified();
                    continue;
                }
                '{' => {
                    if !self.counted()? {
                        self.atom(r"\{");
                        self.at += 1;
                    }
                    continue;
                }
                '}' => self.atom(r"\}"),
                ']' => self.atom(r"\]"),
                '|' | '^' | '$' => {
                    self.out.push(c);
                    self.atom = None;
                }
                '.' => self.atom("."),
                c if extended && c.is_ascii_whitespace() => {}
                '#' if extended => {
                    while self.peek(0).is_some_and(|c| c != '\n') {
                        self.at += 1;
                    }
                    continue;
                }
                c => {
                    let mut utf8 = [0; 4];
                    self.atom(&regex::escape(c.encode_utf8(&mut utf8)));
                }
            }
            self.at += 1;
        }
        (self.groups.len() == 1).then_some(())
    }

    /// What may follow a quantifier: `?` for the shortest, `+` to never give back.
    fn quantified(&mut self) {
        match self.peek(0) {
            Some('?') => {
                self.out.push('?');
                self.at += 1;
            }
            Some('+') => {
                self.out.push('+');
                self.at += 1;
                self.slow = true;
            }
            _ => {}
        }
    }

    /// `{2}`, `{2,}`, `{,3}` or `{2,3}`. Any other brace is itself.
    fn counted(&mut self) -> Option<bool> {
        let inner: String = self.source[self.at + 1..]
            .iter()
            .take_while(|&&c| c != '}')
            .collect();
        let digits = |part: &str| part.bytes().all(|digit| digit.is_ascii_digit());
        let (least, most) = match inner.split_once(',') {
            Some((least, most)) => (least, Some(most)),
            None => (inner.as_str(), None),
        };
        let counts = digits(least)
            && most.is_none_or(digits)
            && !(least.is_empty() && most.is_none_or(str::is_empty));
        let closed = self.peek(inner.chars().count() + 1) == Some('}');
        let Some(atom) = self.atom.filter(|_| counts && closed) else {
            return Some(false);
        };
        let least = if least.is_empty() { "0" } else { least };
        let _ = match most {
            Some(most) => write!(self.out, "{{{least},{most}}}"),
            None => write!(self.out, "{{{least}}}"),
        };
        self.at += inner.chars().count() + 2;
        if self.peek(0) == Some('+') {
            // Here a plus repeats the repetition.
            self.out.insert_str(atom, "(?:");
            self.out.push(')');
        } else if self.peek(0) == Some('?') {
            most?;
            self.out.push('?');
            self.at += 1;
        }
        Some(true)
    }

    fn group(&mut self) -> Option<()> {
        let extended = *self.groups.last()?;
        if self.peek(1) != Some('?') {
            self.out.push_str(if self.named { "(?:" } else { "(" });
            self.at += 1;
            self.groups.push(extended);
            return Some(());
        }
        for (open, slow) in [
            ("(?:", false),
            ("(?=", true),
            ("(?!", true),
            ("(?<=", true),
            ("(?<!", true),
            ("(?>", true),
        ] {
            if self.starts(open) {
                self.out.push_str(open);
                self.at += open.len();
                self.groups.push(extended);
                self.slow |= slow;
                return Some(());
            }
        }
        if self.starts("(?#") {
            while self.peek(0)? != ')' {
                self.at += 1;
            }
            self.at += 1;
            return Some(());
        }
        if self.starts("(?<") {
            while self.peek(0)? != '>' {
                self.out.push(self.peek(0)?);
                self.at += 1;
            }
            self.out.push('>');
            self.at += 1;
            self.groups.push(extended);
            return Some(());
        }
        self.flags(extended)
    }

    /// `(?i-mx:` and `(?i)`.
    fn flags(&mut self, mut extended: bool) -> Option<()> {
        self.at += 2;
        let (mut on, mut off) = (String::new(), String::new());
        let mut negated = false;
        loop {
            let c = self.peek(0)?;
            self.at += 1;
            let into = if negated { &mut off } else { &mut on };
            match c {
                '-' => negated = true,
                'm' => into.push('s'),
                'i' => into.push('i'),
                'x' => extended = !negated,
                ':' | ')' => {
                    let minus = if off.is_empty() { "" } else { "-" };
                    if c == ':' {
                        let _ = write!(self.out, "(?{on}{minus}{off}:");
                        self.groups.push(extended);
                    } else {
                        if !on.is_empty() || !off.is_empty() {
                            let _ = write!(self.out, "(?{on}{minus}{off})");
                        }
                        *self.groups.last_mut()? = extended;
                    }
                    return Some(());
                }
                _ => return None,
            }
        }
    }

    /// An escape outside a class. `at` stays on its last character.
    fn escape(&mut self) -> Option<()> {
        self.at += 1;
        let c = self.peek(0)?;
        match c {
            'b' | 'B' | 'A' | 'z' => {
                self.out.push('\\');
                self.out.push(c);
                self.atom = None;
            }
            'Z' => {
                self.out.push_str(r"(?=\n?\z)");
                self.slow = true;
            }
            'R' => self.atom(r"(?:\r\n|[\n\x0B\x0C\r\u{85}\u{2028}\u{2029}])"),
            '1'..='9' => {
                self.atom(&format!(r"(?:\{c})"));
                self.slow = true;
            }
            'k' => {
                self.at += 1;
                let mut name = String::new();
                while self.peek(0)? != '>' {
                    name.push(self.peek(0)?);
                    self.at += 1;
                }
                self.atom(&format!(r"\k{name}>"));
                self.slow = true;
            }
            'G' | 'g' | 'X' | 'K' => return None,
            _ => {
                let set = self.set_or_char()?;
                self.atom(&set);
            }
        }
        Some(())
    }

    /// An escape that is a set of characters or one character, in a form that stands inside and outside a class.
    fn set_or_char(&mut self) -> Option<String> {
        let c = self.peek(0)?;
        let set = match c {
            'w' => format!("[{WORD}]"),
            'W' => format!("[^{WORD}]"),
            'd' => format!("[{DIGIT}]"),
            'D' => format!("[^{DIGIT}]"),
            's' => format!("[{SPACE}]"),
            'S' => format!("[^{SPACE}]"),
            'h' => format!("[{HEX}]"),
            'H' => format!("[^{HEX}]"),
            'p' | 'P' => {
                self.at += 2;
                let mut name = String::new();
                while self.peek(0)? != '}' {
                    name.push(self.peek(0)?);
                    self.at += 1;
                }
                let (name, negated) = match name.strip_prefix('^') {
                    Some(name) => (name, c == 'p'),
                    None => (name.as_str(), c == 'P'),
                };
                property(name, negated)?
            }
            _ => {
                let c = self.char()?;
                format!(r"\x{{{:X}}}", u32::from(c))
            }
        };
        Some(set)
    }

    /// The character an escape stands for.
    fn char(&mut self) -> Option<char> {
        let c = self.peek(0)?;
        Some(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'f' => '\x0c',
            'v' => '\x0b',
            'a' => '\x07',
            'e' => '\x1b',
            '0' => '\0',
            'x' | 'u' => {
                let braced = self.peek(1) == Some('{');
                let most = if c == 'x' { 2 } else { 4 };
                let first = self.at + 1 + usize::from(braced);
                let digits: String = self.source[first..]
                    .iter()
                    .take_while(|c| c.is_ascii_hexdigit())
                    .take(if braced { 6 } else { most })
                    .collect();
                self.at = first + digits.len() - usize::from(!braced);
                if braced && self.peek(0) != Some('}') {
                    return None;
                }
                char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?
            }
            c => c,
        })
    }

    /// A class in brackets. `at` goes past it.
    fn class(&mut self) -> Option<()> {
        self.out.push('[');
        self.at += 1;
        if self.peek(0) == Some('^') {
            self.out.push('^');
            self.at += 1;
        }
        let mut first = true;
        loop {
            let c = self.peek(0)?;
            match c {
                ']' if !first => {
                    self.out.push(']');
                    self.at += 1;
                    return Some(());
                }
                '[' if self.peek(1) == Some(':') => {
                    let name: String = self.source[self.at + 2..]
                        .iter()
                        .take_while(|&&c| c != ':')
                        .collect();
                    self.at += name.chars().count() + 4;
                    let (name, negated) = match name.strip_prefix('^') {
                        Some(name) => (name, true),
                        None => (name.as_str(), false),
                    };
                    self.out.push_str(&property(name, negated)?);
                }
                '[' => self.class()?,
                '&' if self.peek(1) == Some('&') => {
                    self.out.push_str("&&");
                    self.at += 2;
                }
                '\\' if self.peek(1).is_some_and(|c| "wWdDsShHpP".contains(c)) => {
                    self.at += 1;
                    let set = self.set_or_char()?;
                    self.out.push_str(&set);
                    self.at += 1;
                }
                _ => {
                    let start = self.class_char()?;
                    let to = self.peek(1);
                    let range = self.peek(0) == Some('-')
                        && to.is_some_and(|to| to != ']' && to != '[')
                        && !(to == Some('\\')
                            && self.peek(2).is_some_and(|c| "wWdDsShHpP".contains(c)));
                    let _ = write!(self.out, r"\x{{{:X}}}", u32::from(start));
                    if range {
                        self.at += 1;
                        let end = self.class_char()?;
                        let _ = write!(self.out, r"-\x{{{:X}}}", u32::from(end));
                    }
                }
            }
            first = false;
        }
    }

    /// One character of a class. `at` goes past it.
    fn class_char(&mut self) -> Option<char> {
        let mut c = self.peek(0)?;
        if c == '\\' {
            self.at += 1;
            c = if self.peek(0) == Some('b') {
                '\x08'
            } else {
                self.char()?
            };
        }
        self.at += 1;
        Some(c)
    }
}

/// A set of characters by its name, as `\p{…}` and `[[:…:]]` give it.
fn property(name: &str, negated: bool) -> Option<String> {
    let set = match name.to_ascii_lowercase().as_str() {
        "word" => r"\p{Alphabetic}\p{M}\p{Nd}\p{Pc}",
        "alpha" => r"\p{Alphabetic}",
        "alnum" => r"\p{Alphabetic}\p{Nd}",
        "digit" => r"\p{Nd}",
        "space" => r"\p{White_Space}",
        "upper" => r"\p{Uppercase}",
        "lower" => r"\p{Lowercase}",
        "xdigit" => HEX,
        "punct" | "graph" | "print" | "cntrl" | "blank" => return None,
        _ => &format!(r"\p{{{name}}}"),
    };
    let not = if negated { "^" } else { "" };
    Some(format!("[{not}{set}]"))
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "a test that cannot go on fails")]
mod tests {
    use super::*;

    #[test]
    fn rubys_patterns_match_as_in_ruby() {
        for (pattern, flags, text, found) in [
            (r"\w+", 0, "aé", Some("a")),
            (r"[[:alpha:]]+", 0, "aé1", Some("aé")),
            (r"a b # c", 2, "ab", Some("ab")),
            (r"[ #]a", 2, "#a", Some("#a")),
            (r".+", 4, "a\nb", Some("a\nb")),
            (r".+", 0, "a\nb", Some("a")),
            (r"a++a", 0, "aaa", None),
            (r"a{,2}", 0, "aaa", Some("aa")),
            (r"{a}", 0, "{a}", Some("{a}")),
            (r"(?-mix:a.)\/\<", 1, "aB/<", Some("aB/<")),
            (r"[^\W\d]+", 0, "ab1", Some("ab")),
            (r"[\w&&[^b]]+", 0, "abc", Some("a")),
            (r"[a-c\-&~]+", 0, "a-&~d", Some("a-&~")),
            (r"(a)(b)\2\1", 0, "abba", Some("abba")),
            (r"a(?=b)", 0, "ab", Some("a")),
            (r"\u{41}\x42\h", 0, "ABf", Some("ABf")),
            (r"^b", 0, "a", None),
        ] {
            let pattern_of = Pattern::new(pattern, flags).unwrap();
            let at = pattern_of.at(text, 0).unwrap();
            let whole = at.and_then(|groups| groups.all[0].clone());
            assert_eq!(whole.as_deref(), found, "{pattern}");
        }
    }

    #[test]
    fn a_match_sees_what_is_before_it() {
        let line = Pattern::new("^b", 0).unwrap();
        assert!(line.at("a\nb", 2).unwrap().is_some());
        assert!(line.at("ab", 1).unwrap().is_none());
        let after = Pattern::new("(?<=a)b", 0).unwrap();
        assert!(after.at("ab", 1).unwrap().is_some());
    }

    #[test]
    fn every_pattern_of_rouge_is_read() {
        let all = include_str!("../data/rouge.jsonl").lines();
        let patterns = all.take_while(|line| *line != "-");
        let unread = patterns.filter_map(|line| {
            let pattern: serde_json::Value = serde_json::from_str(line).unwrap();
            let source = pattern[1].as_str()?;
            let flags = pattern[2].as_i64()?;
            Pattern::new(source, flags)
                .is_none()
                .then(|| source.to_owned())
        });
        // It calls itself, which neither engine does.
        assert_eq!(unread.collect::<Vec<_>>(), [r"(\{(?:[^\{\}]|(\g<0>))+\})"]);
    }
}
