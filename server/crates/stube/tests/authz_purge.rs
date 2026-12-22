//! A purged module's authorization data is removed (authorization task 14.1).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::sync::Arc;
use std::time::Duration;

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use stube::authz_purge::{KIND, SUBSCRIBER};
use stube::server;
use stube_authz::engine::Engine;
use stube_authz::http::{Api, ApiHandle};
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

struct Core(ApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube::authz_purge::contribute(&self.0)(contributions)
    }
}

struct Fixture {
    _test_db: TestDb,
    db: stube_db::Db,
    contributions: AllContributions,
    a: HouseholdId,
    b: HouseholdId,
}

async fn fixture() -> Fixture {
    let test_db = TestDb::with_max_connections(8).await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_jobs::migrations(),
        ],
    )
    .await
    .unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    let handle = ApiHandle::default();
    handle.set(Api::new(Arc::new(Engine::new(Arc::default()))).with_db(db.clone()));
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.register_core(Box::new(Core(handle))).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let contributions = stube_sdk::contributions::collect(&order, &Validators::new())
        .unwrap()
        .contributions;
    Fixture {
        _test_db: test_db,
        db,
        contributions,
        a,
        b,
    }
}

async fn begin(db: &stube_db::Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

impl Fixture {
    /// A tuple `object#viewer@subject`.
    async fn tuple(&self, household: HouseholdId, object: &str, subject: &str) {
        let mut tx = begin(&self.db, household).await;
        sqlx::query(
            "INSERT INTO core.authz_tuples \
             (id, household_id, object_type, object_id, relation, subject_type, subject_id) \
             VALUES ($1, $2, $3, $4, 'viewer', $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(object)
        .bind(Uuid::now_v7())
        .bind(subject)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The household's tuples as `(object type, subject type)`.
    async fn tuples(&self, household: HouseholdId) -> Vec<(String, String)> {
        let mut tx = begin(&self.db, household).await;
        let tuples = sqlx::query_as(
            "SELECT object_type, subject_type FROM core.authz_tuples \
             WHERE household_id = $1 ORDER BY 1, 2",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        tuples
    }

    /// A share link to an object of `object_type`, and a retained tuple of a removed one.
    async fn link_and_removed(&self, household: HouseholdId, object_type: &str) {
        let mut tx = begin(&self.db, household).await;
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) \
             VALUES ($1, $2, $3, $4, 'viewer', $5, now() + interval '1 day', $6)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(object_type)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7().as_bytes().to_vec())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.authz_removed_tuples \
             (id, household_id, object_type, object_id, relation, subject_type, subject_id) \
             VALUES ($1, $2, $3, $4, 'viewer', 'core/account', $5)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(object_type)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The object types of the links that still work, and of the retained tuples.
    async fn links_and_removed(&self, household: HouseholdId) -> (Vec<String>, Vec<String>) {
        let mut tx = begin(&self.db, household).await;
        let links = sqlx::query_scalar(
            "SELECT object_type FROM core.share_links \
             WHERE household_id = $1 AND revoked_at IS NULL ORDER BY 1",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        let removed = sqlx::query_scalar(
            "SELECT object_type FROM core.authz_removed_tuples \
             WHERE household_id = $1 ORDER BY 1",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        (links, removed)
    }

    /// The audited removals and the ACL epoch of the household.
    async fn audit_and_epoch(&self, household: HouseholdId) -> (i64, i64) {
        let mut tx = begin(&self.db, household).await;
        let audited = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_audit \
             WHERE household_id = $1 AND action = 'tuple.removed'",
        )
        .bind(household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let epoch = sqlx::query_scalar(
            "SELECT acl_epoch FROM core.authz_revisions WHERE household_id = $1",
        )
        .bind(household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        (audited, epoch)
    }

    /// Records that `household`'s data of `module` was purged now.
    async fn purged(&self, household: HouseholdId, module: &str) -> EventEnvelope {
        let id = EventId::new();
        let subject = GlobalId::from_parts(CORE_ID, "household", household.uuid()).unwrap();
        let mut tx = begin(&self.db, household).await;
        sqlx::query(
            "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
             VALUES ($1, $2, 'dev.stube.core.module.purged', 'core', $3, '{}')",
        )
        .bind(id.uuid())
        .bind(household)
        .bind(subject.to_string())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        EventEnvelope::new(
            id,
            household,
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

    /// The household each cleanup job is for, and its state.
    async fn jobs(&self) -> Vec<(Uuid, String)> {
        let mut tx = self.db.instance_tx().await.unwrap();
        let jobs = sqlx::query_as(
            // The payload holds the household's global ID, the UUID its last part.
            "SELECT split_part(payload->>'household', ':', 4)::uuid, state::text FROM core.jobs \
             WHERE kind = $1 ORDER BY 1",
        )
        .bind(KIND)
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

fn pair(object: &str, subject: &str) -> (String, String) {
    (object.to_owned(), subject.to_owned())
}

#[tokio::test]
async fn purge_subscriber_enqueues_one_job_per_household() {
    let fx = fixture().await;
    fx.tuple(fx.a, "photos/album", "core/account").await;
    let a = fx.purged(fx.a, "photos").await;
    let b = fx.purged(fx.b, "photos").await;

    for event in [&a, &a, &b, &b] {
        fx.deliver(event).await;
    }

    let mut households = [fx.a.uuid(), fx.b.uuid()];
    households.sort();
    assert_eq!(
        fx.jobs().await,
        households.map(|household| (household, "scheduled".to_owned()))
    );
    assert_eq!(
        fx.tuples(fx.a).await.len(),
        1,
        "the delivery deletes nothing"
    );
}

#[tokio::test]
async fn module_purged_removes_only_that_modules_tuples() {
    let fx = fixture().await;
    fx.tuple(fx.a, "photos/album", "core/account").await;
    fx.tuple(fx.a, "files/folder", "photos/album").await;
    fx.tuple(fx.a, "files/file", "core/account").await;
    fx.tuple(fx.a, "core/group", "core/account").await;
    fx.tuple(fx.b, "photos/album", "core/account").await;
    for (household, object_type) in [
        (fx.a, "photos/album"),
        (fx.a, "files/file"),
        (fx.b, "photos/album"),
    ] {
        fx.link_and_removed(household, object_type).await;
    }
    let (_, epoch) = fx.audit_and_epoch(fx.a).await;
    let other = fx.audit_and_epoch(fx.b).await;
    let event = fx.purged(fx.a, "photos").await;

    fx.deliver(&event).await;
    fx.run_jobs().await;

    assert_eq!(
        fx.tuples(fx.a).await,
        [
            pair("core/group", "core/account"),
            pair("files/file", "core/account"),
        ]
    );
    let kept = vec!["files/file".to_owned()];
    assert_eq!(fx.links_and_removed(fx.a).await, (kept.clone(), kept));
    let (audited, moved) = fx.audit_and_epoch(fx.a).await;
    assert_eq!(audited, 2);
    assert!(moved > epoch, "clients must resync");
    assert_eq!(
        fx.tuples(fx.b).await,
        [pair("photos/album", "core/account")]
    );
    let theirs = vec!["photos/album".to_owned()];
    assert_eq!(fx.links_and_removed(fx.b).await, (theirs.clone(), theirs));
    assert_eq!(fx.audit_and_epoch(fx.b).await, other);
}

#[tokio::test]
async fn module_purge_keeps_tuples_written_after_the_purge() {
    let fx = fixture().await;
    fx.tuple(fx.a, "photos/album", "core/account").await;
    let event = fx.purged(fx.a, "photos").await;
    // The owner turns the module on again before the job runs.
    fx.tuple(fx.a, "photos/asset", "core/account").await;
    fx.link_and_removed(fx.a, "photos/asset").await;

    fx.deliver(&event).await;
    fx.run_jobs().await;

    assert_eq!(
        fx.tuples(fx.a).await,
        [pair("photos/asset", "core/account")]
    );
    let kept = vec!["photos/asset".to_owned()];
    assert_eq!(fx.links_and_removed(fx.a).await, (kept.clone(), kept));
}

#[tokio::test]
async fn purge_is_idempotent_on_redelivery() {
    let fx = fixture().await;
    fx.tuple(fx.a, "photos/album", "core/account").await;
    let event = fx.purged(fx.a, "photos").await;
    fx.deliver(&event).await;
    fx.run_jobs().await;
    fx.tuple(fx.a, "photos/album", "core/account").await;
    let after = fx.audit_and_epoch(fx.a).await;

    fx.deliver(&event).await;
    fx.run_jobs().await;

    assert_eq!(
        fx.tuples(fx.a).await,
        [pair("photos/album", "core/account")]
    );
    assert_eq!(fx.audit_and_epoch(fx.a).await, after);
}

#[test]
fn the_shipped_core_removes_the_tuples_of_a_purged_module() {
    let contributions = server::contributions_for(Vec::new()).unwrap();

    assert!(
        contributions
            .get::<EventSubscriber>()
            .any(|(_, subscriber)| subscriber.name == SUBSCRIBER
                && subscriber.patterns == ["dev.stube.core.module.purged"])
    );
    let (_, job) = contributions
        .get::<JobKind>()
        .find(|(_, job)| job.kind == KIND)
        .unwrap();
    // A purge is never dead-lettered (R69): the shares would stay for good.
    assert_eq!(job.max_attempts, i32::MAX.unsigned_abs());
}

/// A `stube worker` on the default queue removes them too.
#[tokio::test(flavor = "multi_thread")]
async fn a_worker_removes_the_tuples_of_a_purged_module() {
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
        db,
        _test_db: test_db,
    };
    fx.tuple(fx.a, "photos/album", "core/account").await;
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
        EnqueueRequest::new(KIND, payload.to_string()),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let worker = stube::worker::Worker {
        queues: vec!["default".into()],
        concurrency: Some(1),
    };
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let serving = stube::worker::serve(loaded, &worker, async move {
        let _ = stopped.await;
    });
    let (served, ()) = tokio::join!(serving, async {
        tokio::time::timeout(Duration::from_secs(30), async {
            while !fx.tuples(fx.a).await.is_empty() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        let _ = stop.send(());
    });
    served.unwrap();
}
