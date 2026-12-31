//! A job may act only through the execution recorded for its current claim
//! (household-workflows 12c3).

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::{Arc, Mutex};

use common::{Fixture, FnHandler};
use stube_db::{Db, ModuleTxSource};
use stube_jobs::KindRegistry;
use stube_jobs::dispatch::{ActionClaim, ActionHost};
use stube_jobs::metrics::JobMetrics;
use stube_jobs::queue::Claimed;
use stube_jobs::runner::{Running, run_claimed};
use stube_sdk::actions::ActionError;
use stube_sdk::jobs::{JobKind, JobOutcome};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{BoxFuture, CORE_ID, HouseholdId};
use uuid::Uuid;

const KIND: &str = "pantry.purchase";

/// Reads the claim's execution as the server does, and runs nothing.
#[derive(Debug)]
struct Host {
    db: Db,
    kinds: KindRegistry,
    claims: Mutex<Vec<String>>,
}

impl ActionHost for Host {
    fn run(&self, claim: ActionClaim) -> BoxFuture<'_, Result<(), ActionError>> {
        Box::pin(async move {
            self.claims.lock().unwrap().push(format!("{claim:?}"));
            let scope = TxScope::for_job(claim.household(), "test");
            let source = ModuleTxSource::new(self.db.clone(), CORE_ID).unwrap();
            let mut tx = source.begin(&scope).await.unwrap();
            claim.asked(tx.conn()).await?;
            claim.execution(&mut tx, &self.kinds).await.map(|_| ())
        })
    }
}

struct Case {
    fx: Fixture,
    host: Arc<Host>,
    home: HouseholdId,
    answers: Arc<Mutex<Vec<Result<(), ActionError>>>>,
}

impl Case {
    async fn new() -> Self {
        let answers = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&answers);
        let handler = FnHandler(move |ctx: stube_sdk::jobs::JobCtx, _| {
            let seen = Arc::clone(&seen);
            let run: BoxFuture<'static, JobOutcome> = Box::pin(async move {
                let answer = ctx.dispatch_action().await;
                seen.lock().unwrap().push(answer);
                JobOutcome::Done
            });
            run
        });
        let mut kinds = KindRegistry::default();
        let handler = Arc::new(handler);
        kinds.register("pantry", JobKind::new(KIND, handler.clone()));
        kinds.register(CORE_ID, JobKind::new("core.purchase", handler));
        let fx = Fixture::from_registry(5, kinds.clone()).await;
        let home = fx.household("A").await;
        let host = Arc::new(Host {
            db: fx.db().clone(),
            kinds,
            claims: Mutex::default(),
        });
        Self {
            fx,
            host,
            home,
            answers,
        }
    }

    /// Claims a new job of `household`, whose parent is `parent`.
    async fn claimed(&self, household: Option<HouseholdId>, parent: Option<Uuid>) -> Claimed {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state, \
                                    max_attempts, run_at, automation_parent) \
             VALUES ($1, $2, 'default', $3, $4, '{}', 'pending', 3, now(), $5)",
        )
        .bind(Uuid::now_v7())
        .bind(household)
        .bind(household.map_or("core.purchase", |_| KIND))
        .bind(household.map_or(CORE_ID, |_| "pantry"))
        .bind(parent)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        self.fx.claim("default", 1).await.remove(0)
    }

    async fn run(&self, job: Claimed) -> Result<(), ActionError> {
        let mut kinds = self.host.kinds.clone();
        kinds.run_actions(self.host.clone());
        let running = Arc::new(Running::default());
        let cancelled = running.begin(job.claim_token);
        let (db, metrics) = (self.fx.db().clone(), JobMetrics::default());
        run_claimed(db, Arc::new(kinds), metrics, job, cancelled, running).await;
        self.answers.lock().unwrap().pop().unwrap()
    }

    /// Records an execution for `job` in `household` whose approval no longer exists.
    async fn record(&self, household: HouseholdId, job: &Claimed, event: Uuid) {
        let mut tx = self.fx.tx("pantry", household).await;
        sqlx::query(
            "INSERT INTO core.record_executions \
               (household_id, execution_key, binding_id, rule, generation, module, row_id, \
                revision, action, event_id, approval_id, job_id) \
             VALUES ($1, $2, $2, 'rule', 1, 'tables', $2, 1, 'tasks.add', $3, $2, $4)",
        )
        .bind(household)
        .bind(Uuid::now_v7())
        .bind(event)
        .bind(job.id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test]
async fn only_a_claimed_household_job_with_an_execution_is_answered() {
    let case = Case::new().await;
    let event = Uuid::now_v7();
    // The host is never asked for an instance job or one without a parent.
    for (household, parent) in [(None, None), (Some(case.home), None)] {
        let job = case.claimed(household, parent).await;
        assert_eq!(case.run(job).await, Err(ActionError::Forbidden));
    }
    assert!(case.host.claims.lock().unwrap().is_empty());

    let job = case.claimed(Some(case.home), Some(event)).await;
    let token = job.claim_token.to_string();
    assert_eq!(case.run(job).await, Err(ActionError::Forbidden));
    let claims = case.host.claims.lock().unwrap().clone();
    assert_eq!(claims.len(), 1);
    assert!(!claims[0].contains(&token), "{}", claims[0]);

    // An execution of another household or another event is not this job's.
    let other = case.fx.household("B").await;
    for (household, recorded) in [(other, event), (case.home, Uuid::now_v7())] {
        let job = case.claimed(Some(case.home), Some(event)).await;
        case.record(household, &job, recorded).await;
        assert_eq!(case.run(job).await, Err(ActionError::Forbidden));
    }

    // A claim that was replaced says nothing about the job, with an execution or without.
    for recorded in [false, true] {
        let job = case.claimed(Some(case.home), Some(event)).await;
        if recorded {
            case.record(case.home, &job, event).await;
        }
        let mut tx = case.fx.db().instance_tx().await.unwrap();
        sqlx::query("UPDATE core.jobs SET claim_token = gen_random_uuid() WHERE id = $1")
            .bind(job.id)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(case.run(job).await, Err(ActionError::Unavailable));
    }

    // Its own, once the approval is gone, is stopped for good.
    let job = case.claimed(Some(case.home), Some(event)).await;
    case.record(case.home, &job, event).await;
    assert_eq!(case.run(job).await, Err(ActionError::Stopped));
}
