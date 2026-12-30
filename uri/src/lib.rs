//! URLs as Ruby programs read and write them, with what the gem Addressable 2.9.0 and Ruby's own `URI` 1.1.1 make of
//! each. The two do not agree with each other, nor with what a browser does.
//!
//! ```
//! use jeopseon_uri::{Uri, encode, reparse};
//!
//! let uri = Uri::parse("HTTP://exämple.org:80/a/../b?q=%41")?.normalize()?;
//! assert_eq!(uri.to_string(), "http://xn--exmple-cua.org/b?q=A");
//! assert_eq!(encode("http://a.org/{x}")?, "http://a.org/%7Bx%7D");
//! assert_eq!(Uri::parse("/docs/a")?.join(&Uri::parse("../b.md#c")?)?.to_string(), "/b.md#c");
//!
//! assert_eq!(reparse("HTTP://a.org:80")?, "http://a.org");
//! assert!(reparse("http://a.org/{x}").is_err());
//! # Ok::<(), jeopseon_uri::Error>(())
//! ```
//!
//! # What is here
//!
//! | Here | In Ruby |
//! | --- | --- |
//! | [`Uri::parse`], `to_string` | `Addressable::URI.parse`, `#to_s` |
//! | [`Uri::scheme`], [`Uri::hostname`], [`Uri::path`], [`Uri::extname`], [`Uri::fragment`], [`Uri::normalized_host`] | the methods of the same names |
//! | [`Uri::join`] | `Addressable::URI#join` of another URI |
//! | [`Uri::normalize`] | `Addressable::URI#normalize`, with the IDNA of `addressable/idna/pure` |
//! | [`encode`], [`unescape`] | `Addressable::URI.encode` and `.unescape` of a whole text |
//! | [`reparse`] | `URI.parse(text).to_s`, with the rules for `ftp`, `file`, `http`, `https`, `ldap`, `ldaps`, `mailto`, `ws` and `wss` |
//!
//! Nothing else of the two is: no `heuristic_parse`, no templates, no query values, no parts of a `URI`, no
//! `URI.extract`, no requests.
//!
//! # What it is
//!
//! A Rust implementation written here, ported from both; each file names its origin. It is for an app that must take
//! and write a link as a Ruby program does. An app with links of its own takes the crate `url`, which does what
//! browsers do. `regex` and `unicode-normalization` are under it, and none of their types is in its API.
//!
//! A URL from outside is a claim: an app bounds its length first, since the time to follow the dots of a path grows
//! faster than the path.

#![forbid(unsafe_code)]

mod addressable;
mod ruby;

use regex::Regex;

pub use addressable::{Uri, encode, unescape};
pub use ruby::reparse;

/// Why a text is no URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The Ruby library raises an error for it, or makes a broken text of it.
    #[error("not a URL")]
    Invalid,
}

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is a constant that compiles")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::too_many_lines, reason = "one line for each URL")]
    fn urls_are_read_as_ruby_does() {
        // The text, then `Addressable::URI.parse(text).normalize`, `URI.parse(text)` and
        // `Addressable::URI.encode(text)`.
        for (text, normal, ruby, encoded) in [
            (
                "http://exämple.org",
                Some("http://xn--exmple-cua.org/"),
                None,
                Some("http://ex%C3%A4mple.org"),
            ),
            (
                "http://例え.テスト/a",
                Some("http://xn--r8jz45g.xn--zckzah/a"),
                None,
                Some("http://%E4%BE%8B%E3%81%88.%E3%83%86%E3%82%B9%E3%83%88/a"),
            ),
            (
                "http://XN--abc.com/",
                Some("http://xn--abc.com/"),
                Some("http://XN--abc.com/"),
                Some("http://XN--abc.com/"),
            ),
            (
                "http://a..b.com.",
                Some("http://a..b.com/"),
                Some("http://a..b.com."),
                Some("http://a..b.com."),
            ),
            (
                "http://faß.de",
                Some("http://xn--fa-hia.de/"),
                None,
                Some("http://fa%C3%9F.de"),
            ),
            (
                "http://%E4%BE%8B.com",
                Some("http://xn--fsq.com/"),
                Some("http://%E4%BE%8B.com"),
                Some("http://%25E4%25BE%258B.com"),
            ),
            (
                "http://\u{202e}a.com",
                Some("http://xn--a-pin.com/"),
                None,
                Some("http://%E2%80%AEa.com"),
            ),
            (
                "javascript:x",
                Some("javascript:x"),
                Some("javascript:x"),
                Some("javascript:x"),
            ),
            (
                "HTTP://A.com:80/%7e/../b?q=%41&&b#%41é",
                Some("http://a.com/b?q=A&&b#A%C3%A9"),
                None,
                Some("HTTP://A.com:80/%257e/../b?q=%2541&&b#%2541%C3%A9"),
            ),
            ("http://", None, Some("http://"), None),
            ("http:a", Some("http:a"), Some("http:a"), Some("http:a")),
            ("//a/b", Some("//a/b"), Some("//a/b"), Some("//a/b")),
            ("a:b:c", Some("a:b:c"), Some("a:b:c"), Some("a:b:c")),
            ("1a:b", None, None, None),
            ("/a//b", Some("/a//b"), Some("/a//b"), Some("/a//b")),
            ("a%zz", Some("a%25zz"), None, Some("a%25zz")),
            ("http://a:b", None, None, None),
            (
                "http://[::1]/",
                Some("http://[::1]/"),
                Some("http://[::1]/"),
                Some("http://[::1]/"),
            ),
            (
                "http://a_b.com/{x}",
                Some("http://a_b.com/%7Bx%7D"),
                None,
                Some("http://a_b.com/%7Bx%7D"),
            ),
            (
                "mailto:a@b",
                Some("mailto:a@b"),
                Some("mailto:a@b"),
                Some("mailto:a@b"),
            ),
            (
                "x.y:80/a",
                Some("x.y:80/a"),
                Some("x.y:80/a"),
                Some("x.y:80/a"),
            ),
            ("./a:b", None, Some("./a:b"), Some("./a:b")),
            (
                "ftp://a.b",
                Some("ftp://a.b/"),
                Some("ftp://a.b/"),
                Some("ftp://a.b"),
            ),
            (
                "ftp://a//b",
                Some("ftp://a//b"),
                Some("ftp://a/%2Fb"),
                Some("ftp://a//b"),
            ),
            (
                "https://@a/",
                Some("https://a/"),
                Some("https://a/"),
                Some("https://@a/"),
            ),
        ] {
            let normalized = Uri::parse(text).and_then(|uri| uri.normalize());
            let normalized = normalized.map(|uri| uri.to_string()).ok();
            assert_eq!(normalized.as_deref(), normal, "normalize {text}");
            assert_eq!(reparse(text).ok().as_deref(), ruby, "URI {text}");
            assert_eq!(encode(text).ok().as_deref(), encoded, "encode {text}");
        }
    }
}
