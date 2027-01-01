//! Moving an event to another calendar, which changes who sees it.
use crate::{
    Store,
    api::{
        components, event_id, if_match, invalid, json_body, missing, named, operation, respond,
        revision, revision_answer,
    },
    edit::{if_match_argument, if_match_parameter, input, seen},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::post,
};
use http::{HeaderMap, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    FieldError, IdempotencyCompletion, ModuleCtx, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::PartialSchema as _,
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/events/{id}/move";

/// Where an event goes.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CalendarMove {
    /// The global ID of the calendar.
    calendar: String,
}

/// An event in its new calendar. Its old ID names nothing any more.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarMovedEvent {
    /// The event's new global ID.
    id: String,
    /// The revision to send in `If-Match`.
    etag: String,
    /// The global ID of the calendar that it is in now.
    calendar: String,
}

/// Creates the event in the other calendar and deletes it here, so that no object ever
/// changes who can see it.
async fn transfer(
    store: &mut Store,
    (id, expected): (Uuid, Uuid),
    calendar: &str,
) -> Result<CalendarMovedEvent, Problem> {
    let target = store.named(calendar)?.editable()?;
    let (place, source) = seen(store, id, expected).await?;
    if place.id() == target.id() {
        let detail = "the event is already in this calendar";
        return Err(Problem::validation([FieldError::new("/calendar", detail)]));
    }
    let new = Uuid::now_v7();
    let tag = store.put(target, new, None, &source).await?;
    store.delete_moved(id, expected).await?;
    Ok(CalendarMovedEvent {
        id: format!("stube:calendar:event:{new}"),
        etag: format!("\"{tag}\""),
        calendar: target.global(),
    })
}

/// Whether an earlier answer may be given again. Who has lost that calendar since gets the
/// 404 of an unknown one.
fn still_theirs(store: &Store, answer: &Value) -> Result<(), Problem> {
    let calendar = answer["calendar"].as_str().ok_or_else(missing)?;
    store.named(calendar).map(|_| ())
}

async fn move_event(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut store = Store::open(&ctx, &p, true).await?;
    // A conflict says what the other calendar holds.
    store.readable()?;
    let stored = if let Some(Extension(stored)) = replay {
        still_theirs(&store, &input(serde_json::from_slice(&stored.body))?)?;
        stored
    } else {
        let expected = revision(if_match(&headers)?.ok_or_else(invalid)?)?;
        let wanted: CalendarMove = input(serde_json::from_slice(&body))?;
        let moved = transfer(&mut store, (id, expected), &wanted.calendar).await?;
        let response = revision_answer(200, &moved.etag, &moved)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let mut store = Store::open(ctx, call.principal(), true).await?;
    store.readable()?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let event = (named(args)?, if_match_argument(args)?);
        let calendar = args["calendar"].as_str().ok_or_else(invalid)?;
        let value = json!(transfer(&mut store, event, calendar).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(crate) fn route() -> RouteSpec {
    let moved = operation(
        "moveCalendarEvent",
        "CalendarMovedEvent",
        "The event in its new calendar. The quoted ETag identifies this revision",
        true,
    )
    .description(Some("Moves an event with all its days to another calendar of the caller. It gets a new ID, and the old one answers 404 for everyone. In the shared calendar every member of the household except guests sees it. In the private calendar only the caller does"))
    .parameter(event_id())
    .parameter(if_match_parameter())
    .request_body(Some(json_body("CalendarMove")));
    RouteSpec::new(1, Method::POST, PATH, post(move_event), moved.build())
        .with_components(components([
            ("CalendarMove", CalendarMove::schema()),
            ("CalendarMovedEvent", CalendarMovedEvent::schema()),
        ]))
        .with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "move_event",
        "Move an event to another calendar",
        "Move an event with all its days to another calendar, by its ID from calendar_list_calendars. In the shared calendar every member of the household except guests can see and change it. In the private calendar the others no longer see it. The event gets a new ID and etag, which the answer names. The person is asked each time.",
    ).title_in("de", "Termin in einen anderen Kalender verschieben")
    .input_schema(json!({"type":"object","properties":{
        "id":{"type":"string","description":"Global stube:calendar:event UUIDv7 identifier"},
        "if_match":{"type":"string","description":"The current quoted etag, from calendar_get_event or calendar_list_occurrences"},
        "calendar":{"type":"string","description":"The ID of the calendar that the event goes to"}
    },"required":["id","if_match","calendar"],"additionalProperties":false}))
    .output_schema(json!(CalendarMovedEvent::schema()))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(false, true, true, false))
    .always_confirm()
    // So that a yes counts only if the question said that a reminder rings for others.
    .may_always_confirm(crate::reminders::ALWAYS_ASKS).may_always_confirm_in("de", crate::reminders::ALWAYS_ASKS_DE)
    .transactional_replay()
    .rest_counterpart("POST", PATH)
    .build()
}
