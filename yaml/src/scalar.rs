//! Ported from Psych 5.1.2 (`lib/psych/scalar_scanner.rb`; MIT, Copyright 2009 Aaron Patterson, et al.): what a plain
//! scalar is, YAML 1.1 with Ruby's own additions.

use std::fmt::Write as _;
use std::sync::LazyLock;

use regex::Regex;

use super::value::Value;

/// What Psych makes of the text of a scalar.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Scalar {
    Value(Value),
    /// A text in the form of a time; whether there is such a time.
    Time(bool),
    /// A text in the form of a date; whether there is such a day.
    Date(bool),
    /// A text in the form of a number that Ruby does not take for one.
    BadNumber,
    /// A number too large to count with here.
    TooLarge,
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new($pattern).expect("the pattern is a constant that compiles"));)*
    };
}

patterns! {
    WORD = r"(?m)^[^0-9.:\-]?[\p{Alphabetic}_ \t\r\n\x0B\x0C!@#$%\^&*(){}<>|/\\~;=]+";
    NOT_A_NAME = r"(?mi)^[^ytonf~]";
    NULL = r"(?mi)^null$";
    TRUE = r"(?mi)^(?:yes|true|on)$";
    FALSE = r"(?mi)^(?:no|false|off)$";
    TIME = r"^(-?[0-9]{4})-([0-9]{1,2})-([0-9]{1,2})(?:[Tt]|[ \t\r\n\x0B\x0C]+)([0-9]{1,2}):([0-9]{2}):([0-9]{2})(?:\.[0-9]*)?(?:[ \t\r\n\x0B\x0C]*(?:Z|([-+][0-9]{1,2}):?([0-9]{2})?))?$";
    DATE = r"^([0-9]{4})-(1[012]|0[0-9]|[0-9])-([12][0-9]|3[01]|0[0-9]|[0-9])$";
    SYMBOL = r"^:.";
    BASE_60 = r"^[-+]?[0-9][0-9_]*(?::[0-5]?[0-9]){1,2}$";
    BASE_60_FLOAT = r"^[-+]?[0-9][0-9_]*(?::[0-5]?[0-9]){1,2}\.[0-9_]*$";
    FLOAT = r"^[-+]?(?:[0-9][0-9_,]*)?\.[0-9]*(?:[eE][-+][0-9]+)?$";
    INTEGER = r"^(?:[-+]?0b[0-1_,]+|[-+]?0[0-7_,]+|[-+]?(?:0|[1-9](?:[0-9]|,[0-9]|_[0-9])*)|[-+]?0x[0-9a-fA-F_,]+)$";
}

/// `ScalarScanner#tokenize`.
pub(super) fn scan(text: &str) -> Scalar {
    let string = || Scalar::Value(Value::str(text));
    if text.is_empty() {
        return Scalar::Value(Value::Nil);
    }
    if WORD.is_match(text) || text.contains('\n') {
        return if text.chars().count() > 5 || NOT_A_NAME.is_match(text) {
            string()
        } else if text == "~" || NULL.is_match(text) {
            Scalar::Value(Value::Nil)
        } else if TRUE.is_match(text) {
            Scalar::Value(Value::Bool(true))
        } else if FALSE.is_match(text) {
            Scalar::Value(Value::Bool(false))
        } else {
            string()
        };
    }
    if let Some(parts) = TIME.captures(text) {
        let number = |at: usize| {
            parts
                .get(at)
                .map_or(0, |part| part.as_str().parse().unwrap_or(0))
        };
        return Scalar::Time(is_time(number));
    }
    if let Some(parts) = DATE.captures(text) {
        let number = |at: usize| {
            parts
                .get(at)
                .map_or(0, |part| part.as_str().parse().unwrap_or(0))
        };
        return Scalar::Date(is_date(number(1), number(2), number(3)));
    }
    let float = |value: f64| Scalar::Value(Value::Float(value));
    match text.to_ascii_lowercase().as_str() {
        ".inf" | "+.inf" => return float(f64::INFINITY),
        "-.inf" => return float(f64::NEG_INFINITY),
        ".nan" => return float(f64::NAN),
        _ => {}
    }
    if SYMBOL.is_match(text) {
        return Scalar::Value(Value::sym(symbol_name(&text[1..])));
    }
    if BASE_60.is_match(text) {
        return base_60(text).map_or(Scalar::TooLarge, |value| Scalar::Value(Value::Int(value)));
    }
    if BASE_60_FLOAT.is_match(text) {
        return float(base_60_float(text));
    }
    if FLOAT.is_match(text) {
        return if matches!(text, "." | "+." | "-.") {
            string()
        } else {
            decimal(text)
        };
    }
    if INTEGER.is_match(text) {
        return integer(text);
    }
    string()
}

/// The name of a symbol written after its colon: `:"a"` is as good as `:a`.
fn symbol_name(rest: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = rest.strip_prefix(quote)
            && let Some(end) = inner.rfind(quote)
        {
            let name = &inner[..end];
            return name.strip_prefix(':').unwrap_or(name);
        }
    }
    rest
}

/// Hours, minutes and seconds: Psych takes `1:30` for an hour and a half, in seconds.
fn base_60(text: &str) -> Option<i64> {
    text.split(':')
        .zip([3600, 60, 1])
        .try_fold(0_i64, |sum, (part, unit)| {
            let digits = part.replace('_', "");
            sum.checked_add(digits.parse::<i64>().ok()?.checked_mul(unit)?)
        })
}

fn base_60_float(text: &str) -> f64 {
    text.split(':')
        .zip([3600.0, 60.0, 1.0])
        .map(|(part, unit)| part.replace('_', "").parse::<f64>().unwrap_or(0.0) * unit)
        .sum()
}

/// `Float(text)` after what Psych takes out of it.
fn decimal(text: &str) -> Scalar {
    let clean = text.replace([',', '_'], "");
    let (mantissa, exponent) = clean
        .find(['e', 'E'])
        .map_or((clean.as_str(), ""), |at| clean.split_at(at));
    let mantissa = mantissa.strip_suffix('.').unwrap_or(mantissa);
    if mantissa.trim_start_matches(['+', '-']).is_empty() {
        return Scalar::BadNumber;
    }
    format!("{mantissa}{exponent}")
        .parse()
        .map_or(Scalar::BadNumber, |value| {
            Scalar::Value(Value::Float(value))
        })
}

/// `Integer(text)` after what Psych takes out of it.
fn integer(text: &str) -> Scalar {
    let clean = text.replace([',', '_'], "");
    let negative = clean.starts_with('-');
    let digits = clean.trim_start_matches(['+', '-']);
    let (base, digits) = match digits.as_bytes() {
        [b'0', b'b', ..] => (2, &digits[2..]),
        [b'0', b'x', ..] => (16, &digits[2..]),
        [b'0', _, ..] => (8, &digits[1..]),
        _ => (10, digits),
    };
    if digits.is_empty() {
        return Scalar::BadNumber;
    }
    if digits.len() > MAX_DIGITS {
        return Scalar::TooLarge;
    }
    let text = in_decimal(digits, base);
    let text = if negative && text != "0" {
        format!("-{text}")
    } else {
        text
    };
    Scalar::Value(
        text.parse()
            .map_or_else(|_| Value::BigInt(text.as_str().into()), Value::Int),
    )
}

/// More digits than are read: the time to convert them grows with their square.
const MAX_DIGITS: usize = 2000;

/// The digits of a number in base 10.
fn in_decimal(digits: &str, base: u32) -> String {
    // The number in base 10^9, its smallest part first.
    const PART: u64 = 1_000_000_000;
    let mut parts: Vec<u64> = vec![0];
    for digit in digits.chars().filter_map(|c| c.to_digit(base)) {
        let mut carry = u64::from(digit);
        for part in &mut parts {
            let sum = *part * u64::from(base) + carry;
            *part = sum % PART;
            carry = sum / PART;
        }
        if carry > 0 {
            parts.push(carry);
        }
    }
    let mut text = parts.pop().unwrap_or(0).to_string();
    for part in parts.iter().rev() {
        // Writing to a string cannot fail.
        let _ = write!(text, "{part:09}");
    }
    text
}

fn is_date(year: i64, month: i64, day: i64) -> bool {
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + i64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&day)
}

/// Whether `Time.new` takes these: a day past the end of its month is one of the next.
fn is_time(part: impl Fn(usize) -> i64) -> bool {
    let (hour, minute, second) = (part(4), part(5), part(6));
    (1..=12).contains(&part(2))
        && (1..=31).contains(&part(3))
        && (hour < 24 || (hour == 24 && minute == 0 && second == 0))
        && minute < 60
        && second <= 60
        && part(7).abs() < 24
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_any_size_are_written_in_decimal() {
        for (text, decimal) in [
            ("0xffffffffffffffffffff", "1208925819614629174706175"),
            ("-0777777777777777777777777", "-4722366482869645213695"),
            ("123_456,789", "123456789"),
            ("0b101", "5"),
            ("+0", "0"),
        ] {
            let Scalar::Value(value) = scan(text) else {
                panic!("{text} is a number")
            };
            assert_eq!(value.to_string(), decimal, "{text}");
        }
    }
}
