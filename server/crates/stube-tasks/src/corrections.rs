//! REST routes and MCP tools that correct tasks.

use axum::{
    Extension,
    extract::{
        Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    response::Response,
    routing::{MethodRouter, delete, post, put},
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

use crate::api::{self, Clear, EditChore, RenameItem, Revision, Write};
use crate::deletions::Kind;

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

type Seen = Result<Query<Revision>, QueryRejection>;

async fn remove(
    ctx: ModuleCtx,
    p: HouseholdPrincipal,
    (kind, path, seen): (Kind, Id, Seen),
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Query(seen) = seen.map_err(|e| api::invalid(&e))?;
    let input = Write::Delete(kind, id(path)?, seen);
    api::write(ctx, p, completion, saved, input).await
}

async fn delete_item(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    seen: Seen,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    remove(ctx, p, (Kind::Item, path, seen), completion, saved).await
}

async fn delete_chore(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    seen: Seen,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    remove(ctx, p, (Kind::Chore, path, seen), completion, saved).await
}

async fn delete_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    seen: Seen,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Query(seen) = seen.map_err(|e| api::invalid(&e))?;
    let input = Write::DeleteList(id(path)?, seen);
    api::write(ctx, p, completion, saved, input).await
}

async fn clear_completed(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Clear>,
) -> Result<Response, Problem> {
    api::write(ctx, p, completion, saved, Write::Clear(input)).await
}

async fn undo(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    api::write(ctx, p, completion, saved, Write::Restore(id(path)?)).await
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
    /// Whether the query string carries the revision the member saw.
    revision_query: bool,
    destructive: bool,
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
            revision_query: false,
            destructive: false,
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
            revision_query: false,
            destructive: false,
        },
    )?;
    deletion_routes(out)
}

fn deletion_routes(out: &mut Contributions) -> Result<(), ModuleError> {
    let count = json!({"type":"integer","format":"int64"});
    let deletion = json!({"type":"object","required":["deletion_id","count"],
        "properties":{"deletion_id":{"type":"string","format":"uuid"},"count":count}});
    for (handler, path, operation_id, action, title, description) in [
        (
            delete(delete_item),
            "/shopping/{id}",
            "deleteShoppingItem",
            "delete_item",
            "Delete a task",
            "Delete a simple task using its current revision. tasks_undo_delete brings it back for 30 days.",
        ),
        (
            delete(delete_chore),
            "/chores/{id}",
            "deleteChore",
            "delete_chore",
            "Delete a weekly chore",
            "Delete a weekly chore using its current revision. tasks_undo_delete brings it back for 30 days.",
        ),
    ] {
        declare(
            out,
            handler,
            Correction {
                method: Method::DELETE,
                path,
                operation_id,
                action,
                title,
                description,
                body: None,
                reply: ("TaskDeletion", deletion.clone()),
                revision_query: true,
                destructive: true,
            },
        )?;
    }
    declare(
        out,
        post(clear_completed),
        Correction {
            method: Method::POST,
            path: "/shopping/clear-completed",
            operation_id: "clearCompletedTasks",
            action: "clear_completed",
            title: "Clear completed tasks",
            description: "Delete every completed task in list_id or the default Shopping list. tasks_undo_delete brings them back for 30 days.",
            body: Some((
                "ClearCompletedTasks",
                json!({"type":"object","additionalProperties":false,"required":[],
                    "properties":{"list_id":{"type":"string","format":"uuid"}}}),
            )),
            reply: ("TaskDeletion", deletion),
            revision_query: false,
            destructive: true,
        },
    )?;
    declare(
        out,
        delete(delete_list),
        Correction {
            method: Method::DELETE,
            path: "/lists/{id}",
            operation_id: "deleteTaskList",
            action: "delete_list",
            title: "Delete a task list",
            description: "Delete a named list that holds no open or completed tasks, using its current revision. The original lists stay.",
            body: None,
            reply: (
                "DeletedTaskList",
                json!({"type":"object","required":["id"],
                    "properties":{"id":{"type":"string","format":"uuid"}}}),
            ),
            revision_query: true,
            destructive: true,
        },
    )?;
    declare(
        out,
        post(undo),
        Correction {
            method: Method::POST,
            path: "/deletions/{id}/restore",
            operation_id: "undoTaskDeletion",
            action: "undo_delete",
            title: "Undo a task deletion",
            description: "Bring back the tasks one delete or clear removed, by its deletion_id.",
            body: None,
            reply: (
                "RestoredTasks",
                json!({"type":"object","required":["restored"],"properties":{"restored":count}}),
            ),
            revision_query: false,
            destructive: false,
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
    let mut arguments = Vec::new();
    if c.path.contains("{id}") {
        spec["parameters"] = json!([{"in":"path","name":"id","required":true,"schema":id,
            "description":"Module-local UUID."}]);
        arguments.push(("id", id));
    }
    if c.revision_query {
        let revision = json!({"type":"integer","format":"int64"});
        if let Some(parameters) = spec["parameters"].as_array_mut() {
            parameters
                .push(json!({"in":"query","name":"revision","required":true,"schema":revision}));
        }
        arguments.push(("revision", revision));
    }
    for (name, schema) in arguments {
        input["properties"][name] = schema;
        if let Some(required) = input["required"].as_array_mut() {
            required.push(json!(name));
        }
    }
    schemas.insert(c.reply.0.to_owned(), c.reply.1.clone());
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
            .annotations(ToolAnnotations::new(false, c.destructive, false, false))
            .rest_counterpart(c.method.as_str(), c.path)
            .build()
            .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}
