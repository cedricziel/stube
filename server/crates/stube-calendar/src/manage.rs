//! Adding a calendar, and giving it another name or colour.
use crate::{
    Place, Store,
    api::{components, inline, json_body, operation, parameter, respond},
    calendars::{ADDED, CalendarColour, CalendarInfo, CalendarKind, schemas, short},
    edit::input,
    fields::invalid,
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::{patch, post},
};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, IdempotencyCompletion, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
    StoredResponse,
    collections::added::{LIMIT, NameRefused, Row, valid_name},
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{Required, path::ParameterIn},
    },
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const COLLECTION: &str = "/calendars";
const PATH: &str = "/calendars/{id}";
const LONGEST: usize = 60;

/// A calendar to add. Only the person who adds it sees it.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CalendarDraft {
    /// 1 to 60 characters. Not Private or Household, which say who sees those calendars.
    name: String,
    /// One of the eight colours. The first that the person does not see yet when left out.
    #[serde(default)]
    colour: Option<String>,
}

/// What changes for everyone who sees the calendar.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CalendarChange {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    colour: Option<String>,
}

/// A name that says nothing false in a list or a question.
pub(crate) fn name(name: &str) -> Result<String, Problem> {
    valid_name(name, LONGEST).map_err(|refused| {
        let detail = match refused {
            NameRefused::Hidden => {
                "Leave out characters that are invisible or change the direction of text."
            }
            NameRefused::Reserved => {
                "Private and Household are the names of the calendars that everyone has."
            }
            _ => "Give a name of 1 to 60 characters.",
        };
        invalid("name", detail)
    })
}

pub(crate) fn colour(name: &str) -> Result<CalendarColour, Problem> {
    let mut all = CalendarColour::ALL.into_iter();
    all.find(|colour| colour.name() == name).ok_or_else(|| {
        let detail = "Choose teal, blue, purple, pink, red, orange, green or grey.";
        invalid("colour", detail)
    })
}

pub(crate) async fn describe(
    ctx: &ModuleCtx,
    store: &mut Store,
    place: Place,
) -> Result<CalendarInfo, Problem> {
    let described = store.changed(ctx, &[place]).await?.pop();
    described.ok_or_else(|| Problem::core(CoreProblem::Internal))
}

/// The fields of a new added calendar, after checking them.
pub(crate) struct NewCalendar {
    name: String,
    colour: &'static str,
}

/// Checks the name and colour of a calendar before anything is stored.
///
/// # Errors
/// Validation when either field is refused.
pub(crate) async fn check_new(
    store: &mut Store,
    draft_name: &str,
    draft_colour: Option<&str>,
) -> Result<NewCalendar, Problem> {
    let name = name(draft_name)?;
    let colour = match draft_colour {
        Some(chosen) => colour(chosen)?,
        None => store.free_colour().await?,
    };
    Ok(NewCalendar {
        name,
        colour: colour.name(),
    })
}

/// Adds one calendar row for the caller, refusing the same way when they have no room.
pub(crate) async fn create_row(
    ctx: &ModuleCtx,
    principal: &Principal,
    store: &mut Store,
    new: NewCalendar,
) -> Result<Row, Problem> {
    let colour = [("colour", new.colour)];
    let made = ADDED
        .create(ctx, &mut store.tx, principal, &new.name, &colour)
        .await;
    made.map_err(|problem| {
        if problem.status() != http::StatusCode::INSUFFICIENT_STORAGE {
            return problem;
        }
        problem.with_detail(format!(
            "You can add {LIMIT} calendars. A deleted one counts until it is gone for good."
        ))
    })
}

async fn create(
    ctx: &ModuleCtx,
    principal: &Principal,
    store: &mut Store,
    draft: &CalendarDraft,
) -> Result<CalendarInfo, Problem> {
    let new = check_new(store, &draft.name, draft.colour.as_deref()).await?;
    let row = create_row(ctx, principal, store, new).await?;
    let place = Place::new(row.id, CalendarKind::Added, row.edits);
    store.added.push(row);
    describe(ctx, store, place).await
}

async fn change(
    ctx: &ModuleCtx,
    principal: &Principal,
    store: &mut Store,
    place: Place,
    change: &CalendarChange,
) -> Result<CalendarInfo, Problem> {
    if place.kind() != CalendarKind::Added {
        let detail = "Private and Household keep their names and colours.";
        return Err(invalid("", detail));
    }
    let name = change.name.as_deref().map(name).transpose()?;
    let colour = change.colour.as_deref().map(colour).transpose()?;
    if name.is_none() && colour.is_none() {
        return Err(invalid("", "Give a name or a colour."));
    }
    let colour: Vec<_> = colour
        .map(|colour| ("colour", colour.name()))
        .into_iter()
        .collect();
    let row = ADDED
        .change(
            &mut store.tx,
            principal,
            place.id(),
            name.as_deref(),
            &colour,
        )
        .await?;
    if let Some(known) = store.added.iter_mut().find(|known| known.id == row.id) {
        *known = row;
    }
    // Their phone may have chosen another one before, which would hide this one from them.
    if !colour.is_empty() {
        store.choose(place, None, Some(None)).await?;
    }
    describe(ctx, store, place).await
}

/// Whether an earlier answer may be given again. Who has lost that calendar since gets the
/// 404 of an unknown one.
pub(crate) fn still_theirs(store: &Store, answer: &Value) -> Result<(), Problem> {
    let calendar = answer["id"].as_str().unwrap_or_default();
    store.named(calendar).map(|_| ())
}

/// Gives an earlier answer again. A refusal is given again as it was; a successful answer
/// only while the calendar is still theirs.
pub(crate) fn replayed(store: &Store, stored: StoredResponse) -> Result<StoredResponse, Problem> {
    if (200..300).contains(&stored.status) {
        let earlier: Value =
            serde_json::from_slice(&stored.body).map_err(|error| Problem::internal(&error))?;
        still_theirs(store, &earlier)?;
    }
    Ok(stored)
}

pub(crate) fn answer(status: u16, body: &impl Serialize) -> Result<StoredResponse, Problem> {
    let body = serde_json::to_vec(body).map_err(|error| Problem::internal(&error))?;
    Ok(StoredResponse {
        status,
        headers: vec![("content-type".into(), "application/json".into())],
        body: body.into(),
    })
}

/// What each route and tool that adds, changes or ends a calendar asks before anything else.
pub(crate) async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Store, Problem> {
    let store = Store::alone(ctx, principal).await?;
    // The answer names a calendar and counts its events.
    store.readable()?;
    Ok(store)
}

async fn add(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut store = open(&ctx, &p).await?;
    // A guest has no part in the household's calendar, and adds none.
    store.shared()?;
    let stored = if let Some(Extension(stored)) = replay {
        replayed(&store, stored)?
    } else {
        let draft = input(serde_json::from_slice(&body))?;
        let response = answer(201, &create(&ctx, &p, &mut store, &draft).await?)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

async fn update(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: Bytes,
) -> Result<Response, Problem> {
    let mut store = open(&ctx, &p).await?;
    let place = store.numbered(id)?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let wanted = input(serde_json::from_slice(&body))?;
        let response = answer(200, &change(&ctx, &p, &mut store, place, &wanted).await?)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(crate) async fn call_create(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: Value,
) -> Result<Value, Problem> {
    let mut store = open(ctx, call.principal()).await?;
    store.shared()?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let draft = input(serde_json::from_value(args))?;
        let value = json!(create(ctx, call.principal(), &mut store, &draft).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

/// The calendar that a tool call names, and what is left of its arguments.
fn split(mut args: Value) -> (String, Value) {
    let calendar = args
        .as_object_mut()
        .and_then(|args| args.remove("calendar"));
    let calendar = calendar.as_ref().and_then(Value::as_str);
    (calendar.unwrap_or_default().to_owned(), args)
}

pub(crate) async fn call_update(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: Value,
) -> Result<Value, Problem> {
    let mut store = open(ctx, call.principal()).await?;
    let (calendar, args) = split(args);
    let place = store.named(&calendar)?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let wanted = input(serde_json::from_value(args))?;
        let value = json!(change(ctx, call.principal(), &mut store, place, &wanted).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

/// What a person is asked before an assistant changes a calendar.
pub(crate) async fn changed_calendar(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
) -> String {
    let known = async {
        let mut store = Store::open(ctx, principal, false).await.ok()?;
        let place = store.named(args["calendar"].as_str()?).ok()?;
        let words = store.words(ctx, place).await.ok()?;
        store.commit().await.ok()?;
        Some(words)
    };
    let mut said = Vec::new();
    if let Some(colour) = args["colour"].as_str() {
        said.push(format!("new colour {}", short(colour)));
    }
    if let Some(name) = args["name"].as_str() {
        said.push(format!("new name {}", short(name)));
    }
    let known = known.await;
    let known = known.as_deref().unwrap_or("Unknown calendar");
    format!("{known}: {}", said.join(", "))
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let replayed = |method: &Method| {
        RouteMeta::rest(method)
            .with_idempotency(IdempotencyMode::ReplayAuthorized)
            // The answer counts the events.
            .with_extra_scope("calendar:read")
    };
    let mut added = operation("createCalendar", "CalendarInfo", "The new calendar", false)
        .description(Some(
            "Adds a calendar that only the caller sees. Each person can add 20",
        ))
        .request_body(Some(json_body("CalendarDraft")))
        .build();
    if let Some(answer) = added.responses.responses.remove("200") {
        added.responses.responses.insert("201".into(), answer);
    }
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    let changed = operation(
        "updateCalendar",
        "CalendarInfo",
        "The calendar after the change",
        false,
    )
    .description(Some(
        "Gives a calendar that the caller added another name or colour",
    ))
    .parameter(id)
    .request_body(Some(json_body("CalendarChange")));
    let with = |name, schema| components([(name, schema)].into_iter().chain(schemas()));
    [
        RouteSpec::new(1, Method::POST, COLLECTION, post(add), added)
            .with_components(with("CalendarDraft", CalendarDraft::schema()))
            .with_meta(replayed(&Method::POST)),
        RouteSpec::new(1, Method::PATCH, PATH, patch(update), changed.build())
            .with_components(with("CalendarChange", CalendarChange::schema()))
            .with_meta(replayed(&Method::PATCH)),
    ]
}

pub(crate) fn tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    let name =
        json!({"type":"string","description":"1 to 60 characters. Not Private or Household"});
    let colours = CalendarColour::ALL.map(CalendarColour::name);
    let colour = json!({"type":"string","enum":colours});
    let output = inline("CalendarInfo", &schemas());
    Ok([
        ToolSpec::builder(
            "create_calendar",
            "Add a calendar",
            "Add a calendar with a name, for events that belong together. Only the person sees it and what is in it. Without a colour it gets one that the person does not use yet. Each person can add 20. To subscribe to a published calendar, do not create one here: send the person to /app/calendar/subscribe on their own Stube server with no name, address or query, and do not ask for the address. For a new address, send them to the menu of the subscribed calendar in Calendar.",
        ).title_in("de", "Kalender anlegen")
        .input_schema(json!({"type":"object","properties":{"name":name,"colour":colour},"required":["name"],"additionalProperties":false}))
        .output_schema(output.clone())
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, false, false, false))
        .transactional_replay()
        .rest_counterpart("POST", COLLECTION)
        .build()?,
        ToolSpec::builder(
            "update_calendar",
            "Rename or recolour a calendar",
            "Give a calendar that the person added another name or colour. Its events and their IDs stay. Private and Household keep their names.",
        ).title_in("de", "Kalender umbenennen oder umfärben")
        .input_schema(json!({"type":"object","properties":{
            "calendar":{"type":"string","description":"The ID of the calendar from calendar_list_calendars"},
            "name":name,"colour":colour},"required":["calendar"],"additionalProperties":false}))
        .output_schema(output)
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .transactional_replay()
        .rest_counterpart("PATCH", PATH)
        .build()?,
    ])
}
