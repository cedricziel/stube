//! What a stored line says, as a form shows it. `None` is what a form cannot show.
use crate::fields::{End, Frequency, Point, Repeat, Rule, code};
use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, DateTime, Time, Weekday},
};
use stube_content_lines::{Line, unescape};

const WEEK: [Weekday; 7] = [
    Weekday::Monday,
    Weekday::Tuesday,
    Weekday::Wednesday,
    Weekday::Thursday,
    Weekday::Friday,
    Weekday::Saturday,
    Weekday::Sunday,
];

pub(crate) fn text(line: &Line<'_>) -> Option<String> {
    let text = unescape(line.value()?.trim());
    (!text.trim().is_empty()).then(|| text.trim().to_owned())
}

/// The time zone that a line names.
fn zone<'a>(line: &'a Line<'_>) -> Option<&'a str> {
    line.params()
        .find(|(name, _)| name.eq_ignore_ascii_case("TZID"))
        .map(|(_, zone)| zone)
}

pub(crate) fn point(line: &Line<'_>) -> Option<Point> {
    point_of(line, line.value()?)
}

/// One of the values in a line that lists several. A period counts by its start.
pub(crate) fn listed(line: &Line<'_>, value: &str) -> Option<Point> {
    point_of(line, value.split('/').next()?)
}

fn point_of(line: &Line<'_>, value: &str) -> Option<Point> {
    let value = value.trim();
    match (value.len(), value.strip_suffix(['Z', 'z'])) {
        (8, None) => Some(Point::Day(value.parse().ok()?)),
        (15, None) => Some(Point::Time(
            value.parse().ok()?,
            zone(line).map(str::to_owned),
        )),
        (16, Some(clock)) => Some(Point::Time(clock.parse().ok()?, Some("UTC".into()))),
        _ => None,
    }
}

/// A length as in `P1DT2H30M`: days by the calendar, and the rest by the clock.
pub(crate) fn length(text: &str) -> Option<(i64, SignedDuration)> {
    let value = text.trim().to_ascii_uppercase();
    let mut rest = value
        .strip_prefix('+')
        .unwrap_or(&value)
        .strip_prefix('P')?;
    let (mut days, mut seconds) = (0_i64, 0_i64);
    while !rest.is_empty() {
        rest = rest.strip_prefix('T').unwrap_or(rest);
        let digits = rest.find(|c: char| !c.is_ascii_digit())?;
        let number: i64 = rest[..digits].parse().ok().filter(|n| *n < 1_000_000)?;
        match rest.as_bytes()[digits] {
            b'W' => days += 7 * number,
            b'D' => days += number,
            b'H' => seconds += 3_600 * number,
            b'M' => seconds += 60 * number,
            b'S' => seconds += number,
            _ => return None,
        }
        rest = &rest[digits + 1..];
    }
    Some((days, SignedDuration::from_secs(seconds)))
}

/// A repeat rule beside this start. What the fields cannot say in full is `Custom`.
/// `local` tells what the clocks of the start show at an instant.
pub(crate) fn repeat(
    value: &str,
    start: &Point,
    local: &dyn Fn(Timestamp) -> Option<DateTime>,
) -> Repeat {
    rule(value, start, local).map_or(Repeat::Custom, Repeat::By)
}

fn rule(value: &str, start: &Point, local: &dyn Fn(Timestamp) -> Option<DateTime>) -> Option<Rule> {
    let first = start.date();
    let value = value.trim().to_ascii_uppercase();
    let mut parts: Vec<(&str, &str)> = Vec::new();
    for part in value.split(';').filter(|part| !part.is_empty()) {
        let (name, value) = part.split_once('=')?;
        if parts.iter().any(|(known, _)| *known == name) {
            return None;
        }
        parts.push((name, value));
    }
    let part = |name: &str| {
        parts
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, v)| *v)
    };
    let frequency = match part("FREQ")? {
        "DAILY" => Frequency::Daily,
        "WEEKLY" => Frequency::Weekly,
        "MONTHLY" => Frequency::Monthly,
        "YEARLY" => Frequency::Yearly,
        _ => return None,
    };
    let interval = part("INTERVAL").map_or(Some(1), |value| value.parse().ok())?;
    let mut end = End::Never;
    let mut weekdays = Vec::new();
    for (name, value) in &parts {
        let same = |number: i8| value.parse() == Ok(number);
        let fits = match *name {
            "FREQ" | "INTERVAL" => true,
            "COUNT" => {
                end = End::After(value.parse().ok()?);
                part("UNTIL").is_none()
            }
            "UNTIL" => {
                end = End::On(last(value, start, local)?);
                true
            }
            "BYDAY" if frequency == Frequency::Weekly => {
                for day in value.split(',') {
                    weekdays.push(WEEK.into_iter().find(|known| code(*known) == day)?);
                }
                weekdays.contains(&first.weekday())
            }
            // The start of a week only matters when some weeks are left out.
            "WKST" => frequency != Frequency::Weekly || interval == 1 || *value == "MO",
            "BYMONTHDAY" => {
                same(first.day()) && (frequency == Frequency::Monthly || part("BYMONTH").is_some())
            }
            "BYMONTH" => frequency == Frequency::Yearly && same(first.month()),
            _ => false,
        };
        if !fits {
            return None;
        }
    }
    let rule = Rule {
        frequency,
        interval,
        weekdays,
        end,
    }
    .in_full(first);
    crate::fields::check_repeat(&Repeat::By(rule.clone()), first)
        .is_none()
        .then_some(rule)
}

/// The value of a rule that a form cannot show, for a new time on the same date. Its last
/// day stays the same. `None` when the rule itself names times of the day.
pub(crate) fn at_another_time(
    value: &str,
    start: &Point,
    local: &dyn Fn(Timestamp) -> Option<DateTime>,
    until: &dyn Fn(Date) -> String,
) -> Option<String> {
    let mut parts = Vec::new();
    for part in value.trim().split(';') {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let value = value.trim().to_ascii_uppercase();
        parts.push(match name.trim().to_ascii_uppercase().as_str() {
            "BYHOUR" | "BYMINUTE" | "BYSECOND" => return None,
            "FREQ" if matches!(value.as_str(), "HOURLY" | "MINUTELY" | "SECONDLY") => return None,
            "UNTIL" => format!("{name}={}", until(last(&value, start, local)?)),
            _ => part.to_owned(),
        });
    }
    Some(parts.join(";"))
}

impl Rule {
    /// With the weekdays that it stands for, in order.
    pub(crate) fn in_full(mut self, start: Date) -> Self {
        if self.frequency == Frequency::Weekly {
            if self.weekdays.is_empty() {
                self.weekdays.push(start.weekday());
            }
            self.weekdays.sort_by_key(|day| day.to_monday_zero_offset());
            self.weekdays.dedup();
        }
        self
    }
}

/// The last date on which a day can start, when the rule ends at this time.
fn last(value: &str, start: &Point, local: &dyn Fn(Timestamp) -> Option<DateTime>) -> Option<Date> {
    let Point::Time(first, _) = start else {
        return value.get(..8)?.parse().ok();
    };
    let clock: DateTime = match (value.len(), value.strip_suffix('Z')) {
        // RFC 5545 wants a time here. Without one it is midnight, as the list of days reads it.
        (8, None) => value.parse::<Date>().ok()?.at(0, 0, 0, 0),
        (15, None) => value.parse().ok()?,
        (16, Some(clock)) => local(
            jiff::tz::Offset::UTC
                .to_timestamp(clock.parse().ok()?)
                .ok()?,
        )?,
        _ => return None,
    };
    if clock.time() < first.time() {
        clock.date().yesterday().ok()
    } else {
        Some(clock.date())
    }
}

/// The date of a day, at the time of the series when it names no time.
pub(crate) fn at(point: &Point, time: Time) -> DateTime {
    match point {
        Point::Day(day) => day.to_datetime(time),
        Point::Time(clock, _) => *clock,
    }
}
