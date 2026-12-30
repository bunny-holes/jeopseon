//! Ported from Psych 5.1.2 (`lib/psych/visitors/yaml_tree.rb`; MIT, Copyright 2009 Aaron Patterson, et al.): `to_yaml`
//! of a value without shared parts.

use std::sync::LazyLock;

use regex::Regex;

use super::emit::{Emitter, Place, Scalar, Style};
use super::value::{Hash, Value};
use super::{Error, scalar};

/// Writes a value as one document, the text `to_yaml` of Psych 5.1.2 on libyaml 0.2.5 gives with no options of its own.
/// The text depends on the value alone, and ends in a line break. A collection that is in the value twice is written
/// twice: Psych would give it an anchor, and here are none.
///
/// # Errors
///
/// [`Error::Unsupported`] for what has no form here: a [`Value::Tagged`] that is no mapping, and a collection that is a key.
pub fn write(value: &Value) -> Result<String, Error> {
    let mut emitter = Emitter::default();
    emitter.begin();
    write_node(&mut emitter, value, Place::Item)?;
    Ok(emitter.end())
}

fn write_node(emitter: &mut Emitter, value: &Value, place: Place) -> Result<(), Error> {
    match value {
        Value::Array(values) if values.is_empty() => emitter.empty("[", "]"),
        Value::Hash(hash) if hash.is_empty() => emitter.empty("{", "}"),
        Value::Array(values) => {
            let outside = emitter.enter_sequence(place);
            for value in values.iter() {
                emitter.item();
                write_node(emitter, value, Place::Item)?;
            }
            emitter.leave(outside);
        }
        Value::Hash(hash) => write_pairs(emitter, hash)?,
        // As Psych writes the hash of a class of its own.
        Value::Tagged(tagged) if tagged.scalar.is_none() && tagged.seq.is_empty() => {
            emitter.tag(&tagged.tag);
            if tagged.map.is_empty() {
                emitter.empty("{", "}");
            } else {
                write_pairs(emitter, &tagged.map)?;
            }
        }
        _ => with_scalar(value, |scalar| emitter.scalar(scalar, place))?,
    }
    Ok(())
}

fn write_pairs(emitter: &mut Emitter, pairs: &Hash) -> Result<(), Error> {
    let outside = emitter.enter_mapping();
    for (key, value) in pairs.iter() {
        with_scalar(key, |key| emitter.key(key))?;
        write_node(emitter, value, Place::Value)?;
    }
    emitter.leave(outside);
    Ok(())
}

/// Writes a value that is no collection.
fn with_scalar(value: &Value, write: impl FnOnce(Scalar<'_>)) -> Result<(), Error> {
    match value {
        Value::Tagged(tagged) => {
            return Err(Error::Unsupported(format!(
                "writing a value tagged {}",
                tagged.tag
            )));
        }
        Value::Array(_) | Value::Hash(_) => {
            return Err(Error::Unsupported(
                "writing a collection as a key".to_owned(),
            ));
        }
        Value::Nil => write(plain("", None)),
        Value::Str(text) => write(string(text)),
        Value::Sym(name) if name.is_empty() => write(plain("", Some("!ruby/symbol"))),
        Value::Sym(name) => write(plain(&format!(":{name}"), None)),
        Value::Float(number) if number.is_nan() => write(plain(".nan", None)),
        Value::Float(number) if number.is_infinite() => {
            write(plain(if *number > 0.0 { ".inf" } else { "-.inf" }, None));
        }
        _ => write(plain(&value.to_string(), None)),
    }
    Ok(())
}

fn plain<'a>(text: &'a str, tag: Option<&'a str>) -> Scalar<'a> {
    Scalar {
        text,
        tag,
        quotable: false,
        style: Style::Plain,
    }
}

fn string(text: &str) -> Scalar<'_> {
    // A line that begins with what is no letter and has no quote after it.
    static ODD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)^[^\p{L}\p{M}\p{Nd}\p{Pc}][^"]*$"#)
            .expect("the pattern is a constant that compiles")
    });
    if text == "<<" {
        return Scalar {
            text,
            tag: Some("!!str"),
            quotable: false,
            style: Style::SingleQuoted,
        };
    }
    let style = if breaks_inside(text) {
        Style::Literal
    } else if text == "y" || text == "n" || ODD.is_match(text) {
        Style::DoubleQuoted
    } else if !reads_as_string(text) || is_wrong_octal(text) {
        Style::SingleQuoted
    } else {
        Style::Plain
    };
    Scalar {
        text,
        tag: None,
        quotable: true,
        style,
    }
}

/// Whether there is a line break with more than one other line break after it.
fn breaks_inside(text: &str) -> bool {
    let rest = text.strip_suffix('\n').unwrap_or(text);
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    rest.contains('\n')
}

fn reads_as_string(text: &str) -> bool {
    matches!(
        scalar::scan(text),
        scalar::Scalar::Value(Value::Str(_))
            | scalar::Scalar::Time(false)
            | scalar::Scalar::Date(false)
    )
}

/// Whether other readers may take a text for a number: `0` with digits after it, one of them an 8 or a 9.
fn is_wrong_octal(text: &str) -> bool {
    text.strip_prefix('0').is_some_and(|rest| {
        rest.trim_start_matches(|c| ('0'..='7').contains(&c))
            .starts_with(['8', '9'])
    })
}
