//! The alarms of an event (RFC 5545, section 3.6.6), as reminders before its start.

use crate::{
    fields::{Fault, Point, fault},
    values::length,
};
use std::ops::Range;
use stube_content_lines::{Line, fold};

/// How many reminders an event can get here. Another program can store more.
const MOST: usize = 5;
const MINUTE: i64 = 60;
const HOUR: i32 = 60;
const DAY: i32 = 24 * HOUR;
/// Four weeks.
const EARLIEST: i32 = 28 * DAY;
/// Where a fault is, for as many entries as can be named.
const ENTRIES: [&str; 10] = [
    "reminders/0",
    "reminders/1",
    "reminders/2",
    "reminders/3",
    "reminders/4",
    "reminders/5",
    "reminders/6",
    "reminders/7",
    "reminders/8",
    "reminders/9",
];

/// A reminder that an event has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reminder {
    /// Its place among the alarms of the event.
    pub id: usize,
    /// How many minutes before the start. An event of whole days starts at midnight, so 9:00 on
    /// its first day is `-540`. `None` when only the stored text says when it rings.
    pub minutes_before_start: Option<i32>,
}

/// A reminder that an event shall have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WantedReminder {
    /// The one that it already has. Without a time, that one stays as it is.
    pub id: Option<usize>,
    /// How many minutes before the start.
    pub minutes_before_start: Option<i32>,
}

/// The lines of one `VALARM`.
pub(crate) struct Alarm<'a> {
    pub(crate) range: Range<usize>,
    pub(crate) lines: Vec<Line<'a>>,
}

impl Alarm<'_> {
    fn named(&self, name: &str) -> impl Iterator<Item = &Line<'_>> {
        self.lines
            .iter()
            .filter(move |line| line.name().eq_ignore_ascii_case(name))
    }

    fn says(&self, name: &str, values: &[&str]) -> bool {
        self.named(name).any(|line| {
            let value = line.value().unwrap_or_default().trim();
            values.iter().any(|known| value.eq_ignore_ascii_case(known))
        })
    }

    /// Some programs store an alarm that never rings, to say that nobody wants one.
    fn rings(&self) -> bool {
        !self.says("ACTION", &["NONE"])
    }

    fn minutes(&self, start: &Point) -> Option<i32> {
        let mut triggers = self.named("TRIGGER");
        let (trigger, None) = (triggers.next()?, triggers.next()) else {
            return None;
        };
        let plain = trigger.params().all(|(name, value)| {
            (name.eq_ignore_ascii_case("RELATED") && value.eq_ignore_ascii_case("START"))
                || (name.eq_ignore_ascii_case("VALUE") && value.eq_ignore_ascii_case("DURATION"))
        });
        let repeated = self.named("REPEAT").next().is_some() && !self.says("REPEAT", &["0"]);
        if !plain || repeated || !self.says("ACTION", &["DISPLAY", "AUDIO"]) {
            return None;
        }
        let value = trigger.value()?.trim();
        let (before, value) = value
            .strip_prefix('-')
            .map_or((-1, value), |value| (1, value));
        let (days, rest) = length(value)?;
        let seconds = days * 86_400 + rest.as_secs();
        let minutes = i32::try_from(before * seconds / MINUTE).ok()?;
        (seconds % MINUTE == 0 && allowed(minutes, start)).then_some(minutes)
    }
}

fn allowed(minutes: i32, start: &Point) -> bool {
    let latest = match start {
        // The last minute of the first day.
        Point::Day(_) => 1 - DAY,
        Point::Time(..) => 0,
    };
    (latest..=EARLIEST).contains(&minutes)
}

/// The alarms that ring, each with its place.
pub(crate) fn reminders(alarms: &[Alarm<'_>], start: &Point) -> Vec<Reminder> {
    alarms
        .iter()
        .enumerate()
        .filter(|(_, alarm)| alarm.rings())
        .map(|(id, alarm)| Reminder {
            id,
            minutes_before_start: alarm.minutes(start),
        })
        .collect()
}

/// What to replace in the source, and the new alarms.
#[derive(Default)]
pub(crate) struct AlarmEdits {
    pub(crate) old: Vec<(Range<usize>, String)>,
    pub(crate) new: String,
}

/// The edits that give an event these reminders. `start` is the one that it has now, and `new`
/// the one after the change.
pub(crate) fn edit(
    alarms: &[Alarm<'_>],
    wanted: &[WantedReminder],
    start: &Point,
    new: &Point,
) -> Result<AlarmEdits, Vec<Fault>> {
    let present = reminders(alarms, start);
    let stored = |entry: &WantedReminder| {
        let id = entry.id?;
        present.iter().find(|reminder| reminder.id == id)
    };
    // What each entry says in the end, and whether that is so already.
    let times: Vec<(Option<i32>, bool)> = wanted
        .iter()
        .map(|entry| {
            let now = stored(entry).and_then(|old| old.minutes_before_start);
            let then = entry.minutes_before_start.or(now);
            (then, then == now)
        })
        .collect();
    let mut edits = AlarmEdits::default();
    let mut faults = Vec::new();
    let mut kept = Vec::new();
    for (at, entry) in wanted.iter().enumerate() {
        let mut refuse = |detail| {
            let field = ENTRIES.get(at).copied().unwrap_or("reminders");
            faults.push(fault(field, detail));
        };
        let old = stored(entry);
        if let Some(id) = entry.id {
            if old.is_none() || kept.contains(&id) {
                refuse("The event has no such reminder, or it is named twice.");
                continue;
            }
            kept.push(id);
        }
        let Some(minutes) = entry.minutes_before_start else {
            if old.is_none() {
                refuse("Say how many minutes before the start.");
            }
            continue;
        };
        if times[at].1 {
            continue;
        }
        // Two that another program set to one time stay.
        let taken = times.iter().enumerate().any(|(other, (time, same))| {
            other != at && *time == Some(minutes) && (*same || other < at)
        });
        if old.is_some_and(|old| old.minutes_before_start.is_none()) {
            refuse("Another program set this reminder. Remove it and add a new one.");
        } else if !allowed(minutes, new) {
            refuse(match new {
                Point::Day(_) => {
                    "Choose a time from four weeks before to the end of the first day."
                }
                Point::Time(..) => "Choose a time from four weeks before to the start.",
            });
        } else if taken {
            refuse("There is another reminder at this time.");
        } else if old.is_none() && wanted.len() > MOST {
            refuse("An event can have five reminders.");
        }
        let line = trigger(minutes);
        match old {
            Some(old) => {
                let lines = alarms[old.id].named("TRIGGER");
                edits
                    .old
                    .extend(lines.map(|old| (old.range.clone(), fold(&line))));
            }
            None => edits.new.push_str(&alarm_with(&line)),
        }
    }
    for reminder in present.iter().filter(|old| !kept.contains(&old.id)) {
        let range = alarms[reminder.id].range.clone();
        edits.old.push((range, String::new()));
    }
    if faults.is_empty() {
        Ok(edits)
    } else {
        Err(faults)
    }
}

fn trigger(minutes: i32) -> String {
    let sign = if minutes > 0 { "-" } else { "" };
    let (hour, day) = (HOUR.unsigned_abs(), DAY.unsigned_abs());
    let length = match minutes.unsigned_abs() {
        0 => "PT0S".to_owned(),
        many if many % day == 0 => format!("P{}D", many / day),
        many if many % hour == 0 => format!("PT{}H", many / hour),
        many => format!("PT{many}M"),
    };
    format!("TRIGGER:{sign}{length}")
}

/// The description is no title, which would stay behind when the title changes.
fn alarm_with(trigger: &str) -> String {
    [
        "BEGIN:VALARM",
        "ACTION:DISPLAY",
        "DESCRIPTION:Reminder",
        trigger,
        "END:VALARM",
    ]
    .into_iter()
    .map(fold)
    .collect()
}
