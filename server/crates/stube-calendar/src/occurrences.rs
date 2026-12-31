//! Which events happen in a time range, and on which days.
use crate::{
    Place, Store,
    birthdays::{self, CalendarBirthday},
    database_error, postgres_seconds,
};
use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use futures_util::TryStreamExt as _;
use http::Method;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use stube_ical::{Budget, Occurrence, Window};
use stube_sdk::{
    CoreProblem, DatedObject, FieldError, ModuleCtx, Principal, Problem, RouteSpec,
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Content, Ref, Required, Response as ApiResponse,
            path::{OperationBuilder, ParameterIn},
            schema::{ObjectBuilder, Schema, Type},
        },
    },
    page::{PageRequest, query_fingerprint},
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/occurrences";
const OP: &str = "occurrences";
/// Events go to a blocking thread in groups, so that none waits for all the text.
const GROUP_BYTES: usize = 1 << 20;
const GROUP_EVENTS: usize = 100;
/// More days than this are not useful in one answer, and have to stay in memory.
const MAX_FOUND: usize = 20_000;

/// A stored event as a range query sees it.
#[derive(sqlx::FromRow)]
pub(crate) struct Stored {
    pub(crate) id: Uuid,
    calendar_id: Option<Uuid>,
    etag: Uuid,
    pub(crate) payload: String,
}

/// What a range query found before it finished or ran out of budget.
pub(crate) struct Scan<T> {
    pub(crate) found: Vec<T>,
    /// The last event that was read when others are left.
    pub(crate) stopped_after: Option<Uuid>,
}

/// The work that one answer may cost.
pub(crate) fn budget() -> Budget {
    Budget::new(Duration::from_secs(2), 64 << 20)
}

impl Store {
    /// Reads every event of these calendars that can happen in the window, away from the
    /// request threads.
    pub(crate) async fn scan<T: Send + 'static>(
        &mut self,
        places: &[Place],
        window: &Window,
        mut budget: Budget,
        read: fn(&Stored, &Window, &Budget) -> Vec<T>,
    ) -> Result<Scan<T>, Problem> {
        let (from, to) = window.seconds();
        let mut rows = sqlx::query_as::<_, Stored>(
            "SELECT id,calendar_id,etag,payload FROM events
             WHERE household_id=$1 AND (calendar_id = ANY($4) OR ($5 AND calendar_id IS NULL))
               AND (NOT indexed OR first_start IS NULL
               OR (first_start < to_timestamp($3)
                   AND (last_end IS NULL OR last_end > to_timestamp($2))))
             ORDER BY id",
        )
        .bind(self.tx.household().uuid())
        .bind(postgres_seconds(from))
        .bind(postgres_seconds(to))
        .bind(
            places
                .iter()
                .filter_map(|place| place.column())
                .collect::<Vec<_>>(),
        )
        .bind(places.iter().any(|place| place.column().is_none()))
        .fetch(self.tx.conn());
        let mut found = Vec::new();
        let mut last = Uuid::nil();
        loop {
            let mut group = Vec::new();
            let mut bytes = 0;
            while bytes < GROUP_BYTES && group.len() < GROUP_EVENTS {
                let Some(row) = rows.try_next().await.map_err(database_error)? else {
                    break;
                };
                bytes += row.payload.len();
                group.push(row);
            }
            if group.is_empty() {
                return Ok(Scan {
                    found,
                    stopped_after: None,
                });
            }
            let window = window.clone();
            let complete;
            (found, last, budget, complete) = tokio::task::spawn_blocking(move || {
                for event in group {
                    if found.len() >= MAX_FOUND || !budget.take(&event.payload) {
                        return (found, last, budget, false);
                    }
                    found.extend(read(&event, &window, &budget));
                    last = event.id;
                }
                (found, last, budget, true)
            })
            .await
            .map_err(|_| Problem::core(CoreProblem::Internal))?;
            if !complete {
                return Ok(Scan {
                    found,
                    stopped_after: Some(last),
                });
            }
        }
    }
}

/// One day on which an event happens, or a birthday.
#[derive(Debug, Serialize, ToSchema)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts about one day, as the API names them"
)]
struct CalendarOccurrence {
    /// The event's global ID. All days of a series share it. For a birthday, the contact's.
    id: String,
    /// The global ID of its calendar.
    calendar: String,
    /// The revision to send in `If-Match`. For a birthday, the one of the contact.
    etag: String,
    title: String,
    #[schema(required)]
    place: Option<String>,
    /// A date for an all-day event, else a time with the offset in the requested zone.
    start: String,
    /// Not part of the event any more: for an all-day event, the day after its last.
    end: String,
    all_day: bool,
    /// Whether the event has other days.
    repeats: bool,
    /// Whether the series starts with this day. From there on, `and_following` is the whole
    /// event.
    first: bool,
    /// Whether this day differs from its series.
    changed: bool,
    /// Which day of the series this is. It stays the same when the day is moved.
    #[schema(required)]
    recurrence_id: Option<String>,
    /// The event repeats too often to list its days. This is its first one, which can be
    /// before the range.
    too_often: bool,
    /// Whether this day is cancelled. Only when true.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schema(required = false)]
    cancelled: bool,
    /// Only for the birthday of a contact, which is no event: it changes in the contact.
    #[serde(skip_serializing_if = "Option::is_none")]
    birthday: Option<CalendarBirthday>,
}

/// The days in a time range, in order of start.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarOccurrences {
    items: Vec<CalendarOccurrence>,
    #[schema(required)]
    next_cursor: Option<String>,
    /// Some events or birthdays are missing: the range needs too much work, or one cannot be
    /// read.
    incomplete: bool,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Selection {
    from: String,
    to: String,
    time_zone: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    calendar: Option<String>,
    /// Without the calendars that the caller hides.
    #[serde(
        default,
        deserialize_with = "flag",
        skip_serializing_if = "std::ops::Not::not"
    )]
    shown: bool,
    #[serde(flatten)]
    page: PageRequest,
}

/// True or false, which a query with flattened fields hands over as text.
fn flag<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        Flag(bool),
        Text(String),
    }
    match Raw::deserialize(from)? {
        Raw::Flag(flag) => Ok(flag),
        Raw::Text(text) => text
            .parse()
            .map_err(|_| serde::de::Error::custom("shown is true or false")),
    }
}

/// The place of a day between the others.
type Key = (i64, bool, Uuid, Option<String>);
/// A day, and the calendar as its row names it.
type Day = (Key, Option<Uuid>, CalendarOccurrence);

fn read(event: &Stored, window: &Window, budget: &Budget) -> Vec<Option<Day>> {
    let Some(days) = stube_ical::occurrences(&event.payload, window, budget) else {
        return vec![None];
    };
    days.into_iter()
        .map(|day| Some(describe(event, window, day)))
        .collect()
}

fn describe(event: &Stored, window: &Window, day: Occurrence) -> Day {
    let all_day = matches!(day.start, stube_ical::Moment::Day(_));
    let key = (
        day.at.as_millisecond(),
        !all_day,
        event.id,
        day.recurrence_id.clone(),
    );
    let occurrence = CalendarOccurrence {
        id: format!("stube:calendar:event:{}", event.id),
        calendar: String::new(),
        etag: format!("\"{}\"", event.etag),
        title: day.title,
        place: day.place,
        start: window.show(day.start),
        end: window.show(day.end),
        all_day,
        repeats: day.repeats,
        first: day.first,
        changed: day.changed,
        recurrence_id: day.recurrence_id,
        too_often: day.too_often,
        cancelled: day.cancelled,
        birthday: None,
    };
    (key, event.calendar_id, occurrence)
}

/// A birthday between the events.
fn birthday(
    day: &DatedObject,
    calendar: &str,
    window: &Window,
) -> Option<(Key, CalendarOccurrence)> {
    let date = day.date.to_string();
    let at = window.midnight(&date)?.as_millisecond();
    let key = (at, false, day.object.uuid(), Some(date.clone()));
    let occurrence = CalendarOccurrence {
        id: day.object.to_string(),
        calendar: calendar.to_owned(),
        etag: format!("\"{}\"", day.etag),
        title: day.title.clone(),
        place: None,
        start: date.clone(),
        end: day.date.next_day()?.to_string(),
        all_day: true,
        repeats: true,
        first: day.since == Some(day.date),
        changed: false,
        recurrence_id: Some(date),
        too_often: false,
        cancelled: false,
        birthday: Some(CalendarBirthday::of(day)),
    };
    Some((key, occurrence))
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

async fn occurrences(
    ctx: &ModuleCtx,
    principal: &Principal,
    query: &Selection,
) -> Result<CalendarOccurrences, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    let window = Window::days(&query.from, &query.to, &query.time_zone).ok_or_else(|| {
        invalid(&"from and to are dates, at most 400 days apart, and time_zone is an IANA name")
    })?;
    let mut entry = store.birthdays().await?;
    let only_birthdays = entry.is_some_and(|entry| query.calendar == Some(entry.global()));
    let mut places: Vec<_> = match &query.calendar {
        Some(_) if only_birthdays => Vec::new(),
        Some(calendar) => {
            entry = None;
            vec![store.named(calendar)?]
        }
        None => store.places().collect(),
    };
    if query.shown {
        let displays = store.displays().await?;
        // Named alone, it still has to be one that the caller has.
        entry = entry.filter(|entry| only_birthdays || !entry.display.hidden);
        places.retain(|place| !displays.get(&place.id()).is_some_and(|d| d.hidden));
    }
    let names: Vec<_> = places
        .iter()
        .map(|place| (place.column(), place.global()))
        .collect();
    let fingerprint = query_fingerprint(query)?;
    let after: Option<Key> = match &query.page.cursor {
        Some(cursor) => {
            let key = ctx.cursors().open(principal, OP, fingerprint, cursor)?;
            Some(serde_json::from_value(key).map_err(|e| invalid(&e))?)
        }
        None => None,
    };
    let scan = store.scan(&places, &window, budget(), read).await?;
    store.commit().await?;
    let mut incomplete = scan.stopped_after.is_some();
    let mut days: Vec<_> = scan
        .found
        .into_iter()
        .filter_map(|day| {
            incomplete |= day.is_none();
            let (key, calendar, mut day) = day?;
            if let Some((_, name)) = names.iter().find(|(column, _)| *column == calendar) {
                day.calendar.clone_from(name);
            }
            Some((key, day))
        })
        .collect();
    if let Some(entry) = entry {
        let (from, to) = (birthdays::day(&query.from), birthdays::day(&query.to));
        let range = from
            .zip(to)
            .ok_or_else(|| invalid(&"from and to are dates"))?;
        let left = MAX_FOUND.saturating_sub(days.len());
        match birthdays::read(ctx, principal, range.0..range.1, left).await? {
            Some(_) if query.shown && entry.display.hidden => {}
            Some(found) => {
                incomplete |= found.incomplete;
                let name = entry.global();
                let found = found.items.iter();
                days.extend(found.filter_map(|day| birthday(day, &name, &window)));
            }
            None if only_birthdays => return Err(Problem::core(CoreProblem::NotFound)),
            None => {}
        }
    }
    days.sort_by(|(a, ..), (b, ..)| a.cmp(b));
    let mut days = days
        .into_iter()
        .skip_while(|(key, ..)| after.as_ref().is_some_and(|after| key <= after));
    let limit = query.page.limit() as usize;
    let mut last = None;
    let items: Vec<_> = days
        .by_ref()
        .take(limit)
        .map(|(key, day)| {
            last = Some(key);
            day
        })
        .collect();
    let next_cursor = match (days.next(), last) {
        (Some(_), Some(last)) => {
            Some(
                ctx.cursors()
                    .seal(principal, OP, fingerprint, &json!(last))?,
            )
        }
        _ => None,
    };
    Ok(CalendarOccurrences {
        items,
        next_cursor,
        incomplete,
    })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<Selection>, QueryRejection>,
) -> Result<Json<CalendarOccurrences>, Problem> {
    // Access comes before the question, so that a guest learns nothing from errors.
    let query = match query {
        Ok(Query(query)) => query,
        Err(error) => {
            Store::open(&ctx, &p, false).await?;
            return Err(invalid(&error));
        }
    };
    occurrences(&ctx, &p, &query).await.map(Json)
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: Value,
) -> Result<Value, Problem> {
    let query = serde_json::from_value(args).map_err(|e| invalid(&e))?;
    Ok(json!(occurrences(ctx, principal, &query).await?))
}

pub(super) fn route() -> RouteSpec {
    let schemas = crate::api::components([
        ("CalendarOccurrence", CalendarOccurrence::schema()),
        ("CalendarOccurrences", CalendarOccurrences::schema()),
        ("CalendarBirthday", CalendarBirthday::schema()),
    ]);
    let mut response = ApiResponse::new("The days in order of start");
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("CalendarOccurrences"))).into(),
    );
    let mut operation = OperationBuilder::new()
        .operation_id(Some("listCalendarOccurrences"))
        .tag("calendar")
        .description(Some(
            "Each day on which an event of the caller's calendars happens, and the birthdays of the contacts that they can see. These need `contacts:read` as well. A cancelled day has cancelled true",
        ))
        .response("200", response);
    for (name, required, description) in [
        ("from", Required::True, "The first day, as in 2027-03-01"),
        (
            "to",
            Required::True,
            "The day after the last one, at most 400 days later",
        ),
        (
            "time_zone",
            Required::True,
            "The IANA time zone for days and all-day events",
        ),
        (
            "calendar",
            Required::False,
            "The global ID of one calendar. All that the caller can read when left out",
        ),
        (
            "shown",
            Required::False,
            "True to leave out the calendars that the caller hides",
        ),
        (
            "cursor",
            Required::False,
            "The next_cursor of the page before",
        ),
        (
            "limit",
            Required::False,
            "Days for each page, 50 by default, at most 200",
        ),
    ] {
        let mut parameter = crate::api::parameter(name, ParameterIn::Query, required);
        parameter.description = Some(description.into());
        let type_ = match name {
            "limit" => Type::Integer,
            "shown" => Type::Boolean,
            _ => Type::String,
        };
        let schema = ObjectBuilder::new().schema_type(type_).build();
        parameter.schema = Some(Schema::Object(schema).into());
        operation = operation.parameter(parameter);
    }
    RouteSpec::new(1, Method::GET, PATH, get(list), operation.build()).with_components(schemas)
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_occurrences",
        "List events by day",
        "List each day on which an event of the household or of the person's own calendars happens between two dates, in order of start, with title, place and times. Use this to answer what happens today, this week or this month. It also lists the birthdays of the contacts that the person can see, with birthday and the age when it is known. They change in Contacts, not here, and are missing when Contacts is off or you may not read contacts. A cancelled day stays in the list with cancelled true. When incomplete is true, some are missing.",
    ).title_in("de", "Termine nach Tagen auflisten")
    .input_schema(json!({"type":"object","properties":{
        "from":{"type":"string","description":"The first day, as in 2027-03-01"},
        "to":{"type":"string","description":"The day after the last one, at most 400 days later"},
        "time_zone":{"type":"string","description":"The person's IANA time zone, as in Europe/Berlin"},
        "calendar":{"type":"string","description":"The ID of one calendar from calendar_list_calendars. All when left out"},
        "shown":{"type":"boolean","description":"True to leave out the calendars that the person hides on their screens. Their events are listed when left out"},
        "cursor":{"type":"string"},
        "limit":{"type":"integer","minimum":1,"maximum":200}},
        "required":["from","to","time_zone"],"additionalProperties":false}))
    .output_schema(crate::api::inline(
        "CalendarOccurrences",
        &[
            ("CalendarOccurrences", CalendarOccurrences::schema()),
            ("CalendarOccurrence", CalendarOccurrence::schema()),
            ("CalendarBirthday", CalendarBirthday::schema()),
        ],
    ))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
