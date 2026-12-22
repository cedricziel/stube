//! A purged module's blob references are released (blob-storage task 15.3).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::sync::Arc;
use std::time::Duration;

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use stube::blob_purge::{BLOB_PURGE_JOB, SUBSCRIBER};
use stube::server;
use stube_blobs::api::BlobsApiHandle;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::{Backend, BlobsConfig};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_jobs::config::JobsConfig;
use stube_jobs::runtime::{Role as ProcessRole, Runtime};
use stube_jobs::subscriptions::Subscriptions;
use stube_jobs::{KindRegistry, enqueue_instance_in};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId, EventSubscriber};
use stube_sdk::jobs::{EnqueueRequest, JobKind};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{
    AllContributions, CORE_ID, Capability, Contributions, GlobalId, HouseholdId, Manifest, Module,
    ModuleError, ModulesConfig, Registry, SharedMetrics, Validators,
};
use time::OffsetDateTime;
use uuid::Uuid;

struct Core(BlobsApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube::blob_purge::contribute(&self.0)(contributions)
    }
}

struct Fixture {
    /// Holds the throwaway database and the blob directory alive.
    _keep: (TestDb, tempfile::TempDir),
    db: stube_db::Db,
    contributions: AllContributions,
    a: HouseholdId,
    b: HouseholdId,
    account: Uuid,
}

async fn fixture() -> Fixture {
    let test_db = TestDb::with_max_connections(8).await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_blobs::migrations(),
            stube_jobs::migrations(),
        ],
    )
    .await
    .unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    let data = tempfile::tempdir().unwrap();
    let config = BlobsConfig::default();
    let backend = Backend::open(&config, data.path()).await.unwrap();
    let handle = BlobsApiHandle::default();
    handle.set(BlobStore::new(
        db.clone(),
        backend,
        StoreSettings::from(&config),
    ));
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.register_core(Box::new(Core(handle))).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let contributions = stube_sdk::contributions::collect(&order, &Validators::new())
        .unwrap()
        .contributions;
    Fixture {
        _keep: (test_db, data),
        db,
        contributions,
        a,
        b,
        account: Uuid::now_v7(),
    }
}

async fn begin(db: &stube_db::Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

/// The hash and size of test blob `blob`.
fn hash(blob: u8) -> (Vec<u8>, i64) {
    (vec![blob; 32], i64::from(blob) * 10)
}

impl Fixture {
    /// Makes `module` reference `blob`, which the account then pays for.
    async fn reference(&self, household: HouseholdId, blob: u8, module: &str, owner: Uuid) {
        let (hash, size) = hash(blob);
        let mut tx = begin(&self.db, household).await;
        sqlx::query(
            "INSERT INTO core.blobs (household_id, hash, size, sha256, state, unreferenced_since) \
             VALUES ($1, $2, $3, $2, 'present', NULL) ON CONFLICT DO NOTHING",
        )
        .bind(household)
        .bind(&hash)
        .bind(size)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.blob_refs \
             (household_id, hash, owner_module, owner_type, owner_id, account_id) \
             VALUES ($1, $2, $3, 'thing', $4, $5) \
             ON CONFLICT (household_id, hash, owner_module, owner_type, owner_id) \
             DO UPDATE SET updated_at = now()",
        )
        .bind(household)
        .bind(&hash)
        .bind(module)
        .bind(owner)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        let charged = sqlx::query(
            "INSERT INTO core.blob_charges (household_id, hash, account_id) \
             VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
        )
        .bind(household)
        .bind(&hash)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
        if charged == 1 {
            sqlx::query(
                "INSERT INTO core.storage_usage (household_id, account_id, used_bytes) \
                 VALUES ($1, $2, $3) ON CONFLICT (household_id, account_id) \
                 DO UPDATE SET used_bytes = core.storage_usage.used_bytes + $3",
            )
            .bind(household)
            .bind(self.account)
            .bind(size)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// The household's references as `(blob, module)`.
    async fn references(&self, household: HouseholdId) -> Vec<(u8, String)> {
        let mut tx = begin(&self.db, household).await;
        let rows: Vec<(Vec<u8>, String)> = sqlx::query_as(
            "SELECT hash, owner_module FROM core.blob_refs WHERE household_id = $1 ORDER BY 1, 2",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        rows.into_iter()
            .map(|(hash, module)| (hash[0], module))
            .collect()
    }

    /// The blobs no one references any more, and the account's used bytes.
    async fn freed(&self, household: HouseholdId) -> (Vec<u8>, i64) {
        let mut tx = begin(&self.db, household).await;
        let unreferenced: Vec<Vec<u8>> = sqlx::query_scalar(
            "SELECT hash FROM core.blobs \
             WHERE household_id = $1 AND unreferenced_since IS NOT NULL ORDER BY 1",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        let used =
            sqlx::query_scalar("SELECT used_bytes FROM core.storage_usage WHERE household_id = $1")
                .bind(household)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        (unreferenced.into_iter().map(|hash| hash[0]).collect(), used)
    }

    /// Records that A's data of `module` was purged now, as the purge job publishes it.
    async fn purged(&self, module: &str) -> EventEnvelope {
        let id = EventId::new();
        let subject = GlobalId::from_parts(CORE_ID, "household", self.a.uuid()).unwrap();
        let mut tx = begin(&self.db, self.a).await;
        sqlx::query(
            "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
             VALUES ($1, $2, 'dev.stube.core.module.purged', 'core', $3, '{}')",
        )
        .bind(id.uuid())
        .bind(self.a)
        .bind(subject.to_string())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        EventEnvelope::new(
            id,
            self.a,
            CORE_ID,
            "dev.stube.core.module.purged",
            subject,
            serde_json::json!({ "module": module }),
            OffsetDateTime::now_utc(),
        )
    }

    async fn deliver(&self, event: &EventEnvelope) {
        let (_, subscriber) = self
            .contributions
            .get::<EventSubscriber>()
            .find(|(_, subscriber)| subscriber.name == SUBSCRIBER)
            .unwrap();
        let tx = self.db.instance_tx().await.unwrap();
        let mut delivery = DeliveryTx::instance(tx.into_transaction());
        subscriber
            .handler
            .handle(&mut delivery, event)
            .await
            .unwrap();
        delivery.into_instance().unwrap().commit().await.unwrap();
    }

    /// Every purge job as `(its household, its state)`.
    async fn jobs(&self) -> Vec<(Option<Uuid>, String)> {
        let mut tx = self.db.instance_tx().await.unwrap();
        let jobs =
            sqlx::query_as("SELECT household_id, state::text FROM core.jobs WHERE kind = $1")
                .bind(BLOB_PURGE_JOB)
                .fetch_all(tx.conn())
                .await
                .unwrap();
        tx.rollback().await.unwrap();
        jobs
    }

    async fn run_jobs(&self) {
        let mut kinds = KindRegistry::default();
        for (_, kind) in self.contributions.get::<JobKind>() {
            kinds.register(CORE_ID, kind.clone());
        }
        let runtime = Runtime::start(
            self.db.clone(),
            &Arc::new(kinds),
            Arc::new(Subscriptions::new()),
            &SharedMetrics::default(),
            &JobsConfig::default(),
            &ProcessRole::Worker {
                queues: vec!["default".to_owned()],
                concurrency: Some(1),
            },
        );
        tokio::time::timeout(Duration::from_secs(30), async {
            while self
                .jobs()
                .await
                .iter()
                .any(|(_, state)| state != "succeeded")
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        runtime.shutdown(Duration::from_secs(5)).await;
    }
}

#[tokio::test]
async fn module_purged_delivery_only_enqueues_purge_job() {
    let fx = fixture().await;
    fx.reference(fx.a, 1, "photos", Uuid::now_v7()).await;
    let event = fx.purged("photos").await;

    fx.deliver(&event).await;
    fx.deliver(&event).await;

    // An instance job, not yet promoted.
    assert_eq!(fx.jobs().await, [(None, "scheduled".to_owned())]);
    assert_eq!(fx.references(fx.a).await, [(1, "photos".to_owned())]);
}

#[tokio::test]
async fn module_purge_releases_only_that_modules_references() {
    let fx = fixture().await;
    let owner = Uuid::now_v7();
    fx.reference(fx.a, 1, "photos", owner).await;
    fx.reference(fx.a, 2, "photos", owner).await;
    fx.reference(fx.a, 2, "files", owner).await;
    fx.reference(fx.a, 3, "files", owner).await;
    fx.reference(fx.b, 1, "photos", owner).await;
    let event = fx.purged("photos").await;

    fx.deliver(&event).await;
    fx.run_jobs().await;

    assert_eq!(
        fx.references(fx.a).await,
        [(2, "files".to_owned()), (3, "files".to_owned())]
    );
    // Blob 1's 10 bytes are free; blobs 2 and 3 stay paid for.
    assert_eq!(fx.freed(fx.a).await, (vec![1], 50));
    assert_eq!(fx.references(fx.b).await, [(1, "photos".to_owned())]);
    assert_eq!(fx.freed(fx.b).await, (vec![], 10));
}

#[tokio::test]
async fn module_purge_keeps_references_made_after_the_purge() {
    let fx = fixture().await;
    let (old, repeated, new) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    fx.reference(fx.a, 1, "photos", old).await;
    fx.reference(fx.a, 2, "photos", repeated).await;
    let event = fx.purged("photos").await;
    // The owner turns the module on again before the job runs.
    fx.reference(fx.a, 2, "photos", repeated).await;
    fx.reference(fx.a, 3, "photos", new).await;

    fx.deliver(&event).await;
    fx.run_jobs().await;

    assert_eq!(
        fx.references(fx.a).await,
        [(2, "photos".to_owned()), (3, "photos".to_owned())]
    );
    assert_eq!(fx.freed(fx.a).await, (vec![1], 50));
}

/// A `stube worker` on the default queue releases too: it has the blob store.
#[tokio::test(flavor = "multi_thread")]
async fn a_worker_releases_the_blobs_of_a_purged_module() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let config = sources(&base_env(&test_db, &addr), &data);
    let load = || server::load(&config, Vec::new()).unwrap();
    // The server migrates; the worker expects a current schema.
    let running = serve(load(), axum::Router::new());
    wait_ready(&addr).await;
    running.shutdown().await.unwrap();

    let db = test_db.db().clone();
    let households = Households::new(db.clone());
    let fx = Fixture {
        a: households.create("A").await.unwrap().id,
        b: households.create("B").await.unwrap().id,
        contributions: server::contributions_for(Vec::new()).unwrap(),
        account: Uuid::now_v7(),
        db,
        _keep: (test_db, data),
    };
    fx.reference(fx.a, 1, "photos", Uuid::now_v7()).await;
    let loaded = load();
    let payload = serde_json::json!({
        "household": fx.a,
        "module": "photos",
        "before": "2999-01-01T00:00:00Z",
    });
    let mut tx = fx.db.instance_tx().await.unwrap();
    enqueue_instance_in(
        tx.conn(),
        loaded.kinds(),
        EnqueueRequest::new(BLOB_PURGE_JOB, payload.to_string()),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let worker = stube::worker::Worker {
        queues: vec!["default".into()],
        concurrency: Some(1),
    };
    let released = async {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !fx.references(fx.a).await.is_empty() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
    };
    // The shutdown future borrows nothing, so the wait runs beside the worker.
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = stube::worker::serve(loaded, &worker, async move {
        let _ = stopped.await;
    });
    let (served, ()) = tokio::join!(serving, async {
        released.await;
        let _ = stop.send(());
    });
    served.unwrap();
}

#[test]
fn the_shipped_core_releases_the_blobs_of_a_purged_module() {
    let contributions = server::contributions_for(Vec::new()).unwrap();

    assert!(
        contributions
            .get::<EventSubscriber>()
            .any(|(_, subscriber)| subscriber.name == SUBSCRIBER
                && subscriber.patterns == ["dev.stube.core.module.purged"])
    );
    let (_, job) = contributions
        .get::<JobKind>()
        .find(|(_, job)| job.kind == BLOB_PURGE_JOB)
        .unwrap();
    // A purge is never dead-lettered (R69): the bytes would stay for good.
    assert_eq!(job.max_attempts, i32::MAX.unsigned_abs());
}
