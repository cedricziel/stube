//! Snapshot backfill lane startup integration tests.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{Done, Fixture, finished_or_blocked, lock_module, turn_off_and_commit};
use serde_json::Value;
use stube_jobs::KindRegistry;
use stube_jobs::backfill::{
    BackfillResult, BackfillWorker, KIND, SnapshotPager, on_lifecycle, start, start_for_new_lanes,
};
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::sequencer::sequence;
use stube_jobs::subscriptions::{
    Subscriptions, register_subscriptions, route_with_backfill, run_router,
};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventId, EventSubscriber, EventType, Events, NewEvent,
};
use stube_sdk::jobs::{
    ErrorCode, JobControl, JobCtx, JobError, JobHandler, JobId, JobKind, JobOutcome,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Actor, BoxFuture, CORE_ID, GlobalId, HouseholdId, SnapshotPage, SnapshotRecord};
use time::OffsetDateTime;
use uuid::Uuid;

const MODULE_ENABLED: &str = "dev.stube.core.module.enabled";

#[derive(Clone, Default)]
struct Ignore(Arc<Mutex<Vec<EventEnvelope>>>);

impl EventHandler for Ignore {
    fn handle<'a>(
        &'a self,
        _tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            self.0.lock().unwrap().push(event.clone());
            Ok(())
        })
    }
}

struct OnePage(Vec<GlobalId>);

impl SnapshotPager for OnePage {
    fn page<'a>(
        &'a self,
        _module: &'a str,
        _prefix: &'a str,
        _tx: &'a mut HouseholdTx,
        _after: Option<&'a str>,
        _limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, stube_sdk::Problem>> {
        Box::pin(async move {
            Ok(SnapshotPage::new(
                self.0
                    .iter()
                    .cloned()
                    .map(|subject| {
                        SnapshotRecord::new(
                            subject,
                            serde_json::json!({"name":"snapshot"}),
                            OffsetDateTime::now_utc(),
                        )
                        .with_subject_version(Some(9))
                    })
                    .collect(),
                None,
            ))
        })
    }
}

type RecordedSnapshot = (EventEnvelope, Option<(String, HouseholdId)>);

#[derive(Clone, Default)]
struct ScopeRecorder(Arc<Mutex<Vec<RecordedSnapshot>>>);

impl EventHandler for ScopeRecorder {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let scope = tx.household_scope().map(|scope| {
                let event = match scope.actor() {
                    Actor::Event(event) => event.as_str().to_owned(),
                    _ => "wrong-actor".to_owned(),
                };
                (event, scope.household())
            });
            self.0.lock().unwrap().push((event.clone(), scope));
            Ok(())
        })
    }
}

struct ResumePage(Arc<Mutex<Vec<Option<String>>>>);

impl SnapshotPager for ResumePage {
    fn page<'a>(
        &'a self,
        _module: &'a str,
        _prefix: &'a str,
        _tx: &'a mut HouseholdTx,
        after: Option<&'a str>,
        _limit: u32,
    ) -> BoxFuture<'a, Result<SnapshotPage, stube_sdk::Problem>> {
        self.0.lock().unwrap().push(after.map(str::to_owned));
        Box::pin(async { Ok(SnapshotPage::new(Vec::new(), None)) })
    }
}

fn registry() -> KindRegistry {
    let mut registry = KindRegistry::default();
    registry.register(CORE_ID, JobKind::new(KIND, Arc::new(Done)));
    registry
}

fn backfill_subscriptions() -> Subscriptions {
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                Arc::new(Ignore::default()),
            )
            .backfill(),
        )
        .unwrap();
    subscriptions
}

fn source_events() -> Arc<EventTypes> {
    let mut types = EventTypes::default();
    types.register("files", EventType::new("dev.stube.files.file.created"));
    types.register(CORE_ID, EventType::new(MODULE_ENABLED));
    Arc::new(types)
}

async fn publish_existing_file(fx: &Fixture, household: HouseholdId) {
    let events = ModuleEvents::new("files", source_events());
    let subject = format!("stube:files:file:{}", Uuid::now_v7())
        .parse()
        .unwrap();
    let mut tx = fx.tx("files", household).await;
    let event_id = events
        .publish(
            &mut tx,
            NewEvent::new("dev.stube.files.file.created", subject, "{}"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sequence_until_positioned(fx, event_id).await;
}

async fn publish_module_enabled(fx: &Fixture, household: HouseholdId) {
    let events = ModuleEvents::new(CORE_ID, source_events());
    let subject = format!("stube:core:household:{}", household.uuid())
        .parse()
        .unwrap();
    let mut tx = fx.tx(CORE_ID, household).await;
    let event_id = events
        .publish(
            &mut tx,
            NewEvent::new(MODULE_ENABLED, subject, r#"{"module":"files"}"#),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sequence_until_positioned(fx, event_id).await;
}

async fn sequence_until_positioned(fx: &Fixture, event_id: EventId) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut sequencing = fx.db().instance_tx().await.unwrap();
        sequence(&mut sequencing).await.unwrap();
        sequencing.commit().await.unwrap();

        let mut tx = fx.db().instance_tx().await.unwrap();
        let positions: Option<(Option<i64>, Option<i64>)> =
            sqlx::query_as("SELECT position, household_position FROM core.events WHERE id = $1")
                .bind(event_id)
                .fetch_optional(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        if matches!(positions, Some((Some(_), Some(_)))) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "event {event_id} was not sequenced; last positions: {positions:?}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn wait_for_pending_backfill(
    fx: &Fixture,
    subscriptions: Arc<Subscriptions>,
    household: HouseholdId,
) -> Result<(), String> {
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let router = tokio::spawn(run_router(
        fx.db().clone(),
        Arc::clone(&subscriptions),
        Arc::clone(&fx.registry),
        Duration::from_millis(10),
        Duration::from_secs(60),
        stopped,
    ));
    let deadline = Instant::now() + Duration::from_secs(5);
    let scheduled = loop {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let state: Option<String> = sqlx::query_scalar(
            "SELECT backfill_state FROM core.event_lanes \
             WHERE subscriber = 'files.indexer' AND household_id = $1",
        )
        .bind(household)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if state.as_deref() == Some("pending") {
            break true;
        }
        if Instant::now() >= deadline {
            break false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    stop.send_replace(true);
    let _ = router.await;
    if scheduled {
        return Ok(());
    }
    Err(backfill_route_diagnostics(fx, &subscriptions, household).await)
}

async fn backfill_route_diagnostics(
    fx: &Fixture,
    subscriptions: &Subscriptions,
    household: HouseholdId,
) -> String {
    let before = backfill_diagnostic_snapshot(fx, household).await;
    let Some(subscriber) = subscriptions.get("files.indexer") else {
        return format!("subscriber files.indexer is missing; before=({before})");
    };
    let mut route_tx = fx.db().instance_tx().await.unwrap();
    let route_result = route_with_backfill(&mut route_tx, &fx.registry, subscriber, &[]).await;
    let rollback_result = route_tx.rollback().await;
    let after = backfill_diagnostic_snapshot(fx, household).await;
    format!(
        "one-shot route_with_backfill result={route_result:?}; explicit rollback={rollback_result:?}; before=({before}); after=({after})"
    )
}

async fn backfill_diagnostic_snapshot(fx: &Fixture, household: HouseholdId) -> String {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let scanned: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('subscriber', subscriber, 'scanned', scanned) \
         FROM core.event_subscriptions WHERE subscriber = 'files.indexer'",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let events: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('position', position, \
           'household_position', household_position, 'household_id', household_id, \
           'type', type, 'data', envelope -> 'data') \
         FROM core.events WHERE household_id = $1 \
           AND type = 'dev.stube.core.module.enabled' ORDER BY position",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let lane: Option<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('position', position, 'target', target, \
           'backfill_state', backfill_state, 'backfill_generation', backfill_generation, \
           'backfill_from', backfill_from, 'backfill_cursor', backfill_cursor) \
         FROM core.event_lanes WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    let jobs: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('kind', kind, 'state', state::text, 'payload', payload) \
         FROM core.jobs WHERE kind = 'core.event-backfill' \
           AND payload ->> 'subscriber' = 'files.indexer' \
           AND payload ->> 'household' = $1 ORDER BY created_at, id",
    )
    .bind(household.to_string())
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    format!("subscriptions={scanned:?}; enable_events={events:?}; lane={lane:?}; jobs={jobs:?}")
}

async fn wait_for_blocked_backfill_completion(fx: &Fixture, blocker_pid: i32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity a \
             WHERE $1 = ANY(pg_blocking_pids(a.pid)) \
               AND a.query LIKE '%UPDATE core.event_lanes SET backfill_state = ''none''%')",
        )
        .bind(blocker_pid)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if blocked {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "older backfill did not reach its completion update"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn wait_for_blocked_backfill_page(fx: &Fixture, blocker_pid: i32) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity a \
             WHERE $1 = ANY(pg_blocking_pids(a.pid)) \
               AND a.query LIKE '%SELECT backfill_state, backfill_generation FROM core.event_lanes%')",
        )
        .bind(blocker_pid)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if blocked {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "older backfill did not reach its page fence"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

struct NeverCancelled;

impl JobControl for NeverCancelled {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _tx: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn new_backfill_subscriber_creates_lanes_for_enabled_households() {
    let fx = Fixture::from_registry(5, registry()).await;
    fx.household("a").await;
    fx.household("b").await;
    let subscriber = backfill_subscriptions()
        .get("files.indexer")
        .unwrap()
        .clone();
    let subscriptions = backfill_subscriptions();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();

    let started = start_for_new_lanes(&mut tx, &fx.registry, &subscriber, &[])
        .await
        .unwrap();
    let pending: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND backfill_state = 'pending'",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(started, 2);
    assert_eq!(pending, 2);
}

#[tokio::test]
async fn router_schedules_initial_backfill_for_subscriber_registered_at_head() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    publish_existing_file(&fx, household).await;
    let subscriptions = Arc::new(backfill_subscriptions());
    let scheduled = wait_for_pending_backfill(&fx, subscriptions, household).await;
    assert!(
        scheduled.is_ok(),
        "router did not schedule the initial snapshot backfill: {}",
        scheduled.unwrap_err()
    );
    let mut tx = fx.db().instance_tx().await.unwrap();
    let (position, scanned): (i64, i64) = sqlx::query_as(
        "SELECT l.position, s.scanned FROM core.event_lanes l \
         JOIN core.event_subscriptions s USING (subscriber) \
         WHERE l.subscriber = 'files.indexer' AND l.household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        position, scanned,
        "subscriber was not registered at the current head"
    );

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET backfill_state = 'none', backfill_from = NULL, \
           backfill_cursor = NULL WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE core.event_subscriptions SET last_seen_at = now() - interval '2 hours' \
         WHERE subscriber = 'files.indexer'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let subscriptions = Arc::new(backfill_subscriptions());
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let router = tokio::spawn(run_router(
        fx.db().clone(),
        subscriptions,
        Arc::clone(&fx.registry),
        Duration::from_millis(10),
        Duration::from_secs(60),
        stopped,
    ));
    let mut refreshed = false;
    for _ in 0..100 {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let fresh: bool = sqlx::query_scalar(
            "SELECT last_seen_at > now() - interval '1 minute' \
             FROM core.event_subscriptions WHERE subscriber = 'files.indexer'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if fresh {
            refreshed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    stop.send_replace(true);
    let _ = router.await;
    assert!(
        refreshed,
        "restarted router did not refresh its subscription"
    );
    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        state, "none",
        "router restart restarted a completed snapshot"
    );
}

#[tokio::test]
async fn router_schedules_backfill_when_it_scans_module_enabled() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = Arc::new(backfill_subscriptions());
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
           (subscriber, household_id, position, target, backfill_state) \
         VALUES ('files.indexer', $1, 0, 0, 'none')",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    publish_module_enabled(&fx, household).await;

    let scheduled = wait_for_pending_backfill(&fx, subscriptions, household).await;
    assert!(
        scheduled.is_ok(),
        "router did not schedule backfill for module.enabled: {}",
        scheduled.unwrap_err()
    );
}

#[tokio::test]
async fn module_reenabled_starts_backfill() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(
        on_lifecycle(
            fx.db(),
            &fx.registry,
            &subscriber,
            "dev.stube.core.module.enabled",
            Some("files"),
            household,
            &[],
        )
        .await
        .unwrap()
    );

    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
}

#[tokio::test]
async fn own_module_purged_starts_backfill() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert!(
        on_lifecycle(
            fx.db(),
            &fx.registry,
            &subscriber,
            "dev.stube.core.module.purged",
            Some("files"),
            household,
            &[],
        )
        .await
        .unwrap()
    );

    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
}

#[tokio::test]
async fn concurrent_backfill_deduplicated() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    assert!(
        start(&mut tx, &fx.registry, &subscriber, household, &[])
            .await
            .unwrap()
    );
    assert!(
        start(&mut tx, &fx.registry, &subscriber, household, &[])
            .await
            .unwrap()
    );
    let jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE kind = 'core.event-backfill' \
         AND dedup_key = $1 AND state IN ('pending', 'scheduled')",
    )
    .bind(stube_jobs::backfill::dedup_key("files.indexer", household))
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(jobs, 1);
}

#[tokio::test]
async fn restart_resets_adopted_backfill_job_retry_state() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut setup = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut setup, &subscriptions)
        .await
        .unwrap();
    start(&mut setup, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    let job: JobId = sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE kind = 'core.event-backfill' AND dedup_key = $1",
    )
    .bind(stube_jobs::backfill::dedup_key("files.indexer", household))
    .fetch_one(setup.conn())
    .await
    .unwrap();
    setup.commit().await.unwrap();

    let mut retry = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET attempt = 9, run_at = now() + interval '1 hour', \
           error_code = 'backfill-failed' WHERE id = $1",
    )
    .bind(job)
    .execute(retry.conn())
    .await
    .unwrap();
    retry.commit().await.unwrap();

    let mut restart = fx.db().instance_tx().await.unwrap();
    start(&mut restart, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    restart.commit().await.unwrap();

    let mut inspect = fx.db().instance_tx().await.unwrap();
    let state: (i64, i32, bool, Option<String>, String) = sqlx::query_as(
        "SELECT (payload->>'generation')::bigint, attempt, run_at <= now(), \
           error_code, state::text FROM core.jobs WHERE id = $1",
    )
    .bind(job)
    .fetch_one(inspect.conn())
    .await
    .unwrap();
    inspect.commit().await.unwrap();
    assert_eq!(state, (2, 0, true, None, "scheduled".to_owned()));
}

#[tokio::test]
async fn restart_rolls_back_when_no_queued_job_accepts_new_generation() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut setup = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut setup, &subscriptions)
        .await
        .unwrap();
    start(&mut setup, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    setup.commit().await.unwrap();

    let mut trigger = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "CREATE FUNCTION core.test_skip_backfill_generation_update() \
         RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
           IF NEW.kind = 'core.event-backfill' AND NEW.payload->>'generation' = '2' THEN \
             RETURN NULL; \
           END IF; \
           RETURN NEW; \
         END $$",
    )
    .execute(trigger.conn())
    .await
    .unwrap();
    sqlx::query(
        "CREATE TRIGGER test_skip_backfill_generation_update \
         BEFORE UPDATE OF payload ON core.jobs FOR EACH ROW \
         EXECUTE FUNCTION core.test_skip_backfill_generation_update()",
    )
    .execute(trigger.conn())
    .await
    .unwrap();
    trigger.commit().await.unwrap();

    let mut restart = fx.db().instance_tx().await.unwrap();
    let result = start(&mut restart, &fx.registry, &subscriber, household, &[]).await;
    let committed = result.is_ok();
    if committed {
        restart.commit().await.unwrap();
    } else {
        drop(restart);
    }

    let mut inspect = fx.db().instance_tx().await.unwrap();
    let lane_generation: i64 = sqlx::query_scalar(
        "SELECT backfill_generation FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(inspect.conn())
    .await
    .unwrap();
    let queued_generations: Vec<i64> = sqlx::query_scalar(
        "SELECT (payload->>'generation')::bigint FROM core.jobs \
         WHERE kind = 'core.event-backfill' AND dedup_key = $1 \
           AND state IN ('scheduled', 'pending')",
    )
    .bind(stube_jobs::backfill::dedup_key("files.indexer", household))
    .fetch_all(inspect.conn())
    .await
    .unwrap();
    inspect.commit().await.unwrap();

    assert!(!committed, "restart succeeded without a queued generation");
    assert_eq!(
        lane_generation, 1,
        "failed restart must roll back its lane update"
    );
    assert_eq!(queued_generations, [1]);
}

#[tokio::test]
async fn restart_fences_an_older_backfill_completion() {
    let (fx, household, subscriber, old_job) = running_backfill_at_terminal_cursor().await;

    let mut restart = fx.db().instance_tx().await.unwrap();
    let blocker_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(restart.conn())
        .await
        .unwrap();
    sqlx::query(
        "SELECT 1 FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1 FOR UPDATE",
    )
    .bind(household)
    .fetch_one(restart.conn())
    .await
    .unwrap();

    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber.clone()],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(Vec::new())),
    );
    let payload = serde_json::json!({
        "subscriber": "files.indexer",
        "household": household,
        "generation": 1,
    })
    .to_string();
    let old_worker = tokio::spawn(async move {
        JobHandler::run(
            &worker,
            JobCtx::new(old_job, KIND, Some(household), 1, Arc::new(NeverCancelled)),
            payload,
        )
        .await
    });
    wait_for_blocked_backfill_completion(&fx, blocker_pid).await;

    start(&mut restart, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    restart.commit().await.unwrap();
    assert!(matches!(old_worker.await.unwrap(), JobOutcome::Done));

    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
}

#[tokio::test]
async fn restart_fences_an_older_backfill_page_before_delivery_or_progress() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let recorder = Arc::new(ScopeRecorder::default());
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                recorder.clone(),
            )
            .backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();

    let mut setup = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut setup, &subscriptions)
        .await
        .unwrap();
    start(&mut setup, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    let old_job: JobId = sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE kind = 'core.event-backfill' AND dedup_key = $1",
    )
    .bind(stube_jobs::backfill::dedup_key("files.indexer", household))
    .fetch_one(setup.conn())
    .await
    .unwrap();
    setup.commit().await.unwrap();

    let mut restart = fx.db().instance_tx().await.unwrap();
    let blocker_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(restart.conn())
        .await
        .unwrap();
    sqlx::query(
        "SELECT 1 FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1 FOR UPDATE",
    )
    .bind(household)
    .fetch_one(restart.conn())
    .await
    .unwrap();

    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber.clone()],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(vec![
            format!("stube:files:file:{}", Uuid::now_v7())
                .parse::<GlobalId>()
                .unwrap(),
        ])),
    );
    let payload = serde_json::json!({
        "subscriber": "files.indexer",
        "household": household,
        "generation": 1,
    })
    .to_string();
    let old_worker = tokio::spawn(async move {
        JobHandler::run(
            &worker,
            JobCtx::new(old_job, KIND, Some(household), 1, Arc::new(NeverCancelled)),
            payload,
        )
        .await
    });
    wait_for_blocked_backfill_page(&fx, blocker_pid).await;

    start(&mut restart, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    restart.commit().await.unwrap();
    assert!(matches!(old_worker.await.unwrap(), JobOutcome::Done));

    assert!(recorder.0.lock().unwrap().is_empty());
    let mut tx = fx.db().instance_tx().await.unwrap();
    let (state, cursor, generation): (String, Option<String>, i64) = sqlx::query_as(
        "SELECT backfill_state, backfill_cursor, backfill_generation \
         FROM core.event_lanes WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
    assert_eq!(cursor, None);
    assert_eq!(generation, 2);
}

async fn running_backfill_at_terminal_cursor() -> (
    Fixture,
    HouseholdId,
    stube_jobs::subscriptions::SubscriberInfo,
    JobId,
) {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let subscriptions = backfill_subscriptions();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    start(&mut tx, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    let old_job: JobId = sqlx::query_scalar(
        "SELECT id FROM core.jobs WHERE kind = 'core.event-backfill' AND dedup_key = $1",
    )
    .bind(stube_jobs::backfill::dedup_key("files.indexer", household))
    .fetch_one(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'running', claim_token = gen_random_uuid(), \
           lease_expires_at = now() + interval '1 minute', attempt = 1 WHERE id = $1",
    )
    .bind(old_job)
    .execute(tx.conn())
    .await
    .unwrap();
    let terminal_cursor = serde_json::to_string(&(1_usize, None::<String>)).unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET backfill_state = 'running', backfill_cursor = $2 \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .bind(terminal_cursor)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    (fx, household, subscriber, old_job)
}

#[tokio::test]
async fn snapshot_delivery_exposes_the_page_transaction_scope() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let recorder = Arc::new(ScopeRecorder::default());
    let mut backfill_subscriptions = Subscriptions::new();
    backfill_subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                recorder.clone(),
            )
            .backfill(),
        )
        .unwrap();
    let subscriber = backfill_subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &backfill_subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state, backfill_from) \
         VALUES ('files.indexer', $1, 0, 0, 'pending', 0)",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(
            [Uuid::now_v7(), Uuid::now_v7()]
                .into_iter()
                .map(|id| {
                    format!("stube:files:file:{id}")
                        .parse::<GlobalId>()
                        .unwrap()
                })
                .collect(),
        )),
    );
    worker.run("files.indexer", household).await.unwrap();

    {
        let records = recorder.0.lock().unwrap();
        assert_eq!(records.len(), 2);
        assert!(records.iter().all(|(event, _)| event.snapshot));
        assert!(
            records
                .iter()
                .all(|(event, _)| event.subject_version == Some(9))
        );
        assert!(
            records
                .iter()
                .all(|(event, _)| event.data.get("subject_version").is_none())
        );
        assert!(
            records
                .iter()
                .all(|(event, _)| event.type_ == "dev.stube.files.file.snapshot")
        );
        assert!(records.iter().all(|(_, scope)| scope.as_ref().is_some_and(
            |(event, tenant)| event == "snapshot:dev.stube.files.file" && *tenant == household
        )));
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "none");
}

#[tokio::test]
async fn a_backfill_page_that_waited_for_a_purge_delivers_nothing() {
    let fx = Fixture::from_registry(8, registry()).await;
    let household = fx.household("a").await;
    let recorder = Arc::new(Ignore::default());
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                recorder.clone(),
            )
            .backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state, backfill_from) \
         VALUES ('files.indexer', $1, 0, 0, 'pending', 0)",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(vec![
            format!("stube:files:file:{}", Uuid::now_v7())
                .parse::<GlobalId>()
                .unwrap(),
        ])),
    );
    // The purge holds the lock while the module still reads as on.
    let purge = lock_module(&fx, household, "files").await;
    let run = tokio::spawn(async move { worker.run("files.indexer", household).await });
    finished_or_blocked(&fx, &run).await;

    turn_off_and_commit(purge, "files").await;
    let result = run.await.unwrap().unwrap();

    assert_eq!(result, BackfillResult::Disabled);
    assert!(recorder.0.lock().unwrap().is_empty());
    let mut tx = fx.db().instance_tx().await.unwrap();
    let lane: (String, Option<String>, i64) =
        sqlx::query_as("SELECT backfill_state, backfill_cursor, position FROM core.event_lanes")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(lane, ("pending".to_owned(), None, 0));
}

#[tokio::test]
async fn module_disabled_mid_backfill_stops_job() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let recorder = Arc::new(Ignore::default());
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                recorder.clone(),
            )
            .backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state, backfill_from) \
         VALUES ('files.indexer', $1, 0, 0, 'pending', 0)",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    fx.set_module(household, "files", false).await;

    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(vec![
            format!("stube:files:file:{}", Uuid::now_v7())
                .parse::<GlobalId>()
                .unwrap(),
        ])),
    );
    let _status = worker.run("files.indexer", household).await.unwrap();

    assert!(recorder.0.lock().unwrap().is_empty());
    let mut tx = fx.db().instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
}

#[tokio::test]
async fn backfill_resumes_after_crash_at_stored_page() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new(
                "files.indexer",
                ["dev.stube.files.file.**"],
                Arc::new(Ignore::default()),
            )
            .backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state, backfill_from, backfill_cursor) \
         VALUES ('files.indexer', $1, 0, 0, 'running', 0, $2)",
    )
    .bind(household)
    .bind(serde_json::json!([0, "page-2"]).to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(ResumePage(Arc::clone(&seen))),
    );

    worker.run("files.indexer", household).await.unwrap();

    assert_eq!(*seen.lock().unwrap(), [Some("page-2".to_owned())]);
}

#[tokio::test]
async fn rename_during_backfill_delivered_after_snapshot() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let recorder = Arc::new(Ignore::default());
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new("files.indexer", ["dev.stube.files.file.**"], recorder).backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state, backfill_from) \
         VALUES ('files.indexer', $1, 0, 1, 'pending', 0)",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(ResumePage(Arc::new(Mutex::new(Vec::new())))),
    );

    worker.run("files.indexer", household).await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    let cursor: (i64, i64, String) = sqlx::query_as(
        "SELECT position, target, backfill_state FROM core.event_lanes \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(cursor, (0, 1, "none".to_owned()));
}

/// Asks for its page again `self.0` times before it takes a record.
struct Unsettled(Mutex<u32>, Ignore);

impl EventHandler for Unsettled {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        {
            let mut left = self.0.lock().unwrap();
            if *left > 0 {
                *left -= 1;
                return Box::pin(async { Err(ErrorCode::NOT_SETTLED) });
            }
        }
        self.1.handle(tx, event)
    }
}

/// Starts a backfill of one record whose job is on its last attempt, and claims it.
async fn last_attempt(
    fx: &Fixture,
    household: HouseholdId,
    handler: Arc<Unsettled>,
) -> (BackfillWorker, stube_jobs::queue::Claimed) {
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            "files",
            EventSubscriber::new("files.indexer", ["dev.stube.files.file.**"], handler).backfill(),
        )
        .unwrap();
    let subscriber = subscriptions.get("files.indexer").unwrap().clone();
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subscriptions)
        .await
        .unwrap();
    start(&mut tx, &fx.registry, &subscriber, household, &[])
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.jobs SET attempt = max_attempts - 1, state = 'pending' WHERE kind = $1",
    )
    .bind(KIND)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let queue = fx.registry.get(KIND).unwrap().kind.queue.clone();
    let job = fx.claim(&queue, 1).await.remove(0);
    assert_eq!(job.attempt, job.max_attempts);
    let worker = BackfillWorker::new(
        fx.db().clone(),
        [subscriber],
        [("files".to_owned(), "dev.stube.files.file".to_owned())],
        [],
        Arc::new(OnePage(vec![
            format!("stube:files:file:{}", Uuid::now_v7())
                .parse::<GlobalId>()
                .unwrap(),
        ])),
    );
    (worker, job)
}

async fn run_claimed(worker: &BackfillWorker, job: &stube_jobs::queue::Claimed) -> JobOutcome {
    let ctx = JobCtx::new(job.id, KIND, None, 10, Arc::new(NeverCancelled));
    JobHandler::run(worker, ctx, job.payload.clone()).await
}

#[tokio::test]
async fn a_page_that_waits_for_older_transactions_uses_no_attempt() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let seen = Ignore::default();
    let handler = Arc::new(Unsettled(Mutex::new(2), seen.clone()));
    let (worker, job) = last_attempt(&fx, household, handler).await;

    let outcome = run_claimed(&worker, &job).await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    let state = stube_jobs::runner::finish_to(tx.conn(), &job, &outcome)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state.as_deref(), Some("succeeded"));
    assert_eq!(seen.0.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_waiting_page_lets_its_module_be_turned_off() {
    let fx = Fixture::from_registry(5, registry()).await;
    let household = fx.household("a").await;
    let seen = Ignore::default();
    let handler = Arc::new(Unsettled(Mutex::new(u32::MAX), seen.clone()));
    let (worker, job) = last_attempt(&fx, household, handler.clone()).await;
    let running = tokio::spawn(async move { run_claimed(&worker, &job).await });

    let off = async {
        while *handler.0.lock().unwrap() == u32::MAX {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let tx = lock_module(&fx, household, "files").await;
        turn_off_and_commit(tx, "files").await;
        running.await.unwrap()
    };
    let outcome = tokio::time::timeout(Duration::from_secs(20), off)
        .await
        .unwrap();

    assert!(
        matches!(outcome, JobOutcome::Retry { ref code, .. } if code.as_str() == "module-disabled"),
        "{outcome:?}"
    );
    assert_eq!(seen.0.lock().unwrap().len(), 0);
}
