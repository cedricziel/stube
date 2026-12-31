//! Becoming the owner of a calendar that has none any more.
use crate::{
    Store,
    api::{components, inline, operation, respond},
    calendars::{ADDED, CalendarInfo, CalendarKind, schemas},
    deleted::{Named, calendar_id},
    fields::invalid,
    manage::{answer, describe, open, still_theirs},
};
use axum::{
    Extension,
    extract::{Path, State},
    response::Response,
    routing::post,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_sdk::{
    IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    route::IdempotencyMode,
};
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/take-over";

async fn take_over(
    ctx: &ModuleCtx,
    principal: &Principal,
    mut store: Store,
    calendar: Named<'_>,
) -> Result<(Store, CalendarInfo), Problem> {
    let place = calendar.find(&store)?;
    if place.kind() != CalendarKind::Added {
        let detail = "Nobody can take over Private or Household.";
        return Err(invalid("", detail));
    }
    let taken = ADDED
        .take_over(ctx, &mut store.tx, principal, place.id())
        .await;
    taken.map_err(|problem| match problem.status() {
        StatusCode::CONFLICT => problem.with_detail("This calendar has an owner."),
        StatusCode::FORBIDDEN => {
            problem.with_detail("Only someone who can change this calendar can take it over.")
        }
        StatusCode::INSUFFICIENT_STORAGE => problem.with_detail(
            "You have as many calendars as one person can have. A deleted one counts until it is gone for good.",
        ),
        _ => problem,
    })?;
    let caller = store.caller;
    for row in &mut store.added {
        if row.id == place.id() {
            (row.owner, row.edits) = (Some(caller), true);
        }
    }
    let place = calendar.find(&store)?;
    let calendar = describe(ctx, &mut store, place).await?;
    Ok((store, calendar))
}

async fn take_over_one(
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
        let calendar;
        (store, calendar) = take_over(&ctx, &p, store, Named::Path(id)).await?;
        let response = answer(200, &calendar)?;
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
    let mut store = open(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let calendar;
        (store, calendar) = take_over(ctx, call.principal(), store, Named::Tool(args)).await?;
        let value = json!(calendar);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

/// What a person is asked before an assistant makes them the owner. The name that somebody
/// chose comes last. The host cuts a longer question.
pub(crate) async fn question(ctx: &ModuleCtx, principal: &Principal, args: &Value) -> String {
    let known = async {
        let mut store = Store::open(ctx, principal, false).await?;
        let place = Named::Tool(args).find(&store)?;
        let words = store.words(ctx, place).await?;
        store.commit().await?;
        Ok::<_, Problem>(words)
    };
    let words = known.await;
    let words = words.as_deref().unwrap_or("Unknown calendar");
    format!("As owner you can share and delete it: {words}")
}

pub(crate) fn route() -> RouteSpec {
    let taken = operation(
        "takeOverCalendar",
        "CalendarInfo",
        "The calendar, which the caller owns now",
        false,
    )
    .description(Some(
        "Makes the caller the owner of a calendar whose owner is gone. Who can change it can do that, and who can only see it when nobody can change it. Nobody gets or loses access",
    ))
    .parameter(calendar_id());
    RouteSpec::new(1, Method::POST, PATH, post(take_over_one), taken.build())
        .with_components(components(schemas()))
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_idempotency(IdempotencyMode::ReplayAuthorized)
                // The answer counts the events.
                .with_extra_scope("calendar:read"),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let calendar = json!({"type":"string","description":"The ID of the calendar from calendar_list_calendars, where can_take_over is true"});
    ToolSpec::builder(
        "take_over_calendar",
        "Take over a calendar",
        "Make the person the owner of a calendar whose owner is gone, so that they can share, rename and delete it. Its events stay, and nobody gets or loses access. The person is asked each time.",
    ).title_in("de", "Kalender übernehmen")
    .input_schema(json!({"type":"object","properties":{"calendar":calendar},"required":["calendar"],"additionalProperties":false}))
    .output_schema(inline("CalendarInfo", &schemas()))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(false, false, false, false))
    .always_confirm()
    .transactional_replay()
    .rest_counterpart("POST", PATH)
    .build()
}
