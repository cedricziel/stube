//! On which days an event happens (RFC 5545, section 3.8.5), with bounded work.
use crate::{
    guard,
    zones::{Zone, rewrite_own_zones},
};
use calcard_next::{
    common::timezone::Tz,
    icalendar::{
        ICalendar, ICalendarComponent, ICalendarProperty, ICalendarValue,
        dates::{CalendarErrorType, CalendarEvent, TimeOrDelta},
    },
};
use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use std::{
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
        (from < to).then_some(Self {
            from,
            to,
            zone: TimeZone::UTC,
            tz: Tz::UTC,
        })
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
    /// Whether this day differs from its series.
    pub changed: bool,
    /// Set when the event repeats too often to list its days. This is then its first
    /// day, which may be before the window.
    pub too_often: bool,
}

/// The days of one stored event that fall into the window, in order. `None` when the
/// event cannot be read.
#[must_use]
pub fn occurrences(source: &str, window: &Window) -> Option<Vec<Occurrence>> {
    // A panic inside the library must cost one event, not the answer.
    catch_unwind(AssertUnwindSafe(|| expand(source, window)))
        .ok()
        .flatten()
}

fn expand(source: &str, window: &Window) -> Option<Vec<Occurrence>> {
    let mut calendar = crate::read(source)?;
    let own = rewrite_own_zones(&mut calendar, window).ok()?;
    let days = Days { window, own };
    if guard::prepare(&mut calendar, window) {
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
        .filter_map(|event| days.occurrence(&calendar, &event))
        .filter(|day| window.contains(day))
        .collect();
    found.sort_by_key(|day| day.at);
    Some(found)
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
                    main if self.own.is_none() && floats(main) => original.datetime().to_string(),
                    _ => self.instant(original).to_string(),
                });
        let text = |name: ICalendarProperty| {
            text(part, &name).or_else(|| main.and_then(|main| text(main, &name)))
        };
        Some(Occurrence {
            at: self.window.instant(start)?,
            start,
            end,
            title: text(ICalendarProperty::Summary).unwrap_or_default(),
            place: text(ICalendarProperty::Location),
            recurrence_id,
            repeats: series.is_some(),
            changed: event.recurrence_id.is_some() && series != Some(event.comp_id),
            too_often: false,
        })
    }

    fn instant(&self, at: &ZonedDateTime) -> Timestamp {
        match &self.own {
            Some(own) => own.instant(at.datetime()),
            None => at.timestamp(),
        }
    }

    /// The first day of a series whose other days are not worked out.
    fn first_only(&self, calendar: &ICalendar) -> Option<Vec<Occurrence>> {
        let mut first = calendar.clone();
        for part in &mut first.components {
            part.entries.retain(|entry| {
                !matches!(
                    entry.name,
                    ICalendarProperty::Rrule | ICalendarProperty::Rdate | ICalendarProperty::Exdate
                )
            });
        }
        let tz = if self.own.is_some() {
            Tz::UTC
        } else {
            self.window.tz
        };
        let found = first.expand_dates(tz, MAX_DAYS).events;
        let first = found
            .into_iter()
            .find(|event| event.recurrence_id.is_none())?;
        let mut first = self.occurrence(calendar, &first)?;
        first.repeats = true;
        first.too_often = true;
        Some(if first.at < self.window.to {
            vec![first]
        } else {
            Vec::new()
        })
    }
}

fn start(part: &ICalendarComponent) -> Option<(&calcard_next::common::PartialDateTime, bool)> {
    let entry = part.property(&ICalendarProperty::Dtstart)?;
    match entry.values.first() {
        Some(ICalendarValue::PartialDateTime(at)) => Some((at, entry.tz_id().is_some())),
        _ => None,
    }
}

pub(crate) fn has_time(part: &ICalendarComponent) -> bool {
    start(part).is_some_and(|(at, _)| at.has_time())
}

fn floats(part: &ICalendarComponent) -> bool {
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
