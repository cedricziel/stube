//! Single weeks of a weekly task. A program that keeps the task itself open says in a `VTODO`
//! of its own that one week is done (RFC 5545, section 3.8.4.4), and in `EXDATE` that one is
//! left out.
use super::{
    Alarm, Date, Edits, File, Line, Open, Point, TaskRepeat, TimeZone, fold, is, is_done,
    known_zone,
};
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

/// The week of a weekly task's date, and what comes after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThisWeek {
    /// How it stands.
    pub state: Week,
    /// The date in this week, which can be another one than that of the task.
    pub due: Date,
    /// The date of the task in the next week that is neither done nor left out.
    pub next: Option<Date>,
}

/// Weeks from the one of the date on, in days after it.
#[derive(Default)]
struct Weeks {
    done: BTreeSet<i32>,
    left_out: BTreeSet<i32>,
    /// A week is open and says something else than the task.
    differs: bool,
    /// The date in the first week, where that says another one.
    moved: Option<Date>,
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

/// The week of a weekly task's date. `None` when it is no weekly task.
#[must_use]
pub fn this_week(source: &str) -> Option<ThisWeek> {
    let file = File::read(source)?;
    if !file.repeat().is_weekly() {
        return None;
    }
    let weeks = file.weeks()?;
    let state = if weeks.done.contains(&0) {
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
    Some(ThisWeek {
        state,
        due: weeks.moved.unwrap_or(due),
        next: due.checked_add(Span::new().try_days(next).ok()?).ok(),
    })
}

impl File<'_> {
    /// How a task with a weekly rule repeats, by what is said about single weeks.
    pub(super) fn repeat_of_weeks(&self) -> TaskRepeat {
        match self.weeks() {
            Some(weeks) if weeks.differs => TaskRepeat::Differs,
            Some(_) => TaskRepeat::Weekly,
            None => TaskRepeat::Other,
        }
    }

    fn weeks(&self) -> Option<Weeks> {
        let mut weeks = Weeks::default();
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
            if !fits {
                return None;
            }
            if done {
                weeks.done.insert(days);
            } else if !self.repeats_in(part, days, &own) {
                weeks.differs = true;
                if days == 0 {
                    weeks.moved = self.date_in(part);
                }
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

    /// The date that a single week has, by the clocks of the task where that is known.
    fn date_in(&self, part: &Open<'_>) -> Option<Date> {
        let due = part.lines.iter().find(|line| is(line, "DUE"))?;
        let due = point(due)?;
        let Some((days, _)) = self.place(&due) else {
            return Some(due.date());
        };
        Some(later(&self.start()?, days)?.date())
    }

    /// Takes out what is over once the date is `moved` days later. A week that is still to
    /// come stays, as does the new one of the date if it differs. One that is open and says
    /// nothing new goes with every change.
    pub(super) fn tidy(&self, edits: &mut Edits, moved: Option<i32>) {
        let stays = |at: Option<Point>| {
            let place = at.and_then(|at| self.place(&at));
            place.is_some_and(|(days, _)| {
                let ahead = days - moved.unwrap_or_default();
                moved.is_none() || (ahead > 0 && ahead % 7 == 0)
            })
        };
        let own = told(&self.lines);
        for part in &self.days {
            let id = part.lines.iter().find(|line| is(line, "RECURRENCE-ID"));
            let id = id.and_then(point);
            let days = id.as_ref().and_then(|id| Some(self.place(id)?.0));
            let stays = if is_done(&part.lines) {
                stays(id)
            } else {
                days.is_some_and(|days| {
                    days >= moved.unwrap_or(days) && !self.repeats_in(part, days, &own)
                })
            };
            if !stays {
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
