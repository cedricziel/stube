//! REST routes and MCP tools for the Workflows rule service.

use axum::{
    Extension,
    body::Body,
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    response::{IntoResponse, Response},
    routing::{get, post},
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, IdempotencyCompletion, ModuleCtx, ModuleError, Page, PageRequest,
    Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::path::Operation,
    route::IdempotencyMode,
};
use uuid::Uuid;

use super::{ITEM, PATH, RuleView, create_rule, list, missing, read, replay};

async fn rest_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<RuleView>>, Problem> {
    let Query(request) = query.map_err(|_| Problem::core(CoreProblem::Validation))?;
    list(&ctx, &p, request).await.map(Json)
}

async fn rest_get(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    let view = read(&ctx, &p, id).await?;
    Ok(Json(view).into_response())
}

async fn rest_create(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<super::NewRule>,
) -> Result<Response, Problem> {
    if let Some(Extension(stored)) = saved {
        return replay_response(&ctx, &p, stored).await;
    }
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    let view = create_rule(&ctx, &p, input, ticket).await?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

fn stored_response(stored: StoredResponse) -> Result<Response, Problem> {
    let status =
        StatusCode::from_u16(stored.status).map_err(|_| Problem::core(CoreProblem::Internal))?;
    let mut builder = Response::builder().status(status);
    for (name, value) in &stored.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let mut response = builder
        .body(Body::from(stored.body.clone()))
        .map_err(|error| Problem::internal(&error))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

async fn replay_response(
    ctx: &ModuleCtx,
    actor: &Principal,
    stored: StoredResponse,
) -> Result<Response, Problem> {
    if !(200..300).contains(&stored.status) {
        return stored_response(stored);
    }
    let body: Value =
        serde_json::from_slice(&stored.body).map_err(|_| Problem::core(CoreProblem::Internal))?;
    let view = replay(ctx, actor, &body).await?;
    let status =
        StatusCode::from_u16(stored.status).map_err(|_| Problem::core(CoreProblem::Internal))?;
    let mut response = (status, Json(view)).into_response();
    response.extensions_mut().insert(stored);
    Ok(response)
}

fn rule_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "revision", "enabled", "available"],
        "properties": {
            "id": {"type": "string", "description": "Global rule ID in the form stube:workflows:rule:<UUID>"},
            "revision": {"type": "integer", "format": "int64"},
            "enabled": {"type": "boolean"},
            "available": {"type": "boolean", "description": "Reports access only: true while the member may still view the selected source and list and their modules are on, not whether the row or list still exists. When false, label and all IDs except the rule ID are omitted."},
            "label": {"type": "string"},
            "collection_id": {"type": "string"},
            "row_id": {"type": "string"},
            "stock_field_id": {"type": "string"},
            "minimum_field_id": {"type": "string"},
            "list_id": {"type": "string"}
        }
    })
}

fn page_schema() -> Value {
    json!({
        "type": "object",
        "required": ["items", "next_cursor"],
        "properties": {
            "items": {"type": "array", "items": rule_schema()},
            "next_cursor": {"type": ["string", "null"]}
        }
    })
}

fn new_rule_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["collection_id", "row_id", "stock_field_id", "minimum_field_id", "list_id", "label"],
        "properties": {
            "collection_id": {"type": "string", "description": "Global collection ID in the form stube:tables:collection:<UUID>"},
            "row_id": {"type": "string", "description": "Global live row ID in the form stube:tables:record:<UUID>"},
            "stock_field_id": {"type": "string", "description": "Global stock decimal field ID in the form stube:tables:field:<UUID>"},
            "minimum_field_id": {"type": "string", "description": "Global minimum decimal field ID in the form stube:tables:field:<UUID>"},
            "list_id": {"type": "string", "description": "Global household shopping list ID in the form stube:tasks:list:<UUID>"},
            "label": {"type": "string", "minLength": 1, "maxLength": 200, "description": "Text of the shopping item this rule would add"}
        }
    })
}

fn list_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "limit": {"type": "integer", "minimum": 1, "maximum": 100},
            "cursor": {"type": "string", "description": "next_cursor from the previous page"}
        }
    })
}

fn get_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id"],
        "properties": {
            "id": {"type": "string", "format": "uuid", "description": "Rule UUID, the last part of its global ID"}
        }
    })
}

fn operation(value: Value) -> Result<Operation, ModuleError> {
    serde_json::from_value(value).map_err(|error| ModuleError(error.to_string()))
}

pub(crate) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let rule = rule_schema();
    let page = page_schema();
    let new_rule = new_rule_schema();
    let list_input = list_input_schema();
    let get_input = get_input_schema();
    let list_op = operation(json!({
        "operationId": "listRules",
        "tags": ["workflows"],
        "parameters": [
            {"in": "query", "required": false, "name": "cursor", "schema": {"type": "string"}},
            {"in": "query", "required": false, "name": "limit", "schema": {"type": "integer", "minimum": 1, "maximum": 100}}
        ],
        "responses": {
            "200": {"description": "Your own workflow rules", "content": {"application/json": {"schema": page.clone()}}}
        }
    }))?;
    let get_op = operation(json!({
        "operationId": "getRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}}
        ],
        "responses": {
            "200": {"description": "One of your own workflow rules", "content": {"application/json": {"schema": rule.clone()}}},
            "404": {"description": "Unknown, hidden or another member's rule", "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Problem"}}}}
        }
    }))?;
    let create_op = operation(json!({
        "operationId": "createRule",
        "tags": ["workflows"],
        "requestBody": {"required": true, "content": {"application/json": {"schema": new_rule.clone()}}},
        "responses": {
            "201": {"description": "The new rule, switched off", "content": {"application/json": {"schema": rule.clone()}}},
            "400": {"description": "Invalid label or comparison fields", "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Problem"}}}},
            "404": {"description": "Hidden source, list or action", "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Problem"}}}}
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::GET, PATH, get(rest_list), list_op)
            .with_meta(RouteMeta::rest(&Method::GET)),
    );
    out.add(
        RouteSpec::new(1, Method::GET, ITEM, get(rest_get), get_op)
            .with_meta(RouteMeta::rest(&Method::GET)),
    );
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(rest_create), create_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    out.add(
        ToolSpec::builder(
            "list",
            "Workflow rules",
            "List your own workflow rules, oldest first. Each rule shows whether its source and list are available and, while they are, its label and selected IDs. Pass next_cursor as cursor to continue.",
        )
        .title_in("de", "Eigene Regeln auflisten")
        .input_schema(list_input)
        .output_schema(page.clone())
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "get",
            "Workflow rule",
            "Read one of your own workflow rules by its local UUID. When access to its source or list has ended, only its ID, revision, on or off state and availability remain.",
        )
        .title_in("de", "Eigene Regel lesen")
        .input_schema(get_input)
        .output_schema(rule.clone())
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", ITEM)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "create",
            "Create workflow rule",
            "Create a rule for one pantry row, stock field, minimum field and household shopping list with the label to add. The rule starts off and does nothing until it is turned on.",
        )
        .title_in("de", "Eigene Regel anlegen")
        .input_schema(new_rule)
        .output_schema(rule.clone())
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("POST", PATH)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    Ok(())
}
