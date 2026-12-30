//! Versions 3.0 and 3.1, ported from cvss-suite 4.1.3 (MIT): `lib/cvss_suite/{cvss3,cvss31,helpers}/*.rb`.

use crate::{Error, Metrics, Score, severity, weight};

const VECTOR: [(&str, f64); 4] = [("N", 0.85), ("A", 0.62), ("L", 0.55), ("P", 0.2)];
const COMPLEXITY: [(&str, f64); 2] = [("L", 0.77), ("H", 0.44)];
const PRIVILEGES: [(&str, f64); 3] = [("N", 0.85), ("L", 0.62), ("H", 0.27)];
/// Where more than the thing itself is harmed.
const PRIVILEGES_BEYOND: [(&str, f64); 3] = [("N", 0.85), ("L", 0.68), ("H", 0.5)];
const INTERACTION: [(&str, f64); 2] = [("N", 0.85), ("R", 0.62)];
const SCOPE: [(&str, bool); 2] = [("U", false), ("C", true)];
const IMPACT: [(&str, f64); 3] = [("N", 0.0), ("L", 0.22), ("H", 0.56)];
const MATURITY: [(&str, f64); 5] = [
    ("X", 1.0),
    ("U", 0.91),
    ("P", 0.94),
    ("F", 0.97),
    ("H", 1.0),
];
const REMEDIATION: [(&str, f64); 5] = [
    ("X", 1.0),
    ("O", 0.95),
    ("T", 0.96),
    ("W", 0.97),
    ("U", 1.0),
];
const CONFIDENCE: [(&str, f64); 4] = [("X", 1.0), ("U", 0.92), ("R", 0.96), ("C", 1.0)];
const REQUIREMENT: [(&str, f64); 4] = [("X", 1.0), ("L", 0.5), ("M", 1.0), ("H", 1.5)];

const LATER: [&str; 3] = ["E", "RL", "RC"];
const REQUIREMENTS: [&str; 3] = ["CR", "IR", "AR"];
const BASE: [&str; 8] = ["AV", "AC", "PR", "UI", "S", "C", "I", "A"];
/// The same for where it is found, which stand for those of the base.
const MODIFIED: [&str; 8] = ["MAV", "MAC", "MPR", "MUI", "MS", "MC", "MI", "MA"];

/// Says nothing.
const UNSAID: &str = "X";

/// What differs from one version to the other.
struct Version {
    number: f64,
    /// To the next tenth.
    round_up: fn(f64) -> f64,
    /// What is harmed beyond the thing itself, where it is found.
    beyond: fn(f64) -> f64,
}

pub(crate) fn score_of_30(metrics: &Metrics<'_>) -> Result<Score, Error> {
    // `Float#ceil(1)` of Ruby from 3.1 on, which does not go up for how a number is kept.
    let round_up = |number: f64| {
        let tenths = (number * 10.0).ceil();
        let less = (tenths - 1.0) / 10.0;
        if less < number { tenths / 10.0 } else { less }
    };
    let version = Version {
        number: 3.0,
        round_up,
        beyond,
    };
    score(metrics, &version)
}

pub(crate) fn score_of_31(metrics: &Metrics<'_>) -> Result<Score, Error> {
    let round_up = |number: f64| {
        let parts = (number * 100_000.0).round();
        if parts % 10_000.0 == 0.0 {
            parts / 100_000.0
        } else {
            ((parts / 10_000.0).floor() + 1.0) / 10.0
        }
    };
    let version = Version {
        number: 3.1,
        round_up,
        beyond: |harm| 7.52 * (harm - 0.029) - 3.25 * (harm * 0.9731 - 0.02).powf(13.0),
    };
    score(metrics, &version)
}

/// What is harmed beyond the thing itself.
fn beyond(harm: f64) -> f64 {
    7.52 * (harm - 0.029) - 3.25 * (harm - 0.02).powf(15.0)
}

fn score(metrics: &Metrics<'_>, version: &Version) -> Result<Score, Error> {
    let names = [&BASE[..], &LATER, &REQUIREMENTS, &MODIFIED].concat();
    if !metrics.are_of(&names) {
        return Err(Error::Invalid);
    }
    let said = |name: &str| metrics.value(name).filter(|value| *value != UNSAID);
    let own = |name: &str| metrics.value(name);
    // Those of where it is found have to be values as well, or say nothing.
    let around = |name: &'static str| {
        let at = BASE.iter().position(|own| *own == name);
        let modified = at.and_then(|at| said(MODIFIED[at]));
        modified.or_else(|| own(name))
    };

    let later = LATER.map(own);
    let temporal = weight(later[0], Some(UNSAID), &MATURITY)?
        * weight(later[1], Some(UNSAID), &REMEDIATION)?
        * weight(later[2], Some(UNSAID), &CONFIDENCE)?;
    let mut needed = [1.0; 3];
    for (needed, name) in needed.iter_mut().zip(REQUIREMENTS) {
        *needed = weight(own(name), Some(UNSAID), &REQUIREMENT)?;
    }

    let plain = Harm::read(&own)?;
    let found = Harm::read(&around)?;

    let round_up = version.round_up;
    let base = round_up(plain.score([1.0; 3], f64::INFINITY, beyond));
    let is_around = REQUIREMENTS
        .iter()
        .chain(&MODIFIED)
        .any(|name| said(name).is_some());
    let overall = if is_around {
        round_up(round_up(found.score(needed, 0.915, version.beyond)) * temporal)
    } else if LATER.iter().any(|name| said(name).is_some()) {
        round_up(base * temporal)
    } else {
        base
    };
    Ok(Score {
        version: version.number,
        base,
        overall,
        severity: severity(overall),
    })
}

/// What the metrics of the base weigh, as they are or as they are where it is found.
struct Harm {
    exploitability: f64,
    is_beyond: bool,
    impacts: [f64; 3],
}

impl Harm {
    fn read<'v>(value: &dyn Fn(&'static str) -> Option<&'v str>) -> Result<Self, Error> {
        let is_beyond = weight(value("S"), None, &SCOPE)?;
        let privileges = if is_beyond {
            &PRIVILEGES_BEYOND
        } else {
            &PRIVILEGES
        };
        let exploitability = 8.22
            * weight(value("AV"), None, &VECTOR)?
            * weight(value("AC"), None, &COMPLEXITY)?
            * weight(value("PR"), None, privileges)?
            * weight(value("UI"), None, &INTERACTION)?;
        let impacts = [
            weight(value("C"), None, &IMPACT)?,
            weight(value("I"), None, &IMPACT)?,
            weight(value("A"), None, &IMPACT)?,
        ];
        Ok(Self {
            exploitability,
            is_beyond,
            impacts,
        })
    }

    /// What it comes to when what is harmed is needed so much, and counts up to `most`.
    fn score(&self, needed: [f64; 3], most: f64, beyond: fn(f64) -> f64) -> f64 {
        let [secret, whole, there] = [0, 1, 2].map(|at| 1.0 - self.impacts[at] * needed[at]);
        let harm = (1.0 - secret * whole * there).min(most);
        let impact = if self.is_beyond {
            beyond(harm)
        } else {
            6.42 * harm
        };
        if impact <= 0.0 {
            return 0.0;
        }
        let factor = if self.is_beyond { 1.08 } else { 1.0 };
        (factor * (impact + self.exploitability)).min(10.0)
    }
}
