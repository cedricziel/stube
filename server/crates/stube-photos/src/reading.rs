//! Reading photos so that they are found by what they show (photo-intelligence design D9).
//!
//! `photos.derive` leaves a row for each photo with a new preview, in its own transaction.
//! `photos.ml-kick` adds the photos that were there before (`library`), looks for such rows
//! every minute and starts `photos.ml-process` (`batch`), which asks the photo worker about
//! them. Without a worker nothing is read, and
//! the rows wait. When the household switches the search off, `photos.ml-forget` (`forget`)
//! deletes everything that was read.

mod batch;
mod forget;
mod library;
mod query;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::search::QueryEmbedder;
use stube_sdk::{BoxFuture, Contributions, GlobalId, ModuleCtx, ModuleError, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::PhotosConfig;
use crate::extract::{permanent, retry};
use crate::intelligence::{AssetRef, PhotoIntelligence, PhotosStore, Wants};
use crate::ml::{Worker, WorkerState};
use crate::status::{PhotosIntelligence, PhotosSemantic, PhotosWorker, PhotosWorkerState};
use crate::timeline::AssetKind;

const KICK: &str = "photos.ml-kick";
const PROCESS: &str = "photos.ml-process";
const FORGET: &str = "photos.ml-forget";

/// How long the deletion waits after the search was switched off. A search document that was
/// built with its vector just before is queued by then, and the deletion replaces it.
const SETTLE: Duration = Duration::from_secs(30);

/// The queue of everything that asks the photo worker.
const QUEUE: &str = "ml";

/// The rows of `ml_asset_state` that can be read now; no claim of a running batch holds them.
const DUE: &str = "s.clip_needed AND s.next_attempt_at <= now() \
                   AND (s.claimed_until IS NULL OR s.claimed_until < now())";

/// Reads photos through the photo worker that the configuration names.
#[derive(Debug, Clone)]
pub struct Reading {
    store: PhotosStore,
    worker: Arc<OnceLock<Option<Arc<Worker>>>>,
}

impl Reading {
    /// The implementation for [`crate::Photos::with_intelligence`].
    #[must_use]
    pub fn build(store: PhotosStore) -> Arc<dyn PhotoIntelligence> {
        Arc::new(Self::new(store))
    }

    fn new(store: PhotosStore) -> Self {
        Self {
            store,
            worker: Arc::default(),
        }
    }

    fn ctx(&self) -> Result<&ModuleCtx, JobOutcome> {
        self.store.ctx().map_err(|_| retry("not-ready"))
    }

    /// The configured worker; `None` when photos are not to be read.
    fn worker(&self) -> Result<Option<&Worker>, JobOutcome> {
        // Set by `configure`, which every start of the server calls.
        self.worker
            .get()
            .map(Option::as_deref)
            .ok_or_else(|| retry("not-ready"))
    }

    /// Notes whether the household lets its photos be read, adds the next ones of the library
    /// and starts the reading when photos wait for it.
    async fn kick(&self, job: &JobCtx) -> Result<(), JobOutcome> {
        let ctx = self.ctx()?;
        let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
        let wants = crate::settings::wants(ctx, &scope).await;
        let on = wants.map_err(|_| retry("settings"))?.embedding;
        let worker = self.worker()?;
        let has_worker = worker.is_some();
        let is_silent = match worker {
            Some(worker) if on => worker.state().await == WorkerState::Unreachable,
            _ => false,
        };
        let mut tx = ctx.begin(&scope).await.map_err(|_| database())?;
        let reads = follow(ctx, &mut tx, on).await?;
        note_silence(&mut tx, is_silent).await?;
        if reads && has_worker {
            library::add_next(&mut tx).await.map_err(|_| database())?;
            library::wake_restored(&mut tx)
                .await
                .map_err(|_| database())?;
            start_if_due(ctx, &mut tx, Duration::ZERO).await?;
        }
        job.complete_in(&mut tx)
            .await
            .map_err(|_| retry("lease-lost"))?;
        tx.commit().await.map_err(|_| database())
    }
}

/// Brings the household's row in line with the setting `on`, and says whether its photos may be
/// read. The row is made when the reading begins, and only the deletion removes it. So a
/// household that switches the search on again waits until the deletion has ended.
async fn follow(ctx: &ModuleCtx, tx: &mut HouseholdTx, on: bool) -> Result<bool, JobOutcome> {
    let was_on: Option<bool> = sqlx::query_scalar(
        "SELECT semantic_on FROM m_photos.ml_household_state WHERE household_id = $1",
    )
    .bind(tx.household())
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| database())?;
    let statement = match (on, was_on) {
        (true, Some(true)) => return Ok(true),
        (true, None) => {
            "INSERT INTO m_photos.ml_household_state (household_id, semantic_on) \
             VALUES ($1, true) ON CONFLICT DO NOTHING"
        }
        // Rows can be there without one of the household: photos were uploaded, and the search
        // switched off, before this job ran for the first time.
        (false, None) => {
            "INSERT INTO m_photos.ml_household_state (household_id) \
             SELECT $1 WHERE EXISTS (SELECT FROM m_photos.ml_asset_state WHERE household_id = $1) \
                OR EXISTS (SELECT FROM m_photos.ml_asset_embeddings WHERE household_id = $1) \
             ON CONFLICT DO NOTHING"
        }
        (_, Some(_)) => {
            "UPDATE m_photos.ml_household_state SET semantic_on = false, updated_at = now() \
             WHERE household_id = $1 AND semantic_on"
        }
    };
    let changed = sqlx::query(statement)
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(|_| database())?;
    if on && was_on.is_none() {
        return Ok(true);
    }
    if was_on.is_some() || changed.rows_affected() > 0 {
        let request = EnqueueRequest::new(FORGET, "{}")
            .dedup_key("forget")
            .run_at(OffsetDateTime::now_utc() + SETTLE);
        enqueue(ctx, tx, request).await?;
    }
    Ok(false)
}

/// Keeps since when the worker has not answered.
async fn note_silence(tx: &mut HouseholdTx, is_silent: bool) -> Result<(), JobOutcome> {
    sqlx::query(
        "UPDATE m_photos.ml_household_state \
         SET worker_silent_since = CASE WHEN $2 THEN now() END, updated_at = now() \
         WHERE household_id = $1 AND (worker_silent_since IS NOT NULL) <> $2",
    )
    .bind(tx.household())
    .bind(is_silent)
    .execute(tx.conn())
    .await
    .map_err(|_| database())?;
    Ok(())
}

/// Queues `photos.ml-process`, to start after `rest`, when a photo can be read now. One that
/// already waits is enough.
async fn start_if_due(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    rest: Duration,
) -> Result<(), JobOutcome> {
    let due: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT EXISTS (SELECT FROM m_photos.ml_asset_state s WHERE s.household_id = $1 AND {DUE})"
    )))
    .bind(tx.household())
    .fetch_one(tx.conn())
    .await
    .map_err(|_| database())?;
    if !due {
        return Ok(());
    }
    let mut request = EnqueueRequest::typed(&Process {}).map_err(|_| permanent("payload"))?;
    if !rest.is_zero() {
        request = request.run_at(OffsetDateTime::now_utc() + rest);
    }
    enqueue(ctx, tx, request.dedup_key("process")).await
}

async fn enqueue(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    request: EnqueueRequest,
) -> Result<(), JobOutcome> {
    ctx.jobs()
        .map_err(|_| retry("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map_err(|_| retry("ml-enqueue"))?;
    Ok(())
}

fn database() -> JobOutcome {
    retry("database")
}

fn retry_after(after: Option<Duration>, code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

impl PhotoIntelligence for Reading {
    fn configure(&self, config: &PhotosConfig) -> Result<(), ModuleError> {
        let worker = Worker::from_config(config)?;
        let _ = self.worker.set(worker.map(Arc::new));
        Ok(())
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(
            JobKind::new(KICK, Arc::new(Kick(self.clone())))
                .lease(Duration::from_secs(60))
                .max_attempts(1),
        );
        contributions.add(RecurringJob::new(KICK, KICK, "* * * * *").per_household());
        contributions.add(
            JobKind::new(PROCESS, Arc::new(batch::Handler::new(self.clone())))
                .queue(QUEUE)
                .priority(-1)
                .lease(Duration::from_secs(300))
                .max_attempts(20),
        );
        contributions.add(
            JobKind::new(FORGET, Arc::new(forget::Handler(self.clone())))
                .priority(-1)
                .lease(Duration::from_secs(300))
                .max_attempts(20),
        );
        if let Some(Some(worker)) = self.worker.get() {
            let embedder = query::Embedder::new(Arc::clone(worker))?;
            contributions.add::<Box<dyn QueryEmbedder>>(Box::new(embedder));
        }
        Ok(())
    }

    fn preview_ready<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: AssetRef,
        wants: Wants,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            if asset.kind != AssetKind::Photo {
                return Ok(());
            }
            // A photo without a row is one the library's reading adds when the search is on.
            let statement = if wants.embedding {
                "INSERT INTO m_photos.ml_asset_state AS s \
                   (household_id, asset_id, asset_revision, from_library) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (household_id, asset_id) DO UPDATE SET \
                   asset_revision = excluded.asset_revision, clip_needed = true, \
                   clip_failures = 0, last_error = NULL, from_library = excluded.from_library, \
                   next_attempt_at = now(), claimed_until = NULL, claim_token = NULL \
                 WHERE s.asset_revision <> excluded.asset_revision"
            } else {
                "DELETE FROM m_photos.ml_asset_state \
                 WHERE household_id = $1 AND asset_id = $2 AND asset_revision <> $3 \
                   AND $4 IS NOT NULL"
            };
            sqlx::query(statement)
                .bind(tx.household())
                .bind(asset.id)
                .bind(asset.revision)
                // New uploads are found before the many photos of a mounted folder.
                .bind(asset.mounted)
                .execute(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            Ok(())
        })
    }

    /// The vector and the row go with the photo by their foreign keys, its search document,
    /// which holds the vector too, by this. No later submission can bring that back.
    fn asset_deleted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: Uuid,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let id = GlobalId::from_parts(crate::MODULE_ID, "asset", asset)
                .map_err(|error| Problem::internal(&error))?;
            let search = self.store.ctx()?.search();
            search
                .map_err(|error| Problem::internal(&error))?
                .remove(tx, &id, i64::MAX)
                .await
                .map_err(|error| Problem::internal(&error))
        })
    }

    fn status<'a>(
        &'a self,
        scope: &'a TxScope,
        manages: bool,
    ) -> BoxFuture<'a, Result<PhotosIntelligence, Problem>> {
        Box::pin(async move {
            let ctx = self.store.ctx()?;
            let enabled = crate::settings::wants(ctx, scope).await?.embedding;
            let worker = self.worker.get().and_then(Option::as_deref);
            let mut tx = ctx.begin(scope).await?;
            let (is_read, is_long_silent): (bool, bool) = sqlx::query_as(
                "SELECT coalesce(bool_and(semantic_on AND library_read_at IS NOT NULL), false), \
                   coalesce(bool_and(worker_silent_since <= now() - interval '10 minutes'), false) \
                 FROM m_photos.ml_household_state WHERE household_id = $1",
            )
            .bind(tx.household())
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            tx.commit().await?;
            let state = match worker {
                _ if !manages => None,
                None => Some(PhotosWorkerState::NotConfigured),
                Some(worker) => Some(match worker.state().await {
                    WorkerState::Ready => PhotosWorkerState::Ready,
                    WorkerState::Unreachable if is_long_silent => PhotosWorkerState::Unreachable,
                    WorkerState::Unreachable | WorkerState::Degraded => PhotosWorkerState::Degraded,
                }),
            };
            Ok(PhotosIntelligence {
                semantic: PhotosSemantic {
                    enabled,
                    reading: enabled && worker.is_some() && !is_read,
                },
                worker: state.map(|state| PhotosWorker { state }),
            })
        })
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Process {}

impl JobPayload for Process {
    const KIND: &'static str = PROCESS;
}

struct Kick(Reading);

impl JobHandler for Kick {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let reading = self.0.clone();
        Box::pin(async move {
            match reading.kick(&job).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

#[cfg(test)]
mod tests;
