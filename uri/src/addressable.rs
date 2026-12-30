//! Ported from the gem Addressable 2.9.0 (`lib/addressable/uri.rb`, `lib/addressable/idna/pure.rb`; Apache-2.0,
//! Copyright (C) Bob Aman), changed: rewritten in Rust, and only what `parse`, `normalize`, `join`, `encode` and
//! `unescape` need.

use std::fmt::{self, Write as _};
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization as _;

use super::{Error, regex};

/// `Addressable::URI`: a URL apart. Its parts are as they are written, until [`Uri::normalize`]. `to_string` puts it
/// together again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Uri {
    scheme: Option<String>,
    user: Option<String>,
    password: Option<String>,
    host: Option<String>,
    /// Its digits, with no zero before them: Ruby's numbers have no end.
    port: Option<String>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

/// The schemes with a host, and the port each has by itself.
const PORTS: [(&str, &str); 13] = [
    ("http", "80"),
    ("https", "443"),
    ("ftp", "21"),
    ("tftp", "69"),
    ("sftp", "22"),
    ("ssh", "22"),
    ("svn+ssh", "22"),
    ("telnet", "23"),
    ("nntp", "119"),
    ("gopher", "70"),
    ("wais", "210"),
    ("ldap", "389"),
    ("prospero", "1525"),
];

static PARTS: LazyLock<Regex> = LazyLock::new(|| {
    regex(r"(?m)^(?:([^:/?#]+):)?(?://([^/?#]*))?([^?#]*)(?:\?([^#]*))?(?:#(.*))?$")
});

/// A path that reads as a scheme and something after it.
static AMBIGUOUS_PATH: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)^[^/:]*:.*$"));

impl Uri {
    /// `Addressable::URI.parse`. It takes nearly any text: one that is no URL is a path.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] where Addressable raises an error, such as for `http://` and `http://a:b`.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let parts = PARTS.captures(text).ok_or(Error::Invalid)?;
        let part = |at: usize| parts.get(at).map(|part| part.as_str());
        Self::of(
            part(1),
            part(2),
            part(3).unwrap_or_default(),
            part(4),
            part(5),
        )
        .ok_or(Error::Invalid)
    }

    fn of(
        scheme: Option<&str>,
        authority: Option<&str>,
        path: &str,
        query: Option<&str>,
        fragment: Option<&str>,
    ) -> Option<Self> {
        let mut uri = Self {
            scheme: scheme.map(str::to_owned),
            path: path.to_owned(),
            query: query.map(str::to_owned),
            fragment: fragment.map(str::to_owned),
            ..Self::default()
        };
        if let Some(authority) = authority {
            uri.set_authority(authority)?;
            if !uri.path.is_empty() && !uri.path.starts_with('/') {
                uri.path.insert(0, '/');
            }
        }
        uri.valid().then_some(uri)
    }

    fn set_authority(&mut self, authority: &str) -> Option<()> {
        // The last `@` before any bracket ends the user.
        let bracket = authority.find(['[', ']']).unwrap_or(authority.len());
        let mut rest = authority;
        if let Some(at) = authority[..bracket].rfind('@') {
            let user_info = strip(&authority[..at]);
            let (user, password) = match user_info.split_once(':') {
                Some((user, password)) => (user, Some(password)),
                None => (user_info, None),
            };
            self.user = Some(user.to_owned());
            self.password = password.map(str::to_owned);
            rest = &authority[at + 1..];
        }
        if let Some(at) = rest.rfind(':')
            && !rest[at + 1..].contains(['@', '[', ']'])
        {
            let port = &rest[at + 1..];
            rest = &rest[..at];
            if !port.is_empty() {
                let port = String::from_utf8(unencode(port.as_bytes())).ok()?;
                if port.is_empty() || !port.bytes().all(|digit| digit.is_ascii_digit()) {
                    return None;
                }
                let port = port.trim_start_matches('0');
                self.port = Some(port.to_owned()).filter(|port| !port.is_empty());
            }
        }
        self.host = Some(rest.to_owned());
        Some(())
    }

    fn valid(&self) -> bool {
        if let Some(scheme) = &self.scheme {
            let mut chars = scheme.chars();
            let formed = chars
                .next()
                .is_some_and(|first| first.is_ascii_alphabetic())
                && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'));
            let with_host = PORTS
                .iter()
                .any(|(known, _)| *known == scheme.to_lowercase());
            let hosted = self.host.as_ref().is_some_and(|host| !host.is_empty());
            if !formed || with_host && !hosted && self.path.is_empty() {
                return false;
            }
        } else if AMBIGUOUS_PATH.is_match(&self.path) {
            return false;
        }
        match &self.host {
            None => !self.path.starts_with("//"),
            Some(host) => {
                let bad = |c: char| {
                    matches!(
                        c,
                        '<' | '>' | '{' | '}' | '/' | '\\' | '?' | '#' | '@' | '"'
                    ) || c.is_whitespace()
                };
                let inner = host
                    .strip_prefix('[')
                    .and_then(|host| host.strip_suffix(']'));
                !host.contains(bad)
                    && inner.is_none_or(|inner| inner.chars().all(|c| c == ':' || is_host(c)))
            }
        }
    }

    /// The scheme, such as `https`.
    #[must_use]
    pub fn scheme(&self) -> Option<&str> {
        self.scheme.as_deref()
    }

    /// The path, empty when there is none.
    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    /// What is after the `#`, empty when nothing is.
    #[must_use]
    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// The last dot of the last name in the path and what is after it, as `.md`: empty when there is none but at the
    /// beginning of the name.
    #[must_use]
    pub fn extname(&self) -> &str {
        let name = self.path.trim_end_matches('/');
        let name = &name[name.rfind('/').map_or(0, |at| at + 1)..];
        let visible = name.trim_start_matches('.');
        visible.rfind('.').map_or("", |at| &visible[at..])
    }

    /// `join`: where `to` leads from here, as section 5.2 of RFC 3986 says. The last name of the path gives way to that of
    /// `to`, and the dots are followed, but not over the first name of a path without a slash before it: `../b` from
    /// `docs/a` is `docs/../b`.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] where Addressable raises an error: what comes out is no URL.
    pub fn join(&self, to: &Self) -> Result<Self, Error> {
        if *to == Self::default() {
            return Ok(self.clone());
        }
        let place = |of: &Self| Self {
            scheme: of.scheme.clone(),
            user: of.user.clone(),
            password: of.password.clone(),
            host: of.host.clone(),
            port: of.port.clone(),
            ..Self::default()
        };
        let mut joined = Self {
            path: without_dots(to.path.clone()),
            query: to.query.clone(),
            fragment: to.fragment.clone(),
            ..place(if to.scheme.is_some() || to.host.is_some() {
                to
            } else {
                self
            })
        };
        if to.scheme.is_none() {
            joined.scheme.clone_from(&self.scheme);
            if to.host.is_none() && to.path.is_empty() {
                joined.path.clone_from(&self.path);
                if to.query.is_none() {
                    joined.query.clone_from(&self.query);
                }
            } else if to.host.is_none() && !to.path.starts_with('/') {
                let above = without_dots(self.path.clone());
                let mut above = if above.contains('/') {
                    LAST_NAME.replace(&above, "/").into_owned()
                } else {
                    String::new()
                };
                if above.is_empty() && self.host.is_some() {
                    above.push('/');
                }
                joined.path = without_dots(above + &to.path);
            }
        }
        if joined.host.is_some() && !joined.path.is_empty() && !joined.path.starts_with('/') {
            joined.path.insert(0, '/');
        }
        if joined.valid() {
            Ok(joined)
        } else {
            Err(Error::Invalid)
        }
    }

    /// The host without the brackets of an IPv6 address.
    #[must_use]
    pub fn hostname(&self) -> Option<&str> {
        let host = self.host.as_deref()?;
        let inner = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'));
        Some(inner.unwrap_or(host))
    }

    fn authority(&self) -> Option<String> {
        let mut authority = String::new();
        if let Some(user) = &self.user {
            authority.push_str(user);
            if let Some(password) = &self.password {
                authority.push(':');
                authority.push_str(password);
            }
            authority.push('@');
        }
        authority.push_str(self.host.as_ref()?);
        if let Some(port) = &self.port {
            let _ = write!(authority, ":{port}");
        }
        Some(authority)
    }

    /// `normalize`: scheme and host in lower case, the host in Punycode, no port the scheme has by itself, the dots of
    /// the path followed, and only those characters escaped that have to be.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] where Addressable raises an error: the host is no UTF-8 once it is unescaped, or what comes
    /// out is no URL.
    pub fn normalize(&self) -> Result<Self, Error> {
        self.normalized().ok_or(Error::Invalid)
    }

    fn normalized(&self) -> Option<Self> {
        let scheme = self.scheme.as_deref().map(str::to_lowercase);
        let scheme = scheme.map(|scheme| {
            if scheme == "ssh+svn" {
                "svn+ssh".to_owned()
            } else {
                scheme
            }
        });
        let web = scheme
            .as_deref()
            .is_some_and(|scheme| scheme.contains("http"));
        let mut authority = None;
        if self.host.is_some() {
            let mut written = String::new();
            let blank = |part: Option<&String>| part.is_none_or(|part| strip(part).is_empty());
            let nobody = web && blank(self.user.as_ref()) && blank(self.password.as_ref());
            if let Some(user) = self.user.as_ref().filter(|_| !nobody) {
                written.push_str(&normalize(strip(user), is_unreserved, false));
                if let Some(password) = &self.password {
                    written.push(':');
                    written.push_str(&normalize(strip(password), is_unreserved, false));
                }
                written.push('@');
            }
            written.push_str(&self.normalized_host()?);
            let usual = PORTS
                .iter()
                .find(|(known, _)| Some(*known) == scheme.as_deref());
            let port = self.port.as_deref();
            if let Some(port) = port.filter(|port| Some(port) != usual.map(|(_, port)| port)) {
                let _ = write!(written, ":{port}");
            }
            authority = Some(written);
        }
        let mut path = self.normalized_path();
        if path.is_empty() && matches!(scheme.as_deref(), Some("http" | "https" | "ftp" | "tftp")) {
            path.push('/');
        }
        let query = self.query.as_ref().map(|query| {
            let pairs = query.split('&').map(|pair| normalize(pair, is_query, true));
            pairs.collect::<Vec<_>>().join("&")
        });
        let fragment = self
            .fragment
            .as_ref()
            .map(|fragment| normalize(fragment, |c| is_pchar(c) || matches!(c, '/' | '?'), false));
        let some = |part: Option<String>| part.filter(|part| !part.is_empty());
        let (query, fragment) = (some(query), some(fragment));
        Self::of(
            scheme.as_deref(),
            authority.as_deref(),
            &path,
            query.as_deref(),
            fragment.as_deref(),
        )
    }

    /// `normalized_host`: the host as a name server takes it, in lower case and Punycode. `None` when there is no host, or
    /// when it is no UTF-8 once it is unescaped.
    #[must_use]
    pub fn normalized_host(&self) -> Option<String> {
        let host = strip(self.host.as_ref()?).to_lowercase();
        if host.is_empty() {
            return Some(host);
        }
        let host = String::from_utf8(unencode(host.as_bytes())).ok()?;
        let mut host = to_ascii(&host);
        if host.ends_with('.') && !host.ends_with("..") && host.len() > 1 {
            host.pop();
        }
        Some(normalize(
            &host,
            |c| is_host(c) || matches!(c, '[' | ':' | ']'),
            false,
        ))
    }

    fn normalized_path(&self) -> String {
        let mut path = self.path.clone();
        if self.scheme.is_none() && AMBIGUOUS_PATH.is_match(&path) {
            path = path.replacen(':', "%2F", 1);
        }
        let segments = strip(&path)
            .split('/')
            .map(|segment| normalize(segment, is_pchar, false));
        without_dots(segments.collect::<Vec<_>>().join("/"))
    }
}

impl fmt::Display for Uri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(scheme) = &self.scheme {
            write!(f, "{scheme}:")?;
        }
        if let Some(authority) = self.authority() {
            write!(f, "//{authority}")?;
        }
        f.write_str(&self.path)?;
        if let Some(query) = &self.query {
            write!(f, "?{query}")?;
        }
        if let Some(fragment) = &self.fragment {
            write!(f, "#{fragment}")?;
        }
        Ok(())
    }
}

/// `Addressable::URI.encode`: escapes what may not stand in each part, and the `%` of what is escaped already.
///
/// # Errors
///
/// [`Error::Invalid`] where Addressable raises an error.
pub fn encode(text: &str) -> Result<String, Error> {
    let uri = Uri::parse(text)?;
    let path = |c: char| is_pchar(c) || c == '/';
    let query = |c: char| path(c) || c == '?';
    let scheme = uri.scheme.as_deref();
    let authority = uri.authority();
    let authority = authority
        .as_deref()
        .map(|part| escape(part.as_bytes(), |c| is_pchar(c) || matches!(c, '[' | ']')));
    let encoded = Uri::of(
        scheme,
        authority.as_deref(),
        &escape(uri.path.as_bytes(), path),
        uri.query
            .map(|part| escape(part.as_bytes(), query))
            .as_deref(),
        uri.fragment
            .map(|part| escape(part.as_bytes(), query))
            .as_deref(),
    );
    encoded.map(|uri| uri.to_string()).ok_or(Error::Invalid)
}

fn is_unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')
}

fn is_host(c: char) -> bool {
    is_unreserved(c) || "!$&'()*+,;=".contains(c)
}

fn is_pchar(c: char) -> bool {
    is_host(c) || matches!(c, ':' | '@')
}

fn is_query(c: char) -> bool {
    is_unreserved(c) || "!$'()*+,=:@/?".contains(c)
}

/// `Addressable::URI.unescape`: puts what each `%41` stands for in its place. A `%` with no two digits after it stays.
///
/// # Errors
///
/// [`Error::Invalid`] when what comes out is not UTF-8, which Ruby keeps as a broken text.
pub fn unescape(text: &str) -> Result<String, Error> {
    String::from_utf8(unencode(text.as_bytes())).map_err(|_| Error::Invalid)
}

/// Replaces `%41` by what it stands for.
fn unencode(bytes: &[u8]) -> Vec<u8> {
    unencode_but(bytes, false)
}

fn unencode_but(bytes: &[u8], leave_plus: bool) -> Vec<u8> {
    let mut plain = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = |at: usize| {
            let digit = char::from(*bytes.get(at)?).to_digit(16)?;
            u8::try_from(digit).ok()
        };
        if bytes[at] == b'%'
            && let (Some(high), Some(low)) = (hex(at + 1), hex(at + 2))
        {
            let byte = high * 16 + low;
            if leave_plus && byte == b'+' {
                plain.extend_from_slice(&bytes[at..at + 3]);
            } else {
                plain.push(byte);
            }
            at += 3;
        } else {
            plain.push(bytes[at]);
            at += 1;
        }
    }
    plain
}

fn escape(bytes: &[u8], keep: impl Fn(char) -> bool) -> String {
    let mut escaped = String::with_capacity(bytes.len());
    for &byte in bytes {
        if byte.is_ascii() && keep(char::from(byte)) {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    escaped
}

/// `normalize_component`: undoes all escapes, then escapes what `keep` does not take. A query leaves its escaped plus
/// as it is.
fn normalize(part: &str, keep: impl Fn(char) -> bool, in_query: bool) -> String {
    let plain = match String::from_utf8(unencode_but(part.as_bytes(), in_query)) {
        Ok(plain) => plain.nfc().collect::<String>(),
        Err(invalid) => {
            let keep = |c: char| is_pchar(c) || matches!(c, '/' | '?' | '#' | '[' | ']');
            return escape(invalid.as_bytes(), keep);
        }
    };
    if !in_query {
        return escape(plain.as_bytes(), keep);
    }
    let parts = plain.split(['%']).enumerate().map(|(at, part)| {
        let escaped = |part: &str| escape(part.as_bytes(), &keep);
        match part.get(..2) {
            _ if at == 0 => escaped(part),
            Some("2B" | "2b") => format!("%2B{}", escaped(&part[2..])),
            _ => format!("%25{}", escaped(part)),
        }
    });
    parts.collect()
}

static DOT: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)/\./|/\.$"));
static UP: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)/([^/]*)/\.\./|/([^/]*)/\.\.$"));
static LEADING_DOTS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)^\.\.?/?"));
static UP_FROM_ROOT: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)^/\.\.?/|^(?:/\.\.?)+/?$"));
/// The last name of a path, and the slash before it.
static LAST_NAME: LazyLock<Regex> = LazyLock::new(|| regex(r"(?m)/[^/]+$"));

/// `normalize_path`: follows the dots of a path.
fn without_dots(mut path: String) -> String {
    fn step(path: &mut String, pattern: &Regex, by: &str) -> bool {
        let found = pattern.is_match(path);
        if found {
            *path = pattern.replace_all(path, by).into_owned();
        }
        found
    }
    loop {
        if step(&mut path, &DOT, "/") {
            continue;
        }
        let above = UP.captures(&path).map(|pair| {
            let name = |at: usize| pair.get(at).map_or("", |name| name.as_str()).to_owned();
            (
                name(1),
                name(2),
                pair.get(1).is_some(),
                pair.get(2).is_some(),
            )
        });
        if let Some((parent, current, has_parent, has_current)) = above {
            let dots = |name: &str, given: bool| given && matches!(name, "." | "..");
            if !dots(&parent, has_parent) || !dots(&current, has_current) {
                let pattern = format!(
                    r"(?m)/{}/\.\./|(/{}/\.\.$)",
                    regex::escape(&parent),
                    regex::escape(&current)
                );
                if Regex::new(&pattern).is_ok_and(|pattern| step(&mut path, &pattern, "/")) {
                    continue;
                }
            }
        }
        if !step(&mut path, &LEADING_DOTS, "") && !step(&mut path, &UP_FROM_ROOT, "/") {
            return path;
        }
    }
}

/// `Addressable::IDNA.to_ascii`: each part of a name that is not ASCII in Punycode.
fn to_ascii(host: &str) -> String {
    let host: String = host.nfkc().collect();
    if host.is_ascii() {
        return host;
    }
    let lower = |c: char| {
        let mut lower = c.to_lowercase();
        match (lower.next(), lower.next()) {
            (Some(lower), None) => lower,
            _ if c == '\u{130}' => 'i',
            _ => c,
        }
    };
    let host: String = host.chars().map(lower).collect();
    // Ruby's `split` leaves out what is empty at the end.
    let parts = host.trim_end_matches('.').split('.').map(|part| {
        if part.is_ascii() {
            part.to_owned()
        } else {
            format!("xn--{}", punycode(part))
        }
    });
    parts.collect::<Vec<_>>().join(".")
}

/// RFC 3492.
fn punycode(part: &str) -> String {
    const BASE: u32 = 36;
    let digit = |value: u32| {
        let value = u8::try_from(value).unwrap_or_default();
        char::from(if value < 26 {
            b'a' + value
        } else {
            b'0' + value - 26
        })
    };
    let points: Vec<u32> = part.chars().map(u32::from).collect();
    let mut out: String = part.chars().filter(char::is_ascii).collect();
    let basic = u32::try_from(out.len()).unwrap_or(u32::MAX);
    let mut done = basic;
    if basic > 0 {
        out.push('-');
    }
    let (mut next, mut delta, mut bias) = (128_u32, 0_u32, 72_u32);
    while let Some(least) = points.iter().copied().filter(|&point| point >= next).min() {
        delta = delta.saturating_add((least - next).saturating_mul(done + 1));
        next = least;
        for &point in &points {
            if point < next {
                delta = delta.saturating_add(1);
            }
            if point != next {
                continue;
            }
            let mut rest = delta;
            let mut k = BASE;
            loop {
                let threshold = k.saturating_sub(bias).clamp(1, 26);
                if rest < threshold {
                    break;
                }
                out.push(digit(threshold + (rest - threshold) % (BASE - threshold)));
                rest = (rest - threshold) / (BASE - threshold);
                k += BASE;
            }
            out.push(digit(rest));
            delta = if done == basic {
                delta / 700
            } else {
                delta / 2
            };
            delta += delta / (done + 1);
            let mut k = 0;
            while delta > (BASE - 1) * 26 / 2 {
                delta /= BASE - 1;
                k += BASE;
            }
            bias = k + BASE * delta / (delta + 38);
            delta = 0;
            done += 1;
        }
        delta = delta.saturating_add(1);
        next += 1;
    }
    out
}

/// `String#strip`: without the ASCII space at both ends.
fn strip(text: &str) -> &str {
    text.trim_matches(['\0', '\t', '\n', '\x0b', '\x0c', '\r', ' '])
}
