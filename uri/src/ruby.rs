//! Ported from Ruby's `URI`, the gem uri 1.1.1 (`lib/uri/rfc3986_parser.rb`, `generic.rb` and the files of its schemes;
//! BSD-2-Clause, Copyright (C) 1993-2013 Yukihiro Matsumoto): parsing a URL and writing it again.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use super::{Error, regex};

static PARTS: LazyLock<Regex> = LazyLock::new(|| {
    let part = |more: &str| format!(r"(?:%[0-9A-Fa-f]{{2}}|[!$&-.0-9;=A-Z_a-z~{more}])");
    let user = part(":");
    let name = part("");
    let segment = part(":@/");
    let first = part("@");
    let fragment = part(":@/?");
    let v4 = r"(?:(?:25[0-5]|2[0-4]\d|1\d{2}|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d{2}|[1-9]?\d)";
    let h = "[0-9A-Fa-f]{1,4}";
    let last = format!("(?:{h}:{h}|{v4})");
    let v6 = format!(
        "(?:(?:{h}:){{6}}{last}|::(?:{h}:){{5}}{last}|(?:{h})?::(?:{h}:){{4}}{last}|\
         (?:(?:{h}:)?{h})?::(?:{h}:){{3}}{last}|(?:(?:{h}:){{0,2}}{h})?::(?:{h}:){{2}}{last}|\
         (?:(?:{h}:){{0,3}}{h})?::{h}:{last}|(?:(?:{h}:){{0,4}}{h})?::{last}|\
         (?:(?:{h}:){{0,5}}{h})?::{h}|(?:(?:{h}:){{0,6}}{h})?::)"
    );
    let host = format!(r"(?:\[(?:{v6}|v[0-9A-Fa-f]+\.[!$&-.0-9:;=A-Z_a-z~]+)\]|{name}*)");
    let authority = format!(r"//(?:(?<user>{user}*)@)?(?<host>{host})(?::(?<port>[0-9]*))?");
    let authority_2 = authority
        .replace("<user>", "<user2>")
        .replace("<host>", "<host2>")
        .replace("<port>", "<port2>");
    let tail = |n: &str| format!(r"(?:\?(?<query{n}>[^#]*))?(?:#(?<fragment{n}>{fragment}*))?");
    regex(&format!(
        r"\A(?:(?<scheme>[A-Za-z][+\-.0-9A-Za-z]*):(?:{authority}(?<path>(?:/{segment}*)?)|(?<absolute>/(?:{segment}+)?)|(?<opaque>{segment}+)|){}|(?:{authority_2}(?<path2>(?:/{segment}*)?)|(?<absolute2>/{segment}*)|(?<rootless2>{first}+(?:/{segment}*)?)|){})\z",
        tail(""),
        tail("2"),
    ))
});

/// `URI.parse(text).to_s` of Ruby's own `URI`: whether it takes a text for a URL, and how it writes that again. The
/// scheme is in lower case, and a port the scheme has by itself is left out.
///
/// # Errors
///
/// [`Error::Invalid`] where Ruby raises an error, as for every text that is not ASCII.
pub fn reparse(text: &str) -> Result<String, Error> {
    rewritten(text).ok_or(Error::Invalid)
}

fn rewritten(text: &str) -> Option<String> {
    if !text.is_ascii() {
        return None;
    }
    let parts = PARTS.captures(text)?;
    let part = |name: &str| parts.name(name).map(|part| part.as_str());
    let either = |one: &str, other: &str| part(one).or_else(|| part(other));
    let scheme = part("scheme").map(str::to_lowercase);
    let absolute = part("absolute");
    let mut opaque = part("opaque").map(str::to_owned);
    if absolute.is_some_and(|path| path.starts_with("//")) {
        // Only an authority follows two slashes.
        return None;
    }
    let query = either("query", "query2");
    let query = if let Some(opaque) = opaque.as_mut() {
        if let Some(query) = query {
            let _ = write!(opaque, "?{query}");
        }
        None
    } else {
        match query {
            Some(query) => Some(query_part(query)?),
            None => None,
        }
    };
    let fragment = either("fragment", "fragment2");
    let user_info = either("user", "user2").filter(|user_info| !user_info.is_empty());
    // Without a scheme, nothing after two slashes is no host, and they are not written again.
    let mut host = part("host")
        .or_else(|| part("host2").filter(|host| !host.is_empty() || part("user2").is_some()));
    let given_port = either("port", "port2").filter(|port| !port.is_empty());
    let mut trail = either("path", "path2")
        .or(absolute)
        .or_else(|| either("absolute2", "rootless2"))
        .unwrap_or_default()
        .to_owned();
    let mut default_port = None;
    match scheme.as_deref() {
        Some("mailto") => return mail(opaque, query.as_deref(), fragment),
        Some("ftp") => {
            if opaque.is_some() {
                return None;
            }
            // Its path is relative to where one logs in, and a slash of its own is written out.
            trail = trail.strip_prefix('/').unwrap_or(&trail).to_owned();
            trail = match trail.strip_prefix('/') {
                Some(rest) => format!("/%2F{rest}"),
                None => format!("/{trail}"),
            };
            default_port = Some("21");
        }
        Some("http" | "ws") => default_port = Some("80"),
        Some("https" | "wss") => default_port = Some("443"),
        Some("ldap" | "ldaps") => {
            if fragment.is_some() || opaque.is_some() {
                return None;
            }
            default_port = Some(if scheme.as_deref() == Some("ldap") {
                "389"
            } else {
                "636"
            });
        }
        Some("file") => host = Some(host.filter(|host| *host != "localhost").unwrap_or_default()),
        _ => {}
    }
    let file = scheme.as_deref() == Some("file");
    let mut written = String::new();
    if let Some(scheme) = &scheme {
        let _ = write!(written, "{scheme}:");
    }
    if let Some(opaque) = opaque {
        written.push_str(&opaque);
    } else {
        if host.is_some() || scheme.as_deref() == Some("postgres") {
            written.push_str("//");
        }
        if let Some(user_info) = user_info.filter(|_| !file) {
            let _ = write!(written, "{user_info}@");
        }
        written.push_str(host.unwrap_or_default());
        let given_port = given_port
            .filter(|_| !file)
            .map(|port| port.trim_start_matches('0'))
            .map(|port| if port.is_empty() { "0" } else { port });
        if let Some(port) = given_port.filter(|port| Some(*port) != default_port) {
            let _ = write!(written, ":{port}");
        }
        written.push_str(&trail);
        if let Some(query) = query {
            let _ = write!(written, "?{query}");
        }
    }
    if let Some(fragment) = fragment {
        let _ = write!(written, "#{fragment}");
    }
    Some(written)
}

/// The query as Ruby keeps it: what may not stand in one is escaped.
fn query_part(query: &str) -> Option<String> {
    let query: String = query
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let bytes = query.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    for (at, &byte) in bytes.iter().enumerate() {
        let hex = |at: usize| bytes.get(at).is_some_and(u8::is_ascii_hexdigit);
        if byte == b'%' {
            if bytes.len() > at + 2 && !hex(at + 1) && !hex(at + 2) {
                return None;
            }
            out.push('%');
        } else if matches!(byte, b'!' | b'$' | b'&' | b'('..=b';' | b'=' | b'?'..=b'_' | b'a'..=b'~')
        {
            out.push(char::from(byte));
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    Some(out)
}

/// The URL of a mail address.
fn mail(opaque: Option<String>, query: Option<&str>, fragment: Option<&str>) -> Option<String> {
    let opaque = opaque.or_else(|| query.map(|query| format!("?{query}")))?;
    let (to, headers) = match opaque.split_once('?') {
        Some((to, headers)) => (to, headers),
        None => (opaque.as_str(), ""),
    };
    // Addresses, each ended by a comma or a semicolon but the last.
    let addresses: Vec<&str> = to.split([',', ';']).collect();
    let well_formed = to.is_empty()
        || addresses.iter().enumerate().all(|(at, address)| {
            address.is_empty() && at + 1 == addresses.len()
                || address.split_once('@').is_some_and(|(name, host)| {
                    !name.is_empty() && !host.is_empty() && !host.contains('@')
                })
        });
    if !well_formed {
        return None;
    }
    let mut written = format!("mailto:{to}");
    let headers: Vec<&str> = headers.split('&').collect();
    let last = headers.iter().rposition(|header| !header.is_empty());
    if let Some(last) = last {
        written.push('?');
        written.push_str(&headers[..=last].join("&"));
    }
    if let Some(fragment) = fragment {
        let _ = write!(written, "#{fragment}");
    }
    Some(written)
}
