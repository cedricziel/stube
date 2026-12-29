//! Node stat, batch stat and path (files task 7.2, design D27).

use std::collections::{BTreeMap, BTreeSet};

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http::{Method, StatusCode, header};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{Access, Authz, ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::{Operation, OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, ObjectBuilder, Ref, RefOr, Required, Response as ApiResponse, Schema, Type,
};
use stube_sdk::{
    ChangeKind, CoreProblem, ETag, FieldError, GlobalId, HouseholdTx, IfMatch, IfNoneMatch,
    ModuleCtx, Problem, RouteSpec, TxScope,
};
use uuid::Uuid;

use crate::events::{self, OldPlace, Verb};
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

/// The answer of `POST /nodes/exists`: every id as it was sent, in one of two lists.
#[derive(Debug, Serialize)]
pub struct ExistsBody {
    /// The nodes that are still here and that the caller may know of.
    pub exists: Vec<String>,
    /// Every other id: never there, permanently deleted, or not the caller's to see.
    pub gone: Vec<String>,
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
    let item = NodeItem::from_row(row(tx, id).await?)?.shown_to(principal);
    Ok(item.with_parent(path.parent().map(|p| global_id(p.kind, p.id))))
}

pub(crate) fn creation_parent(raw: &str, private: bool) -> Result<Uuid, Problem> {
    let id = node_id(raw)?;
    if private && raw != global_id(Kind::Folder, id) {
        return Err(Problem::validation([FieldError::new(
            "/parent",
            "expected a Files folder ID",
        )]));
    }
    Ok(id)
}

/// Record a guarded creation on the same connection as its node and reference.
pub(crate) async fn save_creation(
    tx: &mut HouseholdTx,
    completion: &stube_sdk::IdempotencyCompletion,
    value: &impl Serialize,
) -> Result<(), Problem> {
    let body = serde_json::to_vec(value).map_err(|e| Problem::internal(&e))?;
    completion
        .complete(
            tx.conn(),
            &stube_sdk::StoredResponse {
                status: StatusCode::CREATED.as_u16(),
                headers: vec![("content-type".into(), "application/json".into())],
                body: body.into(),
            },
        )
        .await
}

/// Existing ordinary responses and failures keep their original representation.
pub(crate) fn original(stored: stube_sdk::StoredResponse) -> Result<Response, Problem> {
    let mut builder = Response::builder().status(stored.status);
    for (name, value) in &stored.headers {
        builder = builder.header(name, value);
    }
    let mut response = builder
        .body(axum::body::Body::from(stored.body.clone()))
        .map_err(|e| Problem::internal(&e))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

/// Lock the path and serialize authorization writes before validating the audience.
pub(crate) async fn require_private(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<(), Problem> {
    let denied = || Problem::core(CoreProblem::Forbidden);
    let account = crate::spaces::home_owner(principal).ok_or_else(denied)?;
    let authz = ctx.authz()?;
    // Moves take root-to-leaf row locks before writing authorization tuples.
    lock_move(tx, id, None).await?;
    // Even an empty batch locks the household revision through commit.
    authz.write(tx, principal, &[], &[]).await?;
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let object = chain.node().object();
    authz
        .access(tx, principal, "view", &object)
        .await?
        .require()?;
    let root = chain.nodes().last().ok_or_else(denied)?;
    let own_home: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.spaces WHERE household_id = core.current_household() \
         AND kind = 'home' AND account_id = $1 AND root_id = $2)",
    )
    .bind(account)
    .bind(root.id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if !own_home
        || authz.list_subjects(tx, &object, "view").await?
            != [SubjectRef::new("core/account", account)]
    {
        return Err(denied());
    }
    Ok(())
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
    private_home_only: bool,
) -> Result<Response, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    if private_home_only {
        require_private(ctx, &mut tx, principal, id).await?;
    }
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
    check_count(&request.ids)?;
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
    crate::scan_text::describe(&mut tx, principal, &mut items).await?;
    crate::paperwork::describe(&mut tx, principal, &mut items).await?;
    tx.commit().await?;
    crate::scan_text::apply_switch(ctx, &scope, &mut items).await?;
    Ok(StatBody { items, not_found })
}

/// `POST /nodes/exists`: which of up to [`MAX_STAT_IDS`] ids are still here, live or in
/// the trash. A caller may know of a node it can view or that its account created.
///
/// # Errors
///
/// `validation` for more than [`MAX_STAT_IDS`] ids or an id that is not a Files node.
pub async fn batch_exists(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    request: StatRequest,
) -> Result<ExistsBody, Problem> {
    check_count(&request.ids)?;
    let ids = request
        .ids
        .into_iter()
        .map(|raw| node_id(&raw).map(|id| (id, raw)))
        .collect::<Result<Vec<_>, _>>()?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let mut body = ExistsBody {
        exists: Vec::new(),
        gone: Vec::new(),
    };
    for (id, raw) in ids {
        if known(ctx, &mut tx, principal, id, &raw).await? {
            body.exists.push(raw);
        } else {
            body.gone.push(raw);
        }
    }
    tx.commit().await?;
    Ok(body)
}

/// Whether the node `raw` names is here and `principal` may know it.
async fn known(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    raw: &str,
) -> Result<bool, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Ok(false);
    };
    if raw != global_id(chain.node().kind, id) {
        return Ok(false);
    }
    // A permanent delete of a folder marks what was trashed, not all that is below it.
    let above: Vec<Uuid> = chain.nodes().iter().map(|node| node.id).collect();
    let purging: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1) AND purging)",
    )
    .bind(above)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if purging {
        return Ok(false);
    }
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    Ok(chain.visible(tx, &view).await?.is_some())
}

fn check_count(ids: &[String]) -> Result<(), Problem> {
    if ids.len() > MAX_STAT_IDS {
        return Err(Problem::validation([FieldError::new(
            "/ids",
            format!("at most {MAX_STAT_IDS} ids are allowed"),
        )]));
    }
    Ok(())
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
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = patch_in(ctx, &mut tx, principal, id, Some(if_match), request, None).await?;
    tx.commit().await?;
    Ok(item)
}

pub(crate) async fn patch_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_match: Option<&IfMatch>,
    request: PatchNode,
    prelocked: Option<MoveRows>,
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
    let locked = match prelocked {
        Some(locked) => locked,
        None => lock_move(tx, id, change.parent).await?,
    };
    patch_change_in(ctx, tx, principal, id, if_match, change, &locked).await
}

/// The requested rename and/or move of [`patch`].
struct Change {
    parent: Option<Uuid>,
    name: Option<Name>,
    on_conflict: OnConflict,
}

/// [`patch`] in `tx`.
async fn patch_change_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_match: Option<&IfMatch>,
    change: Change,
    locked: &MoveRows,
) -> Result<NodeItem, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let Some(chain) = Chain::load(tx, id).await? else {
        return Err(not_found());
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    // Visibility comes before the root refusal: a space root the caller cannot see is
    // not-found, exactly as stat answers; only a visible root gets forbidden.
    if !chain.is_live() || chain.visible(tx, &view).await?.is_none() {
        return Err(not_found());
    }
    let source = locked.0.get(&id).ok_or_else(not_found)?;
    let Some(current_parent) = source.parent else {
        // A space root has no parent tuple and is neither renamed nor moved.
        return Err(Problem::core(CoreProblem::Forbidden));
    };
    let parent = change.parent.unwrap_or(current_parent);
    let moved = parent != current_parent;
    allow(authz, tx, principal, "delete", chain.node().object()).await?;
    crate::dav::locks::check_rest_lock(tx, principal, id).await?;
    // The destination is checked for a rename too: the spec requires `edit` there, and
    // it keeps the name-conflict reply from naming a sibling the caller cannot see.
    let space = destination(ctx, tx, principal, id, parent, &view, &locked.0).await?;
    // An external subtree never takes a write: renaming or moving one of its entries, or
    // moving anything into it, is `files:read-only`. The mount folder itself has an
    // empty external path and stays manageable.
    if crate::mounts::external_entry(tx, id).await? || crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    // Only the moved row may change (spec "Rename and move"), so a folder cannot cross
    // spaces: its descendants would keep the old space id while becoming visible under
    // the new one. Files have no descendants and move freely.
    if chain.node().kind == Kind::Folder && source.space != space {
        return Err(Problem::module(
            "files",
            "cross-space-move",
            StatusCode::CONFLICT,
            "A folder cannot be moved into another space",
        ));
    }
    if let Some(if_match) = if_match {
        if_match.check(&ETag::strong(
            u64::try_from(source.version).unwrap_or_default(),
        ))?;
    }
    let name = match change.name {
        Some(name) => name,
        None => Name::parse(&chain.node().name, "/name")?,
    };
    // `replace` is creation-only; `for_file` still splits a file's extension for `rename`.
    let on_conflict = match change.on_conflict {
        OnConflict::Replace => OnConflict::Fail,
        other => other,
    };
    let resolved = resolve_name(
        tx,
        parent,
        name,
        Some(id),
        on_conflict,
        chain.node().kind == Kind::File,
    )
    .await?;
    // `resolve_name` refuses `replace` for a move or rename.
    let Resolved::Free(name) = resolved else {
        return Err(Problem::core(CoreProblem::Internal));
    };
    let renamed = name.as_str() != chain.node().name;
    let old = OldPlace {
        path: events::path_of(&chain),
        parent: moved.then_some(current_parent),
    };
    if moved || renamed {
        crate::dav::locks::check_rest_lock(tx, principal, current_parent).await?;
    }
    if moved {
        crate::dav::locks::check_rest_lock(tx, principal, parent).await?;
    }
    if source.space != space {
        crate::history::leave_space(ctx, tx, principal, id).await?;
    }
    write_node(tx, principal, id, parent, space, &name).await?;
    let kind = chain.node().kind;
    crate::trash::swap_parent(authz, tx, principal, kind, id, Some(current_parent), parent).await?;
    changed(
        ctx,
        tx,
        principal,
        id,
        Patch {
            moved,
            renamed,
            old_space: source.space,
            new_space: space,
            old,
        },
    )
    .await?;
    item_in(ctx, tx, principal, id).await
}

/// How a patch changed a node: its event and the collections it is recorded in.
struct Patch {
    moved: bool,
    renamed: bool,
    old_space: Uuid,
    new_space: Uuid,
    old: OldPlace,
}

/// Publishes the `moved` or `updated` event of a patched node and records it in the
/// changes of every space it left or entered (files design D10, D11).
async fn changed(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    patch: Patch,
) -> Result<(), Problem> {
    let Patch {
        moved,
        renamed,
        old_space,
        new_space,
        old,
    } = patch;
    let mut data = events::NodeData::load(tx, id).await?;
    data.old = (moved || renamed).then_some(old);
    let verb = if moved { Verb::Moved } else { Verb::Updated };
    let mut fields: Vec<&str> = Vec::new();
    if moved {
        fields.push("parent");
    }
    if renamed {
        fields.push("name");
    }
    let gid = data.global()?;
    // Recorded before publishing, so the event's state covers its own change (D10).
    let old_root = if moved && old_space != new_space {
        Some(crate::changes::root_of(tx, old_space).await?)
    } else {
        None
    };
    let mut by_collection: BTreeMap<Uuid, Vec<(GlobalId, ChangeKind)>> = BTreeMap::new();
    if let Some(old_root) = old_root {
        by_collection
            .entry(old_root)
            .or_default()
            .push((gid.clone(), ChangeKind::Destroyed));
        by_collection
            .entry(data.root)
            .or_default()
            .push((gid, ChangeKind::Created));
    } else {
        by_collection
            .entry(data.root)
            .or_default()
            .push((gid, ChangeKind::Updated));
    }
    for (root, entries) in &by_collection {
        crate::changes::record(ctx, tx, *root, entries).await?;
    }
    if let Some(old_root) = old_root {
        // Both spaces have a client that must resync: the one that lost the file and the
        // one that gained it (files design D10, D11).
        events::publish_in(
            ctx,
            tx,
            Some(principal),
            &data,
            events::verb(data.kind, verb),
            &fields,
            old_root,
        )
        .await?;
    }
    events::publish(
        ctx,
        tx,
        Some(principal),
        &data,
        events::verb(data.kind, verb),
        &fields,
    )
    .await
}

/// One node row held under `FOR UPDATE`.
#[derive(Debug, Clone, Copy)]
struct LockedNode {
    parent: Option<Uuid>,
    space: Uuid,
    version: i64,
}

#[derive(Debug)]
pub(crate) struct MoveRows(BTreeMap<Uuid, LockedNode>);

/// Locks both paths in the order of [`crate::tree`]: folders from the root down, breaking ties
/// between branches by UUID, then a file.
pub(crate) async fn lock_move(
    tx: &mut HouseholdTx,
    source: Uuid,
    destination: Option<Uuid>,
) -> Result<MoveRows, Problem> {
    sqlx::query("SAVEPOINT files_move_paths")
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let anchors: Vec<_> = std::iter::once(source).chain(destination).collect();
    for _ in 0..3 {
        // Stabilize both spaces before choosing the order of their descendants.
        let roots: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM m_files.nodes
             WHERE household_id = core.current_household() AND id IN (
                 SELECT s.root_id FROM m_files.spaces s JOIN m_files.nodes a
                 ON a.space_id = s.id AND a.household_id = s.household_id
                 WHERE a.household_id = core.current_household() AND a.id = ANY($1))
             ORDER BY id FOR UPDATE",
        )
        .bind(&anchors)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if let Some(ids) = move_lock_order(tx, &anchors, &roots).await?
            && let Some(locked) = lock_move_nodes(tx, &ids).await?
        {
            sqlx::query("RELEASE SAVEPOINT files_move_paths")
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            return Ok(locked);
        }
        // A cross-space move completed while waiting. Release the old roots before retrying.
        sqlx::query("ROLLBACK TO SAVEPOINT files_move_paths")
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Err(Problem::core(CoreProblem::PreconditionFailed))
}

async fn lock_move_nodes(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Option<MoveRows>, Problem> {
    let rows: Vec<(Uuid, Option<Uuid>, Uuid, i64)> = sqlx::query_as(
        "SELECT id, parent_id, space_id, version FROM m_files.nodes
             WHERE household_id = core.current_household() AND id = ANY($1)
             ORDER BY array_position($1, id) FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let locked: BTreeMap<_, _> = rows
        .into_iter()
        .map(|(id, parent, space, version)| {
            (
                id,
                LockedNode {
                    parent,
                    space,
                    version,
                },
            )
        })
        .collect();
    if locked.len() != ids.len() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let complete = locked.values().all(|node| {
        node.parent
            .is_none_or(|parent| locked.contains_key(&parent))
    });
    Ok(complete.then_some(MoveRows(locked)))
}

async fn move_lock_order(
    tx: &mut HouseholdTx,
    anchors: &[Uuid],
    roots: &[Uuid],
) -> Result<Option<Vec<Uuid>>, Problem> {
    let mut order = BTreeSet::new();
    for &id in anchors {
        let chain = Chain::load(tx, id)
            .await?
            .filter(Chain::is_live)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        if !chain
            .nodes()
            .last()
            .is_some_and(|root| roots.contains(&root.id))
        {
            return Ok(None);
        }
        order.extend(
            chain
                .nodes()
                .iter()
                .rev()
                .enumerate()
                .map(|(depth, node)| (node.kind == Kind::File, depth, node.id)),
        );
    }
    Ok(Some(order.into_iter().map(|(.., id)| id).collect()))
}

/// Checks the destination `parent` of `source` and returns its space.
async fn destination(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    source: Uuid,
    parent: Uuid,
    view: &AuthzView<'_>,
    locked: &BTreeMap<Uuid, LockedNode>,
) -> Result<Uuid, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let Some(target) = Chain::load(tx, parent).await? else {
        return Err(not_found());
    };
    if !target.is_live() || target.visible(tx, view).await?.is_none() {
        return Err(not_found());
    }
    if target.node().kind != Kind::Folder {
        return Err(Problem::module(
            "files",
            "not-a-folder",
            StatusCode::CONFLICT,
            "This item is a file, not a folder",
        ));
    }
    allow(ctx.authz()?, tx, principal, "edit", target.node().object()).await?;
    if parent == source || target.nodes().iter().any(|ancestor| ancestor.id == source) {
        return Err(crate::tree::cycle());
    }
    target.check_room_below(subtree_height(tx, source).await?)?;
    locked
        .get(&parent)
        .map(|node| node.space)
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
           version = core.next_version(version), modified_at = now(), modified_by = $6 \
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
pub(crate) async fn allow(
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
pub(crate) async fn subtree_height(tx: &mut HouseholdTx, id: Uuid) -> Result<usize, Problem> {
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

#[derive(Deserialize)]
struct StatQuery {
    #[serde(default)]
    private_home_only: bool,
}

/// `GET /nodes/{id}`.
async fn stat_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    axum::extract::Query(query): axum::extract::Query<StatQuery>,
    if_none_match: IfNoneMatch,
) -> Result<Response, Problem> {
    let mut response = stat(
        &ctx,
        &principal,
        id,
        &if_none_match,
        query.private_home_only,
    )
    .await?;
    if query.private_home_only {
        response
            .headers_mut()
            .insert("stube-private-home", http::HeaderValue::from_static("true"));
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            http::HeaderValue::from_static("no-store"),
        );
    }
    Ok(response)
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

/// `POST /nodes/exists`.
async fn batch_exists_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: Bytes,
) -> Result<Json<ExistsBody>, Problem> {
    let request: StatRequest = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok(Json(batch_exists(&ctx, &principal, request).await?))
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
    let op = |id: &str| OperationBuilder::new().operation_id(Some(id)).tag("files");
    let schema = |name: &str| Content::new(Some(RefOr::Ref(Ref::from_schema_name(name))));
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/nodes/{id}",
            get(stat_route),
            OperationBuilder::new()
                .operation_id(Some("statNode"))
                .description(Some("With private_home_only=true, require the caller’s private Home and confirm support for guarded creation with Stube-Private-Home: true."))
                .tag("files")
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/nodes/stat",
            post(batch_stat_route),
            op("batchStatNodes")
                .description(Some(
                    "Up to 100 files and folders by ID. A PDF without a text layer carries \
                     `scan_text`, and a file with supplier, date or amount `paperwork`, as in \
                     a folder listing. An ID the caller may not view is in \
                     `not_found`, like one that does not exist.",
                ))
                .request_body(Some(
                    RequestBody::builder()
                        .required(Some(Required::True))
                        .content("application/json", schema("FilesNodeIds"))
                        .build(),
                ))
                .response(
                    "200",
                    ApiResponse::builder()
                        .description("The visible ones, and the IDs of the others")
                        .content("application/json", schema("FilesNodesFound"))
                        .build(),
                )
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/nodes/exists",
            post(batch_exists_route),
            exists_operation(),
        )
        .with_components(exists_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/nodes/{id}/path",
            get(path_route),
            op("nodePath").build(),
        ),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/nodes/{id}",
            axum::routing::patch(patch_route),
            patch_operation(),
        )
        .with_components(patch_components()),
    ]
}

/// The `nodesExist` operation.
fn exists_operation() -> Operation {
    let schema = |name: &str| Content::new(Some(RefOr::Ref(Ref::from_schema_name(name))));
    OperationBuilder::new()
        .operation_id(Some("nodesExist"))
        .tag("files")
        .description(Some(
            "Which of up to 100 file and folder IDs are still here, live or in the trash, \
             and visible to the caller. gone does not tell a node that never was from one \
             the caller may not see.",
        ))
        .request_body(Some(
            RequestBody::builder()
                .required(Some(Required::True))
                .content("application/json", schema("FilesNodeIds"))
                .build(),
        ))
        .response(
            "200",
            ApiResponse::builder()
                .description("Every ID as sent, in one of the two lists")
                .content("application/json", schema("FilesNodesExist"))
                .build(),
        )
        .response(
            "400",
            crate::scan::problem_response(
                "`validation`: more than 100 IDs, or one that is not a file or folder ID",
            ),
        )
        .build()
}

/// The schemas that `batchStatNodes` and [`exists_operation`] reference.
fn exists_components() -> Components {
    let ids = serde_json::json!({ "type": "array", "items": { "type": "string" } });
    let value = serde_json::json!({
        "schemas": {
            "FilesNodeIds": {
                "type": "object",
                "required": ["ids"],
                "additionalProperties": false,
                "properties": { "ids": ids }
            },
            "FilesNodesFound": {
                "type": "object",
                "required": ["items", "not_found"],
                "properties": {
                    "items": { "type": "array",
                               "items": { "$ref": "#/components/schemas/FilesNode" } },
                    "not_found": ids
                }
            },
            "FilesNodesExist": {
                "type": "object",
                "required": ["exists", "gone"],
                "properties": { "exists": ids, "gone": ids }
            }
        }
    });
    serde_json::from_value(value).unwrap_or_default()
}

/// The `updateNode` operation: its body, the `If-Match` precondition and the node it
/// answers with.
fn patch_operation() -> Operation {
    let text = || Schema::Object(ObjectBuilder::new().schema_type(Type::String).build());
    OperationBuilder::new()
        .operation_id(Some("updateNode"))
        .tag("files")
        .parameter(
            Parameter::builder()
                .name("If-Match")
                .parameter_in(ParameterIn::Header)
                .required(Required::True)
                .description(Some("The node's current ETag"))
                .schema(Some(text()))
                .build(),
        )
        .request_body(Some(
            RequestBody::builder()
                .description(Some("The new name, the destination folder, or both"))
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesPatchNode")))),
                )
                .build(),
        ))
        .response(
            "200",
            ApiResponse::builder()
                .description("The updated node")
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesNode")))),
                )
                .build(),
        )
        .response(
            "412",
            ApiResponse::builder()
                .description("The ETag is stale")
                .build(),
        )
        .build()
}

/// The schemas [`patch_operation`] references.
fn patch_components() -> Components {
    let value = serde_json::json!({
        "schemas": {
            "FilesNode": {
                "type": "object",
                "required": ["id", "kind", "space", "name", "created_at", "modified_at",
                             "version", "content_version", "origin", "available"],
                "properties": {
                    "id": { "type": "string" },
                    "kind": { "type": "string" },
                    "space": { "type": "string", "format": "uuid" },
                    "parent": { "type": "string" },
                    "name": { "type": "string" },
                    "size": { "type": "integer", "format": "int64" },
                    "media_type": { "type": "string" },
                    "created_at": { "type": "string", "format": "date-time" },
                    "modified_at": { "type": "string", "format": "date-time" },
                    "modified_by": { "type": "string", "format": "uuid" },
                    "version": { "type": "integer", "format": "int64" },
                    "content_version": { "type": "integer", "format": "int64" },
                    "origin": { "type": "string" },
                    "blake3": { "type": "string" },
                    "available": { "type": "boolean" },
                    "paperwork": { "$ref": "#/components/schemas/Paperwork" }
                }
            },
            "FilesPatchNode": {
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "name": { "type": "string" },
                    "parent": { "type": "string" },
                    "on_conflict": { "type": "string" }
                }
            }
        }
    });
    serde_json::from_value(value).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_node_operation_documents_body_and_precondition() {
        let operation = patch_operation();

        assert_eq!(operation.operation_id.as_deref(), Some("updateNode"));
        assert!(operation.request_body.is_some(), "the body is documented");
        assert!(
            operation.responses.responses.contains_key("200"),
            "the node response is documented"
        );
        assert!(
            operation.responses.responses.contains_key("412"),
            "the precondition response is documented"
        );
        assert!(
            operation
                .parameters
                .as_ref()
                .is_some_and(|parameters| parameters.iter().any(|p| matches!(
                    p,
                    RefOr::T(parameter) if parameter.name == "If-Match"
                ))),
            "If-Match is documented"
        );
        let components = patch_components();
        assert!(components.schemas.contains_key("FilesNode"));
        assert!(components.schemas.contains_key("FilesPatchNode"));
    }
}
