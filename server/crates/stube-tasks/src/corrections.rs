//! REST routes and MCP tools that correct tasks.

use axum::{
    Extension,
    extract::{Path, State, rejection::PathRejection},
    response::Response,
    routing::{MethodRouter, put},
};
use http::Method;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, CoreProblem, IdempotencyCompletion, ModuleCtx, ModuleError, Problem, RouteMeta,
    RouteSpec, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolSpec},
    openapi::openapi::Components,
    route::IdempotencyMode,
};
use uuid::Uuid;

use crate::api::{self, EditChore, RenameItem, Write};

type Id = Result<Path<Uuid>, PathRejection>;

fn id(path: Id) -> Result<Uuid, Problem> {
    path.map(|Path(id)| id)
        .map_err(|_| Problem::core(CoreProblem::NotFound))
}

async fn rename_item(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<RenameItem>,
) -> Result<Response, Problem> {
    api::write(
        ctx,
        p,
        completion,
        saved,
        Write::RenameItem(id(path)?, input),
    )
    .await
}

async fn edit_chore(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<EditChore>,
) -> Result<Response, Problem> {
    api::write(
        ctx,
        p,
        completion,
        saved,
        Write::EditChore(id(path)?, input),
    )
    .await
}

/// One correction, declared once for REST and MCP.
struct Correction {
    method: Method,
    path: &'static str,
    operation_id: &'static str,
    action: &'static str,
    title: &'static str,
    description: &'static str,
    /// The component name and schema of the JSON body.
    body: Option<(&'static str, Value)>,
    /// The component name and schema of the reply.
    reply: (&'static str, Value),
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let text =
        json!({"type":"string","description":"1 to 200 characters after trimming whitespace."});
    let revision = json!({"type":"integer","format":"int64"});
    declare(
        out,
        put(rename_item),
        Correction {
            method: Method::PUT,
            path: "/shopping/{id}",
            operation_id: "renameShoppingItem",
            action: "rename_item",
            title: "Rename a task",
            description: "Rename a simple task using its current revision. Refresh on conflict.",
            body: Some((
                "RenameShoppingItem",
                json!({"type":"object","additionalProperties":false,"required":["label","revision"],
                    "properties":{"label":text,"revision":revision}}),
            )),
            reply: ("ShoppingItem", api::item_schema()),
        },
    )?;
    declare(
        out,
        put(edit_chore),
        Correction {
            method: Method::PUT,
            path: "/chores/{id}",
            operation_id: "editChore",
            action: "edit_chore",
            title: "Edit a weekly chore",
            description: "Set the name, next due date and assignee of a weekly chore using its current revision. Moving the date back corrects a mistaken completion.",
            body: Some((
                "EditChore",
                json!({"type":"object","additionalProperties":false,
                    "required":["title","due_on","assignee","revision"],"properties":{
                    "title":text,"due_on":{"type":"string","format":"date"},
                    "assignee":{"type":"string","description":"Global account ID from the household member list."},
                    "revision":revision}}),
            )),
            reply: ("WeeklyChore", api::chore_schema()),
        },
    )
}

fn declare(
    out: &mut Contributions,
    handler: MethodRouter<ModuleCtx>,
    c: Correction,
) -> Result<(), ModuleError> {
    let id = json!({"type":"string","format":"uuid"});
    let reference = |name: &str| json!({"$ref": format!("#/components/schemas/{name}")});
    let mut spec = json!({"operationId":c.operation_id,"tags":["tasks"],"parameters":[],
        "responses":{
            "200":{"description":"Confirmed change","content":{"application/json":{"schema":reference(c.reply.0)}}},
            "404":{"description":"Unknown or deleted"},
            "409":{"description":"Refresh before changing it"}}});
    let mut input =
        json!({"type":"object","additionalProperties":false,"required":[],"properties":{}});
    let mut schemas = serde_json::Map::new();
    if let Some((name, schema)) = &c.body {
        spec["requestBody"] =
            json!({"required":true,"content":{"application/json":{"schema":reference(name)}}});
        input = schema.clone();
        schemas.insert((*name).to_owned(), schema.clone());
    }
    if c.path.contains("{id}") {
        spec["parameters"] = json!([{"in":"path","name":"id","required":true,"schema":id,
            "description":"Module-local UUID."}]);
        input["properties"]["id"] = id;
        if let Some(required) = input["required"].as_array_mut() {
            required.insert(0, json!("id"));
        }
    }
    let components: Components = serde_json::from_value(json!({ "schemas": schemas }))
        .map_err(|e| ModuleError(e.to_string()))?;
    out.add(
        RouteSpec::new(1, c.method.clone(), c.path, handler, api::operation(spec)?)
            .with_components(components)
            .with_meta(
                RouteMeta::rest(&c.method).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    );
    out.add(
        ToolSpec::builder(c.action, c.title, c.description)
            .input_schema(input)
            .output_schema(c.reply.1)
            .output_trust(OutputTrust::UserControlled)
            .transactional_replay()
            .annotations(ToolAnnotations::new(false, false, false, false))
            .rest_counterpart(c.method.as_str(), c.path)
            .build()
            .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
