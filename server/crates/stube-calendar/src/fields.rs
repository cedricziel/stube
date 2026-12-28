//! The fields of an event as REST and MCP name them.
use serde::{Deserialize, Serialize};
use stube_ical::{Date, End, Fault, Fields, Frequency, Point, Repeat, Rule, Weekday, day};
use stube_sdk::{
    FieldError, Problem,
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

/// What a person can say about an event.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct CalendarEventFields {
    /// The global ID of its calendar, from `GET /calendars`.
    pub(crate) calendar: String,
    /// 1 to 255 characters.
    title: String,
    start: CalendarMoment,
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
}

/// The schemas that `CalendarEventFields` needs, by name.
pub(crate) fn schemas() -> [(&'static str, RefOr<Schema>); 5] {
    [
        ("CalendarEventFields", CalendarEventFields::schema()),
        ("CalendarMoment", CalendarMoment::schema()),
        ("CalendarRepeat", CalendarRepeat::schema()),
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
    fn read(&self, field: &str) -> Result<Point, Problem> {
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

    pub(crate) fn of(calendar: String, fields: &Fields) -> Self {
        Self {
            calendar,
            title: fields.title.clone(),
            start: (&fields.start).into(),
            end: (&fields.end).into(),
            repeat: CalendarRepeat::of(&fields.repeat),
            location: fields.location.clone(),
            notes: fields.notes.clone(),
        }
    }
}
