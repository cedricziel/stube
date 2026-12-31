//! What Calendar needs to know about an iCalendar event (RFC 5545) that came from
//! outside. This is the only crate that uses `calcard-next`: size, nesting and part
//! limits come before the library, a panic inside it becomes "unreadable", and nothing
//! it writes is ever stored. Stored bytes are the ones a client sent, or lines that this
//! crate wrote from the fields of a form.

use calcard_next::{
    Entry, Parser,
    icalendar::{ICalendar, ICalendarComponentType, ICalendarProperty, ICalendarValue},
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use stube_content_lines::{Line, lines};

mod alarms;
mod budget;
mod days;
mod edit;
mod fields;
mod file;
mod found;
mod guard;
mod join;
mod span;
mod tasks;
mod values;
mod zone_text;
mod zones;

pub use alarms::{Reminder, WantedReminder, reminder_words};
pub use budget::Budget;
pub use days::{Moment, Occurrence, Window, occurrences};
pub use edit::{
    Change, Details, Following, NewReminder, Refusal, change, change_following, delete_day,
    delete_following, details, details_following, first_day, new_reminders,
};
pub use fields::{End, Fault, Fields, Frequency, Point, Repeat, Rule, code, create, day};
pub use file::{
    BadFile, CalendarFile, FileEvent, LeftOut, MAX_FILE_BYTES, Reason, digest, without_alarms,
};
pub use found::{Words, nearest, words};
pub use jiff::{
    Timestamp,
    civil::{Date, Weekday},
};
pub use join::JoinedFile;
pub use span::Span;
pub use tasks::{
    Task, TaskChange, TaskRepeat, ThisWeek, Week, change_task, create_task, separate_task,
    this_week,
};

#[cfg(test)]
mod alarm_tests;
#[cfg(test)]
mod create_tests;
#[cfg(test)]
mod day_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod following_tests;
#[cfg(test)]
mod found_tests;
#[cfg(test)]
mod join_tests;
#[cfg(test)]
mod kept_tests;
#[cfg(test)]
mod tasks_tests;
#[cfg(test)]
mod tests;

/// Maximum size of one calendar resource, before unfolding.
pub const MAX_BYTES: usize = 1 << 20;
const MAX_LINES: usize = 20_000;
const MAX_DEPTH: usize = 8;
const MAX_CHANGED_DAYS: usize = 2_000;
const MAX_LISTED_DAYS: usize = 5_000;
/// RFC 7986, section 5.3.
const MAX_UID_BYTES: usize = 255;

/// One event with its changed days, as one calendar program wrote it.
pub struct Resource {
    uid: String,
    span: Option<Span>,
}

impl std::fmt::Debug for Resource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resource").finish_non_exhaustive()
    }
}

impl Resource {
    /// Accepts one event with one UID (RFC 4791, section 4.1). Diagnostics hold no
    /// calendar contents.
    #[must_use]
    pub fn parse(source: &str) -> Option<Self> {
        let outline = Outline::read(source)?;
        let calendar = read(source)?;
        // Both readers must see the same events, or a limit was checked on another text.
        let mut events = 0;
        for component in &calendar.components {
            if component.component_type != ICalendarComponentType::VEvent {
                continue;
            }
            events += 1;
            let start = component.property(&ICalendarProperty::Dtstart)?;
            let Some(ICalendarValue::PartialDateTime(start)) = start.values.first() else {
                return None;
            };
            start.to_date_time()?;
        }
        (events == outline.events).then(|| Self {
            uid: outline.uid,
            span: catch_unwind(AssertUnwindSafe(|| span::span(&calendar)))
                .ok()
                .flatten(),
        })
    }

    /// The identifier that all parts share, unique within one calendar.
    #[must_use]
    pub fn uid(&self) -> &str {
        &self.uid
    }

    /// Between which times it can happen. `None` when only reading its days would tell.
    #[must_use]
    pub fn span(&self) -> Option<Span> {
        self.span
    }
}

/// The library's view of text that [`Outline::read`] accepted.
fn read(source: &str) -> Option<ICalendar> {
    // The library is young and its input is hostile. Nothing it holds outlives a panic.
    match catch_unwind(AssertUnwindSafe(|| Parser::new(source).entry())) {
        Ok(Entry::ICalendar(mut calendar)) => {
            guard::drop_rules_of_changed_days(&mut calendar);
            Some(calendar)
        }
        _ => None,
    }
}

/// The components and limits of a resource, read without the library.
#[derive(Default)]
struct Outline {
    uid: String,
    events: usize,
    changed_days: usize,
    listed_days: usize,
}

impl Outline {
    fn read(source: &str) -> Option<Self> {
        if source.len() > MAX_BYTES || !printable(source) {
            return None;
        }
        let mut outline = Self::default();
        let mut open: Vec<String> = Vec::new();
        let mut version = false;
        let mut ended = false;
        // Whether the open event has its UID, start and original day.
        let (mut uid, mut start, mut changed) = (false, false, false);
        for (count, line) in lines(source).enumerate() {
            let name = line.name().to_ascii_uppercase();
            let value = line.value()?;
            if count >= MAX_LINES || ended || name.is_empty() {
                return None;
            }
            match (name.as_str(), open.len()) {
                ("BEGIN", depth) => {
                    let part = value.to_ascii_uppercase();
                    let allowed = match part.as_str() {
                        "VCALENDAR" => depth == 0,
                        "VEVENT" => depth == 1,
                        "VTODO" | "VJOURNAL" | "VFREEBUSY" => false,
                        _ => depth > 0,
                    };
                    if !allowed || depth >= MAX_DEPTH {
                        return None;
                    }
                    if part == "VEVENT" {
                        (uid, start, changed) = (false, false, false);
                    }
                    open.push(part);
                }
                ("END", _) => {
                    let part = open.pop()?;
                    if !part.eq_ignore_ascii_case(value) {
                        return None;
                    }
                    if part == "VEVENT" {
                        outline.close_event(uid && start, changed)?;
                    }
                    ended = open.is_empty();
                }
                (_, 0) | ("METHOD", 1) => return None,
                ("VERSION", 1) => {
                    version = true;
                    (value.trim() == "2.0").then_some(())?;
                }
                (_, 2) if open[1] == "VEVENT" => match name.as_str() {
                    "UID" if !uid => {
                        uid = true;
                        outline.take_uid(value)?;
                    }
                    "DTSTART" if !start => start = true,
                    "RECURRENCE-ID" if !changed => changed = true,
                    "UID" | "DTSTART" | "RECURRENCE-ID" => return None,
                    "EXDATE" | "RDATE" => outline.list_days(&line)?,
                    _ => {}
                },
                _ => {}
            }
        }
        (ended && version && outline.events > 0).then_some(outline)
    }

    fn take_uid(&mut self, value: &str) -> Option<()> {
        if self.uid.is_empty() {
            value.clone_into(&mut self.uid);
        }
        (!value.trim().is_empty() && value.len() <= MAX_UID_BYTES && self.uid == value)
            .then_some(())
    }

    fn close_event(&mut self, complete: bool, changed: bool) -> Option<()> {
        self.events += 1;
        self.changed_days += usize::from(changed);
        (complete && self.changed_days <= MAX_CHANGED_DAYS && self.events - self.changed_days <= 1)
            .then_some(())
    }

    fn list_days(&mut self, line: &Line<'_>) -> Option<()> {
        self.listed_days += line.value()?.split(',').count();
        (self.listed_days <= MAX_LISTED_DAYS).then_some(())
    }
}

/// Whether the text has only CRLF line ends and characters that RFC 5545 allows and an
/// XML 1.0 report can carry.
fn printable(source: &str) -> bool {
    source
        .replace("\r\n", "")
        .chars()
        .all(|c| (c >= ' ' && !matches!(c, '\u{7f}' | '\u{fffe}' | '\u{ffff}')) || c == '\t')
}
