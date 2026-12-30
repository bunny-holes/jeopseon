//! The crate against Ruby: `tests/corpus/psych.jsonl` has what Psych 5.1.2 on libyaml 0.2.5 (Ruby 3.3) answered for each text
//! `y`, read with the tag `!reference` allowed. `v` is the value, `dump` what `to_yaml` writes of it once its keys are
//! strings, `error` the message it was refused with, `raise` another exception, and `deep` stands where Ruby's stack
//! or the limit of the recording ended before an answer.

use std::error::Error as StdError;

use jeopseon_yaml::{Error, Hash, Options, Value, float, read, write};
use serde_json::{Value as Json, json};

const CORPUS: &str = include_str!("corpus/psych.jsonl");

fn options() -> Options {
    Options::new().tag("!reference", "Reference")
}

/// A value in the form the answers are recorded in.
fn shown(value: &Value) -> Json {
    match value {
        Value::Nil => json!(["nil"]),
        Value::Bool(value) => json!(["bool", value]),
        Value::Int(_) | Value::BigInt(_) => json!(["int", value.to_string()]),
        Value::Float(value) => json!(["float", float(*value)]),
        Value::Str(text) => json!(["str", **text]),
        Value::Sym(name) => json!(["sym", **name]),
        Value::Array(values) => json!(["seq", values.iter().map(shown).collect::<Vec<_>>()]),
        Value::Hash(hash) => shown_pairs(hash),
        Value::Tagged(tagged) => json!([
            "ref",
            tagged
                .scalar
                .as_deref()
                .map_or(json!(["nil"]), |text| json!(["str", text])),
            json!(["seq", tagged.seq.iter().map(shown).collect::<Vec<_>>()]),
            shown_pairs(&tagged.map),
        ]),
    }
}

fn shown_pairs(hash: &Hash) -> Json {
    let pairs: Vec<_> = hash
        .iter()
        .map(|(key, value)| json!([shown(key), shown(value)]))
        .collect();
    json!(["map", pairs])
}

/// The value with strings for keys, as it was when it was written.
fn with_string_keys(value: &Value) -> Value {
    match value {
        Value::Array(values) => Value::array(values.iter().map(with_string_keys).collect()),
        Value::Hash(hash) => Value::hash(
            hash.iter()
                .map(|(key, value)| (Value::str(key.to_string()), with_string_keys(value)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

/// Whether what is here for a line of the corpus is what Psych answered. Not knowing is no wrong answer.
fn holds(case: &Json, text: &str) -> bool {
    match read(text, &options()) {
        Ok(value) => {
            (case["v"].is_null() || case["v"] == shown(&value))
                && case["error"].is_null()
                && case["raise"].is_null()
                && (case["dump"].is_null()
                    || write(&with_string_keys(&value)).as_deref() == Ok(as_str(&case["dump"])))
        }
        Err(error @ (Error::Syntax { .. } | Error::Disallowed(_))) => {
            case["error"] == json!(error.to_string())
        }
        Err(Error::Number) => as_str(&case["raise"]).starts_with("ArgumentError"),
        Err(Error::TooDeep) => case["deep"] == true,
        Err(Error::Unsupported(_)) => true,
        Err(_) => false,
    }
}

fn as_str(json: &Json) -> &str {
    json.as_str().unwrap_or("")
}

#[test]
fn texts_are_read_and_written_as_psych_does() -> Result<(), Box<dyn StdError>> {
    let mut wrong = Vec::new();
    let mut unsupported = 0;
    for line in CORPUS.lines() {
        let case: Json = serde_json::from_str(line)?;
        let text = case["y"].as_str().ok_or("a line has no text")?;
        let ours = read(text, &options());
        unsupported += usize::from(matches!(ours, Err(Error::Unsupported(_))));
        if !holds(&case, text) {
            let written = ours
                .as_ref()
                .ok()
                .map(|value| write(&with_string_keys(value)));
            wrong.push(format!(
                "{case}\n  ours: {:?}\n  {written:?}",
                ours.as_ref().map(shown)
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    // So few that the corpus says something.
    assert!(unsupported < 20, "{unsupported} are not supported");
    Ok(())
}

#[test]
fn a_tag_is_allowed_only_when_the_app_says_so() {
    let value = read("!it [a, 1]", &Options::new().tag("!it", "Some::It")).expect("it is allowed");
    let Value::Tagged(tagged) = &value else {
        panic!("{value:?} is not tagged");
    };
    assert_eq!((&*tagged.tag, &*tagged.class), ("!it", "Some::It"));
    assert_eq!(tagged.seq, [Value::str("a"), Value::Int(1)]);
    assert_eq!(value.inspect(), "#<Some::It>");
    // A tag Psych does not know is as good as none.
    assert_eq!(
        read("!it [a, 1]", &Options::new()),
        Ok(Value::array(vec!["a".into(), 1.into()]))
    );
}

#[test]
fn aliases_do_not_go_deeper_than_what_is_written_out() {
    // Each line has the one before in it.
    let chain = |lines: usize, item: &str| {
        (1..lines).fold("a0: &a0 {x: 1}\n".to_owned(), |text, line| {
            text + &format!(
                "a{line}: &a{line} {}\n",
                item.replace('?', &format!("*a{}", line - 1))
            )
        })
    };
    assert!(read(&chain(100, "[?]"), &Options::new()).is_ok());
    assert_eq!(
        read(&chain(100_000, "[?]"), &Options::new()),
        Err(Error::TooDeep)
    );
    // What is merged is no deeper for it.
    let merged = read(&chain(1000, "{<<: ?, y: 2}"), &Options::new()).expect("it is flat");
    let last = merged.as_hash().and_then(|hash| hash.at(&"a999".into()));
    assert_eq!(
        last.map(Value::inspect).as_deref(),
        Some(r#"{"x"=>1, "y"=>2}"#)
    );
    assert!(read(&chain(1000, "{<<: [?, {z: 3}]}"), &Options::new()).is_ok());
}

/// Reads with a limit on size.
fn sized(text: &str, max_size: usize) -> Result<Value, Error> {
    read(text, &Options::new().max_size(max_size))
}

#[test]
fn a_small_text_does_not_unfold_into_a_large_value() {
    // Nine times as many with each line: 9^20 at the end.
    let bomb = (1..20).fold("a0: &a0 [x]\n".to_owned(), |text, line| {
        let nine = vec![format!("*a{}", line - 1); 9].join(", ");
        text + &format!("a{line}: &a{line} [{nine}]\n")
    });
    assert_eq!(read(&bomb, &Options::new()), Err(Error::TooLarge));
    // The same with a long text.
    let long = format!(
        "a: &a {}\nb: [{}]\n",
        "x".repeat(100_000),
        ["*a"; 1000].join(",")
    );
    assert_eq!(read(&long, &Options::new()), Err(Error::TooLarge));
    // What `<<` copies counts even where it is thrown away at once.
    let keys = (0..1000).fold(String::new(), |text, key| text + &format!("  k{key}: 1\n"));
    let copies = "b: {<<: *a}\n".repeat(10_000);
    assert_eq!(
        read(&format!("a: &a\n{keys}{copies}"), &Options::new()),
        Err(Error::TooLarge)
    );
}

#[test]
fn a_size_is_that_of_every_value_with_its_text() {
    // The hash, its keys, the sequence twice with its values: 9 values, and 2 + 2 * 3 bytes of text.
    let text = "{a: &x [bc, 1], b: *x}";
    let size = 9 * 64 + 8;
    assert!(sized(text, size).is_ok());
    assert_eq!(sized(text, size - 1), Err(Error::TooLarge));
    // A key that comes again replaces the value, and what is merged counts once.
    let text = "{<<: [{a: bc}, {a: bcdef}], a: b}";
    assert_eq!(sized(text, 0), Err(Error::TooLarge));
    assert!(sized(text, 1000).is_ok());
}

#[test]
fn a_depth_is_that_of_collections_in_one_another() {
    let two = Options::new().max_depth(2);
    for (text, fits) in [
        ("[[a]]", true),
        ("[[[]]]", false),
        ("{a: &a [b], c: *a}", true),
        ("{a: &a [b], c: [*a]}", false),
        ("{? [a] : b}", true),
        ("{<<: {a: [b]}}", false),
        ("{<<: {a: b}}", true),
    ] {
        let read = read(text, &two);
        assert_eq!(read.is_ok(), fits, "{text}: {read:?}");
    }
    let nested = |depth: usize| "[".repeat(depth) + &"]".repeat(depth);
    let any = Options::new().max_depth(usize::MAX);
    assert!(read(&nested(128), &any).is_ok());
    assert_eq!(read(&nested(129), &any), Err(Error::TooDeep));
}

#[test]
fn a_syntax_error_tells_its_place() {
    let error = read("a: [\n", &Options::new()).expect_err("it does not end");
    let Error::Syntax {
        problem,
        context,
        line,
        column,
    } = &error
    else {
        panic!("{error:?}");
    };
    assert_eq!(problem, "did not find expected node content");
    assert_eq!(context.as_deref(), Some("while parsing a flow node"));
    assert_eq!(
        error.to_string(),
        format!("(<unknown>): {problem} while parsing a flow node at line {line} column {column}")
    );
}

#[test]
fn a_date_is_a_text_where_the_app_says_so() {
    let text = "on: 2031-02-03\nat: 2031-02-03 04:05:06.7 Z\nas: '2031-02-03'\n";
    assert!(matches!(
        read(text, &Options::new()),
        Err(Error::Disallowed(_))
    ));
    let value = read(text, &Options::new().dates_as_text()).expect("dates are texts");
    let texts: Vec<_> = value
        .as_hash()
        .expect("it is a mapping")
        .values()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(
        texts,
        ["2031-02-03", "2031-02-03 04:05:06.7 Z", "2031-02-03"]
    );
}

#[test]
fn a_mapping_with_a_tag_is_written_as_a_hash_of_another_class() {
    let options = Options::new().tag("!ruby/hash:Own", "Own");
    for text in [
        "---\nd: !ruby/hash:Own\n  x: 1\n",
        "---\nl:\n- !ruby/hash:Own\n  a: 1\n  b: !ruby/hash:Own {}\n",
        "--- !ruby/hash:Own\na: 1\n",
    ] {
        let value = read(text, &options).expect("the tag is allowed");
        assert_eq!(write(&value).as_deref(), Ok(text));
    }
}

#[test]
fn what_cannot_be_written_is_told() {
    let tagged = read("!reference a", &options()).expect("it is allowed");
    let pair = Value::hash(
        [(Value::array(Vec::new()), Value::Nil)]
            .into_iter()
            .collect(),
    );
    for value in [tagged.clone(), Value::array(vec![tagged]), pair] {
        assert!(
            matches!(write(&value), Err(Error::Unsupported(_))),
            "{value:?}"
        );
    }
}
