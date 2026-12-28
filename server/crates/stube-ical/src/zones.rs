//! Time zones that an event brings along (RFC 5545, section 3.6.5). The library knows
//! zones by name only, and reads a time in a zone with any other name as local time.
use crate::{
    Budget,
    days::Window,
    guard::{self, Steps},
};
use calcard_next::{
    common::{PartialDateTime, timezone::Tz},
    icalendar::{
        ICalendar, ICalendarComponent, ICalendarComponentType, ICalendarDuration, ICalendarEntry,
        ICalendarParameterName, ICalendarPeriod, ICalendarProperty, ICalendarValue,
    },
};
use jiff::{
    SignedDuration, Timestamp,
    civil::{DateTime, Time},
    tz::{Offset, TimeZone},
};
use std::collections::{HashMap, HashSet};

const MAX_CHANGES: usize = 5_000;

/// When a zone from a file changes its offset, in order.
#[derive(Debug, Clone)]
pub(crate) struct Zone(Vec<Change>);

#[derive(Debug, Clone, Copy)]
struct Change {
    at: Timestamp,
    /// What a clock shows at the change, before it is set.
    clock: DateTime,
    before: Offset,
    after: Offset,
}

impl Zone {
    /// A time that a clock skips or shows twice is read with the offset before the
    /// change (RFC 5545, section 3.3.5).
    pub(crate) fn instant(&self, local: DateTime) -> Timestamp {
        let index = self.0.partition_point(|change| change.clock <= local);
        let offset = match index.checked_sub(1).map(|index| self.0[index]) {
            None => self.0[0].before,
            Some(change) => {
                let skipped = change.after.duration_since(change.before);
                let shown = change.clock.checked_add(skipped).unwrap_or(change.clock);
                if local < shown {
                    change.before
                } else {
                    change.after
                }
            }
        };
        offset.to_timestamp(local).unwrap_or(Timestamp::MAX)
    }

    fn local(&self, at: Timestamp) -> DateTime {
        let index = self.0.partition_point(|change| change.at <= at);
        let offset = match index.checked_sub(1) {
            None => self.0[0].before,
            Some(index) => self.0[index].after,
        };
        offset.to_datetime(at)
    }

    fn read(
        calendar: &ICalendar,
        zone: &ICalendarComponent,
        window: &Window,
        steps: &mut Steps,
        budget: &Budget,
    ) -> Option<Self> {
        let mut changes = Vec::new();
        for id in &zone.component_ids {
            if budget.is_late() {
                return None;
            }
            let part = calendar.components.get(*id as usize)?;
            if matches!(
                part.component_type,
                ICalendarComponentType::Standard | ICalendarComponentType::Daylight
            ) {
                read_changes(part, window, steps, &mut changes)?;
                if changes.len() > MAX_CHANGES {
                    steps.exceeded = true;
                    return None;
                }
            }
        }
        changes.sort_by_key(|change| change.at);
        (!changes.is_empty()).then_some(Self(changes))
    }
}

fn read_changes(
    part: &ICalendarComponent,
    window: &Window,
    steps: &mut Steps,
    changes: &mut Vec<Change>,
) -> Option<()> {
    let (before, after) = (
        offset(part, &ICalendarProperty::Tzoffsetfrom)?,
        offset(part, &ICalendarProperty::Tzoffsetto)?,
    );
    let mut event = ICalendarComponent {
        component_type: ICalendarComponentType::VEvent,
        entries: part
            .entries
            .iter()
            .filter(|entry| {
                matches!(
                    entry.name,
                    ICalendarProperty::Dtstart
                        | ICalendarProperty::Rrule
                        | ICalendarProperty::Rdate
                )
            })
            .cloned()
            .collect(),
        component_ids: Vec::new(),
    };
    let end = window.to.checked_add(SignedDuration::from_hours(48)).ok()?;
    let start = value(&event, &ICalendarProperty::Dtstart)?;
    let start = Offset::UTC
        .to_timestamp(start.to_date_time()?.date_time)
        .ok()?;
    for entry in &mut event.entries {
        if let Some(ICalendarValue::RecurrenceRule(rule)) = entry.values.first_mut() {
            steps
                .take(guard::steps(rule, start.as_second(), end.as_second()))
                .then_some(())?;
            // The end is an instant, the changes are what a clock shows.
            if let Some(until) = rule.until.as_mut().filter(|until| until.has_zone()) {
                let at = reading(until, window)?;
                *until = clock(before.to_datetime(at));
            }
        }
    }
    let calendar = ICalendar {
        components: vec![event],
    };
    let found = calendar.expand_dates_between(Tz::UTC, Timestamp::MIN, end, MAX_CHANGES + 1);
    changes.extend(found.events.into_iter().filter_map(|event| {
        let clock = event.start.datetime();
        Some(Change {
            at: before.to_timestamp(clock).ok()?,
            clock,
            before,
            after,
        })
    }));
    Some(())
}

/// The clocks that a `TZID` stands for.
pub(crate) enum Clock {
    Known(TimeZone),
    /// As the file defines it.
    File(Zone),
}

impl Clock {
    /// The zone that the library knows by a name, also by one that is not from IANA.
    pub(crate) fn named(name: &str) -> Option<Self> {
        match name.parse().ok()? {
            tz @ Tz::Tz(_) => Some(Self::Known(tz.to_time_zone())),
            _ => None,
        }
    }

    /// The zone behind a name that the file defines, as its days are read.
    pub(crate) fn defined(
        calendar: &ICalendar,
        name: &str,
        steps: &mut Steps,
        budget: &Budget,
    ) -> Option<Self> {
        let known = definition(calendar, name)?.timezone();
        known.map_or_else(
            || Self::by_definition(calendar, name, steps, budget),
            |(_, tz)| Some(Self::Known(tz.to_time_zone())),
        )
    }

    /// The zone as another program reads it that only knows the file. `None` when the
    /// file does not define it, or not in a way that can be read.
    pub(crate) fn by_definition(
        calendar: &ICalendar,
        name: &str,
        steps: &mut Steps,
        budget: &Budget,
    ) -> Option<Self> {
        let part = definition(calendar, name)?;
        // Enough for every date that a form accepts.
        let window = Window::between(None, Some("22010101T000000Z"))?;
        Zone::read(calendar, part, &window, steps, budget).map(Self::File)
    }

    #[cfg(test)]
    pub(crate) fn of(calendar: &ICalendar, name: &str) -> Option<Self> {
        let budget = Budget::new(std::time::Duration::from_secs(3_600), 0);
        Self::by_definition(calendar, name, &mut Steps::new(), &budget)
    }

    /// A time that a clock skips or shows twice counts with the offset before the change.
    pub(crate) fn instant(&self, clock: DateTime) -> Option<Timestamp> {
        match self {
            Self::Known(zone) => zone.to_ambiguous_timestamp(clock).compatible().ok(),
            Self::File(zone) => Some(zone.instant(clock)),
        }
    }

    pub(crate) fn local(&self, at: Timestamp) -> DateTime {
        match self {
            Self::Known(zone) => zone.to_datetime(at),
            Self::File(zone) => zone.local(at),
        }
    }
}

fn definition<'a>(calendar: &'a ICalendar, name: &str) -> Option<&'a ICalendarComponent> {
    calendar.timezones().find(|part| {
        part.property(&ICalendarProperty::Tzid)
            .and_then(|entry| entry.values.first()?.as_text())
            == Some(name)
    })
}

/// A zone whose changes cannot be worked out.
#[derive(Debug)]
pub(crate) struct Unreadable;

/// Gives every time a form that the library reads right. A series repeats by the clocks
/// of its zone, so when a file defines that zone, all times become what those clocks
/// show, and the zone is returned. Other times in such a zone become UTC.
pub(crate) fn rewrite_own_zones(
    calendar: &mut ICalendar,
    window: &Window,
    steps: &mut Steps,
    budget: &Budget,
) -> Result<Option<Zone>, Unreadable> {
    let used: HashSet<String> = calendar
        .components
        .iter()
        .filter(|part| part.component_type == ICalendarComponentType::VEvent)
        .flat_map(|part| &part.entries)
        .filter_map(|entry| entry.tz_id().map(str::to_owned))
        .collect();
    let mut own = HashMap::new();
    for part in calendar.timezones() {
        let Some(ICalendarValue::Text(name)) = part
            .property(&ICalendarProperty::Tzid)
            .and_then(|entry| entry.values.first())
        else {
            continue;
        };
        if part.timezone().is_none() && used.contains(name) {
            own.insert(
                name.clone(),
                Zone::read(calendar, part, window, steps, budget).ok_or(Unreadable)?,
            );
        }
    }
    if own.is_empty() {
        return Ok(None);
    }
    let known: HashMap<String, Tz> = calendar
        .timezones()
        .filter_map(ICalendarComponent::timezone)
        .map(|(name, tz)| (name.to_owned(), tz))
        .collect();
    let home = calendar
        .components
        .iter()
        .find(|part| {
            part.component_type == ICalendarComponentType::VEvent
                && (part.property(&ICalendarProperty::Rrule).is_some()
                    || part.property(&ICalendarProperty::Rdate).is_some())
        })
        .and_then(|part| {
            let name = part.property(&ICalendarProperty::Dtstart)?.tz_id()?;
            let first = value(part, &ICalendarProperty::Dtstart)?.to_date_time()?;
            Some(Home {
                name: name.to_owned(),
                zone: own.get(name)?.clone(),
                time: first.date_time.time(),
            })
        });
    let instant = |at: &PartialDateTime, name: Option<&str>| {
        let zone = name
            .and_then(|name| own.get(name))
            .filter(|_| !at.has_zone());
        Some(match (zone, name) {
            (Some(zone), _) => zone.instant(at.to_date_time()?.date_time),
            (None, Some(name)) => {
                let tz = known.get(name).copied().or_else(|| name.parse().ok());
                at.to_date_time_with_tz(tz.unwrap_or(window.tz))?
                    .timestamp()
            }
            (None, None) => reading(at, window)?,
        })
    };
    let rewrite = |at: &mut PartialDateTime, name: Option<&str>| {
        let is_own = name.is_some_and(|name| own.contains_key(name)) && !at.has_zone();
        // Without a series to follow, only times in the file's own zones need help.
        if !at.has_time() || (home.is_none() && !is_own) {
            return Some(());
        }
        let instant = instant(at, name)?;
        *at = match &home {
            // The rule makes this time too, whether or not a clock shows it on that day.
            Some(home) if is_own && name == Some(&*home.name) => {
                clock(at.to_date_time()?.date_time)
            }
            Some(home) => clock(home.local(instant)),
            None => PartialDateTime {
                tz_hour: Some(0),
                tz_minute: Some(0),
                ..clock(Offset::UTC.to_datetime(instant))
            },
        };
        Some(())
    };
    for part in &mut calendar.components {
        if part.component_type == ICalendarComponentType::VEvent {
            if home.is_some() {
                end_after_its_length(part, &instant);
            }
            for entry in &mut part.entries {
                rewrite_entry(entry, &own, home.is_some(), &rewrite).ok_or(Unreadable)?;
            }
        }
    }
    Ok(home.map(|home| home.zone))
}

/// The zone of the file that its series follows.
struct Home {
    name: String,
    zone: Zone,
    /// What a clock shows when a day of the series starts.
    time: Time,
}

impl Home {
    /// What the clocks show at an instant. A time that a clock skips becomes the time of the
    /// series, by which its rule names that day.
    fn local(&self, at: Timestamp) -> DateTime {
        let shown = self.zone.local(at);
        let usual = shown.date().to_datetime(self.time);
        if self.zone.instant(usual) == at {
            usual
        } else {
            shown
        }
    }
}

/// Clock times cannot tell how long an event lasts when the clocks change in between.
fn end_after_its_length(
    part: &mut ICalendarComponent,
    instant: &impl Fn(&PartialDateTime, Option<&str>) -> Option<Timestamp>,
) {
    let length = || {
        let first = part.property(&ICalendarProperty::Dtstart)?;
        let last = part.property(&ICalendarProperty::Dtend)?;
        let start = value(part, &ICalendarProperty::Dtstart).filter(|at| at.has_time())?;
        let end = value(part, &ICalendarProperty::Dtend).filter(|at| at.has_time())?;
        let start = instant(start, first.tz_id())?;
        let end = instant(end, last.tz_id().or(first.tz_id()))?;
        u32::try_from(start.duration_until(end).as_secs().max(0)).ok()
    };
    let Some(seconds) = length() else {
        return;
    };
    for entry in &mut part.entries {
        if entry.name == ICalendarProperty::Dtend {
            entry.name = ICalendarProperty::Duration;
            entry.params.clear();
            entry.values = vec![ICalendarValue::Duration(ICalendarDuration {
                neg: false,
                weeks: 0,
                days: 0,
                hours: 0,
                minutes: 0,
                seconds,
            })];
        }
    }
}

fn rewrite_entry(
    entry: &mut ICalendarEntry,
    own: &HashMap<String, Zone>,
    all: bool,
    rewrite: &impl Fn(&mut PartialDateTime, Option<&str>) -> Option<()>,
) -> Option<()> {
    let name = entry.tz_id().map(str::to_owned);
    let name = name.as_deref();
    for value in &mut entry.values {
        match value {
            ICalendarValue::PartialDateTime(at) => rewrite(at, name)?,
            ICalendarValue::Period(ICalendarPeriod::Range { start, end }) => {
                rewrite(start, name)?;
                rewrite(end, name)?;
            }
            ICalendarValue::Period(ICalendarPeriod::Duration { start, .. }) => {
                rewrite(start, name)?;
            }
            ICalendarValue::RecurrenceRule(rule) => {
                if let Some(until) = rule.until.as_mut().filter(|until| until.has_zone()) {
                    rewrite(until, None)?;
                }
            }
            _ => {}
        }
    }
    if all || name.is_some_and(|name| own.contains_key(name)) {
        entry
            .params
            .retain(|param| param.name != ICalendarParameterName::Tzid);
    }
    Some(())
}

fn value<'a>(
    part: &'a ICalendarComponent,
    name: &ICalendarProperty,
) -> Option<&'a PartialDateTime> {
    match part.property(name)?.values.first()? {
        ICalendarValue::PartialDateTime(value) => Some(value),
        _ => None,
    }
}

fn offset(part: &ICalendarComponent, name: &ICalendarProperty) -> Option<Offset> {
    let value = value(part, name)?;
    let seconds = i32::from(value.tz_hour?) * 3_600 + i32::from(value.tz_minute.unwrap_or(0)) * 60;
    Offset::from_seconds(if value.tz_minus { -seconds } else { seconds }).ok()
}

/// The instant of a time with its own offset, or by the clocks of the window's zone.
pub(crate) fn reading(at: &PartialDateTime, window: &Window) -> Option<Timestamp> {
    Some(at.to_date_time_with_tz(window.tz)?.timestamp())
}

fn clock(at: DateTime) -> PartialDateTime {
    PartialDateTime {
        year: u16::try_from(at.year()).ok(),
        month: u8::try_from(at.month()).ok(),
        day: u8::try_from(at.day()).ok(),
        hour: u8::try_from(at.hour()).ok(),
        minute: u8::try_from(at.minute()).ok(),
        second: u8::try_from(at.second()).ok(),
        ..PartialDateTime::default()
    }
}
