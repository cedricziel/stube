//! An event as a person fills it in, and the lines that say the same (RFC 5545).
use crate::{WantedReminder, alarms, zones::Clock};
use calcard_next::common::timezone::Tz;
use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, DateTime, Time, Weekday, date},
    tz::TimeZone,
};
use std::rc::Rc;
use stube_content_lines::{escape, fold};

const MAX_TITLE: usize = 255;
const MAX_LOCATION: usize = 1_000;
const MAX_NOTES: usize = 20_000;
const MAX_INTERVAL: u16 = 999;
const MAX_COUNT: u32 = 9_999;

/// When an event starts or ends, by the clocks where it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Point {
    /// An all-day event. As an end, the day after the last one.
    Day(Date),
    /// What a clock shows, and the name of its time zone. Without a name it is that time
    /// wherever the reader is.
    Time(DateTime, Option<String>),
}

impl Point {
    /// A date as in `2027-03-28`.
    #[must_use]
    pub fn day(text: &str) -> Option<Self> {
        day(text).map(Self::Day)
    }

    /// A time as in `2027-03-28T09:00:00`.
    #[must_use]
    pub fn time(text: &str, zone: Option<&str>) -> Option<Self> {
        let clock = (text.len() == 19).then(|| text.parse::<DateTime>().ok())??;
        Some(Self::Time(clock, zone.map(str::to_owned)))
    }

    /// The date or time, as [`Point::day`] and [`Point::time`] read it.
    #[must_use]
    pub fn text(&self) -> String {
        match self {
            Self::Day(day) => day.to_string(),
            Self::Time(clock, _) => clock.strftime("%Y-%m-%dT%H:%M:%S").to_string(),
        }
    }

    /// The date or time for a person, as in `28 March 2027, 09:00 (Europe/Berlin)`. The zone
    /// is left out when it is no IANA zone, because its name is then only somebody's text.
    #[must_use]
    pub fn words(&self) -> String {
        match self {
            Self::Day(day) => day.strftime("%-d %B %Y").to_string(),
            Self::Time(clock, zone) => {
                let clock = clock.strftime("%-d %B %Y, %H:%M").to_string();
                match zone.as_deref().filter(|zone| known_zone(zone).is_some()) {
                    Some(zone) => format!("{clock} ({zone})"),
                    None => clock,
                }
            }
        }
    }

    pub(crate) fn date(&self) -> Date {
        match self {
            Self::Day(day) => *day,
            Self::Time(clock, _) => clock.date(),
        }
    }
}

/// A date as in `2027-03-28`.
#[must_use]
pub fn day(text: &str) -> Option<Date> {
    (text.len() == 10).then(|| text.parse().ok())?
}

/// How often an event repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frequency {
    /// Every day.
    Daily,
    /// Every week, on one or more days.
    Weekly,
    /// Every month, on the same date.
    Monthly,
    /// Every year, on the same date.
    Yearly,
}

/// When an event stops repeating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It goes on.
    Never,
    /// The last date on which it can happen.
    On(Date),
    /// The number of days in all.
    After(u32),
}

/// A repeat rule that a form can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    /// The unit.
    pub frequency: Frequency,
    /// Every so many of them.
    pub interval: u16,
    /// For a weekly event, the days of the week. None stands for the day it starts on.
    pub weekdays: Vec<Weekday>,
    /// When it stops.
    pub end: End,
}

/// Whether and how an event repeats.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Repeat {
    /// It happens once.
    Never,
    /// By a rule that a form can show.
    By(Rule),
    /// In a way that only the stored text says.
    Custom,
}

/// What a person can say about an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fields {
    /// What it is called.
    pub title: String,
    /// When it starts.
    pub start: Point,
    /// When it ends.
    pub end: Point,
    /// Whether it happens again.
    pub repeat: Repeat,
    /// Where it is.
    pub location: Option<String>,
    /// Anything else.
    pub notes: Option<String>,
}

/// A field that cannot be stored, and what to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fault {
    /// The field, as in `end` or `repeat/until`.
    pub field: &'static str,
    /// What is expected.
    pub detail: &'static str,
}

pub(crate) const fn fault(field: &'static str, detail: &'static str) -> Fault {
    Fault { field, detail }
}

/// One new event as an iCalendar file.
///
/// # Errors
/// Names each field that cannot be stored.
pub fn create(
    uid: &str,
    now: Timestamp,
    fields: &Fields,
    reminders: &[WantedReminder],
) -> Result<String, Vec<Fault>> {
    let mut faults = check_texts(fields);
    let alarms = match alarms::edit(&[], reminders, &fields.start, &fields.start) {
        Ok(edits) => edits.new,
        Err(wrong) => {
            faults.extend(wrong);
            String::new()
        }
    };
    if let Point::Time(_, None) = &fields.start {
        faults.push(UNKNOWN_ZONE);
    }
    let times = check_times(&fields.start, &fields.end, &known_clock);
    faults.extend(times.as_ref().err());
    faults.extend(check_repeat(&fields.repeat, fields.start.date()));
    if fields.repeat == Repeat::Custom {
        faults.push(fault(
            "repeat/frequency",
            "Choose daily, weekly, monthly or yearly.",
        ));
    }
    let Ok((start, _)) = times else {
        return Err(faults);
    };
    let mut names: Vec<&str> = Vec::new();
    for point in [&fields.start, &fields.end] {
        if let Point::Time(_, Some(name)) = point
            && !is_utc(name)
            && !names.contains(&name.as_str())
        {
            names.push(name);
        }
    }
    let zones: Option<String> = names
        .into_iter()
        .map(|name| crate::zone_text::definition(name, &known_zone(name)?, start))
        .collect();
    let Some(zones) = zones else {
        faults.push(UNKNOWN_ZONE);
        return Err(faults);
    };
    if !faults.is_empty() {
        return Err(faults);
    }
    let mut lines = vec![
        format!("UID:{uid}"),
        format!("DTSTAMP:{}", now.strftime("%Y%m%dT%H%M%SZ")),
    ];
    lines.extend(time_lines(&fields.start, &fields.end));
    if let Repeat::By(rule) = &fields.repeat {
        lines.push(rule_line(rule, &fields.start, &known_clock));
    }
    lines.push(text_line("SUMMARY", &fields.title));
    lines.extend(
        fields
            .location
            .as_deref()
            .map(|text| text_line("LOCATION", text)),
    );
    lines.extend(
        fields
            .notes
            .as_deref()
            .map(|text| text_line("DESCRIPTION", text)),
    );
    let lines: String = lines.iter().map(|line| fold(line)).collect();
    Ok(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Stube//Calendar//EN\r\n{zones}BEGIN:VEVENT\r\n{lines}{alarms}END:VEVENT\r\nEND:VCALENDAR\r\n"
    ))
}

pub(crate) const UNKNOWN_ZONE: Fault =
    fault("start", "Name an IANA time zone, as in Europe/Berlin.");

/// The time zone with exactly this IANA name.
pub(crate) fn known_zone(name: &str) -> Option<TimeZone> {
    let zone: Tz = name.parse().ok()?;
    (is_utc(name) || zone.name()? == name).then(|| zone.to_time_zone())
}

fn known_clock(name: &str) -> Option<Rc<Clock>> {
    known_zone(name).map(|zone| Rc::new(Clock::Known(zone)))
}

pub(crate) fn is_utc(name: &str) -> bool {
    name == "UTC" || name == "Etc/UTC"
}

pub(crate) fn check_texts(fields: &Fields) -> Vec<Fault> {
    let mut faults = Vec::new();
    if fields.title.trim().is_empty() || !fits(&fields.title, MAX_TITLE) {
        faults.push(fault("title", "Enter 1 to 255 characters."));
    }
    if fields
        .location
        .as_ref()
        .is_some_and(|text| !fits(text, MAX_LOCATION))
    {
        faults.push(fault("location", "Enter at most 1,000 characters."));
    }
    if fields
        .notes
        .as_ref()
        .is_some_and(|text| !fits(text, MAX_NOTES))
    {
        faults.push(fault("notes", "Enter at most 20,000 characters."));
    }
    faults
}

fn fits(text: &str, max: usize) -> bool {
    text.chars().count() <= max && crate::printable(&text.replace("\r\n", "\n").replace('\n', ""))
}

/// The first and last instant. A time that a clock skips or shows twice counts with the
/// offset before the change (RFC 5545, section 3.3.5).
pub(crate) fn check_times(
    start: &Point,
    end: &Point,
    zone: &dyn Fn(&str) -> Option<Rc<Clock>>,
) -> Result<(Timestamp, Timestamp), Fault> {
    let years = date(1800, 1, 1)..=date(2200, 12, 31);
    if !years.contains(&start.date()) {
        return Err(fault("start", "Choose a date from 1800 to 2200."));
    }
    if !years.contains(&end.date()) {
        return Err(fault("end", "Choose a date from 1800 to 2200."));
    }
    let utc = Rc::new(Clock::Known(TimeZone::UTC));
    let instant = |point: &Point, field| {
        let (clock, zone) = match point {
            Point::Day(day) => (day.to_datetime(Time::midnight()), utc.clone()),
            Point::Time(clock, None) => (*clock, utc.clone()),
            Point::Time(clock, Some(name)) => (
                *clock,
                zone(name).ok_or(Fault {
                    field,
                    ..UNKNOWN_ZONE
                })?,
            ),
        };
        zone.instant(clock)
            .ok_or(fault(field, "Choose another time."))
    };
    let (from, to) = (instant(start, "start")?, instant(end, "end")?);
    match (start, end) {
        (Point::Day(_), Point::Day(_)) if to <= from => Err(fault(
            "end",
            "End on a later day than the start. The end is not part of the event.",
        )),
        (Point::Time(_, a), Point::Time(_, b)) if a.is_some() == b.is_some() => {
            if to < from {
                Err(fault(
                    "end",
                    "End after the start. The clocks may change in between.",
                ))
            } else {
                Ok((from, to))
            }
        }
        (Point::Day(_), Point::Day(_)) => Ok((from, to)),
        _ => Err(fault(
            "end",
            "Give a date for both start and end, or a time for both.",
        )),
    }
}

pub(crate) fn check_repeat(repeat: &Repeat, start: Date) -> Option<Fault> {
    let Repeat::By(rule) = repeat else {
        return None;
    };
    if !(1..=MAX_INTERVAL).contains(&rule.interval) {
        return Some(fault("repeat/interval", "Enter 1 to 999."));
    }
    if !rule.weekdays.is_empty() {
        if rule.frequency != Frequency::Weekly {
            return Some(fault(
                "repeat/weekdays",
                "Only a weekly event has days of the week.",
            ));
        }
        if !rule.weekdays.contains(&start.weekday()) {
            return Some(fault(
                "repeat/weekdays",
                "Include the day on which the event starts.",
            ));
        }
    }
    match rule.end {
        End::On(last) if last < start || last > date(9000, 1, 1) => Some(fault(
            "repeat/until",
            "Choose a date on or after the start.",
        )),
        End::After(count) if !(1..=MAX_COUNT).contains(&count) => {
            Some(fault("repeat/count", "Enter 1 to 9,999."))
        }
        _ => None,
    }
}

/// The lines for start and end. An event of no length has no end.
pub(crate) fn time_lines(start: &Point, end: &Point) -> Vec<String> {
    let mut lines = vec![time_line("DTSTART", start)];
    if start != end {
        lines.push(time_line("DTEND", end));
    }
    lines
}

/// An exact length, for an end that its clock shows twice.
pub(crate) fn length_line(length: SignedDuration) -> String {
    let seconds = length.as_secs();
    let (hours, minutes) = (seconds / 3_600, seconds / 60 % 60);
    format!("DURATION:PT{hours}H{minutes}M{}S", seconds % 60)
}

pub(crate) fn time_line(name: &str, point: &Point) -> String {
    match point {
        Point::Day(day) => format!("{name};VALUE=DATE:{}", day.strftime("%Y%m%d")),
        Point::Time(clock, zone) => {
            let clock = clock.strftime("%Y%m%dT%H%M%S");
            match zone.as_deref() {
                Some(zone) if is_utc(zone) => format!("{name}:{clock}Z"),
                // A name with one of these is only read as a whole in quotes.
                Some(zone) if zone.contains([';', ':', ',']) => {
                    format!("{name};TZID=\"{zone}\":{clock}")
                }
                Some(zone) => format!("{name};TZID={zone}:{clock}"),
                None => format!("{name}:{clock}"),
            }
        }
    }
}

pub(crate) fn text_line(name: &str, text: &str) -> String {
    format!("{name}:{}", escape(text))
}

pub(crate) fn rule_line(
    rule: &Rule,
    start: &Point,
    zone: &dyn Fn(&str) -> Option<Rc<Clock>>,
) -> String {
    let frequency = match rule.frequency {
        Frequency::Daily => "DAILY",
        Frequency::Weekly => "WEEKLY",
        Frequency::Monthly => "MONTHLY",
        Frequency::Yearly => "YEARLY",
    };
    let mut parts = vec![format!("RRULE:FREQ={frequency}")];
    if rule.interval != 1 {
        parts.push(format!("INTERVAL={}", rule.interval));
    }
    match rule.end {
        End::Never => {}
        End::On(last) => parts.push(format!("UNTIL={}", until(last, start, zone))),
        End::After(count) => parts.push(format!("COUNT={count}")),
    }
    let mut days = rule.weekdays.clone();
    days.sort_by_key(|day| day.to_monday_zero_offset());
    days.dedup();
    if !days.is_empty() && days != [start.date().weekday()] {
        let days: Vec<_> = days.into_iter().map(code).collect();
        parts.push(format!("BYDAY={}", days.join(",")));
    }
    parts.join(";")
}

/// The end of a last day, in the form that RFC 5545 asks for beside such a start.
pub(crate) fn until(last: Date, start: &Point, zone: &dyn Fn(&str) -> Option<Rc<Clock>>) -> String {
    let night = last.at(23, 59, 59, 0);
    match start {
        Point::Day(_) => last.strftime("%Y%m%d").to_string(),
        Point::Time(_, None) => night.strftime("%Y%m%dT%H%M%S").to_string(),
        Point::Time(_, Some(name)) => zone(name).and_then(|zone| zone.instant(night)).map_or_else(
            || night.strftime("%Y%m%dT%H%M%SZ").to_string(),
            |at| at.strftime("%Y%m%dT%H%M%SZ").to_string(),
        ),
    }
}

/// The two letters that iCalendar has for a day of the week.
#[must_use]
pub const fn code(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "MO",
        Weekday::Tuesday => "TU",
        Weekday::Wednesday => "WE",
        Weekday::Thursday => "TH",
        Weekday::Friday => "FR",
        Weekday::Saturday => "SA",
        Weekday::Sunday => "SU",
    }
}
