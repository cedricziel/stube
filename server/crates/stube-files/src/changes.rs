//! Changes sync (files design D11): one collection per space, the recorder every
//! mutating transaction calls, `GET /spaces/{id}/changes` and the filter that decides
//! which destroyed nodes reach a caller.

use std::collections::HashSet;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::routing::get;
use http::Method;
use serde::Deserialize;
use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{
    BoxFuture, ChangeFilter, ChangeKind, ChangeSet, Changes, CoreProblem, FieldError, GlobalId,
    ModuleCtx, Principal, PrincipalKind, Problem, RouteSpec, SyncState, TxScope,
};
use uuid::Uuid;

use crate::describe::{answer, query, required_query, schemas};
use crate::scan::problem_response;

/// The most changes one transaction may record: a page is `max_changes` ids, and a copy,
/// purge or scan that records more than this per transaction could never be delivered
/// within one page (D11).
pub const MAX_PER_TRANSACTION: usize = 500;

/// The page size when the client sends no `max_changes`.
const DEFAULT_MAX_CHANGES: u32 = 500;

/// The largest page a request may ask for: reading the whole change log in one response
/// would hold the household's rows in memory for a value the client chooses.
const MAX_PAGE: u32 = 1_000;

/// The permission a caller needs on a space root to read its changes.
const VIEW: &str = "view";

/// The module's change log.
///
/// # Errors
///
/// `500 internal` when the host provided no change log for a `db` module.
pub fn service(ctx: &ModuleCtx) -> Result<&dyn Changes, Problem> {
    ctx.changes().map_err(|error| {
        tracing::error!(%error, "change log unavailable");
        Problem::core(CoreProblem::Internal)
    })
}

/// The space's change collection, `files/folder:<root uuid>` (D11).
#[must_use]
pub fn collection(root: Uuid) -> String {
    format!("files/folder:{root}")
}

/// The root folder of space `space` in the transaction's household.
///
/// # Errors
///
/// `404 not-found` for a space the household does not have.
pub async fn root_of(tx: &mut HouseholdTx, space: Uuid) -> Result<Uuid, Problem> {
    let row: Option<(Uuid,)> = sqlx::query_as(
        "SELECT root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(space)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(|(root,)| root)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// The state of the space `node` lives in, for a list response (D11). Take it before
/// reading the page's rows, so the page holds every change up to it.
///
/// # Errors
///
/// `404 not-found` when the household has no such node.
pub async fn state_of_node(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    node: Uuid,
) -> Result<SyncState, Problem> {
    let root: Option<(Uuid,)> = sqlx::query_as(
        "SELECT s.root_id FROM m_files.spaces s \
         JOIN m_files.nodes n ON n.space_id = s.id \
         WHERE n.id = $1",
    )
    .bind(node)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let (root,) = root.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    service(ctx)?.state(tx, principal, &collection(root)).await
}

/// Records `entries` in the changes of `root`'s space, inside the mutating transaction.
///
/// Call it once per affected space and last in the transaction, with only the nodes the
/// operation acted on: never their descendants, so trashing or moving a folder stays one
/// entry, and a cross-space move records `destroyed` in the old and `created` in the new
/// collection. Record several spaces in collection order to keep writers deadlock-free
/// (D11).
///
/// # Errors
///
/// `500 internal` when a transaction records more than [`MAX_PER_TRANSACTION`] entries,
/// which a page could not carry; `internal` on a database failure.
pub async fn record(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    root: Uuid,
    entries: &[(GlobalId, ChangeKind)],
) -> Result<(), Problem> {
    if entries.len() > MAX_PER_TRANSACTION {
        return Err(Problem::internal(&TooManyChanges(entries.len())));
    }
    service(ctx)?.record(tx, &collection(root), entries).await
}

/// More changes in one transaction than a page can hold.
#[derive(Debug, thiserror::Error)]
#[error("{0} changes in one transaction, more than {MAX_PER_TRANSACTION}")]
struct TooManyChanges(usize);

/// The filter Files hands to [`Changes::since`] (D11).
pub struct FilesChangeFilter<'a> {
    authz: &'a dyn Authz,
}

impl<'a> FilesChangeFilter<'a> {
    /// The filter over `authz`, usually `ctx.authz()?`.
    #[must_use]
    pub fn new(authz: &'a dyn Authz) -> Self {
        Self { authz }
    }

    /// The ids of `ids` for which `principal` holds `view`, now or at removal.
    async fn viewable(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        ids: &[GlobalId],
        removed: bool,
    ) -> Result<Vec<GlobalId>, Problem> {
        let mut kept = Vec::new();
        for chunk in ids.chunks(MAX_BATCH) {
            let objects: Vec<ObjectRef> = chunk.iter().map(ObjectRef::from).collect();
            let answers = if removed {
                self.authz
                    .check_removed(tx, principal, VIEW, &objects)
                    .await?
            } else {
                self.authz
                    .check_batch(tx, principal, VIEW, &objects)
                    .await?
            };
            kept.extend(
                chunk
                    .iter()
                    .zip(answers)
                    .filter(|(_, shown)| *shown)
                    .map(|(id, _)| id.clone()),
            );
        }
        Ok(kept)
    }

    /// Whether `ids` were visible when they were destroyed.
    ///
    /// A node that still exists — trashed, or moved into another space — keeps its row and
    /// was visible: the handler checked `view` on the space root, every node of a space
    /// inherits it, and Files has no rule that denies an inherited permission. A
    /// permanently deleted node has no row, so the tuples authorization retains for it
    /// answer whether the caller held `view` when it went.
    async fn destroyed_visible(
        &self,
        tx: &mut HouseholdTx,
        principal: &Principal,
        ids: &[GlobalId],
    ) -> Result<Vec<GlobalId>, Problem> {
        let uuids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
        let existing: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM m_files.nodes WHERE id = ANY($1)")
                .bind(&uuids)
                .fetch_all(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
        let existing: HashSet<Uuid> = existing.into_iter().collect();
        let deleted: Vec<GlobalId> = ids
            .iter()
            .filter(|id| !existing.contains(&id.uuid()))
            .cloned()
            .collect();
        let removed: HashSet<GlobalId> = self
            .viewable(tx, principal, &deleted, true)
            .await?
            .into_iter()
            .collect();
        Ok(ids
            .iter()
            .filter(|id| existing.contains(&id.uuid()) || removed.contains(*id))
            .cloned()
            .collect())
    }
}

impl std::fmt::Debug for FilesChangeFilter<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilesChangeFilter").finish_non_exhaustive()
    }
}

impl ChangeFilter for FilesChangeFilter<'_> {
    fn visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(self.viewable(tx, principal, ids, false))
    }

    fn was_visible<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<GlobalId>, Problem>> {
        Box::pin(self.destroyed_visible(tx, principal, ids))
    }
}

/// [`changes`](self) of `space` since `state`, for a caller holding `view` on its root.
///
/// # Errors
///
/// `404 not-found` for an unknown or invisible space, `410 cannot-calculate-changes` for a
/// state the caller did not receive for this collection, and the failures of
/// [`Changes::since`].
pub async fn changes_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    space: Uuid,
    state: &SyncState,
    max_changes: u32,
) -> Result<ChangeSet, Problem> {
    let root = root_of(tx, space).await?;
    let authz = ctx.authz()?;
    if !authz
        .check(tx, principal, VIEW, &ObjectRef::new("files/folder", root))
        .await?
    {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let filter = FilesChangeFilter::new(authz);
    service(ctx)?
        .since(
            tx,
            principal,
            &collection(root),
            state,
            max_changes,
            &filter,
        )
        .await
}

/// `GET /spaces/{id}/changes` (D11).
#[derive(Debug, Default, Deserialize)]
struct ChangesQuery {
    /// The sealed state the client holds.
    since: Option<String>,
    /// The most ids one page may hold.
    max_changes: Option<u32>,
}

/// `GET /spaces/{id}/changes`.
async fn changes_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(space): Path<Uuid>,
    Query(query): Query<ChangesQuery>,
) -> Result<Json<ChangeSet>, Problem> {
    if principal.kind() == PrincipalKind::Link {
        // D12: a link is rooted at the linked node and cannot sync a space.
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let since = query
        .since
        .ok_or_else(|| Problem::validation([FieldError::new("/since", "is required")]))?;
    let state = SyncState::new(since);
    let max_changes = query
        .max_changes
        .unwrap_or(DEFAULT_MAX_CHANGES)
        .min(MAX_PAGE);
    let scope = TxScope::from_principal(&principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let set = changes_in(&ctx, &mut tx, &principal, space, &state, max_changes).await?;
    tx.commit().await?;
    Ok(Json(set))
}

/// What changed in a space since a state: a `ChangeSet` for the API document.
#[derive(ToSchema)]
#[schema(as = FilesChanges)]
#[expect(dead_code, reason = "only its schema is used")]
struct ChangesBody {
    /// The IDs of files and folders made since then.
    created: Vec<String>,
    /// The IDs of those that were there and changed.
    updated: Vec<String>,
    /// The IDs of those that are gone, or that the caller may no longer view.
    destroyed: Vec<String>,
    /// The state to ask with next time.
    new_state: String,
    /// Whether more changes follow from `new_state`.
    has_more: bool,
}

/// The changes route of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = OperationBuilder::new()
        .operation_id(Some("listSpaceChanges"))
        .description(Some(
            "What changed in a space since a `state` that a listing or an earlier answer gave.",
        ))
        .tag("files")
        .parameter(required_query(
            "since",
            "The state the client holds",
            String::schema(),
        ))
        .parameter(query(
            "max_changes",
            "At most 1000; 500 without it",
            u32::schema(),
        ))
        .response("200", answer::<ChangesBody>("The changes"))
        .response("404", problem_response("No such space"))
        .response(
            "410",
            problem_response("`cannot-calculate-changes`: read the listings again"),
        )
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/spaces/{id}/changes",
            get(changes_route),
            op,
        )
        .with_components(schemas::<ChangesBody>()),
    ]
}
