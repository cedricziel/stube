//! A task (`VTODO`, RFC 5545, section 3.6.2) that a phone may have written. Only the lines
//! that say what Stube shows are read and replaced, and alarms move with the date. Every other
//! byte stays. This needs no library, because nothing here works out days.
use crate::{
    MAX_BYTES, MAX_CHANGED_DAYS, MAX_DEPTH, MAX_LINES, MAX_LISTED_DAYS, MAX_UID_BYTES, Refusal,
    alarms::Alarm,
    fields::{End, Fault, Frequency, Point, Repeat, code, fault, known_zone, text_line, time_line},
    printable,
    values::{point, repeat, text},
};
use jiff::{Span, Timestamp, civil::Date, tz::TimeZone};
use std::ops::Range;
use stube_content_lines::{Line, fold, lines};
pub use weeks::{ThisWeek, Week, this_week};

mod weeks;

/// Lines that a task may have once. Two of them would leave open which one counts.
const ONCE: [&str; 9] = [
    "UID",
    "RECURRENCE-ID",
    "SUMMARY",
    "STATUS",
    "COMPLETED",
    "PERCENT-COMPLETE",
    "DTSTART",
    "DUE",
    "DURATION",
];
const SPECIAL_DAYS: [&str; 3] = ["EXDATE", "RDATE", "EXRULE"];
/// A weekly task has none of these. A week that `EXDATE` leaves out can be shown.
const MORE_DAYS: [&str; 2] = ["RDATE", "EXRULE"];

/// Whether a task comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskRepeat {
    /// It is done once.
    Never,
    /// Every week without an end, on the weekday of its date. Single weeks of it may be done
    /// or left out, as [`this_week`] says.
    Weekly,
    /// As `Weekly`, but a single week has another name, date or note, which only the stored
    /// text says.
    Differs,
    /// In a way that only the stored text says.
    Other,
}

impl TaskRepeat {
    /// Whether it has a date every week, also when a single week differs.
    #[must_use]
    pub const fn is_weekly(self) -> bool {
        matches!(self, Self::Weekly | Self::Differs)
    }
}

/// What Stube shows of one task.
#[derive(Clone, PartialEq, Eq)]
pub struct Task {
    /// The identifier, unique within one list.
    pub uid: String,
    /// What it is called. A phone can store a task without a name.
    pub title: Option<String>,
    /// Whether nothing is left to do, because it is done or cancelled.
    pub done: bool,
    /// The date by the clocks of the person who set it.
    pub due: Option<Date>,
    /// Whether it comes back.
    pub repeat: TaskRepeat,
    /// Whether the text says more than the fields above, such as notes, a place or an alarm.
    pub more: bool,
}

impl std::fmt::Debug for Task {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Task").finish_non_exhaustive()
    }
}

/// What to change in a task. `None` keeps it.
#[derive(Debug, Clone, Default)]
pub struct TaskChange {
    /// What it is called.
    pub title: Option<String>,
    /// Whether it is done.
    pub done: Option<bool>,
    /// The date of a weekly task. Its time of the day stays.
    pub due: Option<Date>,
}

impl Task {
    /// Accepts one task with one UID (RFC 4791, section 4.1), and the days of it that were
    /// changed. Diagnostics hold no contents.
    #[must_use]
    pub fn parse(source: &str) -> Option<Self> {
        Some(File::read(source)?.task())
    }
}

/// The task after a change. A change that says what is there already leaves every byte.
///
/// # Errors
/// Says what to correct.
pub fn change_task(source: &str, now: Timestamp, change: &TaskChange) -> Result<String, Refusal> {
    let file = File::read(source).ok_or(Refusal::Unreadable)?;
    let task = file.task();
    let mut edits = Vec::new();
    if let Some(title) = change.title.as_deref().filter(|new| differs(&task, new)) {
        check_title(title)?;
        file.write(&mut edits, "SUMMARY", Some(text_line("SUMMARY", title)));
    }
    if let Some(done) = change.done.filter(|done| *done != task.done) {
        file.write(&mut edits, "STATUS", Some(status(done)));
        let at = done.then(|| completed(now));
        file.write(&mut edits, "COMPLETED", at);
        if file.first("PERCENT-COMPLETE").is_some() {
            let percent = if done { 100 } else { 0 };
            let line = format!("PERCENT-COMPLETE:{percent}");
            file.write(&mut edits, "PERCENT-COMPLETE", Some(line));
        }
    }
    let moved = match (change.due, task.due) {
        (Some(new), Some(old)) if new != old => {
            if !task.repeat.is_weekly() {
                return Err(ONLY_WEEKLY.into());
            }
            file.move_days(&mut edits, old, new)?;
            Some(new.since(old).map_err(|_| FAR)?.get_days())
        }
        (Some(_), None) => return Err(ONLY_WEEKLY.into()),
        _ => None,
    };
    if edits.is_empty() {
        return Ok(source.to_owned());
    }
    if task.repeat.is_weekly() {
        file.tidy(&mut edits, moved);
    }
    file.mark(&mut edits, now, moved.is_some());
    let changed = apply(source, edits);
    (changed.len() <= MAX_BYTES)
        .then_some(changed)
        .ok_or(Refusal::TooLarge)
}

/// One new task as an iCalendar file, with a date when it comes back every week.
///
/// # Errors
/// Names the field that cannot be stored.
pub fn create_task(
    uid: &str,
    now: Timestamp,
    title: &str,
    done: bool,
    weekly: Option<Date>,
) -> Result<String, Fault> {
    check_title(title)?;
    let mut task = vec![
        format!("UID:{uid}"),
        format!("DTSTAMP:{}", utc(now)),
        text_line("SUMMARY", title),
        status(done),
    ];
    task.extend(done.then(|| completed(now)));
    if let Some(day) = weekly {
        // A rule needs a start (RFC 5545, section 3.8.2.4).
        let day = Point::Day(day);
        task.push(time_line("DTSTART", &day));
        task.push(time_line("DUE", &day));
        task.push("RRULE:FREQ=WEEKLY".to_owned());
    }
    let task: String = task.iter().map(|line| fold(line)).collect();
    Ok(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Tasks//EN\r\nBEGIN:VTODO\r\n{task}END:VTODO\r\nEND:VCALENDAR\r\n"
    ))
}

/// The task under another UID and without its links to other tasks, for a list where other
/// people may see it. Everything else stays. `None` for text that is not one task.
#[must_use]
pub fn separate_task(source: &str, uid: &str) -> Option<String> {
    File::read(source)?;
    let mut edits = Vec::new();
    let mut open: Vec<String> = Vec::new();
    for line in lines(source) {
        let value = line.value().unwrap_or_default();
        // Alarms have identifiers and links of their own (RFC 9074).
        let own = matches!(&open[..], [_, part] if part.eq_ignore_ascii_case("VTODO"));
        if is(&line, "BEGIN") {
            open.push(value.to_owned());
        } else if is(&line, "END") {
            open.pop();
        } else if own && is(&line, "UID") {
            edits.push((line.range.clone(), fold(&format!("UID:{uid}"))));
        } else if own && is(&line, "RELATED-TO") {
            edits.push((line.range.clone(), String::new()));
        }
    }
    let separate = apply(source, edits);
    Task::parse(&separate).is_some().then_some(separate)
}

const ONLY_WEEKLY: Fault = fault(
    "due",
    "Only a weekly task has a date that Stube can change.",
);

const FAR: Fault = fault("due", "Choose another date.");

fn check_title(title: &str) -> Result<(), Fault> {
    let one_line = printable(title) && !title.contains('\n');
    let fits = one_line && !title.trim().is_empty() && title.len() <= MAX_BYTES;
    fits.then_some(())
        .ok_or(fault("title", "Enter a name on one line."))
}

fn differs(task: &Task, title: &str) -> bool {
    task.title.as_deref() != Some(title.trim())
}

fn utc(now: Timestamp) -> String {
    now.strftime("%Y%m%dT%H%M%SZ").to_string()
}

fn status(done: bool) -> String {
    let status = if done { "COMPLETED" } else { "NEEDS-ACTION" };
    format!("STATUS:{status}")
}

fn completed(now: Timestamp) -> String {
    format!("COMPLETED:{}", utc(now))
}

type Edits = Vec<(Range<usize>, String)>;

fn apply(source: &str, mut edits: Edits) -> String {
    // Stable, so that new lines at one place keep their order.
    edits.sort_by_key(|(range, _)| range.start);
    let mut result = String::with_capacity(source.len() + 256);
    let mut at = 0;
    for (range, text) in edits {
        result.push_str(&source[at..range.start]);
        result.push_str(&text);
        at = range.end;
    }
    result.push_str(&source[at..]);
    result
}

/// The task itself, without its alarms and changed days.
struct File<'a> {
    lines: Vec<Line<'a>>,
    alarms: Vec<Alarm<'a>>,
    /// Where its own lines end.
    end: usize,
    /// How many alarms and parts that Stube does not know there are.
    parts: usize,
    /// What the text says about single days.
    days: Vec<Open<'a>>,
}

/// The `VTODO` that is being read.
#[derive(Default)]
struct Open<'a> {
    /// All of it, from `BEGIN` to `END`.
    range: Range<usize>,
    lines: Vec<Line<'a>>,
    alarms: Vec<Alarm<'a>>,
    end: Option<usize>,
    parts: usize,
}

impl<'a> File<'a> {
    fn read(source: &'a str) -> Option<Self> {
        if source.len() > MAX_BYTES || !printable(source) {
            return None;
        }
        let mut open: Vec<String> = Vec::new();
        let (mut version, mut ended) = (false, false);
        let mut part = Open::default();
        let mut main: Option<Open<'a>> = None;
        let mut uid: Option<String> = None;
        let (mut days, mut listed_days) = (Vec::new(), 0);
        for (count, line) in lines(source).enumerate() {
            let name = line.name().to_ascii_uppercase();
            let value = line.value()?;
            if count >= MAX_LINES || ended || name.is_empty() {
                return None;
            }
            match (name.as_str(), open.len()) {
                ("BEGIN", depth) => {
                    let kind = value.to_ascii_uppercase();
                    let allowed = match kind.as_str() {
                        "VCALENDAR" => depth == 0,
                        "VTODO" => depth == 1,
                        "VEVENT" | "VJOURNAL" | "VFREEBUSY" => false,
                        _ => depth > 0,
                    };
                    if !allowed || depth >= MAX_DEPTH {
                        return None;
                    }
                    if kind == "VTODO" {
                        part = Open {
                            range: line.range.clone(),
                            ..Open::default()
                        };
                    } else if depth == 2 {
                        part.end.get_or_insert(line.range.start);
                        part.parts += 1;
                        if kind == "VALARM" {
                            part.alarms.push(Alarm {
                                range: line.range.clone(),
                                lines: Vec::new(),
                            });
                        }
                    }
                    open.push(kind);
                }
                ("END", depth) => {
                    if !open.pop()?.eq_ignore_ascii_case(value) {
                        return None;
                    }
                    if depth == 2 && value.eq_ignore_ascii_case("VTODO") {
                        part.end.get_or_insert(line.range.start);
                        part.range.end = line.range.end;
                        let part = std::mem::take(&mut part);
                        let own = part.uid()?;
                        if uid.get_or_insert_with(|| own.clone()) != &own {
                            return None;
                        }
                        if part.lines.iter().any(|line| is(line, "RECURRENCE-ID")) {
                            days.push(part);
                        } else if main.replace(part).is_some() {
                            return None;
                        }
                    }
                    ended = open.is_empty();
                }
                (_, 0) | ("METHOD", 1) => return None,
                ("VERSION", 1) => {
                    version = true;
                    (value.trim() == "2.0").then_some(())?;
                }
                (name, 2) if open[1] == "VTODO" => {
                    if ONCE.contains(&name) && part.lines.iter().any(|old| is(old, name)) {
                        return None;
                    }
                    if name == "EXDATE" || name == "RDATE" {
                        listed_days += value.split(',').count();
                    }
                    part.lines.push(line);
                }
                (_, 3) if open[1] == "VTODO" && open[2] == "VALARM" => {
                    let alarm = part.alarms.last_mut()?;
                    alarm.range.end = line.range.end;
                    alarm.lines.push(line);
                }
                _ => {}
            }
        }
        let main = main?;
        (ended && version && days.len() <= MAX_CHANGED_DAYS && listed_days <= MAX_LISTED_DAYS)
            .then_some(Self {
                lines: main.lines,
                alarms: main.alarms,
                end: main.end?,
                parts: main.parts,
                days,
            })
    }

    fn first(&self, name: &str) -> Option<&Line<'a>> {
        self.lines.iter().find(|line| is(line, name))
    }

    fn value(&self, name: &str) -> Option<String> {
        Some(self.first(name)?.value()?.trim().to_ascii_uppercase())
    }

    fn task(&self) -> Task {
        // The file was read, so it has a UID.
        let uid = self.first("UID").and_then(Line::value).unwrap_or_default();
        Task {
            uid: uid.to_owned(),
            title: self.first("SUMMARY").and_then(text),
            done: is_done(&self.lines),
            due: self.point("DUE").map(|due| due.date()),
            repeat: self.repeat(),
            more: self.parts > 0
                || !self.days.is_empty()
                || self.lines.iter().any(|line| self.is_more(line)),
        }
    }

    /// Whether a line tells a person something that [`Task`] leaves out.
    fn is_more(&self, line: &Line<'_>) -> bool {
        let name = line.name().to_ascii_uppercase();
        let value = line.value().unwrap_or_default().trim();
        let weekly = || self.repeat().is_weekly();
        match name.as_str() {
            // [`separate_task`] takes `RELATED-TO` out.
            "UID" | "DTSTAMP" | "CREATED" | "LAST-MODIFIED" | "SEQUENCE" | "SUMMARY" | "STATUS"
            | "COMPLETED" | "PERCENT-COMPLETE" | "RELATED-TO" => false,
            "PRIORITY" => value != "0",
            "DTSTART" | "DUE" => !(weekly() && matches!(point(line), Some(Point::Day(_)))),
            "RRULE" => !weekly(),
            // Programs number their tasks for themselves.
            name if name.starts_with("X-") => !value.bytes().all(|byte| byte.is_ascii_digit()),
            _ => !value.is_empty(),
        }
    }

    fn point(&self, name: &str) -> Option<Point> {
        self.first(name).and_then(point)
    }

    fn repeat(&self) -> TaskRepeat {
        let mut rules = self.lines.iter().filter(|line| is(line, "RRULE"));
        let Some(rule) = rules.next() else {
            let dates = SPECIAL_DAYS.iter().any(|name| self.first(name).is_some());
            return if dates || !self.days.is_empty() {
                TaskRepeat::Other
            } else {
                TaskRepeat::Never
            };
        };
        let one_rule =
            rules.next().is_none() && MORE_DAYS.iter().all(|name| self.first(name).is_none());
        if !one_rule || !self.is_weekly(rule).unwrap_or(false) {
            return TaskRepeat::Other;
        }
        self.repeat_of_weeks()
    }

    /// Whether the rule says every week on the weekday of the date, for ever.
    fn is_weekly(&self, rule: &Line<'_>) -> Option<bool> {
        let due = self.point("DUE")?;
        let start = match self.first("DTSTART") {
            Some(line) => point(line)?,
            None => due.clone(),
        };
        // The date in UTC can be another one than the person sees.
        let shown = |point: &Point| !matches!(point, Point::Time(_, Some(zone)) if zone == "UTC");
        let Repeat::By(rule) = repeat(rule.value()?, &start, &|_| None) else {
            return Some(false);
        };
        Some(
            shown(&due)
                && shown(&start)
                && rule.frequency == Frequency::Weekly
                && rule.interval == 1
                && rule.end == End::Never
                && rule.weekdays == [start.date().weekday()],
        )
    }

    /// Puts a line in the place of the old one, or removes it. A new one comes last.
    fn write(&self, edits: &mut Edits, name: &str, line: Option<String>) {
        let line = line.map(|line| fold(&line));
        match (self.first(name), line) {
            (Some(old), line) => edits.push((old.range.clone(), line.unwrap_or_default())),
            (None, Some(line)) => edits.push((self.end..self.end, line)),
            (None, None) => {}
        }
    }

    /// Moves alarms that ring at a fixed time, at the same time of the day where the task is.
    /// Those that depend on its date move with it.
    fn move_alarms(&self, edits: &mut Edits, days: Span) -> Result<(), Fault> {
        let zone = match self.point("DUE") {
            Some(Point::Time(_, Some(zone))) => known_zone(&zone),
            _ => None,
        };
        for alarm in &self.alarms {
            let Some(line) = alarm.lines.iter().find(|line| is(line, "TRIGGER")) else {
                continue;
            };
            let (moved, end) = if let Some(at) = alarm.moment() {
                let zone = zone.clone().unwrap_or(TimeZone::UTC);
                let moved = zone.to_datetime(at).checked_add(days);
                let moved = moved.and_then(|clock| zone.to_timestamp(clock));
                (moved.map(|at| TimeZone::UTC.to_datetime(at)), "Z")
            } else if let Some(Point::Time(clock, _)) = point(line) {
                (clock.checked_add(days), "")
            } else {
                continue;
            };
            let moved = moved.map_err(|_| FAR)?.strftime("%Y%m%dT%H%M%S");
            let value = line.value().unwrap_or_default();
            let before = &line.text[..line.text.len() - value.len()];
            edits.push((line.range.clone(), fold(&format!("{before}{moved}{end}"))));
        }
        Ok(())
    }

    /// Moves start and date by as many days, and the weekday of the rule with them.
    fn move_days(&self, edits: &mut Edits, old: Date, new: Date) -> Result<(), Fault> {
        let days = new.since(old).map_err(|_| FAR)?;
        self.move_alarms(edits, days)?;
        let mut first = new;
        for name in ["DUE", "DTSTART"] {
            let (Some(line), Some(point)) = (self.first(name), self.point(name)) else {
                continue;
            };
            first = point.date().checked_add(days).map_err(|_| FAR)?;
            let value = line.value().unwrap_or_default();
            let before = &line.text[..line.text.len() - value.len()];
            // Both forms of a value begin with eight digits for the date.
            let time = value.trim().get(8..).unwrap_or_default();
            let line = format!("{before}{}{time}", first.strftime("%Y%m%d"));
            self.write(edits, name, Some(line));
        }
        if self
            .value("RRULE")
            .is_some_and(|rule| rule.contains("BYDAY"))
        {
            let line = format!("RRULE:FREQ=WEEKLY;BYDAY={}", code(first.weekday()));
            self.write(edits, "RRULE", Some(line));
        }
        Ok(())
    }

    /// Tells other programs that this is a newer version (RFC 5545, section 3.8.7).
    fn mark(&self, edits: &mut Edits, now: Timestamp, moved: bool) {
        let now = utc(now);
        self.write(edits, "DTSTAMP", Some(format!("DTSTAMP:{now}")));
        if self.first("LAST-MODIFIED").is_some() {
            self.write(edits, "LAST-MODIFIED", Some(format!("LAST-MODIFIED:{now}")));
        }
        if moved {
            let version = self
                .value("SEQUENCE")
                .and_then(|value| value.parse::<u32>().ok())
                .unwrap_or(0);
            let next = format!("SEQUENCE:{}", version.saturating_add(1));
            self.write(edits, "SEQUENCE", Some(next));
        }
    }
}

impl Open<'_> {
    fn uid(&self) -> Option<String> {
        let uid = self.lines.iter().find(|line| is(line, "UID"))?.value()?;
        (!uid.trim().is_empty() && uid.len() <= MAX_UID_BYTES).then(|| uid.to_owned())
    }
}

/// Whether the lines of a task, or of one day of it, say that nothing is left to do.
fn is_done(lines: &[Line<'_>]) -> bool {
    let value = |name: &str| {
        let line = lines.iter().find(|line| is(line, name))?;
        Some(line.value()?.trim().to_ascii_uppercase())
    };
    match value("STATUS").as_deref() {
        Some(status) => matches!(status, "COMPLETED" | "CANCELLED"),
        None => value("COMPLETED").is_some() || value("PERCENT-COMPLETE").as_deref() == Some("100"),
    }
}

fn is(line: &Line<'_>, name: &str) -> bool {
    line.name().eq_ignore_ascii_case(name)
}
