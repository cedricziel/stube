//! Changing or deleting a series from one of its days on. It ends before that day, and a copy
//! of it goes on from there.
use super::{
    Alarm, Change, Day, Details, Edits, File, LISTS, Moment, ONE_DAY, Part, RULES, Refusal, TIMES,
    Timestamp, Window, budget, change, details, guarded, has_days,
};
use crate::{
    MAX_BYTES,
    fields::{Fault, Point, fault, time_line, time_lines, until},
    occurrences,
    values::{listed, point},
};
use jiff::{SignedDuration, civil::Time};
use stube_content_lines::{Line, fold};

const NOT_FROM_HERE: Fault = fault(
    ONE_DAY,
    "This event cannot be changed or deleted from this day on. You can still change or delete only this day, or all days.",
);
/// How far around the day the two parts are compared with the series. A daily event has
/// fewer days in it than [`occurrences`] lists.
const NEAR: SignedDuration = SignedDuration::from_hours(24 * 732);
/// No clock is further from UTC.
const ZONES: SignedDuration = SignedDuration::from_hours(48);

/// A series after a change from one of its days on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Following {
    /// The series, which now ends before that day. `None` when no day is left before it: the
    /// change is then one of the whole series, which keeps its UID.
    pub ended: Option<String>,
    /// The event that has that day and all later ones.
    pub event: String,
}

/// The fields of a series as it goes on from one of its days, which [`occurrences`] named.
/// A repeat that ends after a number of times has the number that is left.
///
/// # Errors
/// [`Refusal::NoSuchDay`], or why the series cannot be split there.
pub fn details_following(source: &str, day: &str) -> Result<Details, Refusal> {
    guarded(|| {
        let split = File::read(source)?.split(day, "following", Timestamp::UNIX_EPOCH)?;
        details(split.as_ref().map_or(source, |split| &split.after), None)
    })
}

/// The event after a change to one of its days and all later ones. `uid` is that of the event
/// that begins there. On the first day, and when nothing changes, there is still one event.
///
/// # Errors
/// Says what to correct.
pub fn change_following(
    source: &str,
    day: &str,
    uid: &str,
    now: Timestamp,
    wanted: &Change,
) -> Result<Following, Refusal> {
    guarded(|| {
        let whole = |event| Following { ended: None, event };
        let Some(split) = File::read(source)?.split(day, uid, now)? else {
            return change(source, None, now, wanted).map(whole);
        };
        let event = change(&split.after, None, now, wanted)?;
        if event == split.after {
            return Ok(whole(source.to_owned()));
        }
        Ok(Following {
            ended: split.before,
            event,
        })
    })
}

/// The event without one of its days and all later ones, or `None` when it has no other.
///
/// # Errors
/// Says why the days cannot be deleted.
pub fn delete_following(
    source: &str,
    day: &str,
    now: Timestamp,
) -> Result<Option<String>, Refusal> {
    guarded(|| {
        let split = File::read(source)?.split(day, "following", now)?;
        Ok(split.and_then(|split| split.before))
    })
}

struct Split {
    /// `None` when it has no day.
    before: Option<String>,
    after: String,
}

/// The day at which a series is split.
struct Cut<'a> {
    name: &'a str,
    /// As the rule has it, also when it was changed alone.
    day: Day,
    /// When it starts.
    at: Timestamp,
    /// The main part of the series.
    main: usize,
    /// How the rule ends in the first part, and in the second when that is not as before.
    ends: (String, Option<String>),
}

/// One day of a rule: its name, start and end.
type RuleDay = (String, Moment, Moment);

impl File<'_> {
    /// The series before a day, and from that day on. `None` for its first day.
    fn split(&self, name: &str, uid: &str, now: Timestamp) -> Result<Option<Split>, Refusal> {
        // Whether the event has this day at all comes first.
        self.day(name)?;
        let main = self.main.ok_or(NOT_FROM_HERE)?;
        let rule = self.only_rule(main)?;
        let plain = self.rule_alone(main);
        let plain = File::read(&plain)?;
        let day = plain.day(name).map_err(|_| NOT_FROM_HERE)?;
        let start = self.parts[main].first("DTSTART").and_then(point);
        let start = start.ok_or(Refusal::Unreadable)?;
        if day.original == start {
            return Ok(None);
        }
        let clocks = |point: &Point| match point {
            Point::Day(_) => None,
            Point::Time(_, zone) => Some(zone.clone()),
        };
        if clocks(&day.original) != clocks(&start) {
            return Err(NOT_FROM_HERE.into());
        }
        let instant = |point| self.instant(point, Time::midnight()).ok_or(NOT_FROM_HERE);
        let (first, at) = (instant(&start)?, instant(&day.original)?);
        let ends = if let Some(times) = number_of_times(rule)? {
            let days = plain.rule_days(first, first, at).ok_or(NOT_FROM_HERE)?;
            let before = days.iter().filter(|(known, ..)| known.as_str() < name);
            let before = u32::try_from(before.count()).map_err(|_| NOT_FROM_HERE)?;
            let left = times.checked_sub(before).filter(|left| *left > 0);
            let left = left.ok_or(NOT_FROM_HERE)?;
            (format!("COUNT={before}"), Some(format!("COUNT={left}")))
        } else {
            let last = day.original.date().yesterday().map_err(|_| NOT_FROM_HERE)?;
            let last = until(last, &start, &|name| self.clock(name));
            (format!("UNTIL={last}"), None)
        };
        let cut = Cut {
            name,
            day,
            at,
            main,
            ends,
        };
        let before = self.before(&cut, rule, now)?;
        let is_left = has_days(&before);
        let after = self.after(&cut, rule, is_left.then_some(uid), now)?;

        // Rules can be written in many ways. No day may be lost or appear twice.
        let near = |file: &File<'_>| {
            let (from, to) = (at.checked_sub(NEAR).ok()?, at.checked_add(NEAR).ok()?);
            file.rule_days(first, from, to)
        };
        let mut both = Vec::new();
        for text in [&before, &after] {
            if text.len() > MAX_BYTES {
                return Err(Refusal::TooLarge);
            }
            let file = File::read(text)?;
            let alone = file.rule_alone(file.main.ok_or(Refusal::Unreadable)?);
            both.extend(near(&File::read(&alone)?).ok_or(NOT_FROM_HERE)?);
        }
        if near(&plain).as_ref() != Some(&both) {
            return Err(NOT_FROM_HERE.into());
        }
        Ok(Some(Split {
            before: is_left.then_some(before),
            after,
        }))
    }

    /// The rule of a series that has exactly one, and no change from some day on.
    fn only_rule(&self, main: usize) -> Result<&Line<'_>, Refusal> {
        let part = &self.parts[main];
        let mut rules = RULES.iter().flat_map(|name| part.named(name));
        match (rules.next(), rules.next()) {
            (Some(rule), None)
                if rule.name().eq_ignore_ascii_case("RRULE")
                    && !self.parts.iter().any(Part::all_later_days) =>
            {
                Ok(rule)
            }
            _ => Err(NOT_FROM_HERE.into()),
        }
    }

    fn before(&self, cut: &Cut<'_>, rule: &Line<'_>, now: Timestamp) -> Result<String, Refusal> {
        let part = &self.parts[cut.main];
        let mut edits = Edits::default();
        self.keep(&mut edits, cut.main, &|day| day < cut.name)
            .ok_or(NOT_FROM_HERE)?;
        edits.replace(rule.range.clone(), rule_ending(rule, &cut.ends.0));
        for alarm in &part.alarms {
            // An alarm at one moment rings for one of the two.
            if alarm.moment().is_some_and(|at| at >= cut.at) {
                edits.replace(alarm.range.clone(), String::new());
            }
        }
        edits.mark(part, now, true);
        Ok(edits.apply(self.source, 0..self.source.len()))
    }

    /// From the day on: as an event of its own, or without a `uid` as the same one.
    fn after(
        &self,
        cut: &Cut<'_>,
        rule: &Line<'_>,
        uid: Option<&str>,
        now: Timestamp,
    ) -> Result<String, Refusal> {
        let part = &self.parts[cut.main];
        let day = &cut.day;
        let mut edits = Edits::default();
        let kept = self
            .keep(&mut edits, cut.main, &|day| day >= cut.name)
            .ok_or(NOT_FROM_HERE)?;
        for point in [&day.original, &day.end] {
            self.define_zone(&mut edits, point)
                .map_err(|_| NOT_FROM_HERE)?;
        }
        let times = match &day.length {
            Some(length) => vec![time_line("DTSTART", &day.original), length.clone()],
            None => time_lines(&day.original, &day.end),
        };
        edits.write(part, &TIMES, &times);
        if let Some(end) = &cut.ends.1 {
            edits.replace(rule.range.clone(), rule_ending(rule, end));
        }
        for alarm in &part.alarms {
            if alarm.moment().is_some_and(|at| at < cut.at) {
                edits.replace(alarm.range.clone(), String::new());
            }
        }
        edits.mark(part, now, uid.is_none());
        if let Some(uid) = uid {
            for part in kept {
                edits.name_anew(&self.parts[part], uid, now);
            }
        }
        Ok(edits.apply(self.source, 0..self.source.len()))
    }

    /// Removes the changed, left-out and added days that are not `wanted` by their original
    /// date. Returns the parts that stay. `None` when a day cannot be read.
    fn keep(
        &self,
        edits: &mut Edits,
        main: usize,
        wanted: &dyn Fn(&str) -> bool,
    ) -> Option<Vec<usize>> {
        let series = &self.parts[main];
        let mut kept = vec![main];
        for (index, part) in self.parts.iter().enumerate() {
            if index == main {
                continue;
            }
            if wanted(&self.name(part)?.0) {
                kept.push(index);
            } else {
                edits.replace(part.range.clone(), String::new());
            }
        }
        for line in LISTS.iter().flat_map(|name| series.named(name)) {
            let value = line.value()?;
            let mut days = Vec::new();
            for day in value.split(',') {
                let (name, _) = self.name_of(listed(line, day)?, series)?;
                if wanted(&name) {
                    days.push(day);
                }
            }
            if days.len() < value.split(',').count() {
                let name = &line.text[..line.text.len() - value.len()];
                let left = match days.as_slice() {
                    [] => String::new(),
                    days => fold(&format!("{name}{}", days.join(","))),
                };
                edits.replace(line.range.clone(), left);
            }
        }
        Some(kept)
    }

    /// The series with its rule only: no day changed, left out or added.
    fn rule_alone(&self, main: usize) -> String {
        let mut edits = Edits::default();
        for (index, part) in self.parts.iter().enumerate() {
            if index != main {
                edits.replace(part.range.clone(), String::new());
            }
        }
        for name in LISTS {
            edits.remove(&self.parts[main], name);
        }
        edits.apply(self.source, 0..self.source.len())
    }

    /// The days of a series between two instants, in order, but none long before its `first`.
    /// `None` when there are too many.
    fn rule_days(&self, first: Timestamp, from: Timestamp, to: Timestamp) -> Option<Vec<RuleDay>> {
        let from = from.max(first).checked_sub(ZONES).ok()?;
        let window = Window::around(from, to.checked_add(ZONES).ok()?)?;
        let mut days = Vec::new();
        for day in occurrences(self.source, &window, &budget())? {
            if day.too_often {
                return None;
            }
            days.push((day.recurrence_id?, day.start, day.end));
        }
        days.sort_by(|a, b| a.0.cmp(&b.0));
        Some(days)
    }
}

/// How often a rule repeats, when it ends after a number of times.
fn number_of_times(rule: &Line<'_>) -> Result<Option<u32>, Fault> {
    let named = |wanted: &str| {
        let parts = rule.value().unwrap_or_default().split(';');
        parts
            .filter_map(|part| part.split_once('='))
            .filter(|(name, _)| name.trim().eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.trim().to_owned())
            .collect::<Vec<_>>()
    };
    match named("COUNT").as_slice() {
        [] => Ok(None),
        [count] if named("UNTIL").is_empty() => count.parse().map(Some).map_err(|_| NOT_FROM_HERE),
        _ => Err(NOT_FROM_HERE),
    }
}

/// The line of a rule with another end.
fn rule_ending(rule: &Line<'_>, end: &str) -> String {
    let value = rule.value().unwrap_or_default();
    let name = &rule.text[..rule.text.len() - value.len()];
    let kept = value.trim().split(';').filter(|part| {
        let name = part.split('=').next().unwrap_or_default().trim();
        !part.is_empty()
            && !["COUNT", "UNTIL"]
                .iter()
                .any(|end| name.eq_ignore_ascii_case(end))
    });
    let parts: Vec<_> = kept.chain([end]).collect();
    fold(&format!("{name}{}", parts.join(";")))
}

impl Edits {
    /// Makes a copy an event of its own.
    fn name_anew(&mut self, part: &Part<'_>, uid: &str, now: Timestamp) {
        self.write(part, &["UID"], &[format!("UID:{uid}")]);
        if part.first("CREATED").is_some() {
            let now = now.strftime("%Y%m%dT%H%M%SZ");
            self.write(part, &["CREATED"], &[format!("CREATED:{now}")]);
        }
        self.remove(part, "SEQUENCE");
        for line in part.alarms.iter().flat_map(Alarm::identifiers) {
            self.replace(line, String::new());
        }
    }
}
