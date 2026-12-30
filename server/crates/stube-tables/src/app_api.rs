//! REST and MCP adapters for launcher publications. Both call [`crate::apps`].
use axum::{
    Extension,
    body::Body,
    extract::{Path, State},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, GlobalId, IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{ToolCallCtx, ToolReplay},
};
use uuid::Uuid;

use crate::apps::{self, App};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewApp {
    table_id: Uuid,
    name: String,
    icon: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    ListApps {},
    GetApp { id: Uuid },
    PublishApp(NewApp),
    UnpublishApp { id: Uuid },
}

#[derive(Serialize)]
struct LauncherEntry {
    id: GlobalId,
    name: String,
    icon: String,
}

fn parse(action: &str, args: Value) -> Result<Request, Problem> {
    serde_json::from_value(Value::Object(
        [(action.to_owned(), args)].into_iter().collect(),
    ))
    .map_err(|_| Problem::core(CoreProblem::Validation))
}

pub(super) fn owns(action: &str) -> bool {
    matches!(
        action,
        "list_apps" | "get_app" | "publish_app" | "unpublish_app"
    )
}

async fn listing(ctx: &ModuleCtx, actor: &Principal) -> Result<Value, Problem> {
    let items: Vec<LauncherEntry> = apps::list(ctx, actor)
        .await?
        .into_iter()
        .map(|app| LauncherEntry {
            id: app.id,
            name: app.name,
            icon: app.icon,
        })
        .collect();
    Ok(json!({"items": items}))
}

async fn execute(
    ctx: &ModuleCtx,
    actor: &Principal,
    request: Request,
    replay: Option<&ToolReplay>,
) -> Result<Value, Problem> {
    let mutation = matches!(
        &request,
        Request::PublishApp(_) | Request::UnpublishApp { .. }
    );
    let ticket = if mutation {
        match replay {
            Some(ToolReplay::Stored(value)) => {
                let entry: App =
                    serde_json::from_value(value.clone()).map_err(|e| Problem::internal(&e))?;
                apps::reauthorize(ctx, actor, entry.table_id).await?;
                return Ok(value.clone());
            }
            Some(ToolReplay::Execute(ticket)) => Some(ticket),
            None => None,
        }
    } else {
        None
    };
    match request {
        Request::ListApps {} => listing(ctx, actor).await,
        Request::GetApp { id } => Ok(json!(apps::get(ctx, actor, id).await?)),
        Request::PublishApp(input) => {
            let entry =
                apps::publish(ctx, actor, input.table_id, &input.name, &input.icon, ticket).await?;
            Ok(json!(entry))
        }
        Request::UnpublishApp { id } => {
            let entry = apps::unpublish(ctx, actor, id, ticket).await?;
            Ok(json!(entry))
        }
    }
}

fn stored_response(stored: StoredResponse) -> Result<Response, Problem> {
    let mut builder = Response::builder().status(stored.status);
    for (name, value) in &stored.headers {
        builder = builder.header(name, value);
    }
    let mut response = builder
        .body(Body::from(stored.body.clone()))
        .map_err(|e| Problem::internal(&e))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

async fn rest(
    ctx: &ModuleCtx,
    actor: &Principal,
    request: Request,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let replay = if let Some(Extension(stored)) = &saved {
        Some(ToolReplay::Stored(
            serde_json::from_slice(&stored.body).map_err(|e| Problem::internal(&e))?,
        ))
    } else {
        ticket.map(|Extension(ticket)| ToolReplay::Execute(ticket))
    };
    let value = execute(ctx, actor, request, replay.as_ref()).await?;
    if let Some(Extension(stored)) = saved {
        return stored_response(stored);
    }
    Ok(Json(value).into_response())
}

pub(super) async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
) -> Result<Response, Problem> {
    rest(&ctx, &p, Request::ListApps {}, None, None).await
}

pub(super) async fn get(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::GetApp { id }, None, None).await
}

pub(super) async fn publish(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<NewApp>,
) -> Result<Response, Problem> {
    rest(&ctx, &p, Request::PublishApp(input), ticket, saved).await
}

pub(super) async fn unpublish(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::UnpublishApp { id }, ticket, saved).await
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    let request = parse(action, args)?;
    execute(ctx, call.principal(), request, call.replay()).await
}
