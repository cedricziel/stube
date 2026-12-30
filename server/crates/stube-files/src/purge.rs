//! Permanent deletion, emptying the trash and the retention job (files tasks 11.3 and
//! 11.4, design D9).

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::delete;
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobOutcome};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::{Components, Content, Ref, Response as ApiResponse};
use stube_sdk::time::{Duration, OffsetDateTime};
use stube_sdk::{
    Actor, BlobHash, BoxFuture, ChangeKind, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Problem,
    RouteSpec, TxScope,
};
use uuid::Uuid;

use crate::events::{self, Verb};
use crate::jobs::module_context;
use crate::nodes::allow;
use crate::spaces::root_of;
use crate::tree::{AuthzView, Chain, Kind, lock_nodes};

/// The job kind that deletes trashed subtrees.
pub const PURGE_KIND: &str = "files.purge";

/// The recurring job that enqueues purges past the household's retention.
pub const RETENTION_KIND: &str = "files.trash-retention";

/// The most nodes one purge transaction deletes, matching the change log's page (D11).
pub const PURGE_BATCH: usize = 500;

/// What a `files.purge` run deletes: one trashed root's subtree, or every root the
/// caller already marked `purging`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PurgeRequest {
    /// The trashed root to delete; `None` deletes every purging root of the household.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<Uuid>,
}

/// The answer of a permanent delete that a job will finish.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct PurgeAccepted {
    /// The job that deletes the subtree.
    pub job: String,
}

/// `DELETE /trash/{id}`: deletes a trashed node and its subtree permanently.
///
/// # Errors
///
/// `not-found` for a missing, live or invisible node, `forbidden` without `delete`.
pub async fn delete_permanently(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    id: Uuid,
) -> Result<Option<PurgeAccepted>, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let authz = ctx.authz()?;
    let Some(node) = Chain::load(&mut tx, id).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let visible = node
        .visible(&mut tx, &AuthzView { authz, principal })
        .await?
        .is_some();
    // The lock keeps a restore from clearing the trash columns between this check and
    // the delete; a restore of the same row waits and then sees it gone or `purging`.
    let trashed: Option<(Option<OffsetDateTime>, bool)> = sqlx::query_as(
        "SELECT trashed_at, purging FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if !visible || trashed.is_none_or(|(trashed, purging)| trashed.is_none() || purging) {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    allow(authz, &mut tx, principal, "delete", node.node().object()).await?;
    let small = subtree_size(&mut tx, id).await? <= PURGE_BATCH;
    lock_subtree(&mut tx, id, small).await?;
    // Marked in both paths: the batch selects only trashed, purging roots, so a restore
    // that could ever clear the flag can never leave a half-deleted subtree. Explicitly
    // trashed descendants are marked too, so the listing hides them at once.
    sqlx::query(
        "WITH RECURSIVE sub AS ( \
           SELECT id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.id, s.depth + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         UPDATE m_files.nodes SET purging = true \
          WHERE household_id = core.current_household() AND trashed_at IS NOT NULL \
            AND id IN (SELECT id FROM sub)",
    )
    .bind(id)
    .bind(i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if small {
        while delete_batch(ctx, &mut tx, &scope, Some(id)).await? > 0 {}
        tx.commit().await?;
        return Ok(None);
    }
    let job = enqueue(ctx, &mut tx, &PurgeRequest { root: Some(id) }).await?;
    tx.commit().await?;
    Ok(Some(PurgeAccepted {
        job: job.to_string(),
    }))
}

/// `DELETE /spaces/{space_id}/trash`: empties the trash a job deletes.
///
/// # Errors
///
/// `not-found` for an unknown or invisible space, `forbidden` without `delete` on its
/// root or for a share-link principal.
pub async fn empty(
    ctx: &ModuleCtx,
    principal: &stube_sdk::Principal,
    space: Uuid,
) -> Result<PurgeAccepted, Problem> {
    if principal.kind() == stube_sdk::PrincipalKind::Link {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let root = root_of(&mut tx, space).await?;
    let authz = ctx.authz()?;
    let Some(chain) = Chain::load(&mut tx, root).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let visible = chain
        .visible(&mut tx, &AuthzView { authz, principal })
        .await?
        .is_some();
    if !visible {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    allow(authz, &mut tx, principal, "delete", chain.node().object()).await?;
    mark(&mut tx, Some(space), None).await?;
    let job = enqueue(ctx, &mut tx, &PurgeRequest::default()).await?;
    tx.commit().await?;
    Ok(PurgeAccepted {
        job: job.to_string(),
    })
}

/// Deletes one batch of `request` in its own transaction; `true` when nothing is left.
///
/// # Errors
///
/// The failures of opening or committing the transaction, authorization, the blob
/// store, the change log and the database.
pub async fn purge_step(
    ctx: &ModuleCtx,
    scope: &TxScope,
    request: &PurgeRequest,
) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let deleted = delete_batch(ctx, &mut tx, scope, request.root).await?;
    tx.commit().await?;
    Ok(deleted < PURGE_BATCH)
}

/// Marks every item past the household's retention `purging` and enqueues one purge.
///
/// # Errors
///
/// The failures of reading the settings, opening or committing the transaction, the
/// jobs service and the database.
pub async fn expire(ctx: &ModuleCtx, scope: &TxScope) -> Result<u64, Problem> {
    crate::history::expire(ctx, scope).await?;
    crate::missing::expire(ctx, scope, crate::missing::cutoff()).await?;
    let days = crate::settings::retention_days(ctx, scope).await?;
    let cutoff = OffsetDateTime::now_utc() - Duration::days(days);
    let mut tx = ctx.begin(scope).await?;
    let marked = mark(&mut tx, None, Some(cutoff)).await?;
    // Enqueue while any accepted root remains, so a job that died leaves a retry.
    let purging: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.nodes \
         WHERE household_id = core.current_household() \
           AND trashed_at IS NOT NULL AND purging)",
    )
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if marked > 0 || purging {
        enqueue(ctx, &mut tx, &PurgeRequest::default()).await?;
    }
    tx.commit().await?;
    Ok(marked)
}

/// Marks the trashed items of `space`, or of every space, that were trashed before `before`
/// `purging`; how many.
async fn mark(
    tx: &mut HouseholdTx,
    space: Option<Uuid>,
    before: Option<OffsetDateTime>,
) -> Result<u64, Problem> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND trashed_at IS NOT NULL \
           AND NOT purging AND ($1::uuid IS NULL OR space_id = $1) \
           AND ($2::timestamptz IS NULL OR trashed_at < $2)",
    )
    .bind(space)
    .bind(before)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    lock_nodes(tx, &ids).await?;
    // Asked again under the locks: one may have been restored, and even trashed again.
    sqlx::query(
        "UPDATE m_files.nodes SET purging = true \
         WHERE household_id = core.current_household() AND id = ANY($3) \
           AND trashed_at IS NOT NULL AND NOT purging \
           AND ($1::uuid IS NULL OR space_id = $1) \
           AND ($2::timestamptz IS NULL OR trashed_at < $2)",
    )
    .bind(space)
    .bind(before)
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map(|marked| marked.rows_affected())
    .map_err(|e| Problem::internal(&e))
}

/// Locks the trashed nodes of `id`'s subtree, or `all` of it.
async fn lock_subtree(tx: &mut HouseholdTx, id: Uuid, all: bool) -> Result<(), Problem> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE sub AS ( \
           SELECT id, trashed_at, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.id, n.trashed_at, s.depth + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         SELECT id FROM sub WHERE $3 OR trashed_at IS NOT NULL",
    )
    .bind(id)
    .bind(i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .bind(all)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    lock_nodes(tx, &ids).await?;
    Ok(())
}

/// Enqueues the purge run that deletes `request`; all-root runs deduplicate against
/// each other, because their payload is the same.
async fn enqueue(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    request: &PurgeRequest,
) -> Result<stube_sdk::jobs::JobId, Problem> {
    let purge = request;
    let payload = serde_json::to_string(purge).map_err(|e| Problem::internal(&e))?;
    let request = EnqueueRequest::new(PURGE_KIND, payload);
    let jobs = ctx.jobs().map_err(|error| {
        tracing::error!(%error, "the jobs service is unavailable");
        Problem::core(CoreProblem::Internal)
    })?;
    // One pending run per target: every all-root run has the same payload, and a root
    // run is keyed by its root.
    let request = match purge.root {
        Some(root) => request.dedup_key(format!("files.purge:{root}")),
        None => request.dedup_key("files.purge"),
    };
    jobs.enqueue(tx, request)
        .await
        .map_err(JobError::into_problem)
}

/// Deletes up to [`PURGE_BATCH`] nodes of `root`'s subtree, or of every purging root,
/// deepest first, and records each in its space's changes.
async fn delete_batch(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    root: Option<Uuid>,
) -> Result<usize, Problem> {
    let mut rows = purge_rows(tx, root).await?;
    // Another purge can delete some of them first; the next read leaves those out.
    while !lock_rows(tx, &rows).await? {
        rows = purge_rows(tx, root).await?;
    }
    if rows.is_empty() {
        return Ok(0);
    }
    let authz = ctx.authz()?;
    let blobs = ctx.blobs().map_err(|error| {
        tracing::error!(%error, "the blob store is unavailable");
        Problem::core(CoreProblem::Internal)
    })?;
    let mut changes: BTreeMap<Uuid, Vec<(GlobalId, ChangeKind)>> = BTreeMap::new();
    let mut ids = Vec::with_capacity(rows.len());
    let principal = match scope.actor() {
        Actor::Principal(principal) => Some(principal.as_ref()),
        _ => None,
    };
    for &(id, kind, ..) in &rows {
        // The row is still here: the `deleted` event carries its last state (D10).
        let data = events::NodeData::load(tx, id).await?;
        events::publish(
            ctx,
            tx,
            principal,
            &data,
            events::verb(kind, Verb::Deleted),
            &[],
        )
        .await?;
        let object = ObjectRef::new(kind.type_name(), id);
        match scope.actor() {
            Actor::Principal(principal) => authz.remove_object(tx, principal, &object).await?,
            _ => authz.remove_object_scoped(tx, scope, &object).await?,
        }
        ids.push(id);
    }
    // After the permissions, which other writes also change before their contents.
    crate::history::lock_for_purge(ctx, tx, &ids).await?;
    for (id, kind, space, blob_hash) in rows {
        if kind == Kind::File
            && let Some(bytes) = blob_hash
        {
            crate::history::purge(ctx, tx, id).await?;
            let hash: [u8; 32] = bytes
                .try_into()
                .map_err(|_| Problem::core(CoreProblem::Internal))?;
            let owner = node_global(kind, id)?;
            blobs
                .release(tx, &owner, Some(&BlobHash::from_bytes(hash)))
                .await
                .map_err(|error| {
                    tracing::warn!(?error, %id, "releasing a purged blob failed");
                    Problem::core(CoreProblem::Internal)
                })?;
        }
        changes
            .entry(space)
            .or_default()
            .push((node_global(kind, id)?, ChangeKind::Destroyed));
    }
    sqlx::query(
        "DELETE FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    // What a link delivered into a folder is forgotten with the folder.
    sqlx::query(
        "DELETE FROM m_files.link_uploads \
         WHERE household_id = core.current_household() AND folder_id = ANY($1)",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    // Record in collection order, as every other writer does, so concurrent purges
    // take the change log's locks in one order.
    let mut by_collection: BTreeMap<Uuid, Vec<(GlobalId, ChangeKind)>> = BTreeMap::new();
    for (space, entries) in changes {
        let collection = root_of(tx, space).await?;
        by_collection.entry(collection).or_default().extend(entries);
    }
    for (collection, entries) in by_collection {
        crate::changes::record(ctx, tx, collection, &entries).await?;
    }
    Ok(ids.len())
}

/// The deepest nodes of `root`'s subtree, or of every purging root, at most
/// [`PURGE_BATCH`]; deleting them keeps every parent until its children are gone.
///
/// Seeds only trashed, purging rows: a root the caller never accepted for deletion, or
/// one a restore cleared, is never touched.
async fn purge_rows(
    tx: &mut HouseholdTx,
    root: Option<Uuid>,
) -> Result<Vec<(Uuid, Kind, Uuid, Option<Vec<u8>>)>, Problem> {
    let max_depth = i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX);
    let rows: Vec<(Uuid, String, Uuid, Option<Vec<u8>>)> = sqlx::query_as(
        "WITH RECURSIVE sub AS ( \
           SELECT id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() \
              AND trashed_at IS NOT NULL AND purging \
              AND ($1::uuid IS NULL OR id = $1) \
           UNION ALL \
           SELECT n.id, s.depth + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         SELECT n.id, n.kind, n.space_id, n.blob_hash FROM m_files.nodes n \
          JOIN (SELECT id, max(depth) AS depth FROM sub GROUP BY id) r ON r.id = n.id \
          ORDER BY r.depth DESC, n.id LIMIT $3",
    )
    .bind(root)
    .bind(max_depth)
    .bind(i64::try_from(PURGE_BATCH).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    rows.into_iter()
        .map(|(id, kind, space, blob_hash)| Ok((id, Kind::parse(&kind)?, space, blob_hash)))
        .collect()
}

/// Locks `rows` before their last state is read, so that a subtree sync cannot raise a version
/// between the `deleted` event and the delete: subscribers pass over an event that is older
/// than what they know. `false` when one of them is gone.
async fn lock_rows(
    tx: &mut HouseholdTx,
    rows: &[(Uuid, Kind, Uuid, Option<Vec<u8>>)],
) -> Result<bool, Problem> {
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    Ok(lock_nodes(tx, &ids).await? == ids.len())
}

/// How many nodes `id`'s subtree holds, `id` included.
async fn subtree_size(tx: &mut HouseholdTx, id: Uuid) -> Result<usize, Problem> {
    let max_depth = i64::try_from(crate::tree::MAX_DEPTH + 1).unwrap_or(i64::MAX);
    let count: i64 = sqlx::query_scalar(
        "WITH RECURSIVE sub AS ( \
           SELECT id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 \
           UNION ALL \
           SELECT n.id, s.depth + 1 FROM sub s JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.parent_id = s.id \
            WHERE s.depth < $2) \
         SELECT count(DISTINCT id) FROM sub",
    )
    .bind(id)
    .bind(max_depth)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(usize::try_from(count).unwrap_or(usize::MAX))
}

/// The global ID of a node.
fn node_global(kind: Kind, id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts(crate::MODULE_ID, kind.segment(), id)
        .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// `DELETE /trash/{id}`.
async fn delete_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Response, Problem> {
    match delete_permanently(&ctx, &principal, id).await? {
        None => Ok(StatusCode::NO_CONTENT.into_response()),
        Some(accepted) => Ok((StatusCode::ACCEPTED, Json(accepted)).into_response()),
    }
}

/// `DELETE /spaces/{space_id}/trash`.
async fn empty_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(space): Path<Uuid>,
) -> Result<Response, Problem> {
    let accepted = empty(&ctx, &principal, space).await?;
    Ok((StatusCode::ACCEPTED, Json(accepted)).into_response())
}

/// The purge routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let accepted = described("The subtree is being deleted by a job", "PurgeAccepted");
    let delete_op = OperationBuilder::new()
        .operation_id(Some("deleteTrashNode"))
        .tag("files")
        .response("202", accepted.clone())
        .response("204", ApiResponse::new("Deleted in the request"))
        .build();
    let empty_op = OperationBuilder::new()
        .operation_id(Some("emptyTrash"))
        .tag("files")
        .response("202", accepted)
        .build();
    vec![
        RouteSpec::new(
            1,
            Method::DELETE,
            "/trash/{id}",
            delete(delete_route),
            delete_op,
        )
        .with_components(components()),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/spaces/{id}/trash",
            delete(empty_route),
            empty_op,
        )
        .with_components(components()),
    ]
}

/// A JSON response naming `name`.
fn described(description: &str, name: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

/// The schemas the purge operations reference.
fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("PurgeAccepted".to_owned(), PurgeAccepted::schema());
    components
}

/// Runs `files.purge` jobs.
#[derive(Debug)]
pub struct PurgeJob;

impl JobHandler for PurgeJob {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async move {
            let Ok(request) = serde_json::from_str::<PurgeRequest>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(module) = module_context() else {
                return retry("not-ready");
            };
            let mut cancelled = std::pin::pin!(ctx.cancelled());
            loop {
                tokio::select! {
                    () = &mut cancelled => {
                        return JobOutcome::Retry {
                            after: None,
                            code: ErrorCode::CANCELLED,
                        };
                    }
                    step = purge_step(module, &scope, &request) => match step {
                        Ok(true) => return JobOutcome::Done,
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(?error, job = %ctx.job_id(), "purge failed");
                            return retry("purge-failed");
                        }
                    },
                }
            }
        })
    }
}

/// Runs `files.trash-retention` jobs.
#[derive(Debug)]
pub struct RetentionJob;

impl JobHandler for RetentionJob {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async move {
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(module) = module_context() else {
                return retry("not-ready");
            };
            match expire(module, &scope).await {
                Ok(_) => JobOutcome::Done,
                Err(error) => {
                    tracing::warn!(?error, job = %ctx.job_id(), "retention failed");
                    retry("retention-failed")
                }
            }
        })
    }
}

/// A failure worth another attempt.
fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED),
    }
}
