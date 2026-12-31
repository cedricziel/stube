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
use crate::moves::Move;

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

async fn restore_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let input = Write::RestoreList(id(path)?);
    api::write(ctx, p, completion, saved, input).await
}

async fn take_over_list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let input = Write::TakeOver(id(path)?);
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

async fn move_item(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Move>,
) -> Result<Response, Problem> {
    let input = Write::Move(Kind::Item, id(path)?, input);
    api::write(ctx, p, completion, saved, input).await
}

async fn move_chore(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Id,
    completion: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Move>,
) -> Result<Response, Problem> {
    let input = Write::Move(Kind::Chore, id(path)?, input);
    api::write(ctx, p, completion, saved, input).await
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
    /// Whether an assistant asks before every call.
    always_confirm: bool,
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
            always_confirm: false,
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
            always_confirm: false,
        },
    )?;
    move_routes(out)?;
    deletion_routes(out)
}

fn move_routes(out: &mut Contributions) -> Result<(), ModuleError> {
    for (handler, path, operation_id, action, title, reply) in [
        (
            post(move_item),
            "/shopping/{id}/move",
            "moveShoppingItem",
            "move_item",
            "Move a task to another list",
            ("ShoppingItem", api::item_schema()),
        ),
        (
            post(move_chore),
            "/chores/{id}/move",
            "moveChore",
            "move_chore",
            "Move a weekly chore to another list",
            ("WeeklyChore", api::chore_schema()),
        ),
    ] {
        declare(
            out,
            handler,
            Correction {
                method: Method::POST,
                path,
                operation_id,
                action,
                title,
                description: "Move it to list_id from tasks_list_lists, using its current revision. In a shared list everyone in the household except guests sees it, in a private list only the caller, and in an added one those that its seen_by names. What a phone added, such as notes, goes with it. It gets a new ID, which the answer names, and the old one names nothing. A weekly chore whose person cannot use the new list goes to the caller. The person is asked each time.",
                body: Some((
                    "MoveTask",
                    json!({"type":"object","additionalProperties":false,"required":["list_id","revision"],
                        "properties":{"list_id":{"type":"string","format":"uuid"},
                            "revision":{"type":"integer","format":"int64"}}}),
                )),
                reply,
                revision_query: false,
                destructive: true,
                always_confirm: true,
            },
        )?;
    }
    Ok(())
}

fn deletion_routes(out: &mut Contributions) -> Result<(), ModuleError> {
    let deletion = json!({"type":"object","required":["deletion_id","count"],
        "properties":{"deletion_id":{"type":"string","format":"uuid"},
            "count":{"type":"integer","format":"int64"}}});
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
                always_confirm: false,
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
            always_confirm: false,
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
            description: "Delete a list using its current revision. An added one goes with its tasks for everyone who sees it, only by its owner, and tasks_restore_list brings both back for them alone within 30 days. One of the household has to be empty. The original lists and Private stay. The person is asked each time.",
            body: None,
            reply: (
                "DeletedTaskList",
                json!({"type":"object","required":["id"],
                    "properties":{"id":{"type":"string","format":"uuid"}}}),
            ),
            revision_query: true,
            destructive: true,
            always_confirm: true,
        },
    )?;
    declare(
        out,
        post(restore_list),
        Correction {
            method: Method::POST,
            path: "/lists/{id}/restore",
            operation_id: "restoreTaskList",
            action: "restore_list",
            title: "Restore a deleted task list",
            description: "Bring back a list that the person added and deleted in the last 30 days, with its tasks. tasks_list_lists shows them with deleted true.",
            body: None,
            reply: ("TaskList", api::list_schema()),
            revision_query: false,
            destructive: false,
            always_confirm: false,
        },
    )?;
    take_over_route(out)?;
    undo_route(out)
}

fn take_over_route(out: &mut Contributions) -> Result<(), ModuleError> {
    declare(
        out,
        post(take_over_list),
        Correction {
            method: Method::POST,
            path: "/lists/{id}/take-over",
            operation_id: "takeOverTaskList",
            action: "take_over_list",
            title: "Take over a task list",
            description: "Make the person the owner of a list whose owner is gone, where can_take_over is true, so that they can share, rename and delete it. Its tasks stay, and nobody gets or loses access. The person is asked each time.",
            body: None,
            reply: ("TaskList", api::list_schema()),
            revision_query: false,
            destructive: false,
            always_confirm: true,
        },
    )
}

fn undo_route(out: &mut Contributions) -> Result<(), ModuleError> {
    declare(
        out,
        post(undo),
        Correction {
            method: Method::POST,
            path: "/deletions/{id}/restore",
            operation_id: "undoTaskDeletion",
            action: "undo_delete",
            title: "Undo a task deletion",
            description: "Bring back the tasks one delete or clear removed, by its deletion_id, which is the id of a row of tasks_list_deletions.",
            body: None,
            reply: (
                "RestoredTasks",
                json!({"type":"object","required":["restored"],
                    "properties":{"restored":{"type":"integer","format":"int64"}}}),
            ),
            revision_query: false,
            destructive: false,
            always_confirm: false,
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
    let mut tool = ToolSpec::builder(c.action, c.title, c.description)
        .title_in("de", german_title(c.action))
        .input_schema(input)
        .output_schema(c.reply.1)
        .output_trust(OutputTrust::UserControlled)
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, c.destructive, false, false))
        .rest_counterpart(c.method.as_str(), c.path);
    if c.always_confirm {
        tool = tool.always_confirm();
    }
    out.add(tool.build().map_err(|e| ModuleError(e.to_string()))?);
    Ok(())
}

/// The title on the German consent page; `consent_words` fails for a tool without one.
fn german_title(action: &str) -> &'static str {
    match action {
        "rename_item" => "Aufgabe umbenennen",
        "edit_chore" => "Wöchentliche Hausarbeit bearbeiten",
        "move_item" => "Aufgabe in eine andere Liste verschieben",
        "move_chore" => "Wöchentliche Hausarbeit in eine andere Liste verschieben",
        "delete_item" => "Aufgabe löschen",
        "delete_chore" => "Wöchentliche Hausarbeit löschen",
        "clear_completed" => "Erledigte Aufgaben entfernen",
        "delete_list" => "Aufgabenliste löschen",
        "restore_list" => "Gelöschte Aufgabenliste wiederherstellen",
        "take_over_list" => "Aufgabenliste übernehmen",
        "undo_delete" => "Löschen einer Aufgabe rückgängig machen",
        _ => "",
    }
}
