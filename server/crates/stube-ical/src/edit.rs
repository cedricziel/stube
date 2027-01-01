//! Changes an event that another program may have written. Only the lines that say what
//! was changed are replaced; every other byte stays, whether we know the line or not.
use crate::{
    Budget, MAX_BYTES, Moment, Occurrence, Reminder, WantedReminder, Window,
    alarms::{self, Alarm},
    fields::{
        End, Fault, Fields, Point, Repeat, Rule, UNKNOWN_ZONE, check_repeat, check_texts,
        check_times, fault, is_utc, known_zone, length_line, rule_line, text_line, time_line,
        time_lines, until,
    },
    guard::Steps,
    occurrences,
    values::{self, at, point},
    zones::Clock,
};
use calcard_next::icalendar::ICalendar;
use jiff::{SignedDuration, Timestamp};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    time::Duration,
};
use stube_content_lines::{Line, fold, lines};

mod following;
pub use following::{Following, change_following, delete_following, details_following};

const TIME: Duration = Duration::from_secs(2);
const TIMES: [&str; 3] = ["DTSTART", "DTEND", "DURATION"];
const RULES: [&str; 2] = ["RRULE", "EXRULE"];
const LISTS: [&str; 2] = ["EXDATE", "RDATE"];

/// What to change. `None` keeps a field, and the inner `None` empties it.
#[derive(Debug, Clone, Default)]
pub struct Change {
    /// What it is called.
    pub title: Option<String>,
    /// When it starts.
    pub start: Option<Point>,
    /// When it ends.
    pub end: Option<Point>,
    /// Whether it happens again.
    pub repeat: Option<Repeat>,
    /// Where it is.
    pub location: Option<Option<String>>,
    /// Anything else.
    pub notes: Option<Option<String>>,
    /// All reminders that it shall have. Alarms that never ring stay.
    pub reminders: Option<Vec<WantedReminder>>,
    /// Whether days that were changed, left out or added one by one may be lost.
    pub discard_changed_days: bool,
}

/// Why an event stays as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// These fields cannot be stored.
    Fields(Vec<Fault>),
    /// The event has no such day.
    NoSuchDay,
    /// So many changed, left-out and added days would be lost.
    ChangedDays(usize),
    /// The event would be larger than [`MAX_BYTES`].
    TooLarge,
    /// The event says something that the fields cannot.
    Unreadable,
}

impl From<Fault> for Refusal {
    fn from(fault: Fault) -> Self {
        Self::Fields(vec![fault])
    }
}

const ONE_DAY: &str = "recurrence_id";
const TOO_OFTEN: Fault = fault(
    ONE_DAY,
    "This event repeats too often to change one of its days.",
);
const LATER_DAYS: Fault = fault(
    ONE_DAY,
    "Another program changed this day together with all later ones. Change or delete it in that program.",
);
const NO_ZONE: Fault = fault(
    ONE_DAY,
    "The time zone of this event is not known, so its days cannot be told apart. Change the whole event.",
);
const ONE_DAY_REPEAT: Fault = fault(
    "repeat",
    "One day has no repeat of its own. Change the whole event.",
);
const NO_DAY_LEFT: &str =
    "Every day until then is left out. Choose a later end, or delete the whole event.";
const NEW_REPEAT: Fault = fault(
    "repeat",
    "This event repeats by a rule that belongs to its present start. Choose a new repeat with the new start.",
);

/// An event for a form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Details {
    /// What a person can change. For one day of a series, the repeat is `Never`.
    pub fields: Fields,
    /// When calendar programs ring for it.
    pub reminders: Vec<Reminder>,
}

/// The fields of an event, or of one day that [`occurrences`] named.
///
/// # Errors
/// [`Refusal::NoSuchDay`], or another reason why the fields cannot say it.
pub fn details(source: &str, day: Option<&str>) -> Result<Details, Refusal> {
    guarded(|| {
        let file = File::read(source)?;
        let (part, fields) = match day {
            None => file.series()?,
            Some(day) => {
                let day = file.day(day)?;
                (day.part, file.day_fields(&day))
            }
        };
        let reminders = alarms::reminders(&file.parts[part].alarms);
        Ok(Details { fields, reminders })
    })
}

/// A reminder that rings and that the stored event does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewReminder {
    /// The start of the series or the day that it belongs to, when it can be read.
    pub start: Option<Point>,
    /// How many minutes before that. `None` when only the text says when it rings.
    pub minutes_before_start: Option<i32>,
}

/// The reminders in `source` that the same part of `stored`, the series or one changed day,
/// does not have byte for byte. Without `stored`, all of them.
///
/// # Errors
/// [`Refusal::Unreadable`] when either text cannot be told apart into its parts.
pub fn new_reminders(source: &str, stored: Option<&str>) -> Result<Vec<NewReminder>, Refusal> {
    guarded(|| {
        let day = |file: &File<'_>, part: &Part<'_>| {
            let line = part.first("RECURRENCE-ID")?;
            Some(file.source[line.range.clone()].to_owned())
        };
        let present: Vec<_> = match stored {
            None => Vec::new(),
            Some(stored) => {
                let file = File::read(stored)?;
                let alarms = file.parts.iter().flat_map(|part| {
                    let day = day(&file, part);
                    let text = |alarm: &Alarm<'_>| stored[alarm.range.clone()].to_owned();
                    part.alarms
                        .iter()
                        .map(move |alarm| (day.clone(), text(alarm)))
                });
                alarms.collect()
            }
        };
        let file = File::read(source)?;
        let mut found = Vec::new();
        for part in &file.parts {
            let day = day(&file, part);
            let start = part.first("DTSTART").and_then(point);
            for alarm in part.alarms.iter().filter(|alarm| alarm.rings()) {
                let text = &source[alarm.range.clone()];
                if !present.iter().any(|(of, old)| *of == day && old == text) {
                    found.push(NewReminder {
                        start: start.clone(),
                        minutes_before_start: alarm.minutes(),
                    });
                }
            }
        }
        Ok(found)
    })
}

/// The event after a change to all of it, or to one day that [`occurrences`] named.
///
/// # Errors
/// Says what to correct.
pub fn change(
    source: &str,
    day: Option<&str>,
    now: Timestamp,
    change: &Change,
) -> Result<String, Refusal> {
    guarded(|| {
        let file = File::read(source)?;
        let changed = match day {
            None => file.change_series(change, now)?,
            Some(day) => file.change_day(&file.day(day)?, change, now)?,
        };
        (changed.len() <= MAX_BYTES)
            .then_some(changed)
            .ok_or(Refusal::TooLarge)
    })
}

/// The event without one of its days, or `None` when it has no other.
///
/// # Errors
/// Says why the day cannot be left out.
pub fn delete_day(source: &str, day: &str, now: Timestamp) -> Result<Option<String>, Refusal> {
    guarded(|| {
        let file = File::read(source)?;
        let left = file.without(&file.day(day)?, now)?;
        Ok(left.filter(|left| has_days(left)))
    })
}

fn guarded<T>(work: impl FnOnce() -> Result<T, Refusal>) -> Result<T, Refusal> {
    // Hostile text can reach the library here too.
    catch_unwind(AssertUnwindSafe(work)).unwrap_or(Err(Refusal::Unreadable))
}

/// The new rule of a series, when it differs from the old one only in when it stops.
fn another_end(old: &Fields, new: &Fields) -> Option<Rule> {
    let (Repeat::By(was), Repeat::By(rule)) = (&old.repeat, &new.repeat) else {
        return None;
    };
    let same = Rule {
        end: was.end,
        ..rule.clone()
    } == *was;
    (same && was.end != rule.end && old.start == new.start).then(|| rule.clone())
}

fn budget() -> Budget {
    Budget::new(TIME, 0)
}

/// The title and start of the first day of an event, also when [`details`] cannot read its
/// fields. `None` when that cannot be worked out.
#[must_use]
pub fn first_day(source: &str) -> Option<(String, Point)> {
    let day = guarded(|| Ok(days_until(source, |first| first.checked_add(ENOUGH).ok())))
        .ok()??
        .into_iter()
        .next()?;
    let start = match day.start {
        Moment::Day(date) => Point::Day(date),
        Moment::Time(at) => {
            let clock = at.to_zoned_datetime(jiff::tz::TimeZone::UTC).datetime();
            Point::Time(clock, Some("UTC".to_owned()))
        }
    };
    Some((day.title, start))
}

/// Whether an event still happens. One that cannot be worked out is kept.
fn has_days(source: &str) -> bool {
    all_days(source).is_none_or(|days| !days.is_empty())
}

/// How far to look for the first day of an event that goes on for ever. Its span begins at
/// most days before, unless somebody moved a day by years.
const ENOUGH: SignedDuration = SignedDuration::from_hours(2 * 366 * 24);

fn all_days(source: &str) -> Option<Vec<Occurrence>> {
    days_until(source, |_| None)
}

/// All days of an event. `endless` tells from its first second when to stop if nothing tells
/// its last.
fn days_until(
    source: &str,
    endless: impl Fn(Timestamp) -> Option<Timestamp>,
) -> Option<Vec<Occurrence>> {
    let window = || {
        let span = crate::span::followed(&crate::read(source)?)?;
        let first = Timestamp::from_second(span.first).ok()?;
        let last = match span.last {
            Some(last) => Timestamp::from_second(last).ok()?,
            None => endless(first)?,
        };
        Window::around(first, last)
    };
    occurrences(source, &window()?, &budget())
}

/// The lines of one `VEVENT`.
struct Part<'a> {
    range: Range<usize>,
    /// Its own lines, without those of its alarms.
    lines: Vec<Line<'a>>,
    /// Where its own lines end.
    own_end: usize,
    alarms: Vec<Alarm<'a>>,
}

impl<'a> Part<'a> {
    fn named(&self, name: &str) -> impl Iterator<Item = &Line<'a>> {
        self.lines
            .iter()
            .filter(move |line| line.name().eq_ignore_ascii_case(name))
    }

    fn first(&self, name: &str) -> Option<&Line<'a>> {
        self.named(name).next()
    }

    fn all_later_days(&self) -> bool {
        self.first("RECURRENCE-ID").is_some_and(|line| {
            line.params().any(|(name, value)| {
                name.eq_ignore_ascii_case("RANGE") && value.eq_ignore_ascii_case("THISANDFUTURE")
            })
        })
    }

    fn count(&self, name: &str) -> usize {
        self.named(name)
            .filter_map(|line| Some(line.value()?.split(',').count()))
            .sum()
    }
}

/// One day of an event.
struct Day {
    /// The part that says what happens on it.
    part: usize,
    /// Older parts about the same day, which no program shows.
    hidden: Vec<usize>,
    /// Whether that part is about this day alone.
    own: bool,
    /// When the series has it.
    original: Point,
    /// When it happens.
    start: Point,
    end: Point,
    /// The line that says how long it lasts, when its end does not say it for every clock.
    length: Option<String>,
}

struct File<'a> {
    source: &'a str,
    calendar: ICalendar,
    parts: Vec<Part<'a>>,
    /// The part that all others belong to. Without one, only single days are known.
    main: Option<usize>,
    /// Each defined time zone and where.
    zones: Vec<(String, Range<usize>)>,
    /// Reading a definition is work, and thousands of days can name the same one.
    clocks: RefCell<HashMap<String, Option<Rc<Clock>>>>,
    /// What reading definitions may still cost, for all of them together.
    work: RefCell<Steps>,
    budget: Budget,
}

impl<'a> File<'a> {
    fn read(source: &'a str) -> Result<Self, Refusal> {
        let calendar = crate::read(source).ok_or(Refusal::Unreadable)?;
        let mut parts: Vec<Part<'a>> = Vec::new();
        let mut zones = Vec::new();
        let mut open: Vec<(String, usize)> = Vec::new();
        for line in lines(source) {
            let value = line.value().unwrap_or_default().trim();
            if line.name().eq_ignore_ascii_case("BEGIN") {
                let name = value.to_ascii_uppercase();
                if let (Some(part), 2) = (parts.last_mut(), open.len())
                    && open[1].0 == "VEVENT"
                {
                    part.own_end = part.own_end.min(line.range.start);
                    if name == "VALARM" {
                        part.alarms.push(Alarm {
                            range: line.range.clone(),
                            lines: Vec::new(),
                        });
                    }
                } else if name == "VEVENT" {
                    parts.push(Part {
                        range: line.range.clone(),
                        lines: Vec::new(),
                        own_end: usize::MAX,
                        alarms: Vec::new(),
                    });
                } else if name == "VTIMEZONE" {
                    zones.push((String::new(), line.range.clone()));
                }
                open.push((name, line.range.start));
                continue;
            }
            if line.name().eq_ignore_ascii_case("END") {
                let closed = open.pop();
                match (closed.as_ref().map(|(name, _)| name.as_str()), open.len()) {
                    (Some("VEVENT"), 1) => {
                        if let Some(part) = parts.last_mut() {
                            part.own_end = part.own_end.min(line.range.start);
                            part.range.end = line.range.end;
                        }
                    }
                    (Some("VALARM"), 2) => {
                        let last = parts.last_mut().and_then(|part| part.alarms.last_mut());
                        if let Some(alarm) = last {
                            alarm.range.end = line.range.end;
                        }
                    }
                    (Some("VTIMEZONE"), 1) => {
                        if let Some((_, range)) = zones.last_mut() {
                            range.end = line.range.end;
                        }
                    }
                    _ => {}
                }
                continue;
            }
            match (open.last().map(|(name, _)| name.as_str()), open.len()) {
                (Some("VEVENT"), 2) => {
                    if let Some(part) = parts.last_mut() {
                        part.lines.push(line);
                    }
                }
                (Some("VALARM"), 3) if open[1].0 == "VEVENT" => {
                    let last = parts.last_mut().and_then(|part| part.alarms.last_mut());
                    if let Some(alarm) = last {
                        alarm.lines.push(line);
                    }
                }
                (Some("VTIMEZONE"), 2) if line.name().eq_ignore_ascii_case("TZID") => {
                    if let Some((name, _)) = zones.last_mut() {
                        value.clone_into(name);
                    }
                }
                _ => {}
            }
        }
        let main = parts
            .iter()
            .position(|part| part.first("RECURRENCE-ID").is_none());
        Ok(Self {
            source,
            calendar,
            parts,
            main,
            zones,
            clocks: RefCell::default(),
            work: RefCell::new(Steps::for_a_change()),
            budget: budget(),
        })
    }

    /// The clocks behind a name: the file's own, the ones it means by a name of another
    /// program, or those of an IANA zone that it does not use yet.
    fn clock(&self, name: &str) -> Option<Rc<Clock>> {
        if let Some(clock) = self.clocks.borrow().get(name) {
            return clock.clone();
        }
        let clock = self.read_clock(name).map(Rc::new);
        self.clocks
            .borrow_mut()
            .insert(name.to_owned(), clock.clone());
        clock
    }

    fn read_clock(&self, name: &str) -> Option<Clock> {
        if is_utc(name) {
            return known_zone(name).map(Clock::Known);
        }
        if self.is_defined(name) {
            return Clock::defined(
                &self.calendar,
                name,
                &mut self.work.borrow_mut(),
                &self.budget,
            );
        }
        let used = self
            .parts
            .iter()
            .flat_map(|part| &part.lines)
            .flat_map(Line::params)
            .any(|(param, value)| param.eq_ignore_ascii_case("TZID") && value == name);
        if used {
            Clock::named(name)
        } else {
            known_zone(name).map(Clock::Known)
        }
    }

    fn is_defined(&self, name: &str) -> bool {
        self.zones.iter().any(|(known, _)| known == name)
    }

    fn instant(&self, point: &Point, time: jiff::civil::Time) -> Option<Timestamp> {
        let clock = at(point, time);
        match point {
            Point::Time(_, Some(name)) => self.clock(name)?.instant(clock),
            _ => jiff::tz::Offset::UTC.to_timestamp(clock).ok(),
        }
    }

    /// The same kind of time as `like` at an instant, with the clock of `like` if that
    /// is the same instant: a clock that is set can show it in two ways.
    fn point_at(&self, instant: Timestamp, like: &Point) -> Option<Point> {
        Some(match like {
            Point::Day(_) => Point::Day(jiff::tz::Offset::UTC.to_datetime(instant).date()),
            Point::Time(_, None) => Point::Time(jiff::tz::Offset::UTC.to_datetime(instant), None),
            Point::Time(time, Some(name)) => {
                let clock = self.clock(name)?;
                let shown = clock.local(instant);
                let usual = shown.date().to_datetime(time.time());
                let same = clock.instant(usual) == Some(instant);
                Point::Time(if same { usual } else { shown }, Some(name.clone()))
            }
        })
    }

    /// The same, or in UTC when the clock shows this time twice and means the other one.
    fn exact_at(&self, instant: Timestamp, like: &Point) -> Option<Point> {
        let shown = self.point_at(instant, like)?;
        Some(match &shown {
            Point::Time(clock, Some(_)) if self.instant(&shown, clock.time()) != Some(instant) => {
                Point::Time(
                    jiff::tz::Offset::UTC.to_datetime(instant),
                    Some("UTC".into()),
                )
            }
            _ => shown,
        })
    }

    fn moment(&self, moment: Moment, like: &Point) -> Option<Point> {
        match moment {
            Moment::Day(day) => Some(Point::Day(day)),
            Moment::Time(at) => self.point_at(at, like),
        }
    }

    /// When a part starts and ends.
    fn times(&self, part: &Part<'_>) -> Option<(Point, Point)> {
        let start = point(part.first("DTSTART")?)?;
        if let Some(line) = part.first("DTEND") {
            return Some((start, point(line)?));
        }
        let (days, rest) = match (part.first("DURATION"), &start) {
            (Some(line), _) => values::length(line.value()?)?,
            (None, Point::Day(_)) => (1, SignedDuration::ZERO),
            (None, Point::Time(..)) => (0, SignedDuration::ZERO),
        };
        let days = jiff::Span::new().try_days(days).ok()?;
        let end = match &start {
            Point::Day(day) => Point::Day(day.checked_add(days).ok()?),
            Point::Time(clock, zone) => {
                let later = Point::Time(clock.checked_add(days).ok()?, zone.clone());
                if rest == SignedDuration::ZERO {
                    later
                } else {
                    let instant = self.instant(&later, clock.time())?;
                    self.point_at(instant.checked_add(rest).ok()?, &later)?
                }
            }
        };
        Some((start, end))
    }

    /// The text of a part, or that of the series when the part does not name it.
    fn text(&self, part: usize, name: &str) -> Option<String> {
        self.parts[part]
            .first(name)
            .or_else(|| self.parts[self.main?].first(name))
            .and_then(values::text)
    }

    fn fields(&self, part: usize, (start, end): (Point, Point), repeat: Repeat) -> Fields {
        Fields {
            title: self.text(part, "SUMMARY").unwrap_or_default(),
            start,
            end,
            repeat,
            location: self.text(part, "LOCATION"),
            notes: self.text(part, "DESCRIPTION"),
        }
    }

    fn series(&self) -> Result<(usize, Fields), Refusal> {
        let index = self.main.ok_or(Refusal::Unreadable)?;
        let part = &self.parts[index];
        let times = self.times(part).ok_or(Refusal::Unreadable)?;
        let rules: Vec<_> = RULES.iter().flat_map(|name| part.named(name)).collect();
        let repeat = match rules.as_slice() {
            _ if part.first("RDATE").is_some() => Repeat::Custom,
            [] => Repeat::Never,
            [rule] if rule.name().eq_ignore_ascii_case("RRULE") => values::repeat(
                rule.value().unwrap_or_default(),
                &times.0,
                &|at| match &times.0 {
                    Point::Time(_, Some(name)) => Some(self.clock(name)?.local(at)),
                    _ => None,
                },
            ),
            _ => Repeat::Custom,
        };
        Ok((index, self.fields(index, times, repeat)))
    }

    /// The name that [`occurrences`] gives to the day of a changed part.
    fn name(&self, part: &Part<'_>) -> Option<(String, Point)> {
        let day = point(part.first("RECURRENCE-ID")?)?;
        self.name_of(day, self.main.map_or(part, |main| &self.parts[main]))
    }

    /// The same for a day that an event names in any way that programs have for it.
    fn name_of(&self, day: Point, series: &Part<'_>) -> Option<(String, Point)> {
        let start = point(series.first("DTSTART")?)?;
        let name = match &start {
            Point::Day(_) => day.date().to_string(),
            Point::Time(first, None) => at(&day, first.time()).to_string(),
            Point::Time(first, Some(zone)) => {
                let day = match day {
                    Point::Day(day) => {
                        Point::Time(day.to_datetime(first.time()), Some(zone.clone()))
                    }
                    // Without a zone it is a time by the clocks of the series.
                    Point::Time(clock, None) => Point::Time(clock, Some(zone.clone())),
                    day @ Point::Time(..) => day,
                };
                let instant = self.instant(&day, first.time())?;
                return Some((instant.to_string(), self.exact_at(instant, &start)?));
            }
        };
        Some((name, day))
    }

    fn day(&self, name: &str) -> Result<Day, Refusal> {
        let mut parts: Vec<(usize, String, Point)> = Vec::new();
        for (index, part) in self.parts.iter().enumerate() {
            if let Some((name, original)) = self.name(part) {
                parts.push((index, name, original));
            }
        }
        // When there is more than one, the last is shown.
        let mut same = parts.iter().filter(|(_, known, _)| known == name);
        if let Some((index, _, original)) = same.next_back() {
            let part = &self.parts[*index];
            if part.all_later_days() {
                return Err(LATER_DAYS.into());
            }
            let (start, end) = self.times(part).ok_or(Refusal::Unreadable)?;
            return Ok(Day {
                part: *index,
                hidden: same.map(|(index, ..)| *index).collect(),
                own: true,
                original: original.clone(),
                start,
                end,
                length: None,
            });
        }
        let main = self.main.ok_or(Refusal::NoSuchDay)?;
        let found = self.find(name)?;
        let first = point(
            self.parts[main]
                .first("DTSTART")
                .ok_or(Refusal::Unreadable)?,
        )
        .ok_or(Refusal::Unreadable)?;
        if let Point::Time(_, Some(zone)) = &first
            && self.clock(zone).is_none()
        {
            return Err(NO_ZONE.into());
        }
        let instant = |name: &str| name.parse::<Timestamp>().ok();
        let original = match &first {
            Point::Day(_) => crate::day(name).map(Point::Day),
            Point::Time(_, None) => name.parse().ok().map(|clock| Point::Time(clock, None)),
            Point::Time(..) => instant(name).and_then(|at| self.exact_at(at, &first)),
        }
        .ok_or(Refusal::NoSuchDay)?;
        // The last part before this day that speaks for all later ones, or the series.
        let shown: HashMap<_, _> = parts
            .iter()
            .map(|(index, from, _)| (from.as_str(), *index))
            .collect();
        let part = shown
            .into_iter()
            .filter(|(from, index)| *from < name && self.parts[*index].all_later_days())
            .max()
            .map_or(main, |(_, index)| index);
        if found.changed && part == main {
            return Err(Refusal::NoSuchDay);
        }
        let (start, end) = self.times(&self.parts[part]).ok_or(Refusal::Unreadable)?;
        let start = match found.start {
            Moment::Day(day) => Some(Point::Day(day)),
            Moment::Time(at) => self.exact_at(at, &start),
        };
        let end = self.moment(found.end, &end).ok_or(Refusal::Unreadable)?;
        let length = match (found.start, found.end, &end) {
            (Moment::Time(from), Moment::Time(to), Point::Time(clock, zone))
                if from < to
                    && (zone.is_none() || self.instant(&end, clock.time()) != Some(to)) =>
            {
                Some(length_line(from.duration_until(to)))
            }
            _ => None,
        };
        // As written, a length is also right for a day that has other clocks.
        let written = self.parts[part]
            .first("DURATION")
            .filter(|_| part == main)
            .map(|line| line.text.to_string());
        let length = written.or(length);
        Ok(Day {
            part,
            hidden: Vec::new(),
            own: false,
            original,
            start: start.ok_or(Refusal::Unreadable)?,
            end,
            length,
        })
    }

    fn find(&self, name: &str) -> Result<Occurrence, Refusal> {
        let date = name.get(..10).and_then(crate::day);
        let around = date.and_then(|date| {
            let at = jiff::tz::Offset::UTC
                .to_timestamp(date.at(0, 0, 0, 0))
                .ok()?;
            let room = SignedDuration::from_hours(24 * 366);
            let near = SignedDuration::from_hours(72);
            // A part that speaks for all later days can move them far.
            let room = if self.parts.iter().any(Part::all_later_days) {
                room
            } else {
                near
            };
            Window::around(at.checked_sub(room).ok()?, at.checked_add(room).ok()?)
        });
        let days = occurrences(self.source, &around.ok_or(Refusal::NoSuchDay)?, &budget())
            .ok_or(Refusal::Unreadable)?;
        if days.iter().any(|day| day.too_often) {
            return Err(TOO_OFTEN.into());
        }
        days.into_iter()
            .find(|day| day.recurrence_id.as_deref() == Some(name))
            .ok_or(Refusal::NoSuchDay)
    }

    fn day_fields(&self, day: &Day) -> Fields {
        let times = (day.start.clone(), day.end.clone());
        self.fields(day.part, times, Repeat::Never)
    }

    fn change_series(&self, change: &Change, now: Timestamp) -> Result<String, Refusal> {
        let (index, old) = self.series()?;
        let part = &self.parts[index];
        let mut new = change.apply(&old);
        let moved = new.start != old.start;
        let repeats_anew = new.repeat != old.repeat;
        let has_rule = RULES.iter().any(|name| part.first(name).is_some());
        let mut rules = Vec::new();
        let another_date = std::mem::discriminant(&new.start) != std::mem::discriminant(&old.start)
            || new.start.date() != old.start.date();
        if !repeats_anew && moved {
            match &mut new.repeat {
                // A weekly event on one weekday follows its start.
                Repeat::By(rule) if rule.weekdays == [old.start.date().weekday()] => {
                    rule.weekdays = vec![new.start.date().weekday()];
                }
                Repeat::Custom if another_date && has_rule => return Err(NEW_REPEAT.into()),
                Repeat::Custom => {
                    rules = self
                        .rules_at(part, &old.start, &new.start)
                        .ok_or(NEW_REPEAT)?;
                }
                _ => {}
            }
        }
        if repeats_anew && new.repeat == Repeat::Custom {
            return Err(fault(
                "repeat/frequency",
                "Choose daily, weekly, monthly or yearly.",
            )
            .into());
        }
        let mut edits = Edits::default();
        let mut faults = self.edit_texts(&mut edits, part, (&old, &new), false);
        if moved || repeats_anew {
            faults.extend(check_repeat(&new.repeat, new.start.date()));
        }
        if moved || new.end != old.end {
            faults.extend(
                self.check(&new)
                    .and_then(|()| self.edit_times(&mut edits, part, &new, None))
                    .err(),
            );
        }
        let alarms = edit_alarms(&mut edits, part, change, (&old.start, &new.start));
        let alarms = alarms.unwrap_or_else(|wrong| {
            faults.extend(wrong);
            String::new()
        });
        if !faults.is_empty() {
            return Err(Refusal::Fields(faults));
        }
        let another_end = another_end(&old, &new);
        if moved || repeats_anew {
            let days = another_end
                .as_ref()
                .and_then(|rule| self.days_after(index, rule));
            let (gone, lost) = days.unwrap_or_else(|| {
                let left_out = LISTS.iter().map(|name| part.count(name)).sum::<usize>();
                for name in LISTS {
                    edits.remove(part, name);
                }
                let others: Vec<_> = (0..self.parts.len()).filter(|at| *at != index).collect();
                let lost = left_out + others.len();
                (others, lost)
            });
            if lost > 0 && !change.discard_changed_days {
                return Err(Refusal::ChangedDays(lost));
            }
            for part in gone {
                edits.replace(self.parts[part].range.clone(), String::new());
            }
            if repeats_anew || matches!(new.repeat, Repeat::By(_)) {
                let line = match &new.repeat {
                    Repeat::By(rule) => {
                        vec![rule_line(rule, &new.start, &|name| self.clock(name))]
                    }
                    _ => Vec::new(),
                };
                edits.write(part, &RULES, &line);
            }
            for (range, line) in rules {
                edits.replace(range, line);
            }
        }
        if edits.is_empty() && alarms.is_empty() {
            return Ok(self.source.to_owned());
        }
        let moved = moved || repeats_anew || new.end != old.end;
        edits.mark(part, now, moved);
        edits.add_alarms(part, alarms);
        let changed = edits.apply(self.source, 0..self.source.len());
        match another_end {
            Some(rule) if !has_days(&changed) => Err(match rule.end {
                End::After(_) => fault("repeat/count", NO_DAY_LEFT),
                _ => fault("repeat/until", NO_DAY_LEFT),
            }
            .into()),
            _ => Ok(changed),
        }
    }

    /// The parts about days that a series has only after the end of this rule, by the date
    /// that each had there, and how many days those are. A left-out day after the end stays
    /// left out. `None` when they cannot be told apart.
    fn days_after(&self, series: usize, rule: &Rule) -> Option<(Vec<usize>, usize)> {
        let mut days = Vec::new();
        for (index, part) in self.parts.iter().enumerate() {
            if index != series {
                let (name, original) = self.name(part)?;
                days.push((index, name, original));
            }
        }
        match rule.end {
            End::Never => days.clear(),
            End::On(date) => days.retain(|(_, _, original)| original.date() > date),
            End::After(count) => {
                let latest = days.iter().max_by_key(|(_, name, _)| name).cloned();
                if let Some((.., latest)) = latest {
                    let all = self.days_until(series, rule, &latest)?;
                    let last = usize::try_from(count).ok()?.checked_sub(1)?;
                    // With fewer days until the latest of these, all of them stay.
                    days.retain(|(_, name, _)| all.get(last).is_some_and(|last| name > last));
                }
            }
        }
        let names: HashSet<_> = days.iter().map(|(_, name, _)| name).collect();
        let count = names.len();
        Some((days.into_iter().map(|(index, ..)| index).collect(), count))
    }

    /// The names of all days that a series would have up to `latest` without an end, in order.
    /// Left-out days are among them, because they count in the rule.
    fn days_until(&self, series: usize, rule: &Rule, latest: &Point) -> Option<Vec<String>> {
        let part = &self.parts[series];
        let start = point(part.first("DTSTART")?)?;
        let mut edits = Edits::default();
        for (other, part) in self.parts.iter().enumerate() {
            if other != series {
                edits.replace(part.range.clone(), String::new());
            }
        }
        edits.remove(part, "EXDATE");
        let endless = Rule {
            end: End::Never,
            ..rule.clone()
        };
        let line = rule_line(&endless, &start, &|name| self.clock(name));
        edits.write(part, &RULES, &[line]);
        let source = edits.apply(self.source, 0..self.source.len());

        let midnight = jiff::civil::Time::midnight();
        let room = SignedDuration::from_hours(48);
        let from = self.instant(&start, midnight)?.checked_sub(room).ok()?;
        let to = self.instant(latest, midnight)?.checked_add(room).ok()?;
        if to < from {
            return Some(Vec::new());
        }
        let found = occurrences(&source, &Window::around(from, to)?, &budget())?;
        let mut names = Vec::new();
        for day in found {
            if day.too_often {
                return None;
            }
            names.push(day.recurrence_id?);
        }
        names.sort();
        Some(names)
    }

    fn change_day(&self, day: &Day, change: &Change, now: Timestamp) -> Result<String, Refusal> {
        if change
            .repeat
            .as_ref()
            .is_some_and(|repeat| *repeat != Repeat::Never)
        {
            return Err(ONE_DAY_REPEAT.into());
        }
        let part = &self.parts[day.part];
        let old = self.day_fields(day);
        let new = change.apply(&old);
        let moved = new.start != old.start || new.end != old.end;
        let mut edits = Edits::default();
        let mut faults = self.edit_texts(&mut edits, part, (&old, &new), true);
        let alarms = edit_alarms(&mut edits, part, change, (&old.start, &new.start));
        let alarms = alarms.unwrap_or_else(|wrong| {
            faults.extend(wrong);
            String::new()
        });
        if !moved && edits.is_empty() && alarms.is_empty() && faults.is_empty() {
            return Ok(self.source.to_owned());
        }
        if moved {
            faults.extend(self.check(&new).err());
        }
        // The lines of the series are about its first day.
        if (moved || !day.own) && faults.is_empty() {
            let length = day.length.as_deref().filter(|_| !moved);
            let copied = (!day.own).then_some((&day.original, length));
            faults.extend(self.edit_times(&mut edits, part, &new, copied).err());
        }
        if !faults.is_empty() {
            return Err(Refusal::Fields(faults));
        }
        edits.mark(part, now, moved);
        edits.add_alarms(part, alarms);
        if day.own {
            return Ok(edits.apply(self.source, 0..self.source.len()));
        }
        for name in RULES.iter().chain(&LISTS) {
            edits.remove(part, name);
        }
        let zones = std::mem::take(&mut edits.zones);
        let copy = edits.apply(self.source, part.range.clone());
        let last = self.parts.iter().map(|part| part.range.end).max();
        let end = last.unwrap_or(part.range.end);
        let mut edits = Edits {
            zones,
            ..Edits::default()
        };
        edits.replace(end..end, copy);
        Ok(edits.apply(self.source, 0..self.source.len()))
    }

    fn without(&self, day: &Day, now: Timestamp) -> Result<Option<String>, Refusal> {
        let mut edits = Edits::default();
        let mut gone = 0;
        if day.own {
            for part in day.hidden.iter().chain([&day.part]) {
                edits.replace(self.parts[*part].range.clone(), String::new());
                gone += 1;
            }
        }
        let Some(main) = self.main.map(|main| &self.parts[main]) else {
            return Ok(
                (self.parts.len() > gone).then(|| edits.apply(self.source, 0..self.source.len()))
            );
        };
        self.define_zone(&mut edits, &day.original)
            .map_err(|_| NO_ZONE)?;
        let line = fold(&time_line("EXDATE", &day.original));
        edits.replace(main.own_end..main.own_end, line);
        edits.mark(main, now, true);
        let left = edits.apply(self.source, 0..self.source.len());
        if left.len() > MAX_BYTES {
            return Err(Refusal::TooLarge);
        }
        Ok(Some(left))
    }

    /// Writes the texts that differ, and says which cannot be stored.
    fn edit_texts(
        &self,
        edits: &mut Edits,
        part: &Part<'_>,
        (old, new): (&Fields, &Fields),
        one_day: bool,
    ) -> Vec<Fault> {
        let series = self.main.map(|main| &self.parts[main]);
        let texts = [
            ("title", "SUMMARY", Some(&old.title), Some(&new.title)),
            (
                "location",
                "LOCATION",
                old.location.as_ref(),
                new.location.as_ref(),
            ),
            (
                "notes",
                "DESCRIPTION",
                old.notes.as_ref(),
                new.notes.as_ref(),
            ),
        ];
        let mut faults = check_texts(new);
        faults.retain(|fault| {
            texts
                .iter()
                .any(|(field, _, old, new)| *field == fault.field && old != new)
        });
        for (_, name, _, new) in texts.iter().filter(|(_, _, old, new)| old != new) {
            let line = match new {
                Some(text) => vec![text_line(name, text)],
                // One day without a place says so, or that of the series would count.
                None if one_day && series.is_some_and(|series| series.first(name).is_some()) => {
                    vec![format!("{name}:")]
                }
                None => Vec::new(),
            };
            edits.write(part, &[name], &line);
        }
        faults
    }

    fn check(&self, new: &Fields) -> Result<(), Fault> {
        check_times(&new.start, &new.end, &|name| self.clock(name)).map(|_| ())
    }

    /// The rules that a form cannot show, for another time on the same date.
    fn rules_at(
        &self,
        part: &Part<'_>,
        old: &Point,
        new: &Point,
    ) -> Option<Vec<(Range<usize>, String)>> {
        let local = |at| match old {
            Point::Time(_, Some(name)) => Some(self.clock(name)?.local(at)),
            _ => None,
        };
        let last = |day| until(day, new, &|name| self.clock(name));
        let mut lines = Vec::new();
        for line in RULES.iter().flat_map(|name| part.named(name)) {
            let value = line.value()?;
            let rule = values::at_another_time(value, old, &local, &last)?;
            if rule != value {
                let name = &line.text[..line.text.len() - value.len()];
                lines.push((line.range.clone(), fold(&format!("{name}{rule}"))));
            }
        }
        Some(lines)
    }

    /// Writes start and end. For a new changed day, also which one it is, and its
    /// length instead of an end that clocks can read in two ways.
    fn edit_times(
        &self,
        edits: &mut Edits,
        part: &Part<'_>,
        new: &Fields,
        copied: Option<(&Point, Option<&str>)>,
    ) -> Result<(), Fault> {
        let mut lines = Vec::new();
        let original = copied.map(|(original, _)| original);
        for point in [&new.start, &new.end].into_iter().chain(original) {
            self.define_zone(edits, point)?;
        }
        lines.extend(original.map(|day| time_line("RECURRENCE-ID", day)));
        match copied.and_then(|(_, length)| length) {
            Some(length) => {
                lines.extend([time_line("DTSTART", &new.start), length.to_owned()]);
            }
            None => lines.extend(time_lines(&new.start, &new.end)),
        }
        if original.is_some() {
            edits.remove(part, "RECURRENCE-ID");
        }
        edits.write(part, &TIMES, &lines);
        Ok(())
    }

    /// Sees to it that the file defines the zone of a time, and so that the definition
    /// gives this time: one that was written for later years can be too short.
    fn define_zone(&self, edits: &mut Edits, point: &Point) -> Result<(), Fault> {
        let Point::Time(clock, Some(name)) = point else {
            return Ok(());
        };
        if is_utc(name) || edits.zones.iter().any(|(known, ..)| known == name) {
            return Ok(());
        }
        let defined = self.zones.iter().find(|(known, _)| known == name);
        let Some(zone) = known_zone(name) else {
            // Another program's name is as good as the definition beside it.
            let known = defined.is_some() || self.clock(name).is_some();
            return known.then_some(()).ok_or(UNKNOWN_ZONE);
        };
        let wanted = Clock::Known(zone.clone())
            .instant(*clock)
            .ok_or(UNKNOWN_ZONE)?;
        let written = Clock::by_definition(
            &self.calendar,
            name,
            &mut self.work.borrow_mut(),
            &self.budget,
        );
        if written.is_some_and(|written| written.instant(*clock) == Some(wanted)) {
            return Ok(());
        }
        let first = self
            .parts
            .iter()
            .filter_map(|part| Some(self.times(part)?.0))
            .filter_map(|start| self.instant(&start, jiff::civil::Time::midnight()))
            .chain([wanted])
            .min()
            .unwrap_or(wanted);
        let text = crate::zone_text::definition(name, &zone, first).ok_or(UNKNOWN_ZONE)?;
        let at = self
            .parts
            .iter()
            .map(|part| part.range.start)
            .min()
            .unwrap_or(0);
        let range = defined.map_or(at..at, |(_, range)| range.clone());
        edits.zones.push((name.clone(), range, text));
        Ok(())
    }
}

/// Replaces and removes alarms. Returns the text of the new ones.
fn edit_alarms(
    edits: &mut Edits,
    part: &Part<'_>,
    change: &Change,
    (old, new): (&Point, &Point),
) -> Result<String, Vec<Fault>> {
    let Some(wanted) = &change.reminders else {
        let wrong = alarms::left_behind(&part.alarms, old, new);
        return if wrong.is_empty() {
            Ok(String::new())
        } else {
            Err(wrong)
        };
    };
    let found = alarms::edit(&part.alarms, wanted, old, new)?;
    edits.text.extend(found.old);
    Ok(found.new)
}

impl Change {
    pub(crate) fn apply(&self, old: &Fields) -> Fields {
        let start = self.start.clone().unwrap_or_else(|| old.start.clone());
        let repeat = match &self.repeat {
            Some(Repeat::By(rule)) => Repeat::By(rule.clone().in_full(start.date())),
            Some(repeat) => repeat.clone(),
            None => old.repeat.clone(),
        };
        Fields {
            title: self.title.clone().unwrap_or_else(|| old.title.clone()),
            end: self.end.clone().unwrap_or_else(|| old.end.clone()),
            start,
            repeat,
            location: self
                .location
                .clone()
                .unwrap_or_else(|| old.location.clone()),
            notes: self.notes.clone().unwrap_or_else(|| old.notes.clone()),
        }
    }
}

/// Replacements of parts of the source, and time zones to define.
#[derive(Default)]
struct Edits {
    text: Vec<(Range<usize>, String)>,
    zones: Vec<(String, Range<usize>, String)>,
}

impl Edits {
    fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn replace(&mut self, range: Range<usize>, text: String) {
        self.text.push((range, text));
    }

    fn remove(&mut self, part: &Part<'_>, name: &str) {
        for line in part.named(name) {
            self.replace(line.range.clone(), String::new());
        }
    }

    /// Puts new lines where the first of the old ones was.
    fn write(&mut self, part: &Part<'_>, names: &[&str], lines: &[String]) {
        let text: String = lines.iter().map(|line| fold(line)).collect();
        let mut old = names
            .iter()
            .flat_map(|name| part.named(name))
            .map(|line| line.range.clone())
            .collect::<Vec<_>>();
        old.sort_by_key(|range| range.start);
        let at = old.first().map_or(part.own_end, |first| first.start);
        self.replace(at..at, text);
        for range in old {
            self.replace(range, String::new());
        }
    }

    /// Puts new alarms after the old ones, or after the last line of the event. Call it last:
    /// other new lines can belong at that place, and an alarm comes after them.
    fn add_alarms(&mut self, part: &Part<'_>, text: String) {
        if !text.is_empty() {
            let at = part
                .alarms
                .last()
                .map_or(part.own_end, |last| last.range.end);
            self.replace(at..at, text);
        }
    }

    /// Tells other programs that this is a newer version (RFC 5545, section 3.8.7).
    fn mark(&mut self, part: &Part<'_>, now: Timestamp, moved: bool) {
        let now = now.strftime("%Y%m%dT%H%M%SZ");
        self.write(part, &["DTSTAMP"], &[format!("DTSTAMP:{now}")]);
        if part.first("LAST-MODIFIED").is_some() {
            self.write(part, &["LAST-MODIFIED"], &[format!("LAST-MODIFIED:{now}")]);
        }
        if moved {
            let version = part
                .first("SEQUENCE")
                .and_then(|line| line.value()?.trim().parse::<u32>().ok())
                .unwrap_or(0);
            let next = format!("SEQUENCE:{}", version.saturating_add(1));
            self.write(part, &["SEQUENCE"], &[next]);
        }
    }

    fn apply(mut self, source: &str, whole: Range<usize>) -> String {
        for (_, range, text) in std::mem::take(&mut self.zones) {
            self.replace(range, text);
        }
        // Stable, so that new lines at one place keep their order. An insertion comes
        // before what is removed there.
        self.text
            .sort_by_key(|(range, _)| (range.start, !range.is_empty()));
        let mut result = String::with_capacity(whole.len() + 512);
        let mut at = whole.start;
        for (range, text) in self.text {
            result.push_str(source.get(at..range.start).unwrap_or_default());
            result.push_str(&text);
            at = at.max(range.end);
        }
        result.push_str(&source[at..whole.end]);
        result
    }
}
