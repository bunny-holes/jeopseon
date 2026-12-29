//! Version 2.0, ported from cvss-suite 4.1.3 (MIT): `lib/cvss_suite/cvss2/*.rb`.

use crate::{Error, Metrics, Score, Severity, product, round, weight};

const VECTOR: [(&str, f64); 3] = [("N", 1.0), ("A", 0.646), ("L", 0.395)];
const COMPLEXITY: [(&str, f64); 3] = [("L", 0.71), ("M", 0.61), ("H", 0.35)];
const AUTHENTICATION: [(&str, f64); 3] = [("N", 0.704), ("S", 0.56), ("M", 0.45)];
const IMPACT: [(&str, f64); 3] = [("N", 0.0), ("P", 0.275), ("C", 0.66)];
const EXPLOITABILITY: [(&str, f64); 5] = [
    ("ND", 1.0),
    ("U", 0.85),
    ("POC", 0.9),
    ("F", 0.95),
    ("H", 1.0),
];
const REMEDIATION: [(&str, f64); 5] = [
    ("ND", 1.0),
    ("OF", 0.87),
    ("TF", 0.9),
    ("W", 0.95),
    ("U", 1.0),
];
const CONFIDENCE: [(&str, f64); 4] = [("ND", 1.0), ("UC", 0.9), ("UR", 0.95), ("C", 1.0)];
const DAMAGE: [(&str, f64); 6] = [
    ("N", 0.0),
    ("L", 0.1),
    ("LM", 0.3),
    ("MH", 0.4),
    ("H", 0.5),
    ("ND", 0.0),
];
const DISTRIBUTION: [(&str, f64); 5] = [
    ("N", 0.0),
    ("L", 0.25),
    ("M", 0.75),
    ("H", 1.0),
    ("ND", 1.0),
];
const REQUIREMENT: [(&str, f64); 4] = [("L", 0.5), ("M", 1.0), ("H", 1.51), ("ND", 1.0)];

const NAMES: [&str; 14] = [
    "AV", "AC", "Au", "C", "I", "A", "E", "RL", "RC", "CDP", "TD", "CR", "IR", "AR",
];

/// Says nothing.
const UNSAID: &str = "ND";

pub(crate) fn score(metrics: &Metrics<'_>) -> Result<Score, Error> {
    if !metrics.are_of(&NAMES) {
        return Err(Error::Invalid);
    }
    // A metric that is in no place of its own is as if it was not there.
    let given = |name: &str, places: &[usize]| {
        let at = metrics.at(name).filter(|(at, _)| places.contains(at));
        at.map(|(_, value)| value)
    };
    let base = |name, place, weights| weight(given(name, &[place]), None, weights);
    let [vector, complexity, authentication] = [
        base("AV", 0, &VECTOR)?,
        base("AC", 1, &COMPLEXITY)?,
        base("Au", 2, &AUTHENTICATION)?,
    ];
    let impacts = [
        base("C", 3, &IMPACT)?,
        base("I", 4, &IMPACT)?,
        base("A", 5, &IMPACT)?,
    ];
    let exploitability = 20.0 * vector * complexity * authentication;

    let later = [("E", 6), ("RL", 7), ("RC", 8)];
    let around = [("CDP", 6), ("TD", 7), ("CR", 8), ("IR", 9), ("AR", 10)];
    let around = around.map(|(name, place)| (name, given(name, &[place, place + 3])));
    let later = later.map(|(name, place)| (name, given(name, &[place])));
    let is_said = |of: &[(&str, Option<&str>)]| {
        of.iter()
            .any(|(_, value)| value.is_some_and(|it| it != UNSAID))
    };
    let (is_later, is_around) = (is_said(&later), is_said(&around));
    let [exploit, remediation, confidence] = later.map(|(_, value)| value);
    let temporal = weight(exploit, Some(UNSAID), &EXPLOITABILITY)?
        * weight(remediation, Some(UNSAID), &REMEDIATION)?
        * weight(confidence, Some(UNSAID), &CONFIDENCE)?;
    let [damage, distribution, requirements @ ..] = around.map(|(_, value)| value);
    let damage = weight(damage, Some(UNSAID), &DAMAGE)?;
    let distribution = weight(distribution, Some(UNSAID), &DISTRIBUTION)?;
    let mut needed = [1.0; 3];
    for (needed, value) in needed.iter_mut().zip(requirements) {
        *needed = weight(value, Some(UNSAID), &REQUIREMENT)?;
    }

    let base = round(scored(impacts, exploitability, [1.0; 3]));
    let overall = if is_around {
        let own = round(scored(impacts, exploitability, needed));
        let adjusted = product(own, temporal);
        round((adjusted + (10.0 - adjusted) * damage) * distribution)
    } else if is_later {
        product(base, temporal)
    } else {
        base
    };
    // By the base score alone, and never critical.
    let severity = if base < 4.0 {
        Severity::Low
    } else if base < 7.0 {
        Severity::Medium
    } else {
        Severity::High
    };
    Ok(Score {
        version: 2.0,
        base,
        overall,
        severity,
    })
}

/// What it comes to when what is harmed is needed so much.
fn scored(impacts: [f64; 3], exploitability: f64, needed: [f64; 3]) -> f64 {
    let [secret, whole, there] = [0, 1, 2].map(|at| 1.0 - impacts[at] * needed[at]);
    let impact = 10.41 * (1.0 - secret * whole * there);
    let is_plain = needed
        .iter()
        .all(|needed| (needed - 1.0).abs() < f64::EPSILON);
    let impact = if is_plain { impact } else { impact.min(10.0) };
    let more = if impact == 0.0 { 0.0 } else { 1.176 };
    ((0.6 * impact) + (0.4 * exploitability) - 1.5) * more
}
