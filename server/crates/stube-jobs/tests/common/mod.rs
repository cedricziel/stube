//! Shared fixtures for the `stube-jobs` integration tests. Each test binary declares it
//! `pub mod common;`, so helpers one binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    clippy::must_use_candidate,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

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
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[stube_db::core_migrations(), stube_jobs::migrations()],
        )
        .await
        .unwrap();
        let mut registry = KindRegistry::default();
        for (module, kind, queue, priority) in kinds {
            registry.register(
                module,
                JobKind::new(*kind, Arc::new(Done))
                    .queue(*queue)
                    .priority(*priority),
            );
        }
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
        let kinds = self.registry.kinds_on(queue);
        let mut tx = self.db().instance_tx().await.unwrap();
        let claimed = stube_jobs::queue::claim(&mut tx, queue, &kinds, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        claimed.first().map(|c| c.household.unwrap())
    }
}
