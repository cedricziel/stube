//! Node stat, batch stat and path (files task 7.2, design D27).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::{Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{
    CoreProblem, ETag, FieldError, GlobalId, HouseholdTx, IfNoneMatch, ModuleCtx, Problem,
    RouteSpec, TxScope,
};
use uuid::Uuid;

use crate::items::{NODE_COLUMNS, NodeItem, NodeRow};
use crate::tree::{AuthzView, Chain, Kind, global_id};

/// The most ids one `POST /nodes/stat` accepts.
pub const MAX_STAT_IDS: usize = 100;

/// The body of `POST /nodes/stat`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatRequest {
    /// The global IDs to stat.
    pub ids: Vec<String>,
}

/// The answer of `POST /nodes/stat`: the visible items and every other id unchanged.
#[derive(Debug, Serialize)]
pub struct StatBody {
    /// The nodes the caller may view, in request order.
    pub items: Vec<NodeItem>,
    /// Missing and invisible ids alike, in request order.
    pub not_found: Vec<String>,
}

/// One node of a path.
#[derive(Debug, Serialize)]
pub struct PathItem {
    /// The node's global ID.
    pub id: String,
    /// `folder` or `file`.
    pub kind: &'static str,
    /// The name.
    pub name: String,
}

/// The answer of `GET /nodes/{id}/path`.
#[derive(Debug, Serialize)]
pub struct PathBody {
    /// The visible chain, outermost first; the node itself is last.
    pub items: Vec<PathItem>,
}

/// The item of node `id` as `principal` sees it, or `not-found`.
pub(crate) async fn item_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<NodeItem, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let Some(path) = chain.visible(tx, &view).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if !chain.is_live() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let item = NodeItem::from_row(row(tx, id).await?)?;
    Ok(item.with_parent(path.parent().map(|p| global_id(p.kind, p.id))))
}

/// The node row of `id`.
pub(crate) async fn row(tx: &mut HouseholdTx, id: Uuid) -> Result<NodeRow, Problem> {
    let sql = format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1"
    );
    sqlx::query_as::<_, NodeRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// `GET /nodes/{id}`: one node with its strong `ETag`.
///
/// # Errors
///
/// `not-found` for an invisible, trashed or missing node.
pub async fn stat(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_none_match: &IfNoneMatch,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = item_in(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    let etag = ETag::strong(u64::try_from(item.version).unwrap_or_default());
    if let Err(failed) = if_none_match.check(&etag) {
        return Ok(failed.into_response());
    }
    Ok((
        StatusCode::OK,
        [(header::ETAG, etag.header_value())],
        Json(item),
    )
        .into_response())
}

/// `POST /nodes/stat`: up to [`MAX_STAT_IDS`] ids, hiding missing and invisible ones alike.
///
/// # Errors
///
/// `validation` for more than [`MAX_STAT_IDS`] ids or an id that is not a Files node.
pub async fn batch_stat(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    request: StatRequest,
) -> Result<StatBody, Problem> {
    if request.ids.len() > MAX_STAT_IDS {
        return Err(Problem::validation([FieldError::new(
            "/ids",
            format!("at most {MAX_STAT_IDS} ids are allowed"),
        )]));
    }
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let mut items = Vec::new();
    let mut not_found = Vec::new();
    for raw in &request.ids {
        let id = node_id(raw)?;
        match item_in(ctx, &mut tx, principal, id).await {
            Ok(item) => items.push(item),
            Err(problem) if problem.type_uri() == CoreProblem::NotFound.type_uri() => {
                not_found.push(raw.clone());
            }
            Err(problem) => return Err(problem),
        }
    }
    tx.commit().await?;
    Ok(StatBody { items, not_found })
}

/// `GET /nodes/{id}/path`: the visible chain from the highest ancestor the caller sees.
///
/// # Errors
///
/// `not-found` for an invisible, trashed or missing node.
pub async fn path(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<PathBody, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let Some(chain) = Chain::load(&mut tx, id).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let path = chain
        .visible(&mut tx, &view)
        .await?
        .filter(|_| chain.is_live())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    tx.commit().await?;
    Ok(PathBody {
        items: path
            .nodes()
            .iter()
            .map(|node| PathItem {
                id: global_id(node.kind, node.id),
                kind: match node.kind {
                    Kind::Folder => "folder",
                    Kind::File => "file",
                },
                name: node.name.clone(),
            })
            .collect(),
    })
}

/// The UUID of a `stube:files:<folder|file>:<uuid>` id.
pub(crate) fn node_id(raw: &str) -> Result<Uuid, Problem> {
    let invalid = |detail: &str| Problem::validation([FieldError::new("/ids", detail.to_owned())]);
    let value: GlobalId = raw.parse().map_err(|_| invalid("not a global id"))?;
    if value.module() != crate::MODULE_ID || !matches!(value.type_name(), "folder" | "file") {
        return Err(invalid("not a Files node"));
    }
    Ok(value.uuid())
}

/// `GET /nodes/{id}`.
async fn stat_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    stat(&ctx, &principal, id, &if_none_match).await
}

/// `POST /nodes/stat`.
async fn batch_stat_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<StatBody>, Problem> {
    let request: StatRequest = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok(Json(batch_stat(&ctx, &principal, request).await?))
}

/// `GET /nodes/{id}/path`.
async fn path_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<PathBody>, Problem> {
    Ok(Json(path(&ctx, &principal, id).await?))
}

/// The node routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .build()
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/nodes/{id}",
            get(stat_route),
            op("statNode"),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/nodes/stat",
            post(batch_stat_route),
            op("batchStatNodes"),
        ),
        RouteSpec::new(
            1,
            Method::GET,
            "/nodes/{id}/path",
            get(path_route),
            op("nodePath"),
        ),
    ]
}
