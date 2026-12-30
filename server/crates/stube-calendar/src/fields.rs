//! The fields of an event as REST and MCP name them.
use http::StatusCode;
use serde::{Deserialize, Deserializer, Serialize};
use stube_ical::{
    Change, Date, End, Fault, Fields, Frequency, Point, Refusal, Reminder, Repeat, Rule,
    WantedReminder, Weekday, day,
};
use stube_sdk::{
    CoreProblem, FieldError, Problem,
    openapi::{
        PartialSchema as _,
        openapi::{RefOr, schema::Schema},
    },
};
use utoipa::ToSchema;

/// When an event starts or ends: `date` for an all-day event, else `date_time` with the
/// time zone whose clocks show it.
#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalendarMoment {
    /// As in 2027-03-21. The end of an all-day event is the day after its last one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    /// As in 2027-03-21T09:00:00, without an offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    date_time: Option<String>,
    /// An IANA name, as in Europe/Berlin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    time_zone: Option<String>,
}

/// How often an event repeats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
    /// By a rule that these fields cannot say. It is kept until another one replaces it.
    Custom,
}

/// A day of the week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarWeekday {
    Mo,
    Tu,
    We,
    Th,
    Fr,
    Sa,
    Su,
}

const WEEK: [(CalendarWeekday, Weekday); 7] = [
    (CalendarWeekday::Mo, Weekday::Monday),
    (CalendarWeekday::Tu, Weekday::Tuesday),
    (CalendarWeekday::We, Weekday::Wednesday),
    (CalendarWeekday::Th, Weekday::Thursday),
    (CalendarWeekday::Fr, Weekday::Friday),
    (CalendarWeekday::Sa, Weekday::Saturday),
    (CalendarWeekday::Su, Weekday::Sunday),
];

const fn every_one() -> u16 {
    1
}

/// How an event repeats. Without `until` and `count` it goes on.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalendarRepeat {
    frequency: CalendarFrequency,
    /// 2 for every other week.
    #[serde(default = "every_one")]
    #[schema(minimum = 1, maximum = 999, default = 1)]
    interval: u16,
    /// The days of a weekly event, the one it starts on among them. That one alone when
    /// left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    weekdays: Vec<CalendarWeekday>,
    /// The last date on which it can happen, as in 2027-06-30.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<String>,
    /// How many days it has in all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 1, maximum = 9999)]
    count: Option<u32>,
}

/// When phones and computers that have the calendar ring for an event. Stube itself does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalendarReminder {
    /// Its place in the event, to keep it or give it another time. Leave it out for a new one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) id: Option<u32>,
    /// 10 for 10 minutes before the start, and 0 for the start. An all-day event starts at
    /// midnight: -540 is 9:00 on its first day, and 900 is 9:00 the day before. Null for one
    /// that another app set in a way that this cannot say. A kept one needs only its `id`.
    #[serde(default)]
    #[schema(minimum = -1439, maximum = 40320)]
    pub(crate) minutes_before_start: Option<i32>,
}

impl CalendarReminder {
    pub(crate) fn wanted(list: &[Self]) -> Vec<WantedReminder> {
        list.iter()
            .map(|one| WantedReminder {
                // One that is out of reach is none that the event has.
                id: one.id.map(|id| usize::try_from(id).unwrap_or(usize::MAX)),
                minutes_before_start: one.minutes_before_start,
            })
            .collect()
    }
}

impl From<&Reminder> for CalendarReminder {
    fn from(reminder: &Reminder) -> Self {
        Self {
            id: u32::try_from(reminder.id).ok(),
            minutes_before_start: reminder.minutes_before_start,
        }
    }
}

/// What a person can say about an event.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalendarEventFields {
    /// The global ID of its calendar, from `GET /calendars`.
    pub(crate) calendar: String,
    /// 1 to 255 characters.
    title: String,
    pub(crate) start: CalendarMoment,
    end: CalendarMoment,
    /// Null for an event that happens once.
    #[schema(required)]
    #[serde(default)]
    repeat: Option<CalendarRepeat>,
    #[schema(required)]
    #[serde(default)]
    location: Option<String>,
    #[schema(required)]
    #[serde(default)]
    notes: Option<String>,
    /// At most 5 new ones, no two at the same time. Missing when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) reminders: Vec<CalendarReminder>,
}

/// What to change about an event. What is left out stays as it is.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields, default)]
#[expect(
    clippy::option_option,
    reason = "null empties a field, and leaving it out keeps it"
)]
pub(crate) struct CalendarEventChange {
    /// One day of a repeating event, as `GET /occurrences` names it. The whole event when
    /// left out.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = String, required = false)]
    pub(crate) recurrence_id: Option<String>,
    /// This day and all following ones, beside `recurrence_id`. The event then ends before that
    /// day, and a new event with its own ID goes on from there. Its reminders and its days that
    /// were changed one by one go along. On the first day it is the whole event.
    pub(crate) and_following: bool,
    /// Allows a new start or repeat although days that were changed, left out or added
    /// one by one are lost.
    pub(crate) discard_changed_days: bool,
    /// 1 to 255 characters.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = String, required = false)]
    title: Option<String>,
    #[serde(deserialize_with = "present")]
    #[schema(value_type = CalendarMoment, required = false)]
    pub(crate) start: Option<CalendarMoment>,
    /// Stays as it is when only `start` is given.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = CalendarMoment, required = false)]
    end: Option<CalendarMoment>,
    /// Null to stop repeating. Not for one day.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = Option<CalendarRepeat>, required = false)]
    repeat: Option<Option<CalendarRepeat>>,
    /// Null to leave it empty.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = Option<String>, required = false)]
    location: Option<Option<String>>,
    /// Null to leave it empty.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = Option<String>, required = false)]
    notes: Option<Option<String>>,
    /// All reminders that it shall have. One with only its `id` stays, and one that is left
    /// out is removed. All stay when the whole list is left out. A reminder after the start
    /// needs another time when an all-day event gets a time.
    #[serde(deserialize_with = "present")]
    #[schema(value_type = Vec<CalendarReminder>, required = false)]
    pub(crate) reminders: Option<Vec<CalendarReminder>>,
}

/// Tells null from a field that is left out.
pub(crate) fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

impl CalendarEventChange {
    pub(crate) fn read(&self) -> Result<Change, Problem> {
        let moment = |moment: &Option<CalendarMoment>, field| {
            moment.as_ref().map(|at| at.read(field)).transpose()
        };
        let text = |text: &Option<Option<String>>| text.as_ref().map(|text| filled(text.as_ref()));
        Ok(Change {
            title: self.title.as_ref().map(|title| title.trim().to_owned()),
            start: moment(&self.start, "start")?,
            end: moment(&self.end, "end")?,
            repeat: match &self.repeat {
                None => None,
                Some(None) => Some(Repeat::Never),
                Some(Some(repeat)) => Some(repeat.read()?),
            },
            location: text(&self.location),
            notes: text(&self.notes),
            reminders: self.reminders.as_deref().map(CalendarReminder::wanted),
            discard_changed_days: self.discard_changed_days,
        })
    }
}

/// Why an event stays as it is.
pub(crate) fn refusal(refusal: Refusal) -> Problem {
    match refusal {
        Refusal::Fields(found) => faults(found),
        Refusal::NoSuchDay => Problem::core(CoreProblem::NotFound),
        Refusal::TooLarge => Problem::core(CoreProblem::PayloadTooLarge),
        Refusal::ChangedDays(count) => Problem::module(
            "calendar",
            "changed-days",
            StatusCode::CONFLICT,
            "Changed days would be lost",
        )
        .with_detail("Days that were changed, left out or added one by one do not fit the new start or repeat. Send discard_changed_days true to lose them.")
        .with_extension("changed_days", count),
        Refusal::Unreadable => Problem::validation([FieldError::new(
            "",
            "This event has no form that these fields can change. Name one of its days, or replace it as iCalendar text.",
        )]),
    }
}

/// The schemas that `CalendarEventFields` needs, by name.
pub(crate) fn schemas() -> [(&'static str, RefOr<Schema>); 6] {
    [
        ("CalendarEventFields", CalendarEventFields::schema()),
        ("CalendarMoment", CalendarMoment::schema()),
        ("CalendarRepeat", CalendarRepeat::schema()),
        ("CalendarReminder", CalendarReminder::schema()),
        ("CalendarFrequency", CalendarFrequency::schema()),
        ("CalendarWeekday", CalendarWeekday::schema()),
    ]
}

pub(crate) fn invalid(field: &str, detail: &str) -> Problem {
    refused(vec![FieldError::new(format!("/{field}"), detail)])
}

fn refused(errors: Vec<FieldError>) -> Problem {
    Problem::validation(errors)
}

pub(crate) fn faults(faults: Vec<Fault>) -> Problem {
    refused(
        faults
            .into_iter()
            .map(|fault| FieldError::new(format!("/{}", fault.field), fault.detail))
            .collect(),
    )
}

impl CalendarMoment {
    pub(crate) fn read(&self, field: &str) -> Result<Point, Problem> {
        match (&self.date, &self.date_time, &self.time_zone) {
            (Some(date), None, None) => Point::day(date),
            (None, Some(clock), zone) => Point::time(clock, zone.as_deref()),
            _ => None,
        }
        .ok_or_else(|| {
            invalid(
                field,
                "Give a date as in 2027-03-21, or a date_time as in 2027-03-21T09:00:00 with its time_zone.",
            )
        })
    }
}

impl From<&Point> for CalendarMoment {
    fn from(point: &Point) -> Self {
        let text = Some(point.text());
        match point {
            Point::Day(_) => Self {
                date: text,
                ..Self::default()
            },
            Point::Time(_, zone) => Self {
                date_time: text,
                time_zone: zone.clone(),
                ..Self::default()
            },
        }
    }
}

impl CalendarRepeat {
    fn read(&self) -> Result<Repeat, Problem> {
        let frequency = match self.frequency {
            CalendarFrequency::Daily => Frequency::Daily,
            CalendarFrequency::Weekly => Frequency::Weekly,
            CalendarFrequency::Monthly => Frequency::Monthly,
            CalendarFrequency::Yearly => Frequency::Yearly,
            CalendarFrequency::Custom => return Ok(Repeat::Custom),
        };
        let last = |text: &String| -> Result<Date, Problem> {
            day(text).ok_or_else(|| invalid("repeat/until", "Give a date as in 2027-06-30."))
        };
        Ok(Repeat::By(Rule {
            frequency,
            interval: self.interval,
            weekdays: WEEK
                .iter()
                .filter(|(day, _)| self.weekdays.contains(day))
                .map(|(_, day)| *day)
                .collect(),
            end: match (&self.until, self.count) {
                (None, None) => End::Never,
                (Some(until), None) => End::On(last(until)?),
                (None, Some(count)) => End::After(count),
                (Some(_), Some(_)) => {
                    return Err(invalid("repeat/count", "Give either until or count."));
                }
            },
        }))
    }

    fn of(repeat: &Repeat) -> Option<Self> {
        let rule = match repeat {
            Repeat::Never => return None,
            Repeat::Custom => {
                return Some(Self {
                    frequency: CalendarFrequency::Custom,
                    interval: 1,
                    weekdays: Vec::new(),
                    until: None,
                    count: None,
                });
            }
            Repeat::By(rule) => rule,
        };
        Some(Self {
            frequency: match rule.frequency {
                Frequency::Daily => CalendarFrequency::Daily,
                Frequency::Weekly => CalendarFrequency::Weekly,
                Frequency::Monthly => CalendarFrequency::Monthly,
                Frequency::Yearly => CalendarFrequency::Yearly,
            },
            interval: rule.interval,
            weekdays: WEEK
                .iter()
                .filter(|(_, day)| rule.weekdays.contains(day))
                .map(|(day, _)| *day)
                .collect(),
            until: match rule.end {
                End::On(last) => Some(last.to_string()),
                _ => None,
            },
            count: match rule.end {
                End::After(count) => Some(count),
                _ => None,
            },
        })
    }
}

/// Text without the space around it, or nothing.
fn filled(text: Option<&String>) -> Option<String> {
    text.map(|text| text.trim())
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

impl CalendarEventFields {
    pub(crate) fn read(&self) -> Result<Fields, Problem> {
        Ok(Fields {
            title: self.title.trim().to_owned(),
            start: self.start.read("start")?,
            end: self.end.read("end")?,
            repeat: self
                .repeat
                .as_ref()
                .map_or(Ok(Repeat::Never), CalendarRepeat::read)?,
            location: filled(self.location.as_ref()),
            notes: filled(self.notes.as_ref()),
        })
    }

    pub(crate) fn of(calendar: String, fields: &Fields, reminders: &[Reminder]) -> Self {
        Self {
            calendar,
            title: fields.title.clone(),
            start: (&fields.start).into(),
            end: (&fields.end).into(),
            repeat: CalendarRepeat::of(&fields.repeat),
            location: fields.location.clone(),
            notes: fields.notes.clone(),
            reminders: reminders.iter().map(Into::into).collect(),
        }
    }
}
