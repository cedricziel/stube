//! Between which times an event can happen, from its text alone. It may be too wide and
//! must never be too narrow, because an event outside it is not read at all.
use crate::{
    Window,
    guard::{DAY, Steps, first, furthest_shift, steps},
    zones::reading,
};
use calcard_next::{
    common::{PartialDateTime, timezone::Tz},
    icalendar::{
        ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarDuration,
        ICalendarFrequency, ICalendarPeriod, ICalendarProperty, ICalendarRecurrenceRule,
        ICalendarValue,
    },
};
use jiff::Timestamp;

/// The first and last second in which an event can happen, since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Not after the first day starts.
    pub first: i64,
    /// Not before the last day ends. `None` when it goes on, or when only following
    /// its rule would tell.
    pub last: Option<i64>,
}

/// Room for the difference between any two time zones.
const ROOM: i64 = 2 * DAY;

pub(crate) fn span(calendar: &ICalendar) -> Option<Span> {
    between(calendar, &|_, _, _| None)
}

/// The same, and a rule with a number of days is followed to the last of them. `last`
/// stays `None` when that takes too much work.
pub(crate) fn followed(calendar: &ICalendar) -> Option<Span> {
    between(calendar, &last_counted)
}

/// Tells when the last day of a rule starts that the text alone does not tell.
type Follow<'a> = &'a dyn Fn(&ICalendarComponent, &ICalendarRecurrenceRule, i64) -> Option<i64>;

fn between(calendar: &ICalendar, follow: Follow<'_>) -> Option<Span> {
    let utc = Window::between(None, None)?;
    let mut starts = Vec::new();
    let mut last = Some(i64::MIN);
    let mut longest = 0;
    for part in &calendar.components {
        if part.component_type != ICalendarComponentType::VEvent {
            continue;
        }
        let start = first(part, &ICalendarProperty::Dtstart, &utc)?;
        starts.push(start);
        longest = longest.max(length(part, start, &utc));
        for entry in &part.entries {
            for value in &entry.values {
                match (&entry.name, value) {
                    (ICalendarProperty::Rrule, ICalendarValue::RecurrenceRule(rule)) => {
                        let end = rule_end(rule, start, &utc).or_else(|| follow(part, rule, start));
                        last = last.zip(end).map(|(a, b)| a.max(b));
                    }
                    (ICalendarProperty::Rdate, ICalendarValue::PartialDateTime(at)) => {
                        starts.extend(seconds(at, &utc));
                    }
                    (ICalendarProperty::Rdate, ICalendarValue::Period(period)) => {
                        let (at, length) = match period {
                            ICalendarPeriod::Range { start, end } => {
                                let at = seconds(start, &utc)?;
                                (at, seconds(end, &utc)?.saturating_sub(at))
                            }
                            ICalendarPeriod::Duration { start, duration } => {
                                (seconds(start, &utc)?, exact(duration))
                            }
                        };
                        starts.push(at);
                        longest = longest.max(length);
                    }
                    _ => {}
                }
            }
        }
    }
    let room = furthest_shift(calendar, &utc) + ROOM;
    let latest = *starts.iter().max()?;
    Some(Span {
        first: starts.iter().min()?.saturating_sub(room),
        last: last.map(|last| {
            last.max(latest)
                .saturating_add(longest)
                .saturating_add(room)
        }),
    })
}

/// How long one day of the event lasts, at least one calendar day.
fn length(part: &ICalendarComponent, start: i64, utc: &Window) -> i64 {
    let end =
        first(part, &ICalendarProperty::Dtend, utc).map_or(0, |end| end.saturating_sub(start));
    let duration = part
        .property(&ICalendarProperty::Duration)
        .and_then(|entry| match entry.values.first() {
            Some(ICalendarValue::Duration(duration)) => Some(exact(duration)),
            _ => None,
        });
    end.max(duration.unwrap_or(0)).max(DAY)
}

fn exact(duration: &ICalendarDuration) -> i64 {
    (i64::from(duration.weeks) * 7 + i64::from(duration.days)) * DAY
        + i64::from(duration.hours) * 3_600
        + i64::from(duration.minutes) * 60
        + i64::from(duration.seconds)
}

/// When the last day of a rule starts, at the latest.
fn rule_end(rule: &ICalendarRecurrenceRule, start: i64, utc: &Window) -> Option<i64> {
    if let Some(until) = &rule.until {
        return Some(seconds(until, utc)?.saturating_add(DAY));
    }
    // A rule can skip days, such as February 30, so only the plainest ones are counted.
    let days = match rule.freq {
        ICalendarFrequency::Daily if rule.byday.is_empty() => 1,
        ICalendarFrequency::Weekly => 7,
        _ => return None,
    };
    let plain = rule.byhour.is_empty()
        && rule.byminute.is_empty()
        && rule.bysecond.is_empty()
        && rule.bymonth.is_empty()
        && rule.bymonthday.is_empty()
        && rule.byyearday.is_empty()
        && rule.byweekno.is_empty()
        && rule.bysetpos.is_empty();
    let count = i64::from(rule.count.filter(|_| plain)?);
    let step = days * DAY * i64::from(rule.interval.unwrap_or(1).max(1));
    Some(start.saturating_add(step.saturating_mul(count)))
}

fn last_counted(
    part: &ICalendarComponent,
    rule: &ICalendarRecurrenceRule,
    start: i64,
) -> Option<i64> {
    let count = usize::try_from(rule.count?).ok()?;
    let mut alone = ICalendarComponent {
        component_ids: Vec::new(),
        ..part.clone()
    };
    alone.entries.retain(|entry| {
        matches!(
            entry.name,
            ICalendarProperty::Dtstart | ICalendarProperty::Rrule
        )
    });
    let alone = ICalendar {
        components: vec![alone],
    };
    let mut left = Steps::new();
    // Most rules end soon, and only a few can be followed for centuries.
    for years in [10, 100, 8_000] {
        let end = start.saturating_add(years * 366 * DAY);
        if !left.take(steps(rule, start, end)) {
            return None;
        }
        let end = Timestamp::from_second(end).unwrap_or(Timestamp::MAX);
        let found = alone
            .expand_dates_between(Tz::UTC, Timestamp::MIN, end, count)
            .events;
        if found.len() >= count {
            let starts = found.iter().map(|day| day.start.timestamp().as_second());
            return starts.max();
        }
    }
    None
}

fn seconds(at: &PartialDateTime, utc: &Window) -> Option<i64> {
    reading(at, utc).map(Timestamp::as_second)
}
