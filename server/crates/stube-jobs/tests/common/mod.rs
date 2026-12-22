//! Shared fixtures for the `stube-jobs` integration tests. Each test binary declares it
//! `pub mod common;`, so helpers one binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

use stube_db::household_modules::HouseholdModulesStore;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::BoxFuture;
use stube_sdk::HouseholdId;
use stube_sdk::jobs::{JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use uuid::Uuid;

/// A handler that always succeeds.
#[derive(Debug)]
pub struct Done;

impl JobHandler for Done {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

/// A handler made of a closure.
pub struct FnHandler<F>(pub F);

impl<F> std::fmt::Debug for FnHandler<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FnHandler")
    }
}

impl<F> JobHandler for FnHandler<F>
where
    F: Fn(JobCtx, String) -> BoxFuture<'static, JobOutcome> + Send + Sync,
{
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        (self.0)(ctx, payload)
    }
}

/// A migrated database and a registry with `files.thumbnail` (queue `default`).
#[derive(Debug)]
pub struct Fixture {
    /// The database.
    pub test_db: TestDb,
    /// The job kinds.
    pub registry: Arc<KindRegistry>,
}

impl Fixture {
    /// A fresh database with `core/db` and `core/jobs` applied.
    pub async fn new() -> Self {
        Self::with_kinds(&[("files", "files.thumbnail", "default", 0)]).await
    }

    /// A fresh database and a registry of `(module, kind, queue, priority)`.
    pub async fn with_kinds(kinds: &[(&'static str, &str, &str, i8)]) -> Self {
        Self::with_pool(5, kinds, &[]).await
    }

    /// A fresh database with a pool of `connections`, a registry of
    /// `(module, kind, queue, priority)`, and `default_off` modules.
    pub async fn with_pool(
        connections: u32,
        kinds: &[(&'static str, &str, &str, i8)],
        default_off: &[&'static str],
    ) -> Self {
        let mut registry = KindRegistry::default();
        for (module, kind, queue, priority) in kinds {
            registry.register(
                module,
                JobKind::new(*kind, Arc::new(Done))
                    .queue(*queue)
                    .priority(*priority),
            );
        }
        for module in default_off {
            registry.default_off(module);
        }
        Self::from_registry(connections, registry).await
    }

    /// A fresh database with a pool of `connections` and `registry`.
    pub async fn from_registry(connections: u32, registry: KindRegistry) -> Self {
        let test_db = TestDb::with_max_connections(connections).await.unwrap();
        migrate(
            test_db.db(),
            &[stube_db::core_migrations(), stube_jobs::migrations()],
        )
        .await
        .unwrap();
        Self {
            test_db,
            registry: Arc::new(registry),
        }
    }

    /// The pool.
    pub fn db(&self) -> &Db {
        self.test_db.db()
    }

    /// A new active household.
    pub async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// A transaction of module `module` in `household`.
    pub async fn tx(&self, module: &str, household: HouseholdId) -> HouseholdTx {
        ModuleTxSource::new(self.db().clone(), module)
            .unwrap()
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap()
    }

    /// The jobs service of `module`.
    pub fn jobs(&self, module: &'static str) -> ModuleJobs {
        ModuleJobs::new(module, Arc::clone(&self.registry))
    }

    /// Every job as `(id, state)`, read in instance scope.
    pub async fn jobs_in_db(&self) -> Vec<(Uuid, String)> {
        let mut tx = self.db().instance_tx().await.unwrap();
        let rows = sqlx::query_as("SELECT id, state::text FROM core.jobs ORDER BY id")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    /// Enqueues `n` jobs of `kind` for `module` in `household`, in one transaction.
    pub async fn enqueue_n(
        &self,
        module: &'static str,
        household: HouseholdId,
        kind: &str,
        n: usize,
    ) {
        let jobs = self.jobs(module);
        let mut tx = self.tx(module, household).await;
        for _ in 0..n {
            stube_sdk::jobs::Jobs::enqueue(
                &jobs,
                &mut tx,
                stube_sdk::jobs::EnqueueRequest::new(kind, "{}"),
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// Promotes every due job.
    pub async fn promote(&self) {
        loop {
            let mut tx = self.db().instance_tx().await.unwrap();
            let promoted = stube_jobs::queue::promote_due(&mut tx).await.unwrap();
            tx.commit().await.unwrap();
            if promoted == 0 {
                break;
            }
        }
    }

    /// Claims the next job of `queue` and returns its household.
    pub async fn claim_one(&self, queue: &str) -> Option<HouseholdId> {
        let mut tx = self.db().instance_tx().await.unwrap();
        let claimed = stube_jobs::queue::claim(&mut tx, queue, &self.registry, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        claimed.first().map(|c| c.household.unwrap())
    }

    /// Records household `household`'s choice for `module`.
    pub async fn set_module(&self, household: HouseholdId, module: &str, enabled: bool) {
        let mut tx = self.tx(module, household).await;
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = EXCLUDED.enabled",
        )
        .bind(household)
        .bind(module)
        .bind(enabled)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The state, attempt and claim token of job `id`.
    pub async fn job(&self, id: stube_sdk::jobs::JobId) -> (String, i32, Option<Uuid>) {
        let mut tx = self.db().instance_tx().await.unwrap();
        let row =
            sqlx::query_as("SELECT state::text, attempt, claim_token FROM core.jobs WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        row
    }

    /// Enqueues one job of `kind` for `module` in `household` and promotes it.
    pub async fn pending(
        &self,
        module: &'static str,
        household: HouseholdId,
        kind: &str,
    ) -> stube_sdk::jobs::JobId {
        let mut tx = self.tx(module, household).await;
        let id = stube_sdk::jobs::Jobs::enqueue(
            &self.jobs(module),
            &mut tx,
            stube_sdk::jobs::EnqueueRequest::new(kind, "{}"),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        self.promote().await;
        id
    }

    /// Claims up to `n` jobs of `queue`.
    pub async fn claim(&self, queue: &str, n: i64) -> Vec<stube_jobs::queue::Claimed> {
        let mut tx = self.db().instance_tx().await.unwrap();
        let claimed = stube_jobs::queue::claim(&mut tx, queue, &self.registry, n)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        claimed
    }
}

/// A transaction that holds `module`'s lock, as a purge of it does.
pub async fn lock_module(fx: &Fixture, household: HouseholdId, module: &str) -> HouseholdTx {
    let mut tx = fx.tx("core", household).await;
    HouseholdModulesStore::new(fx.db().clone(), [])
        .lock(&mut tx, module)
        .await
        .unwrap();
    tx
}

/// Turns `module` off in `tx` and commits.
pub async fn turn_off_and_commit(mut tx: HouseholdTx, module: &str) {
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, $2, false)",
    )
    .bind(tx.household())
    .bind(module)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Waits until `task` finished or something waits for an advisory lock, for up to 30 s.
pub async fn finished_or_blocked<T>(fx: &Fixture, task: &tokio::task::JoinHandle<T>) {
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        loop {
            let mut tx = fx.db().instance_tx().await.unwrap();
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks l \
                 JOIN pg_database d ON d.oid = l.database \
                 WHERE d.datname = current_database() \
                   AND l.locktype = 'advisory' AND NOT l.granted)",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            if blocked || task.is_finished() {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
