//! Household inventories backed by the module-bound Records service.
use std::sync::OnceLock;

use axum::{
    Extension,
    extract::{Path, State},
    http::{
        HeaderMap,
        header::{ETAG, IF_MATCH},
    },
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, Capability, Contributions, CoreProblem, IdempotencyCompletion, Manifest, Migration,
    Module, ModuleCtx, ModuleError, Principal, Problem, StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{ToolCallCtx, ToolReplay},
    records::{Collection, FieldKind, Role, SchemaChange},
    surface::ClientSurface,
};
use uuid::Uuid;

mod app_api;
pub mod apps;
mod routes;

/// Optional household Tables module.
#[derive(Debug, Default)]
pub struct Tables(OnceLock<ModuleCtx>);

impl Module for Tables {
    fn manifest(&self) -> Manifest {
        Manifest::new("tables", env!("CARGO_PKG_VERSION"))
            .contract("^1.37")
            .default_enabled(false)
            .capabilities(&[
                Capability::Records,
                Capability::Mcp,
                Capability::Db,
                Capability::Authz,
            ])
    }

    fn migrations(&self) -> &'static [Migration] {
        &[Migration {
            version: 1,
            name: "apps",
            sql: include_str!("../migrations/0001_apps.sql"),
        }]
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        out.add(apps::app_type());
        out.add(ClientSurface::new().dynamic_apps());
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
            if app_api::owns(action) {
                return app_api::call(ctx, call, action, args).await;
            }
            let request = parse(action, args)?;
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
    Get {
        id: Uuid,
    },
    Create(Title),
    Rename {
        id: Uuid,
        revision: i64,
        title: String,
    },
    AddField {
        id: Uuid,
        revision: i64,
        name: String,
        kind: FieldKind,
    },
    RenameField {
        id: Uuid,
        revision: i64,
        field: Uuid,
        name: String,
    },
}

fn parse(action: &str, args: Value) -> Result<Request, Problem> {
    serde_json::from_value(Value::Object(
        [(action.to_owned(), args)].into_iter().collect(),
    ))
    .map_err(|_| Problem::core(CoreProblem::Validation))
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
        Request::Rename {
            id,
            revision,
            title,
        } => {
            records
                .alter(actor, ticket, id, revision, SchemaChange::Rename(title))
                .await?
        }
        Request::AddField {
            id,
            revision,
            name,
            kind,
        } => {
            records
                .alter(
                    actor,
                    ticket,
                    id,
                    revision,
                    SchemaChange::Add { name, kind },
                )
                .await?
        }
        Request::RenameField {
            id,
            revision,
            field,
            name,
        } => {
            records
                .alter(
                    actor,
                    ticket,
                    id,
                    revision,
                    SchemaChange::RenameField { id: field, name },
                )
                .await?
        }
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

// Only the path and If-Match may identify the edit target and its revision.
async fn alter(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    (Extension(action), headers): (Extension<&'static str>, HeaderMap),
    path: Result<
        Path<std::collections::BTreeMap<String, Uuid>>,
        axum::extract::rejection::PathRejection,
    >,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(mut args): Json<serde_json::Map<String, Value>>,
) -> Result<Response, Problem> {
    let Path(ids) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let mut tags = headers.get_all(IF_MATCH).iter();
    let revision = tags
        .next()
        .and_then(stube_sdk::ETag::parse)
        .as_ref()
        .map(stube_sdk::ETag::opaque)
        .map(|s| {
            stube_sdk::ETAG_CODINGS
                .iter()
                .find_map(|coding| s.strip_suffix(coding)?.strip_suffix('-'))
                .unwrap_or(s)
        })
        .and_then(|s| s.parse::<i64>().ok().filter(|n| n.to_string() == s))
        .filter(|_| tags.next().is_none())
        .ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))?;
    if ["id", "field", "revision"]
        .iter()
        .any(|key| args.contains_key(*key))
    {
        return Err(Problem::core(CoreProblem::Validation));
    }
    args.extend(ids.into_iter().map(|(key, id)| (key, json!(id))));
    args.insert("revision".into(), json!(revision));
    let request = parse(action, Value::Object(args))?;
    rest(&ctx, &p, request, ticket, saved).await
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
