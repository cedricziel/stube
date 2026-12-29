//! Household inventories backed by the module-bound Records service.
use std::sync::OnceLock;

use axum::{
    Extension,
    extract::{Path, State},
    http::header::ETAG,
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, Capability, Contributions, CoreProblem, IdempotencyCompletion, Manifest, Module,
    ModuleCtx, ModuleError, Principal, Problem, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{ToolCallCtx, ToolReplay},
    records::{Collection, Role},
};
use uuid::Uuid;

mod routes;

/// Optional household Tables module.
#[derive(Debug, Default)]
pub struct Tables(OnceLock<ModuleCtx>);

impl Module for Tables {
    fn manifest(&self) -> Manifest {
        Manifest::new("tables", env!("CARGO_PKG_VERSION"))
            .contract("^1.36")
            .default_enabled(false)
            .capabilities(&[Capability::Records, Capability::Mcp])
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        routes::contribute(out)
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.0
                .set(ctx)
                .map_err(|_| ModuleError("Tables already started".into()))
        })
    }

    fn call_tool<'a>(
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
            let request = serde_json::from_value(json!({(action):args}))
                .map_err(|_| Problem::core(CoreProblem::Validation))?;
            execute(ctx, call.principal(), request, call.replay()).await
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Title {
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {},
    Get { id: Uuid },
    Create(Title),
}

async fn execute(
    ctx: &ModuleCtx,
    actor: &Principal,
    request: Request,
    replay: Option<&ToolReplay>,
) -> Result<Value, Problem> {
    let records = ctx.records().map_err(|e| Problem::internal(&e))?;
    let ticket = match replay {
        Some(ToolReplay::Stored(value)) => {
            let saved: Collection =
                serde_json::from_value(value.clone()).map_err(|e| Problem::internal(&e))?;
            if records.open(actor, saved.id).await?.role != Role::Owner {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            return Ok(value.clone());
        }
        Some(ToolReplay::Execute(ticket)) => Some(ticket),
        None => None,
    };
    let table = match request {
        Request::List {} => return Ok(json!({"items": records.list(actor).await?})),
        Request::Get { id } => records.open(actor, id).await?,
        Request::Create(input) => records.create(actor, ticket, &input.title).await?,
    };
    Ok(json!(table))
}

async fn list(State(ctx): State<ModuleCtx>, p: HouseholdPrincipal) -> Result<Json<Value>, Problem> {
    execute(&ctx, &p, Request::List {}, None).await.map(Json)
}

async fn get(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::Get { id }, None, None).await
}

async fn create(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<Title>,
) -> Result<Response, Problem> {
    rest(&ctx, &p, Request::Create(input), ticket, saved).await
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
        ticket.map(|Extension(t)| ToolReplay::Execute(t))
    };
    let value = execute(ctx, actor, request, replay.as_ref()).await?;
    let tag = format!("\"{}\"", value["revision"]);
    let mut response = ([(ETAG, tag)], Json(value)).into_response();
    if let Some(Extension(stored)) = saved {
        response.extensions_mut().insert(stored);
    }
    Ok(response)
}
