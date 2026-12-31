//! Trash, trash listing and restore (files tasks 11.1 and 11.2, design D9).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::mcp::{
    IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec,
};
use stube_sdk::openapi::ToSchema;
use stube_sdk::openapi::openapi::Response as ApiResponse;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{
    ChangeKind, CoreProblem, ETag, FieldError, GlobalId, HouseholdTx, IfMatch, ModuleCtx, Page,
    PageRequest, Problem, RouteSpec, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::describe::{answer, body, exchanged, paging, request_header, schemas};
use crate::events::{self, Verb};
use crate::items::NodeItem;
use crate::names::Name;
use crate::nodes::{allow, item_in, node_id, row, subtree_height};
use crate::scan::problem_response;
use crate::spaces::{home_space, root_of};
use crate::tree::{
    AuthzView, Chain, Kind, OnConflict, Resolved, ViewCheck, global_id, resolve_name,
};

/// One trashed node as `GET /spaces/{id}/trash` returns it.
#[derive(Debug, Serialize, ToSchema)]
#[schema(as = FilesTrashItem)]
pub struct TrashItem {
    /// The node's own fields.
    #[serde(flatten)]
    pub node: NodeItem,
    /// The visible path it was trashed from; `…/` where ancestors are invisible.
    pub original_path: String,
    /// Visible folder ancestors of the original parent, root first, as global folder IDs,
    /// including the immediate parent when visible; empty when the immediate parent is
    /// missing or not visible, even when a higher folder is visible.
    #[schema(required = false)]
    pub original_ancestor_ids: Vec<String>,
    /// When it was trashed.
    #[schema(format = DateTime)]
    pub trashed_at: String,
    /// The account that trashed it.
    #[schema(required, value_type = Option<String>, format = "uuid")]
    pub trashed_by: Option<Uuid>,
    /// When the retention job may purge it.
    #[schema(format = DateTime)]
    pub purge_at: String,
}

/// The body of `POST /trash/{id}/restore`.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[schema(as = FilesRestoreNode)]
#[serde(deny_unknown_fields)]
pub struct RestoreNode {
    /// The destination folder; the original parent, else the space root, by default.
    pub parent: Option<String>,
    /// How to resolve a sibling name conflict; `rename` by default.
    #[serde(default)]
    pub on_conflict: RestoreConflict,
}

/// The restore conflict policy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[schema(as = FilesRestoreConflict)]
#[serde(rename_all = "snake_case")]
pub enum RestoreConflict {
    /// Refuse with `409 files:name-conflict`.
    Fail,
    /// Append ` (n)` before the extension (the default).
    #[default]
    Rename,
}

impl RestoreConflict {
    const fn as_on_conflict(self) -> OnConflict {
        match self {
            Self::Fail => OnConflict::Fail,
            Self::Rename => OnConflict::Rename,
        }
    }
}

/// `DELETE /nodes/{id}`: moves a node to its space's trash.
///
/// # Errors
///
/// `not-found` for a missing, trashed or invisible node, `forbidden` without `delete`,
/// `409 files:not-trashable` for a space root or mount folder, `403 files:read-only` for
/// an external node, `412 precondition-failed` for a stale `If-Match`.
pub async fn trash(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    if_match: &IfMatch,
) -> Result<(), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let chain = lock_trash_target(&mut tx, id).await?;
    trash_in(ctx, &mut tx, principal, &chain, Some(if_match), None).await?;
    tx.commit().await?;
    Ok(())
}

pub(crate) async fn lock_trash_target(tx: &mut HouseholdTx, id: Uuid) -> Result<Chain, Problem> {
    let missing = || Problem::core(CoreProblem::NotFound);
    let initial = Chain::load(tx, id).await?.ok_or_else(missing)?;
    if let Some(parent) = initial.node().parent {
        crate::dav::locks::lock_node(tx, parent).await?;
    }
    crate::dav::locks::lock_node(tx, id).await?;
    let current = Chain::load(tx, id).await?.ok_or_else(missing)?;
    if current.node().parent != initial.node().parent {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    Ok(current)
}

pub(crate) async fn trash_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    chain: &Chain,
    if_match: Option<&IfMatch>,
    submitted: Option<&crate::dav::conditions::Submitted>,
) -> Result<(), Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let id = chain.node().id;
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    if !chain.is_live() || chain.visible(tx, &view).await?.is_none() {
        return Err(not_found());
    }
    if chain.node().parent.is_none() || subtree_contains_mount(tx, id).await? {
        return Err(not_trashable());
    }
    allow(authz, tx, principal, "delete", chain.node().object()).await?;
    if let Some(parent) = chain.node().parent {
        crate::dav::locks::check_write_access(tx, principal, parent, submitted).await?;
    }
    let tokens = crate::dav::locks::check_subtree(tx, principal, id, submitted).await?;
    let (origin, trashed, version): (String, Option<OffsetDateTime>, i64) = sqlx::query_as(
        "SELECT origin, trashed_at, version FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if origin == "external" {
        return Err(Problem::module(
            "files",
            "read-only",
            StatusCode::FORBIDDEN,
            "This item is read-only",
        ));
    }
    if trashed.is_some() {
        return Err(not_found());
    }
    if let Some(if_match) = if_match {
        if_match.check(&ETag::strong(u64::try_from(version).unwrap_or_default()))?;
    }
    if !tokens.is_empty() {
        sqlx::query("DELETE FROM m_files.dav_locks WHERE household_id = core.current_household() AND token = ANY($1)")
            .bind(tokens)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    let account = principal.account_id().map(|account| account.uuid());
    sqlx::query(
        "UPDATE m_files.nodes SET trashed_at = now(), trashed_by = $2, \
           trash_parent_id = parent_id, trash_name = name, version = core.next_version(version), \
           modified_at = now(), modified_by = $2 \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let kind = chain.node().kind;
    // One entry for the node itself: descendants are implied by its subtree (D11).
    events::node(
        ctx,
        tx,
        Some(principal),
        events::verb(kind, Verb::Trashed),
        ChangeKind::Destroyed,
        id,
        &[],
    )
    .await?;
    // Every file below a trashed folder gets its own event, in batches (D10).
    if kind == Kind::Folder {
        crate::subtree::enqueue(ctx, tx, id).await?;
    }
    Ok(())
}

/// A node that cannot go to the trash is a conflict.
fn not_trashable() -> Problem {
    Problem::module(
        "files",
        "not-trashable",
        StatusCode::CONFLICT,
        "This item cannot be moved to the trash",
    )
}

/// Whether `id`'s subtree holds a mount folder: trashing one would leave a mount row
/// without its folder (and purge would then delete the attached entries).
async fn subtree_contains_mount(tx: &mut HouseholdTx, id: Uuid) -> Result<bool, Problem> {
    sqlx::query_scalar(
        "WITH RECURSIVE sub AS ( \
           SELECT id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.id, s.depth + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         SELECT EXISTS (SELECT 1 FROM m_files.mounts m JOIN sub ON sub.id = m.folder_id)",
    )
    .bind(id)
    .bind(i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))
}

/// `GET /spaces/{space_id}/trash`.
///
/// # Errors
///
/// Also `forbidden` for a share-link principal: a link is rooted at its node and sees
/// no trash; `not-found` when the caller cannot view the space root; `validation` for a
/// cursor that is not this request's.
pub async fn list(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    space: Uuid,
    page: &PageRequest,
) -> Result<Page<TrashItem>, Problem> {
    list_for(ctx, principal, Some(space), page).await
}

/// [`list`] for a space, or the caller's own Home when `space` is omitted.
pub(crate) async fn list_for(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    space: Option<Uuid>,
    page: &PageRequest,
) -> Result<Page<TrashItem>, Problem> {
    if principal.kind() == stube_sdk::PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let scope = TxScope::from_principal(principal)?;
    // Read the settings before the listing opens its transaction: the settings service
    // opens its own, and holding two connections per request would exhaust the pool.
    let retention = crate::settings::retention_days_or_default(ctx, &scope).await;
    let mut tx = ctx.begin(&scope).await?;
    let space = match space {
        Some(space) => space,
        None => home_space(ctx, &mut tx, principal)
            .await?
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))?,
    };
    let page = list_in(ctx, &mut tx, principal, space, page, retention).await?;
    tx.commit().await?;
    Ok(page)
}

async fn list_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    space: Uuid,
    page: &PageRequest,
    retention: i64,
) -> Result<Page<TrashItem>, Problem> {
    let root = root_of(tx, space).await?;
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let Some(chain) = Chain::load(tx, root).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if chain.visible(tx, &view).await?.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let op = format!("spaces/{space}/trash");
    let fingerprint = query_fingerprint(&space)?;
    let after = page
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, &op, fingerprint, cursor)
                .and_then(|keyset| {
                    serde_json::from_value::<TrashKeyset>(keyset).map_err(|e| {
                        Problem::validation([FieldError::new("/cursor", e.to_string())])
                    })
                })
        })
        .transpose()?;
    let limit = i64::from(page.limit());
    let after_at = after
        .as_ref()
        .and_then(|k| OffsetDateTime::parse(&k.trashed_at, &Rfc3339).ok());
    let after_id = after.as_ref().map_or(Uuid::nil(), |k| k.id);
    let mut rows: Vec<(Uuid, OffsetDateTime, Option<Uuid>)> = sqlx::query_as(
        "SELECT id, trashed_at, trashed_by FROM m_files.nodes \
         WHERE household_id = core.current_household() AND space_id = $1 \
           AND trashed_at IS NOT NULL AND NOT purging \
           AND ($2::timestamptz IS NULL OR (trashed_at, id) < ($2, $3)) \
         ORDER BY trashed_at DESC, id DESC LIMIT $4",
    )
    .bind(space)
    .bind(after_at)
    .bind(after_id)
    .bind(limit + 1)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    if more {
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    }
    let next_cursor = if more {
        rows.last()
            .map(|last| {
                let keyset = serde_json::to_value(TrashKeyset {
                    trashed_at: last.1.format(&Rfc3339).map_err(|e| Problem::internal(&e))?,
                    id: last.0,
                })
                .map_err(|e| Problem::internal(&e))?;
                ctx.cursors().seal(principal, &op, fingerprint, &keyset)
            })
            .transpose()?
    } else {
        None
    };
    let mut items = Vec::with_capacity(rows.len());
    for trash in rows {
        let node = row(tx, trash.0).await?;
        let object = ObjectRef::new(format!("files/{}", node.1), node.0);
        if !view
            .can_view(tx, &[object])
            .await?
            .first()
            .copied()
            .unwrap_or(false)
        {
            continue;
        }
        let (original_path, parent, original_ancestor_ids) =
            original_path(tx, node.3, &view).await?;
        let purge_at = trash.1 + Duration::days(retention);
        items.push(TrashItem {
            node: NodeItem::from_row(node)?.with_parent(parent),
            original_path,
            original_ancestor_ids,
            trashed_at: format_time(trash.1)?,
            trashed_by: trash.2,
            purge_at: format_time(purge_at)?,
        });
    }
    Ok(Page { items, next_cursor })
}

/// `time` as RFC 3339.
fn format_time(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339).map_err(|e| Problem::internal(&e))
}

/// The keyset of a trash cursor.
#[derive(Debug, Serialize, Deserialize)]
struct TrashKeyset {
    trashed_at: String,
    id: Uuid,
}

/// The visible path of `parent`, the parent's global ID when it is visible and the
/// visible ancestor folder IDs root first; `…/` cut where its ancestors are invisible.
async fn original_path(
    tx: &mut HouseholdTx,
    parent: Option<Uuid>,
    view: &AuthzView<'_>,
) -> Result<(String, Option<String>, Vec<String>), Problem> {
    let Some(parent) = parent else {
        return Ok((String::new(), None, Vec::new()));
    };
    let Some(chain) = Chain::load(tx, parent).await? else {
        return Ok((String::new(), None, Vec::new()));
    };
    let Some(path) = chain.visible(tx, view).await? else {
        return Ok(("…/".to_owned(), None, Vec::new()));
    };
    let names: Vec<&str> = path.nodes().iter().map(|node| node.name.as_str()).collect();
    let prefix = if path.is_cut() { "…/" } else { "" };
    let ancestor_ids: Vec<String> = path
        .nodes()
        .iter()
        .map(|node| global_id(node.kind, node.id))
        .collect();
    let visible_parent = ancestor_ids.last().cloned();
    Ok((
        format!("{prefix}{}/", names.join("/")),
        visible_parent,
        ancestor_ids,
    ))
}

/// `POST /trash/{id}/restore`.
///
/// # Errors
///
/// `not-found` for a missing, never-trashed or invisible node or target, `forbidden`
/// without `delete` on the node or `edit` on the target, `403 files:read-only` for a
/// target inside an external subtree, `409 files:name-conflict` for `fail`, `409
/// files:too-deep`, `409 files:not-a-folder`, and `validation` for a bad id or name.
pub async fn restore(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    request: RestoreNode,
) -> Result<NodeItem, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = restore_in(ctx, &mut tx, principal, id, request).await?;
    tx.commit().await?;
    Ok(item)
}

async fn restore_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    request: RestoreNode,
) -> Result<NodeItem, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let node = row(tx, id).await?;
    let kind = Kind::parse(&node.1)?;
    let (space, old_parent, stored_name) = (node.2, node.3, node.4.clone());
    let requested = request.parent.as_deref().map(node_id).transpose()?;
    // The folder before the node, as every write locks them.
    let before: Option<Uuid> = sqlx::query_scalar(
        "SELECT trash_parent_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(not_found)?;
    let target = restore_target(tx, space, before, requested).await?;
    sqlx::query(
        "SELECT FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(target)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let (trashed, purging, trash_parent): (Option<OffsetDateTime>, bool, Option<Uuid>) =
        sqlx::query_as(
            "SELECT trashed_at, purging, trash_parent_id FROM m_files.nodes \
             WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
        )
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    // A node whose permanent delete was accepted is already being deleted.
    if trashed.is_none() || purging {
        return Err(not_found());
    }
    if trash_parent != before {
        return Err(Problem::core(CoreProblem::PreconditionFailed));
    }
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    allow(authz, tx, principal, "delete", kind_object(kind, id)).await?;
    check_target(ctx, tx, principal, id, target, &view).await?;
    // An external subtree takes no write, restore included: a restored node below a
    // mount folder would be a managed, writable pocket inside a read-only tree.
    if crate::mounts::external_entry(tx, id).await? || crate::mounts::external(tx, target).await? {
        return Err(crate::mounts::read_only());
    }
    let name = Name::parse(&stored_name, "/name")?;
    let resolved = resolve_name(
        tx,
        target,
        name,
        Some(id),
        request.on_conflict.as_on_conflict(),
        kind == Kind::File,
    )
    .await?;
    let Resolved::Free(name) = resolved else {
        return Err(Problem::core(CoreProblem::Internal));
    };
    let target_space = space_of(tx, target).await?;
    // Only the restored row may change its space; a folder's descendants would keep the
    // old space id while becoming reachable under the new one (as for moves).
    if kind == Kind::Folder && target_space != space {
        return Err(Problem::module(
            "files",
            "cross-space-move",
            StatusCode::CONFLICT,
            "A folder cannot be moved into another space",
        ));
    }
    if target_space != space {
        crate::history::leave_space(ctx, tx, principal, id).await?;
    }
    write_restore(tx, principal, id, target, target_space, &name).await?;
    swap_parent(authz, tx, principal, kind, id, old_parent, target).await?;
    events::node(
        ctx,
        tx,
        Some(principal),
        events::verb(kind, Verb::Restored),
        ChangeKind::Created,
        id,
        &[],
    )
    .await?;
    if kind == Kind::Folder {
        crate::subtree::enqueue(ctx, tx, id).await?;
    }
    item_in(ctx, tx, principal, id).await
}

/// Rechecks that a stored restore answer is still the caller's to see before replaying it.
async fn recheck_restored(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    value: &Value,
) -> Result<(), Problem> {
    let id = value["id"]
        .as_str()
        .and_then(|raw| raw.parse::<GlobalId>().ok())
        .filter(|id| id.module() == crate::MODULE_ID && matches!(id.type_name(), "folder" | "file"))
        .map(|id| id.uuid())
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    let node = row(tx, id).await?;
    let kind = Kind::parse(&node.1)?;
    let target = node.3.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    item_in(ctx, tx, principal, id).await?;
    let authz = ctx.authz()?;
    allow(authz, tx, principal, "delete", kind_object(kind, id)).await?;
    let view = AuthzView { authz, principal };
    check_target(ctx, tx, principal, id, target, &view).await
}

/// The node a restore call names by global file or folder ID.
fn restore_id(args: &Value) -> Result<Uuid, Problem> {
    let invalid = || {
        Problem::validation([FieldError::new(
            "/id",
            "expected a global file or folder ID",
        )])
    };
    let id: GlobalId = args["id"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|_| invalid())?;
    if id.module() != crate::MODULE_ID || !matches!(id.type_name(), "folder" | "file") {
        return Err(invalid());
    }
    Ok(id.uuid())
}

/// Fixed approval text before destination resolution when the item is hidden or missing.
const HIDDEN_RESTORE_TARGET: &str = "A trashed item";
/// Bound each displayed name independently so the host's target limit never drops the destination.
const MAX_TARGET_ITEM_CHARS: usize = 27;
const MAX_TARGET_DEST_CHARS: usize = 60;
const MAX_TARGET_MAIN_CHARS: usize = 12;
const RESTORE_VISIBILITY: &str = "Anyone who can view the destination folder can see this item.";

fn bound_target_name(name: &str, max: usize) -> String {
    let mut chars = name.chars();
    let kept: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{kept}…")
    } else {
        kept
    }
}

/// What a person is asked to approve for a restore: the item's name and the actual
/// destination folder's name when the caller may view them.
pub(crate) async fn target(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    args: &Value,
) -> String {
    describe_target(ctx, principal, args)
        .await
        .unwrap_or_else(|_| HIDDEN_RESTORE_TARGET.to_owned())
}

async fn describe_target(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    args: &Value,
) -> Result<String, Problem> {
    let id = restore_id(args)?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    // A hidden or missing item gets one fixed label before any destination lookup.
    let Some(item_name) = visible_node_name(ctx, &mut tx, principal, id).await? else {
        return Ok(HIDDEN_RESTORE_TARGET.to_owned());
    };
    let node = row(&mut tx, id).await?;
    let item = bound_target_name(&item_name, MAX_TARGET_ITEM_CHARS);
    let explicit = match args.get("parent") {
        None | Some(Value::Null) => None,
        Some(Value::String(raw)) => Some(node_id(raw)?),
        Some(_) => {
            return Err(Problem::validation([FieldError::new(
                "/parent",
                "expected a global folder ID",
            )]));
        }
    };
    if let Some(parent) = explicit {
        let destination_name = visible_folder_name(ctx, &mut tx, principal, parent).await?;
        tx.commit().await?;
        return Ok(match destination_name {
            Some(name) => format!(
                "{item} into {}. {RESTORE_VISIBILITY}",
                bound_target_name(&name, MAX_TARGET_DEST_CHARS)
            ),
            None => format!("{item} into a folder. {RESTORE_VISIBILITY}"),
        });
    }
    let before: Option<Uuid> = sqlx::query_scalar(
        "SELECT trash_parent_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let space_root = root_of(&mut tx, node.2).await?;
    // Load the original folder once, then check visibility before liveness so a
    // hidden or cut chain cannot make the prompt vary with hidden status.
    let original_chain = match before {
        Some(parent) => Chain::load(&mut tx, parent).await?,
        None => None,
    };
    let original_visible = match &original_chain {
        Some(chain) => {
            let authz = ctx.authz()?;
            let view = AuthzView { authz, principal };
            chain.visible(&mut tx, &view).await?
        }
        None => None,
    };
    let (Some(original_chain), Some(path)) = (original_chain, original_visible) else {
        tx.commit().await?;
        return Ok(format!(
            "{item} into its original folder, or the main folder if that folder is gone. {RESTORE_VISIBILITY}"
        ));
    };
    if path.is_cut() {
        let name = bound_target_name(&original_chain.node().name, MAX_TARGET_DEST_CHARS);
        tx.commit().await?;
        return Ok(format!(
            "{item} into {name}, or the main folder if that folder is gone. {RESTORE_VISIBILITY}"
        ));
    }
    let live = original_chain.is_live();
    let root_name = path.nodes().first().map(|node| node.name.clone());
    let destination_name = bound_target_name(&original_chain.node().name, MAX_TARGET_DEST_CHARS);
    tx.commit().await?;
    if live && before != Some(space_root) {
        let main = root_name.map_or_else(
            || "the main folder".to_owned(),
            |name| {
                format!(
                    "{} main folder",
                    bound_target_name(&name, MAX_TARGET_MAIN_CHARS)
                )
            },
        );
        return Ok(format!(
            "{item} into {destination_name} (or {main} if the original folder is gone before you confirm). {RESTORE_VISIBILITY}"
        ));
    }
    Ok(match root_name {
        Some(name) => format!(
            "{item} into {} (main folder). {RESTORE_VISIBILITY}",
            bound_target_name(&name, MAX_TARGET_DEST_CHARS)
        ),
        None => format!("{item} into the main folder. {RESTORE_VISIBILITY}"),
    })
}

async fn visible_node_name(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<Option<String>, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Ok(None);
    };
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    if chain.visible(tx, &view).await?.is_none() {
        return Ok(None);
    }
    Ok(Some(chain.node().name.clone()))
}

async fn visible_folder_name(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<Option<String>, Problem> {
    let Some(chain) = Chain::load(tx, id).await? else {
        return Ok(None);
    };
    if chain.node().kind != Kind::Folder {
        return Ok(None);
    }
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let Some(path) = chain.visible(tx, &view).await? else {
        return Ok(None);
    };
    // A fully visible trashed destination keeps the generic wording; a visible
    // folder below a hidden ancestor must not signal that ancestor's liveness.
    if !path.is_cut() && !chain.is_live() {
        return Ok(None);
    }
    Ok(Some(chain.node().name.clone()))
}

/// The space `node` belongs to.
async fn space_of(tx: &mut HouseholdTx, node: Uuid) -> Result<Uuid, Problem> {
    let space: Option<(Uuid,)> = sqlx::query_as(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(node)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    space
        .map(|(space,)| space)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// The folder a restore targets: the request's, the original parent when it is live, else
/// the space root.
async fn restore_target(
    tx: &mut HouseholdTx,
    space: Uuid,
    trash_parent: Option<Uuid>,
    requested: Option<Uuid>,
) -> Result<Uuid, Problem> {
    if let Some(parent) = requested {
        return Ok(parent);
    }
    match trash_parent {
        Some(parent) if Chain::load(tx, parent).await?.is_some_and(|c| c.is_live()) => Ok(parent),
        _ => root_of(tx, space).await,
    }
}

/// Checks that `target` is a live, visible folder the caller may `edit`, and has room.
async fn check_target(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    target: Uuid,
    view: &AuthzView<'_>,
) -> Result<(), Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let Some(chain) = Chain::load(tx, target).await? else {
        return Err(not_found());
    };
    if !chain.is_live() || chain.visible(tx, view).await?.is_none() {
        return Err(not_found());
    }
    if chain.node().kind != Kind::Folder {
        return Err(Problem::module(
            "files",
            "not-a-folder",
            StatusCode::CONFLICT,
            "This item is a file, not a folder",
        ));
    }
    allow(ctx.authz()?, tx, principal, "edit", chain.node().object()).await?;
    chain.check_room_below(subtree_height(tx, id).await?)
}

/// Clears the trash columns and writes the restored location.
async fn write_restore(
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    id: Uuid,
    target: Uuid,
    target_space: Uuid,
    name: &Name,
) -> Result<(), Problem> {
    let account = principal.account_id().map(|account| account.uuid());
    sqlx::query(
        "UPDATE m_files.nodes SET parent_id = $2, space_id = $3, name = $4, name_key = $5, \
           trashed_at = NULL, trashed_by = NULL, trash_parent_id = NULL, trash_name = NULL, \
           purging = false, version = core.next_version(version), modified_at = now(), modified_by = $6 \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .bind(target)
    .bind(target_space)
    .bind(name.as_str())
    .bind(name.key())
    .bind(account)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// Moves the node's `parent` tuple to `target` when it changed.
pub(crate) async fn swap_parent(
    authz: &dyn stube_sdk::Authz,
    tx: &mut HouseholdTx,
    principal: &stube_sdk::Principal,
    kind: Kind,
    id: Uuid,
    old_parent: Option<Uuid>,
    target: Uuid,
) -> Result<(), Problem> {
    if old_parent == Some(target) {
        return Ok(());
    }
    let object = kind_object(kind, id);
    let remove: Vec<TupleKey> = old_parent
        .map(|old| {
            TupleKey::new(
                object.clone(),
                "parent",
                SubjectRef::new("files/folder", old),
            )
        })
        .into_iter()
        .collect();
    authz
        .write(
            tx,
            principal,
            &[TupleWrite::permanent(TupleKey::new(
                object,
                "parent",
                SubjectRef::new("files/folder", target),
            ))],
            &remove,
        )
        .await?;
    Ok(())
}

/// The authorization object of a node.
fn kind_object(kind: Kind, id: Uuid) -> ObjectRef {
    ObjectRef::new(kind.type_name(), id)
}

/// `DELETE /nodes/{id}`.
async fn trash_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    if_match: IfMatch,
) -> Result<StatusCode, Problem> {
    trash(&ctx, &principal, id, &if_match).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /spaces/{space_id}/trash`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(space): Path<Uuid>,
    Query(page): Query<PageRequest>,
) -> Result<Json<Page<TrashItem>>, Problem> {
    Ok(Json(list(&ctx, &principal, space, &page).await?))
}

/// `POST /trash/{id}/restore`.
async fn restore_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<impl IntoResponse, Problem> {
    let request: RestoreNode = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok(Json(restore(&ctx, &principal, id, request).await?))
}

/// A trashed node as `files_list_trash` answers it.
fn trash_item_schema() -> Value {
    let mut item = crate::mcp::node_schema();
    if let Some(required) = item["required"].as_array_mut() {
        for field in [
            "original_path",
            "original_ancestor_ids",
            "trashed_at",
            "trashed_by",
            "purge_at",
        ] {
            required.push(Value::from(field));
        }
    }
    item["properties"]["original_path"] = json!({
        "type": "string",
        "description": "The visible path it was trashed from; `…/` where ancestors are invisible"
    });
    item["properties"]["original_ancestor_ids"] = json!({
        "type": "array",
        "items": {"type": "string"},
        "description": "Visible folder ancestors of the original parent, root first, as global folder IDs; empty when the immediate parent is not visible"
    });
    item["properties"]["trashed_at"] =
        json!({"type": "string", "description": "When it was trashed"});
    item["properties"]["trashed_by"] = json!({
        "type": ["string", "null"],
        "description": "The account that trashed it"
    });
    item["properties"]["purge_at"] = json!({
        "type": "string",
        "description": "When the retention job may purge it"
    });
    item
}

pub(crate) fn tools() -> Result<[ToolSpec; 2], IncompleteTool> {
    Ok([
        ToolSpec::builder(
            "list_trash",
            "Trash",
            "Lists what is in a space's trash that the caller may view, newest first, with its original path, when and by whom it was trashed and when it may be purged. Give a space UUID from files_list, or omit space for your own Home, even when its only file is trashed. Pass next_cursor as cursor to continue.",
        ).title_in("de", "Papierkorb anzeigen")
        .input_schema(json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "space": {"type": ["string", "null"], "description": "The space UUID from the space field of a Files item returned by files_list; omit to list your own Home"},
                "cursor": {"type": "string"},
                "limit": {"type": "integer", "description": "At most 200; 50 without it"}
            }
        }))
        .output_schema(json!({
            "type": "object",
            "required": ["items", "next_cursor"],
            "properties": {
                "items": {"type": "array", "items": trash_item_schema()},
                "next_cursor": {"type": ["string", "null"]}
            }
        }))
        .annotations(ToolAnnotations::new(true, false, true, false))
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("GET", "/spaces/{id}/trash")
        .build()?,
        ToolSpec::builder(
            "restore",
            "Restore from trash",
            "Restores a trashed file or folder after the person confirms. It appears in parent, else its original folder when it is still there, else the space root, and is visible there to everyone who can view that destination; a restored folder's descendants become reachable again. Name conflicts follow on_conflict: rename (the default) adds a number, fail refuses.",
        ).title_in("de", "Aus dem Papierkorb wiederherstellen")
        .input_schema(json!({
            "type": "object",
            "required": ["id"],
            "additionalProperties": false,
            "properties": {
                "id": {"type": "string", "description": "Global ID of the trashed file or folder"},
                "parent": {"type": ["string", "null"], "description": "Global ID of the destination folder; the original folder when still live, else the space root"},
                "on_conflict": {"type": "string", "enum": ["fail", "rename"], "default": "rename",
                    "description": "Fail or add a number to a taken name"}
            }
        }))
        .output_schema(crate::mcp::node_schema())
        .transactional_replay()
        .annotations(ToolAnnotations::new(false, false, false, false))
        .always_confirm()
        .output_trust(OutputTrust::UserControlled)
        .rest_counterpart("POST", "/trash/{id}/restore")
        .build()?,
    ])
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    if action == "list_trash" {
        let space = match args.get("space") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_str()
                    .and_then(|raw| raw.parse::<Uuid>().ok())
                    .ok_or_else(|| {
                        Problem::validation([FieldError::new("/space", "expected a space UUID")])
                    })?,
            ),
        };
        let mut rest = args;
        if let Some(fields) = rest.as_object_mut() {
            fields.remove("space");
        }
        let page: PageRequest = serde_json::from_value(rest)
            .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
        let page = list_for(ctx, call.principal(), space, &page).await?;
        return serde_json::to_value(page).map_err(|e| Problem::internal(&e));
    }
    if action != "restore" {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let id = restore_id(&args)?;
    let mut rest = args;
    if let Some(fields) = rest.as_object_mut() {
        fields.remove("id");
    }
    let request: RestoreNode = serde_json::from_value(rest)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    let mut tx = ctx.begin(call.scope()).await?;
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        recheck_restored(ctx, &mut tx, call.principal(), value).await?;
        tx.commit().await?;
        return Ok(value.clone());
    }
    let item = restore_in(ctx, &mut tx, call.principal(), id, request).await?;
    let value = serde_json::to_value(item).map_err(|e| Problem::internal(&e))?;
    if let Some(replay) = call.replay() {
        replay.complete(&mut tx, &value).await?;
    }
    tx.commit().await?;
    Ok(value)
}

/// One page of the trash: a `Page<TrashItem>` for the API document.
#[derive(ToSchema)]
#[schema(as = FilesTrashPage)]
#[expect(dead_code, reason = "only its schema is used")]
struct TrashPage {
    items: Vec<TrashItem>,
    /// The cursor of the next page; `null` on the last page.
    #[schema(required)]
    next_cursor: Option<String>,
}

/// The trash routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str, description: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .description(Some(description))
    };
    let trash = op(
        "trashNode",
        "Moves a file, or a folder with everything in it, to the trash of its space.",
    )
    .parameter(request_header("If-Match", "The `ETag` the client holds"))
    .response("204", ApiResponse::new("It is in the trash"))
    .response("403", problem_response("The caller may not delete it"))
    .response("404", problem_response("No such file or folder"))
    .response(
        "409",
        problem_response("`files:not-trashable`: the root of a space or a mount"),
    )
    .response("412", problem_response("It changed since that `ETag`"))
    .build();
    let list = op(
        "listTrash",
        "What is in the trash of a space and may be viewed, the newest first.",
    )
    .parameters(Some(paging()))
    .response("200", answer::<TrashPage>("One page of the trash"))
    .response("404", problem_response("No such space"))
    .build();
    let restore = op(
        "restoreNode",
        "Takes a file or folder out of the trash, back to where it was or into `parent`.",
    )
    .request_body(Some(body::<RestoreNode>()))
    .response("200", answer::<NodeItem>("The restored file or folder"))
    .response("403", problem_response("The caller may not put it there"))
    .response(
        "404",
        problem_response("It is not in the trash, or no such folder"),
    )
    .response(
        "409",
        problem_response("The name is taken, or the path is too deep"),
    )
    .build();
    vec![
        RouteSpec::new(1, Method::DELETE, "/nodes/{id}", delete(trash_route), trash),
        RouteSpec::new(1, Method::GET, "/spaces/{id}/trash", get(list_route), list)
            .with_components(schemas::<TrashPage>()),
        RouteSpec::new(
            1,
            Method::POST,
            "/trash/{id}/restore",
            post(restore_route),
            restore,
        )
        .with_components(exchanged::<RestoreNode, NodeItem>()),
    ]
}
