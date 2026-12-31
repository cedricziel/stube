//! Asking Stube to read a subscribed calendar's feed now.
use crate::{
    Place, Store,
    api::{components, inline, operation, parameter, respond},
    calendars::{CalendarInfo, schemas},
    database_error, feed,
    fields::invalid,
    manage::{answer, describe, open, replayed, still_theirs},
    subscriptions,
};
use axum::{
    Extension,
    extract::{Path, State},
    response::Response,
    routing::post,
};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, IdempotencyCompletion, ModuleCtx, Problem, RouteMeta, RouteSpec, StoredResponse,
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::openapi::path::ParameterIn,
    route::IdempotencyMode,
};
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/refresh";

async fn refresh(
    ctx: &ModuleCtx,
    store: &mut Store,
    place: Place,
) -> Result<CalendarInfo, Problem> {
    if !place.is_subscribed() {
        return Err(invalid("", "This calendar does not follow an address."));
    }
    if !store.owns(place) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let household = store.tx.household().uuid();
    let row: Option<(Option<Vec<u8>>, bool)> = sqlx::query_as(
        "SELECT address, coalesce(attempted_at > now() - interval '1 minute', false)
         FROM subscriptions WHERE household_id=$1 AND calendar_id=$2 FOR UPDATE",
    )
    .bind(household)
    .bind(place.id())
    .fetch_optional(store.tx.conn())
    .await
    .map_err(database_error)?;
    if let Some((Some(_), false)) = row {
        subscriptions::charge_request(store).await?;
        feed::ask(ctx, &mut store.tx, place.id()).await?;
    }
    describe(ctx, store, place).await
}

async fn refresh_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let mut store = open(&ctx, &p).await?;
    let stored = if let Some(Extension(stored)) = replay {
        replayed(&store, stored)?
    } else {
        let place = store.numbered(id)?;
        let response = answer(202, &refresh(&ctx, &mut store, place).await?)?;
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
    args: Value,
) -> Result<Value, Problem> {
    let mut store = open(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let calendar = args["calendar"].as_str().unwrap_or_default();
        let place = store.named(calendar)?;
        let value = json!(refresh(ctx, &mut store, place).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(crate) fn route() -> RouteSpec {
    let mut id = parameter(
        "id",
        ParameterIn::Path,
        stube_sdk::openapi::openapi::Required::True,
    );
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    let mut refreshed = operation(
        "refreshCalendar",
        "CalendarInfo",
        "The calendar before the requested read",
        false,
    )
    .description(Some(
        "Asks Stube to read the address of a subscribed calendar now, answering before the read. Only its owner can. A read within a minute of the last attempt asks for nothing new",
    ))
    .parameter(id)
    .build();
    if let Some(answer) = refreshed.responses.responses.remove("200") {
        refreshed.responses.responses.insert("202".into(), answer);
    }
    RouteSpec::new(1, Method::POST, PATH, post(refresh_one), refreshed)
        .with_components(components(schemas()))
        .with_meta(
            RouteMeta::rest(&Method::POST)
                .with_idempotency(IdempotencyMode::ReplayAuthorized)
                .with_extra_scope("calendar:read"),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let calendar = json!({"type":"string","description":"The ID of the calendar from calendar_list_calendars"});
    ToolSpec::builder(
        "refresh_calendar",
        "Refresh a subscribed calendar",
        "Ask Stube to read the address of a subscribed calendar now, to pick up changes. Only its owner can. It reads only an address that a person entered, takes no address, and answers before the read. A read within a minute of the last attempt asks for nothing new.",
    )
    .title_in("de", "Abonnierten Kalender aktualisieren")
    .input_schema(json!({"type":"object","properties":{"calendar":calendar},"required":["calendar"],"additionalProperties":false}))
    .output_schema(inline("CalendarInfo", &schemas()))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(false, false, true, false))
    .transactional_replay()
    .rest_counterpart("POST", PATH)
    .build()
}
