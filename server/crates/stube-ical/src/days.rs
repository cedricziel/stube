//! On which days an event happens (RFC 5545, section 3.8.5), with bounded work.
use crate::{
    Budget,
    guard::{self, Steps},
    zones::{Zone, rewrite_own_zones},
};
use calcard_next::{
    common::{PartialDateTime, timezone::Tz},
    icalendar::{
        ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarParameter,
        ICalendarParameterName, ICalendarProperty, ICalendarStatus, ICalendarValue,
        dates::{CalendarErrorType, CalendarEvent, TimeOrDelta},
    },
};
use jiff::{
    SignedDuration, Timestamp, ZonedDateTime,
    civil::{Date, DateTime},
    tz::TimeZone,
};
use std::{
    collections::HashSet,
    panic::{AssertUnwindSafe, catch_unwind},
    str::FromStr as _,
};

/// An event with more days than this in one range is not shown day by day.
const MAX_DAYS: usize = 2_000;
const MAX_TEXT: usize = 255;
/// The most days in one question.
const MAX_RANGE: i64 = 400;

/// The time that a question is about, from its first instant to before its last.
#[derive(Debug, Clone)]
pub struct Window {
    pub(crate) from: Timestamp,
    pub(crate) to: Timestamp,
    zone: TimeZone,
    pub(crate) tz: Tz,
}

impl Window {
    /// The days from `from` until before `to`, as in `2027-03-28`, in an IANA time zone.
    /// All-day events and times without a zone are read in it. `None` for an unknown
    /// zone, no day at all or more than 400.
    #[must_use]
    pub fn days(from: &str, to: &str, zone: &str) -> Option<Self> {
        let tz = Tz::from_str(zone).ok()?;
        let Tz::Tz(_) = tz else { return None };
        let zone = tz.to_time_zone();
        let day = |text: &str| (text.len() == 10).then(|| text.parse::<Date>().ok())?;
        let (from, to) = (day(from)?, day(to)?);
        let length = from.duration_until(to);
        if length <= SignedDuration::ZERO || length > SignedDuration::from_hours(24 * MAX_RANGE) {
            return None;
        }
        let midnight = |day: Date| Some(day.to_zoned_datetime(zone.clone()).ok()?.timestamp());
        let (from, to) = (midnight(from)?, midnight(to)?);
        Some(Self { from, to, zone, tz })
    }

    /// The time that a calendar program asks for, as in `20270328T000000Z`. Either side
    /// can be open (RFC 4791, section 9.9). Times without a zone are read as UTC.
    #[must_use]
    pub fn between(from: Option<&str>, to: Option<&str>) -> Option<Self> {
        let instant = |text: Option<&str>, open| match text {
            Some(text) if text.len() == 16 && text.ends_with('Z') => text.parse().ok(),
            Some(_) => None,
            None => Some(open),
        };
        let (from, to) = (instant(from, Timestamp::MIN)?, instant(to, Timestamp::MAX)?);
        Self::around(from, to)
    }

    /// From one instant until before another. Times without a zone are read as UTC.
    pub(crate) fn around(from: Timestamp, to: Timestamp) -> Option<Self> {
        (from < to).then_some(Self {
            from,
            to,
            zone: TimeZone::UTC,
            tz: Tz::UTC,
        })
    }

    /// When a day such as `2027-03-28` starts in the zone of the window, which is where an
    /// all-day event stands between the others.
    #[must_use]
    pub fn midnight(&self, day: &str) -> Option<Timestamp> {
        let day = day.parse::<Date>().ok()?;
        Some(day.to_zoned_datetime(self.zone.clone()).ok()?.timestamp())
    }

    /// The first and last second, in seconds since 1970.
    #[must_use]
    pub fn seconds(&self) -> (i64, i64) {
        (self.from.as_second(), self.to.as_second())
    }

    /// A date as in `2027-03-28`, or a time as in `2027-03-28T09:00:00+02:00` by the
    /// clocks of the window's zone (RFC 3339).
    #[must_use]
    pub fn show(&self, moment: Moment) -> String {
        match moment {
            Moment::Day(day) => day.to_string(),
            Moment::Time(at) => at
                .to_zoned_datetime(self.zone.clone())
                .strftime("%Y-%m-%dT%H:%M:%S%:z")
                .to_string(),
        }
    }
}

/// When a day of an event starts or ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// An all-day event. As an end, the day after the last one.
    Day(Date),
    /// An event with a time.
    Time(Timestamp),
}

/// One day on which an event happens.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one day"
)]
pub struct Occurrence {
    /// Where it stands between the others: its start in the zone of the question.
    pub at: Timestamp,
    /// When it starts.
    pub start: Moment,
    /// When it ends, never before the start.
    pub end: Moment,
    /// The title of this day, cut after 255 characters.
    pub title: String,
    /// The place of this day, cut after 255 characters.
    pub place: Option<String>,
    /// Which day of a series this is, also after it moved. `None` for a one-off event.
    pub recurrence_id: Option<String>,
    /// Whether the event has more days than this one.
    pub repeats: bool,
    /// Whether the series starts with this day, also when it was changed.
    pub first: bool,
    /// Whether this day differs from its series.
    pub changed: bool,
    /// Set when the event repeats too often to list its days. This is then its first
    /// day, which may be before the window.
    pub too_often: bool,
    /// Whether this day is cancelled (RFC 5545, section 3.8.1.11).
    pub cancelled: bool,
}

/// The days of one stored event that fall into the window, in order. `None` when the
/// event cannot be read, or not before the budget's time is over.
#[must_use]
pub fn occurrences(source: &str, window: &Window, budget: &Budget) -> Option<Vec<Occurrence>> {
    // A panic inside the library must cost one event, not the answer.
    catch_unwind(AssertUnwindSafe(|| expand(source, window, budget)))
        .ok()
        .flatten()
}

fn expand(source: &str, window: &Window, budget: &Budget) -> Option<Vec<Occurrence>> {
    let mut calendar = crate::read(source)?;
    let left_out = name_days_by_the_series(&mut calendar, window);
    let mut steps = Steps::new();
    let own = match rewrite_own_zones(&mut calendar, window, &mut steps, budget) {
        Ok(own) => own,
        // Shown by the clocks of the question, because its own are not known.
        Err(_) if steps.exceeded => {
            let days = Days {
                window,
                own: None,
                first: None,
            };
            return days.first_only(&calendar);
        }
        Err(_) => return None,
    };
    let first = first_start(&calendar, if own.is_some() { Tz::UTC } else { window.tz });
    let days = Days { window, own, first };
    if guard::prepare(&mut calendar, window, &mut steps) {
        return days.first_only(&calendar);
    }
    // Rewritten times are read as if they were UTC, so the bounds need room.
    let room = SignedDuration::from_hours(if days.own.is_some() { 48 } else { 0 });
    let tz = if days.own.is_some() {
        Tz::UTC
    } else {
        window.tz
    };
    let found = calendar.expand_dates_between(
        tz,
        window.from.checked_sub(room).unwrap_or(Timestamp::MIN),
        window.to.checked_add(room).unwrap_or(Timestamp::MAX),
        MAX_DAYS + 1,
    );
    // A rule that makes no sense still leaves the first day, so only a broken time counts.
    if found
        .errors
        .iter()
        .any(|error| !matches!(error.error, CalendarErrorType::RRule(_)))
    {
        return None;
    }
    if found.events.len() > MAX_DAYS {
        return days.first_only(&calendar);
    }
    let mut found: Vec<_> = found
        .events
        .into_iter()
        .filter(|event| !is_left_out(&calendar, event, &left_out))
        .filter_map(|event| days.occurrence(&calendar, &event))
        .filter(|day| window.contains(day))
        .collect();
    found.sort_by_key(|day| day.at);
    Some(found)
}

/// A changed day names its original as another program saw fit: by its date alone, without
/// a zone, or by a date that begins at midnight in the zone the day moved to. Read by the
/// clocks of the series, it is the same day in every zone. Dates that a timed series leaves
/// out are returned, because they can stand for more than one time.
fn name_days_by_the_series(calendar: &mut ICalendar, window: &Window) -> HashSet<Date> {
    let series = calendar.components.iter().find(|part| {
        part.component_type == ICalendarComponentType::VEvent
            && part.property(&ICalendarProperty::RecurrenceId).is_none()
    });
    let Some((series, start)) =
        series.and_then(|part| Some((part, part.property(&ICalendarProperty::Dtstart)?.clone())))
    else {
        return HashSet::new();
    };
    let Some(ICalendarValue::PartialDateTime(time)) = start.values.first() else {
        return HashSet::new();
    };
    let left_out = series
        .entries
        .iter()
        .filter(|entry| time.has_time() && entry.name == ICalendarProperty::Exdate)
        .flat_map(|entry| &entry.values)
        .filter_map(date_alone)
        .collect();
    let is_zone = |param: &ICalendarParameter| param.name == ICalendarParameterName::Tzid;
    // A series without a zone happens by the clocks of the question.
    let zone = start.params.iter().find(|param| is_zone(param)).cloned();
    let zone = zone.or_else(|| {
        let name = (!time.has_zone()).then(|| window.tz.name())??;
        Some(ICalendarParameter::tzid(name.into_owned()))
    });
    for entry in calendar
        .components
        .iter_mut()
        .flat_map(|part| &mut part.entries)
        .filter(|entry| entry.name == ICalendarProperty::RecurrenceId)
    {
        let zoned = entry.params.iter().any(is_zone);
        if let Some(ICalendarValue::PartialDateTime(day)) = entry.values.first_mut() {
            if time.has_time() && day.has_time() && (zoned || day.has_zone()) {
                continue;
            }
            let clock = if time.has_time() && day.has_time() {
                &**day
            } else {
                &**time
            };
            **day = PartialDateTime {
                year: day.year,
                month: day.month,
                day: day.day,
                hour: clock.hour,
                minute: clock.minute,
                second: clock.second,
                ..(**time).clone()
            };
            entry.params.retain(|param| !is_zone(param));
            entry.params.extend(zone.clone());
        }
    }
    left_out
}

fn date_alone(value: &ICalendarValue) -> Option<Date> {
    match value {
        ICalendarValue::PartialDateTime(at) if !at.has_time() => {
            Some(at.to_date_time()?.date_time.date())
        }
        _ => None,
    }
}

/// A day that was changed stays, as the library decides for one that is left out by time.
fn is_left_out(calendar: &ICalendar, event: &Found, dates: &HashSet<Date>) -> bool {
    let Some(day) = event.recurrence_id.as_ref().map(ZonedDateTime::date) else {
        return false;
    };
    dates.contains(&day)
        && calendar
            .components
            .get(event.comp_id as usize)
            .and_then(|part| part.property(&ICalendarProperty::RecurrenceId))
            .and_then(|entry| match entry.values.first()? {
                ICalendarValue::PartialDateTime(at) => at.to_date_time(),
                _ => None,
            })
            .is_none_or(|original| original.date_time.date() != day)
}

impl Window {
    fn instant(&self, moment: Moment) -> Option<Timestamp> {
        match moment {
            Moment::Time(at) => Some(at),
            Moment::Day(day) => Some(day.to_zoned_datetime(self.zone.clone()).ok()?.timestamp()),
        }
    }

    fn contains(&self, day: &Occurrence) -> bool {
        let end = self.instant(day.end).unwrap_or(day.at);
        day.at < self.to && (end > self.from || day.at >= self.from)
    }
}

type Found = CalendarEvent<ZonedDateTime, TimeOrDelta<ZonedDateTime, SignedDuration>>;

struct Days<'a> {
    window: &'a Window,
    /// The zone that the file defines for its series, when no name we know fits it.
    own: Option<Zone>,
    /// When the series starts, as the library names its days.
    first: Option<Timestamp>,
}

impl Days<'_> {
    fn occurrence(&self, calendar: &ICalendar, event: &Found) -> Option<Occurrence> {
        let part = calendar.components.get(event.comp_id as usize)?;
        let series = event.series_comp_id;
        let main = series.and_then(|id| calendar.components.get(id as usize));
        let TimeOrDelta::Time(end) = &event.end else {
            return None;
        };
        let (start, end) = if has_time(part) {
            let start = self.instant(&event.start);
            // Each day has the same exact length, whatever a clock shows at its end.
            let length = event.start.duration_until(end).max(SignedDuration::ZERO);
            (
                Moment::Time(start),
                Moment::Time(start.checked_add(length).unwrap_or(start)),
            )
        } else {
            let start = event.start.date();
            (
                Moment::Day(start),
                Moment::Day(end.date().max(start.tomorrow().ok()?)),
            )
        };
        let recurrence_id =
            event
                .recurrence_id
                .as_ref()
                .map(|original| match main.unwrap_or(part) {
                    main if !has_time(main) => original.date().to_string(),
                    main if self.own.is_none() && floats(main) => self.floating(main, original),
                    _ => self.instant(original).to_string(),
                });
        // A changed day that says it has no place has none.
        let text = |name: ICalendarProperty| {
            let source = Some(part).filter(|part| part.property(&name).is_some());
            text(source.or(main)?, &name)
        };
        Some(Occurrence {
            at: self.window.instant(start)?,
            start,
            end,
            title: text(ICalendarProperty::Summary).unwrap_or_default(),
            place: text(ICalendarProperty::Location),
            recurrence_id,
            repeats: series.is_some(),
            first: event
                .recurrence_id
                .as_ref()
                .is_some_and(|original| Some(original.timestamp()) == self.first),
            changed: event.recurrence_id.is_some() && series != Some(event.comp_id),
            too_often: false,
            cancelled: status(part)
                .or_else(|| main.and_then(status))
                .unwrap_or(false),
        })
    }

    /// The name of a day of a series without a zone. In a zone whose clocks skip its time,
    /// it is still the time that the series has everywhere else.
    fn floating(&self, series: &ICalendarComponent, original: &ZonedDateTime) -> String {
        let usual = start(series)
            .and_then(|(at, _)| at.to_date_time())
            .map(|first| original.date().to_datetime(first.date_time.time()));
        let same = |usual: &DateTime| {
            let at = self.window.zone.to_ambiguous_timestamp(*usual);
            at.compatible().is_ok_and(|at| at == original.timestamp())
        };
        let shown = usual.filter(same).unwrap_or_else(|| original.datetime());
        shown.to_string()
    }

    fn instant(&self, at: &ZonedDateTime) -> Timestamp {
        match &self.own {
            Some(own) => own.instant(at.datetime()),
            None => at.timestamp(),
        }
    }

    /// The first day of an event whose other days are not worked out.
    fn first_only(&self, calendar: &ICalendar) -> Option<Vec<Occurrence>> {
        let mut first = calendar.clone();
        let mut repeats = false;
        for part in &mut first.components {
            if part.component_type != ICalendarComponentType::VEvent {
                continue;
            }
            part.entries.retain(|entry| {
                let rule = matches!(
                    entry.name,
                    ICalendarProperty::Rrule | ICalendarProperty::Rdate
                );
                repeats |= rule;
                !rule && entry.name != ICalendarProperty::Exdate
            });
        }
        let tz = if self.own.is_some() {
            Tz::UTC
        } else {
            self.window.tz
        };
        let found = first.expand_dates(tz, MAX_DAYS).events;
        // One invited day comes without its series.
        let first = found
            .into_iter()
            .min_by_key(|event| (event.recurrence_id.is_some(), event.start.timestamp()))?;
        let mut first = self.occurrence(calendar, &first)?;
        first.repeats |= repeats;
        first.too_often = true;
        // Without its zone, the time of a single day can be a day off.
        let from = self
            .window
            .from
            .checked_sub(SignedDuration::from_hours(48))
            .unwrap_or(Timestamp::MIN);
        let ended = !repeats && self.window.instant(first.end).is_some_and(|end| end < from);
        Some(if first.at < self.window.to && !ended {
            vec![first]
        } else {
            Vec::new()
        })
    }
}

/// When the series starts. `floating` is for one without a zone.
fn first_start(calendar: &ICalendar, floating: Tz) -> Option<Timestamp> {
    let series = calendar.components.iter().find(|part| {
        part.component_type == ICalendarComponentType::VEvent
            && part.property(&ICalendarProperty::RecurrenceId).is_none()
    })?;
    let zone = series.property(&ICalendarProperty::Dtstart)?.tz_id();
    let zones = calendar.build_tz_resolver().with_default(floating);
    let (at, _) = start(series)?;
    let at = at.to_date_time_with_tz(zones.resolve_or_default(zone))?;
    Some(at.timestamp())
}

fn start(part: &ICalendarComponent) -> Option<(&PartialDateTime, bool)> {
    let entry = part.property(&ICalendarProperty::Dtstart)?;
    match entry.values.first() {
        Some(ICalendarValue::PartialDateTime(at)) => Some((at, entry.tz_id().is_some())),
        _ => None,
    }
}

fn status(part: &ICalendarComponent) -> Option<bool> {
    let entry = part.property(&ICalendarProperty::Status)?;
    Some(
        entry
            .values
            .iter()
            .any(|value| matches!(value, ICalendarValue::Status(ICalendarStatus::Cancelled))),
    )
}

pub(crate) fn has_time(part: &ICalendarComponent) -> bool {
    start(part).is_some_and(|(at, _)| at.has_time())
}

pub(crate) fn floats(part: &ICalendarComponent) -> bool {
    start(part).is_some_and(|(at, zoned)| !zoned && !at.has_zone())
}

fn text(part: &ICalendarComponent, name: &ICalendarProperty) -> Option<String> {
    let value = part.property(name)?.values.first()?.as_text()?.trim();
    (!value.is_empty()).then(|| {
        let mut text: String = value.chars().take(MAX_TEXT).collect();
        if text.len() < value.len() {
            text.pop();
            text.push('…');
        }
        text
    })
}
