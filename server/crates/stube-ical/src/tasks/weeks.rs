//! Single weeks of a weekly task. A program that keeps the task itself open says in a `VTODO`
//! of its own that one week is done (RFC 5545, section 3.8.4.4), and in `EXDATE` that one is
//! left out.
use super::{Alarm, Date, Edits, File, Line, Open, Point, TimeZone, fold, is, is_done, known_zone};
use crate::values::{listed, point};
use jiff::{Span, civil::Time};
use std::collections::BTreeSet;

/// How the week of a weekly task's date stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Week {
    /// It is still to do.
    Open,
    /// A program ticked off this one week.
    Done,
    /// It is left out.
    LeftOut,
}

/// Weeks from the one of the date on, in days after it.
struct Weeks {
    done: BTreeSet<i32>,
    left_out: BTreeSet<i32>,
}

/// Lines in which a week can differ from its task without telling a person anything new.
const MARKS: [&str; 12] = [
    "RECURRENCE-ID",
    "RRULE",
    "EXDATE",
    "STATUS",
    "COMPLETED",
    "PERCENT-COMPLETE",
    "DTSTAMP",
    "CREATED",
    "LAST-MODIFIED",
    "SEQUENCE",
    // These are compared as dates.
    "DTSTART",
    "DUE",
];

/// How the week of a weekly task's date stands, and the date of the next one that is neither
/// done nor left out. `None` when it is no weekly task.
#[must_use]
pub fn this_week(source: &str) -> Option<(Week, Option<Date>)> {
    let file = File::read(source)?;
    if file.repeat() != super::TaskRepeat::Weekly {
        return None;
    }
    let weeks = file.weeks()?;
    let now = if weeks.done.contains(&0) {
        Week::Done
    } else if weeks.left_out.contains(&0) {
        Week::LeftOut
    } else {
        Week::Open
    };
    let over = |days: &i32| weeks.done.contains(days) || weeks.left_out.contains(days);
    // One more week than are over is enough to find one that is not.
    let most = i32::try_from(weeks.done.len() + weeks.left_out.len()).ok()? + 1;
    let mut days = (1..=most).map(|week| week * 7);
    let next = days.find(|days| !over(days))?;
    let due = file.point("DUE")?.date();
    Some((now, due.checked_add(Span::new().try_days(next).ok()?).ok()))
}

impl File<'_> {
    /// Whether all that is said about single weeks is that they are done or left out.
    pub(super) fn has_plain_weeks(&self) -> bool {
        self.weeks().is_some()
    }

    fn weeks(&self) -> Option<Weeks> {
        let mut weeks = Weeks {
            done: BTreeSet::new(),
            left_out: BTreeSet::new(),
        };
        for line in self.lines.iter().filter(|line| is(line, "EXDATE")) {
            for value in line.value()?.split(',') {
                let (days, fits) = self.place(&listed(line, value)?)?;
                if fits && days >= 0 {
                    weeks.left_out.insert(days);
                }
            }
        }
        let own = told(&self.lines);
        for part in &self.days {
            let id = part.lines.iter().find(|line| is(line, "RECURRENCE-ID"))?;
            // It can also be about all weeks from this one on.
            if id
                .params()
                .any(|(name, _)| name.eq_ignore_ascii_case("RANGE"))
            {
                return None;
            }
            let (days, fits) = self.place(&point(id)?)?;
            let done = is_done(&part.lines);
            if done && days < 0 {
                continue;
            }
            if !fits || days < 0 || !(done || self.repeats_in(part, days, &own)) {
                return None;
            }
            if done {
                weeks.done.insert(days);
            }
        }
        Some(weeks)
    }

    fn start(&self) -> Option<Point> {
        self.point("DTSTART").or_else(|| self.point("DUE"))
    }

    /// How many days after the first week a time is, and whether the rule leads there.
    fn place(&self, at: &Point) -> Option<(i32, bool)> {
        let (start, at) = match (self.start()?, at) {
            (Point::Day(start), Point::Day(at)) => {
                (start.to_datetime(Time::MIN), at.to_datetime(Time::MIN))
            }
            (Point::Time(start, zone), Point::Time(at, other)) if zone == *other => (start, *at),
            (Point::Time(start, Some(zone)), Point::Time(at, Some(other))) if other == "UTC" => {
                let at = TimeZone::UTC.to_timestamp(*at).ok()?;
                (start, known_zone(&zone)?.to_datetime(at))
            }
            _ => return None,
        };
        let days = at.date().since(start.date()).ok()?.get_days();
        Some((days, at.time() == start.time() && days % 7 == 0))
    }

    /// Whether a week that is open says the same as the task, as one that somebody ticked off
    /// and opened again does.
    fn repeats_in(&self, part: &Open<'_>, days: i32, own: &[&str]) -> bool {
        let at = |name: &str| part.lines.iter().find(|line| is(line, name));
        let moved = |point: Option<Point>| point.and_then(|point| later(&point, days));
        at("DUE").and_then(point) == moved(self.point("DUE"))
            && at("DTSTART").is_none_or(|line| point(line) == moved(self.start()))
            && told(&part.lines) == own
            && part.parts == self.parts
            && alarm_lines(&part.alarms).eq(alarm_lines(&self.alarms))
    }

    /// Takes out what is over once the date is `moved` days later. A week that is still to
    /// come stays, and one that says nothing new goes with every change.
    pub(super) fn tidy(&self, edits: &mut Edits, moved: Option<i32>) {
        let stays = |at: Option<Point>| {
            let place = at.and_then(|at| self.place(&at));
            place.is_some_and(|(days, _)| {
                let ahead = days - moved.unwrap_or_default();
                moved.is_none() || (ahead > 0 && ahead % 7 == 0)
            })
        };
        for part in &self.days {
            let id = part.lines.iter().find(|line| is(line, "RECURRENCE-ID"));
            if !is_done(&part.lines) || !stays(id.and_then(point)) {
                edits.push((part.range.clone(), String::new()));
            }
        }
        for line in self.lines.iter().filter(|line| is(line, "EXDATE")) {
            let value = line.value().unwrap_or_default();
            let kept: Vec<_> = value
                .split(',')
                .filter(|day| stays(listed(line, day)))
                .collect();
            let kept = kept.join(",");
            if kept != value {
                let before = &line.text[..line.text.len() - value.len()];
                let line_now = (!kept.is_empty()).then(|| fold(&format!("{before}{kept}")));
                edits.push((line.range.clone(), line_now.unwrap_or_default()));
            }
        }
    }
}

/// What the lines tell a person, in an order that does not depend on the program.
fn told<'l>(lines: &'l [Line<'_>]) -> Vec<&'l str> {
    let mut told: Vec<&str> = lines
        .iter()
        .filter(|line| {
            let name = line.name().to_ascii_uppercase();
            !(MARKS.contains(&name.as_str()) || name.starts_with("X-MOZ-"))
        })
        .map(|line| line.text.as_ref())
        .collect();
    told.sort_unstable();
    told
}

fn alarm_lines<'l>(alarms: &'l [Alarm<'_>]) -> impl Iterator<Item = &'l str> {
    let lines = alarms.iter().flat_map(|alarm| &alarm.lines);
    lines.map(|line| line.text.as_ref())
}

fn later(point: &Point, days: i32) -> Option<Point> {
    let days = Span::new().try_days(days).ok()?;
    Some(match point {
        Point::Day(day) => Point::Day(day.checked_add(days).ok()?),
        Point::Time(clock, zone) => Point::Time(clock.checked_add(days).ok()?, zone.clone()),
    })
}

#[cfg(test)]
#[path = "weeks_tests.rs"]
mod tests;
