//! REST routes and MCP tools for the Workflows run history service.

use axum::{
    Extension,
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
    Problem, RouteMeta, RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::path::Operation,
    route::IdempotencyMode,
};
use uuid::Uuid;

use super::{RETRY_PATH, RUN_PATH, RUNS_PATH, RunView, list, missing, read, replay, retry};
use crate::rules::stored_response;

async fn rest_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<Json<Page<RunView>>, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    let Query(request) = query.map_err(|_| Problem::core(CoreProblem::Validation))?;
    list(&ctx, &p, id, request).await.map(Json)
}

async fn rest_get(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
) -> Result<Json<RunView>, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    read(&ctx, &p, id).await.map(Json)
}

async fn rest_retry(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, PathRejection>,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| missing())?;
    if let Some(Extension(stored)) = saved {
        if stored.status < 200 || stored.status >= 300 {
            return stored_response(stored);
        }
        let body: Value = serde_json::from_slice(&stored.body)
            .map_err(|_| Problem::core(CoreProblem::Internal))?;
        let view = replay(&ctx, &p, &body).await?;
        let status = StatusCode::from_u16(stored.status)
            .map_err(|_| Problem::core(CoreProblem::Internal))?;
        let mut response = (status, Json(view)).into_response();
        response.extensions_mut().insert(stored);
        return Ok(response);
    }
    let ticket = completion.as_ref().map(|Extension(ticket)| ticket);
    let view = retry(&ctx, &p, id, ticket).await?;
    Ok((StatusCode::OK, Json(view)).into_response())
}

fn run_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "rule_id", "available", "status"],
        "properties": {
            "id": {"type": "string", "description": "Global run ID in the form stube:workflows:run:<UUID>"},
            "rule_id": {"type": "string", "description": "Global rule ID in the form stube:workflows:rule:<UUID>"},
            "available": {"type": "boolean", "description": "Reports access only: true while the member may still view the collection and list the run came from and their modules are on. When false, status is stopped and reason, uncertain, can_retry, created_at and updated_at are omitted."},
            "status": {"type": "string", "enum": ["pending", "running", "succeeded", "failed", "cancelled", "stopped"], "description": "The run's state. When available is false this is always stopped."},
            "reason": {
                "type": ["string", "null"],
                "enum": ["rule_changed", "access_ended", "temporary_failure", "interrupted", "not_accepted", null],
                "description": "Why the run did not report success: rule_changed when the rule changed or was turned off; access_ended when the rule's approval or access ended, or the rule was turned off while the run was acting; temporary_failure when a temporary failure left the result unknown; interrupted when its work ended before the run could report a result, for example because the work was cancelled or the worker stopped; not_accepted when the action did not accept the request or refused it. Null while waiting or after success. Omitted when available is false."
            },
            "uncertain": {"type": "boolean", "description": "True means the item may already be on the list. False on a succeeded run means it was added; on any other run it was not added. Omitted when available is false."},
            "can_retry": {"type": "boolean", "description": "True when the run may be retried: it is shown as failed for temporary_failure or interrupted, it was started by a workflow rule, and that rule is on and unchanged since the run. A retry can still be refused, for example when the run is no longer kept or when access to the source was removed and given back. After the rule is turned off and on again, this run can no longer be retried; the rule works for later additions only. Omitted when available is false."},
            "created_at": {"type": "string", "format": "date-time", "description": "When the run was created. Omitted when available is false."},
            "updated_at": {"type": "string", "format": "date-time", "description": "When the run last changed. Omitted when available is false."}
        }
    })
}

fn page_schema(run: &Value) -> Value {
    json!({
        "type": "object",
        "required": ["items", "next_cursor"],
        "properties": {
            "items": {"type": "array", "items": run.clone()},
            "next_cursor": {"type": ["string", "null"]}
        }
    })
}

fn list_input_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["rule_id"],
        "properties": {
            "rule_id": {"type": "string", "format": "uuid", "description": "Rule UUID, the last part of its global ID"},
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
            "id": {"type": "string", "format": "uuid", "description": "Run UUID, the last part of its global ID"}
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

fn add_routes(out: &mut Contributions, run: &Value, page: &Value) -> Result<(), ModuleError> {
    let list_op = operation(json!({
        "operationId": "listRuleRuns",
        "tags": ["workflows"],
        "description": "List the runs of one of your own rules, newest first. Each run shows its status, a safe reason when it did not report success, and whether the item may already be on the list. After access to the source or list the run came from ends, only IDs, availability and the generic stopped status remain.",
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Rule UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}},
            {"in": "query", "required": false, "name": "cursor", "schema": {"type": "string"}},
            {"in": "query", "required": false, "name": "limit", "schema": {"type": "integer", "minimum": 1, "maximum": 100}}
        ],
        "responses": {
            "200": {"description": "Your own rule's runs, newest first", "content": {"application/json": {"schema": page.clone()}}},
            "400": problem("Invalid cursor or limit"),
            "404": problem("Unknown, hidden or another member's rule")
        }
    }))?;
    let get_op = operation(json!({
        "operationId": "getRun",
        "tags": ["workflows"],
        "description": "Read one of your own runs. Each run shows its status, a safe reason when it did not report success, and whether the item may already be on the list. After access to the source or list the run came from ends, only its ID, rule ID, availability and generic stopped status remain.",
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Run UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}}
        ],
        "responses": {
            "200": {"description": "One of your own runs", "content": {"application/json": {"schema": run.clone()}}},
            "404": problem("Unknown, hidden or another member's run")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::GET, RUNS_PATH, get(rest_list), list_op)
            .with_meta(RouteMeta::rest(&Method::GET)),
    );
    let retry_op = operation(json!({
        "operationId": "retryRun",
        "tags": ["workflows"],
        "description": "Retry a failed run of one of your own workflow rules. An item already on the list is not added twice. Only a run shown as failed for a temporary failure or interrupted can be retried while its rule is on and unchanged since the run and the run is still kept. If access to the source was removed and given back, retry can be refused. After the rule is turned off and on again, this run can no longer be retried; the rule works for later additions only.",
        "parameters": [
            {"in": "path", "required": true, "name": "id", "description": "Run UUID, the last part of its global ID", "schema": {"type": "string", "format": "uuid"}}
        ],
        "responses": {
            "200": {"description": "The run, now waiting for a new attempt", "content": {"application/json": {"schema": run.clone()}}},
            "403": problem("Missing workflow scope, the source or list of the run is not available, or access to the source was removed and given back, which ended the run's permission. After the rule is turned off and on again, this run can no longer be retried; the rule works for later additions only"),
            "404": problem("Unknown, hidden or another member's run"),
            "409": problem("The rule is off or changed since the run, the run cannot be retried, or it is no longer kept")
        }
    }))?;
    out.add(
        RouteSpec::new(1, Method::GET, RUN_PATH, get(rest_get), get_op)
            .with_meta(RouteMeta::rest(&Method::GET)),
    );
    out.add(
        RouteSpec::new(1, Method::POST, RETRY_PATH, post(rest_retry), retry_op).with_meta(
            RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
        ),
    );
    Ok(())
}

fn add_tools(
    out: &mut Contributions,
    run: &Value,
    page: &Value,
    list_input: Value,
    get_input: Value,
) -> Result<(), ModuleError> {
    out.add(
        ToolSpec::builder(
            "list_runs",
            "Rule runs",
            "List the runs of one of your own workflow rules, newest first. Each run shows its status, a safe reason when it did not report success, and whether the item may already be on the list. uncertain true means the item may already be on the list, even though the run did not report success. After access to the source or list the run came from ends, only IDs, availability and the generic stopped status remain. Pass next_cursor as cursor to continue.",
        )
        .title_in("de", "Läufe einer Regel auflisten")
        .input_schema(list_input)
        .output_schema(page.clone())
        .output_trust(OutputTrust::Trusted)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", RUNS_PATH)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "get_run",
            "Workflow run",
            "Read one of your own workflow runs by its local UUID. Each run shows its status, a safe reason when it did not report success, and whether the item may already be on the list. uncertain true means the item may already be on the list, even though the run did not report success. After access to the source or list the run came from ends, only its ID, rule ID, availability and generic stopped status remain.",
        )
        .title_in("de", "Eigenen Lauf lesen")
        .input_schema(get_input.clone())
        .output_schema(run.clone())
        .output_trust(OutputTrust::Trusted)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", RUN_PATH)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    out.add(
        ToolSpec::builder(
            "retry_run",
            "Retry workflow run",
            "Retry one of your own workflow runs by its local UUID. An item already on the list is not added twice. Only a run shown as failed for a temporary failure or interrupted can be retried while its rule is on and unchanged since the run and the run is still kept; other states conflict with 409. If access to the source was removed and given back, retry can be refused. After the rule is turned off and on again, this run can no longer be retried; the rule works for later additions only.",
        )
        .title_in("de", "Eigenen Lauf erneut versuchen")
        .input_schema(get_input)
        .output_schema(run.clone())
        .output_trust(OutputTrust::Trusted)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, true, false))
        .rest_counterpart("POST", RETRY_PATH)
        .build()
        .map_err(|error| ModuleError(error.to_string()))?,
    );
    Ok(())
}

pub(crate) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let run = run_schema();
    let page = page_schema(&run);
    add_routes(out, &run, &page)?;
    add_tools(out, &run, &page, list_input_schema(), get_input_schema())
}
