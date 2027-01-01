use crate::{Calendar, Store};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    response::Response,
    routing::{get, put},
};
use http::{
    HeaderMap, Method,
    header::{IF_MATCH, IF_NONE_MATCH},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, IdempotencyCompletion, ModuleCtx, Problem,
    RouteMeta, RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Components, Content, Ref, RefOr, Required, Response as ApiResponse,
            header::Header,
            path::{OperationBuilder, Parameter, ParameterIn},
            request_body::RequestBody,
            schema::{ObjectBuilder, Schema, Type},
        },
    },
    route::IdempotencyMode,
};
use utoipa::ToSchema;
use uuid::Uuid;

const COLLECTION: &str = "/events";
pub(crate) const PATH: &str = "/events/{id}";

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CalendarImport {
    ical: String,
    /// The global ID of the calendar for a new event. A replaced event stays where it is.
    #[serde(default)]
    calendar: Option<String>,
}
#[derive(Serialize, ToSchema)]
struct CalendarRevision {
    etag: String,
}
pub(crate) fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}
pub(crate) fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// The revision in a quoted `ETag`. Anything else names no revision of ours.
pub(crate) fn revision(value: &str) -> Result<Uuid, Problem> {
    value
        .strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .and_then(|tag| tag.parse::<Uuid>().ok().filter(|id| id.to_string() == tag))
        .ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))
}

async fn save(
    store: &mut Store,
    id: Uuid,
    expected: Option<&str>,
    CalendarImport { ical, calendar }: &CalendarImport,
) -> Result<CalendarRevision, Problem> {
    let previous = expected.map(revision).transpose()?;
    let wrong = |detail| Problem::validation([FieldError::new("/calendar", detail)]);
    let named = calendar.as_deref().map(|name| store.named(name));
    let named = named.transpose()?;
    let place = if previous.is_some() {
        let event = store.stored(id).await?;
        let event = event.ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))?;
        let place = store.place(event.calendar_id)?;
        if named.is_some_and(|named| named.id() != place.id()) {
            return Err(wrong("a replaced event stays in its calendar"));
        }
        place
    } else {
        named.ok_or_else(|| wrong("a new event needs the ID of a calendar"))?
    };
    let tag = store.put(place, id, previous, ical).await?;
    Ok(CalendarRevision {
        etag: format!("\"{tag}\""),
    })
}

#[derive(Serialize, ToSchema)]
struct CalendarListing {
    ids: Vec<String>,
}

async fn listing(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
) -> Result<CalendarListing, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    store.shared()?;
    let ids = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM events WHERE household_id=$1 AND calendar_id IS NULL ORDER BY id",
    )
    .bind(store.tx.household().uuid())
    .fetch_all(store.tx.conn())
    .await
    .map_err(super::database_error)?;
    store.commit().await?;
    Ok(CalendarListing {
        ids: ids
            .into_iter()
            .map(|id| format!("stube:calendar:event:{id}"))
            .collect(),
    })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
) -> Result<Json<CalendarListing>, Problem> {
    listing(&ctx, &p).await.map(Json)
}

pub(crate) fn if_match(headers: &HeaderMap) -> Result<Option<&str>, Problem> {
    if headers.get_all(IF_MATCH).iter().count() > 1 || headers.contains_key(IF_NONE_MATCH) {
        return Err(invalid());
    }
    headers
        .get(IF_MATCH)
        .map(|h| h.to_str().map_err(|_| invalid()))
        .transpose()
}

async fn import(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
    body: axum::body::Bytes,
) -> Result<Response, Problem> {
    let mut store = Store::open(&ctx, &p, true).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let expected = if_match(&headers)?;
        let input: CalendarImport = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let revision = save(&mut store, id, expected, &input).await?;
        let response = revision_answer(200, &revision.etag, &revision)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

/// A JSON answer that names the new revision, to store for a repeated request.
pub(crate) fn revision_answer(
    status: u16,
    etag: &str,
    body: &impl Serialize,
) -> Result<StoredResponse, Problem> {
    Ok(StoredResponse {
        status,
        headers: vec![
            ("content-type".into(), "application/json".into()),
            ("etag".into(), etag.to_owned()),
        ],
        body: serde_json::to_vec(body)
            .map_err(|e| Problem::internal(&e))?
            .into(),
    })
}

/// The answer to a change, marked so that the gateway can replay it.
pub(crate) fn respond(stored: StoredResponse) -> Result<Response, Problem> {
    let mut builder = Response::builder().status(stored.status);
    for (key, value) in &stored.headers {
        builder = builder.header(key, value);
    }
    let mut response = builder
        .body(Body::from(stored.body.clone()))
        .map_err(|e| Problem::internal(&e))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

pub(crate) fn parameter(name: &str, location: ParameterIn, required: Required) -> Parameter {
    Parameter::builder()
        .name(name)
        .parameter_in(location)
        .required(required)
        .schema(Some(Schema::Object(
            ObjectBuilder::new().schema_type(Type::String).build(),
        )))
        .build()
}

/// An operation of this module with a JSON answer.
pub(crate) fn operation(
    name: &str,
    schema: &str,
    description: &str,
    etag_header: bool,
) -> OperationBuilder {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name(schema))).into(),
    );
    if etag_header {
        response.headers.insert(
            "ETag".into(),
            Header::new(ObjectBuilder::new().schema_type(Type::String)).into(),
        );
    }
    OperationBuilder::new()
        .operation_id(Some(name))
        .tag("calendar")
        .response("200", response)
}

pub(crate) fn json_body(schema: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name(schema))).into(),
    );
    body
}

pub(crate) fn components(
    schemas: impl IntoIterator<Item = (&'static str, RefOr<Schema>)>,
) -> Components {
    let mut components = Components::new();
    for (name, schema) in schemas {
        components.schemas.insert(name.into(), schema);
    }
    components
}

/// One of these schemas with the others in place, because a tool has no shared schemas.
pub(crate) fn inline(name: &str, schemas: &[(&'static str, RefOr<Schema>)]) -> Value {
    fn resolve(value: &mut Value, schemas: &[(&'static str, RefOr<Schema>)]) {
        let named = value["$ref"]
            .as_str()
            .and_then(|path| path.rsplit('/').next())
            .and_then(|name| schemas.iter().find(|(known, _)| *known == name));
        if let Some((_, schema)) = named {
            *value = json!(schema);
        }
        match value {
            Value::Object(members) => members.values_mut().for_each(|v| resolve(v, schemas)),
            Value::Array(items) => items.iter_mut().for_each(|v| resolve(v, schemas)),
            _ => {}
        }
    }
    let mut schema = json!({"$ref": name});
    resolve(&mut schema, schemas);
    schema
}

pub(crate) fn event_id() -> Parameter {
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The event's UUIDv7, the last part of its global ID".into());
    id
}

pub(super) fn routes() -> Vec<RouteSpec> {
    let schemas = components([
        ("CalendarRevision", CalendarRevision::schema()),
        ("CalendarImport", CalendarImport::schema()),
        ("CalendarListing", CalendarListing::schema()),
    ]);
    let id = event_id();
    let op = |name, schema, etag_header| {
        let description = "The quoted ETag identifies this revision";
        operation(name, schema, description, etag_header).parameter(id.clone())
    };
    let mut routes = vec![
        RouteSpec::new(
            1,
            Method::GET,
            COLLECTION,
            get(list),
            operation(
                "listCalendarEvents",
                "CalendarListing",
                "Shared event identifiers",
                false,
            )
            .build(),
        )
        .with_components(schemas.clone()),
        RouteSpec::new(
            1,
            Method::PUT,
            PATH,
            put(import),
            op("putCalendarEvent", "CalendarRevision", true)
                .parameter(parameter("If-Match", ParameterIn::Header, Required::False))
                .request_body(Some(json_body("CalendarImport")))
                .build(),
        )
        .with_components(schemas)
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_idempotency(IdempotencyMode::ReplayAuthorized)
                .with_body_limit(2 << 20),
        ),
        crate::occurrences::route(),
        crate::calendars::route(),
        crate::transfer::route(),
    ];
    routes.extend(crate::manage::routes());
    routes.extend(crate::deleted::routes());
    routes.extend(crate::deletions::routes());
    routes.push(crate::take_over::route());
    routes.push(crate::display::route());
    routes.extend(crate::edit::routes());
    routes
}

pub(super) fn tools() -> Result<Vec<ToolSpec>, stube_sdk::mcp::IncompleteTool> {
    let id = json!({"type":"string","description":"Global stube:calendar:event UUIDv7 identifier"});
    let write = ToolSpec::builder(
"put_event","Save an iCalendar event","Save one iCalendar event, with its changed days, in the calendar that you name by its ID from calendar_list_calendars. Every member of the household except guests sees and can change an event in the shared calendar. Nobody else sees one in the private calendar. For the others, the list says who sees them. Use the private calendar unless the person asked to share the event. Any repeat rule, alarms and unknown properties are kept as sent. To replace an event, supply its current quoted if_match and leave calendar out: it stays where it is.").title_in("de", "iCalendar-Termin speichern")
 .input_schema(json!({
"type":"object","properties":{"id":id,"ical":{"type":"string"},"calendar":{"type":"string","description":"The ID of the calendar for a new event"},"if_match":{"type":"string"}},"required":["id","ical"],"additionalProperties":false}))
 .output_schema(json!(CalendarRevision::schema()))
.output_trust(OutputTrust::Trusted)
 .annotations(ToolAnnotations::new(false,true,true,false))
 .may_always_confirm(crate::reminders::ALWAYS_ASKS).may_always_confirm_in("de", crate::reminders::ALWAYS_ASKS_DE).transactional_replay()
.rest_counterpart("PUT",PATH).build()?;
    let list = ToolSpec::builder(
        "list_events",
        "List household events",
        "Find shared event IDs for calendar_get_event.",
    )
    .title_in("de", "Termine des Haushalts auflisten")
    .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
    .output_schema(json!(CalendarListing::schema()))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", COLLECTION)
    .build()?;
    let mut tools = vec![
        write,
        list,
        crate::occurrences::tool()?,
        crate::calendars::tool()?,
        crate::transfer::tool()?,
        crate::import::tool()?,
    ];
    tools.extend(crate::edit::tools()?);
    tools.extend(crate::manage::tools()?);
    tools.extend(crate::deleted::tools()?);
    tools.extend(crate::deletions::tools()?);
    tools.push(crate::take_over::tool()?);
    tools.push(crate::display::tool()?);
    tools.push(crate::refresh::tool()?);
    Ok(tools)
}

/// The event that a tool call names by its global ID.
pub(crate) fn named(args: &Value) -> Result<Uuid, Problem> {
    args["id"]
        .as_str()
        .and_then(|s| s.parse::<GlobalId>().ok())
        .filter(|g| g.module() == "calendar" && g.type_name() == "event")
        .map(|g| g.uuid())
        .ok_or_else(invalid)
}

impl Calendar {
    pub(super) fn dispatch<'a>(
        &'a self,
        call: &'a dyn ToolCallCtx,
        action: &'a str,
        args: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async move {
            let ctx = self
                .0
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            let principal = call.principal();
            match action {
                "list_events" => Ok(json!(listing(ctx, principal).await?)),
                "list_occurrences" => crate::occurrences::call(ctx, principal, args).await,
                "list_calendars" => crate::calendars::call(ctx, principal, args).await,
                "get_event" => crate::edit::call_read(ctx, principal, &args).await,
                "create_calendar" => crate::manage::call_create(ctx, call, args).await,
                "update_calendar" => crate::manage::call_update(ctx, call, args).await,
                "delete_calendar" => crate::deleted::call_delete(ctx, call, &args).await,
                "restore_calendar" => crate::deleted::call_restore(ctx, call, &args).await,
                "list_deletions" => crate::deletions::list_tool(ctx, call, args).await,
                "restore_event" => crate::deletions::restore_tool(ctx, call, args).await,
                "take_over_calendar" => crate::take_over::call(ctx, call, &args).await,
                "set_display" => crate::display::call(ctx, call, args).await,
                "refresh_calendar" => crate::refresh::call(ctx, call, args).await,
                "create_event" => crate::edit::call_create(ctx, call, args).await,
                "update_event" => crate::edit::call_update(ctx, call, args).await,
                "move_event" => crate::transfer::call(ctx, call, &args).await,
                "delete_event" => crate::edit::call_delete(ctx, call, &args).await,
                "import_events" => crate::import::call(ctx, &self.1, call, &args).await,
                "put_event" => {
                    let mut store = Store::open(ctx, principal, true).await?;
                    let id = named(&args)?;
                    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
                        value.clone()
                    } else {
                        let input = CalendarImport {
                            ical: args["ical"].as_str().ok_or_else(invalid)?.to_owned(),
                            calendar: args["calendar"].as_str().map(str::to_owned),
                        };
                        let expected = args["if_match"].as_str();
                        let value = json!(save(&mut store, id, expected, &input).await?);
                        if let Some(ticket) = call.replay() {
                            ticket.complete(&mut store.tx, &value).await?;
                        }
                        value
                    };
                    store.commit().await?;
                    Ok(value)
                }
                _ => Err(missing()),
            }
        })
    }
}
