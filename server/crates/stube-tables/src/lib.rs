//! Household inventories backed by the module-bound Records service.
use std::{collections::BTreeMap, io, sync::OnceLock};

use axum::{
    Extension,
    body::Body,
    extract::{Path, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_MATCH},
    },
    response::{IntoResponse, Response},
};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, CoreProblem, GlobalId, IdempotencyCompletion,
    Manifest, Migration, Module, ModuleCtx, ModuleError, ObjectResolver, Principal, Problem,
    StoredResponse,
    http::{HouseholdPrincipal, Json},
    mcp::{ResourceContents, ToolCallCtx, ToolReplay},
    records::{Collection, FieldKind, Records, Role, SchemaChange, Snapshot, Value as Cell},
    surface::{ClientSurface, NavEntry},
    time::OffsetDateTime,
};
use uuid::Uuid;

pub mod apps;
mod resolve;
mod routes;
mod rows;

/// Optional household Tables module.
#[derive(Debug, Default)]
pub struct Tables(OnceLock<ModuleCtx>);

impl Module for Tables {
    fn manifest(&self) -> Manifest {
        Manifest::new("tables", env!("CARGO_PKG_VERSION"))
            .contract("^1.52")
            .default_enabled(false)
            .capabilities(&[
                Capability::Records,
                Capability::RecordComparisons,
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
        out.add::<Box<dyn ObjectResolver>>(Box::new(resolve::Resolver));
        out.add(stube_web_embed::bundle!("web/dist"));
        out.add(
            ClientSurface::new()
                .dynamic_apps()
                .nav_entry(NavEntry::new("Tables", "grid").named("de", "Tabellen"))
                .route("/tables")
                .route("/tables/table/{id}")
                .route("/tables/app/{id}"),
        );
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
            let request = parse(action, args)?;
            execute(ctx, call.principal(), request, call.replay()).await
        })
    }

    fn read_resource<'a>(
        &'a self,
        ctx: &'a dyn ToolCallCtx,
        id: GlobalId,
    ) -> BoxFuture<'a, Result<ResourceContents, Problem>> {
        Box::pin(async move {
            if id.module() != "tables" || id.type_name() != "collection" {
                return Err(Problem::core(CoreProblem::NotFound));
            }
            let module = self
                .0
                .get()
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            let snapshot = module
                .records()
                .map_err(|e| Problem::internal(&e))?
                .export(ctx.principal(), id.uuid())
                .await?;
            let bytes = archive_bytes(snapshot, id.uuid()).await?;
            Ok(ResourceContents::blob(
                id.to_string(),
                "application/zip",
                bytes,
            ))
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Title {
    title: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GrantRole {
    role: Role,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewApp {
    table_id: Uuid,
    name: String,
    icon: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {},
    ListRows {
        id: Uuid,
        filters: rows::Filters,
    },
    GetRow {
        id: Uuid,
        row: Uuid,
    },
    AddRow {
        id: Uuid,
        cells: BTreeMap<Uuid, Cell>,
    },
    EditRow {
        id: Uuid,
        row: Uuid,
        revision: i64,
        cells: BTreeMap<Uuid, Option<Cell>>,
    },
    DeleteRow {
        id: Uuid,
        row: Uuid,
        revision: i64,
    },
    Get {
        id: Uuid,
    },
    Read {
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
    ListMembers {
        id: Uuid,
    },
    Share {
        id: Uuid,
        account: AccountId,
        revision: i64,
        role: Role,
    },
    Revoke {
        id: Uuid,
        account: AccountId,
        revision: i64,
    },
    ListApps {},
    GetApp {
        id: Uuid,
    },
    PublishApp(NewApp),
    UnpublishApp {
        id: Uuid,
    },
}

impl Request {
    fn is_app(&self) -> bool {
        matches!(
            self,
            Self::ListApps {}
                | Self::GetApp { .. }
                | Self::PublishApp(_)
                | Self::UnpublishApp { .. }
        )
    }
}

fn parse(action: &str, args: Value) -> Result<Request, Problem> {
    if action == "list_rows" {
        let mut filters = args;
        let id = filters
            .as_object_mut()
            .and_then(|fields| fields.remove("id"))
            .ok_or_else(|| Problem::core(CoreProblem::Validation))?;
        return serde_json::from_value(json!({"list_rows":{"id":id,"filters":filters}}))
            .map_err(|_| Problem::core(CoreProblem::Validation));
    }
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
            if !replay_allowed(ctx, records, actor, &request, value).await? {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            return Ok(value.clone());
        }
        Some(ToolReplay::Execute(ticket)) => Some(ticket),
        None => None,
    };
    dispatch(ctx, records, actor, request, ticket).await
}

async fn replay_allowed(
    ctx: &ModuleCtx,
    records: &dyn Records,
    actor: &Principal,
    request: &Request,
    saved: &Value,
) -> Result<bool, Problem> {
    Ok(match request {
        Request::AddRow { id, .. }
        | Request::EditRow { id, .. }
        | Request::DeleteRow { id, .. } => matches!(
            records.open(actor, *id).await?.role,
            Role::Owner | Role::Editor
        ),
        Request::PublishApp(_) | Request::UnpublishApp { .. } => {
            let entry: apps::App =
                serde_json::from_value(saved.clone()).map_err(|e| Problem::internal(&e))?;
            apps::reauthorize(ctx, actor, entry.table_id).await?;
            true
        }
        Request::ListApps {} | Request::GetApp { .. } => false,
        Request::Read { id } => {
            export_link(records, actor, *id).await?;
            true
        }
        _ => {
            let collection: Collection =
                serde_json::from_value(saved.clone()).map_err(|e| Problem::internal(&e))?;
            records.open(actor, collection.id).await?.role == Role::Owner
        }
    })
}

async fn export_link(
    records: &dyn Records,
    actor: &Principal,
    id: Uuid,
) -> Result<String, Problem> {
    records.open(actor, id).await?;
    Ok(format!("stube:tables:collection:{id}"))
}

async fn dispatch(
    ctx: &ModuleCtx,
    records: &dyn Records,
    actor: &Principal,
    request: Request,
    ticket: Option<&IdempotencyCompletion>,
) -> Result<Value, Problem> {
    let value = match request {
        Request::List {} => json!({"items": records.list(actor).await?}),
        Request::ListRows { id, filters } => {
            json!(records.query(actor, id, filters.query()?).await?)
        }
        Request::ListMembers { id } => json!({"items": records.grants(actor, id).await?}),
        Request::Get { id } => json!(records.open(actor, id).await?),
        Request::Read { id } => json!({"uri": export_link(records, actor, id).await?}),
        Request::GetRow { id, row } => json!(records.get(actor, id, row).await?),
        Request::AddRow { id, cells } => json!(records.insert(actor, ticket, id, cells).await?),
        Request::EditRow {
            id,
            row,
            revision,
            cells,
        } => json!(
            records
                .patch(actor, ticket, id, row, revision, cells)
                .await?
        ),
        Request::DeleteRow { id, row, revision } => {
            json!(records.delete(actor, ticket, id, row, revision).await?)
        }
        Request::Create(input) => json!(records.create(actor, ticket, &input.title).await?),
        Request::Rename {
            id,
            revision,
            title,
        } => json!(
            records
                .alter(actor, ticket, id, revision, SchemaChange::Rename(title))
                .await?
        ),
        Request::AddField {
            id,
            revision,
            name,
            kind,
        } => json!(
            records
                .alter(
                    actor,
                    ticket,
                    id,
                    revision,
                    SchemaChange::Add { name, kind },
                )
                .await?
        ),
        Request::RenameField {
            id,
            revision,
            field,
            name,
        } => json!(
            records
                .alter(
                    actor,
                    ticket,
                    id,
                    revision,
                    SchemaChange::RenameField { id: field, name },
                )
                .await?
        ),
        Request::Share {
            id,
            account,
            revision,
            role,
        } => json!(
            records
                .grant(actor, ticket, id, revision, account, Some(role))
                .await?
        ),
        Request::Revoke {
            id,
            account,
            revision,
        } => json!(
            records
                .grant(actor, ticket, id, revision, account, None)
                .await?
        ),
        Request::ListApps {} => json!({
            "items": apps::list(ctx, actor)
                .await?
                .into_iter()
                .map(|app| json!({"id":app.id,"name":app.name,"icon":app.icon}))
                .collect::<Vec<_>>()
        }),
        Request::GetApp { id } => json!(apps::get(ctx, actor, id).await?),
        Request::PublishApp(input) => json!(
            apps::publish(ctx, actor, input.table_id, &input.name, &input.icon, ticket).await?
        ),
        Request::UnpublishApp { id } => json!(apps::unpublish(ctx, actor, id, ticket).await?),
    };
    Ok(value)
}

/// MCP `resources/read` returns a base64 JSON blob that the host holds in memory, so keep it
/// to the Files resource limit of 4 MiB; larger tables stream over the REST export route.
const MAX_RESOURCE_ARCHIVE: usize = 4 * 1024 * 1024;

async fn export(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let snapshot = ctx
        .records()
        .map_err(|e| Problem::internal(&e))?
        .export(&p, id)
        .await?;
    let body = Body::from_stream(stube_zip_stream::stream(move |writer| async move {
        write_archive(snapshot, writer)
            .await
            .map_err(|_| io::Error::other("table export failed"))
    }));
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(response)
}

fn snapshot_chunks(
    snapshot: Box<dyn Snapshot>,
) -> impl futures_util::Stream<Item = Result<bytes::Bytes, io::Error>> {
    futures_util::stream::unfold(Some(snapshot), |state| async move {
        let mut snapshot = state?;
        match snapshot.next().await {
            Ok(Some(chunk)) => Some((Ok(bytes::Bytes::from(chunk)), Some(snapshot))),
            Ok(None) => None,
            Err(problem) => Some((Err(io::Error::other(problem.type_uri().to_owned())), None)),
        }
    })
}

async fn write_archive(
    snapshot: Box<dyn Snapshot>,
    mut zip: stube_zip_stream::Writer,
) -> Result<(), Problem> {
    let schema = std::str::from_utf8(snapshot.schema())
        .map_err(|error| Problem::internal(&error))?
        .to_owned();
    let at = OffsetDateTime::now_utc();
    stube_zip_stream::write_text(&mut zip, "schema.json", at, &schema)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let rows = Box::pin(snapshot_chunks(snapshot));
    stube_zip_stream::write_stream(&mut zip, "rows.jsonl", at, rows)
        .await
        .map_err(|error| Problem::internal(&error))?;
    stube_zip_stream::finish(zip)
        .await
        .map_err(|error| Problem::internal(&error))
}

async fn archive_bytes(snapshot: Box<dyn Snapshot>, id: Uuid) -> Result<Vec<u8>, Problem> {
    let mut stream = Box::pin(stube_zip_stream::stream(move |writer| async move {
        write_archive(snapshot, writer)
            .await
            .map_err(|_| io::Error::other("table export failed"))
    }));
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|error| Problem::internal(&error))?;
        if chunk.len() > MAX_RESOURCE_ARCHIVE.saturating_sub(bytes.len()) {
            return Err(Problem::core(CoreProblem::PayloadTooLarge)
                .with_detail(format!("Download via /api/tables/v1/tables/{id}/export")));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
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
    path: Result<Path<BTreeMap<String, Uuid>>, axum::extract::rejection::PathRejection>,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(mut args): Json<serde_json::Map<String, Value>>,
) -> Result<Response, Problem> {
    let Path(ids) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    if ["id", "field", "row", "revision"]
        .iter()
        .any(|key| args.contains_key(*key))
    {
        return Err(Problem::core(CoreProblem::Validation));
    }
    args.extend(ids.into_iter().map(|(key, id)| (key, json!(id))));
    if action != "add_row" {
        args.insert("revision".into(), json!(revision(&headers)?));
    }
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
    let tagged = !request.is_app();
    let value = execute(ctx, actor, request, replay.as_ref()).await?;
    let mut response = if tagged {
        let tag = format!("\"{}\"", value["revision"]);
        ([(ETAG, tag)], Json(value)).into_response()
    } else {
        Json(value).into_response()
    };
    if let Some(Extension(stored)) = saved {
        response.extensions_mut().insert(stored);
    }
    Ok(response)
}

async fn list_apps(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
) -> Result<Json<Value>, Problem> {
    execute(&ctx, &p, Request::ListApps {}, None)
        .await
        .map(Json)
}

async fn get_app(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::GetApp { id }, None, None).await
}

async fn publish_app(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(input): Json<NewApp>,
) -> Result<Response, Problem> {
    rest(&ctx, &p, Request::PublishApp(input), ticket, saved).await
}

async fn unpublish_app(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::UnpublishApp { id }, ticket, saved).await
}

fn revision(headers: &HeaderMap) -> Result<i64, Problem> {
    let mut tags = headers.get_all(IF_MATCH).iter();
    tags.next()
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
        .ok_or_else(|| Problem::core(CoreProblem::PreconditionFailed))
}
async fn list_rows(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
    query: Result<axum::extract::Query<rows::Filters>, axum::extract::rejection::QueryRejection>,
) -> Result<Json<Value>, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let axum::extract::Query(filters) =
        query.map_err(|_| Problem::core(CoreProblem::Validation))?;
    execute(&ctx, &p, Request::ListRows { id, filters }, None)
        .await
        .map(Json)
}

async fn get_row(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<(Uuid, Uuid)>, axum::extract::rejection::PathRejection>,
) -> Result<Response, Problem> {
    let Path((id, row)) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(&ctx, &p, Request::GetRow { id, row }, None, None).await
}

async fn delete_row(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<(Uuid, Uuid)>, axum::extract::rejection::PathRejection>,
    headers: HeaderMap,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let Path((id, row)) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    rest(
        &ctx,
        &p,
        Request::DeleteRow {
            id,
            row,
            revision: revision(&headers)?,
        },
        ticket,
        saved,
    )
    .await
}

fn member_path(
    path: Result<Path<(Uuid, String)>, axum::extract::rejection::PathRejection>,
) -> Result<(Uuid, AccountId), Problem> {
    let Path((id, account)) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    let account: AccountId = account
        .parse()
        .map_err(|_| Problem::core(CoreProblem::NotFound))?;
    Ok((id, account))
}

async fn list_members(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<Uuid>, axum::extract::rejection::PathRejection>,
) -> Result<Json<Value>, Problem> {
    let Path(id) = path.map_err(|_| Problem::core(CoreProblem::NotFound))?;
    execute(&ctx, &p, Request::ListMembers { id }, None)
        .await
        .map(Json)
}

async fn share(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<(Uuid, String)>, axum::extract::rejection::PathRejection>,
    headers: HeaderMap,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
    Json(body): Json<GrantRole>,
) -> Result<Response, Problem> {
    let (id, account) = member_path(path)?;
    rest(
        &ctx,
        &p,
        Request::Share {
            id,
            account,
            revision: revision(&headers)?,
            role: body.role,
        },
        ticket,
        saved,
    )
    .await
}

async fn revoke(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    path: Result<Path<(Uuid, String)>, axum::extract::rejection::PathRejection>,
    headers: HeaderMap,
    ticket: Option<Extension<IdempotencyCompletion>>,
    saved: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let (id, account) = member_path(path)?;
    rest(
        &ctx,
        &p,
        Request::Revoke {
            id,
            account,
            revision: revision(&headers)?,
        },
        ticket,
        saved,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_declares_records() {
        assert!(
            Tables::default()
                .manifest()
                .capabilities
                .contains(&Capability::Records)
        );
    }

    #[test]
    fn manifest_declares_record_comparisons() {
        assert!(
            Tables::default()
                .manifest()
                .capabilities
                .contains(&Capability::RecordComparisons)
        );
    }
}
