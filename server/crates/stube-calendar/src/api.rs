use crate::{Calendar, Store};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, State},
    response::Response,
    routing::{delete, get, put},
};
use http::{
    HeaderMap, Method,
    header::{IF_MATCH, IF_NONE_MATCH},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, CoreProblem, GlobalId, IdempotencyCompletion, ModuleCtx, Problem, RouteMeta,
    RouteSpec, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Components, Content, Ref, Required, Response as ApiResponse,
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
const PATH: &str = "/events/{id}";

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct CalendarImport {
    ical: String,
}
#[derive(Serialize, ToSchema)]
struct CalendarRevision {
    etag: String,
}
#[derive(Serialize, ToSchema)]
struct CalendarEvent {
    etag: String,
    ical: String,
}

fn invalid() -> Problem {
    Problem::core(CoreProblem::Validation)
}
fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

async fn read(store: &mut Store, id: Uuid) -> Result<CalendarEvent, Problem> {
    let (tag, ical) = store.get(id).await?.ok_or_else(missing)?;
    Ok(CalendarEvent {
        etag: format!("\"{tag}\""),
        ical,
    })
}

/// The revision in a quoted `ETag`. Anything else names no revision of ours.
fn revision(value: &str) -> Result<Uuid, Problem> {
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
    source: &str,
) -> Result<CalendarRevision, Problem> {
    let previous = expected.map(revision).transpose()?;
    let tag = store.put(id, previous, source).await?;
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
    let ids =
        sqlx::query_scalar::<_, Uuid>("SELECT id FROM events WHERE household_id=$1 ORDER BY id")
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

async fn export(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<CalendarEvent>, Problem> {
    let mut store = Store::open(&ctx, &p, false).await?;
    let event = read(&mut store, id).await?;
    store.commit().await?;
    Ok(Json(event))
}

fn if_match(headers: &HeaderMap) -> Result<Option<&str>, Problem> {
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
        let revision = save(&mut store, id, expected, &input.ical).await?;
        let response = StoredResponse {
            status: 200,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("etag".into(), revision.etag.clone()),
            ],
            body: serde_json::to_vec(&revision)
                .map_err(|e| Problem::internal(&e))?
                .into(),
        };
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
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let mut store = Store::open(&ctx, &p, true).await?;
    let stored = if let Some(Extension(stored)) = replay {
        stored
    } else {
        let expected = if_match(&headers)?.ok_or_else(invalid)?;
        store.delete(id, revision(expected)?).await?;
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

/// The answer to a change, marked so that the gateway can replay it.
fn respond(stored: StoredResponse) -> Result<Response, Problem> {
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

fn delete_route(id: Parameter) -> RouteSpec {
    RouteSpec::new(
        1,
        Method::DELETE,
        PATH,
        delete(remove),
        OperationBuilder::new()
            .operation_id(Some("deleteCalendarEvent"))
            .tag("calendar")
            .description(Some("Deletes the event with all its days"))
            .parameter(id)
            .parameter(parameter("If-Match", ParameterIn::Header, Required::True))
            .response("204", ApiResponse::new("Deleted"))
            .build(),
    )
    .with_meta(RouteMeta::rest(&Method::DELETE).with_idempotency(IdempotencyMode::ReplayAuthorized))
}

pub(super) fn routes() -> [RouteSpec; 5] {
    let mut schemas = Components::new();
    schemas
        .schemas
        .insert("CalendarEvent".into(), CalendarEvent::schema());
    schemas
        .schemas
        .insert("CalendarRevision".into(), CalendarRevision::schema());
    schemas
        .schemas
        .insert("CalendarImport".into(), CalendarImport::schema());
    schemas
        .schemas
        .insert("CalendarListing".into(), CalendarListing::schema());
    let operation = |name, schema, description, etag_header: bool| {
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
    };
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The event's UUIDv7, the last part of its global ID".into());
    let op = |name, schema, etag_header| {
        let description = "The quoted ETag identifies this revision";
        operation(name, schema, description, etag_header).parameter(id.clone())
    };
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("CalendarImport"))).into(),
    );
    [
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
            Method::GET,
            PATH,
            get(export),
            op("getCalendarEvent", "CalendarEvent", false).build(),
        )
        .with_components(schemas.clone()),
        RouteSpec::new(
            1,
            Method::PUT,
            PATH,
            put(import),
            op("putCalendarEvent", "CalendarRevision", true)
                .parameter(parameter("If-Match", ParameterIn::Header, Required::False))
                .request_body(Some(body))
                .build(),
        )
        .with_components(schemas)
        .with_meta(
            RouteMeta::rest(&Method::PUT)
                .with_idempotency(IdempotencyMode::ReplayAuthorized)
                .with_body_limit(2 << 20),
        ),
        delete_route(id),
        crate::occurrences::route(),
    ]
}

pub(super) fn tools() -> Result<[ToolSpec; 5], stube_sdk::mcp::IncompleteTool> {
    let id = json!({"type":"string","description":"Global stube:calendar:event UUIDv7 identifier"});
    let read = ToolSpec::builder(
        "get_event",
        "Export household event",
        "Read a shared iCalendar event with its changed days, and its quoted revision.",
    )
    .input_schema(json!({
"type":"object","properties":{"id":id},"required":["id"],"additionalProperties":false}))
    .output_schema(json!(CalendarEvent::schema()))
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()?;
    let write = ToolSpec::builder(
"put_event","Share household event","Share one iCalendar event, with its changed days, with all household members. Any repeat rule, alarms and unknown properties are kept as sent. Supply the current quoted if_match to replace it.")
 .input_schema(json!({
"type":"object","properties":{"id":id,"ical":{"type":"string"},"if_match":{"type":"string"}},"required":["id","ical"],"additionalProperties":false}))
 .output_schema(json!(CalendarRevision::schema()))
.output_trust(OutputTrust::Trusted)
 .annotations(ToolAnnotations::new(false,true,true,false)).transactional_replay()
.rest_counterpart("PUT",PATH).build()?;
    let delete = ToolSpec::builder(
        "delete_event",
        "Delete household event",
        "Delete a shared event with all its days for all household members, also on their phones. This cannot be undone. Supply the current quoted if_match from calendar_get_event.",
    )
    .input_schema(json!({
"type":"object","properties":{"id":id,"if_match":{"type":"string"}},"required":["id","if_match"],"additionalProperties":false}))
    .output_schema(json!({"type":"object","properties":{"deleted":{"type":"boolean"}},"required":["deleted"]}))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(false, true, true, false))
    .transactional_replay()
    .rest_counterpart("DELETE", PATH)
    .build()?;
    let list = ToolSpec::builder(
        "list_events",
        "List household events",
        "Find shared event IDs for calendar_get_event.",
    )
    .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
    .output_schema(json!(CalendarListing::schema()))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", COLLECTION)
    .build()?;
    Ok([read, write, delete, list, crate::occurrences::tool()?])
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
            if action == "list_events" {
                return Ok(json!(listing(ctx, call.principal()).await?));
            }
            if action == "list_occurrences" {
                return crate::occurrences::call(ctx, call.principal(), args).await;
            }
            let write = matches!(action, "put_event" | "delete_event");
            let mut store = Store::open(ctx, call.principal(), write).await?;
            let id = args["id"]
                .as_str()
                .and_then(|s| s.parse::<GlobalId>().ok())
                .filter(|g| g.module() == "calendar" && g.type_name() == "event")
                .ok_or_else(invalid)?
                .uuid();
            let result = match action {
                "get_event" => json!(read(&mut store, id).await?),
                "put_event" | "delete_event" => {
                    if let Some(ToolReplay::Stored(value)) = call.replay() {
                        value.clone()
                    } else {
                        let expected = args["if_match"].as_str();
                        let value = if action == "put_event" {
                            let ical = args["ical"].as_str().ok_or_else(invalid)?;
                            json!(save(&mut store, id, expected, ical).await?)
                        } else {
                            let expected = revision(expected.ok_or_else(invalid)?)?;
                            store.delete(id, expected).await?;
                            json!({"deleted": true})
                        };
                        if let Some(ticket) = call.replay() {
                            ticket.complete(&mut store.tx, &value).await?;
                        }
                        value
                    }
                }
                _ => return Err(missing()),
            };
            store.commit().await?;
            Ok(result)
        })
    }
}
