//! A legacy module's `Jobs` stub keeps refusing matched enqueue (task 12c2a.1).

use std::sync::atomic::{AtomicUsize, Ordering};

use stube_db::{ModuleTxSource, households::Households, testing::TestDb};
use stube_sdk::events::{DeliveryTx, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest};
use stube_sdk::{BoxFuture, GlobalId, HouseholdTx, Problem, TxScope, TxSource};
use uuid::Uuid;

#[derive(Debug, Default)]
struct LegacyJobs {
    enqueues: AtomicUsize,
}

impl Jobs for LegacyJobs {
    fn enqueue<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(async move {
            self.enqueues.fetch_add(1, Ordering::SeqCst);
            Ok(JobId::new())
        })
    }
    fn cancel<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _id: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
    fn upsert_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _req: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Ok(ScheduleId::new()) })
    }
    fn delete_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _name: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}
type Outcome = Result<(), Box<dyn std::error::Error + Send + Sync>>;
#[tokio::test]
async fn default_matched_enqueue_never_falls_back() -> Outcome {
    let db = TestDb::migrated().await?;
    let home = Households::new(db.db().clone()).create("Home").await?.id;
    let scope = TxScope::for_event(home, "legacy-matched");
    let source = ModuleTxSource::core(db.db().clone());
    let short = |p: Problem| p.type_uri().to_owned();
    let tx = source.begin(&scope).await.map_err(short)?;
    let mut delivery = DeliveryTx::household(tx, scope);
    let parent = Uuid::now_v7();
    delivery.set_automation_parent(Some(parent));
    let s = delivery
        .household_scope()
        .and_then(TxScope::automation_parent);
    assert_eq!(s, Some(parent));
    let row = GlobalId::from_parts("records", "row", Uuid::now_v7())?;
    let matched = RecordMatch::mint(Uuid::now_v7(), 4, row, 3);
    assert!(delivery.attach_record_matches(vec![matched.clone()]));
    assert_eq!(delivery.record_matches(), std::slice::from_ref(&matched));
    let jobs = LegacyJobs::default();
    let request = EnqueueRequest::new("workflows.purchase", "{}");
    let result = jobs.enqueue_matched(&mut delivery, &matched, request).await;
    assert_eq!(result, Err(JobError::Forbidden));
    assert_eq!(jobs.enqueues.load(Ordering::SeqCst), 0);
    let Some(mut tx) = delivery.into_household() else {
        return Err("missing household transaction".into());
    };
    assert_eq!(tx.automation_parent(), Some(parent));
    tx.rollback().await.map_err(short)?;
    Ok(())
}
