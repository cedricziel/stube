//! The `core.blobs.gc` job (design decision 6): frees what nothing has referred to for
//! `blobs.gc_grace`.
//!
//! Unless `blobs.gc_delete` is set it only counts, logs and exposes what it would free.
//! A blob goes only if, under its advisory lock and row lock, it is still past the grace
//! with no reference, no unexpired claim and no upload committing it. Anything else, a busy
//! lock included, keeps it. The rows and the quota go in one transaction and the object
//! after it, with the advisory lock still held: a crash in between leaves an object without
//! a row, never a row without an object.

use std::sync::Arc;
use std::sync::atomic::AtomicI64;
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use object_store::ObjectStoreExt as _;
use prometheus_client::metrics::gauge::Gauge;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::scope::TxScope;
use stube_sdk::{BlobError, BlobHash, BoxFuture, Contributions, HouseholdId, SharedMetrics};

use crate::api::BlobsApiHandle;
use crate::expiry::QUEUE;
use crate::layout::object_key;
use crate::store::{BlobStore, lock_key, problem};
use crate::usage::backend;

/// The job kind, and the name of its schedule.
pub const GC_JOB: &str = "core.blobs.gc";

/// The most blobs one run removes; the rest follow in the next one.
const PER_RUN: i64 = 500;

/// How long one run works before it leaves the rest, well inside the job's lease.
const BUDGET: Duration = Duration::from_secs(120);

/// Whether nothing has kept a blob for longer than the grace, which is `$1`.
macro_rules! collectable {
    () => {
        "b.state <> 'pending' AND b.unreferenced_since < now() - $1 \
         AND NOT EXISTS (SELECT 1 FROM core.blob_refs r \
                          WHERE r.household_id = b.household_id AND r.hash = b.hash) \
         AND NOT EXISTS (SELECT 1 FROM core.blob_claims c \
                          WHERE c.household_id = b.household_id AND c.hash = b.hash \
                            AND c.expires_at > now()) \
         AND NOT EXISTS (SELECT 1 FROM core.uploads u \
                          WHERE u.household_id = b.household_id AND u.result_hash = b.hash \
                            AND u.state = 'committing')"
    };
}

/// Adds the job and its hourly schedule.
pub(crate) fn contribute(handle: &BlobsApiHandle, contributions: &mut Contributions) {
    contributions.add(
        JobKind::new(GC_JOB, Arc::new(CollectGarbage(handle.clone())))
            .queue(QUEUE)
            .lease(Duration::from_secs(300)),
    );
    contributions.add(RecurringJob::new(GC_JOB, GC_JOB, "17 * * * *"));
}

struct CollectGarbage(BlobsApiHandle);

impl JobHandler for CollectGarbage {
    fn run(&self, ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let code = match handle.get() {
                Ok(store) => {
                    let stop = || ctx.cancelled().now_or_never().is_some();
                    match store.collect_garbage(&stop).await {
                        Ok(_) => return JobOutcome::Done,
                        Err(error) => {
                            tracing::warn!(%error, "collecting unused blobs failed");
                            "blob-storage"
                        }
                    }
                }
                Err(_) => "not-ready",
            };
            JobOutcome::Retry {
                after: None,
                code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
            }
        })
    }
}

/// What a collection could free, as metrics.
#[derive(Debug, Default)]
pub(crate) struct Reclaimable {
    objects: Gauge<i64, AtomicI64>,
    bytes: Gauge<i64, AtomicI64>,
}

/// What [`BlobStore::collect_garbage`] found and did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Collected {
    /// Blobs past the grace with nothing to keep them, before this run removed any.
    pub reclaimable: i64,
    /// Their bytes.
    pub reclaimable_bytes: i64,
    /// Blobs this run removed.
    pub removed: i64,
    /// Their bytes.
    pub removed_bytes: i64,
}

impl BlobStore {
    /// Registers what collection could free on `metrics`.
    pub fn register_metrics(&self, metrics: &SharedMetrics) {
        self.orphan_state().register(metrics);
        metrics.register(
            stube_sdk::CORE_ID,
            "stube_blobs_gc_reclaimable_objects",
            "Unused blobs past the grace at the last collection",
            self.reclaimable().objects.clone(),
        );
        metrics.register(
            stube_sdk::CORE_ID,
            "stube_blobs_gc_reclaimable_bytes",
            "Bytes of unused blobs past the grace at the last collection",
            self.reclaimable().bytes.clone(),
        );
    }

    /// Counts the blobs nothing has referred to for `blobs.gc_grace` and, with
    /// `blobs.gc_delete`, removes up to `PER_RUN` of them until `stop` says so, or until
    /// an object cannot be deleted.
    ///
    /// # Errors
    ///
    /// The last error met. The blob it concerns is kept; the others are still handled.
    pub async fn collect_garbage(
        &self,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Collected, BlobError> {
        let grace = time::Duration::try_from(self.settings().gc_grace)
            .map_err(|_| BlobError::Backend("blobs.gc_grace is too long".into()))?;
        let delete = self.settings().gc_delete;
        let mut tx = self.instance_tx().await?;
        let (reclaimable, reclaimable_bytes): (i64, i64) = sqlx::query_as(concat!(
            "SELECT count(*), COALESCE(sum(b.size), 0)::bigint FROM core.blobs b WHERE ",
            collectable!()
        ))
        .bind(grace)
        .fetch_one(tx.conn())
        .await
        .map_err(backend)?;
        let candidates: Vec<(HouseholdId, Vec<u8>)> = sqlx::query_as(concat!(
            "SELECT b.household_id, b.hash FROM core.blobs b WHERE ",
            collectable!(),
            " ORDER BY b.unreferenced_since LIMIT $2"
        ))
        .bind(grace)
        .bind(if delete { PER_RUN } else { 0 })
        .fetch_all(tx.conn())
        .await
        .map_err(backend)?;
        tx.commit()
            .await
            .map_err(|e| BlobError::Backend(e.to_string()))?;
        self.reclaimable().objects.set(reclaimable);
        self.reclaimable().bytes.set(reclaimable_bytes);

        let mut collected = Collected {
            reclaimable,
            reclaimable_bytes,
            ..Collected::default()
        };
        let mut failed = None;
        let started = Instant::now();
        if !candidates.is_empty() {
            self.check_storage().await?;
        }
        for (household, hash) in candidates {
            if stop() || started.elapsed() > BUDGET {
                break;
            }
            let Ok(hash) = <[u8; 32]>::try_from(hash.as_slice()).map(BlobHash::from_bytes) else {
                continue;
            };
            match self.collect(household, &hash, grace).await {
                Ok(Some((size, object_deleted))) => {
                    collected.removed += 1;
                    collected.removed_bytes += size;
                    // Every further blob would become an orphan too.
                    if !object_deleted {
                        break;
                    }
                }
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%household, %hash, %error, "could not collect a blob");
                    failed = Some(error);
                }
            }
        }
        if reclaimable > 0 {
            tracing::info!(
                reclaimable,
                reclaimable_bytes,
                removed = collected.removed,
                removed_bytes = collected.removed_bytes,
                delete,
                "collected unused blobs"
            );
        }
        failed.map_or(Ok(collected), Err)
    }

    /// Removes one blob if nothing keeps it now; its size, and whether its object went
    /// with its rows.
    async fn collect(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        grace: time::Duration,
    ) -> Result<Option<(i64, bool)>, BlobError> {
        // Holds the advisory lock a commit of this content takes, over the deletion of the
        // rows and then of the object. Dropping it, also by a crash, releases the lock.
        let mut guard = self.instance_tx().await?;
        let locked: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
            .bind(lock_key(household, hash))
            .fetch_one(guard.conn())
            .await
            .map_err(backend)?;
        if !locked {
            return Ok(None);
        }
        let Some(size) = self.delete_rows(household, hash, grace).await? else {
            return Ok(None);
        };
        let deleted = match self
            .backend()
            .store()
            .delete(&object_key(household, hash))
            .await
        {
            Ok(()) | Err(object_store::Error::NotFound { .. }) => true,
            // The rows are gone, so this is now an object without a row.
            Err(error) => {
                tracing::warn!(%household, %hash, %error, "could not delete a collected object");
                false
            }
        };
        drop(guard);
        Ok(Some((size, deleted)))
    }

    async fn delete_rows(
        &self,
        household: HouseholdId,
        hash: &BlobHash,
        grace: time::Duration,
    ) -> Result<Option<i64>, BlobError> {
        let scope = TxScope::for_job(household, GC_JOB);
        let mut tx = self.begin(&scope).await?;
        let key = hash.as_bytes().as_slice();
        // A reference, release or commit holding the row makes this skip it.
        let row: Option<i64> = sqlx::query_scalar(
            "SELECT size FROM core.blobs WHERE household_id = $1 AND hash = $2 \
             FOR UPDATE SKIP LOCKED",
        )
        .bind(household.uuid())
        .bind(key)
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        if row.is_none() {
            return Ok(None);
        }
        // A new statement: it sees whatever committed before the lock was taken.
        let size: Option<i64> = sqlx::query_scalar(concat!(
            "SELECT b.size FROM core.blobs b WHERE ",
            collectable!(),
            " AND b.household_id = $2 AND b.hash = $3"
        ))
        .bind(grace)
        .bind(household.uuid())
        .bind(key)
        .fetch_optional(tx.conn())
        .await
        .map_err(backend)?;
        let Some(size) = size else {
            return Ok(None);
        };
        sqlx::query("DELETE FROM core.blob_claims WHERE household_id = $1 AND hash = $2")
            .bind(household.uuid())
            .bind(key)
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        // The household's usage row, then the accounts': the order of a commit.
        sqlx::query(
            "UPDATE core.storage_usage SET used_bytes = greatest(used_bytes - $2, 0) \
             WHERE household_id = $1 AND account_id IS NULL",
        )
        .bind(household.uuid())
        .bind(size)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        sqlx::query(
            "WITH gone AS ( \
               DELETE FROM core.blob_charges WHERE household_id = $1 AND hash = $2 \
               RETURNING account_id), \
             locked AS MATERIALIZED ( \
               SELECT account_id FROM core.storage_usage \
                WHERE household_id = $1 AND account_id IN (SELECT account_id FROM gone) \
                ORDER BY account_id FOR NO KEY UPDATE) \
             UPDATE core.storage_usage u SET used_bytes = greatest(u.used_bytes - $3, 0) \
               FROM locked l WHERE u.household_id = $1 AND u.account_id = l.account_id",
        )
        .bind(household.uuid())
        .bind(key)
        .bind(size)
        .execute(tx.conn())
        .await
        .map_err(backend)?;
        sqlx::query("DELETE FROM core.blobs WHERE household_id = $1 AND hash = $2")
            .bind(household.uuid())
            .bind(key)
            .execute(tx.conn())
            .await
            .map_err(backend)?;
        tx.commit().await.map_err(problem)?;
        Ok(Some(size))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use async_trait::async_trait;
    use axum::body::Body;
    use futures_util::StreamExt as _;
    use futures_util::stream::BoxStream;
    use object_store::memory::InMemory;
    use object_store::path::Path as ObjectPath;
    use object_store::{
        CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
        PutMultipartOptions, PutOptions, PutPayload, PutResult,
    };

    use super::*;
    use crate::config::BlobsConfig;
    use crate::store::StoreSettings;
    use crate::testing::Fixture;

    /// An upload's content, unreferenced for eight days, its claim run out.
    const UNUSED: &str = "UPDATE core.blobs SET unreferenced_since = now() - interval '8 days'; \
        UPDATE core.blob_claims SET expires_at = now() - interval '1 hour'";

    fn hash() -> BlobHash {
        BlobHash::from_bytes(*blake3::hash(b"photo!").as_bytes())
    }

    async fn uploaded(fx: &Fixture) {
        let id = fx.open(fx.household, 6, b"").await;
        let status = fx.finish_upload(id, Body::from("photo!")).await;
        assert_eq!(status, http::StatusCode::CREATED);
    }

    /// The fixture's store with deletion switched on.
    fn deleting(fx: &Fixture) -> BlobStore {
        let config = BlobsConfig {
            gc_delete: true,
            ..BlobsConfig::default()
        };
        BlobStore::new(
            fx.db.db().clone(),
            fx.store.backend().clone(),
            StoreSettings::from(&config),
        )
    }

    async fn collect(store: &BlobStore) -> Collected {
        store.collect_garbage(&|| false).await.unwrap()
    }

    /// Whether the object is there, the blob rows, and the used bytes of the household
    /// and the account.
    async fn held(fx: &Fixture) -> (bool, i64, Vec<i64>) {
        let key = object_key(fx.household, &hash());
        let object = fx.store.backend().store().head(&key).await.is_ok();
        let mut tx = fx.tx(fx.household).await;
        let rows = sqlx::query_scalar("SELECT count(*) FROM core.blobs")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let used = sqlx::query_scalar(
            "SELECT used_bytes FROM core.storage_usage ORDER BY account_id NULLS FIRST",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        (object, rows, used)
    }

    #[tokio::test]
    async fn unless_deletion_is_on_it_only_reports() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;

        let collected = collect(&fx.store).await;

        assert!(!BlobsConfig::default().gc_delete);
        assert_eq!(
            collected,
            Collected {
                reclaimable: 1,
                reclaimable_bytes: 6,
                removed: 0,
                removed_bytes: 0,
            }
        );
        assert_eq!(held(&fx).await, (true, 1, vec![6, 6]));
        assert_eq!(fx.store.reclaimable().bytes.get(), 6);
    }

    #[tokio::test]
    async fn it_removes_an_unused_blob_and_gives_the_quota_back_once() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;
        let store = deleting(&fx);

        assert_eq!(collect(&store).await.removed_bytes, 6);
        assert_eq!(held(&fx).await, (false, 0, vec![0, 0]));
        assert_eq!(collect(&store).await, Collected::default());
        assert_eq!(held(&fx).await, (false, 0, vec![0, 0]));
    }

    #[tokio::test]
    async fn anything_that_may_still_want_a_blob_keeps_it() {
        let keeps = [
            "UPDATE core.blobs SET unreferenced_since = now() - interval '6 days'",
            "UPDATE core.blobs SET unreferenced_since = NULL",
            "UPDATE core.blob_claims SET expires_at = now() + interval '1 hour'",
            "UPDATE core.blobs SET state = 'pending', pending_since = now()",
            "UPDATE core.uploads SET state = 'committing'",
            "INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id) \
             SELECT household_id, hash, 'core', 'export', gen_random_uuid() FROM core.blobs",
        ];
        for keep in keeps {
            let fx = Fixture::new().await;
            uploaded(&fx).await;
            fx.sql(UNUSED).await;
            fx.sql(keep).await;

            let collected = collect(&deleting(&fx)).await;

            assert_eq!(collected, Collected::default(), "{keep}");
            assert_eq!(held(&fx).await, (true, 1, vec![6, 6]), "{keep}");
        }
    }

    #[tokio::test]
    async fn a_reference_or_commit_under_way_keeps_the_blob() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;
        let store = deleting(&fx);

        // A commit of the same content holds the advisory lock.
        let mut committing = fx.tx(fx.household).await;
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(lock_key(fx.household, &hash()))
            .execute(committing.conn())
            .await
            .unwrap();
        assert_eq!(collect(&store).await.removed, 0);
        committing.commit().await.unwrap();

        // A reference holds the row while it decides, and has not committed.
        let mut referring = fx.tx(fx.household).await;
        sqlx::query("SELECT 1 FROM core.blobs FOR NO KEY UPDATE")
            .execute(referring.conn())
            .await
            .unwrap();
        assert_eq!(collect(&store).await.removed, 0);
        sqlx::query(
            "INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id) \
             SELECT household_id, hash, 'files', 'file', gen_random_uuid() FROM core.blobs",
        )
        .execute(referring.conn())
        .await
        .unwrap();
        referring.commit().await.unwrap();

        assert_eq!(collect(&store).await.removed, 0);
        assert_eq!(held(&fx).await, (true, 1, vec![6, 6]));
    }

    #[tokio::test]
    async fn content_sent_again_after_its_collection_is_stored_again() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;
        collect(&deleting(&fx)).await;

        uploaded(&fx).await;

        assert_eq!(held(&fx).await, (true, 1, vec![6, 6]));
    }

    #[tokio::test]
    async fn it_stops_when_asked() {
        let fx = Fixture::new().await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;

        let collected = deleting(&fx).collect_garbage(&|| true).await.unwrap();

        assert_eq!((collected.reclaimable, collected.removed), (1, 0));
        assert_eq!(held(&fx).await, (true, 1, vec![6, 6]));
    }

    /// Objects in memory that refuse every deletion.
    #[derive(Debug)]
    struct Undeletable(InMemory);

    impl std::fmt::Display for Undeletable {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "Undeletable")
        }
    }

    #[async_trait]
    impl ObjectStore for Undeletable {
        async fn put_opts(
            &self,
            at: &ObjectPath,
            payload: PutPayload,
            opts: PutOptions,
        ) -> object_store::Result<PutResult> {
            self.0.put_opts(at, payload, opts).await
        }

        async fn put_multipart_opts(
            &self,
            at: &ObjectPath,
            opts: PutMultipartOptions,
        ) -> object_store::Result<Box<dyn MultipartUpload>> {
            self.0.put_multipart_opts(at, opts).await
        }

        async fn get_opts(
            &self,
            at: &ObjectPath,
            options: GetOptions,
        ) -> object_store::Result<GetResult> {
            self.0.get_opts(at, options).await
        }

        fn delete_stream(
            &self,
            locations: BoxStream<'static, object_store::Result<ObjectPath>>,
        ) -> BoxStream<'static, object_store::Result<ObjectPath>> {
            locations
                .map(|_| {
                    Err(object_store::Error::Generic {
                        store: "undeletable",
                        source: "refused".into(),
                    })
                })
                .boxed()
        }

        fn list(
            &self,
            prefix: Option<&ObjectPath>,
        ) -> BoxStream<'static, object_store::Result<ObjectMeta>> {
            self.0.list(prefix)
        }

        async fn list_with_delimiter(
            &self,
            prefix: Option<&ObjectPath>,
        ) -> object_store::Result<ListResult> {
            self.0.list_with_delimiter(prefix).await
        }

        async fn copy_opts(
            &self,
            from: &ObjectPath,
            to: &ObjectPath,
            options: CopyOptions,
        ) -> object_store::Result<()> {
            self.0.copy_opts(from, to, options).await
        }
    }

    /// As a crash after the rows are deleted: the object stays, without a row.
    #[tokio::test]
    async fn a_lost_object_deletion_leaves_an_orphan_and_credits_the_quota_once() {
        let fx = Fixture::over(Arc::new(Undeletable(InMemory::new()))).await;
        uploaded(&fx).await;
        fx.sql(UNUSED).await;
        let store = deleting(&fx);

        assert_eq!(collect(&store).await.removed, 1);
        assert_eq!(collect(&store).await, Collected::default());

        assert_eq!(held(&fx).await, (true, 0, vec![0, 0]));
    }

    /// Each failed object deletion leaves an orphan, so one is enough for a run.
    #[tokio::test]
    async fn an_unreachable_store_leaves_at_most_one_orphan_per_run() {
        let fx = Fixture::over(Arc::new(Undeletable(InMemory::new()))).await;
        for content in ["photo!", "video!"] {
            let id = fx.open(fx.household, 6, b"").await;
            fx.finish_upload(id, Body::from(content)).await;
        }
        fx.sql(UNUSED).await;
        let store = deleting(&fx);

        assert_eq!(collect(&store).await.removed, 1);
        assert_eq!(held(&fx).await.1, 1);
        assert_eq!(collect(&store).await.removed, 1);
        assert_eq!(held(&fx).await.1, 0);
    }
}
