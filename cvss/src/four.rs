//! Version 4.0, ported from cvss-suite 4.1.3 (MIT): `lib/cvss_suite/cvss40/*.rb`.
//!
//! The metrics are put together into six groups, each of a few levels, and how bad every combination of levels is stands in a table. A vector is a bit better than the worst of its
//! combination: by how far it is from that on the way to the next level of each group, on the average.

use crate::lookup::SCORES;
use crate::{Error, Metrics, Score, digits, in_tenths, rounded, severity, weight};

const VECTOR: [(&str, f64); 4] = [("N", 0.0), ("A", 0.1), ("L", 0.2), ("P", 0.3)];
const PRIVILEGES: [(&str, f64); 3] = [("N", 0.0), ("L", 0.1), ("H", 0.2)];
const INTERACTION: [(&str, f64); 3] = [("N", 0.0), ("P", 0.1), ("A", 0.2)];
const COMPLEXITY: [(&str, f64); 2] = [("L", 0.0), ("H", 0.1)];
const NEEDS: [(&str, f64); 2] = [("N", 0.0), ("P", 0.1)];
/// What is harmed of the system itself.
const OWN: [(&str, f64); 3] = [("H", 0.0), ("L", 0.1), ("N", 0.2)];
/// The same of those behind it: only where it is found somebody may say that it endangers people.
const OTHERS: [(&str, f64); 4] = [("S", 0.0), ("H", 0.1), ("L", 0.2), ("N", 0.3)];
const REQUIREMENT: [(&str, f64); 3] = [("H", 0.0), ("M", 0.1), ("L", 0.2)];

/// The metrics that a vector has to have, each with its values.
const BASE: [(&str, &[&str]); 11] = [
    ("AV", &["N", "A", "L", "P"]),
    ("AC", &["L", "H"]),
    ("AT", &["N", "P"]),
    ("PR", &["N", "L", "H"]),
    ("UI", &["N", "P", "A"]),
    ("VC", &["H", "L", "N"]),
    ("VI", &["H", "L", "N"]),
    ("VA", &["H", "L", "N"]),
    ("SC", &["H", "L", "N"]),
    ("SI", &["H", "L", "N"]),
    ("SA", &["H", "L", "N"]),
];

/// The worst vectors of each level of a group, in the order in which they are tried: attack vector, privileges and interaction.
const WORST_WAYS: [&[[&str; 3]]; 3] = [
    &[["N", "N", "N"]],
    &[["A", "N", "N"], ["N", "L", "N"], ["N", "N", "P"]],
    &[["P", "N", "N"], ["A", "L", "P"]],
];
/// Complexity and what else is needed.
const WORST_NEEDS: [&[[&str; 2]]; 2] = [&[["L", "N"]], &[["H", "N"], ["L", "P"]]];
/// What is harmed of the system itself, and how much each of that is needed there: by the level of the first, and by that of the second.
const WORST_OWN: [[&[[&str; 6]]; 2]; 3] = [
    [
        &[["H", "H", "H", "H", "H", "H"]],
        &[
            ["H", "H", "L", "M", "M", "H"],
            ["H", "H", "H", "M", "M", "M"],
        ],
    ],
    [
        &[
            ["L", "H", "H", "H", "H", "H"],
            ["H", "L", "H", "H", "H", "H"],
        ],
        &[
            ["L", "H", "L", "H", "M", "H"],
            ["L", "H", "H", "H", "M", "M"],
            ["H", "L", "H", "M", "H", "M"],
            ["H", "L", "L", "M", "H", "H"],
            ["L", "L", "H", "H", "H", "M"],
        ],
    ],
    [&[], &[["L", "L", "L", "H", "H", "H"]]],
];
/// What is harmed of the others.
const WORST_OTHERS: [[&str; 3]; 3] = [["H", "S", "S"], ["H", "H", "H"], ["L", "L", "L"]];

/// How many steps of a tenth there are from the worst of a level to the next: of the ways, of the needs, of the system itself with what is needed of it, and of the others.
const STEPS_OF_WAYS: [f64; 3] = [1.0, 4.0, 5.0];
const STEPS_OF_NEEDS: [f64; 2] = [1.0, 2.0];
const STEPS_OF_OWN: [[f64; 2]; 3] = [[7.0, 6.0], [8.0, 8.0], [0.0, 10.0]];
const STEPS_OF_OTHERS: [f64; 3] = [6.0, 5.0, 4.0];

/// The places behind the point of what is added up: more than a number has.
const PLACES: u32 = 20;

/// Says nothing.
const UNSAID: &str = "X";

pub(crate) fn score(metrics: &Metrics<'_>) -> Result<Score, Error> {
    for (name, values) in BASE {
        let value = metrics.value(name).ok_or(Error::Invalid)?;
        if !values.contains(&value) {
            return Err(Error::Invalid);
        }
    }
    let overall = reckoned(&Read::of(metrics))?;
    Ok(Score {
        version: 4.0,
        base: overall,
        overall,
        severity: severity(overall),
    })
}

/// The values that count: those of where it is found, and what stands for one that says nothing.
struct Read<'v> {
    ways: [&'v str; 3],
    needs: [&'v str; 2],
    /// What is harmed of the system itself, and how much that is needed.
    own: [&'v str; 6],
    others: [&'v str; 3],
    maturity: &'v str,
}

impl<'v> Read<'v> {
    fn of(metrics: &Metrics<'v>) -> Self {
        let said = |name: &str| metrics.value(name).filter(|value| *value != UNSAID);
        let value = |name: &str| {
            let modified = said(&format!("M{name}"));
            modified.or_else(|| metrics.value(name)).unwrap_or_default()
        };
        let needed = |name: &str| said(name).unwrap_or("H");
        Self {
            ways: ["AV", "PR", "UI"].map(value),
            needs: ["AC", "AT"].map(value),
            own: [
                value("VC"),
                value("VI"),
                value("VA"),
                needed("CR"),
                needed("IR"),
                needed("AR"),
            ],
            others: ["SC", "SI", "SA"].map(value),
            maturity: said("E").unwrap_or("A"),
        }
    }

    /// The levels of the six groups.
    fn levels(&self) -> [usize; 6] {
        let easy = self.ways.iter().filter(|value| **value == "N").count();
        let ways = match easy {
            3 => 0,
            1 | 2 if self.ways[0] != "P" => 1,
            _ => 2,
        };
        let needs = usize::from(self.needs != ["L", "N"]);
        let harmed = &self.own[..3];
        let own = if harmed[..2] == ["H", "H"] {
            0
        } else if harmed.contains(&"H") {
            1
        } else {
            2
        };
        let others = if self.others[1..].contains(&"S") {
            0
        } else if self.others.contains(&"H") {
            1
        } else {
            2
        };
        let maturity = match self.maturity {
            "P" => 1,
            "U" => 2,
            _ => 0,
        };
        let needed = (0..3).any(|at| self.own[at] == "H" && self.own[at + 3] == "H");
        [ways, needs, own, others, maturity, usize::from(!needed)]
    }
}

/// How bad a combination of levels is, in tenths; nothing for one that there is not.
fn looked_up([ways, needs, own, others, maturity, needed]: [usize; 6]) -> Option<i128> {
    let row = SCORES.get(ways * 6 + needs * 3 + own)?;
    let is_there = needs < 2 && own < 3 && others < 3 && maturity < 3 && needed < 2;
    let score = is_there.then(|| row[others * 6 + maturity * 2 + needed])?;
    (score > 0).then(|| score.into())
}

/// How far a value is from another, in tenths by how Ruby keeps them.
fn distance(value: &str, worst: &str, levels: &[(&str, f64)]) -> Result<f64, Error> {
    Ok(weight(Some(value), None, levels)? - weight(Some(worst), None, levels)?)
}

fn distances<const N: usize>(
    values: &[&str; N],
    worst: &[&str; N],
    levels: [&[(&str, f64)]; N],
) -> Result<[f64; N], Error> {
    let mut all = [0.0; N];
    for (at, distance_there) in all.iter_mut().enumerate() {
        *distance_there = distance(values[at], worst[at], levels[at])?;
    }
    Ok(all)
}

/// The sum of decimals, as a number.
fn summed_as_decimals(numbers: [f64; 3]) -> f64 {
    let numbers = numbers.map(digits);
    let places = numbers
        .iter()
        .map(|(_, places)| *places)
        .max()
        .unwrap_or_default();
    let numbers = numbers.iter();
    let sum: i128 = numbers
        .map(|(number, own)| number * 10_i128.pow(places - own))
        .sum();
    // The nearest number to a decimal is what reading it gives.
    format!("{sum}e-{places}").parse().unwrap_or_default()
}

/// `Array#sum` of Ruby, which keeps what is lost by adding (Kahan and Babuska).
fn summed(numbers: &[f64]) -> f64 {
    let (mut sum, mut lost) = (0.0_f64, 0.0);
    for number in numbers {
        let next = sum + number;
        lost += if sum.abs() >= number.abs() {
            (sum - next) + number
        } else {
            (number - next) + sum
        };
        sum = next;
    }
    sum + lost
}

fn reckoned(read: &Read<'_>) -> Result<f64, Error> {
    let levels = read.levels();
    if read.own[..3]
        .iter()
        .chain(&read.others)
        .all(|value| *value == "N")
    {
        return Ok(0.0);
    }
    let value = looked_up(levels).ok_or(Error::Invalid)?;
    let [ways, needs, own, others, _, needed] = levels;
    let next = |at: usize| {
        let mut levels = levels;
        levels[at] += 1;
        looked_up(levels)
    };
    // What is harmed of the system itself and how much it is needed go together: the next level is that of either, or of both.
    let next_own = match (own, needed) {
        (0 | 1, 1) => next(2),
        (1, _) => next(5),
        (0, _) => next(5).max(next(2)),
        _ => None,
    };

    let mut away = ([0.0; 3], [0.0; 2], [0.0; 6], [0.0; 3]);
    let of_own: [&[(&str, f64)]; 6] = [&OWN, &OWN, &OWN, &REQUIREMENT, &REQUIREMENT, &REQUIREMENT];
    'tried: for worst_ways in WORST_WAYS[ways] {
        for worst_needs in WORST_NEEDS[needs] {
            for worst_own in WORST_OWN[own][needed] {
                away = (
                    distances(&read.ways, worst_ways, [&VECTOR, &PRIVILEGES, &INTERACTION])?,
                    distances(&read.needs, worst_needs, [&COMPLEXITY, &NEEDS])?,
                    distances(&read.own, worst_own, of_own)?,
                    distances(
                        &read.others,
                        &WORST_OTHERS[others],
                        [&OTHERS, &OTHERS, &OTHERS],
                    )?,
                );
                let all = away.0.iter().chain(&away.1).chain(&away.2).chain(&away.3);
                if all.into_iter().all(|distance| *distance >= 0.0) {
                    break 'tried;
                }
            }
        }
    }
    let (of_ways, of_needs, of_own, of_others) = away;
    let groups = [
        (next(0), summed_as_decimals(of_ways), STEPS_OF_WAYS[ways]),
        (next(1), of_needs[0] + of_needs[1], STEPS_OF_NEEDS[needs]),
        (next_own, summed(&of_own), STEPS_OF_OWN[own][needed]),
        (
            next(3),
            of_others[0] + of_others[1] + of_others[2],
            STEPS_OF_OTHERS[others],
        ),
        // It is always the worst of its level.
        (next(4), 0.0, 1.0),
    ];
    let (mut count, mut better) = (0, 0);
    for (next, distance, steps) in groups {
        let Some(next) = next else { continue };
        count += 1;
        let (part, places) = digits(distance / (steps * 0.1));
        better += (value - next) * part * 10_i128.pow(PLACES.saturating_sub(places));
    }
    let unit = 10_i128.pow(PLACES);
    let tenths = match count {
        0 => value,
        count => rounded(value * unit * count - better, unit * count),
    };
    Ok(in_tenths(tenths.clamp(0, 100)))
}
