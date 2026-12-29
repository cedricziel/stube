//! Writes the `VTIMEZONE` of an IANA time zone (RFC 5545, section 3.6.5), so that a
//! program without time zone data of its own reads the same times.
use crate::fields::code;
use jiff::{
    SignedDuration, Timestamp,
    civil::{DateTime, Weekday, date},
    tz::{Dst, Offset, TimeZone},
};
use std::fmt::Write as _;

/// After this many years every weekday has been on every date of a month.
const YEARS_OF_A_RULE: i16 = 28;
/// How far single changes are listed when they follow no yearly rule.
const YEARS_LISTED: i16 = 20;

struct Change {
    at: Timestamp,
    /// What a clock shows at the change, before it is set.
    clock: DateTime,
    before: Offset,
    after: Offset,
    summer: bool,
    name: String,
}

/// One change of each year, such as the last Sunday in March at 02:00.
struct Rule {
    month: i8,
    weekday: Weekday,
    days: Days,
    clock: jiff::civil::Time,
    before: Offset,
    after: Offset,
}

#[derive(PartialEq, Eq)]
enum Days {
    Last,
    Nth(i8),
    /// The one weekday within the seven days from this one.
    From(i8),
}

impl Rule {
    /// The rule that all these changes follow, one from each year.
    fn of(changes: &[&Change]) -> Option<Self> {
        let first = changes.first()?;
        let days = changes.iter().map(|change| change.clock.day());
        let last = |change: &&Change| change.clock.day() + 7 > change.clock.date().days_in_month();
        let nth = (first.clock.day() - 1) / 7 + 1;
        let rule = Self {
            month: first.clock.month(),
            weekday: first.clock.date().weekday(),
            days: if changes.iter().all(last) {
                Days::Last
            } else if days.clone().all(|day| (day - 1) / 7 + 1 == nth) {
                Days::Nth(nth)
            } else {
                Days::From(days.min()?)
            },
            clock: first.clock.time(),
            before: first.before,
            after: first.after,
        };
        changes
            .iter()
            .all(|change| rule.fits(change))
            .then_some(rule)
    }

    fn fits(&self, change: &Change) -> bool {
        let day = change.clock.day();
        change.clock.month() == self.month
            && change.clock.date().weekday() == self.weekday
            && change.clock.time() == self.clock
            && (change.before, change.after) == (self.before, self.after)
            && match self.days {
                Days::Last => day + 7 > change.clock.date().days_in_month(),
                Days::Nth(nth) => (day - 1) / 7 + 1 == nth,
                Days::From(first) => (first..first + 7).contains(&day),
            }
    }

    fn text(&self) -> String {
        let weekday = code(self.weekday);
        let days = match self.days {
            Days::Last => format!("BYDAY=-1{weekday}"),
            Days::Nth(nth) => format!("BYDAY={nth}{weekday}"),
            Days::From(first) => {
                let days: Vec<_> = (first..first + 7).map(|day| day.to_string()).collect();
                format!("BYMONTHDAY={};BYDAY={weekday}", days.join(","))
            }
        };
        format!("RRULE:FREQ=YEARLY;BYMONTH={};{days}\r\n", self.month)
    }
}

/// The definition of `zone` for times from `start` on. It is the same for every event
/// that starts under the rules of today.
pub(crate) fn definition(name: &str, zone: &TimeZone, start: Timestamp) -> Option<String> {
    since(name, zone, start, start)
}

/// The same for times from `start` on, with the rules that hold at `now`, which is not
/// before it.
pub(crate) fn since(
    name: &str,
    zone: &TimeZone,
    start: Timestamp,
    now: Timestamp,
) -> Option<String> {
    let year = zone.to_datetime(now).year();
    let from = zone.to_datetime(start).year().min(1971) - 1;
    let changes = changes(zone, from, year + 1 + YEARS_OF_A_RULE)?;
    let of_year = |year: i16| -> Vec<&Change> {
        changes
            .iter()
            .filter(|change| change.clock.year() == year)
            .collect()
    };
    let rules = yearly_rules(
        &(year + 1..=year + YEARS_OF_A_RULE)
            .map(of_year)
            .collect::<Vec<_>>(),
    );
    let follows = |wanted: i16| {
        let found = of_year(wanted);
        rules.as_ref().is_some_and(|rules| {
            rules.len() == found.len() && rules.iter().zip(found).all(|(rule, c)| rule.fits(c))
        })
    };
    // The first year from which on every year follows the rules.
    let earliest = changes.first().map_or(year, |change| change.clock.year());
    let since = rules.as_ref().map(|_| {
        (earliest..=year)
            .rev()
            .take_while(|year| follows(*year))
            .last()
            .unwrap_or(year + 1)
    });
    let end = since.unwrap_or(year + YEARS_LISTED + 1);

    let mut text = format!("BEGIN:VTIMEZONE\r\nTZID:{name}\r\n");
    let current = changes.iter().rposition(|change| change.at <= start);
    if current.is_none() {
        let offset = zone.to_offset(start);
        let day = zone.to_datetime(start).date().min(date(1970, 1, 2));
        observance(
            &mut text,
            &Change {
                at: start,
                clock: day
                    .yesterday()
                    .ok()?
                    .to_datetime(jiff::civil::Time::midnight()),
                before: offset,
                after: offset,
                summer: false,
                name: zone.to_offset_info(start).abbreviation().to_owned(),
            },
            None,
        );
    }
    for change in &changes[current.unwrap_or(0)..] {
        if change.clock.year() < end {
            observance(&mut text, change, None);
        }
    }
    if let (Some(rules), Some(first)) = (&rules, since) {
        for (rule, change) in rules.iter().zip(of_year(first)) {
            observance(&mut text, change, Some(rule));
        }
    }
    text.push_str("END:VTIMEZONE\r\n");
    Some(text)
}

/// Every change of the clocks from the start of one year to the end of another.
fn changes(zone: &TimeZone, from: i16, to: i16) -> Option<Vec<Change>> {
    let from = TimeZone::UTC
        .to_timestamp(date(from, 1, 1).at(0, 0, 0, 0))
        .ok()?;
    zone.following(from)
        .map(|change| {
            let at = change.timestamp();
            let before = zone.to_offset(at.checked_sub(SignedDuration::from_secs(1)).ok()?);
            Some(Change {
                at,
                clock: before.to_datetime(at),
                before,
                after: change.offset(),
                summer: change.dst() == Dst::Yes,
                name: change.abbreviation().to_owned(),
            })
        })
        .take_while(|change| {
            change
                .as_ref()
                .is_none_or(|change| change.clock.year() <= to)
        })
        .filter(|change| {
            change
                .as_ref()
                .is_none_or(|change| change.before != change.after)
        })
        .collect()
}

/// The rules that all these years follow. A zone without changes follows none of them,
/// which is a rule too.
fn yearly_rules(years: &[Vec<&Change>]) -> Option<Vec<Rule>> {
    let each = years.first()?.len();
    if years.iter().any(|year| year.len() != each) {
        return None;
    }
    (0..each)
        .map(|n| Rule::of(&years.iter().map(|year| year[n]).collect::<Vec<_>>()))
        .collect()
}

fn observance(text: &mut String, change: &Change, rule: Option<&Rule>) {
    let part = if change.summer {
        "DAYLIGHT"
    } else {
        "STANDARD"
    };
    let _ = write!(
        text,
        "BEGIN:{part}\r\nDTSTART:{}\r\nTZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\nTZNAME:{}\r\n{}END:{part}\r\n",
        change.clock.strftime("%Y%m%dT%H%M%S"),
        offset(change.before),
        offset(change.after),
        change.name,
        rule.map(Rule::text).unwrap_or_default(),
    );
}

fn offset(offset: Offset) -> String {
    let seconds = offset.seconds().abs();
    let sign = if offset.seconds() < 0 { '-' } else { '+' };
    let (hours, minutes, rest) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if rest == 0 {
        format!("{sign}{hours:02}{minutes:02}")
    } else {
        format!("{sign}{hours:02}{minutes:02}{rest:02}")
    }
}
