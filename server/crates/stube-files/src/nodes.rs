//! Node stat, batch stat and path (files task 7.2, design D27).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::{Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{Access, Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{
    CoreProblem, ETag, FieldError, GlobalId, HouseholdTx, IfMatch, IfNoneMatch, ModuleCtx, Problem,
    RouteSpec, TxScope,
};
use uuid::Uuid;

use crate::items::{NODE_COLUMNS, NodeItem, NodeRow};
use crate::names::Name;
use crate::tree::{AuthzView, Chain, Kind, OnConflict, Resolved, global_id, resolve_name};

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

/// The body of `PATCH /nodes/{id}`: a rename, a move, or both.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchNode {
    /// The new name.
    pub name: Option<String>,
    /// The destination folder's global ID.
    pub parent: Option<String>,
    /// How to resolve a sibling name conflict.
    #[serde(default)]
    pub on_conflict: OnConflict,
}

/// `PATCH /nodes/{id}`: renames and/or moves a node.
///
/// # Errors
///
/// `not-found` for a missing, trashed or invisible node or destination, `forbidden`
/// without `delete` on the node or `edit` on the destination (or for a space root),
/// `409 files:cycle` when the destination is the node or below it, `409 files:too-deep`
/// past [`crate::tree::MAX_DEPTH`], `412 precondition-failed` for a stale `If-Match`, `validation`
/// for a bad name or an empty change.
pub async fn patch(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_match: &IfMatch,
    request: PatchNode,
) -> Result<NodeItem, Problem> {
    if request.name.is_none() && request.parent.is_none() {
        return Err(Problem::validation([FieldError::new(
            "",
            "give `name`, `parent`, or both",
        )]));
    }
    let change = Change {
        parent: request.parent.as_deref().map(node_id).transpose()?,
        name: request
            .name
            .as_deref()
            .map(|name| Name::parse(name, "/name"))
            .transpose()?,
        on_conflict: request.on_conflict,
    };
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = patch_in(ctx, &mut tx, principal, id, if_match, change).await?;
    tx.commit().await?;
    Ok(item)
}

/// The requested rename and/or move of [`patch`].
struct Change {
    parent: Option<Uuid>,
    name: Option<Name>,
    on_conflict: OnConflict,
}

/// [`patch`] in `tx`.
async fn patch_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_match: &IfMatch,
    change: Change,
) -> Result<NodeItem, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(not_found());
    };
    let Some(current_parent) = chain.node().parent else {
        // A space root has no parent tuple and is neither renamed nor moved.
        return Err(Problem::core(CoreProblem::Forbidden));
    };
    let parent = change.parent.unwrap_or(current_parent);
    let moved = parent != current_parent;
    // Lock the source and the destination in a fixed order, so two moves in opposite
    // directions take the same locks in the same order and one then sees the other.
    let mut ids = vec![id, parent];
    ids.sort_unstable();
    ids.dedup();
    let locked = lock_nodes(tx, &ids).await?;
    // The checks below read the locked rows, not the snapshot from before the locks.
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(not_found());
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    if !chain.is_live() || chain.visible(tx, &view).await?.is_none() {
        return Err(not_found());
    }
    allow(authz, tx, principal, "delete", chain.node().object()).await?;
    let space = if moved {
        destination(ctx, tx, principal, id, parent, &view, &locked).await?
    } else {
        locked
            .iter()
            .find(|row| row.0 == id)
            .ok_or_else(not_found)?
            .2
    };
    let version = locked
        .iter()
        .find(|row| row.0 == id)
        .ok_or_else(not_found)?
        .3;
    if_match.check(&ETag::strong(u64::try_from(version).unwrap_or_default()))?;
    let name = match change.name {
        Some(name) => name,
        None => Name::parse(&chain.node().name, "/name")?,
    };
    let resolved = resolve_name(tx, parent, name, Some(id), change.on_conflict, false).await?;
    // `resolve_name` refuses `replace` for a move or rename.
    let Resolved::Free(name) = resolved else {
        return Err(Problem::core(CoreProblem::Internal));
    };
    write_node(tx, principal, id, parent, space, &name).await?;
    if moved {
        let object = chain.node().object();
        authz
            .write(
                tx,
                principal,
                &[TupleWrite::permanent(TupleKey::new(
                    object.clone(),
                    "parent",
                    SubjectRef::new("files/folder", parent),
                ))],
                &[TupleKey::new(
                    object,
                    "parent",
                    SubjectRef::new("files/folder", current_parent),
                )],
            )
            .await?;
    }
    item_in(ctx, tx, principal, id).await
}

/// Locks `ids` in one order and returns `(id, parent, space, version)` for each.
async fn lock_nodes(
    tx: &mut HouseholdTx,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, Option<Uuid>, Uuid, i64)>, Problem> {
    let rows: Vec<(Uuid, Option<Uuid>, Uuid, i64)> = sqlx::query_as(
        "SELECT id, parent_id, space_id, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1) \
         ORDER BY id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if rows.len() != ids.len() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(rows)
}

/// Checks the move of `source` into `parent` and returns the destination's space.
async fn destination(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    source: Uuid,
    parent: Uuid,
    view: &AuthzView<'_>,
    locked: &[(Uuid, Option<Uuid>, Uuid, i64)],
) -> Result<Uuid, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let Some(target) = Chain::load(tx, parent).await? else {
        return Err(not_found());
    };
    if target.node().kind != Kind::Folder {
        return Err(Problem::module(
            "files",
            "not-a-folder",
            StatusCode::CONFLICT,
            "This item is a file, not a folder",
        ));
    }
    if !target.is_live() || target.visible(tx, view).await?.is_none() {
        return Err(not_found());
    }
    allow(ctx.authz()?, tx, principal, "edit", target.node().object()).await?;
    if parent == source || target.nodes().iter().any(|ancestor| ancestor.id == source) {
        return Err(crate::tree::cycle());
    }
    target.check_room_below(subtree_height(tx, source).await?)?;
    locked
        .iter()
        .find(|row| row.0 == parent)
        .map(|row| row.2)
        .ok_or_else(not_found)
}

/// Writes the moved or renamed row.
async fn write_node(
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    parent: Uuid,
    space: Uuid,
    name: &Name,
) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.nodes SET parent_id = $2, space_id = $3, name = $4, name_key = $5, \
           version = version + 1, modified_at = now(), modified_by = $6 \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .bind(parent)
    .bind(space)
    .bind(name.as_str())
    .bind(name.key())
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// Answers with the item of `id` as the caller sees it.
async fn allow(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    permission: &str,
    object: ObjectRef,
) -> Result<(), Problem> {
    match authz.access(tx, principal, permission, &object).await? {
        Access::Allowed => Ok(()),
        Access::NotFound => Err(Problem::core(CoreProblem::NotFound)),
        Access::Forbidden => Err(Problem::core(CoreProblem::Forbidden)),
    }
}

/// How many levels `id`'s subtree has, counting `id` itself.
async fn subtree_height(tx: &mut HouseholdTx, id: Uuid) -> Result<usize, Problem> {
    let height: Option<i32> = sqlx::query_scalar(
        "WITH RECURSIVE sub AS ( \
           SELECT id, 1 AS height FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.id, s.height + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
           WHERE s.height <= $2) \
         SELECT max(height) FROM sub",
    )
    .bind(id)
    .bind(i32::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i32::MAX))
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    height
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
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

/// `PATCH /nodes/{id}`.
async fn patch_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    if_match: IfMatch,
    body: Bytes,
) -> Result<Json<NodeItem>, Problem> {
    let request: PatchNode = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok(Json(patch(&ctx, &principal, id, &if_match, request).await?))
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
        RouteSpec::new(
            1,
            Method::PATCH,
            "/nodes/{id}",
            axum::routing::patch(patch_route),
            op("updateNode"),
        ),
    ]
}
