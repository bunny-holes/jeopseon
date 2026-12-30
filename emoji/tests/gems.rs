//! The crate against Ruby: in `tests/corpus/emoji.jsonl` a line with `emoji` has what `tanuki_emoji` 0.13.0 knows of
//! one (itself, its name, version and description) under all its `names` and `forms`, and a line with `text` where
//! `unicode-emoji` 4.0.4 `found` emoji in it, in characters.

use std::error::Error;

use jeopseon_emoji::{Emoji, find};
use serde_json::{Value, json};

const CORPUS: &str = include_str!("corpus/emoji.jsonl");

fn shown(emoji: Option<&Emoji>) -> Value {
    emoji.map_or(Value::Null, |emoji| {
        json!([emoji.text, emoji.name, emoji.version, emoji.description])
    })
}

#[test]
fn emoji_are_those_of_the_gems() -> Result<(), Box<dyn Error>> {
    for line in CORPUS.lines() {
        let case: Value = serde_json::from_str(line)?;
        let all = |key: &str| {
            case[key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
        };
        for name in all("names") {
            assert_eq!(shown(Emoji::named(name)), case["emoji"], "{name}");
        }
        for form in all("forms") {
            assert_eq!(shown(Emoji::of(form)), case["emoji"], "{form}");
        }
        if let Some(text) = case["text"].as_str() {
            let characters = |at: usize| text[..at].chars().count();
            let found: Value = find(text)
                .map(|place| json!([characters(place.start), characters(place.end)]))
                .collect();
            assert_eq!(found, case["found"], "{text:?}");
        }
    }
    Ok(())
}

#[test]
fn what_is_no_emoji_is_none() {
    assert_eq!(Emoji::named(":smile:"), None);
    assert_eq!(Emoji::of("a"), None);
    assert_eq!(find("12 #3 가나 a:b").next(), None);
    assert_eq!(find("").next(), None);
}
