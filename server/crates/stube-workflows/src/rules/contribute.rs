//! REST routes and MCP tools for the Workflows rule service.

use axum::{
    Extension,
    body::Body,
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
};
use http::{
    HeaderMap, Method, StatusCode,
    header::{ETAG, IF_MATCH},
};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, ETAG_CODINGS, ETag, IdempotencyCompletion, ModuleCtx, ModuleError,
    Page, PageRequest, Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::path::Operation,
    route::IdempotencyMode,
};
use uuid::Uuid;

use super::{
    DISABLE, ENABLE, ITEM, PATH, RuleView, create_rule, delete_rule, disable_rule, enable_rule,
    list, missing, read, replay, update_rule,
};

async fn rest_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<RuleView>>, Problem> {
    let Query(request) = query.map_err(|_| Problem::core(CoreProblem::Validation))?;
    list(&ctx, &p, request).await.map(Json)
}

fn tagged(status: StatusCode, view: RuleView) -> Response {
    let revision = u64::try_from(view.revision).ok();
    let mut response = (status, Json(view)).into_response();
    if let Some(revision) = revision {
        response
            .headers_mut()
            .insert(ETAG, ETag::strong(revision).header_value());
    }
    response
}

async fn rest_get(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    let view = read(&ctx, &p, id).await?;
    Ok(tagged(StatusCode::OK, view))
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
    Ok(tagged(StatusCode::CREATED, view))
}

pub(crate) fn stored_response(stored: StoredResponse) -> Result<Response, Problem> {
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
    if stored.status == StatusCode::NO_CONTENT.as_u16() {
        let mut response = StatusCode::NO_CONTENT.into_response();
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    if stored.status < 200 || stored.status >= 300 {
        return stored_response(stored);
    }
    let body: Value =
        serde_json::from_slice(&stored.body).map_err(|_| Problem::core(CoreProblem::Internal))?;
    let view = replay(ctx, actor, &body).await?;
    let status =
        StatusCode::from_u16(stored.status).map_err(|_| Problem::core(CoreProblem::Internal))?;
    let mut response = tagged(status, view);
    response.extensions_mut().insert(stored);
    Ok(response)
}

fn revision(headers: &HeaderMap) -> Result<i64, Problem> {
    let mut tags = headers.get_all(IF_MATCH).iter();
    tags.next()
        .and_then(ETag::parse)
        .as_ref()
        .map(ETag::opaque)
        .map(|s| {
            ETAG_CODINGS
                .iter()
                .find_map(|coding| s.strip_suffix(coding)?.strip_suffix('-'))
                .unwrap_or(s)
        })
        .and_then(|s| s.parse::<i64>().ok().filter(|n| n.to_string() == s))
        .filter(|_| tags.next().is_none())
        .ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))
}

async fn rest_update(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<super::NewRule>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    if let Some(Extension(stored)) = saved {
        return replay_response(&ctx, &p, stored).await;
    }
    let revision = revision(&headers)?;
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    let view = update_rule(&ctx, &p, id, revision, input, ticket).await?;
    Ok(tagged(StatusCode::OK, view))
}

async fn rest_enable(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<super::NewRule>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    if let Some(Extension(stored)) = saved {
        return replay_response(&ctx, &p, stored).await;
    }
    let revision = revision(&headers)?;
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    let view = enable_rule(&ctx, &p, id, revision, input, ticket).await?;
    Ok(tagged(StatusCode::OK, view))
}

async fn rest_disable(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    if let Some(Extension(stored)) = saved {
        return replay_response(&ctx, &p, stored).await;
    }
    let revision = revision(&headers)?;
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    let view = disable_rule(&ctx, &p, id, revision, ticket).await?;
    Ok(tagged(StatusCode::OK, view))
}

async fn rest_delete(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    if let Some(Extension(stored)) = saved {
        return replay_response(&ctx, &p, stored).await;
    }
    let revision = revision(&headers)?;
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    delete_rule(&ctx, &p, id, revision, ticket).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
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

fn update_input_schema() -> Value {
    let mut schema = new_rule_schema();
    schema["required"] = json!([
        "id",
        "revision",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
        "label"
    ]);
    schema["properties"]["id"] = json!({"type": "string", "format": "uuid", "description": "Rule UUID, the last part of its global ID"});
    schema["properties"]["revision"] =
        json!({"type": "integer", "format": "int64", "description": "The revision the member saw"});
    schema
}

fn change_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "revision"],
        "properties": {
            "id": {"type": "string", "format": "uuid", "description": "Rule UUID, the last part of its global ID"},
            "revision": {"type": "integer", "format": "int64", "description": "The revision the member saw"}
        }
    })
}

fn delete_output_schema() -> Value {
    json!({
        "type": "object",
        "required": ["deleted"],
        "properties": {
            "deleted": {"type": "boolean", "description": "True after the rule is deleted"}
        }
    })
}

fn problem(description: &str) -> Value {
    json!({
        "description": description,
        "content": {"application/problem+json": {"schema": {"$ref": "#/components/schemas/Problem"}}}
    })
}

fn operation(value: Value) -> Result<Operation, ModuleError> {
    serde_json::from_value(value).map_err(|error| ModuleError(error.to_string()))
}

fn add_read_routes(out: &mut Contributions, rule: &Value, page: &Value) -> Result<(), ModuleError> {
    let list_op = operation(json!({
        "operationId": "listRules",
        "tags": ["workflows"],
        "parameters": [
            {"in": "query", "required": false, "name": "cursor", "schema": {"type": "string"}},
            {"in": "query", "required": false, "name": "limit", "schema": {"type": "integer", "minimum": 1, "maximum": 100}}
        ],
        "responses": {
            "200": {"description": "Your own workflow rules", "content": {"application/json": {"schema": page.clone()}}},
            "400": problem("Invalid cursor or limit")
        }
    }))?;
    let get_op = operation(json!({
        "operationId": "getRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}}
        ],
        "responses": {
            "200": {"description": "One of your own workflow rules", "headers": {"ETag": {"schema": {"type": "string"}}}, "content": {"application/json": {"schema": rule.clone()}}},
            "404": problem("Unknown, hidden or another member's rule")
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
    Ok(())
}

fn add_create_route(
    out: &mut Contributions,
    rule: &Value,
    new_rule: &Value,
) -> Result<(), ModuleError> {
    let create_op = operation(json!({
        "operationId": "createRule",
        "tags": ["workflows"],
        "requestBody": {"required": true, "content": {"application/json": {"schema": new_rule.clone()}}},
        "responses": {
            "201": {"description": "The new rule, switched off", "headers": {"ETag": {"schema": {"type": "string"}}}, "content": {"application/json": {"schema": rule.clone()}}},
            "400": problem("Invalid label or comparison fields"),
            "404": problem("Hidden source, list or action")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(rest_create), create_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_update_route(
    out: &mut Contributions,
    rule: &Value,
    new_rule: &Value,
) -> Result<(), ModuleError> {
    let update_op = operation(json!({
        "operationId": "updateRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}},
            {"in": "header", "required": true, "name": "If-Match", "schema": {"type": "string"}}
        ],
        "requestBody": {"required": true, "content": {"application/json": {"schema": new_rule.clone()}}},
        "responses": {
            "200": {"description": "The changed rule, still off", "headers": {"ETag": {"schema": {"type": "string"}}}, "content": {"application/json": {"schema": rule.clone()}}},
            "400": problem("Invalid label or comparison fields"),
            "404": problem("Unknown, hidden or another member's rule, or a hidden new source or list"),
            "409": problem("The revision is stale or the rule is on"),
            "412": problem("If-Match is missing or not a revision")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::PUT, ITEM, put(rest_update), update_op).with_meta(
            RouteMeta::rest(&Method::PUT).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_enable_route(
    out: &mut Contributions,
    rule: &Value,
    new_rule: &Value,
) -> Result<(), ModuleError> {
    let enable_op = operation(json!({
        "operationId": "enableRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}},
            {"in": "header", "required": true, "name": "If-Match", "schema": {"type": "string"}}
        ],
        "requestBody": {"required": true, "content": {"application/json": {"schema": new_rule.clone()}}},
        "responses": {
            "200": {"description": "The rule, now on", "headers": {"ETag": {"schema": {"type": "string"}}}, "content": {"application/json": {"schema": rule.clone()}}},
            "400": problem("Invalid label or comparison fields, or the row already has the most rules it can have"),
            "403": problem("Missing workflow, table or task scope"),
            "404": problem("Unknown, hidden or another member's rule, or a hidden source or list"),
            "409": problem("The revision is stale, the rule is on, the definition differs or it has no stored source"),
            "412": problem("If-Match is missing or not a revision")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::POST, ENABLE, post(rest_enable), enable_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_disable_route(out: &mut Contributions, rule: &Value) -> Result<(), ModuleError> {
    let disable_op = operation(json!({
        "operationId": "disableRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}},
            {"in": "header", "required": true, "name": "If-Match", "schema": {"type": "string"}}
        ],
        "responses": {
            "200": {"description": "The rule, now off", "headers": {"ETag": {"schema": {"type": "string"}}}, "content": {"application/json": {"schema": rule.clone()}}},
            "404": problem("Unknown, hidden or another member's rule"),
            "409": problem("The revision or binding moved"),
            "412": problem("If-Match is missing or not a revision")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::POST, DISABLE, post(rest_disable), disable_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_delete_route(out: &mut Contributions) -> Result<(), ModuleError> {
    let delete_op = operation(json!({
        "operationId": "deleteRule",
        "tags": ["workflows"],
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}},
            {"in": "header", "required": true, "name": "If-Match", "schema": {"type": "string"}}
        ],
        "responses": {
            "204": {"description": "The rule is gone"},
            "404": problem("Unknown, hidden or another member's rule"),
            "409": problem("The revision or binding moved"),
            "412": problem("If-Match is missing or not a revision")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::DELETE, ITEM, delete(rest_delete), delete_op).with_meta(
            RouteMeta::rest(&Method::DELETE).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_read_tools(
    out: &mut Contributions,
    rule: &Value,
    page: &Value,
    list_input: Value,
    get_input: Value,
) -> Result<(), ModuleError> {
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
    Ok(())
}

fn add_write_tools(
    out: &mut Contributions,
    rule: &Value,
    new_rule: Value,
    update_input: &Value,
    change_input: Value,
    deleted: Value,
) -> Result<(), ModuleError> {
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
    out.add(
        ToolSpec::builder(
            "update",
            "Change workflow rule",
            "Replace the source, shopping list and label of one of your own workflow rules that is off. Name the revision you saw; a stale revision fails with 409. A rule that is on cannot be changed. Changing the definition starts a new generation; the rule stays off.",
        )
        .title_in("de", "Eigene Regel ändern")
        .input_schema(update_input.clone())
        .output_schema(rule.clone())
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("PUT", ITEM)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "enable",
            "Turn on rule for a shared list",
            "Turn on one of your own workflow rules with the source, list and label you reviewed and the revision you saw. Each call asks for confirmation. While on, a drop below the minimum adds the label to the list that others in the household see, which tells them that stock is low. It uses a new generation and approval, and a stale revision or changed definition conflicts with 409.",
        )
        .title_in("de", "Regel für eine geteilte Liste einschalten")
        .always_confirm()
        .input_schema(update_input.clone())
        .output_schema(rule.clone())
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .rest_counterpart("POST", ENABLE)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "disable",
            "Turn off workflow rule",
            "Turn off one of your own workflow rules at the revision you saw. This also works after you lost access to its source or list. Turning off a rule that is already off changes nothing; pending runs stop without acting.",
        )
        .title_in("de", "Eigene Regel ausschalten")
        .input_schema(change_input.clone())
        .output_schema(rule.clone())
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, true, false))
        .rest_counterpart("POST", DISABLE)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "delete",
            "Delete workflow rule",
            "Delete one of your own workflow rules and its run history at the revision you saw. This works after access to its source or list ended and cannot be undone. A rule that is on is turned off first.",
        )
        .title_in("de", "Eigene Regel löschen")
        .input_schema(change_input)
        .output_schema(deleted)
        .output_trust(OutputTrust::Trusted)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, true, true, false))
        .rest_counterpart("DELETE", ITEM)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    Ok(())
}

pub(crate) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let rule = rule_schema();
    let page = page_schema();
    let new_rule = new_rule_schema();
    add_read_routes(out, &rule, &page)?;
    add_create_route(out, &rule, &new_rule)?;
    add_update_route(out, &rule, &new_rule)?;
    add_enable_route(out, &rule, &new_rule)?;
    add_disable_route(out, &rule)?;
    add_delete_route(out)?;
    add_read_tools(out, &rule, &page, list_input_schema(), get_input_schema())?;
    let update_input = update_input_schema();
    add_write_tools(
        out,
        &rule,
        new_rule,
        &update_input,
        change_input_schema(),
        delete_output_schema(),
    )
}
