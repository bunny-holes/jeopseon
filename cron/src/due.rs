//! When a line is due. Ported from fugit 1.11.2 (MIT), `lib/fugit/cron.rb`, and from what that takes of et-orbi 1.2.11 (MIT), `lib/et-orbi/time.rb`: it steps from month to
//! month, day to day, hour to hour and minute to minute, as many seconds as each has, and looks at the clock there. A day may so be reached at another hour than its first.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;
use jiff::civil::{Date, DateTime, date};
use jiff::tz::{AmbiguousOffset, TimeZone};

use crate::{Error, Line, Which};

/// So often it steps before it gives up.
const STEPS: usize = 2048;

const MINUTE: i64 = 60;
const HOUR: i64 = 3600;
const DAY: i64 = 24 * HOUR;

/// A second, and what the clock of the zone shows then.
#[derive(Clone, Copy)]
struct Moment {
    second: i64,
    shown: DateTime,
}

impl Moment {
    fn new(second: i64, zone: &TimeZone) -> Result<Self, Error> {
        let at = Timestamp::from_second(second).map_err(|_| Error::Never)?;
        let shown = zone.to_datetime(at);
        Ok(Self { second, shown })
    }

    /// The moment when the clock shows `shown`: none where the clock leaves it out or shows it twice.
    fn of(shown: DateTime, zone: &TimeZone) -> Option<Self> {
        let at = zone.to_ambiguous_timestamp(shown);
        if !matches!(at.offset(), AmbiguousOffset::Unambiguous { .. }) {
            return None;
        }
        let second = at.compatible().ok()?.as_second();
        Some(Self { second, shown })
    }

    fn later(self, seconds: i64, zone: &TimeZone) -> Result<Self, Error> {
        Self::new(self.second + seconds, zone)
    }

    fn hour(self) -> i64 {
        self.shown.hour().into()
    }

    fn minute(self) -> i64 {
        self.shown.minute().into()
    }

    fn seconds(self) -> i64 {
        self.shown.second().into()
    }

    /// The first of the next month.
    fn next_month(self, zone: &TimeZone) -> Result<Self, Error> {
        let (year, month) = (self.shown.year(), self.shown.month());
        let (year, month) = if month == 12 {
            (year + 1, 1)
        } else {
            (year, month + 1)
        };
        let first = Date::new(year, month, 1).map_err(|_| Error::Never)?;
        Self::of(first.at(0, 0, 0, 0), zone).ok_or(Error::Failing)
    }

    /// The next day, at midnight where the day has it.
    fn next_day(self, zone: &TimeZone) -> Result<Self, Error> {
        let rest = (24 - self.hour()) * HOUR - self.minute() * MINUTE - self.seconds();
        let next = self.later(rest, zone)?;
        let rest = (24 - next.hour()) * HOUR;
        match next.hour() {
            0 => Ok(next),
            1..12 => {
                let midnight = next.shown.date().at(0, 0, 0, 0);
                match zone.to_ambiguous_timestamp(midnight).offset() {
                    AmbiguousOffset::Gap { .. } => next.later(rest, zone),
                    AmbiguousOffset::Fold { .. } => Err(Error::Failing),
                    AmbiguousOffset::Unambiguous { .. } => {
                        Self::of(midnight, zone).ok_or(Error::Failing)
                    }
                }
            }
            _ => next.later(rest, zone),
        }
    }

    /// Its zone as the clock shows it: how far it is from UTC, and by what name.
    fn zone(self, zone: &TimeZone) -> Result<(i32, String), Error> {
        let at = Timestamp::from_second(self.second).map_err(|_| Error::Never)?;
        let shown = zone.to_offset_info(at);
        Ok((shown.offset().seconds(), shown.abbreviation().to_owned()))
    }
}

/// Whether a part that lists `numbers` has this one.
fn has(numbers: Option<&Vec<i64>>, number: i64) -> bool {
    numbers.is_none_or(|numbers| numbers.contains(&number))
}

impl Line {
    fn fits_weekday(&self, at: Moment) -> Result<bool, Error> {
        let Some(weekdays) = &self.weekdays else {
            return Ok(true);
        };
        let today = i64::from(at.shown.weekday().to_sunday_zero_offset());
        // Fugit looks at the first of the same name alone.
        let Some(weekday) = weekdays.iter().find(|weekday| weekday.day == today) else {
            return Ok(false);
        };
        Ok(match weekday.which {
            Which::Each => true,
            Which::InMonth(nth) => {
                let (day, last) = (
                    i64::from(at.shown.day()),
                    i64::from(at.shown.days_in_month()),
                );
                let seen = if nth > 0 {
                    (day - 1) / 7 + 1
                } else {
                    -((last - day) / 7 + 1)
                };
                nth == seen
            }
            Which::InWeeks(every, rest) => {
                let noon =
                    |day: Date| Moment::of(day.at(12, 0, 0, 0), &self.zone).ok_or(Error::Failing);
                let since = noon(at.shown.date())?.second - noon(date(2019, 1, 1))?.second;
                let week = since.div_euclid(7 * DAY) + 1;
                if every == 0 {
                    return Err(Error::Failing);
                }
                week.rem_euclid(every) == rest.rem_euclid(every)
            }
        })
    }

    fn fits_day(&self, at: Moment) -> Result<bool, Error> {
        let Some(days) = &self.days else {
            return Ok(true);
        };
        // A day before the first of the next month is the last one of this, but where that has an hour less.
        let last = at.next_month(&self.zone)?.later(-DAY, &self.zone)?;
        let after = i64::from(last.shown.day()) + 1;
        let today = i64::from(at.shown.day());
        Ok(days
            .iter()
            .any(|day| today == if *day < 1 { after + day } else { *day }))
    }

    fn fits(&self, at: Moment) -> Result<bool, Error> {
        if self.weekdays.is_some() && self.days.is_some() && !self.both {
            // As cron does: when both are restricted either is enough.
            return Ok(self.fits_weekday(at)? || self.fits_day(at)?);
        }
        Ok(self.fits_weekday(at)? && self.fits_day(at)?)
    }

    /// The seconds from `second` to the next one it is due at, in this minute or the next.
    fn to_second(&self, second: i64) -> i64 {
        let seconds = self.seconds.as_deref().unwrap_or_default();
        let next = seconds.iter().find(|one| **one > second);
        next.map_or_else(
            || MINUTE - second + seconds.first().unwrap_or(&0),
            |next| next - second,
        )
    }
}

pub(crate) fn after(line: &Line, time: SystemTime) -> Result<SystemTime, Error> {
    let zone = &line.zone;
    let mut from = second_of(time);
    let mut at = Moment::new(from, zone)?;
    // What the clock showed at last, that of UTC to begin with, and by which zone.
    let mut shown = (Moment::new(from, &TimeZone::UTC)?.shown, at.zone(zone)?);
    for _ in 0..STEPS {
        at = if from == at.second {
            at.later(1, zone)?
        } else if !has(line.months.as_ref(), at.shown.month().into()) {
            at.next_month(zone)?
        } else if !line.fits(at)? {
            at.next_day(zone)?
        } else if !has(line.hours.as_ref(), at.hour()) {
            at.later((60 - at.minute()) * MINUTE - at.seconds(), zone)?
        } else if !has(line.minutes.as_ref(), at.minute()) {
            at.later(MINUTE - at.seconds(), zone)?
        } else if !has(line.seconds.as_ref(), at.seconds()) {
            at.later(line.to_second(at.seconds()), zone)?
        } else {
            // When summer ends the clock shows an hour again: it was due then.
            let now = (at.shown, at.zone(zone)?);
            if now.0 != shown.0 || now.1 == shown.1 {
                let second = u64::try_from(at.second).map_err(|_| Error::Never)?;
                return Ok(UNIX_EPOCH + Duration::from_secs(second));
            }
            (from, shown) = (at.second, now);
            at
        };
    }
    Err(Error::Never)
}

pub(crate) fn is_due(line: &Line, time: SystemTime) -> Result<bool, Error> {
    let at = Moment::new(second_of(time), &line.zone)?;
    Ok(has(line.months.as_ref(), at.shown.month().into())
        && line.fits(at)?
        && has(line.hours.as_ref(), at.hour())
        && has(line.minutes.as_ref(), at.minute())
        && has(line.seconds.as_ref(), at.seconds()))
}

/// The whole seconds since 1970.
fn second_of(time: SystemTime) -> i64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
}
