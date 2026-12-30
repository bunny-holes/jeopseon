//! The crate against Ruby: `tests/corpus/rouge.jsonl` has Rouge 5.1.0's own demo of each language (MIT,
//! `LICENSE-ROUGE`) and what Rouge made of it: `[class, characters]` for each token of the whole `text`, and in
//! `tokens_cut` for its first `cut` characters, where strings and blocks end in the middle.

use std::error::Error as StdError;
use std::time::{Duration, Instant};

use jeopseon_highlight::{Error, Language, Token};
use serde_json::{Value, json};

const CORPUS: &str = include_str!("corpus/rouge.jsonl");

fn shown(tokens: &[Token]) -> Value {
    let pairs = tokens
        .iter()
        .map(|token| json!([token.class, token.text.chars().count()]));
    pairs.collect()
}

#[test]
fn code_is_cut_as_rouge_cuts_it() -> Result<(), Box<dyn StdError>> {
    let (mut cases, mut wrong, mut unsupported) = (0, Vec::new(), Vec::new());
    for line in CORPUS.lines() {
        let case: Value = serde_json::from_str(line)?;
        let tag = case["names"][0].as_str().ok_or("a line has no name")?;
        for name in case["names"].as_array().into_iter().flatten() {
            let found = name.as_str().and_then(Language::named);
            assert_eq!(found.map(Language::tag), Some(tag), "{name}");
        }
        let language = Language::named(tag).ok_or("a language is not known")?;
        let text = case["text"].as_str().ok_or("a line has no text")?;
        let length = usize::try_from(case["cut"].as_u64().ok_or("a line has no cut")?)?;
        let cut: String = text.chars().take(length).collect();
        for (text, expected) in [(text, &case["tokens"]), (&cut, &case["tokens_cut"])] {
            cases += 1;
            match language.lex(text, None) {
                Ok(tokens) => {
                    let whole: String = tokens.iter().map(|token| token.text.as_str()).collect();
                    if shown(&tokens) != *expected || whole != text {
                        wrong.push(format!("{tag}: {}\n  not {expected}", shown(&tokens)));
                    }
                }
                Err(Error::Unsupported(_)) => unsupported.push(tag.to_owned()),
                Err(error) => wrong.push(format!("{tag}: {error}")),
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {cases} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    unsupported.dedup();
    assert_eq!(unsupported, UNSUPPORTED);
    Ok(())
}

/// The languages whose demos ask for what is not here.
const UNSUPPORTED: [&str; 6] = ["addmusick", "escape", "j", "openedge", "rocq", "wollok"];

#[test]
fn a_terminal_has_prompts_and_output() {
    let console = Language::named("shell_session").expect("it is known");
    assert_eq!(console.tag(), "console");
    let tokens = console.lex("$ ls\na\n", None).expect("it is supported");
    assert_eq!(
        shown(&tokens),
        json!([["gp", 1], ["w", 1], ["nb", 2], ["", 1], ["go", 2]])
    );
}

#[test]
fn plain_text_is_one_token_and_an_unknown_name_none() {
    let plain = Language::named("text").expect("it is known");
    assert_eq!(plain.tag(), "plaintext");
    assert_eq!(
        shown(&plain.lex("a <b>\n", None).expect("nothing can fail")),
        json!([["", 6]])
    );
    assert_eq!(plain.lex("", None), Ok(Vec::new()));
    assert_eq!(Language::named("nope"), None);
}

#[test]
fn it_stops_when_its_time_is_over() {
    let ruby = Language::named("ruby").expect("it is known");
    let now = Instant::now();
    assert_eq!(ruby.lex("a = 1", Some(now)), Err(Error::Late));
    assert!(
        ruby.lex("a = 1", Some(now + Duration::from_secs(60)))
            .is_ok()
    );
}
