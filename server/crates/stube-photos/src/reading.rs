//! Reading photos so that they are found by what they show (photo-intelligence design D9).
//!
//! `photos.derive` leaves a row for each photo with a new preview, in its own transaction.
//! `photos.ml-kick` adds the photos that were there before (`library`), looks for such rows
//! every minute and starts `photos.ml-process` (`batch`), which asks the photo worker about
//! them. Without a worker nothing is read, and
//! the rows wait. When the household switches the search off, `photos.ml-forget` (`forget`)
//! deletes everything that was read.
//!
//! In a household that lets faces be recognised, the same code also looks for them, with the
//! worker's face model, in `photos.faces-detect` and with its own state (`work`). When that is
//! switched off, nothing is looked for any more, and the faces found so far stay.
//! `photos.faces-cluster` (`cluster`) gives the faces found to the people they belong to, and
//! finds new people (`seed`).

mod batch;
mod cluster;
mod crop;
mod faces;
mod forget;
mod library;
mod people;
mod people_api;
mod people_correct;
mod people_correct_mcp;
mod people_delete;
mod people_edit;
mod people_mcp;
mod people_merge;
mod people_purge;
mod people_search;
mod people_take_off;
mod query;
mod seed;
mod work;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob,
};
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::search::QueryEmbedder;
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, GlobalId, ModuleCtx, ModuleError, Principal, Problem,
};
use time::OffsetDateTime;
use uuid::Uuid;

use self::work::Work;
use crate::PhotosConfig;
use crate::extract::{permanent, retry};
use crate::intelligence::{AssetRef, PersonPhotos, PhotoIntelligence, PhotosStore, Wants};
use crate::ml::{Worker, WorkerState};
use crate::status::{
    PhotosFaces, PhotosIntelligence, PhotosSemantic, PhotosWorker, PhotosWorkerState,
};
use crate::timeline::AssetKind;

const KICK: &str = "photos.ml-kick";
const PROCESS: &str = "photos.ml-process";
const DETECT: &str = "photos.faces-detect";
const CLUSTER: &str = "photos.faces-cluster";
const FORGET: &str = "photos.ml-forget";

/// How long the deletion waits after the search was switched off. A search document that was
/// built with its vector just before is queued by then, and the deletion replaces it.
const SETTLE: Duration = Duration::from_secs(30);

/// The queue of everything that asks the photo worker.
const QUEUE: &str = "ml";

/// Reads photos through the photo worker that the configuration names.
#[derive(Debug, Clone)]
pub struct Reading {
    store: PhotosStore,
    workers: Arc<OnceLock<Workers>>,
}

/// The configured worker with each of its models; `None` for what it is not to be used for.
#[derive(Debug)]
struct Workers {
    search: Option<Arc<Worker>>,
    faces: Option<Arc<Worker>>,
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
            workers: Arc::default(),
        }
    }

    fn ctx(&self) -> Result<&ModuleCtx, JobOutcome> {
        self.store.ctx().map_err(|_| retry("not-ready"))
    }

    /// The configured worker; `None` when photos are not to be read for `work`.
    fn worker(&self, work: Work) -> Result<Option<&Worker>, JobOutcome> {
        // Set by `configure`, which every start of the server calls.
        let workers = self.workers.get().ok_or_else(|| retry("not-ready"))?;
        Ok(match work {
            Work::Search => workers.search.as_deref(),
            Work::Faces => workers.faces.as_deref(),
        })
    }

    /// Notes whether the household lets its photos be read, adds the next ones of the library
    /// and starts the reading when photos wait for it.
    async fn kick(&self, job: &JobCtx) -> Result<(), JobOutcome> {
        let ctx = self.ctx()?;
        let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
        let wants = crate::settings::wants(ctx, &scope).await;
        let wants = wants.map_err(|_| retry("settings"))?;
        let is_silent = match self.worker(Work::Search)? {
            Some(worker) if wants.embedding => worker.state().await == WorkerState::Unreachable,
            _ => false,
        };
        let mut tx = ctx.begin(&scope).await.map_err(|_| database())?;
        for work in Work::ALL {
            let reads = follow(ctx, &mut tx, work, work.is_wanted(wants)).await?;
            if let (true, Some(worker)) = (reads, self.worker(work)?) {
                library::add_next(&mut tx, work)
                    .await
                    .map_err(|_| database())?;
                library::wake_restored(&mut tx, work)
                    .await
                    .map_err(|_| database())?;
                start_if_due(ctx, &mut tx, work, Duration::ZERO).await?;
                if work == Work::Faces {
                    cluster::start_if_due(ctx, &mut tx, worker.model()).await?;
                }
            }
        }
        note_silence(&mut tx, is_silent).await?;
        job.complete_in(&mut tx)
            .await
            .map_err(|_| retry("lease-lost"))?;
        tx.commit().await.map_err(|_| database())
    }
}

/// Brings the household's row in line with the setting `on`, and says whether its photos may be
/// read. The row is made when the reading begins.
async fn follow(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    work: Work,
    on: bool,
) -> Result<bool, JobOutcome> {
    if work == Work::Faces && people_purge::goes_on(ctx, tx).await? {
        return Ok(false);
    }
    let was_on: Option<bool> =
        sqlx::query_scalar(work.sql("SELECT is_on FROM {households} WHERE household_id = $1"))
            .bind(tx.household())
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| database())?;
    match (on, was_on) {
        (true, Some(true)) => Ok(true),
        (true, None) => {
            let begin = "INSERT INTO {households} (household_id, is_on) VALUES ($1, true) \
                         ON CONFLICT DO NOTHING";
            run(tx, work.sql(begin)).await?;
            Ok(true)
        }
        (_, was_on) => match work {
            Work::Search => {
                forget_search(ctx, tx, was_on).await?;
                Ok(false)
            }
            Work::Faces => {
                switch_faces(tx, on).await?;
                Ok(on)
            }
        },
    }
}

/// Stops the search and lets `photos.ml-forget` delete what was read. Only that removes the
/// row. So a household that switches the search on again waits until the deletion has ended.
async fn forget_search(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    was_on: Option<bool>,
) -> Result<(), JobOutcome> {
    let statement = match was_on {
        // Rows can be there without one of the household: photos were uploaded, and the search
        // switched off, before this job ran for the first time.
        None => {
            "INSERT INTO m_photos.ml_household_state (household_id) \
             SELECT $1 WHERE EXISTS (SELECT FROM m_photos.ml_asset_state WHERE household_id = $1) \
                OR EXISTS (SELECT FROM m_photos.ml_asset_embeddings WHERE household_id = $1) \
             ON CONFLICT DO NOTHING"
        }
        Some(_) => {
            "UPDATE m_photos.ml_household_state SET is_on = false, updated_at = now() \
             WHERE household_id = $1 AND is_on"
        }
    };
    let changed = run(tx, Work::Search.sql(statement)).await?;
    if was_on.is_some() || changed > 0 {
        let request = EnqueueRequest::new(FORGET, "{}")
            .dedup_key("forget")
            .run_at(OffsetDateTime::now_utc() + SETTLE);
        enqueue(ctx, tx, request).await?;
    }
    Ok(())
}

/// Stops looking for faces, or goes on with it. What was found stays. A batch that still runs
/// loses its photos, so that nothing of it is stored even when faces are soon on again. The
/// library is gone through once more then, in case a photo has no row yet.
async fn switch_faces(tx: &mut HouseholdTx, on: bool) -> Result<(), JobOutcome> {
    let statement = if on {
        "UPDATE {households} SET is_on = true, library_after = NULL, library_read_at = NULL, \
           updated_at = now() WHERE household_id = $1 AND NOT purging"
    } else {
        "UPDATE {households} SET is_on = false, updated_at = now() \
         WHERE household_id = $1 AND is_on"
    };
    let changed = run(tx, Work::Faces.sql(statement)).await?;
    if !on && changed > 0 {
        let release = "UPDATE {photos} SET claimed_until = NULL, claim_token = NULL \
                       WHERE household_id = $1 AND claim_token IS NOT NULL";
        run(tx, Work::Faces.sql(release)).await?;
    }
    Ok(())
}

/// Runs `statement` for the household and returns how many rows it changed.
async fn run(
    tx: &mut HouseholdTx,
    statement: sqlx::AssertSqlSafe<String>,
) -> Result<u64, JobOutcome> {
    let changed = sqlx::query(statement)
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(|_| database())?;
    Ok(changed.rows_affected())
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

/// Queues the job that reads for `work`, to start after `rest`, when a photo can be read now.
/// One that already waits is enough.
async fn start_if_due(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    work: Work,
    rest: Duration,
) -> Result<(), JobOutcome> {
    let due: bool = sqlx::query_scalar(
        work.sql("SELECT EXISTS (SELECT FROM {photos} s WHERE s.household_id = $1 AND {due})"),
    )
    .bind(tx.household())
    .fetch_one(tx.conn())
    .await
    .map_err(|_| database())?;
    if !due {
        return Ok(());
    }
    let mut request = EnqueueRequest::new(work.job(), "{}").dedup_key("process");
    if !rest.is_zero() {
        request = request.run_at(OffsetDateTime::now_utc() + rest);
    }
    enqueue(ctx, tx, request).await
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
        let workers = Workers {
            search: Worker::for_search(config)?.map(Arc::new),
            faces: Worker::for_faces(config)?.map(Arc::new),
        };
        let _ = self.workers.set(workers);
        Ok(())
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(
            JobKind::new(KICK, Arc::new(Kick(self.clone())))
                .lease(Duration::from_secs(60))
                .max_attempts(1),
        );
        contributions.add(RecurringJob::new(KICK, KICK, "* * * * *").per_household());
        for work in Work::ALL {
            contributions.add(
                JobKind::new(
                    work.job(),
                    Arc::new(batch::Handler::new(self.clone(), work)),
                )
                .queue(QUEUE)
                .priority(-1)
                .lease(Duration::from_secs(300))
                .max_attempts(20),
            );
        }
        cluster::contribute(contributions, self);
        contributions.add(
            JobKind::new(
                people_purge::PURGE,
                Arc::new(people_purge::Handler(self.clone())),
            )
            .household_visible()
            .lease(Duration::from_secs(300))
            .max_attempts(20),
        );
        let read = people_mcp::tools().map_err(|error| ModuleError(error.to_string()))?;
        let correct =
            people_correct_mcp::tools().map_err(|error| ModuleError(error.to_string()))?;
        for tool in read.into_iter().chain(correct) {
            contributions.add(tool);
        }
        for route in people_api::routes(&self.store) {
            contributions.add(route);
        }
        contributions.add(
            JobKind::new(FORGET, Arc::new(forget::Handler(self.clone())))
                .priority(-1)
                .lease(Duration::from_secs(300))
                .max_attempts(20),
        );
        let search = self
            .workers
            .get()
            .and_then(|workers| workers.search.as_ref());
        if let Some(worker) = search {
            let embedder = query::Embedder::new(Arc::clone(worker))?;
            contributions.add::<Box<dyn QueryEmbedder>>(Box::new(embedder));
        }
        Ok(())
    }

    fn call_tool<'a>(
        &'a self,
        tool: &'a dyn ToolCallCtx,
        action: &'a str,
        args: serde_json::Value,
    ) -> BoxFuture<'a, Option<Result<serde_json::Value, Problem>>> {
        Box::pin(async move {
            let done = people_correct_mcp::call(&self.store, tool, action, args.clone()).await;
            match done {
                Some(done) => Some(done),
                None => people_mcp::call(&self.store, tool, action, args).await,
            }
        })
    }

    fn call_target<'a>(
        &'a self,
        tool: &'a dyn ToolCallCtx,
        action: &'a str,
        args: &'a serde_json::Value,
    ) -> BoxFuture<'a, Option<String>> {
        Box::pin(people_correct_mcp::target(&self.store, tool, action, args))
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
            for work in Work::ALL {
                // While it is off, a household that had it on still gets the row: it may be on
                // again before `photos.ml-kick` looks. A photo without a row is one the
                // library's reading adds.
                let statement = "INSERT INTO {photos} AS s \
                       (household_id, asset_id, asset_revision, from_library) \
                     SELECT $1, $2, $3, $4 \
                     WHERE $5 OR EXISTS (SELECT FROM {households} WHERE household_id = $1) \
                     ON CONFLICT (household_id, asset_id) DO UPDATE SET \
                       asset_revision = excluded.asset_revision, needed = true, \
                       failures = 0, last_error = NULL, from_library = excluded.from_library, \
                       next_attempt_at = now(), claimed_until = NULL, claim_token = NULL \
                     WHERE s.asset_revision <> excluded.asset_revision";
                sqlx::query(work.sql(statement))
                    .bind(tx.household())
                    .bind(asset.id)
                    .bind(asset.revision)
                    // New uploads are found before the many photos of a mounted folder.
                    .bind(asset.mounted)
                    .bind(work.is_wanted(wants))
                    .execute(tx.conn())
                    .await
                    .map_err(|error| Problem::internal(&error))?;
            }
            Ok(())
        })
    }

    /// The vector, the faces and the rows go with the photo by their foreign keys, its search
    /// document, which holds the vector too, by this. No later submission can bring that back.
    fn asset_deleted<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: Uuid,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let id = GlobalId::from_parts(crate::MODULE_ID, "asset", asset)
                .map_err(|error| Problem::internal(&error))?;
            self.store
                .ctx()?
                .search()
                .map_err(|error| Problem::internal(&error))?
                .remove(tx, &id, i64::MAX)
                .await
                .map_err(|error| Problem::internal(&error))
        })
    }

    fn people_in<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        asset: Uuid,
    ) -> BoxFuture<'a, Result<Vec<Uuid>, Problem>> {
        Box::pin(async move {
            let people = faces::people_in(tx, asset).await;
            people.map_err(|error| Problem::internal(&error))
        })
    }

    fn people_left<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move { people::delete_emptied(self.store.ctx()?, tx, people).await })
    }

    fn person_assets<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        person: Uuid,
        wants: Wants,
    ) -> BoxFuture<'a, Result<PersonPhotos, Problem>> {
        Box::pin(async move {
            if !wants.faces {
                return Err(Problem::core(CoreProblem::NotFound));
            }
            people::photos_of(&self.store, tx, principal, person).await
        })
    }

    fn status<'a>(
        &'a self,
        scope: &'a TxScope,
        manages: bool,
    ) -> BoxFuture<'a, Result<PhotosIntelligence, Problem>> {
        Box::pin(async move {
            let ctx = self.store.ctx()?;
            let wants = crate::settings::wants(ctx, scope).await?;
            let enabled = wants.embedding;
            let worker = self
                .workers
                .get()
                .and_then(|workers| workers.search.as_deref());
            let mut tx = ctx.begin(scope).await?;
            let (is_read, is_long_silent): (bool, bool) = sqlx::query_as(
                "SELECT coalesce(bool_and(is_on AND library_read_at IS NOT NULL), false), \
                   coalesce(bool_and(worker_silent_since <= now() - interval '10 minutes'), false) \
                 FROM m_photos.ml_household_state WHERE household_id = $1",
            )
            .bind(tx.household())
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
            let data = if manages {
                Some(people_purge::what_is_stored(&mut tx).await?)
            } else {
                None
            };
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
                faces: Some(PhotosFaces {
                    enabled: wants.faces,
                    data,
                }),
                worker: state.map(|state| PhotosWorker { state }),
            })
        })
    }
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
