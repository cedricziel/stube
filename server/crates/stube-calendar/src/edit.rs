//! Creating an event from the fields of a form.
use crate::{
    Store,
    api::{components, inline, json_body, operation, respond, revision_answer},
    calendars,
    fields::{self, CalendarEventFields, faults},
};
use axum::{Extension, body::Bytes, extract::State, response::Response, routing::post};
use http::Method;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use stube_ical::{Timestamp, create};
use stube_sdk::{
    FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
    StoredResponse,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{RefOr, schema::Schema},
    },
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const EVENTS: &str = "/events";

/// An event after a change.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarSavedEvent {
    /// The event's global ID.
    id: String,
    /// The new revision, to send in `If-Match`.
    etag: String,
    event: CalendarEventFields,
}

fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    let mut schemas = vec![("CalendarSavedEvent", CalendarSavedEvent::schema())];
    schemas.extend(fields::schemas());
    schemas
}

/// Reads what a caller sent. The answer names no field, because the reader does not.
fn input<T: DeserializeOwned>(value: Result<T, serde_json::Error>) -> Result<T, Problem> {
    value.map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
}

async fn add(
    store: &mut Store,
    ctx: &ModuleCtx,
    principal: &Principal,
    input: &CalendarEventFields,
) -> Result<CalendarSavedEvent, Problem> {
    let shared = store.shared_calendar(ctx, principal).await?;
    let id = Uuid::now_v7();
    let fields = input.read()?;
    let source = create(&id.to_string(), Timestamp::now(), &fields).map_err(faults)?;
    let tag = store.put(id, None, &source).await?;
    Ok(CalendarSavedEvent {
        id: format!("stube:calendar:event:{id}"),
        etag: format!("\"{tag}\""),
        event: CalendarEventFields::of(calendars::global(shared), &fields),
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
    store.calendar(&ctx, &p, "edit", &event.calendar).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let saved = add(&mut store, &ctx, &p, &event).await?;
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
    store.calendar(ctx, p, "edit", &event.calendar).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let value = json!(add(&mut store, ctx, p, &event).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(super) fn routes() -> [RouteSpec; 1] {
    let mut created = operation(
        "createCalendarEvent",
        "CalendarSavedEvent",
        "The new event. Its quoted ETag identifies this revision",
        true,
    );
    created = created
        .description(Some(
            "Creates an event from its fields in the calendar that the request names",
        ))
        .request_body(Some(json_body("CalendarEventFields")));
    let mut created = created.build();
    if let Some(answer) = created.responses.responses.remove("200") {
        created.responses.responses.insert("201".into(), answer);
    }
    [
        RouteSpec::new(1, Method::POST, EVENTS, post(create_event), created)
            .with_components(components(schemas()))
            .with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    ]
}

pub(super) fn tools() -> Result<[ToolSpec; 1], IncompleteTool> {
    let schemas = schemas();
    Ok([ToolSpec::builder(
        "create_event",
        "Add a calendar event",
        "Add an event to a calendar from its title, start, end, repeat, place and notes. Name the calendar by its ID from calendar_list_calendars. Every member of the household except guests sees and can change an event in the shared calendar.",
    )
    .input_schema(inline("CalendarEventFields", &schemas))
    .output_schema(inline("CalendarSavedEvent", &schemas))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(false, false, false, false))
    .transactional_replay()
    .rest_counterpart("POST", EVENTS)
    .build()?])
}
