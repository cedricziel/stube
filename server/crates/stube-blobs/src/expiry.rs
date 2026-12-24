//! The `core.blobs.expire-uploads` job (design decisions 7 and 11): gives back what
//! uploads nobody finished still hold.
//!
//! It is an instance job, so one run lists the uploads of every household and then
//! handles each in a transaction of its own household. An upload whose lock a request
//! holds is in use and left alone; the next run looks at it again.

use std::sync::Arc;
use std::time::Duration;

use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::scope::TxScope;
use stube_sdk::{AccountId, BlobError, BoxFuture, Contributions, HouseholdId};
use uuid::Uuid;

use crate::api::BlobsApiHandle;
use crate::append::Held;
use crate::staging::staging_path;
use crate::store::{BlobStore, problem};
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
            match store.expire_uploads().await {
                Ok(expired) => {
                    if expired > 0 {
                        tracing::info!(expired, "expired idle uploads");
                    }
                    JobOutcome::Done
                }
                Err(error) => {
                    tracing::warn!(%error, "expiring uploads failed");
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

impl BlobStore {
    /// Expires every `open` upload idle for `blobs.upload_expiry`, in all households:
    /// deletes its staging file and releases its reservation. Returns how many expired.
    ///
    /// # Errors
    ///
    /// The last error met. One upload that fails does not keep the others from expiring.
    pub async fn expire_uploads(&self) -> Result<u64, BlobError> {
        let idle = self.idle_uploads().await?;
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

    /// The `open` uploads past their expiry, of every household.
    async fn idle_uploads(&self) -> Result<Vec<(HouseholdId, Uuid)>, BlobError> {
        let mut tx = self.instance_tx().await?;
        let idle = sqlx::query_as(
            "SELECT household_id, id FROM core.uploads \
             WHERE state = 'open' AND last_activity_at <= now() - $1 \
             ORDER BY last_activity_at",
        )
        .bind(self.upload_expiry())
        .fetch_all(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit()
            .await
            .map_err(|error| BlobError::Backend(error.to_string()))?;
        Ok(idle)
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
        let path = staging_path(self.backend().staging_dir(), household, id);
        match tokio::fs::remove_file(&path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(BlobError::Backend(format!("staging file: {error}")));
            }
            _ => {}
        }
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
    use std::path::PathBuf;

    use axum::Extension;
    use axum::body::Body;
    use axum::extract::{FromRequestParts, Path};
    use axum::response::Response;
    use bytes::Bytes;
    use http::{HeaderMap, HeaderValue, Request, StatusCode};
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::http::HouseholdPrincipal;
    use stube_sdk::principal::{Jti, PrincipalKind, Scopes};
    use stube_sdk::{HouseholdTx, Principal, Problem};
    use tokio::sync::{mpsc, oneshot};

    use super::*;
    use crate::backend::Backend;
    use crate::config::BlobsConfig;
    use crate::store::StoreSettings;
    use crate::upload::Creation;

    struct Fixture {
        db: TestDb,
        store: BlobStore,
        handle: BlobsApiHandle,
        household: HouseholdId,
        account: AccountId,
        _staging: tempfile::TempDir,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = TestDb::new().await.unwrap();
            migrate(db.db(), &[stube_db::core_migrations(), crate::migrations()])
                .await
                .unwrap();
            let staging = tempfile::tempdir().unwrap();
            let store = BlobStore::new(
                db.db().clone(),
                Backend::in_memory(staging.path().to_owned()),
                StoreSettings::from(&BlobsConfig::default()),
            );
            let handle = BlobsApiHandle::default();
            handle.set(store.clone());
            let household = Self::household(&db, "Home").await;
            Self {
                db,
                store,
                handle,
                household,
                account: AccountId::new(),
                _staging: staging,
            }
        }

        async fn household(db: &TestDb, name: &str) -> HouseholdId {
            Households::new(db.db().clone())
                .create(name)
                .await
                .unwrap()
                .id
        }

        async fn tx(&self, household: HouseholdId) -> HouseholdTx {
            let scope = TxScope::for_job(household, "core.blobs.test");
            self.store.begin(&scope).await.unwrap()
        }

        /// An open upload of `length` bytes in `household`, with `staged` on disk.
        async fn open(&self, household: HouseholdId, length: u64, staged: &[u8]) -> Uuid {
            let creation = Creation {
                complete: false,
                length: Some(length),
                media_type: None,
                idempotency: None,
            };
            let scope = TxScope::for_job(household, "core.blobs.test");
            let inserted = self
                .store
                .insert_upload(&scope, self.account, "client", &creation, length, &[0])
                .await
                .unwrap();
            let crate::upload::Inserted::Fresh(upload) = inserted else {
                panic!("the upload already existed");
            };
            let path = self.staged(household, upload.id);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, staged).unwrap();
            upload.id
        }

        fn staged(&self, household: HouseholdId, id: Uuid) -> PathBuf {
            staging_path(self.store.backend().staging_dir(), household, id)
        }

        /// Makes the household's upload `id` look untouched for 25 hours.
        async fn age(&self, id: Uuid) {
            let mut tx = self.tx(self.household).await;
            sqlx::query(
                "UPDATE core.uploads SET last_activity_at = now() - interval '25 hours' \
                 WHERE id = $1",
            )
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn state(&self, household: HouseholdId, id: Uuid) -> String {
            let mut tx = self.tx(household).await;
            sqlx::query_scalar("SELECT state FROM core.uploads WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        /// What `household` and the account in it have reserved.
        async fn reserved(&self, household: HouseholdId) -> Vec<i64> {
            let mut tx = self.tx(household).await;
            sqlx::query_scalar(
                "SELECT reserved_bytes FROM core.storage_usage ORDER BY account_id NULLS FIRST",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap()
        }

        async fn principal(&self) -> HouseholdPrincipal {
            let scopes: Scopes = ["core:read", "core:write"].into_iter().collect();
            let principal = Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
                .with_account_id(self.account)
                .with_household_id(self.household);
            let (mut parts, ()) = Request::new(()).into_parts();
            parts.extensions.insert(principal);
            HouseholdPrincipal::from_request_parts(&mut parts, &())
                .await
                .unwrap()
        }

        async fn head(&self, id: Uuid) -> StatusCode {
            crate::upload::head(
                Extension(self.handle.clone()),
                self.principal().await,
                Path(id.to_string()),
            )
            .await
            .map_or_else(|problem| problem.status(), |response| response.status())
        }
    }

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
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("content-type", crate::append::PARTIAL_UPLOAD),
            ("upload-offset", "0"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        let append = tokio::spawn(crate::append::append(
            Extension(fx.handle.clone()),
            fx.principal().await,
            Path(id.to_string()),
            headers,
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
