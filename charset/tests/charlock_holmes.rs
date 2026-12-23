//! The crate against Ruby: `tests/corpus/charlock_holmes.jsonl` has what `CharlockHolmes` 0.7.9 on ICU 78.3 answered
//! for the bytes `hex`, searched for NUL in their first `scan` bytes. `best` is the answer of `detect` (`null`,
//! `"binary"` or an encoding with its confidence), `all` every text answer of `detect_all`, and `of` says what the
//! bytes are.

use std::error::Error;

use jeopseon_charset::{Detection, Guess, detect, guesses};
use serde_json::{Value, json};

const CORPUS: &str = include_str!("corpus/charlock_holmes.jsonl");

fn bytes(hex: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let digits = hex.as_bytes().as_chunks::<2>().0;
    digits
        .iter()
        .map(|pair| Ok(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?))
        .collect()
}

fn shown(guess: Guess) -> Value {
    json!([guess.charset.name(), guess.confidence])
}

#[test]
fn bytes_are_what_charlock_holmes_says() -> Result<(), Box<dyn Error>> {
    let mut wrong = Vec::new();
    for line in CORPUS.lines() {
        let case: Value = serde_json::from_str(line)?;
        let data = bytes(case["hex"].as_str().ok_or("a line has no bytes")?)?;
        let scan = usize::try_from(case["scan"].as_u64().ok_or("a line has no scan")?)?;
        let best = match detect(&data, scan) {
            None => Value::Null,
            Some(Detection::Binary) => json!("binary"),
            Some(Detection::Text(guess)) => shown(guess),
        };
        let all: Vec<Value> = guesses(&data).into_iter().map(shown).collect();
        if best != case["best"] || json!(all) != case["all"] {
            wrong.push(format!("{}: {best}, {all:?}\n  not {case}", case["of"]));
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
