//! What a search needs of an event: the words that find it, and the day that a result names.
use crate::{
    Budget, Moment, Occurrence, Point, Window, days, guard::Steps, occurrences, read, span,
    zones::Clock,
};
use calcard_next::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarProperty,
};
use jiff::{SignedDuration, Timestamp, civil::DateTime, tz::TimeZone};

/// What an event says. Diagnostics hold none of it.
pub struct Words {
    /// The title. Empty when the event has none.
    pub title: String,
    /// The place and the notes, then what the changed days of a series say differently. One
    /// text a line, and none of them twice.
    pub text: String,
}

impl std::fmt::Debug for Words {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Words").finish_non_exhaustive()
    }
}

/// The words of an event and of its changed days. `None` when it cannot be read.
#[must_use]
pub fn words(source: &str) -> Option<Words> {
    let calendar = read(source)?;
    let series = series(&calendar)?;
    let title = text(series, &ICalendarProperty::Summary).unwrap_or_default();
    let mut said = vec![title];
    // The series comes first, wherever it stands: a long text is cut at its end.
    for part in std::iter::once(series).chain(events(&calendar)) {
        for name in [
            ICalendarProperty::Summary,
            ICalendarProperty::Location,
            ICalendarProperty::Description,
        ] {
            said.extend(text(part, &name).filter(|text| !said.contains(text)));
        }
    }
    let text = said.split_off(1).join("\n");
    Some(Words {
        title: said.remove(0).to_owned(),
        text,
    })
}

fn events(calendar: &ICalendar) -> impl Iterator<Item = &ICalendarComponent> {
    let parts = calendar.components.iter();
    parts.filter(|part| part.component_type == ICalendarComponentType::VEvent)
}

/// The part that all days share, or the only one that an invitation to one day has.
fn series(calendar: &ICalendar) -> Option<&ICalendarComponent> {
    events(calendar)
        .find(|part| part.property(&ICalendarProperty::RecurrenceId).is_none())
        .or_else(|| events(calendar).next())
}

fn text<'a>(part: &'a ICalendarComponent, name: &ICalendarProperty) -> Option<&'a str> {
    let text = part.property(name)?.values.first()?.as_text()?.trim();
    (!text.is_empty()).then_some(text)
}

/// The start of the day on which an event happens now or next, or of its last one. It is by
/// the clocks of the event, whose zone is named only when it is UTC. An event that repeats
/// too often to list its days has only its first one. `None` when the budget's time is over
/// or the days cannot be worked out.
#[must_use]
pub fn nearest(source: &str, now: Timestamp, budget: &Budget) -> Option<Point> {
    if budget.is_late() {
        return None;
    }
    let calendar = read(source)?;
    // The bound has room for any time zone, so an event that just ended can pass this.
    let last = span::followed(&calendar)
        .and_then(|span| Timestamp::from_second(span.last?).ok())
        .unwrap_or(Timestamp::MAX);
    let days = |from, to| occurrences(source, &Window::around(from, to)?, budget);
    let after = |days_ahead: i64| {
        let length = SignedDuration::from_hours(24 * days_ahead);
        now.checked_add(length).unwrap_or(Timestamp::MAX)
    };
    // A wide range costs more, and few events are rarer than once a year.
    let next = [after(400), after(20 * 366), Timestamp::MAX]
        .into_iter()
        .take_while(|_| last > now)
        .find_map(|to| days(now, to)?.into_iter().find(|day| is_ahead(day, now)));
    let day = next.or_else(|| {
        let year = SignedDuration::from_hours(24 * 400);
        let before = last.min(now);
        [before.checked_sub(year).ok()?, Timestamp::MIN]
            .into_iter()
            .find_map(|from| days(from, before)?.pop())
    })?;
    let at = match day.start {
        Moment::Day(day) => return Some(Point::Day(day)),
        Moment::Time(at) => at,
    };
    let start = series(&calendar)?.property(&ICalendarProperty::Dtstart)?;
    let utc: DateTime = TimeZone::UTC.to_datetime(at);
    let Some(zone) = start.tz_id() else {
        let floats = series(&calendar).is_some_and(days::floats);
        return Some(Point::Time(utc, (!floats).then(|| "UTC".to_owned())));
    };
    let clock =
        Clock::named(zone).or_else(|| Clock::defined(&calendar, zone, &mut Steps::new(), budget));
    Some(match clock {
        Some(clock) => Point::Time(clock.local(at), None),
        // The days were read as UTC too, because nobody knows this zone.
        None => Point::Time(utc, None),
    })
}

fn is_ahead(day: &Occurrence, now: Timestamp) -> bool {
    day.too_often
        || match day.end {
            Moment::Time(end) => end > now,
            Moment::Day(end) => end > TimeZone::UTC.to_datetime(now).date(),
        }
}
