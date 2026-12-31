//! Subscriptions, the router and the delivery lanes (tasks 13.1–13.4, D7): a subscriber
//! sees matching events per household in position order, exactly once committed with its
//! cursor, a new one starts at the head, and a disabled module's subscriber is skipped —
//! except for the core's own lifecycle events.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

#[path = "lanes/automation.rs"]
mod automation;
pub mod common;
#[path = "lanes/record_matches.rs"]
mod record_matches;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Fixture, finished_or_blocked, lock_module, turn_off_and_commit};
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::lanes::{Delivered, Lane, claim_lanes, deliver_lane, run_lanes};
use stube_jobs::sequencer::run_sequencer;
use stube_jobs::subscriptions::{
    Subscriptions, register_subscriptions, route, run_router, touch_subscriptions,
};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, EventType, Events, NewEvent,
    SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{Actor, BoxFuture, CORE_ID, GlobalId, HouseholdId};
use uuid::Uuid;

const CREATED: &str = "dev.stube.files.file.created";
const RENAMED: &str = "dev.stube.files.file.renamed";
const ASSET: &str = "dev.stube.photos.asset.created";
const ENABLED: &str = "dev.stube.core.module.enabled";

/// The sequencer is one leader per cluster and `pg_snapshot_xmin` is cluster-wide, so
/// these tests take turns: a parallel test's transaction would otherwise delay the one
/// under test.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The event types these tests declare.
fn types() -> Arc<EventTypes> {
    let mut types = EventTypes::default();
    types.register("files", EventType::new(CREATED));
    types.register("files", EventType::new(RENAMED));
    types.register("photos", EventType::new(ASSET));
    types.register(CORE_ID, EventType::new(ENABLED));
    Arc::new(types)
}

/// What a [`Recorder`] was called with.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Seen {
    type_: String,
}

/// Records deliveries, and optionally writes into `core.marker` inside the delivery
/// transaction (to prove the cursor and the handler's writes commit together).
#[derive(Clone, Default)]
struct Recorder {
    seen: Arc<Mutex<Vec<Seen>>>,
    writes: bool,
    fails: Option<ErrorCode>,
    /// Records whether the lane's lease was fresh while the handler ran.
    leases: Option<Arc<Mutex<Vec<bool>>>>,
    envelopes: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl Recorder {
    fn new() -> Self {
        Self::default()
    }

    fn writing() -> Self {
        Self {
            writes: true,
            ..Self::default()
        }
    }

    /// Records for each delivery whether the lane's lease was still well ahead.
    fn checking_lease() -> Self {
        Self {
            leases: Some(Arc::default()),
            ..Self::default()
        }
    }

    fn leases(&self) -> Vec<bool> {
        self.leases
            .as_ref()
            .map(|leases| leases.lock().unwrap().clone())
            .unwrap_or_default()
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    fn types_seen(&self) -> Vec<String> {
        self.seen().into_iter().map(|seen| seen.type_).collect()
    }
}

impl EventHandler for Recorder {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            if self.writes {
                sqlx::query("INSERT INTO core.marker (value) VALUES ($1)")
                    .bind(ev.id.to_string())
                    .execute(tx.conn())
                    .await
                    .map_err(|error| {
                        tracing::error!(%error, "marker write failed");
                        ErrorCode::PAYLOAD_INVALID
                    })?;
            }
            if let Some(leases) = &self.leases {
                let fresh: bool = sqlx::query_scalar(
                    "SELECT coalesce(lease_expires_at > now() + interval '30 seconds', false) \
                     FROM core.event_lanes",
                )
                .fetch_one(tx.conn())
                .await
                .unwrap_or(false);
                leases.lock().unwrap().push(fresh);
            }
            self.seen.lock().unwrap().push(Seen {
                type_: ev.type_.clone(),
            });
            self.envelopes.lock().unwrap().push(ev.to_cloudevent_json());
            match &self.fails {
                Some(code) => Err(code.clone()),
                None => Ok(()),
            }
        })
    }
}

/// Subscribes `name` of `module` to `patterns` with `handler`; every module is on by
/// default.
fn subscriptions(
    module: &str,
    name: &str,
    patterns: &[&str],
    handler: Arc<dyn EventHandler>,
) -> Subscriptions {
    let mut subscriptions = Subscriptions::new();
    subscriptions
        .register(
            module,
            EventSubscriber::new(name, patterns.iter().copied(), handler),
        )
        .unwrap();
    subscriptions
}

fn subject() -> GlobalId {
    format!("stube:files:file:{}", Uuid::now_v7())
        .parse()
        .unwrap()
}

/// Publishes one `type_` in `household` and commits.
async fn publish(fx: &Fixture, household: HouseholdId, type_: &str) {
    let module: &'static str = if type_.starts_with("dev.stube.core.") {
        CORE_ID
    } else if type_.starts_with("dev.stube.photos.") {
        "photos"
    } else {
        "files"
    };
    let events = ModuleEvents::new(module, types());
    let mut tx = fx.tx(module, household).await;
    events
        .publish(&mut tx, NewEvent::new(type_, subject(), "{}"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Sequences until no event is left unpositioned; the cluster-wide `pg_snapshot_xmin`
/// only delays a batch while another test holds a transaction.
async fn sequence_all(fx: &Fixture) {
    let mut missing: i64 = 1;
    for _ in 0..300 {
        let mut tx = fx.db().instance_tx().await.unwrap();
        missing = sqlx::query_scalar("SELECT count(*) FROM core.events WHERE position IS NULL")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        if missing == 0 {
            tx.commit().await.unwrap();
            return;
        }
        stube_jobs::sequencer::sequence(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(missing, 0, "events stayed unsequenced");
}

/// Registers `subs`; a live subscriber registers before the events it must receive.
async fn register(fx: &Fixture, subs: &Subscriptions) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, subs).await.unwrap();
    tx.commit().await.unwrap();
}

/// One router pass per subscriber of `subs`.
async fn route_all(fx: &Fixture, subs: &Subscriptions) {
    for info in subs.iter() {
        let mut tx = fx.db().instance_tx().await.unwrap();
        route(&mut tx, info).await.unwrap();
        tx.commit().await.unwrap();
    }
}

/// The `(position, target)` of the lane of `subscriber` in `household`, or `(-1, -1)`.
async fn lane(fx: &Fixture, subscriber: &str, household: HouseholdId) -> (i64, i64) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row: Option<(i64, i64)> = sqlx::query_as(
        "SELECT position, target FROM core.event_lanes \
         WHERE subscriber = $1 AND household_id = $2",
    )
    .bind(subscriber)
    .bind(household)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row.unwrap_or((-1, -1))
}

/// Every lane as `(household, position, target)`.
async fn lanes(fx: &Fixture) -> Vec<(HouseholdId, i64, i64)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(HouseholdId, i64, i64)> = sqlx::query_as(
        "SELECT household_id, position, target FROM core.event_lanes ORDER BY household_id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

/// Sets the target of the lane of `subscriber` in `household`.
async fn set_target(fx: &Fixture, subscriber: &str, household: HouseholdId, target: i64) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET target = $3 WHERE subscriber = $1 AND household_id = $2",
    )
    .bind(subscriber)
    .bind(household)
    .bind(target)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Claims up to `n` lanes of `subscriber`.
async fn claim(fx: &Fixture, subscriber: &str, n: i64) -> Vec<Lane> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let lanes = claim_lanes(&mut tx, subscriber, n).await.unwrap();
    tx.commit().await.unwrap();
    lanes
}

/// Creates the marker table the writing handler uses, in `core` (the test role may not
/// create in `public`).
async fn marker_table(fx: &Fixture) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("CREATE TABLE IF NOT EXISTS core.marker (value text)")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn markers(fx: &Fixture) -> Vec<String> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<String> = sqlx::query_scalar("SELECT value FROM core.marker")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

/// Delivers every due lane of `subs` once, as the lane loop does.
async fn deliver_all(fx: &Fixture, subs: &Subscriptions) {
    for info in subs.iter() {
        let claimed = claim(fx, &info.subscriber.name, 16).await;
        for lane in claimed {
            deliver_lane(fx.db(), info, &[], &lane).await.unwrap();
        }
    }
}

#[tokio::test]
async fn new_subscriber_starts_at_head() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    publish(&fx, a, CREATED).await;
    sequence_all(&fx).await;

    let recorder = Arc::new(Recorder::new());
    let subs = subscriptions("files", "files.indexer", &[CREATED], recorder.clone());
    register(&fx, &subs).await;
    route_all(&fx, &subs).await;

    let scanned: i64 = {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let scanned = sqlx::query_scalar(
            "SELECT scanned FROM core.event_subscriptions WHERE subscriber = 'files.indexer'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        scanned
    };
    assert_eq!(scanned, 1, "a new subscriber did not start at the head");
    assert!(
        lanes(&fx).await.is_empty(),
        "history was routed to a new subscriber"
    );
    assert_eq!(recorder.seen().len(), 0);
}

#[tokio::test]
async fn router_creates_lane_per_household_with_matching_events() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let c = fx.household("C").await;
    let subs = subscriptions(
        "files",
        "files.indexer",
        &["dev.stube.files.**"],
        Arc::new(Recorder::new()),
    );
    register(&fx, &subs).await;
    publish(&fx, a, CREATED).await;
    publish(&fx, a, RENAMED).await;
    publish(&fx, b, CREATED).await;
    publish(&fx, c, ASSET).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    assert_eq!(lane(&fx, "files.indexer", a).await, (0, 2));
    assert_eq!(lane(&fx, "files.indexer", b).await, (2, 3));
    assert_eq!(
        lane(&fx, "files.indexer", c).await,
        (-1, -1),
        "routed a non-matching event"
    );
}

#[tokio::test]
async fn lane_loop_skips_lanes_in_backfill() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let (household, _) = ready(&fx, Arc::new(Recorder::new())).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET backfill_state = 'pending' \
         WHERE subscriber = 'files.indexer' AND household_id = $1",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(claim(&fx, "files.indexer", 1).await, Vec::<Lane>::new());
}

#[tokio::test]
async fn last_seen_refreshed_while_running() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let subs = Arc::new(subscriptions(
        "files",
        "files.indexer",
        &[CREATED],
        Arc::new(Recorder::new()),
    ));
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let router = tokio::spawn(run_router(
        fx.db().clone(),
        Arc::clone(&subs),
        Arc::clone(&fx.registry),
        Duration::from_millis(50),
        Duration::from_millis(100),
        stopped,
    ));
    wait_registered(&fx, "files.indexer").await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_subscriptions SET last_seen_at = now() - interval '2 hours' \
         WHERE subscriber = 'files.indexer'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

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
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    stop.send_replace(true);
    let _ = router.await;
    assert!(refreshed, "the running router did not refresh last_seen_at");
}

#[tokio::test]
async fn cursor_advances_in_handler_tx() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    marker_table(&fx).await;
    let (a, subs) = ready(&fx, Arc::new(Recorder::writing())).await;

    let claimed = claim(&fx, "files.indexer", 1).await;
    assert_eq!(claimed.len(), 1);
    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(
        lane(&fx, "files.indexer", a).await,
        (1, 1),
        "cursor did not advance"
    );
    assert_eq!(
        markers(&fx).await.len(),
        1,
        "the handler's write did not commit with the cursor"
    );
}

#[tokio::test]
async fn lost_lane_lease_rolls_back_handler_writes() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    marker_table(&fx).await;
    let (a, subs) = ready(&fx, Arc::new(Recorder::writing())).await;

    let claimed = claim(&fx, "files.indexer", 1).await;
    let stale = claimed[0].clone();
    // Another process takes the lane over and advances it first.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET claim_token = gen_random_uuid(), position = target \
         WHERE subscriber = $1 AND household_id = $2",
    )
    .bind("files.indexer")
    .bind(a)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &stale).await.unwrap();

    assert!(
        markers(&fx).await.is_empty(),
        "a delivery that lost its lease committed its handler's writes"
    );
    assert_eq!(lane(&fx, "files.indexer", a).await, (1, 1));
}

#[tokio::test]
async fn lane_whose_target_moved_during_delivery_is_claimable_at_once() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let (a, subs) = ready(&fx, Arc::new(Recorder::new())).await;
    let claimed = claim(&fx, "files.indexer", 1).await;
    assert_eq!(claimed.len(), 1);
    // The router moves the target after the claim, as it does while a delivery runs.
    publish(&fx, a, CREATED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    assert_eq!(lane(&fx, "files.indexer", a).await, (0, 2));

    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(lane(&fx, "files.indexer", a).await, (1, 2));
    let next = claim(&fx, "files.indexer", 1).await;
    assert_eq!(
        next.len(),
        1,
        "the delivery stopped at its old target and kept the lane leased"
    );
    deliver_lane(fx.db(), info, &[], &next[0]).await.unwrap();
    assert_eq!(lane(&fx, "files.indexer", a).await, (2, 2));
}

/// A lane routed past every event it can deliver keeps its claim, so a lane that finds
/// nothing is not claimed again every poll.
#[tokio::test]
async fn lane_with_no_deliverable_event_keeps_its_lease() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let (a, subs) = ready(&fx, Arc::new(Recorder::new())).await;
    // A target beyond the last matching event, as a narrowed pattern leaves it.
    set_target(&fx, "files.indexer", a, 5).await;
    let claimed = claim(&fx, "files.indexer", 1).await;

    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(lane(&fx, "files.indexer", a).await, (1, 5));
    assert!(
        claim(&fx, "files.indexer", 1).await.is_empty(),
        "a lane with nothing to deliver was claimable again at once"
    );
}

#[tokio::test]
async fn lease_renewed_per_event_for_long_backlog() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let recorder = Arc::new(Recorder::checking_lease());
    let subs = subscriptions("files", "files.indexer", &[CREATED], recorder.clone());
    register(&fx, &subs).await;
    for _ in 0..3 {
        publish(&fx, a, CREATED).await;
    }
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    let claimed = claim(&fx, "files.indexer", 1).await;
    // Let the claim's own lease lapse before delivery; each advance renews it.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.event_lanes SET lease_expires_at = now() - interval '1 minute'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(recorder.seen().len(), 3);
    assert_eq!(lane(&fx, "files.indexer", a).await, (3, 3));
    // The claim's lease lapsed before the first event; the advance after it renewed the
    // lease, which the second and third events then see.
    assert_eq!(
        recorder.leases(),
        [false, true, true],
        "the lease was not renewed between events of the backlog"
    );
}

#[tokio::test]
async fn create_handled_before_rename() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let recorder = Arc::new(Recorder::new());
    let subs = subscriptions(
        "files",
        "files.indexer",
        &["dev.stube.files.**"],
        recorder.clone(),
    );
    register(&fx, &subs).await;
    publish(&fx, a, CREATED).await;
    publish(&fx, a, RENAMED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    let claimed = claim(&fx, "files.indexer", 1).await;
    let info = subs.get("files.indexer").unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(recorder.types_seen(), [CREATED, RENAMED]);
}

#[tokio::test]
async fn event_delivered_within_1s() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let recorder = Arc::new(Recorder::new());
    let subs = Arc::new(subscriptions(
        "files",
        "files.indexer",
        &[CREATED],
        recorder.clone(),
    ));
    let handles = spawn_runtime(&fx, Arc::clone(&subs));
    wait_registered(&fx, "files.indexer").await;
    publish(&fx, a, CREATED).await;
    // Sequencing is delayed while any transaction on the shared test cluster holds
    // `pg_snapshot_xmin` (the design's stated risk, with its own test and metric); the
    // prompt-dispatch guarantee this test covers starts when the event has a position.
    assert!(wait_positioned(&fx).await, "the event was never sequenced");

    let delivered = wait_for(|| recorder.seen().len() == 1, Duration::from_secs(1)).await;
    stop_runtime(handles).await;
    assert!(delivered, "the event was not delivered within 1 s");
}

/// Polls until every event has a position (the shared test cluster may stall sequencing).
async fn wait_positioned(fx: &Fixture) -> bool {
    for _ in 0..100 {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let missing: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.events WHERE position IS NULL")
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        if missing == 0 {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn delivery_survives_dropped_listen_connection_within_5s() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let recorder = Arc::new(Recorder::new());
    let subs = Arc::new(subscriptions(
        "files",
        "files.indexer",
        &[CREATED],
        recorder.clone(),
    ));
    let handles = spawn_runtime(&fx, Arc::clone(&subs));
    wait_registered(&fx, "files.indexer").await;
    let listener = wait_listener(&fx).await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(listener)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    publish(&fx, a, CREATED).await;
    assert!(wait_positioned(&fx).await, "the event was never sequenced");

    let delivered = wait_for(|| recorder.seen().len() == 1, Duration::from_secs(5)).await;
    stop_runtime(handles).await;
    assert!(delivered, "delivery did not survive the dropped listener");
}

#[tokio::test]
async fn disabled_module_subscriber_not_called() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    fx.set_module(a, "files", false).await;
    let recorder = Arc::new(Recorder::new());
    let subs = subscriptions("files", "files.indexer", &[CREATED], recorder.clone());
    register(&fx, &subs).await;
    publish(&fx, a, CREATED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;

    assert!(
        recorder.seen().is_empty(),
        "a disabled module's subscriber was called"
    );
    assert_eq!(
        lane(&fx, "files.indexer", a).await,
        (1, 1),
        "the cursor did not pass the event"
    );
}

#[tokio::test]
async fn lifecycle_event_reaches_disabled_module_subscriber() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    fx.set_module(a, "files", false).await;
    let recorder = Arc::new(Recorder::new());
    let subs = subscriptions(
        "files",
        "files.indexer",
        &["dev.stube.core.**"],
        recorder.clone(),
    );
    register(&fx, &subs).await;
    publish(&fx, a, ENABLED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;

    assert_eq!(recorder.types_seen(), [ENABLED]);
}

#[tokio::test]
async fn module_enabled_event_reaches_reenabled_module_subscriber() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let recorder = Arc::new(Recorder::new());
    let subs = subscriptions(
        "files",
        "files.indexer",
        &["dev.stube.files.**", "dev.stube.core.**"],
        recorder.clone(),
    );
    register(&fx, &subs).await;
    fx.set_module(a, "files", false).await;
    publish(&fx, a, CREATED).await;
    publish(&fx, a, ENABLED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;
    assert_eq!(
        recorder.types_seen(),
        [ENABLED],
        "a disabled module got an event"
    );

    // Re-enabled, the module reconciles from the lifecycle event onwards.
    fx.set_module(a, "files", true).await;
    publish(&fx, a, RENAMED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    deliver_all(&fx, &subs).await;

    assert_eq!(recorder.types_seen(), [ENABLED, RENAMED]);
}

/// `touch_subscriptions` refreshes exactly the declared subscribers.
#[tokio::test]
async fn touch_refreshes_declared_subscribers() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let subs = subscriptions(
        "files",
        "files.indexer",
        &[CREATED],
        Arc::new(Recorder::new()),
    );
    let mut tx = fx.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, &subs).await.unwrap();
    sqlx::query("UPDATE core.event_subscriptions SET last_seen_at = now() - interval '2 hours'")
        .execute(tx.conn())
        .await
        .unwrap();
    touch_subscriptions(&mut tx, &subs).await.unwrap();
    let fresh: bool = sqlx::query_scalar(
        "SELECT last_seen_at > now() - interval '1 minute' FROM core.event_subscriptions",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(fresh);
}

#[tokio::test]
async fn a_delivery_that_waited_for_a_purge_skips_the_module_it_turned_off() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let recorder = Recorder::new();
    let (a, subs) = ready(&fx, Arc::new(recorder.clone())).await;
    let lane = claim(&fx, "files.indexer", 1).await.pop().unwrap();
    let info = subs.get("files.indexer").unwrap().clone();
    // The purge holds the lock while the module still reads as on.
    let purge = lock_module(&fx, a, "files").await;
    let db = fx.db().clone();
    let delivery = tokio::spawn(async move { deliver_lane(&db, &info, &[], &lane).await.unwrap() });
    finished_or_blocked(&fx, &delivery).await;

    turn_off_and_commit(purge, "files").await;
    delivery.await.unwrap();

    assert_eq!(recorder.seen(), []);
}

/// A subscriber whose lane is ready: registered, one event published, sequenced and
/// routed.
async fn ready(fx: &Fixture, handler: Arc<dyn EventHandler>) -> (HouseholdId, Subscriptions) {
    let a = fx.household("A").await;
    let subs = subscriptions("files", "files.indexer", &[CREATED], handler);
    register(fx, &subs).await;
    publish(fx, a, CREATED).await;
    sequence_all(fx).await;
    route_all(fx, &subs).await;
    (a, subs)
}

/// Sequencer, router and lanes running as one process would run them.
fn spawn_runtime(fx: &Fixture, subs: Arc<Subscriptions>) -> RuntimeHandles {
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let sequencer = tokio::spawn(run_sequencer(
        fx.db().clone(),
        stube_jobs::metrics::EventMetrics::default(),
        stopped.clone(),
    ));
    let router = tokio::spawn(run_router(
        fx.db().clone(),
        Arc::clone(&subs),
        Arc::clone(&fx.registry),
        Duration::from_millis(100),
        Duration::from_secs(60),
        stopped.clone(),
    ));
    let lanes = tokio::spawn(run_lanes(
        fx.db().clone(),
        subs,
        4,
        Duration::from_millis(50),
        stopped,
    ));
    RuntimeHandles {
        stop,
        sequencer,
        router,
        lanes,
    }
}

struct RuntimeHandles {
    stop: tokio::sync::watch::Sender<bool>,
    sequencer: tokio::task::JoinHandle<()>,
    router: tokio::task::JoinHandle<()>,
    lanes: tokio::task::JoinHandle<()>,
}

async fn stop_runtime(handles: RuntimeHandles) {
    handles.stop.send_replace(true);
    let _ = tokio::join!(handles.sequencer, handles.router, handles.lanes);
}

/// Waits until the router registered `subscriber`, so the published event is not skipped.
async fn wait_registered(fx: &Fixture, subscriber: &str) {
    let mut registered = false;
    for _ in 0..100 {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let seen: Option<String> = sqlx::query_scalar(
            "SELECT subscriber FROM core.event_subscriptions WHERE subscriber = $1",
        )
        .bind(subscriber)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if seen.is_some() {
            registered = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(registered, "the router never registered {subscriber}");
}

/// The backend id of this database's router listener.
async fn wait_listener(fx: &Fixture) -> Option<i32> {
    for _ in 0..100 {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let pid: Option<i32> = sqlx::query_scalar(
            "SELECT pid FROM pg_stat_activity \
             WHERE application_name = 'stube-listen-core_events_sequenced' \
               AND datname = current_database()",
        )
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if pid.is_some() {
            return pid;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let pid: Option<i32> = sqlx::query_scalar(
        "SELECT pid FROM pg_stat_activity \
         WHERE application_name = 'stube-listen-core_events_sequenced' \
           AND datname = current_database()",
    )
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    pid
}

/// Polls `done` until it returns true or `timeout` passes.
async fn wait_for(mut done: impl FnMut() -> bool, timeout: Duration) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    while tokio::time::Instant::now() < deadline {
        if done() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    done()
}

/// Records whether its delivery ran with a household transaction.
struct ScopeRecorder {
    household_tx: Arc<Mutex<Vec<bool>>>,
    household_scope: Arc<Mutex<Vec<bool>>>,
}

impl EventHandler for ScopeRecorder {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        _ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            self.household_tx
                .lock()
                .unwrap()
                .push(tx.household_tx().is_some());
            self.household_scope
                .lock()
                .unwrap()
                .push(tx.household_scope().is_some());
            Ok(())
        })
    }
}

/// Records the event id visible through the handler envelope and its transaction scope.
#[derive(Default)]
struct DeliveryScopeRecorder(Arc<Mutex<Vec<(String, String, HouseholdId)>>>);

impl EventHandler for DeliveryScopeRecorder {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(scope) = tx.household_scope() else {
                return Err(ErrorCode::PAYLOAD_INVALID);
            };
            let Actor::Event(scope_event) = scope.actor() else {
                return Err(ErrorCode::PAYLOAD_INVALID);
            };
            self.0.lock().unwrap().push((
                scope_event.as_str().to_owned(),
                event.id.to_string(),
                scope.household(),
            ));
            Ok(())
        })
    }
}

#[tokio::test]
async fn household_delivery_exposes_the_scope_used_for_its_transaction() {
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let household = fx.household("scope").await;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::new(DeliveryScopeRecorder(Arc::clone(&seen)));
    let subs = subscriptions("files", "files.scope-probe", &[CREATED], recorder);
    register(&fx, &subs).await;
    publish(&fx, household, CREATED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let claimed = claim(&fx, "files.scope-probe", 1).await;
    assert_eq!(claimed.len(), 1);
    let info = subs.iter().next().unwrap();
    assert_eq!(
        deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap(),
        Delivered::Advanced
    );

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].0, seen[0].1, "scope names the delivered event");
    assert_eq!(
        seen[0].2, household,
        "scope is bound to the transaction household"
    );
}

/// An instance-scope subscriber is delivered in an instance transaction, sees the
/// household's event and advances its lane (search-and-activity D9 prerequisite).
#[tokio::test]
async fn instance_subscriber_delivers_in_instance_scope() {
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let household = fx.household("a").await;
    let household_tx = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::new(ScopeRecorder {
        household_tx: Arc::clone(&household_tx),
        household_scope: Arc::new(Mutex::new(Vec::new())),
    });
    let mut subs = Subscriptions::new();
    subs.register(
        CORE_ID,
        EventSubscriber::new("core.instance-probe", [ENABLED], recorder.clone())
            .scope(SubscriberScope::Instance),
    )
    .unwrap();
    register(&fx, &subs).await;
    publish(&fx, household, ENABLED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let lanes = claim(&fx, "core.instance-probe", 1).await;
    assert_eq!(lanes.len(), 1, "the instance lane is claimable");
    let subscriber = subs.iter().next().unwrap();
    let delivered = deliver_lane(fx.db(), subscriber, &[], &lanes[0])
        .await
        .unwrap();

    assert_eq!(delivered, Delivered::Advanced);
    assert_eq!(
        household_tx.lock().unwrap().as_slice(),
        [false],
        "an instance subscriber gets no household transaction"
    );
    assert_eq!(
        recorder.household_scope.lock().unwrap().as_slice(),
        [false],
        "an instance subscriber gets no household scope"
    );
    assert_eq!(lane(&fx, "core.instance-probe", household).await, (1, 1));
}

/// An instance subscriber over one household's `ENABLED` event, with its lane routed.
async fn instance_probe(fx: &Fixture) -> (HouseholdId, Subscriptions) {
    let household = fx.household("a").await;
    let recorder = Arc::new(ScopeRecorder {
        household_tx: Arc::new(Mutex::new(Vec::new())),
        household_scope: Arc::new(Mutex::new(Vec::new())),
    });
    let mut subs = Subscriptions::new();
    subs.register(
        CORE_ID,
        EventSubscriber::new("core.instance-probe", [ENABLED], recorder)
            .scope(SubscriberScope::Instance),
    )
    .unwrap();
    register(fx, &subs).await;
    publish(fx, household, ENABLED).await;
    sequence_all(fx).await;
    route_all(fx, &subs).await;
    (household, subs)
}

#[tokio::test]
async fn instance_lane_whose_target_moved_during_delivery_is_claimable_at_once() {
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let (household, subs) = instance_probe(&fx).await;
    let claimed = claim(&fx, "core.instance-probe", 1).await;
    assert_eq!(claimed.len(), 1);
    publish(&fx, household, ENABLED).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;
    assert_eq!(lane(&fx, "core.instance-probe", household).await, (0, 2));

    let info = subs.iter().next().unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(lane(&fx, "core.instance-probe", household).await, (1, 2));
    let next = claim(&fx, "core.instance-probe", 1).await;
    assert_eq!(
        next.len(),
        1,
        "the delivery stopped at its old target and kept the lane leased"
    );
    deliver_lane(fx.db(), info, &[], &next[0]).await.unwrap();
    assert_eq!(lane(&fx, "core.instance-probe", household).await, (2, 2));
}

#[tokio::test]
async fn instance_lane_with_no_deliverable_event_keeps_its_lease() {
    let _serial = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let (household, subs) = instance_probe(&fx).await;
    set_target(&fx, "core.instance-probe", household, 5).await;
    let claimed = claim(&fx, "core.instance-probe", 1).await;

    let info = subs.iter().next().unwrap();
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap();

    assert_eq!(lane(&fx, "core.instance-probe", household).await, (1, 5));
    assert!(
        claim(&fx, "core.instance-probe", 1).await.is_empty(),
        "a lane with nothing to deliver was claimable again at once"
    );
}
