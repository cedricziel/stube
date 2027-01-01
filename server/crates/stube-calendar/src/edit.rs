//! An event as the fields of a form: reading, creating, changing and deleting it.
use crate::{
    Place, Store,
    api::{
        PATH, components, event_id, if_match, inline, invalid, json_body, missing, named,
        operation, parameter, respond, revision, revision_answer,
    },
    fields::{self, CalendarEventChange, CalendarEventFields, CalendarReminder, faults, refusal},
    reminders::{ALWAYS_ASKS, ALWAYS_ASKS_DE},
};
use axum::{
    Extension, Json,
    body::Bytes,
    extract::{Path, Query, State, rejection::QueryRejection},
    response::Response,
    routing::{delete, get, patch, post},
};
use http::{HeaderMap, Method};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use stube_ical::{
    Details, Refusal, Reminder, Timestamp, change, change_following, create, delete_day,
    delete_following, details, details_following,
};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta,
    RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            RefOr, Required, Response as ApiResponse,
            path::{OperationBuilder, Parameter, ParameterIn},
            schema::Schema,
        },
    },
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const EVENTS: &str = "/events";

/// An event as it is stored, and as a form shows it.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarEvent {
    /// The revision to send in `If-Match`.
    etag: String,
    /// The whole event as iCalendar text, also when one day was asked for.
    ical: String,
    /// Null for an event whose fields cannot be read. It can still be deleted.
    #[schema(required)]
    event: Option<CalendarEventFields>,
    /// Whether a calendar app rings for it, as `reminders` of the event says in full.
    has_reminder: bool,
}

/// Which day of a repeating event a request is about.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct OneDay {
    recurrence_id: Option<String>,
    #[serde(default)]
    and_following: bool,
}

/// How much of an event a request is about.
pub(crate) enum Days {
    All,
    Only(String),
    /// This day and all following ones.
    From(String),
}

impl Days {
    pub(crate) fn named(day: Option<String>, and_following: bool) -> Result<Self, Problem> {
        match (day, and_following) {
            (None, false) => Ok(Self::All),
            (Some(day), false) => Ok(Self::Only(day)),
            (Some(day), true) => Ok(Self::From(day)),
            (None, true) => Err(fields::invalid(
                "and_following",
                "Name the day in recurrence_id from which on it counts.",
            )),
        }
    }

    pub(crate) fn of(args: &Value) -> Result<Self, Problem> {
        let day = args["recurrence_id"].as_str().map(str::to_owned);
        Self::named(day, args["and_following"] == true)
    }

    pub(crate) fn details(&self, source: &str) -> Result<Details, Refusal> {
        match self {
            Self::All => details(source, None),
            Self::Only(day) => details(source, Some(day)),
            Self::From(day) => details_following(source, day),
        }
    }
}

/// An event after a change.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarSavedEvent {
    /// The event's global ID.
    id: String,
    /// The new revision, to send in `If-Match`.
    etag: String,
    event: CalendarEventFields,
    /// The event that ended, when this one is new and has its following days.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    ended: Option<CalendarEndedEvent>,
}

/// An event that now ends before a day from which on another one goes on.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarEndedEvent {
    /// The event's global ID.
    id: String,
    /// Its new revision, to send in `If-Match`.
    etag: String,
}

fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    let mut schemas = vec![
        ("CalendarSavedEvent", CalendarSavedEvent::schema()),
        ("CalendarEndedEvent", CalendarEndedEvent::schema()),
    ];
    schemas.extend(fields::schemas());
    schemas
}

/// Reads what a caller sent. The answer names no field, because the reader does not.
pub(crate) fn input<T: DeserializeOwned>(
    value: Result<T, serde_json::Error>,
) -> Result<T, Problem> {
    value.map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

/// Work on untrusted text, off the threads that answer requests.
async fn work<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Problem> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

async fn read(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    days: Days,
) -> Result<CalendarEvent, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    store.readable()?;
    let event = store.stored(id).await?.ok_or_else(missing)?;
    let calendar = store.place(event.calendar_id)?.global();
    let (tag, ical) = (event.etag, event.payload);
    store.commit().await?;
    let source = ical.clone();
    let found = match work(move || days.details(&source)).await? {
        Ok(found) => Some(found),
        Err(Refusal::NoSuchDay) => return Err(missing()),
        Err(_) => None,
    };
    Ok(CalendarEvent {
        etag: format!("\"{tag}\""),
        ical,
        has_reminder: found
            .as_ref()
            .is_some_and(|found| !found.reminders.is_empty()),
        event: found
            .map(|found| CalendarEventFields::of(calendar, &found.fields, &found.reminders)),
    })
}

/// The stored text of the revision that the caller has seen and may change. The statement that changes
/// it compares the revision again.
pub(crate) async fn seen(
    store: &mut Store,
    id: Uuid,
    expected: Uuid,
) -> Result<(Place, String), Problem> {
    let event = store
        .stored(id)
        .await?
        .ok_or_else(|| store.refusal(missing()))?;
    let place = store.place(event.calendar_id)?.editable()?;
    if event.etag != expected {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    Ok((place, event.payload))
}

async fn update(
    store: &mut Store,
    (id, expected): (Uuid, Uuid),
    wanted: CalendarEventChange,
) -> Result<CalendarSavedEvent, Problem> {
    let edit = wanted.read()?;
    let days = Days::named(wanted.recurrence_id, wanted.and_following)?;
    let (place, source) = seen(store, id, expected).await?;
    let new = Uuid::now_v7();
    if let Days::From(_) = &days {
        // Before any event is written, in the order of an import.
        store.lock(place).await?;
    }
    let (ended, source, found) = work(move || {
        let now = Timestamp::now();
        let (ended, changed) = match &days {
            Days::All => (None, change(&source, None, now, &edit)?),
            Days::Only(day) => (None, change(&source, Some(day), now, &edit)?),
            Days::From(day) => {
                let split = change_following(&source, day, &new.to_string(), now, &edit)?;
                (split.ended, split.event)
            }
        };
        let found = match &days {
            Days::Only(day) => details(&changed, Some(day)),
            Days::All | Days::From(_) => details(&changed, None),
        }?;
        Ok((ended, changed, found))
    })
    .await?
    .map_err(refusal)?;
    let global = |id| format!("stube:calendar:event:{id}");
    let (id, tag, ended) = if let Some(ended) = ended {
        let old = store.put(place, id, Some(expected), &ended).await?;
        let ended = CalendarEndedEvent {
            id: global(id),
            etag: format!("\"{old}\""),
        };
        let tag = store.put(place, new, None, &source).await?;
        (new, tag, Some(ended))
    } else {
        let tag = store.put(place, id, Some(expected), &source).await?;
        (id, tag, None)
    };
    Ok(CalendarSavedEvent {
        id: global(id),
        etag: format!("\"{tag}\""),
        event: CalendarEventFields::of(place.global(), &found.fields, &found.reminders),
        ended,
    })
}

/// Deletes an event or some of its days. Returns the revision of what is left.
async fn delete_event(
    store: &mut Store,
    (id, expected): (Uuid, Uuid),
    days: Days,
) -> Result<Option<String>, Problem> {
    if !matches!(days, Days::All) {
        let (place, source) = seen(store, id, expected).await?;
        let left = work(move || match days {
            Days::All => Ok(None),
            Days::Only(day) => delete_day(&source, &day, Timestamp::now()),
            Days::From(day) => delete_following(&source, &day, Timestamp::now()),
        })
        .await?
        .map_err(|refused| store.refusal(refusal(refused)))?;
        if let Some(left) = left {
            let tag = store.put(place, id, Some(expected), &left).await?;
            return Ok(Some(format!("\"{tag}\"")));
        }
    }
    store.delete(id, expected).await?;
    Ok(None)
}

async fn add(
    store: &mut Store,
    place: Place,
    input: &CalendarEventFields,
) -> Result<CalendarSavedEvent, Problem> {
    let id = Uuid::now_v7();
    let fields = input.read()?;
    let wanted = CalendarReminder::wanted(&input.reminders);
    let source = create(&id.to_string(), Timestamp::now(), &fields, &wanted).map_err(faults)?;
    let reminders: Vec<_> = wanted
        .iter()
        .enumerate()
        .map(|(id, one)| Reminder {
            id,
            minutes_before_start: one.minutes_before_start,
        })
        .collect();
    let tag = store.put(place, id, None, &source).await?;
    Ok(CalendarSavedEvent {
        id: format!("stube:calendar:event:{id}"),
        etag: format!("\"{tag}\""),
        event: CalendarEventFields::of(place.global(), &fields, &reminders),
        ended: None,
    })
}

async fn create_event(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut store = Store::open(&ctx, &p, true).await?;
    let event: CalendarEventFields = input(serde_json::from_slice(&body))?;
    // Also before an answer that was given earlier: access can have ended since.
    let place = store.named(&event.calendar)?.editable()?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let saved = add(&mut store, place, &event).await?;
        let mut response = revision_answer(201, &saved.etag, &saved)?;
        let path = saved.id.rsplit(':').next().unwrap_or_default();
        response
            .headers
            .push(("location".into(), format!("/api/calendar/v1/events/{path}")));
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(super) async fn call_create(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    let mut store = Store::open(ctx, p, true).await?;
    let event: CalendarEventFields = input(serde_json::from_value(args))?;
    let place = store.named(&event.calendar)?.editable()?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let value = json!(add(&mut store, place, &event).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

async fn export(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    query: Result<Query<OneDay>, QueryRejection>,
) -> Result<Json<CalendarEvent>, Problem> {
    let days = queried(&ctx, &p, false, query).await?;
    read(&ctx, &p, id, days).await.map(Json)
}

/// The days in a query. Access comes before a problem with them.
async fn queried(
    ctx: &ModuleCtx,
    principal: &Principal,
    write: bool,
    query: Result<Query<OneDay>, QueryRejection>,
) -> Result<Days, Problem> {
    let days = match query {
        Ok(Query(query)) => Days::named(query.recurrence_id, query.and_following),
        Err(error) => Err(Problem::validation([FieldError::new(
            "",
            error.to_string(),
        )])),
    };
    if days.is_err() {
        Store::open(ctx, principal, write).await?;
    }
    days
}

/// Whether an earlier answer may be given again: who has lost the calendar since gets the
/// 404 of an unknown event instead of what it was.
fn still_theirs(store: &Store, answer: &Value) -> Result<(), Problem> {
    let calendar = answer["event"]["calendar"].as_str().unwrap_or_default();
    store.named(calendar).map(|_| ())
}

async fn patch_event(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut store = Store::open(&ctx, &p, true).await?;
    // The answer shows the event, also one that was given earlier.
    store.readable()?;
    let stored = if let Some(Extension(stored)) = replay {
        still_theirs(&store, &input(serde_json::from_slice(&stored.body))?)?;
        stored
    } else {
        let expected = revision(if_match(&headers)?.ok_or_else(invalid)?)?;
        let wanted = input(serde_json::from_slice(&body))?;
        let saved = update(&mut store, (id, expected), wanted).await?;
        // The header is about the event in the path.
        let etag = saved
            .ended
            .as_ref()
            .map_or(&saved.etag, |ended| &ended.etag);
        let response = revision_answer(200, etag, &saved)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

async fn remove(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    query: Result<Query<OneDay>, QueryRejection>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let days = queried(&ctx, &p, true, query).await?;
    let mut store = Store::open(&ctx, &p, true).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let expected = revision(if_match(&headers)?.ok_or_else(invalid)?)?;
        let left = delete_event(&mut store, (id, expected), days).await?;
        let response = StoredResponse {
            status: 204,
            headers: left.map(|etag| ("etag".into(), etag)).into_iter().collect(),
            body: Vec::new().into(),
        };
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(super) async fn call_read(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
) -> Result<Value, Problem> {
    // Access comes before a problem with the question.
    Store::open(ctx, principal, false).await?;
    Ok(json!(
        read(ctx, principal, named(args)?, Days::of(args)?).await?
    ))
}

pub(crate) fn if_match_argument(args: &Value) -> Result<Uuid, Problem> {
    revision(args["if_match"].as_str().ok_or_else(invalid)?)
}

pub(super) async fn call_update(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    let mut store = Store::open(ctx, p, true).await?;
    // The answer shows the event, also one that was given earlier.
    store.readable()?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let target = (named(&args)?, if_match_argument(&args)?);
        if let Some(args) = args.as_object_mut() {
            args.retain(|name, _| name != "id" && name != "if_match");
        }
        let wanted = input(serde_json::from_value(args))?;
        let value = json!(update(&mut store, target, wanted).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(super) async fn call_delete(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let mut store = Store::open(ctx, call.principal(), true).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let target = (named(args)?, if_match_argument(args)?);
        let left = delete_event(&mut store, target, Days::of(args)?).await?;
        let mut value = json!({"deleted": true});
        if let Some(etag) = left {
            value["etag"] = etag.into();
        }
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

const ONE_DAY: &str = "One day of a repeating event, by the recurrence_id that the list of occurrences has for it. The whole event when left out";

fn one_day_parameter() -> Parameter {
    let mut day = parameter("recurrence_id", ParameterIn::Query, Required::False);
    day.description = Some(ONE_DAY.into());
    day
}

const FOLLOWING: &str =
    "The day in recurrence_id and all following ones. On the first day, the whole event";

fn following_parameter() -> Parameter {
    let mut following = parameter("and_following", ParameterIn::Query, Required::False);
    following.description = Some(FOLLOWING.into());
    following.schema = Some(bool::schema());
    following
}

pub(crate) fn if_match_parameter() -> Parameter {
    parameter("If-Match", ParameterIn::Header, Required::True)
}

pub(super) fn routes() -> [RouteSpec; 4] {
    let replayed = |method: &Method| {
        RouteMeta::rest(method).with_idempotency(IdempotencyMode::ReplayAuthorized)
    };
    let mut created = operation(
        "createCalendarEvent",
        "CalendarSavedEvent",
        "The new event. Its quoted ETag identifies this revision",
        true,
    )
    .description(Some(
        "Creates an event from its fields in the calendar that the request names",
    ))
    .request_body(Some(json_body("CalendarEventFields")))
    .build();
    if let Some(answer) = created.responses.responses.remove("200") {
        created.responses.responses.insert("201".into(), answer);
    }
    let shown = operation(
        "getCalendarEvent",
        "CalendarEvent",
        "The quoted ETag identifies this revision",
        false,
    )
    .parameter(event_id())
    .parameter(one_day_parameter())
    .parameter(following_parameter());
    let changed = operation(
        "updateCalendarEvent",
        "CalendarSavedEvent",
        "The event, or the day, after the change. The quoted ETag identifies this revision. With and_following it is that of the event in the path, and the answer has both",
        true,
    )
    .description(Some("Changes the named fields of an event, of one of its days, or of a day and all following ones, which then become an event of their own. Everything else that a calendar app stored stays as it is. A new start or repeat that would lose days that were changed one by one answers 409 until discard_changed_days is true"))
    .parameter(event_id())
    .parameter(if_match_parameter())
    .request_body(Some(json_body("CalendarEventChange")));
    let deleted = OperationBuilder::new()
        .operation_id(Some("deleteCalendarEvent"))
        .tag("calendar")
        .description(Some(
            "Deletes the event with all its days, one of them, or one and all following ones. A whole event stays for 30 days and can be restored; deleting one day or this and all following days is an edit and keeps nothing",
        ))
        .parameter(event_id())
        .parameter(one_day_parameter())
        .parameter(following_parameter())
        .parameter(if_match_parameter())
        .response(
            "204",
            ApiResponse::new("Deleted. A whole event stays for 30 days and can be restored. An ETag identifies the revision when other days are left"),
        );
    let mut change_schemas = schemas();
    change_schemas.push(("CalendarEventChange", CalendarEventChange::schema()));
    [
        RouteSpec::new(1, Method::POST, EVENTS, post(create_event), created)
            .with_components(components(schemas()))
            .with_meta(replayed(&Method::POST)),
        RouteSpec::new(1, Method::GET, PATH, get(export), shown.build())
            .with_components(components(read_schemas())),
        RouteSpec::new(1, Method::PATCH, PATH, patch(patch_event), changed.build())
            .with_components(components(change_schemas))
            .with_meta(replayed(&Method::PATCH)),
        RouteSpec::new(1, Method::DELETE, PATH, delete(remove), deleted.build())
            .with_meta(replayed(&Method::DELETE)),
    ]
}

fn read_schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    let mut schemas = vec![("CalendarEvent", CalendarEvent::schema())];
    schemas.extend(fields::schemas());
    schemas
}

pub(super) fn tools() -> Result<[ToolSpec; 4], IncompleteTool> {
    let schemas = schemas();
    let id = json!({"type":"string","description":"Global stube:calendar:event UUIDv7 identifier"});
    let day = json!({"type":"string","description":ONE_DAY});
    let following = json!({"type":"boolean","description":FOLLOWING});
    let if_match = json!({"type":"string","description":"The current quoted etag, from calendar_get_event or calendar_list_occurrences"});
    let mut change_schemas = schemas.clone();
    change_schemas.push(("CalendarEventChange", CalendarEventChange::schema()));
    let mut change = inline("CalendarEventChange", &change_schemas);
    change["properties"]["id"] = id.clone();
    change["properties"]["if_match"] = if_match.clone();
    change["required"] = json!(["id", "if_match"]);
    Ok([
        ToolSpec::builder(
            "create_event",
            "Add a calendar event",
            "Add an event to a calendar from its title, start, end, repeat, place, notes and reminders. Name the calendar by its ID from calendar_list_calendars. Every member of the household except guests sees and can change an event in the shared calendar. Nobody else sees one in the private calendar. For the others, the list says who sees them. Use the private calendar unless the person asked to share the event. A reminder rings on the phones and computers that have the calendar, for everyone who has it, and not in Stube. The person is asked first when others have it.",
        ).title_in("de", "Termin anlegen")
        .input_schema(inline("CalendarEventFields", &schemas))
        .output_schema(inline("CalendarSavedEvent", &schemas))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, false, false, false))
        .may_always_confirm(ALWAYS_ASKS).may_always_confirm_in("de", ALWAYS_ASKS_DE)
        .transactional_replay()
        .rest_counterpart("POST", EVENTS)
        .build()?,
        ToolSpec::builder(
            "get_event",
            "Read a calendar event",
            "Read an event or one of its days, or the event as it goes on from a day with and_following: title, start, end, repeat, place, notes and reminders, its current quoted etag, and the whole event as iCalendar text.",
        ).title_in("de", "Termin lesen")
        .input_schema(json!({"type":"object","properties":{"id":id,"recurrence_id":day,"and_following":following},"required":["id"],"additionalProperties":false}))
        .output_schema(inline("CalendarEvent", &read_schemas()))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()?,
        ToolSpec::builder(
            "update_event",
            "Change a calendar event",
            "Change the named fields of an event, or of one day when recurrence_id is given, or of that day and all following ones with and_following, for everyone who can see it and on their phones. Everything else stays as it is. When a new start or repeat would lose days that were changed one by one, the answer says how many: ask the person before you send discard_changed_days true. The list of reminders replaces the old one: send the id of each that stays. The person is asked first when a new or moved one rings for others. With and_following, the event ends before that day and the answer names a new event for the rest; its reminders count as new.",
        ).title_in("de", "Termin ändern")
        .input_schema(change)
        .output_schema(inline("CalendarSavedEvent", &schemas))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .may_always_confirm(ALWAYS_ASKS).may_always_confirm_in("de", ALWAYS_ASKS_DE)
        .transactional_replay()
        .rest_counterpart("PATCH", PATH)
        .build()?,
        ToolSpec::builder(
            "delete_event",
            "Delete a calendar event",
            "Delete an event with all its days, or one day when recurrence_id is given, or that day and all following ones with and_following, for everyone who can see it, also on their phones. The whole event stays for 30 days and calendar_restore_event brings it back. Deleting one day or this and all following days is an edit and cannot be undone. The etag in the answer is the new revision when other days are left.",
        ).title_in("de", "Termin löschen")
        .input_schema(json!({"type":"object","properties":{"id":id,"if_match":if_match,"recurrence_id":day,"and_following":following},"required":["id","if_match"],"additionalProperties":false}))
        .output_schema(json!({"type":"object","properties":{"deleted":{"type":"boolean"},"etag":{"type":"string"}},"required":["deleted"]}))
        .output_trust(OutputTrust::Trusted)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .transactional_replay()
        .rest_counterpart("DELETE", PATH)
        .build()?,
    ])
}
