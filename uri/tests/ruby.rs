//! The crate against Ruby: `tests/corpus/uri.jsonl` has for each `text` what Addressable 2.9.0 and `URI` 1.1.1 made of
//! it on Ruby 3.3: `parsed` (scheme, host name, path and the whole again), `normalized`, `encoded`, `unescaped`, and
//! `ruby` for `URI`. `false` stands for an error, and for a text that is not UTF-8.

use std::error::Error as StdError;

use jeopseon_uri::{Error, Uri, encode, reparse, unescape};
use serde_json::{Value, json};

const CORPUS: &str = include_str!("corpus/uri.jsonl");

fn shown(answer: Result<String, Error>) -> Value {
    answer.map_or(Value::Bool(false), Value::String)
}

#[test]
fn a_host_is_in_punycode() -> Result<(), Error> {
    let host = |text: &str| Uri::parse(text).map(|uri| uri.normalized_host());
    assert_eq!(
        host("//EX\u{e4}MPLE.org.:80/a")?.as_deref(),
        Some("xn--exmple-cua.org")
    );
    assert_eq!(host("/a")?, None);
    assert_eq!(host("//%ff/")?, None);
    Ok(())
}

#[test]
fn urls_are_what_ruby_makes_of_them() -> Result<(), Box<dyn StdError>> {
    let mut wrong = Vec::new();
    for line in CORPUS.lines() {
        let case: Value = serde_json::from_str(line)?;
        let text = case["text"].as_str().ok_or("a line has no text")?;
        let uri = Uri::parse(text);
        let parsed = uri.as_ref().map_or(Value::Bool(false), |uri| {
            json!([uri.scheme(), uri.hostname(), uri.path(), uri.to_string()])
        });
        let normalized = uri
            .and_then(|uri| uri.normalize())
            .map(|uri| uri.to_string());
        for (what, ours) in [
            ("parsed", parsed),
            ("normalized", shown(normalized)),
            ("encoded", shown(encode(text))),
            ("unescaped", shown(unescape(text))),
            ("ruby", shown(reparse(text))),
        ] {
            if ours != case[what] {
                wrong.push(format!("{text:?} {what}: {ours}\n  not {}", case[what]));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    Ok(())
}
