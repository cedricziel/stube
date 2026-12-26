//! The commit path and `Blobs::put` (blob-storage tasks 4.3 to 4.5): one object per
//! household and content, healing, publishing outside any lock, and digest checks.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use bytes::Bytes;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use object_store::memory::InMemory;
use object_store::path::Path as ObjectPath;
use object_store::{
    CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, ObjectStore,
    ObjectStoreExt, PutMultipartOptions, PutOptions, PutPayload, PutResult,
};
use stube_blobs::backend::Backend;
use stube_blobs::config::Quota;
use stube_blobs::layout::object_key;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::usage::DefaultQuotas;
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_sdk::{BlobError, BlobHash, Blobs, ByteStream, HouseholdId, TxScope};
use tokio::sync::Semaphore;

const SETTINGS: StoreSettings = StoreSettings {
    max_size: 1 << 30,
    claim_ttl: std::time::Duration::from_secs(86_400),
    upload_expiry: std::time::Duration::from_secs(86_400),
    gc_grace: std::time::Duration::from_secs(7 * 86_400),
    gc_delete: false,
    quotas: DefaultQuotas {
        household: Quota::Unlimited,
        account: Quota::Unlimited,
    },
};

struct Fixture {
    test_db: TestDb,
    objects: Arc<dyn ObjectStore>,
    store: BlobStore,
    staging: tempfile::TempDir,
}

impl Fixture {
    async fn new() -> Self {
        Self::over(Arc::new(InMemory::new())).await
    }

    async fn over(objects: Arc<dyn ObjectStore>) -> Self {
        let test_db = common::migrated().await;
        let staging = tempfile::tempdir().unwrap();
        let backend = Backend::from_parts(Arc::clone(&objects), staging.path().to_owned());
        let store = BlobStore::new(test_db.db().clone(), backend, SETTINGS);
        Self {
            test_db,
            objects,
            store,
            staging,
        }
    }

    fn db(&self) -> &Db {
        self.test_db.db()
    }

    async fn put(&self, household: HouseholdId, data: &'static [u8]) -> BlobHash {
        let scope = TxScope::for_job(household, "files.test");
        let blobs = self.store.for_module("files", common::Views::none());
        let (meta, receipt) = blobs
            .put(&scope, body(data), None, Some("text/plain"))
            .await
            .unwrap();
        assert_eq!(receipt.hash(), &meta.hash);
        assert_eq!(receipt.module(), "files");
        assert_eq!(receipt.household(), household);
        meta.hash
    }

    async fn objects_of(&self, household: HouseholdId) -> Vec<ObjectPath> {
        let prefix = ObjectPath::from(format!("v1/{}", household.uuid()));
        self.objects
            .list(Some(&prefix))
            .map(|m| m.unwrap().location)
            .collect()
            .await
    }

    /// The household's reserved bytes, at the household level.
    async fn reserved(&self, household: HouseholdId) -> i64 {
        let mut tx = common::tx(self.db(), household).await;
        let reserved = sqlx::query_scalar(
            "SELECT coalesce(sum(reserved_bytes), 0)::bigint FROM core.storage_usage \
             WHERE account_id IS NULL",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        reserved
    }

    /// `(state, size)` of each blob row in `household`, and the household's used bytes.
    async fn rows(&self, household: HouseholdId) -> (Vec<(String, i64)>, i64) {
        let mut tx = common::tx(self.db(), household).await;
        let blobs = sqlx::query_as("SELECT state, size FROM core.blobs ORDER BY hash")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        let used = sqlx::query_scalar(
            "SELECT coalesce(sum(used_bytes), 0)::bigint FROM core.storage_usage \
             WHERE account_id IS NULL",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (blobs, used)
    }

    fn staging_is_empty(&self) -> bool {
        walk(self.staging.path()).is_empty()
    }
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flat_map(|e| {
            let path = e.unwrap().path();
            if path.is_dir() {
                walk(&path)
            } else {
                vec![path]
            }
        })
        .collect()
}

fn body(data: &'static [u8]) -> ByteStream {
    Box::pin(futures_util::stream::iter(
        data.chunks(7)
            .map(|c| Ok(Bytes::from_static(c)))
            .collect::<Vec<_>>(),
    ))
}

fn hash_of(data: &[u8]) -> BlobHash {
    BlobHash::from_bytes(*blake3::hash(data).as_bytes())
}

#[tokio::test]
async fn same_bytes_twice_in_household_store_one_object() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;

    let first = fx.put(h, b"hello blob").await;
    let second = fx.put(h, b"hello blob").await;

    assert_eq!(first, second);
    assert_eq!(first, hash_of(b"hello blob"));
    assert_eq!(fx.objects_of(h).await, [object_key(h, &first)]);
    assert_eq!(fx.rows(h).await, (vec![("present".to_owned(), 10)], 10));
    assert!(fx.staging_is_empty());
}

#[tokio::test]
async fn same_bytes_in_two_households_store_two_objects() {
    let fx = Fixture::new().await;
    let a = common::household(fx.db(), "A").await;
    let b = common::household(fx.db(), "B").await;

    let hash = fx.put(a, b"shared bytes").await;
    assert_eq!(fx.put(b, b"shared bytes").await, hash);

    assert_eq!(fx.objects_of(a).await, [object_key(a, &hash)]);
    assert_eq!(fx.objects_of(b).await, [object_key(b, &hash)]);
    assert_eq!(fx.rows(a).await, (vec![("present".to_owned(), 12)], 12));
    assert_eq!(fx.rows(b).await, (vec![("present".to_owned(), 12)], 12));
}

/// An object store that holds every write until the test lets it through, and signals
/// when a write has started.
#[derive(Debug)]
struct Gated {
    inner: InMemory,
    started: Semaphore,
    release: Semaphore,
    /// Fail released writes instead of storing them.
    fail: bool,
}

impl Gated {
    fn new(fail: bool) -> Arc<Self> {
        Arc::new(Self {
            inner: InMemory::new(),
            started: Semaphore::new(0),
            release: Semaphore::new(0),
            fail,
        })
    }
}

impl fmt::Display for Gated {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Gated")
    }
}

#[async_trait]
impl ObjectStore for Gated {
    async fn put_opts(
        &self,
        location: &ObjectPath,
        payload: PutPayload,
        opts: PutOptions,
    ) -> object_store::Result<PutResult> {
        self.started.add_permits(1);
        self.release.acquire().await.unwrap().forget();
        if self.fail {
            return Err(object_store::Error::Generic {
                store: "Gated",
                source: "the disk is on fire".into(),
            });
        }
        self.inner.put_opts(location, payload, opts).await
    }
    async fn put_multipart_opts(
        &self,
        location: &ObjectPath,
        opts: PutMultipartOptions,
    ) -> object_store::Result<Box<dyn MultipartUpload>> {
        self.inner.put_multipart_opts(location, opts).await
    }
    async fn get_opts(
        &self,
        location: &ObjectPath,
        options: GetOptions,
    ) -> object_store::Result<GetResult> {
        self.inner.get_opts(location, options).await
    }
    fn delete_stream(
        &self,
        locations: BoxStream<'static, object_store::Result<ObjectPath>>,
    ) -> BoxStream<'static, object_store::Result<ObjectPath>> {
        self.inner.delete_stream(locations)
    }
    fn list(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> BoxStream<'static, object_store::Result<ObjectMeta>> {
        self.inner.list(prefix)
    }
    async fn list_with_delimiter(
        &self,
        prefix: Option<&ObjectPath>,
    ) -> object_store::Result<ListResult> {
        self.inner.list_with_delimiter(prefix).await
    }
    async fn copy_opts(
        &self,
        from: &ObjectPath,
        to: &ObjectPath,
        options: CopyOptions,
    ) -> object_store::Result<()> {
        self.inner.copy_opts(from, to, options).await
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn commit_holds_no_lock_or_transaction_while_publishing() {
    let gated = Gated::new(false);
    let fx = Fixture::over(gated.clone()).await;
    let h = common::household(fx.db(), "H").await;

    let store = fx.store.clone();
    let put = tokio::spawn(async move {
        let scope = TxScope::for_job(h, "files.test");
        store
            .for_module("files", common::Views::none())
            .put(&scope, body(b"slow"), None, None)
            .await
    });
    gated.started.acquire().await.unwrap().forget();

    // While the object is being written: no advisory lock is held and no session of
    // this database is inside a transaction (other than this query's own).
    let (locks, open): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
                  WHERE l.locktype = 'advisory' AND d.datname = current_database()), \
                (SELECT count(*) FROM pg_stat_activity \
                  WHERE datname = current_database() AND pid <> pg_backend_pid() \
                    AND xact_start IS NOT NULL)",
    )
    .fetch_one(fx.db().pool())
    .await
    .unwrap();
    assert_eq!((locks, open), (0, 0));
    // The row is already there, pending, so GC and orphan cleanup leave the key alone.
    assert_eq!(fx.rows(h).await, (vec![("pending".to_owned(), 4)], 4));

    gated.release.add_permits(1);
    put.await.unwrap().unwrap();
    assert_eq!(fx.rows(h).await, (vec![("present".to_owned(), 4)], 4));
}

#[tokio::test]
async fn commit_rewrites_corrupt_blob_and_marks_present() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    let hash = fx.put(h, b"precious").await;
    let key = object_key(h, &hash);
    // Scrub found the object altered (same size, other bytes).
    fx.objects
        .put(&key, PutPayload::from_static(b"PRECIOUS"))
        .await
        .unwrap();
    let mut tx = common::tx(fx.db(), h).await;
    sqlx::query("UPDATE core.blobs SET state = 'corrupt'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    fx.put(h, b"precious").await;

    let stored = fx.objects.get(&key).await.unwrap().bytes().await.unwrap();
    assert_eq!(stored.as_ref(), b"precious");
    assert_eq!(fx.rows(h).await, (vec![("present".to_owned(), 8)], 8));
}

#[tokio::test]
async fn dedup_with_missing_object_rewrites_it() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    let hash = fx.put(h, b"lost and found").await;
    let key = object_key(h, &hash);
    // The row says present, but the object is gone (an operator deleted it).
    fx.objects.delete(&key).await.unwrap();

    fx.put(h, b"lost and found").await;

    let stored = fx.objects.get(&key).await.unwrap().bytes().await.unwrap();
    assert_eq!(stored.as_ref(), b"lost and found");
    // Healing does not count the bytes twice.
    assert_eq!(fx.rows(h).await, (vec![("present".to_owned(), 14)], 14));
}

#[tokio::test]
async fn put_with_wrong_expected_hash_fails_digest_mismatch_and_stores_nothing() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    let scope = TxScope::for_job(h, "files.test");

    let error = fx
        .store
        .for_module("files", common::Views::none())
        .put(&scope, body(b"actual"), Some(hash_of(b"expected")), None)
        .await
        .unwrap_err();

    assert_eq!(error, BlobError::DigestMismatch);
    assert_eq!(fx.objects_of(h).await, Vec::<ObjectPath>::new());
    assert_eq!(fx.rows(h).await, (vec![], 0));
    assert!(fx.staging_is_empty());

    // The right hash is accepted.
    let blobs = fx.store.for_module("files", common::Views::none());
    let expect = Some(hash_of(b"actual"));
    let (meta, _) = blobs
        .put(&scope, body(b"actual"), expect, None)
        .await
        .unwrap();
    assert_eq!(meta.size, 6);
}

#[tokio::test]
async fn failed_publish_gives_back_reservation_and_pending_row() {
    let gated = Gated::new(true);
    gated.release.add_permits(1);
    let fx = Fixture::over(gated.clone()).await;
    let h = common::household(fx.db(), "H").await;
    let scope = TxScope::for_job(h, "files.test");

    let error = fx
        .store
        .for_module("files", common::Views::none())
        .put(&scope, body(b"never stored"), None, None)
        .await
        .unwrap_err();

    assert!(matches!(error, BlobError::Backend(_)), "{error}");
    assert_eq!(fx.rows(h).await, (vec![], 0));
    assert_eq!(fx.reserved(h).await, 0);
    assert!(fx.staging_is_empty());
}

#[tokio::test]
async fn put_over_quota_fails_while_staging() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    let mut tx = common::tx(fx.db(), h).await;
    sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, limit_bytes, updated_by) \
         VALUES ($1, 20, gen_random_uuid())",
    )
    .bind(h.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    // The body fails if it is read past its first 21 bytes: the write must stop there.
    let chunks = (0..100).map(|i| {
        assert!(i < 3, "read chunk {i} after the quota was exceeded");
        Ok(Bytes::from_static(b"seven b"))
    });
    let body: ByteStream = Box::pin(futures_util::stream::iter(chunks));
    let scope = TxScope::for_job(h, "files.test");

    let error = fx
        .store
        .for_module("files", common::Views::none())
        .put(&scope, body, None, None)
        .await
        .unwrap_err();

    assert_eq!(
        error,
        BlobError::InsufficientStorage {
            scope: stube_sdk::QuotaScope::Household
        }
    );
    assert_eq!(fx.reserved(h).await, 0);
    assert!(fx.staging_is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropped_put_gives_back_its_reservation() {
    let gated = Gated::new(false);
    let fx = Fixture::over(gated.clone()).await;
    let h = common::household(fx.db(), "H").await;
    let store = fx.store.clone();
    let put = tokio::spawn(async move {
        let scope = TxScope::for_job(h, "files.test");
        store
            .for_module("files", common::Views::none())
            .put(&scope, body(b"abandoned"), None, None)
            .await
    });
    gated.started.acquire().await.unwrap().forget();
    // Reserved in a step ahead of the bytes.
    assert!(fx.reserved(h).await >= 9);

    put.abort();
    assert!(put.await.unwrap_err().is_cancelled());

    // The cleanup runs in the background.
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    while fx.reserved(h).await != 0 || !fx.staging_is_empty() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "reservation not given back"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// Many uploads of one account commit while others reserve: the commit, which charges the
/// account and gives the reservation back, must lock the usage rows as `reserve` does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_puts_of_one_account_do_not_deadlock() {
    let f = Fixture::new().await;
    let h = common::household(f.db(), "H").await;
    let account = stube_sdk::AccountId::new();
    let principal = stube_sdk::Principal::mint(
        stube_sdk::PrincipalKind::User,
        stube_sdk::Jti::new("t"),
        stube_sdk::Scopes::default(),
    )
    .with_account_id(account)
    .with_household_id(h);
    let blobs = f.store.for_module("files", common::Views::none());

    let writers: Vec<_> = (0..16)
        .map(|writer| {
            let blobs = blobs.clone();
            let scope = TxScope::from_principal(&principal).unwrap();
            tokio::spawn(async move {
                for upload in 0..12 {
                    let data: &'static str = format!("{writer:02}-{upload:02}").leak();
                    blobs.put(&scope, body(data.as_bytes()), None, None).await?;
                }
                Ok::<_, BlobError>(())
            })
        })
        .collect();
    for writer in writers {
        writer.await.unwrap().unwrap();
    }

    // Every upload charged its five bytes once and kept nothing reserved.
    let mut tx = common::tx(f.db(), h).await;
    let rows: Vec<(bool, i64, i64)> = sqlx::query_as(
        "SELECT account_id IS NULL, used_bytes, reserved_bytes FROM core.storage_usage \
         ORDER BY account_id NULLS FIRST",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(rows, [(true, 16 * 12 * 5, 0), (false, 16 * 12 * 5, 0)]);
}

#[tokio::test]
async fn orphan_cleanup_spares_a_paused_module_put() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    let collector = BlobStore::new(
        fx.db().clone(),
        fx.store.backend().clone(),
        StoreSettings {
            gc_delete: true,
            gc_grace: std::time::Duration::ZERO,
            ..SETTINGS
        },
    );
    let orphan = stube_blobs::staging::staging_path(fx.staging.path(), h, uuid::Uuid::now_v7());
    std::fs::create_dir_all(orphan.parent().unwrap()).unwrap();
    std::fs::write(&orphan, b"abandoned").unwrap();

    let (paused, waiting) = tokio::sync::oneshot::channel();
    let (resume, resumed) = tokio::sync::oneshot::channel();
    let stream = body(b"first").chain(futures_util::stream::once(async move {
        paused.send(()).unwrap();
        resumed.await.unwrap();
        Ok(Bytes::from_static(b"second"))
    }));
    let scope = TxScope::for_job(h, "files.test");
    let blobs = fx.store.for_module("files", common::Views::none());
    let put = blobs.put(&scope, Box::pin(stream), None, None);
    let sweep = async {
        waiting.await.unwrap();
        let count = collector.collect_orphans(&|| false).await.unwrap();
        let cleanup = collector.collect_orphans(&|| false).await.unwrap();
        assert!(!orphan.exists());
        resume.send(()).unwrap();
        (count, cleanup)
    };
    let (result, (count, cleanup)) = tokio::join!(put, sweep);
    assert_eq!(fx.reserved(h).await, 0);
    let (meta, _) = result.unwrap();
    assert_eq!(meta.hash, hash_of(b"firstsecond"));
    assert_eq!((count.found, count.removed), (1, 0));
    assert_eq!((cleanup.found, cleanup.removed), (1, 1));
}

#[tokio::test]
async fn space_is_the_least_of_the_disk_and_the_quotas() {
    let fx = Fixture::new().await;
    let h = common::household(fx.db(), "H").await;
    fx.put(h, b"seven b").await;
    let blobs = fx.store.for_module("files", common::Views::none());
    let scope = TxScope::for_job(h, "files.test");
    let free = |bytes| {
        let backend = Backend::from_parts(Arc::clone(&fx.objects), fx.staging.path().to_owned())
            .with_available_space(bytes);
        BlobStore::new(fx.db().clone(), backend, SETTINGS)
            .for_module("files", common::Views::none())
    };

    let unlimited = blobs.space(&scope).await.unwrap().unwrap();
    assert_eq!(unlimited.used, 7);
    let small_disk = free(3).space(&scope).await.unwrap().unwrap();
    assert_eq!((small_disk.used, small_disk.available), (7, 3));

    let mut tx = common::tx(fx.db(), h).await;
    sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, limit_bytes, updated_by) \
         VALUES ($1, 20, gen_random_uuid())",
    )
    .bind(h.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let limited = blobs.space(&scope).await.unwrap().unwrap();
    assert_eq!((limited.used, limited.available), (7, 13));
}
