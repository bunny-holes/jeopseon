//! Reads a line. Ported from fugit 1.11.2 (MIT), `lib/fugit/cron.rb`, and, for the time zones, from et-orbi 1.2.11 (MIT), `lib/et-orbi/zone.rb` and `zones.rb`.

use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::{self, Offset, TimeZone};
use regex::Regex;

use crate::{Error, Line, Weekday, Which};

const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];
const MONTHS: [&str; 13] = [
    "-", "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// How many days each month has at most.
const MOST: [i64; 13] = [0, 31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A pattern that is looked for where the scanner is.
fn pattern(text: &str) -> Regex {
    Regex::new(&format!(r"\A(?:{text})")).expect("the patterns are written here")
}

macro_rules! patterns {
    ($($name:ident = $text:expr;)*) => { $(static $name: LazyLock<Regex> = LazyLock::new(|| pattern($text));)* };
}

patterns! {
    SPACES = r"[ \t]+";
    STAR = r"\*";
    HYPHEN = "-";
    COMMAS = r",([ \t]*,)*";
    MAYBE_COMMAS = r"([ \t]*,)*";
    AND = "&?";
    STEP = "/[0-9][0-9]?";
    MINUTE = "[0-5]?[0-9]";
    HOUR = "2[0-4]|[01]?[0-9]";
    DAY = "(?i)-?(?:3[01]|[12][0-9]|0?[1-9])|last|l";
    MONTH = "(?i)1[0-2]|0?[1-9]|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec";
    WEEKDAY = "(?i)[0-7]|sun|mon|tue|wed|thu|fri|sat";
    IN_MONTH = "(?i)#(?:-?[1-5]|last|l)";
    IN_WEEKS = r"%[0-9]+(?:\+[0-9]+)?";
    DELTA = r" +[-+](?:[01][0-9]|2[0-4]):?(?:00|15|30|45)";
    ABBREVIATED = r"([A-Z]{3,4})([+-])([0-9]{1,2}):?([0-9]{2})?\z";
    FAR = r"UTC[+-](?:[0-9]|1[0-2])\z";
    ZONE = r" +[A-Z][a-zA-Z0-9+\-]+(?:/[A-Z][a-zA-Z0-9+\-_]+){0,2}";
}

/// The rest of the text.
struct Scanner<'a>(&'a str);

impl<'a> Scanner<'a> {
    fn take(&mut self, what: &Regex) -> Option<&'a str> {
        let (taken, rest) = self.0.split_at(what.find(self.0)?.end());
        self.0 = rest;
        Some(taken)
    }
}

/// The parts of a line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Minutes,
    Hours,
    Days,
    Months,
    Weekdays,
}

impl Part {
    fn atom(self) -> &'static Regex {
        match self {
            Self::Minutes => &MINUTE,
            Self::Hours => &HOUR,
            Self::Days => &DAY,
            Self::Months => &MONTH,
            Self::Weekdays => &WEEKDAY,
        }
    }

    fn number(self, text: &str) -> i64 {
        let text = text.to_ascii_lowercase();
        let named = |names: &[&str]| names.iter().position(|name| *name == text);
        let named = match self {
            Self::Months => named(&MONTHS),
            Self::Weekdays => named(&WEEKDAYS),
            Self::Days if text.starts_with('l') => return -1,
            _ => None,
        };
        named.map_or_else(|| number(&text), |at| i64::try_from(at).unwrap_or_default())
    }
}

/// What the text starts with as a number, as Ruby's `to_i`: none of these is long.
fn number(text: &str) -> i64 {
    text.parse().unwrap_or(i64::MAX)
}

/// One of what a part lists.
#[derive(Clone, Copy, Default)]
struct Element {
    from: Option<i64>,
    to: Option<i64>,
    step: Option<i64>,
    which: Option<Which>,
}

/// One, if it is there. What was read of another is not.
fn element(text: &mut Scanner<'_>, part: Part) -> Option<Element> {
    let start = text.0;
    if part == Part::Weekdays {
        if let Some(day) = text.take(&WEEKDAY) {
            let from = Some(part.number(day));
            let which = match text.take(&IN_MONTH) {
                Some(which) => {
                    let which = &which[1..];
                    let last = which.starts_with(['l', 'L']);
                    Some(Which::InMonth(if last { -1 } else { number(which) }))
                }
                None => text.take(&IN_WEEKS).map(|weeks| {
                    let (every, rest) = weeks[1..].split_once('+').unwrap_or((&weeks[1..], "0"));
                    Which::InWeeks(number(every), number(rest))
                }),
            };
            if which.is_some() {
                return Some(Element {
                    from,
                    which,
                    ..Element::default()
                });
            }
        }
        text.0 = start;
    }
    let step = |text: &mut Scanner<'_>| text.take(&STEP).map(|step| number(&step[1..]));
    if let Some(step) = step(text) {
        return Some(Element {
            step: Some(step),
            ..Element::default()
        });
    }
    let mut read = Element::default();
    if text.take(&STAR).is_none() {
        read.from = Some(part.number(text.take(part.atom())?));
        let one = text.0;
        if text.take(&HYPHEN).is_some() {
            match text.take(part.atom()) {
                Some(to) => read.to = Some(part.number(to)),
                None => text.0 = one,
            }
        }
    }
    read.step = step(text);
    Some(read)
}

/// What a part lists, one at least.
fn list(text: &mut Scanner<'_>, part: Part) -> Option<Vec<Element>> {
    text.take(&MAYBE_COMMAS);
    let mut all = vec![element(text, part)?];
    loop {
        let before = text.0;
        let Some(next) = text.take(&COMMAS).and_then(|_| element(text, part)) else {
            // Commas that nothing comes after are of what follows.
            text.0 = before;
            break;
        };
        all.push(next);
    }
    text.take(&MAYBE_COMMAS);
    Some(all)
}

/// What the text says, by its parts, the zone it names, and what is left of it.
type Parts<'a> = (Vec<Vec<Element>>, Option<&'a str>, &'a str);

/// The text as these parts, when it begins so.
fn parts<'a>(text: &'a str, of: &[Part]) -> Option<Parts<'a>> {
    let mut text = Scanner(text);
    let mut all = Vec::new();
    for (nth, part) in of.iter().enumerate() {
        all.push(list(&mut text, *part)?);
        if matches!(part, Part::Days | Part::Weekdays) {
            text.take(&AND);
        }
        if nth + 1 < of.len() {
            text.take(&SPACES)?;
        }
    }
    let zone = text.take(&DELTA).or_else(|| text.take(&ZONE));
    Some((all, zone, text.0))
}

pub(crate) fn line(text: &str) -> Result<Line, Error> {
    use Part::{Days, Hours, Minutes, Months, Weekdays};
    let text = text.trim_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '\u{b}' | '\0'));
    let named = text.starts_with('@').then(|| {
        let (name, rest) = text
            .split_once(|c: char| c.is_ascii_whitespace())
            .unwrap_or((text, ""));
        let line = match name {
            "@yearly" | "@annually" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 0",
            "@daily" | "@midnight" => "0 0 * * *",
            "@noon" => "0 12 * * *",
            "@hourly" => "0 * * * *",
            _ => "",
        };
        format!("{line} {}", rest.trim_start())
    });
    let text = named.as_deref().map_or(text, str::trim_end);
    let with_seconds = parts(text, &[Minutes, Minutes, Hours, Days, Months, Weekdays]);
    // Of the two ways to read it the first that the text begins with is held against all of it.
    let (mut all, zone, rest) = with_seconds
        .or_else(|| parts(text, &[Minutes, Hours, Days, Months, Weekdays]))
        .ok_or(Error::Unreadable)?;
    if !rest.is_empty() {
        return Err(Error::Unreadable);
    }
    let zone = match zone {
        Some(name) => self::zone(name.trim_start())?,
        None => TimeZone::UTC,
    };
    let seconds = if all.len() == 6 {
        numbers(&all.remove(0), (0, 59), false)?
    } else {
        Some(vec![0])
    };
    let mut line = Line {
        seconds,
        minutes: numbers(&all[0], (0, 59), false)?,
        hours: numbers(&all[1], (0, 23), true)?,
        days: numbers(&all[2], (1, 31), false)?,
        months: numbers(&all[3], (1, 12), false)?,
        weekdays: weekdays(&all[4])?,
        both: text.contains('&'),
        zone,
    };
    if let (Some(days), Some(months)) = (&line.days, &line.months) {
        // Days that no month of these has are none, and months without a day of these.
        let has =
            |month: i64, day: i64| usize::try_from(month).is_ok_and(|month| day <= MOST[month]);
        let these = |of: &[i64], fits: &dyn Fn(i64) -> bool| -> Vec<i64> {
            of.iter().copied().filter(|one| fits(*one)).collect()
        };
        let left = these(months, &|month| days.iter().any(|day| has(month, *day)));
        let days = these(days, &|day| months.iter().any(|month| has(*month, day)));
        if left.is_empty() || days.is_empty() {
            return Err(Error::Unreadable);
        }
        (line.months, line.days) = (Some(left), Some(days));
    }
    Ok(line)
}

/// The numbers that `elements` come to, from the least to the greatest, or `None` when they leave out none.
fn numbers(elements: &[Element], ends: (i64, i64), hours: bool) -> Result<Option<Vec<i64>>, Error> {
    let mut all = Vec::new();
    let mut leaves_out = true;
    for element in elements {
        match element.expand(ends)? {
            Some(more) => all.extend(more),
            None => leaves_out = false,
        }
    }
    if !leaves_out {
        return Ok(None);
    }
    if hours {
        for hour in &mut all {
            *hour %= 24;
        }
    }
    all.sort_unstable();
    all.dedup();
    Ok(Some(all))
}

impl Element {
    /// Its numbers, in a circle from `least` to `most`: `None` for all of them.
    fn expand(self, (least, most): (i64, i64)) -> Result<Option<Vec<i64>>, Error> {
        let to = self.to.or(self.step.map(|_| most));
        match (self.from, to, self.step) {
            (None, None, None) => return Ok(None),
            (Some(one), None, _) => return Ok(Some(vec![one])),
            _ => {}
        }
        let step = self.step.unwrap_or(1);
        let from = self.from.unwrap_or(least);
        let mut to = to.filter(|to| *to >= 0 || from <= 0).unwrap_or(most);
        if (from, to, step) == (least, most, 1) {
            return Ok(None);
        }
        if (from < 0 && to > 0) || (to < 0 && from > 0) {
            return Err(Error::Failing);
        }
        let (begins, ends) = if from < 0 { (-most, -1) } else { (least, most) };
        let step = usize::try_from(step).ok().filter(|step| *step > 0);
        let step = step.ok_or(Error::Failing)?;
        let mut all = Vec::new();
        let mut at = from;
        loop {
            all.push(at);
            if at == to {
                break;
            }
            at += 1;
            if at > ends {
                at = begins;
                if to > ends {
                    to -= ends + 1;
                }
            }
            if i64::try_from(all.len()).unwrap_or(i64::MAX) > 2 * most {
                return Err(Error::Failing);
            }
        }
        Ok(Some(all.into_iter().step_by(step).collect()))
    }
}

fn weekdays(elements: &[Element]) -> Result<Option<Vec<Weekday>>, Error> {
    let mut all = Vec::new();
    let mut each = |day: i64| {
        all.push(Weekday {
            day: if day > 6 { day - 7 } else { day },
            which: Which::Each,
        });
    };
    let mut counted = Vec::new();
    for element in elements {
        let Element {
            from,
            to,
            step,
            which,
        } = *element;
        match (from, to, step) {
            (Some(day), ..) if which.is_some() => {
                let day = if day == 7 { 0 } else { day };
                counted.extend(which.map(|which| Weekday { day, which }));
            }
            (_, _, Some(step)) => {
                let last = to.or(from).unwrap_or(6);
                let step = usize::try_from(step.max(1)).unwrap_or(1);
                (from.unwrap_or(0)..=last).step_by(step).for_each(&mut each);
            }
            (Some(from), Some(to), None) => {
                let to = if from > to { to + 7 } else { to };
                (from..=to).for_each(&mut each);
            }
            (Some(day), None, None) => each(day),
            (None, ..) => {}
        }
    }
    all.extend(counted);
    all.sort_unstable();
    all.dedup();
    // Ruby has no order for a day counted in the month and the same one counted by weeks.
    let kinds = |one: &[Weekday]| {
        one[0].day == one[1].day
            && matches!(one[0].which, Which::InMonth(_))
            && matches!(one[1].which, Which::InWeeks(..))
    };
    if all.windows(2).any(kinds) {
        return Err(Error::Failing);
    }
    Ok(Some(all).filter(|all| !all.is_empty()))
}

/// The time zone called `name`: one of the IANA, so far from UTC, or both an abbreviation and that. What comes after a name that is known is not looked at.
fn zone(name: &str) -> Result<TimeZone, Error> {
    let name = match name {
        "UTC-11" => "Etc/GMT+11",
        "UTC+12" => "Etc/GMT-12",
        "UTC-02" => "Etc/GMT+2",
        "CST5CDT" => "CST6CDT",
        name => name,
    };
    if name.starts_with(['+', '-']) {
        return offset(name).ok_or(Error::Unreadable);
    }
    if let Some(zone) = abbreviated(name) {
        return Ok(zone);
    }
    let mut ends = (1..=name.len()).rev().map(|end| &name[..end]);
    let found = ends.find_map(|name| {
        // Et-orbi takes these for names, and then nobody knows them.
        let odd = FAR.is_match(name).then_some(Err(Error::Failing));
        odd.or_else(|| known(name).map(Ok))
    });
    found.unwrap_or(Err(Error::Unreadable))
}

/// The zone of the IANA with this very name.
fn known(name: &str) -> Option<TimeZone> {
    let zone = TimeZone::get(name).ok()?;
    (zone.iana_name() == Some(name)).then_some(zone)
}

/// The first zone, by their names, whose clock has the abbreviation at one end of this year or in the middle of it, and is as far from UTC then as the name says: `CET+1`.
fn abbreviated(name: &str) -> Option<TimeZone> {
    let said = ABBREVIATED.captures(name)?;
    let part = |at: usize| said.get(at).map_or("", |part| part.as_str());
    let (hours, minutes): (i32, i32) = (part(3).parse().ok()?, part(4).parse().unwrap_or(0));
    let far = (hours * 3600 + minutes * 60) * if part(2) == "+" { 1 } else { -1 };
    let short = part(1);
    let longer = format!("{short}T");
    let year = TimeZone::UTC.to_datetime(Timestamp::now()).year();
    let noted = [(1, 1), (7, 1)].map(|(month, day)| {
        let midnight = Date::new(year, month, day).ok()?.at(0, 0, 0, 0);
        TimeZone::UTC.to_timestamp(midnight).ok()
    });
    let mut names: Vec<String> = tz::db().available().map(|name| name.to_string()).collect();
    names.sort_unstable();
    names
        .iter()
        .filter(|name| !name.starts_with("posix") && !name.starts_with("right/"))
        .find_map(|name| {
            let zone = known(name)?;
            let fits = noted.iter().flatten().any(|at| {
                let info = zone.to_offset_info(*at);
                let called = info.abbreviation();
                info.offset().seconds() == far
                    && (called == short || (short.len() < 4 && called == longer))
            });
            fits.then_some(zone)
        })
}

/// Fewer than twelve hours from UTC, with a sign that is that of the hours alone.
fn offset(text: &str) -> Option<TimeZone> {
    let digits = text[1..].replace(':', "");
    let (hours, minutes) = digits.split_at(2);
    let (hours, minutes): (i32, i32) = (hours.parse().ok()?, minutes.parse().ok()?);
    if hours > 11 {
        return None;
    }
    let seconds = if text.starts_with('-') && hours > 0 {
        -hours * 3600 - minutes * 60
    } else {
        hours * 3600 + minutes * 60
    };
    Some(TimeZone::fixed(Offset::from_seconds(seconds).ok()?))
}
