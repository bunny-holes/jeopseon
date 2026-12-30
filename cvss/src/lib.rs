//! Scores of the Common Vulnerability Scoring System, versions 2.0, 3.0, 3.1 and 4.0, as Ruby programs reckon them: the gem cvss-suite 4.1.3.
//!
//! ```
//! use jeopseon_cvss::{Score, Severity};
//!
//! let score = Score::of("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H")?;
//! assert_eq!((score.version, score.overall, score.severity), (3.1, 9.8, Severity::Critical));
//! assert!(Score::of("CVSS:3.1/AV:N").is_err());
//! # Ok::<(), jeopseon_cvss::Error>(())
//! ```
//!
//! # What it wraps
//!
//! Nothing: it is a Rust implementation written here, ported from cvss-suite (MIT), whose answers `tests/corpus` holds. The surprises of that are kept: a metric
//! that version 4.0 does not know is passed over, a third part of a metric (`AV:N:Z`) too, and in version 2.0 a metric in another place than its own says nothing.
#![forbid(unsafe_code)]

mod four;
mod lookup;
mod three;
mod two;

/// Why a vector has no score.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// It is no vector of a version that is known, or a metric is missing, there twice or of no value it can have.
    #[error("no vector of CVSS")]
    Invalid,
}

/// How bad it is, by the words of the standard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// Nothing is harmed.
    None,
    /// Up to 3.9.
    Low,
    /// Up to 6.9.
    Medium,
    /// Up to 8.9, and all above in version 2.0.
    High,
    /// From 9.0 on.
    Critical,
}

/// What a vector is worth.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Score {
    /// 2.0, 3.0, 3.1 or 4.0.
    pub version: f64,
    /// By the metrics that every vector has. Version 4.0 has no score of these alone, so it is that of all.
    pub base: f64,
    /// By all the metrics that the vector has.
    pub overall: f64,
    /// How severe that is.
    pub severity: Severity,
}

impl Score {
    /// Reckons a vector, `AV:N/AC:L/Au:N/C:P/I:P/A:P` or `CVSS:4.0/…`.
    ///
    /// # Errors
    ///
    /// When it is none.
    pub fn of(vector: &str) -> Result<Self, Error> {
        if vector.starts_with("AV:") || vector.starts_with("(AV:") {
            return two::score(&Metrics::read(bare(vector)?)?);
        }
        for (start, of) in [
            ("CVSS:3.0/", three::score_of_30 as fn(&Metrics<'_>) -> _),
            ("CVSS:3.1/", three::score_of_31),
            ("CVSS:4.0/", four::score),
        ] {
            if let Some(vector) = vector.strip_prefix(start) {
                return of(&Metrics::read(vector)?);
            }
        }
        Err(Error::Invalid)
    }
}

/// What is in the parentheses around a vector, which have to be around all of it.
fn bare(vector: &str) -> Result<&str, Error> {
    let Some(inner) = vector.strip_prefix('(') else {
        return Ok(vector);
    };
    inner.strip_suffix(')').ok_or(Error::Invalid)
}

/// The metrics of a vector in their places, each with the value it is given.
struct Metrics<'v>(Vec<(&'v str, &'v str)>);

impl<'v> Metrics<'v> {
    fn read(vector: &'v str) -> Result<Self, Error> {
        let metrics = vector.trim_end_matches('/').split('/');
        let metrics = metrics.map(|metric| {
            let mut parts = metric.split(':');
            let name = parts.next().unwrap_or_default();
            (name, parts.next().unwrap_or_default())
        });
        let metrics: Vec<_> = metrics.collect();
        let is_twice = |(at, (name, _)): (usize, &(&str, _))| {
            metrics[..at].iter().any(|(other, _)| other == name)
        };
        if metrics.iter().enumerate().any(is_twice) {
            return Err(Error::Invalid);
        }
        Ok(Self(metrics))
    }

    /// Where a metric stands, and its value.
    fn at(&self, name: &str) -> Option<(usize, &'v str)> {
        let mut metrics = self.0.iter().enumerate();
        metrics.find_map(|(at, (own, value))| (*own == name).then_some((at, *value)))
    }

    fn value(&self, name: &str) -> Option<&'v str> {
        self.at(name).map(|(_, value)| value)
    }

    /// Whether every metric is one of these.
    fn are_of(&self, names: &[&str]) -> bool {
        self.0.iter().all(|(name, _)| names.contains(name))
    }
}

/// What a value of a metric weighs. One that is not given is `otherwise`, which says nothing.
fn weight<T: Copy>(
    value: Option<&str>,
    otherwise: Option<&str>,
    weights: &[(&str, T)],
) -> Result<T, Error> {
    let value = value.or(otherwise).ok_or(Error::Invalid)?;
    let found = weights.iter().find(|(name, _)| *name == value);
    found.map(|(_, weight)| *weight).ok_or(Error::Invalid)
}

/// The words of the standard for a score.
fn severity(score: f64) -> Severity {
    if score <= 0.0 {
        Severity::None
    } else if score < 4.0 {
        Severity::Low
    } else if score < 7.0 {
        Severity::Medium
    } else if score < 9.0 {
        Severity::High
    } else {
        Severity::Critical
    }
}

/// `Float#round(1)` of Ruby: a half goes away from zero, and what only looks like one by how the number is kept goes there too.
fn round(number: f64) -> f64 {
    let tenths = (number * 10.0).round();
    let more = tenths + 1.0_f64.copysign(number);
    let is_more = if number > 0.0 {
        (tenths + 0.5) / 10.0 <= number
    } else {
        (tenths - 0.5) / 10.0 >= number
    };
    if number == 0.0 {
        number
    } else if is_more {
        more / 10.0
    } else {
        tenths / 10.0
    }
}

/// The digits of the shortest number in writing that is kept as this one, and how many of them are behind the point: that is how Ruby makes a decimal of it.
fn digits(number: f64) -> (i128, u32) {
    let text = format!("{number}");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let digits = format!("{whole}{part}").parse().unwrap_or_default();
    (digits, u32::try_from(part.len()).unwrap_or_default())
}

/// The product of two numbers as decimals, rounded to a tenth, a half away from zero.
fn product(one: f64, other: f64) -> f64 {
    let ((one, places), (other, more)) = (digits(one), digits(other));
    let unit = 10_i128.pow((places + more).saturating_sub(1));
    let tenths = if places + more == 0 {
        one * other * 10
    } else {
        rounded(one * other, unit)
    };
    in_tenths(tenths)
}

/// `number / by` as a whole number, a half away from zero.
fn rounded(number: i128, by: i128) -> i128 {
    let half = if number < 0 { -by / 2 } else { by / 2 };
    (number + half) / by
}

fn in_tenths(tenths: i128) -> f64 {
    let tenths = i32::try_from(tenths).unwrap_or(i32::MAX);
    f64::from(tenths) / 10.0
}
