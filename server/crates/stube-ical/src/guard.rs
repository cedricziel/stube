//! What a repeat rule costs, before anything follows it. The library's own limit counts
//! the days it finds, so a rule that finds none, or starts decades early, is not bounded.
use crate::{days::Window, zones::reading};
use calcard_next::icalendar::{
    ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarFrequency,
    ICalendarParameterName, ICalendarProperty, ICalendarRecurrenceRule, ICalendarValue,
};
use jiff::Timestamp;

/// One step takes the library up to 0.5 µs. A daily event reaches this after 136 years.
const MAX_STEPS: u64 = 50_000;
const MAX_RULE_PARTS: usize = 1_000;
pub(crate) const DAY: i64 = 86_400;

/// The steps that are left for one stored event, over all its rules and zones.
pub(crate) struct Steps {
    left: u64,
    /// Whether something needed more than was left.
    pub(crate) exceeded: bool,
}

impl Steps {
    pub(crate) fn new() -> Self {
        Self {
            left: MAX_STEPS,
            exceeded: false,
        }
    }

    /// For a change of one file, over every zone that it names: enough for some dozens that
    /// begin in 1601.
    pub(crate) fn for_a_change() -> Self {
        Self {
            left: 10 * MAX_STEPS,
            exceeded: false,
        }
    }

    /// Whether this much was left. If not, nothing is taken.
    pub(crate) fn take(&mut self, steps: u64) -> bool {
        let left = self.left.checked_sub(steps);
        self.left = left.unwrap_or(self.left);
        self.exceeded |= left.is_none();
        #[cfg(test)]
        if left.is_some() {
            FOLLOWED.set(FOLLOWED.get().saturating_add(steps));
        }
        left.is_some()
    }
}

#[cfg(test)]
thread_local! {
    /// The steps that this test let the library take.
    pub(crate) static FOLLOWED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A changed day is one day. The library would follow a rule that it carries, and show
/// days that no calendar program shows.
pub(crate) fn drop_rules_of_changed_days(calendar: &mut ICalendar) {
    for part in &mut calendar.components {
        if part.property(&ICalendarProperty::RecurrenceId).is_some() {
            part.entries.retain(|entry| {
                !matches!(
                    entry.name,
                    ICalendarProperty::Rrule | ICalendarProperty::Rdate
                )
            });
        }
    }
}

/// Whether an event repeats too often. A rule that does and ended before the window is
/// removed instead. An event always happens on its own start, also when its rule would
/// not find that day.
pub(crate) fn prepare(calendar: &mut ICalendar, window: &Window, left: &mut Steps) -> bool {
    let end = window
        .to
        .as_second()
        .saturating_add(furthest_shift(calendar, window));
    let mut too_often = false;
    for part in &mut calendar.components {
        if part.component_type != ICalendarComponentType::VEvent {
            continue;
        }
        let Some(start) = first(part, &ICalendarProperty::Dtstart, window) else {
            continue;
        };
        let own_start = part.property(&ICalendarProperty::Dtstart).cloned();
        part.entries.retain(|entry| {
            let Some(ICalendarValue::RecurrenceRule(rule)) = entry.values.first() else {
                return true;
            };
            let until = until(rule, window).unwrap_or(i64::MAX);
            let within = left.take(steps(rule, start, end.min(until)));
            let over = until < window.from.as_second() - 2 * DAY;
            too_often |= !within && !over;
            within || !over
        });
        if let Some(mut start) = own_start
            && part.property(&ICalendarProperty::Rrule).is_some()
        {
            start.name = ICalendarProperty::Rdate;
            part.entries.push(start);
        }
    }
    too_often
}

/// About how many times the library must look, from the start of a rule to `end`.
pub(crate) fn steps(rule: &ICalendarRecurrenceRule, start: i64, end: i64) -> u64 {
    use ICalendarFrequency::{Daily, Hourly, Minutely, Monthly, Secondly, Weekly, Yearly};
    let days = [
        rule.byday.len(),
        rule.bymonthday.len(),
        rule.byyearday.len(),
        rule.byweekno.len(),
        rule.bymonth.len(),
    ];
    let times = [rule.byhour.len(), rule.byminute.len(), rule.bysecond.len()];
    let parts = days.iter().chain(&times).sum::<usize>() + rule.bysetpos.len();
    if parts > MAX_RULE_PARTS {
        return u64::MAX;
    }
    let (seconds, days, finer) = match rule.freq {
        Yearly => (365 * DAY, 366, &times[..]),
        Monthly => (28 * DAY, 31, &times[..]),
        Weekly => (7 * DAY, 7, &times[..]),
        Daily => (DAY, 1, &times[..]),
        Hourly => (3_600, 1, &times[1..]),
        Minutely => (60, 1, &times[2..]),
        Secondly => (1, 1, &times[3..]),
    };
    let interval = i64::from(rule.interval.unwrap_or(1).max(1));
    let mut periods = (end.saturating_sub(start).max(0) / (seconds * interval)).unsigned_abs() + 2;
    if let (0, Some(count)) = (parts, rule.count) {
        periods = periods.min(u64::from(count) + 1);
    }
    let times: u64 = finer.iter().map(|part| (*part).max(1) as u64).product();
    // Leaving out a day is much cheaper than looking at a time.
    let each = if times == 1 {
        1 + days / 30
    } else {
        days * times
    };
    periods
        .saturating_mul(each)
        .saturating_mul(rule.bysetpos.len().max(1) as u64)
}

fn until(rule: &ICalendarRecurrenceRule, window: &Window) -> Option<i64> {
    let until = rule.until.as_ref()?;
    // The day itself still counts when only a day is given.
    let rest = if until.has_time() { 0 } else { DAY };
    Some(reading(until, window)?.as_second() + rest)
}

pub(crate) fn first(
    part: &ICalendarComponent,
    name: &ICalendarProperty,
    window: &Window,
) -> Option<i64> {
    match part.property(name)?.values.first()? {
        ICalendarValue::PartialDateTime(at) => reading(at, window).map(Timestamp::as_second),
        _ => None,
    }
}

/// How far "this and all later days" moves a series: the library looks that much further.
pub(crate) fn furthest_shift(calendar: &ICalendar, window: &Window) -> i64 {
    calendar
        .components
        .iter()
        .filter(|part| {
            part.property(&ICalendarProperty::RecurrenceId)
                .is_some_and(|entry| {
                    entry
                        .params
                        .iter()
                        .any(|param| param.name == ICalendarParameterName::Range)
                })
        })
        .filter_map(|part| {
            let original = first(part, &ICalendarProperty::RecurrenceId, window)?;
            let moved = first(part, &ICalendarProperty::Dtstart, window)?;
            // Two zones can add a day each to what the clocks say.
            Some((moved - original).abs() + 2 * DAY)
        })
        .max()
        .unwrap_or(0)
}
