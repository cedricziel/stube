//! A transaction tied to a job attempt commits only while that attempt is current
//! (household-workflows 12c3).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::time::Duration;

use common::Fixture;
use stube_jobs::queue::Claimed;
use stube_jobs::runner::heartbeat;
use stube_sdk::problem::CoreProblem;
use stube_sdk::{HouseholdId, HouseholdTx};

struct Case {
    fx: Fixture,
    home: HouseholdId,
}

impl Case {
    async fn new() -> Self {
        let fx = Fixture::new().await;
        let home = fx.household("A").await;
        Self { fx, home }
    }

    async fn claimed(&self) -> Claimed {
        self.fx.pending("files", self.home, "files.thumbnail").await;
        self.fx.claim("default", 1).await.remove(0)
    }

    /// A transaction tied to `job` that already wrote.
    async fn guarded(&self, job: &Claimed) -> HouseholdTx {
        let mut tx = self.fx.tx("files", self.home).await;
        sqlx::query(
            "INSERT INTO core.household_modules (household_id, module_id, enabled) \
             VALUES ($1, 'written', true)",
        )
        .bind(self.home)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.guard_job(job.id.uuid(), job.claim_token);
        let debug = format!("{tx:?}");
        assert!(!debug.contains(&job.claim_token.to_string()), "{debug}");
        tx
    }

    async fn written(&self) -> bool {
        let mut tx = self.fx.tx("files", self.home).await;
        let sql = "SELECT EXISTS (SELECT 1 FROM core.household_modules)";
        let written = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
        tx.rollback().await.unwrap();
        written
    }
}

#[tokio::test]
async fn guarded_commit_needs_the_current_uncancelled_claim() {
    let case = Case::new().await;
    // Only a cancellation is final; a lost claim says nothing about the job.
    for (change, problem) in [
        (
            "UPDATE core.jobs SET cancel_requested = true WHERE id = $1",
            CoreProblem::Conflict,
        ),
        (
            "UPDATE core.jobs SET claim_token = gen_random_uuid() WHERE id = $1",
            CoreProblem::NotReady,
        ),
        (
            "UPDATE core.jobs SET state = 'succeeded', finished_at = now() WHERE id = $1",
            CoreProblem::NotReady,
        ),
    ] {
        let job = case.claimed().await;
        let guarded = case.guarded(&job).await;
        let mut tx = case.fx.db().instance_tx().await.unwrap();
        let query = sqlx::query(change).bind(job.id);
        query.execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        let refused = guarded.commit().await.unwrap_err();
        assert_eq!(refused.type_uri(), problem.type_uri(), "{change}");
        assert!(!case.written().await, "{change}");
    }
}

#[tokio::test]
async fn guarded_transaction_leaves_the_heartbeat_free_until_it_commits() {
    let case = Case::new().await;
    let job = case.claimed().await;
    let guarded = case.guarded(&job).await;
    let beat = async {
        let mut tx = case.fx.db().instance_tx().await.unwrap();
        let lease = Duration::from_secs(60);
        let beat = heartbeat(tx.conn(), job.id, job.claim_token, lease).await;
        tx.commit().await.unwrap();
        beat.unwrap()
    };
    let beat = tokio::time::timeout(Duration::from_secs(2), beat).await;
    assert_eq!(beat.expect("the heartbeat waited"), Some(false));

    // A change of the job that stays open makes the commit give up, not hang.
    let mut tx = case.fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET updated_at = now() WHERE id = $1")
        .bind(job.id)
        .execute(tx.conn())
        .await
        .unwrap();
    let refused = guarded.commit().await.unwrap_err();
    assert_eq!(refused.type_uri(), CoreProblem::NotReady.type_uri());
    tx.commit().await.unwrap();
    assert!(!case.written().await);

    case.guarded(&job).await.commit().await.unwrap();
    assert!(case.written().await);
}
