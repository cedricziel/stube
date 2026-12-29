//! Deleting a calendar, and bringing it back within 30 days.
use crate::{
    Store,
    api::{components, inline, operation, parameter, respond},
    calendars::{ADDED, CalendarInfo, CalendarKind, schemas},
    fields::invalid,
    manage::{answer, describe, open, still_theirs},
};
use axum::{
    Extension,
    extract::{Path, State},
    response::Response,
    routing::{delete, post},
};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::{
    IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::openapi::{
        Required, Response as ApiResponse,
        path::{OperationBuilder, Parameter, ParameterIn},
    },
    route::IdempotencyMode,
};
use uuid::Uuid;

const PATH: &str = "/calendars/{id}";
const RESTORE: &str = "/calendars/{id}/restore";

/// Which calendar a request means: by the ID in a path, or the global one of a tool call.
#[derive(Clone, Copy)]
enum Named<'a> {
    Path(Uuid),
    Tool(&'a Value),
}

impl Named<'_> {
    fn find(self, store: &Store) -> Result<crate::Place, Problem> {
        match self {
            Self::Path(id) => store.numbered(id),
            Self::Tool(args) => store.named(args["calendar"].as_str().unwrap_or_default()),
        }
    }
}

async fn remove(
    ctx: &ModuleCtx,
    principal: &Principal,
    store: &mut Store,
    calendar: Named<'_>,
) -> Result<(), Problem> {
    let place = calendar.find(store)?;
    if place.kind() != CalendarKind::Added {
        let detail = "Everyone has Private and Household, so they cannot be deleted.";
        return Err(invalid("", detail));
    }
    ADDED
        .delete(ctx, &mut store.tx, principal, place.id())
        .await
}

/// `store` has only the deleted calendars of the caller.
async fn restore(store: &mut Store, calendar: Named<'_>) -> Result<CalendarInfo, Problem> {
    let place = calendar.find(store)?;
    // Before search lets the calendar in: a save locks its event first too.
    store.mark_unsearched(place).await?;
    ADDED.restore(&store.ctx, &mut store.tx, place.id()).await?;
    store.search_later().await?;
    for row in &mut store.added {
        row.deleted_at = None;
    }
    describe(store, place).await
}

async fn delete_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let mut store = open(&ctx, &p).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        remove(&ctx, &p, &mut store, Named::Path(id)).await?;
        let response = StoredResponse {
            status: 204,
            headers: Vec::new(),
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

async fn restore_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let mut store = open(&ctx, &p).await?;
    let stored = if let Some(Extension(stored)) = replay {
        let earlier =
            serde_json::from_slice(&stored.body).map_err(|error| Problem::internal(&error))?;
        still_theirs(&store, &earlier)?;
        stored
    } else {
        store = store.deleted(&ctx, &p).await?;
        let response = answer(200, &restore(&mut store, Named::Path(id)).await?)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(crate) async fn call_delete(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let mut store = open(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        remove(ctx, call.principal(), &mut store, Named::Tool(args)).await?;
        let value = json!({"deleted": true});
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(crate) async fn call_restore(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let mut store = open(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        store = store.deleted(ctx, call.principal()).await?;
        let value = json!(restore(&mut store, Named::Tool(args)).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

/// What a person is asked before an assistant deletes a calendar: what goes, that it can come
/// back, and last the name that somebody chose.
pub(crate) async fn question(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let known = async {
        let mut store = Store::open(ctx, principal, false).await?;
        let place = Named::Tool(args).find(&store)?;
        let events = describe(&mut store, place).await?.events;
        let words = store.words(place);
        store.commit().await?;
        Ok::<_, Problem>((events, words))
    };
    let (events, words) = match known.await {
        Ok((1, words)) => ("its 1 event".to_owned(), words),
        Ok((events, words)) => (format!("all {events} events"), words),
        Err(_) => ("all its events".to_owned(), "Unknown calendar".to_owned()),
    };
    format!("With {events}, restorable for 30 days: {words}")
}

fn calendar_id() -> Parameter {
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    id
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let replayed = |method: &Method| {
        RouteMeta::rest(method)
            .with_idempotency(IdempotencyMode::ReplayAuthorized)
            .with_extra_scope("calendar:read")
    };
    let deleted = OperationBuilder::new()
        .operation_id(Some("deleteCalendar"))
        .tag("calendar")
        .description(Some(
            "Deletes a calendar that the caller added, with its events. The caller can restore it for 30 days",
        ))
        .parameter(calendar_id())
        .response("204", ApiResponse::new("Deleted"));
    let restored = operation(
        "restoreCalendar",
        "CalendarInfo",
        "The calendar, which only its owner sees",
        false,
    )
    .description(Some(
        "Brings back a calendar that the caller deleted in the last 30 days, with its events, IDs and revisions",
    ))
    .parameter(calendar_id());
    [
        RouteSpec::new(1, Method::DELETE, PATH, delete(delete_one), deleted.build())
            .with_meta(replayed(&Method::DELETE)),
        RouteSpec::new(
            1,
            Method::POST,
            RESTORE,
            post(restore_one),
            restored.build(),
        )
        .with_components(components(schemas()))
        .with_meta(replayed(&Method::POST)),
    ]
}

pub(crate) fn tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    let input = |from: &str| {
        let calendar = json!({"type":"string","description":format!("The ID of the calendar from calendar_list_calendars{from}")});
        json!({"type":"object","properties":{"calendar":calendar},"required":["calendar"],"additionalProperties":false})
    };
    Ok([
        ToolSpec::builder(
            "delete_calendar",
            "Delete a calendar",
            "Delete a calendar that the person added, with all its events. calendar_restore_calendar brings it back within 30 days. Private and Household cannot be deleted. The person is asked each time.",
        )
        .input_schema(input(""))
        .output_schema(json!({"type":"object","properties":{"deleted":{"type":"boolean"}},"required":["deleted"]}))
        .output_trust(OutputTrust::Trusted)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("DELETE", PATH)
        .build()?,
        ToolSpec::builder(
            "restore_calendar",
            "Restore a deleted calendar",
            "Bring back a calendar that the person deleted in the last 30 days. Its events are there as before, and only the person sees it.",
        )
        .input_schema(input(" with deleted true"))
        .output_schema(inline("CalendarInfo", &schemas()))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, false, true, false))
        .transactional_replay()
        .rest_counterpart("POST", RESTORE)
        .build()?,
    ])
}
