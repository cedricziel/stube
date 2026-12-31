//! `photos.ml-process` and `photos.faces-detect`: each reads the photos that wait for it, up to four at a time, new ones before the
//! library. A batch takes two short transactions, one that claims the photos and one that
//! stores the answer; none is open while the worker computes. No batch starts while previews
//! are being made, and after one of the library the job rests as long as the batch took.

use std::collections::BTreeMap;
use std::time::Duration;

use bytes::Bytes;
use stube_ml_proto::catalog::CatalogEntry;
use stube_ml_proto::client::{ImagePart, MlError};
use stube_ml_proto::wire::{ImageError, WorkerProblem};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobCtx, JobHandler, JobOutcome};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, ModuleCtx};
use tokio::time::Instant;
use uuid::Uuid;

use super::work::Work;
use super::{Reading, database, faces, people, retry_after, start_if_due};
use crate::derive::cancellation_requested;
use crate::extract::{permanent, retry};
use crate::ml::{Found, Worker, WorkerState};

/// The most photos in one call of the worker. A search text waits until the call is done, so
/// this is small. Measured with the real model on a slowed-down processor while photos were read
/// without a break: beside calls of 16 photos the slowest text took 1.6 s, beside 4 it took
/// 0.75 s, and 17% fewer photos were read.
const PHOTOS: i64 = 4;

/// The most bytes of their previews.
const BYTES: i64 = 64 * 1024 * 1024;

/// Whether the household wants its photos read and no preview is being made. One is when a
/// photo or video waits for it and either changed in the last 10 minutes or some preview was
/// finished in the last 2. So a long backup goes first, and a photo that never gets a preview
/// does not stop the reading for ever. Photos in mounted folders do not count: thousands of them
/// can wait for days, and new uploads would not be found in all that time.
///
/// The lock lets a switch-off wait for the claim, so that it can take the photos back.
const FREE: &str = "SELECT h.is_on AND NOT EXISTS ( \
    SELECT FROM m_photos.assets a \
    WHERE a.household_id = h.household_id AND a.state = 'pending' AND a.trashed_at IS NULL \
      AND a.origin = 'managed' \
      AND (a.updated_at > now() - interval '10 minutes' OR EXISTS ( \
        SELECT FROM m_photos.derivatives d \
        JOIN m_photos.assets made ON made.household_id = d.household_id AND made.id = d.asset_id \
        WHERE d.household_id = h.household_id AND made.origin = 'managed' \
          AND d.created_at > now() - interval '2 minutes'))) \
    FROM {households} h WHERE h.household_id = $1 FOR SHARE OF h";

/// How long to wait for a worker that lacks the model.
const MODEL_WAIT: Duration = Duration::from_secs(600);

/// How long a job waits for a worker that broke to work again, and how often it looks.
const PATIENCE: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_secs(1);

/// After this many failures a photo is not read again until its picture changes.
const MAX_FAILURES: i16 = 5;

/// How the row of a photo changes that was read.
const DONE: &str = "UPDATE {photos} SET needed = false, failures = 0, last_error = NULL \
                    WHERE household_id = $1 AND asset_id = $2 AND claim_token = $3";
/// How the row of a photo changes that has no preview now.
const NO_PREVIEW: &str = "UPDATE {photos} \
                          SET last_error = 'preview-missing', next_attempt_at = 'infinity' \
                          WHERE household_id = $1 AND asset_id = $2 AND claim_token = $3";

pub(super) struct Handler {
    reading: Reading,
    work: Work,
    pub(super) budget: Duration,
    pub(super) patience: Duration,
}

impl Handler {
    pub(super) const fn new(reading: Reading, work: Work) -> Self {
        Self {
            reading,
            work,
            budget: work.budget(),
            patience: PATIENCE,
        }
    }
}

impl JobHandler for Handler {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let (reading, work) = (self.reading.clone(), self.work);
        let (budget, patience) = (self.budget, self.patience);
        Box::pin(async move {
            match read(&reading, work, &job, budget, patience).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Reads batch after batch until no photo waits, previews are being made, `budget` has passed or
/// the job is cancelled.
async fn read(
    reading: &Reading,
    work: Work,
    job: &JobCtx,
    budget: Duration,
    patience: Duration,
) -> Result<(), JobOutcome> {
    let Some(worker) = reading.worker(work)? else {
        return Ok(());
    };
    let ctx = reading.ctx()?;
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    match worker.state().await {
        WorkerState::Ready => {}
        WorkerState::Degraded => return Err(retry_after(Some(MODEL_WAIT), "ml-model-mismatch")),
        WorkerState::Unreachable => return Err(retry("ml-unavailable")),
    }
    let started = Instant::now();
    loop {
        let batch_started = Instant::now();
        let Some(batch) = Batch::claim(ctx, &scope, work).await? else {
            return Ok(());
        };
        let (outcomes, stopped) = batch.read(reading, worker, job, &scope, patience).await;
        match batch.write(ctx, &scope, worker.model(), outcomes).await {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            Err(outcome) => {
                batch.release(ctx, &scope).await?;
                return Err(outcome);
            }
        }
        if let Some(outcome) = stopped {
            return Err(outcome);
        }
        let rest = if batch.of_library {
            batch_started.elapsed()
        } else {
            Duration::ZERO
        };
        if started.elapsed() + rest >= budget || cancellation_requested(job) {
            return go_on_later(ctx, work, job, &scope, rest).await;
        }
        tokio::select! {
            () = job.cancelled() => return go_on_later(ctx, work, job, &scope, rest).await,
            () = tokio::time::sleep(rest) => {}
        }
    }
}

/// Ends this job and queues the next one, after `rest`, when photos still wait.
async fn go_on_later(
    ctx: &ModuleCtx,
    work: Work,
    job: &JobCtx,
    scope: &TxScope,
    rest: Duration,
) -> Result<(), JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
    start_if_due(ctx, &mut tx, work, rest).await?;
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| database())
}

/// What became of one photo of a batch.
enum Outcome {
    Read(Found),
    /// It is not ready or in the trash. It waits until it is ready and out of it.
    NoPreview,
    Failed(&'static str),
}

/// What storing a batch leads to.
#[derive(Default)]
struct Stored {
    /// Photos with a new vector. Their search documents need it.
    vectors: Vec<Uuid>,
    /// People who lost a face.
    left: Vec<Uuid>,
}

/// Photos that only this job reads, for five minutes.
struct Batch {
    work: Work,
    token: Uuid,
    /// Each photo with the revision that was claimed.
    photos: BTreeMap<Uuid, i64>,
    /// Whether one of them was there before the photo worker.
    of_library: bool,
}

impl Batch {
    /// Claims the next photos: at most [`PHOTOS`], and only as many as fit in [`BYTES`]. There
    /// are none unless the household still wants it and is [`FREE`] for it.
    async fn claim(
        ctx: &ModuleCtx,
        scope: &TxScope,
        work: Work,
    ) -> Result<Option<Self>, JobOutcome> {
        if !is_wanted(ctx, scope, work).await? {
            return Ok(None);
        }
        let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
        let free: Option<bool> = sqlx::query_scalar(work.sql(FREE))
            .bind(tx.household())
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| database())?;
        if free != Some(true) {
            return Ok(None);
        }
        let waiting: Vec<(Uuid, i64, i64, bool)> = sqlx::query_as(work.sql(
            "SELECT s.asset_id, a.revision, coalesce(d.bytes, 0), s.from_library \
             FROM {photos} s \
             JOIN m_photos.assets a ON a.household_id = s.household_id AND a.id = s.asset_id \
             LEFT JOIN m_photos.derivatives d ON d.household_id = s.household_id \
               AND d.asset_id = s.asset_id AND d.variant = 'preview' AND d.format = 'jpeg' \
             WHERE s.household_id = $1 AND {due} \
             ORDER BY s.from_library, s.next_attempt_at, s.asset_id LIMIT $2 \
             FOR UPDATE OF s SKIP LOCKED",
        ))
        .bind(tx.household())
        .bind(PHOTOS)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| database())?;
        let mut bytes = 0;
        let mut photos = BTreeMap::new();
        let mut of_library = false;
        for (asset, revision, preview, from_library) in waiting {
            bytes += preview;
            if bytes > BYTES && !photos.is_empty() {
                break;
            }
            photos.insert(asset, revision);
            of_library |= from_library;
        }
        if photos.is_empty() {
            return Ok(None);
        }
        let batch = Self {
            work,
            token: Uuid::now_v7(),
            photos,
            of_library,
        };
        sqlx::query(work.sql(
            "UPDATE {photos} \
             SET claimed_until = now() + interval '5 minutes', claim_token = $3 \
             WHERE household_id = $1 AND asset_id = ANY($2)",
        ))
        .bind(tx.household())
        .bind(batch.assets())
        .bind(batch.token)
        .execute(tx.conn())
        .await
        .map_err(|_| database())?;
        tx.commit().await.map_err(|_| database())?;
        Ok(Some(batch))
    }

    fn assets(&self) -> Vec<Uuid> {
        self.photos.keys().copied().collect()
    }

    /// Asks the worker about every photo that has a preview. When it cannot go on, it returns
    /// what was read until then and how the job ends.
    async fn read(
        &self,
        reading: &Reading,
        worker: &Worker,
        job: &JobCtx,
        scope: &TxScope,
        patience: Duration,
    ) -> (BTreeMap<Uuid, Outcome>, Option<JobOutcome>) {
        let mut outcomes = BTreeMap::new();
        let mut asked = Vec::new();
        for asset in self.assets() {
            match reading.store.preview(scope, asset).await {
                Ok(preview) => asked.push((asset, preview)),
                Err(problem) if problem.status() == http::StatusCode::NOT_FOUND => {
                    outcomes.insert(asset, Outcome::NoPreview);
                }
                Err(_) => {
                    outcomes.insert(asset, Outcome::Failed("preview-unreadable"));
                }
            }
        }
        if asked.is_empty() {
            return (outcomes, None);
        }
        let stopped = match ask(worker, job, &asked).await {
            Ok(read) => {
                outcomes.extend(read);
                None
            }
            Err(Fault::Worker(outcome)) => Some(outcome),
            Err(Fault::Unclear) => {
                let switch = Switch {
                    reading,
                    scope,
                    work: self.work,
                };
                one_by_one(worker, job, &asked, patience, &switch, &mut outcomes).await
            }
        };
        (outcomes, stopped)
    }

    /// Stores `outcomes`. A photo that changed or was deleted meanwhile is left out; if it is
    /// still there, it is read again. Returns `false`, with nothing stored, when the household
    /// has switched this work off.
    async fn write(
        &self,
        ctx: &ModuleCtx,
        scope: &TxScope,
        model: &CatalogEntry,
        outcomes: BTreeMap<Uuid, Outcome>,
    ) -> Result<bool, JobOutcome> {
        // The setting too: the row follows it only within a minute.
        let is_wanted = is_wanted(ctx, scope, self.work).await?;
        let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
        let on: Option<bool> = sqlx::query_scalar(
            self.work
                .sql("SELECT is_on FROM {households} WHERE household_id = $1 FOR SHARE"),
        )
        .bind(tx.household())
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| database())?;
        let on = is_wanted && on == Some(true);
        if on {
            let stored = self.store(&mut tx, model, outcomes).await;
            let read = stored.map_err(|error| {
                tracing::warn!(%error, "what the photo worker read could not be stored");
                database()
            })?;
            people::delete_emptied(ctx, &mut tx, &read.left)
                .await
                .map_err(|_| database())?;
            crate::search::refresh(ctx, &mut tx, &read.vectors)
                .await
                .map_err(|_| retry(crate::search::INDEX_FAILED))?;
        }
        self.release_in(&mut tx).await.map_err(|_| database())?;
        tx.commit().await.map_err(|_| database())?;
        Ok(on)
    }

    async fn store(
        &self,
        tx: &mut HouseholdTx,
        model: &CatalogEntry,
        mut outcomes: BTreeMap<Uuid, Outcome>,
    ) -> Result<Stored, sqlx::Error> {
        // The photo before its row, as `photos.derive` and a deletion lock them. The lock keeps
        // a photo until this is stored. One that somebody else holds is changing: waiting for
        // it while holding others could end in a deadlock. In order, because their faces are
        // locked in this order too.
        let held: Vec<(Uuid, i64, bool)> = sqlx::query_as(
            "SELECT id, revision, state = 'ready' AND trashed_at IS NULL FROM m_photos.assets \
             WHERE household_id = $1 AND id = ANY($2) ORDER BY id FOR SHARE SKIP LOCKED",
        )
        .bind(tx.household())
        .bind(self.assets())
        .fetch_all(tx.conn())
        .await?;
        let mut stored = Stored::default();
        for (asset, revision, has_preview) in held {
            if self.photos.get(&asset) != Some(&revision) {
                continue;
            }
            let Some(outcome) = outcomes.remove(&asset) else {
                continue;
            };
            match outcome {
                Outcome::Read(Found::Vector(vector)) => {
                    if self
                        .store_vector(tx, model, asset, revision, &vector)
                        .await?
                    {
                        stored.vectors.push(asset);
                    }
                }
                Outcome::Read(Found::Faces(found)) => {
                    let done = self.settle(tx, asset, DONE).await?;
                    if done {
                        let left = faces::store(tx, model, asset, revision, &found).await?;
                        stored.left.extend(left);
                    }
                }
                Outcome::NoPreview if !has_preview => {
                    self.settle(tx, asset, NO_PREVIEW).await?;
                }
                // It should have one, so storage has lost it.
                Outcome::NoPreview => self.fail(tx, asset, "preview-unreadable").await?,
                Outcome::Failed(code) => self.fail(tx, asset, code).await?,
            }
        }
        Ok(stored)
    }

    /// Counts a failure of `asset`: it is read again after 1, 4, 16 and 64 minutes, then never.
    async fn fail(
        &self,
        tx: &mut HouseholdTx,
        asset: Uuid,
        code: &'static str,
    ) -> Result<(), sqlx::Error> {
        sqlx::query(self.work.sql(
            "UPDATE {photos} SET last_error = $4, \
               failures = failures + 1, needed = failures + 1 < $5, \
               next_attempt_at = now() + interval '1 minute' * power(4, failures) \
             WHERE household_id = $1 AND asset_id = $2 AND claim_token = $3",
        ))
        .bind(tx.household())
        .bind(asset)
        .bind(self.token)
        .bind(code)
        .bind(MAX_FAILURES)
        .execute(tx.conn())
        .await?;
        Ok(())
    }

    /// `false` when this batch no longer holds the photo.
    async fn store_vector(
        &self,
        tx: &mut HouseholdTx,
        model: &CatalogEntry,
        asset: Uuid,
        revision: i64,
        vector: &[f32],
    ) -> Result<bool, sqlx::Error> {
        if !self.settle(tx, asset, DONE).await? {
            return Ok(false);
        }
        sqlx::query(
            "DELETE FROM m_photos.ml_asset_embeddings WHERE household_id = $1 AND asset_id = $2",
        )
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await?;
        sqlx::query(
            "INSERT INTO m_photos.ml_asset_embeddings \
               (household_id, asset_id, model_key, asset_revision, embedding) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(tx.household())
        .bind(asset)
        .bind(model.key.to_string())
        .bind(revision)
        .bind(vector)
        .execute(tx.conn())
        .await?;
        Ok(true)
    }

    /// Runs `statement` on the row of `asset`; `false` when this batch no longer holds it.
    async fn settle(
        &self,
        tx: &mut HouseholdTx,
        asset: Uuid,
        statement: &'static str,
    ) -> Result<bool, sqlx::Error> {
        let row = sqlx::query(self.work.sql(statement))
            .bind(tx.household())
            .bind(asset)
            .bind(self.token)
            .execute(tx.conn())
            .await?;
        Ok(row.rows_affected() == 1)
    }

    /// Gives the photos back unread.
    async fn release(&self, ctx: &ModuleCtx, scope: &TxScope) -> Result<(), JobOutcome> {
        let mut tx = ctx.begin(scope).await.map_err(|_| database())?;
        self.release_in(&mut tx).await.map_err(|_| database())?;
        tx.commit().await.map_err(|_| database())
    }

    async fn release_in(&self, tx: &mut HouseholdTx) -> Result<(), sqlx::Error> {
        sqlx::query(self.work.sql(
            "UPDATE {photos} SET claimed_until = NULL, claim_token = NULL \
             WHERE household_id = $1 AND asset_id = ANY($2) AND claim_token = $3",
        ))
        .bind(tx.household())
        .bind(self.assets())
        .bind(self.token)
        .execute(tx.conn())
        .await?;
        Ok(())
    }
}

/// Whether the setting of the household is still on.
pub(super) async fn is_wanted(
    ctx: &ModuleCtx,
    scope: &TxScope,
    work: Work,
) -> Result<bool, JobOutcome> {
    let wants = crate::settings::wants(ctx, scope).await;
    Ok(work.is_wanted(wants.map_err(|_| retry("settings"))?))
}

/// Why the worker did not read what it was asked.
enum Fault {
    /// It cannot read any photo now; so the job ends.
    Worker(JobOutcome),
    /// It broke. It, or one of the photos, is to blame.
    Unclear,
}

/// Asks the worker about `photos` in one call.
async fn ask(
    worker: &Worker,
    job: &JobCtx,
    photos: &[(Uuid, Bytes)],
) -> Result<Vec<(Uuid, Outcome)>, Fault> {
    let images = photos
        .iter()
        .map(|(_, preview)| ImagePart::new("preview.jpg", "image/jpeg", preview.to_vec()));
    let answer = tokio::select! {
        biased;
        () = job.cancelled() => return Err(Fault::Worker(retry("cancelled"))),
        answer = worker.read(images.collect()) => answer,
    };
    let Some(results) = answer.map_err(|error| fault(&error))? else {
        tracing::warn!(model = %worker.model().key, "the photo worker's answer does not fit the question");
        return Err(Fault::Worker(retry("ml-unavailable")));
    };
    let results = results.into_iter().map(|result| match result {
        Ok(found) => Outcome::Read(found),
        Err(error) => Outcome::Failed(match error {
            ImageError::Invalid => "image-invalid",
            ImageError::TooLarge => "image-too-large",
            ImageError::Unsupported => "image-unsupported",
        }),
    });
    Ok(photos
        .iter()
        .map(|(asset, _)| *asset)
        .zip(results)
        .collect())
}

/// The household's setting for one kind of work.
struct Switch<'a> {
    reading: &'a Reading,
    scope: &'a TxScope,
    work: Work,
}

impl Switch<'_> {
    async fn is_on(&self) -> Result<bool, JobOutcome> {
        is_wanted(self.reading.ctx()?, self.scope, self.work).await
    }
}

/// Finds the photo that broke the worker in a call for all of `photos`. One that breaks it
/// alone too counts a failure, but only when the worker reads other pictures again after it.
/// Returns how the job ends when the worker does not. No photo is sent again once the household
/// does not want it any more.
async fn one_by_one(
    worker: &Worker,
    job: &JobCtx,
    photos: &[(Uuid, Bytes)],
    patience: Duration,
    switch: &Switch<'_>,
    outcomes: &mut BTreeMap<Uuid, Outcome>,
) -> Option<JobOutcome> {
    if !works_again(worker, job, patience).await {
        return Some(retry("ml-unavailable"));
    }
    if let [(asset, _)] = photos {
        outcomes.insert(*asset, Outcome::Failed("worker-failed"));
        return None;
    }
    for photo in photos {
        match switch.is_on().await {
            Ok(true) => {}
            Ok(false) => return None,
            Err(outcome) => return Some(outcome),
        }
        match ask(worker, job, std::slice::from_ref(photo)).await {
            Ok(read) => outcomes.extend(read),
            Err(Fault::Worker(outcome)) => return Some(outcome),
            Err(Fault::Unclear) if works_again(worker, job, patience).await => {
                outcomes.insert(photo.0, Outcome::Failed("worker-failed"));
            }
            Err(Fault::Unclear) => return Some(retry("ml-unavailable")),
        }
    }
    None
}

/// Waits up to `patience` until the worker works.
async fn works_again(worker: &Worker, job: &JobCtx, patience: Duration) -> bool {
    let started = Instant::now();
    loop {
        if worker.works().await {
            return true;
        }
        if started.elapsed() >= patience {
            return false;
        }
        tokio::select! {
            () = job.cancelled() => return false,
            () = tokio::time::sleep(LOOK) => {}
        }
    }
}

fn fault(error: &MlError) -> Fault {
    if let MlError::Worker {
        problem,
        retry_after: wait,
        ..
    } = error
    {
        match problem {
            WorkerProblem::Overloaded => {
                return Fault::Worker(retry_after(*wait, "ml-overloaded"));
            }
            WorkerProblem::ModelUnavailable => {
                return Fault::Worker(retry_after(Some(MODEL_WAIT), "ml-model-unavailable"));
            }
            _ => {}
        }
    }
    tracing::warn!(%error, "the photo worker could not read a batch");
    Fault::Unclear
}
