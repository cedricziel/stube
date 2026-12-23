//! The `core.blobs.expire-uploads` job (design decisions 7 and 11): gives back what
//! uploads nobody finished still hold, and finishes the ones that have all their bytes.
//!
//! It is an instance job, so one run lists the uploads of every household and then
//! handles each in a transaction of its own household. An upload whose lock a request
//! holds is in use and left alone; the next run looks at it again.

use std::sync::Arc;
use std::time::Duration;

use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    AccountId, BlobError, BlobHash, BoxFuture, Contributions, CoreProblem, HouseholdId, Problem,
};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::append::Held;
use crate::staging::{StageError, Staged, staging_path};
use crate::store::{BlobStore, Completing, problem};
use crate::usage::{self, backend};

/// The job kind, and the name of its schedule.
pub const EXPIRE_UPLOADS_JOB: &str = "core.blobs.expire-uploads";

/// The job's queue, which only the server may run: the job needs the locks its requests
/// hold in memory and the staging directory they write to.
pub const QUEUE: &str = "core-uploads";

/// Adds the job and its schedule, every 15 minutes.
pub(crate) fn contribute(handle: &BlobsApiHandle, contributions: &mut Contributions) {
    contributions.add(
        JobKind::new(EXPIRE_UPLOADS_JOB, Arc::new(ExpireUploads(handle.clone())))
            .queue(QUEUE)
            .lease(Duration::from_secs(300)),
    );
    contributions.add(RecurringJob::new(
        EXPIRE_UPLOADS_JOB,
        EXPIRE_UPLOADS_JOB,
        "*/15 * * * *",
    ));
}

struct ExpireUploads(BlobsApiHandle);

impl JobHandler for ExpireUploads {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(store) = handle.get() else {
                return retry("not-ready");
            };
            // Each part runs even when the other fails.
            let recovered = store.recover_uploads().await;
            let expired = store.expire_uploads().await;
            match (recovered, expired) {
                (Ok(recovered), Ok(expired)) => {
                    if expired > 0 || recovered != Recovered::default() {
                        tracing::info!(
                            expired,
                            completed = recovered.completed,
                            failed = recovered.failed,
                            "cleaned up interrupted uploads"
                        );
                    }
                    JobOutcome::Done
                }
                (Err(error), _) | (_, Err(error)) => {
                    tracing::warn!(%error, "cleaning up interrupted uploads failed");
                    retry("blob-storage")
                }
            }
        })
    }
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

/// What [`BlobStore::recover_uploads`] did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Recovered {
    /// Uploads it completed from their staging file.
    pub completed: u64,
    /// Uploads that could not be completed any more.
    pub failed: u64,
}

/// A `committing` upload, as the recovery reads it.
#[derive(sqlx::FromRow)]
struct Interrupted {
    account_id: AccountId,
    length: Option<i64>,
    offset: i64,
    media_type: Option<String>,
    result_hash: Option<Vec<u8>>,
    expect_blake3: Option<Vec<u8>>,
    expect_sha256: Option<Vec<u8>>,
    idle: bool,
}

impl Interrupted {
    fn hash(&self) -> Option<BlobHash> {
        let bytes = <[u8; 32]>::try_from(self.result_hash.as_deref()?).ok()?;
        Some(BlobHash::from_bytes(bytes))
    }

    /// Whether `staged` is all of the upload. A single-request upload is `committing`
    /// while its body arrives, so a crash can leave a file that is cut short. The hash is
    /// recorded only once the content is whole; before that, a file is only whole when an
    /// append recorded its length as the offset.
    fn is_whole(&self, staged: &Staged) -> bool {
        self.hash().map_or_else(
            || self.offset > 0 && u64::try_from(self.offset) == Ok(staged.len),
            |hash| hash == staged.digests.blake3,
        ) && self
            .length
            .is_none_or(|length| u64::try_from(length) == Ok(staged.len))
    }

    /// Whether `staged` is what the client said it would send.
    fn is_expected(&self, staged: &Staged) -> bool {
        self.expect_blake3
            .as_deref()
            .is_none_or(|hash| hash == staged.digests.blake3.as_bytes())
            && self
                .expect_sha256
                .as_deref()
                .is_none_or(|sha256| sha256 == staged.digests.sha256)
    }
}

impl BlobStore {
    /// Finishes every `committing` upload that no request is working on, in all
    /// households: completes it from its staging file, or fails it when the file is gone
    /// or not whole.
    ///
    /// # Errors
    ///
    /// The last error met. The upload it concerns stays `committing` for the next run;
    /// the others are still finished.
    pub async fn recover_uploads(&self) -> Result<Recovered, BlobError> {
        let interrupted = self
            .uploads(
                "SELECT household_id, id FROM core.uploads \
                 WHERE state = 'committing' AND $1 IS NOT NULL",
            )
            .await?;
        let mut recovered = Recovered::default();
        let mut failed = None;
        for (household, id) in interrupted {
            match self.recover_upload(household, id).await {
                Ok(Some(true)) => recovered.completed += 1,
                Ok(Some(false)) => recovered.failed += 1,
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%household, upload = %id, %error, "could not recover an upload");
                    failed = Some(error);
                }
            }
        }
        failed.map_or(Ok(recovered), Err)
    }

    /// Finishes one upload; whether it completed, or `None` when it is in use or done.
    async fn recover_upload(
        &self,
        household: HouseholdId,
        id: Uuid,
    ) -> Result<Option<bool>, BlobError> {
        let Some(_held) = Held::try_take(household, id) else {
            return Ok(None);
        };
        let Some(upload) = self.interrupted(household, id).await? else {
            return Ok(None);
        };
        let path = staging_path(self.backend().staging_dir(), household, id);
        let staged = match crate::staging::staged_file(path).await {
            Ok(staged) if upload.is_whole(&staged) => staged,
            Err(StageError::Disk(error)) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(BlobError::Backend(format!("staging file: {error}")));
            }
            // The bytes are not all here; the client gets a 404 and starts over.
            _ => {
                let problem = Problem::core(CoreProblem::NotFound);
                return self.give_up(household, id, &upload, &problem).await;
            }
        };
        if !upload.is_expected(&staged) {
            let problem = crate::upload::digest_mismatch();
            return self.give_up(household, id, &upload, &problem).await;
        }
        let completed = self
            .complete(
                household,
                upload.account_id,
                &staged,
                upload.media_type.as_deref(),
                Completing::new(id),
            )
            .await;
        match completed {
            Ok(_) => Ok(Some(true)),
            // It had its time: what cannot be stored must not hold its space forever.
            Err(error) if upload.idle => {
                tracing::warn!(%household, upload = %id, %error, "gave up on an upload");
                // The attempt may have recorded the hash this row was read without.
                let upload = self.interrupted(household, id).await?.unwrap_or(upload);
                let problem = Problem::core(CoreProblem::NotFound);
                self.give_up(household, id, &upload, &problem).await
            }
            Err(error) => Err(error),
        }
    }

    async fn interrupted(
        &self,
        household: HouseholdId,
        id: Uuid,
    ) -> Result<Option<Interrupted>, BlobError> {
        let scope = TxScope::for_job(household, EXPIRE_UPLOADS_JOB);
        let mut tx = self.begin(&scope).await?;
        let upload = sqlx::query_as(
            "SELECT account_id, length, \"offset\", media_type, result_hash, expect_blake3, \
                    expect_sha256, last_activity_at <= now() - $3 AS idle \
             FROM core.uploads WHERE household_id = $1 AND id = $2 AND state = 'committing'",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(self.upload_expiry())
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit().await.map_err(problem)?;
        Ok(upload)
    }

    /// Fails an upload that cannot be completed: deletes its staging file, takes back the
    /// `pending` row its commit inserted, then releases its reservation. The upload stays
    /// `committing` until the last step, so a run that stops early is repeated.
    async fn give_up(
        &self,
        household: HouseholdId,
        id: Uuid,
        upload: &Interrupted,
        cause: &Problem,
    ) -> Result<Option<bool>, BlobError> {
        self.remove_staged(household, id).await?;
        if let Some(hash) = upload.hash() {
            self.try_abandon(household, &hash, Some(id)).await?;
        }
        let scope = TxScope::for_job(household, EXPIRE_UPLOADS_JOB);
        let failure = crate::upload::failure(cause, None);
        self.mark_failed(&scope, upload.account_id, id, &failure)
            .await?;
        Ok(Some(false))
    }

    /// Deletes an upload's staging file; one already gone is not an error.
    async fn remove_staged(&self, household: HouseholdId, id: Uuid) -> Result<(), BlobError> {
        let path = staging_path(self.backend().staging_dir(), household, id);
        match tokio::fs::remove_file(&path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(BlobError::Backend(format!("staging file: {error}")))
            }
            _ => Ok(()),
        }
    }

    /// Expires every `open` upload idle for `blobs.upload_expiry`, in all households:
    /// deletes its staging file and releases its reservation. Returns how many expired.
    ///
    /// # Errors
    ///
    /// The last error met. One upload that fails does not keep the others from expiring.
    pub async fn expire_uploads(&self) -> Result<u64, BlobError> {
        let idle = self
            .uploads(
                "SELECT household_id, id FROM core.uploads \
                 WHERE state = 'open' AND last_activity_at <= now() - $1 \
                 ORDER BY last_activity_at",
            )
            .await?;
        let mut expired = 0;
        let mut failed = None;
        for (household, id) in idle {
            match self.expire_upload(household, id).await {
                Ok(true) => expired += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(%household, upload = %id, %error, "could not expire an upload");
                    failed = Some(error);
                }
            }
        }
        failed.map_or(Ok(expired), Err)
    }

    /// The uploads `query` lists from every household, with the expiry as `$1`.
    async fn uploads(&self, query: &'static str) -> Result<Vec<(HouseholdId, Uuid)>, BlobError> {
        let mut tx = self.instance_tx().await?;
        let uploads = sqlx::query_as(query)
            .bind(self.upload_expiry())
            .fetch_all(tx.conn())
            .await
            .map_err(backend)?;
        tx.commit()
            .await
            .map_err(|error| BlobError::Backend(error.to_string()))?;
        Ok(uploads)
    }

    /// Expires one upload if it is still open, idle and not in use; whether it did.
    async fn expire_upload(&self, household: HouseholdId, id: Uuid) -> Result<bool, BlobError> {
        // An append holds this for as long as its body takes, which `last_activity_at`
        // does not show.
        let Some(_held) = Held::try_take(household, id) else {
            return Ok(false);
        };
        let scope = TxScope::for_job(household, EXPIRE_UPLOADS_JOB);
        let mut tx = self.begin(&scope).await?;
        // Re-checked under the row lock: an append or a cancel may have won since the
        // listing.
        let row: Option<(AccountId, i64)> = sqlx::query_as(
            "SELECT account_id, reserved FROM core.uploads \
             WHERE household_id = $1 AND id = $2 AND state = 'open' \
               AND last_activity_at <= now() - $3 FOR UPDATE",
        )
        .bind(household.uuid())
        .bind(id)
        .bind(self.upload_expiry())
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        let Some((account, reserved)) = row else {
            tx.rollback().await.map_err(problem)?;
            return Ok(false);
        };
        // Before the reservation goes: bytes that cannot be deleted stay accounted for.
        // If the commit then fails, the upload is still past its expiry and the next run
        // finishes it.
        self.remove_staged(household, id).await?;
        sqlx::query(
            "UPDATE core.uploads SET state = 'expired', reserved = 0, last_activity_at = now() \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(household.uuid())
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        usage::unreserve(
            tx.conn(),
            household,
            Some(account),
            u64::try_from(reserved).unwrap_or(0),
        )
        .await?;
        tx.commit().await.map_err(problem)?;
        Ok(true)
    }

    fn upload_expiry(&self) -> time::Duration {
        time::Duration::try_from(self.settings().upload_expiry).unwrap_or(time::Duration::MAX)
    }
}

#[cfg(test)]
mod tests {
    use axum::Extension;
    use axum::body::Body;
    use axum::extract::Path;
    use axum::response::Response;
    use bytes::Bytes;
    use http::StatusCode;
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::testing::{Fixture, append_headers};

    #[tokio::test]
    async fn idle_upload_expires_releases_reservation_and_head_is_404() {
        let fx = Fixture::new().await;
        let other = Fixture::household(&fx.db, "Other").await;
        let idle = fx.open(fx.household, 100, b"partial").await;
        let recent = fx.open(fx.household, 10, b"partial").await;
        let elsewhere = fx.open(other, 5, b"part").await;
        fx.age(idle).await;

        let expired = fx.store.expire_uploads().await.unwrap();

        assert_eq!(expired, 1);
        assert_eq!(fx.state(fx.household, idle).await, "expired");
        assert!(!fx.staged(fx.household, idle).exists());
        assert_eq!(fx.head(idle).await, StatusCode::NOT_FOUND);
        assert_eq!(fx.reserved(fx.household).await, [10, 10]);
        // Uploads still in progress keep everything.
        assert_eq!(fx.head(recent).await, StatusCode::NO_CONTENT);
        assert!(fx.staged(fx.household, recent).exists());
        assert_eq!(fx.state(other, elsewhere).await, "open");
        assert!(fx.staged(other, elsewhere).exists());
        assert_eq!(fx.reserved(other).await, [5, 5]);
    }

    #[tokio::test]
    async fn an_upload_with_an_append_in_flight_does_not_expire() {
        let fx = Fixture::new().await;
        let id = fx.open(fx.household, 6, b"").await;
        let (chunks, mut body) = mpsc::channel::<Bytes>(1);
        let (reading, read) = oneshot::channel();
        // The first poll of the body shows that the append holds the upload.
        let mut reading = Some(reading);
        let body = Body::from_stream(futures_util::stream::poll_fn(move |cx| {
            if let Some(reading) = reading.take() {
                let _ = reading.send(());
            }
            body.poll_recv(cx)
                .map(|chunk| chunk.map(Ok::<_, std::io::Error>))
        }));
        let append = tokio::spawn(crate::append::append(
            Extension(fx.handle.clone()),
            fx.principal().await,
            Path(id.to_string()),
            append_headers(0, false),
            body,
        ));
        read.await.unwrap();
        // A body that takes longer than the expiry to arrive.
        fx.age(id).await;

        let expired = fx.store.expire_uploads().await.unwrap();

        assert_eq!(expired, 0);
        chunks.send(Bytes::from_static(b"photo!")).await.unwrap();
        drop(chunks);
        let response: Result<Response, Problem> = append.await.unwrap();
        assert_eq!(response.unwrap().status(), StatusCode::NO_CONTENT);
        assert_eq!(
            std::fs::read(fx.staged(fx.household, id)).unwrap(),
            b"photo!"
        );
        assert_eq!(fx.reserved(fx.household).await, [6, 6]);
        // Once the append is done the upload counts as active again.
        assert_eq!(fx.store.expire_uploads().await.unwrap(), 0);
        assert_eq!(fx.head(id).await, StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn an_upload_cancelled_meanwhile_releases_its_reservation_once() {
        let fx = Fixture::new().await;
        let id = fx.open(fx.household, 100, b"partial").await;
        fx.open(fx.household, 10, b"").await;
        fx.age(id).await;
        // A cancel that holds the row and has not committed yet.
        let mut cancel = fx.tx(fx.household).await;
        sqlx::query("UPDATE core.uploads SET state = 'cancelled', reserved = 0 WHERE id = $1")
            .bind(id)
            .execute(cancel.conn())
            .await
            .unwrap();
        usage::unreserve(cancel.conn(), fx.household, Some(fx.account), 100)
            .await
            .unwrap();
        let store = fx.store.clone();
        let job = tokio::spawn(async move { store.expire_uploads().await });
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let mut tx = fx.store.instance_tx().await.unwrap();
                let waiting: i64 =
                    sqlx::query_scalar("SELECT count(*) FROM pg_locks WHERE NOT granted")
                        .fetch_one(tx.conn())
                        .await
                        .unwrap();
                tx.rollback().await.unwrap();
                if waiting > 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the job never reached the upload's row");

        cancel.commit().await.unwrap();

        assert_eq!(job.await.unwrap().unwrap(), 0);
        assert_eq!(fx.state(fx.household, id).await, "cancelled");
        assert_eq!(fx.reserved(fx.household).await, [10, 10]);
    }

    #[tokio::test]
    async fn an_upload_whose_file_cannot_be_deleted_keeps_its_reservation() {
        let fx = Fixture::new().await;
        let stuck = fx.open(fx.household, 100, b"").await;
        let idle = fx.open(fx.household, 10, b"").await;
        fx.age(stuck).await;
        fx.age(idle).await;
        // A directory in the file's place: removing it as a file fails.
        let path = fx.staged(fx.household, stuck);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();

        let result = fx.store.expire_uploads().await;

        assert!(matches!(result, Err(BlobError::Backend(_))), "{result:?}");
        assert_eq!(fx.state(fx.household, stuck).await, "open");
        assert_eq!(fx.state(fx.household, idle).await, "expired");
        assert_eq!(fx.reserved(fx.household).await, [100, 100]);

        std::fs::remove_dir(&path).unwrap();
        assert_eq!(fx.store.expire_uploads().await.unwrap(), 1);
        assert_eq!(fx.reserved(fx.household).await, [0, 0]);
    }
}
