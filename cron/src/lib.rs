//! Lines of cron as Ruby programs read them: the syntax of the gem fugit 1.11.2, and when a line is due next.
//!
//! - [`Line::read`] reads one, `30 4 1,15 * 5 Europe/Berlin`: minutes, hours, days of the month, months and days of the week, before them
//!   seconds when there are six fields, and at the end a time zone. Besides what every cron knows fugit has names (`mon`, `jan`, `@daily`),
//!   the last days of a month (`l`, `-3`), the days of a week counted in the month (`fri#2`, `fri#l`) or by weeks (`mon%2`), and `&` where
//!   both the day of the month and that of the week have to fit.
//! - [`Line::after`] tells when it is due next, by the clock of its zone: a time that a change of the clock leaves out is not due that day, and
//!   one that comes twice is due once.
//!
//! ```
//! use std::time::{Duration, SystemTime};
//!
//! use jeopseon_cron::Line;
//!
//! let line = Line::read("0 1 * * * Europe/Berlin")?;
//! // 2026-12-28 17:46:40 in UTC
//! let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_480_000);
//!
//! // 2026-12-29 01:00 in Berlin
//! assert_eq!(line.after(now)?, SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_502_400));
//! assert!(Line::read("0 1 * *").is_err());
//! # Ok::<(), jeopseon_cron::Error>(())
//! ```
//!
//! # What it wraps
//!
//! [`jiff`](https://crates.io/crates/jiff) is a Rust implementation of the calendar and the clock; it reads the time zones of the system. The syntax
//! and the reckoning are a Rust implementation written here, ported from fugit and from what that takes of et-orbi 1.2.11, whose answers
//! `tests/corpus` holds. Their surprises are kept: of `mon#1,mon#3` only the first counts, and `5-1/2` is no day of the week, which leaves out none.
#![forbid(unsafe_code)]

mod due;
mod read;

use std::time::SystemTime;

use jiff::tz::TimeZone;

/// Why there is no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// The text is no line of cron: fugit gives nothing for it.
    #[error("no line of cron")]
    Unreadable,
    /// Fugit fails on it with an error of Ruby, as with a step of none (`*/0`).
    #[error("a line of cron that cannot be reckoned with")]
    Failing,
    /// It is due at no time that is found.
    #[error("a line of cron that is never due")]
    Never,
}

/// A line of cron. A part that restricts nothing is `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    seconds: Option<Vec<i64>>,
    minutes: Option<Vec<i64>>,
    hours: Option<Vec<i64>>,
    /// Those from the end of the month are negative, the last is -1.
    days: Option<Vec<i64>>,
    months: Option<Vec<i64>>,
    weekdays: Option<Vec<Weekday>>,
    /// Whether the day of the month and that of the week both have to fit, where either is enough else.
    both: bool,
    zone: TimeZone,
}

/// A day of the week, from Sunday, 0, on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Weekday {
    day: i64,
    which: Which,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Which {
    Each,
    /// The first of the month is 1, the last -1.
    InMonth(i64),
    /// In one week of so many, the one with this rest.
    InWeeks(i64, i64),
}

impl Line {
    /// Reads `text`. Without a zone at its end it goes by UTC, where fugit goes by the zone of the computer.
    ///
    /// # Errors
    ///
    /// When fugit does not read it.
    pub fn read(text: &str) -> Result<Self, Error> {
        read::line(text)
    }

    /// When it is due next after `time`.
    ///
    /// # Errors
    ///
    /// When it is not due again, as far as fugit looks.
    pub fn after(&self, time: SystemTime) -> Result<SystemTime, Error> {
        due::after(self, time)
    }

    /// Whether it is due at `time`.
    ///
    /// # Errors
    ///
    /// When it cannot be reckoned with.
    pub fn is_due(&self, time: SystemTime) -> Result<bool, Error> {
        due::is_due(self, time)
    }
}
