//! Host-stamped automation causation across Jobs, retry and the outbox (G8).

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use super::{Recorder, SERIAL, deliver_all, lane, register, route_all, sequence_all};
use crate::common::{Done, Fixture, FnHandler};
use serde_json::json;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::KindRegistry;
use stube_jobs::events::ModuleEvents;
use stube_jobs::metrics::JobMetrics;
use stube_jobs::queue::claim;
use stube_jobs::runner::{Running, run_claimed};
use stube_jobs::subscriptions::Subscriptions;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventId, EventSubscriber, Events, NewEvent,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobId, JobKind, JobOutcome, Jobs};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{BoxFuture, GlobalId, HouseholdId};
use uuid::Uuid;

const UPDATED: &str = "dev.stube.records.record.updated";
const KIND: &str = "workflows.followup";
const RELAY: &str = "workflows.relay";
const QUEUE: &str = "workflows";

fn subject() -> GlobalId {
    format!("stube:tables:record:{}", Uuid::now_v7())
        .parse()
        .unwrap()
}

async fn update(db: Db, scope: Option<TxScope>) -> Option<EventId> {
    let scope = scope?;
    let source = ModuleTxSource::new(db, "records").ok()?;
    let mut tx = source.begin(&scope).await.ok()?;
    let data = r#"{"automation_parent":null,"parent_event_id":null,"revision":2}"#;
    let event = NewEvent::new(UPDATED, subject(), data);
    let id = ModuleEvents::records().publish(&mut tx, event).await.ok()?;
    tx.commit().await.ok()?;
    Some(id)
}

async fn update_foreign(
    db: Db,
    scope: TxScope,
    jobs: &stube_jobs::ModuleJobs,
) -> Option<(EventId, JobId)> {
    let source = ModuleTxSource::new(db, "records").ok()?;
    let mut tx = source.begin(&scope).await.ok()?;
    let data = r#"{"automation_parent":null,"parent_event_id":null,"revision":2}"#;
    let event = NewEvent::new(UPDATED, subject(), data);
    let id = ModuleEvents::records().publish(&mut tx, event).await.ok()?;
    let request = EnqueueRequest::new(KIND, r#"{"scope":"foreign"}"#);
    let job = jobs.enqueue(&mut tx, request).await.ok()?;
    tx.commit().await.ok()?;
    Some((id, job))
}

enum ParentTable {
    Events,
    Jobs,
}

async fn parent(fx: &Fixture, table: ParentTable, id: Uuid) -> Option<Uuid> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    match table {
        ParentTable::Events => {
            sqlx::query_scalar("SELECT automation_parent FROM core.events WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }
        ParentTable::Jobs => {
            sqlx::query_scalar("SELECT automation_parent FROM core.jobs WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }
    }
}

async fn job_kind(fx: &Fixture, id: Uuid) -> String {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let kind = sqlx::query_scalar("SELECT kind FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    kind
}

struct EnqueueOnRecord(stube_jobs::ModuleJobs, &'static str);

impl EventHandler for EnqueueOnRecord {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let household = tx.household_tx().ok_or(ErrorCode::PAYLOAD_INVALID)?;
            let data = r#"{"automation_parent":null,"parent_event_id":null}"#;
            let request = EnqueueRequest::new(self.1, data);
            self.0
                .enqueue(household, request)
                .await
                .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
            Ok(())
        })
    }
}

async fn run_once(fx: &Fixture, kind: &JobKind) -> (JobId, i32) {
    fx.promote().await;
    let mut registry = KindRegistry::default();
    registry.register("workflows", kind.clone());
    let registry = Arc::new(registry);
    let mut tx = fx.db().instance_tx().await.unwrap();
    let claimed = claim(&mut tx, QUEUE, &registry, 1).await.unwrap().remove(0);
    tx.commit().await.unwrap();
    let expected = (claimed.id, claimed.attempt);
    let running = Arc::new(Running::default());
    let cancelled = running.begin(claimed.claim_token);
    let db = fx.db().clone();
    run_claimed(
        db,
        registry,
        JobMetrics::default(),
        claimed,
        cancelled,
        running,
    )
    .await;
    expected
}

fn assert_public_envelopes(envelopes: &[serde_json::Value], derived: EventId, initial: EventId) {
    assert_eq!(envelopes.len(), 2);
    for envelope in envelopes {
        assert!(envelope.get("automation_parent").is_none(), "{envelope}");
        assert!(envelope.get("parent_event_id").is_none(), "{envelope}");
    }
    let derived_envelope = &envelopes[1];
    assert_eq!(derived_envelope["id"], derived.uuid().to_string());
    assert!(
        !derived_envelope
            .to_string()
            .contains(&initial.uuid().to_string())
    );
}

#[derive(Clone, Copy)]
enum Publish {
    Direct,
    Spawned,
    Foreign,
}

struct Harness {
    fx: Fixture,
    kind: JobKind,
    household: HouseholdId,
    foreign_household: HouseholdId,
    audit: Recorder,
    subs: Subscriptions,
    derived_slot: Arc<Mutex<Option<EventId>>>,
    foreign_event: Arc<Mutex<Option<EventId>>>,
    foreign_job: Arc<Mutex<Option<JobId>>>,
}

async fn harness() -> Harness {
    harness_with(Publish::Direct).await
}

async fn harness_with(mode: Publish) -> Harness {
    let db_slot = Arc::new(OnceLock::<Db>::new());
    let foreign_household_slot = Arc::new(OnceLock::<HouseholdId>::new());
    let jobs_slot = Arc::new(OnceLock::<stube_jobs::ModuleJobs>::new());
    let derived_slot = Arc::new(Mutex::new(None::<EventId>));
    let foreign_event = Arc::new(Mutex::new(None::<EventId>));
    let foreign_job = Arc::new(Mutex::new(None::<JobId>));
    let handler_db = Arc::clone(&db_slot);
    let handler_foreign_household = Arc::clone(&foreign_household_slot);
    let handler_jobs = Arc::clone(&jobs_slot);
    let handler_derived = Arc::clone(&derived_slot);
    let handler_foreign_event = Arc::clone(&foreign_event);
    let handler_foreign_job = Arc::clone(&foreign_job);
    let handler = FnHandler(
        move |ctx: JobCtx, _: String| -> BoxFuture<'static, JobOutcome> {
            let db = handler_db.get().unwrap().clone();
            let derived_slot = Arc::clone(&handler_derived);
            let foreign_event = Arc::clone(&handler_foreign_event);
            let foreign_job = Arc::clone(&handler_foreign_job);
            let jobs = handler_jobs.get().unwrap().clone();
            let foreign_household = *handler_foreign_household.get().unwrap();
            Box::pin(async move {
                if ctx.attempt() == 1 {
                    return JobOutcome::Retry {
                        after: Some(Duration::ZERO),
                        code: ErrorCode::PAYLOAD_INVALID,
                    };
                }
                let id = match mode {
                    Publish::Direct => update(db, ctx.scope()).await,
                    Publish::Spawned => {
                        let scope = ctx.scope();
                        tokio::spawn(async move { update(db, scope).await })
                            .await
                            .unwrap()
                    }
                    Publish::Foreign => {
                        let Some(id) = update(db.clone(), ctx.scope()).await else {
                            return JobOutcome::Permanent {
                                code: ErrorCode::PAYLOAD_INVALID,
                            };
                        };
                        let scope = TxScope::for_job(foreign_household, "workflows.foreign");
                        let Some((event, job)) = update_foreign(db, scope, &jobs).await else {
                            return JobOutcome::Permanent {
                                code: ErrorCode::PAYLOAD_INVALID,
                            };
                        };
                        *foreign_event.lock().unwrap() = Some(event);
                        *foreign_job.lock().unwrap() = Some(job);
                        Some(id)
                    }
                };
                let Some(id) = id else {
                    return JobOutcome::Permanent {
                        code: ErrorCode::PAYLOAD_INVALID,
                    };
                };
                *derived_slot.lock().unwrap() = Some(id);
                JobOutcome::Done
            })
        },
    );
    let kind = JobKind::new(KIND, Arc::new(handler)).queue(QUEUE);
    let mut registry = KindRegistry::default();
    registry.register("workflows", kind.clone());
    registry.register(
        "workflows",
        JobKind::new(RELAY, Arc::new(Done)).queue(QUEUE),
    );
    let jobs = stube_jobs::ModuleJobs::new("workflows", Arc::new(registry.clone()));
    jobs_slot.set(jobs).unwrap();
    let fx = Fixture::from_registry(5, registry).await;
    db_slot.set(fx.db().clone()).unwrap();
    let household = fx.household("A").await;
    let foreign_household = fx.household("B").await;
    foreign_household_slot.set(foreign_household).unwrap();
    let audit = Recorder::new();
    let opted = EventSubscriber::new(
        "workflows.records",
        [UPDATED],
        Arc::new(EnqueueOnRecord(fx.jobs("workflows"), KIND)),
    )
    .record_matches();
    let ordinary = EventSubscriber::new("workflows.audit", [UPDATED], Arc::new(audit.clone()));
    let mut subs = Subscriptions::new();
    subs.register("workflows", opted).unwrap();
    subs.register("workflows", ordinary).unwrap();
    register(&fx, &subs).await;
    Harness {
        fx,
        kind,
        household,
        foreign_household,
        audit,
        subs,
        derived_slot,
        foreign_event,
        foreign_job,
    }
}

async fn start_job(fx: &Fixture, subs: &Subscriptions, household: HouseholdId) -> (EventId, JobId) {
    let initial = update(fx.db().clone(), Some(TxScope::for_job(household, "test")))
        .await
        .unwrap();
    sequence_all(fx).await;
    route_all(fx, subs).await;
    deliver_all(fx, subs).await;
    assert_eq!(parent(fx, ParentTable::Events, initial.uuid()).await, None);
    let jobs = fx.jobs_in_db().await;
    assert_eq!(jobs.len(), 1, "ordinary event did not start one job");
    let job = JobId::from_uuid(jobs[0].0).unwrap();
    (initial, job)
}

#[tokio::test]
async fn automation_parent_stops_chain() {
    let _guard = SERIAL.lock().await;
    let Harness {
        fx,
        kind,
        household,
        audit,
        mut subs,
        derived_slot,
        ..
    } = harness().await;

    let initial = update(fx.db().clone(), Some(TxScope::for_job(household, "test")))
        .await
        .unwrap();
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;
    let relay = EventSubscriber::new(
        "workflows.relay",
        [UPDATED],
        Arc::new(EnqueueOnRecord(fx.jobs("workflows"), RELAY)),
    );
    subs.register("workflows", relay).unwrap();
    register(&fx, &subs).await;
    assert_eq!(parent(&fx, ParentTable::Events, initial.uuid()).await, None);
    let jobs = fx.jobs_in_db().await;
    assert_eq!(jobs.len(), 1, "ordinary event did not start one job");
    let job = JobId::from_uuid(jobs[0].0).unwrap();
    assert_eq!(job_kind(&fx, job.uuid()).await, KIND);
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );

    assert_eq!(run_once(&fx, &kind).await, (job, 1));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("scheduled", 1));
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );
    assert_eq!(run_once(&fx, &kind).await, (job, 2));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("succeeded", 2));
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );
    let derived = derived_slot.lock().unwrap().unwrap();
    assert_eq!(
        parent(&fx, ParentTable::Events, derived.uuid()).await,
        Some(initial.uuid())
    );

    let before = lane(&fx, "workflows.records", household).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;
    let after = lane(&fx, "workflows.records", household).await;
    assert_eq!(after.0, after.1, "opted-in cursor did not advance");
    assert!(after.0 > before.0, "cursor did not pass derived event");
    let jobs = fx.jobs_in_db().await;
    assert_eq!(jobs.len(), 2, "second automation job");
    let relay = jobs.iter().find(|(id, _)| *id != job.uuid()).unwrap().0;
    assert_eq!(job_kind(&fx, relay).await, RELAY);
    assert_eq!(
        parent(&fx, ParentTable::Jobs, relay).await,
        Some(initial.uuid())
    );
    assert_eq!(audit.types_seen(), [UPDATED, UPDATED]);
    let envelopes = audit.envelopes.lock().unwrap().clone();
    assert_public_envelopes(&envelopes, derived, initial);

    let fake = Uuid::now_v7();
    let request = EnqueueRequest::new(KIND, json!({"automation_parent": fake}).to_string());
    let mut tx = fx.tx("workflows", household).await;
    let jobs = fx.jobs("workflows");
    let unrelated = jobs.enqueue(&mut tx, request).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(parent(&fx, ParentTable::Jobs, unrelated.uuid()).await, None);
    assert_eq!(fx.jobs_in_db().await.len(), 3);
}

#[tokio::test]
async fn spawned_job_scope_keeps_parent() {
    let _guard = SERIAL.lock().await;
    let Harness {
        fx,
        kind,
        household,
        subs,
        derived_slot,
        ..
    } = harness_with(Publish::Spawned).await;
    let (initial, job) = start_job(&fx, &subs, household).await;
    assert_eq!(job_kind(&fx, job.uuid()).await, KIND);
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );

    assert_eq!(run_once(&fx, &kind).await, (job, 1));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("scheduled", 1));
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );
    assert_eq!(run_once(&fx, &kind).await, (job, 2));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("succeeded", 2));
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );

    let derived = derived_slot.lock().unwrap().unwrap();
    assert_eq!(
        parent(&fx, ParentTable::Events, derived.uuid()).await,
        Some(initial.uuid()),
        "spawned job scope lost the automation parent"
    );
}

#[tokio::test]
async fn foreign_transaction_never_inherits_parent() {
    let _guard = SERIAL.lock().await;
    let Harness {
        fx,
        kind,
        household,
        foreign_household,
        subs,
        derived_slot,
        foreign_event,
        foreign_job,
        ..
    } = harness_with(Publish::Foreign).await;
    assert_ne!(foreign_household, household);
    let (initial, job) = start_job(&fx, &subs, household).await;
    assert_eq!(
        parent(&fx, ParentTable::Jobs, job.uuid()).await,
        Some(initial.uuid())
    );

    assert_eq!(run_once(&fx, &kind).await, (job, 1));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("scheduled", 1));
    assert_eq!(run_once(&fx, &kind).await, (job, 2));
    let (state, attempt, _) = fx.job(job).await;
    assert_eq!((state.as_str(), attempt), ("succeeded", 2));

    let derived = derived_slot.lock().unwrap().unwrap();
    assert_eq!(
        parent(&fx, ParentTable::Events, derived.uuid()).await,
        Some(initial.uuid())
    );
    let foreign_event = foreign_event.lock().unwrap().unwrap();
    let foreign_job = foreign_job.lock().unwrap().unwrap();
    assert_eq!(job_kind(&fx, foreign_job.uuid()).await, KIND);
    assert_eq!(
        parent(&fx, ParentTable::Events, foreign_event.uuid()).await,
        None,
        "foreign event inherited the marked household's parent"
    );
    assert_eq!(
        parent(&fx, ParentTable::Jobs, foreign_job.uuid()).await,
        None,
        "foreign job inherited the marked household's parent"
    );
}
