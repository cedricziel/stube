//! Host-stamped automation causation across Jobs, retry and the outbox (G8).

use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use super::{Recorder, SERIAL, deliver_all, lane, register, route_all, sequence_all};
use crate::common::{Done, Fixture, FnHandler};
use serde_json::json;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::events::{DEAD_LETTERED, ModuleEvents, next_after};
use stube_jobs::metrics::JobMetrics;
use stube_jobs::queue::claim;
use stube_jobs::reaper::reap;
use stube_jobs::runner::{Running, record, run_claimed};
use stube_jobs::subscriptions::Subscriptions;
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventId, EventSubscriber, Events, NewEvent,
};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobId, JobKind, JobOutcome, Jobs};
use stube_sdk::pattern::TypePattern;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{BoxFuture, GlobalId, HouseholdId};
use uuid::Uuid;

const UPDATED: &str = "dev.stube.records.record.updated";
const KIND: &str = "workflows.followup";
const RELAY: &str = "workflows.relay";
const QUEUE: &str = "workflows";
const EVENT_DATA: &str = r#"{"automation_parent":null,"parent_event_id":null,"revision":2}"#;
const JOB_DATA: &str = r#"{"automation_parent":null,"parent_event_id":null}"#;
const PERMANENT: JobOutcome = JobOutcome::Permanent {
    code: ErrorCode::PAYLOAD_INVALID,
};

fn subject() -> GlobalId {
    format!("stube:tables:record:{}", Uuid::now_v7())
        .parse()
        .unwrap()
}

async fn publish_update(tx: &mut HouseholdTx) -> Option<EventId> {
    let event = NewEvent::new(UPDATED, subject(), EVENT_DATA);
    ModuleEvents::records().publish(tx, event).await.ok()
}

async fn update(db: Db, scope: Option<TxScope>) -> Option<EventId> {
    let scope = scope?;
    let source = ModuleTxSource::new(db, "records").ok()?;
    let mut tx = source.begin(&scope).await.ok()?;
    let id = publish_update(&mut tx).await?;
    tx.commit().await.ok()?;
    Some(id)
}

async fn update_foreign(db: Db, scope: TxScope, jobs: &ModuleJobs) -> Option<(EventId, JobId)> {
    let source = ModuleTxSource::new(db, "records").ok()?;
    let mut tx = source.begin(&scope).await.ok()?;
    let id = publish_update(&mut tx).await?;
    let request = EnqueueRequest::new(KIND, r#"{"scope":"foreign"}"#);
    let job = jobs.enqueue(&mut tx, request).await.ok()?;
    tx.commit().await.ok()?;
    Some((id, job))
}

#[derive(Clone, Copy)]
enum Table {
    Events,
    Jobs,
}

struct EnqueueOnRecord(ModuleJobs, &'static str);

impl EventHandler for EnqueueOnRecord {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let household = tx.household_tx().ok_or(ErrorCode::PAYLOAD_INVALID)?;
            let request = EnqueueRequest::new(self.1, JOB_DATA);
            self.0
                .enqueue(household, request)
                .await
                .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
            Ok(())
        })
    }
}

struct ReopenOnRecord(ModuleJobs, &'static str, Db);

impl EventHandler for ReopenOnRecord {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        _: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let scope = tx
                .household_scope()
                .cloned()
                .ok_or(ErrorCode::PAYLOAD_INVALID)?;
            let source = ModuleTxSource::new(self.2.clone(), "workflows")
                .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
            let mut reopened = source
                .begin(&scope)
                .await
                .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
            self.0
                .enqueue(&mut reopened, EnqueueRequest::new(self.1, JOB_DATA))
                .await
                .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
            reopened
                .commit()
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
    let mut tx = fx.db().instance_tx().await.unwrap();
    let claimed = claim(&mut tx, QUEUE, &registry, 1).await.unwrap().remove(0);
    tx.commit().await.unwrap();
    let expected = (claimed.id, claimed.attempt);
    let running = Arc::new(Running::default());
    let cancelled = running.begin(claimed.claim_token);
    run_claimed(
        fx.db().clone(),
        Arc::new(registry),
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

async fn dead_letter(fx: &Fixture, job: JobId) -> (Option<Uuid>, serde_json::Value) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row: (Option<Uuid>, serde_json::Value) = sqlx::query_as(
        "SELECT automation_parent, envelope FROM core.events WHERE type = $1 AND subject = $2",
    )
    .bind(DEAD_LETTERED)
    .bind(job.to_string())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

fn assert_dead_letter(parent: Uuid, event: &(Option<Uuid>, serde_json::Value)) {
    assert_eq!(event.0, Some(parent));
    let envelope = &event.1;
    let parent = parent.to_string();
    assert!(envelope.get("automation_parent").is_none(), "{envelope}");
    assert!(envelope.get("parent_event_id").is_none(), "{envelope}");
    assert_ne!(envelope["id"], parent);
    assert_ne!(envelope["subject"], parent);
    assert!(!envelope.to_string().contains(&parent), "{envelope}");
}

#[derive(Clone, Copy)]
enum Publish {
    Direct,
    Spawned,
    Foreign,
}

#[derive(Default)]
struct Seen {
    derived: Option<EventId>,
    foreign_event: Option<EventId>,
    foreign_job: Option<JobId>,
}

struct Harness {
    fx: Fixture,
    kind: JobKind,
    household: HouseholdId,
    foreign_household: HouseholdId,
    audit: Recorder,
    subs: Subscriptions,
    seen: Arc<Mutex<Seen>>,
}

async fn harness_with(mode: Publish) -> Harness {
    let mut fx = Fixture::new().await;
    let household = fx.household("A").await;
    let foreign_household = fx.household("B").await;
    let seen = Arc::new(Mutex::new(Seen::default()));
    let jobs_slot = Arc::new(OnceLock::<ModuleJobs>::new());
    let db = fx.db().clone();
    let handler_seen = Arc::clone(&seen);
    let handler_jobs = Arc::clone(&jobs_slot);
    let handler = FnHandler(
        move |ctx: JobCtx, _: String| -> BoxFuture<'static, JobOutcome> {
            let db = db.clone();
            let jobs = handler_jobs.get().unwrap().clone();
            let seen = Arc::clone(&handler_seen);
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
                            return PERMANENT;
                        };
                        let scope = TxScope::for_job(foreign_household, "workflows.foreign");
                        let Some((event, job)) = update_foreign(db, scope, &jobs).await else {
                            return PERMANENT;
                        };
                        let mut seen = seen.lock().unwrap();
                        (seen.foreign_event, seen.foreign_job) = (Some(event), Some(job));
                        Some(id)
                    }
                };
                let Some(id) = id else {
                    return PERMANENT;
                };
                seen.lock().unwrap().derived = Some(id);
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
    fx.registry = Arc::new(registry);
    let jobs = fx.jobs("workflows");
    jobs_slot.set(jobs.clone()).unwrap();
    let audit = Recorder::new();
    let opted = EventSubscriber::new(
        "workflows.records",
        [UPDATED],
        Arc::new(EnqueueOnRecord(jobs, KIND)),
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
        seen,
    }
}

impl Harness {
    async fn parent(&self, table: Table, id: Uuid) -> Option<Uuid> {
        let sql = match table {
            Table::Events => "SELECT automation_parent FROM core.events WHERE id = $1",
            Table::Jobs => "SELECT automation_parent FROM core.jobs WHERE id = $1",
        };
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        sqlx::query_scalar(sql)
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    async fn job_kind(&self, id: Uuid) -> String {
        let mut tx = self.fx.db().instance_tx().await.unwrap();
        let kind = sqlx::query_scalar("SELECT kind FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        kind
    }

    async fn start_job(&self) -> (EventId, JobId) {
        let initial = update(
            self.fx.db().clone(),
            Some(TxScope::for_job(self.household, "test")),
        )
        .await
        .unwrap();
        sequence_all(&self.fx).await;
        route_all(&self.fx, &self.subs).await;
        deliver_all(&self.fx, &self.subs).await;
        assert_eq!(self.parent(Table::Events, initial.uuid()).await, None);
        let jobs = self.fx.jobs_in_db().await;
        assert_eq!(jobs.len(), 1, "ordinary event did not start one job");
        let job = JobId::from_uuid(jobs[0].0).unwrap();
        assert_eq!(self.job_kind(job.uuid()).await, KIND);
        let parent = self.parent(Table::Jobs, job.uuid()).await;
        assert_eq!(parent, Some(initial.uuid()));
        (initial, job)
    }

    async fn retry_to_success(&self, job: JobId, initial: EventId) {
        for (attempt, state) in [(1, "scheduled"), (2, "succeeded")] {
            assert_eq!(run_once(&self.fx, &self.kind).await, (job, attempt));
            let (actual_state, actual_attempt, _) = self.fx.job(job).await;
            assert_eq!((actual_state.as_str(), actual_attempt), (state, attempt));
            let parent = self.parent(Table::Jobs, job.uuid()).await;
            assert_eq!(parent, Some(initial.uuid()));
        }
    }

    async fn derived(&self, initial: EventId, message: &str) -> EventId {
        let derived = self.seen.lock().unwrap().derived.unwrap();
        let parent = self.parent(Table::Events, derived.uuid()).await;
        assert_eq!(parent, Some(initial.uuid()), "{message}");
        derived
    }
}

#[tokio::test]
async fn automation_parent_stops_chain() {
    let _guard = SERIAL.lock().await;
    let mut h = harness_with(Publish::Direct).await;
    let (initial, job) = h.start_job().await;
    let relay = EventSubscriber::new(
        "workflows.relay",
        [UPDATED],
        Arc::new(ReopenOnRecord(
            h.fx.jobs("workflows"),
            RELAY,
            h.fx.db().clone(),
        )),
    );
    h.subs.register("workflows", relay).unwrap();
    register(&h.fx, &h.subs).await;

    h.retry_to_success(job, initial).await;
    let derived = h.derived(initial, "derived event lost parent").await;

    let before = lane(&h.fx, "workflows.records", h.household).await;
    sequence_all(&h.fx).await;
    let stored = {
        let pattern = [TypePattern::parse(UPDATED).unwrap()];
        let mut tx = h.fx.db().instance_tx().await.unwrap();
        let first = next_after(tx.conn(), h.household, 0, &pattern, i64::MAX)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.id, initial);
        let stored = next_after(tx.conn(), h.household, first.position, &pattern, i64::MAX)
            .await
            .unwrap()
            .unwrap();
        tx.commit().await.unwrap();
        stored
    };
    assert_eq!(stored.id, derived);
    assert_ne!(initial.uuid(), stored.id.uuid());
    assert!(
        !stored
            .subject
            .to_string()
            .contains(&initial.uuid().to_string())
    );
    let stored_debug = format!("{stored:?}");
    assert!(
        !stored_debug.contains(&initial.uuid().to_string()),
        "{stored_debug}"
    );
    route_all(&h.fx, &h.subs).await;
    deliver_all(&h.fx, &h.subs).await;
    let after = lane(&h.fx, "workflows.records", h.household).await;
    assert_eq!(after.0, after.1, "opted-in cursor did not advance");
    assert!(after.0 > before.0, "cursor did not pass derived event");
    let jobs = h.fx.jobs_in_db().await;
    assert_eq!(jobs.len(), 2, "second automation job");
    let relay = jobs.iter().find(|(id, _)| *id != job.uuid()).unwrap().0;
    assert_eq!(h.job_kind(relay).await, RELAY);
    assert_eq!(h.parent(Table::Jobs, relay).await, Some(initial.uuid()));
    assert_eq!(h.audit.types_seen(), [UPDATED, UPDATED]);
    let envelopes = h.audit.envelopes.lock().unwrap().clone();
    assert_public_envelopes(&envelopes, derived, initial);

    let fake = Uuid::now_v7();
    let request = EnqueueRequest::new(KIND, json!({"automation_parent": fake}).to_string());
    let mut tx = h.fx.tx("workflows", h.household).await;
    let jobs = h.fx.jobs("workflows");
    let unrelated = jobs.enqueue(&mut tx, request).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(h.parent(Table::Jobs, unrelated.uuid()).await, None);
    assert_eq!(h.fx.jobs_in_db().await.len(), 3);
}

#[tokio::test]
async fn terminal_failure_dead_letter_keeps_parent_redacted() {
    let _guard = SERIAL.lock().await;
    let h = harness_with(Publish::Direct).await;
    let (initial, job) = h.start_job().await;
    assert_ne!(initial.uuid(), job.uuid());
    h.fx.promote().await;
    let claimed = h.fx.claim(QUEUE, 1).await.remove(0);
    assert_eq!(claimed.id, job);
    assert_eq!(claimed.automation_parent, Some(initial.uuid()));
    assert_ne!(claimed.automation_parent, Some(claimed.id.uuid()));
    let claimed_debug = format!("{claimed:?}");
    assert!(
        !claimed_debug.contains(&initial.uuid().to_string()),
        "{claimed_debug}"
    );

    let state = record(h.fx.db(), &claimed, &PERMANENT).await.unwrap();
    assert_eq!(state.as_deref(), Some("dead"));
    assert_dead_letter(initial.uuid(), &dead_letter(&h.fx, job).await);
}

#[tokio::test]
async fn reaped_final_lease_dead_letter_keeps_parent_redacted() {
    let _guard = SERIAL.lock().await;
    let h = harness_with(Publish::Direct).await;
    let (initial, job) = h.start_job().await;
    let mut tx = h.fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET max_attempts = 1 WHERE id = $1")
        .bind(job.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    h.fx.promote().await;
    let claimed = h.fx.claim(QUEUE, 1).await.remove(0);
    assert_eq!(
        (claimed.id, claimed.attempt, claimed.max_attempts),
        (job, 1, 1)
    );
    assert_eq!(claimed.automation_parent, Some(initial.uuid()));
    let mut tx = h.fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET lease_expires_at = now() - interval '10 seconds' WHERE id = $1",
    )
    .bind(job.uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(reap(h.fx.db(), &JobMetrics::default()).await.unwrap(), 1);
    assert_eq!(h.fx.job(job).await.0, "dead");
    assert_dead_letter(initial.uuid(), &dead_letter(&h.fx, job).await);
}

#[tokio::test]
async fn spawned_job_scope_keeps_parent() {
    let _guard = SERIAL.lock().await;
    let h = harness_with(Publish::Spawned).await;
    let (initial, job) = h.start_job().await;
    h.retry_to_success(job, initial).await;
    let _ = h.derived(initial, "spawned scope lost parent").await;
}

#[tokio::test]
async fn foreign_transaction_never_inherits_parent() {
    let _guard = SERIAL.lock().await;
    let h = harness_with(Publish::Foreign).await;
    assert_ne!(h.foreign_household, h.household);
    let (initial, job) = h.start_job().await;
    h.retry_to_success(job, initial).await;
    let _ = h.derived(initial, "derived event lost parent").await;
    let (foreign_event, foreign_job) = {
        let seen = h.seen.lock().unwrap();
        (seen.foreign_event.unwrap(), seen.foreign_job.unwrap())
    };
    assert_eq!(h.job_kind(foreign_job.uuid()).await, KIND);
    let event_parent = h.parent(Table::Events, foreign_event.uuid()).await;
    assert_eq!(event_parent, None, "foreign event inherited a parent");
    let job_parent = h.parent(Table::Jobs, foreign_job.uuid()).await;
    assert_eq!(job_parent, None, "foreign job inherited a parent");
}
