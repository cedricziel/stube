//! `photos.ml-forget`: deletes what was read in a household's photos after it has switched the
//! search by content off. It needs no photo worker.

use stube_sdk::BoxFuture;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobCtx, JobHandler, JobOutcome};
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

use super::{Reading, database};
use crate::derive::cancellation_requested;
use crate::extract::{permanent, retry};

/// How many vectors, and how many rows about photos, one transaction deletes.
const VECTORS: i64 = 200;
const ROWS: i64 = 5000;

pub(super) struct Handler(pub(super) Reading);

impl JobHandler for Handler {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let reading = self.0.clone();
        Box::pin(async move {
            match forget(&reading, &job).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Deletes step by step. When it is cancelled, `photos.ml-kick` asks for the rest.
async fn forget(reading: &Reading, job: &JobCtx) -> Result<(), JobOutcome> {
    let ctx = reading.ctx()?;
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    while !cancellation_requested(job) {
        let mut tx = ctx.begin(&scope).await.map_err(|_| database())?;
        if is_on(&mut tx).await.map_err(|_| database())? {
            return Ok(());
        }
        let photos = delete_vectors(&mut tx).await.map_err(|_| database())?;
        crate::search::refresh(ctx, &mut tx, &photos)
            .await
            .map_err(|_| retry(crate::search::INDEX_FAILED))?;
        let done = photos.is_empty() && delete_rows(&mut tx).await.map_err(|_| database())?;
        tx.commit().await.map_err(|_| database())?;
        if done {
            return Ok(());
        }
    }
    Ok(())
}

/// Whether the reading has begun again since. Two of these jobs wait for each other here.
async fn is_on(tx: &mut HouseholdTx) -> Result<bool, sqlx::Error> {
    let on: Option<bool> = sqlx::query_scalar(
        "SELECT semantic_on FROM m_photos.ml_household_state WHERE household_id = $1 FOR UPDATE",
    )
    .bind(tx.household())
    .fetch_optional(tx.conn())
    .await?;
    Ok(on == Some(true))
}

/// Returns the photos of the deleted vectors.
async fn delete_vectors(tx: &mut HouseholdTx) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut photos: Vec<Uuid> = sqlx::query_scalar(
        "DELETE FROM m_photos.ml_asset_embeddings \
         WHERE household_id = $1 AND (asset_id, model_key) IN ( \
           SELECT asset_id, model_key FROM m_photos.ml_asset_embeddings \
           WHERE household_id = $1 ORDER BY asset_id, model_key LIMIT $2) \
         RETURNING asset_id",
    )
    .bind(tx.household())
    .bind(VECTORS)
    .fetch_all(tx.conn())
    .await?;
    photos.sort_unstable();
    photos.dedup();
    Ok(photos)
}

/// Deletes the rows about photos, and with the last of them the one about the household:
/// without it the search can be switched on again. Returns whether nothing is left.
async fn delete_rows(tx: &mut HouseholdTx) -> Result<bool, sqlx::Error> {
    let deleted = sqlx::query(
        "DELETE FROM m_photos.ml_asset_state \
         WHERE household_id = $1 AND asset_id IN ( \
           SELECT asset_id FROM m_photos.ml_asset_state \
           WHERE household_id = $1 ORDER BY asset_id LIMIT $2)",
    )
    .bind(tx.household())
    .bind(ROWS)
    .execute(tx.conn())
    .await?;
    if deleted.rows_affected() > 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM m_photos.ml_household_state WHERE household_id = $1")
        .bind(tx.household())
        .execute(tx.conn())
        .await?;
    Ok(true)
}
