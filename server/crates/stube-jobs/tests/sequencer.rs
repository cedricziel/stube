//! The sequencer (tasks 12.1–12.3, D7): positions in transaction-id order, one sequencing
//! transaction at a time, gaps tolerated by consumers, and the dense per-household
//! `household_position` with its head.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::Fixture;

use stube_jobs::events::{EventTypes, ModuleEvents, next_after};
use stube_jobs::metrics::EventMetrics;
use stube_jobs::sequencer::{self, sequence};
use stube_sdk::HouseholdId;
use stube_sdk::events::{EventId, EventType, Events, NewEvent};
use stube_sdk::pattern::TypePattern;
use uuid::Uuid;

/// The sequencer is one leader per cluster and `pg_snapshot_xmin` is cluster-wide, so
/// these tests take turns; a parallel test's transaction would otherwise block the one
/// under test.
static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn types() -> Arc<EventTypes> {
    let mut types = EventTypes::default();
    types.register("files", EventType::new("dev.stube.files.file.created"));
    types.register("photos", EventType::new("dev.stube.photos.asset.created"));
    Arc::new(types)
}

fn file() -> stube_sdk::GlobalId {
    format!("stube:files:file:{}", Uuid::now_v7())
        .parse()
        .unwrap()
}

/// Publishes one `dev.stube.files.file.created` in `household` and commits.
async fn publish(fx: &Fixture, household: HouseholdId) -> EventId {
    let files = ModuleEvents::new("files", types());
    let mut tx = fx.tx("files", household).await;
    let id = files
        .publish(
            &mut tx,
            NewEvent::new(
                "dev.stube.files.file.created",
                file(),
                r#"{"name":"a.txt"}"#,
            ),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    id
}

/// The `(position, household_position)` of event `id`.
async fn positions(fx: &Fixture, id: EventId) -> (Option<i64>, Option<i64>) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row: (Option<i64>, Option<i64>) =
        sqlx::query_as("SELECT position, household_position FROM core.events WHERE id = $1")
            .bind(id.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    row
}

/// Every event's `(txid, seq, position)` in `(txid, seq)` order.
async fn by_txid(fx: &Fixture) -> Vec<(i64, i64, Option<i64>)> {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(i64, i64, Option<i64>)> = sqlx::query_as(
        "SELECT (txid::text::bigint), seq, position FROM core.events ORDER BY txid, seq",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

/// The household head of `household`, in instance scope.
async fn head(fx: &Fixture, household: HouseholdId) -> i64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let head: Option<i64> =
        sqlx::query_scalar("SELECT head FROM core.event_household_heads WHERE household_id = $1")
            .bind(household)
            .fetch_optional(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    head.unwrap_or(0)
}

/// Sequences one batch in a transaction of its own and commits; returns the count.
async fn sequence_once(fx: &Fixture) -> u64 {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let n = sequence(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    n
}

/// Sequences until `expected` events have positions. `pg_snapshot_xmin` is cluster-wide,
/// so an unrelated test's open transaction only delays the sequencer here.
async fn sequence_until(fx: &Fixture, expected: u64) -> u64 {
    let mut total = 0;
    for _ in 0..200 {
        total += sequence_once(fx).await;
        if total >= expected {
            return total;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    total
}

#[tokio::test]
async fn lower_txid_committing_later_gets_lower_position_and_is_not_overtaken() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let files = ModuleEvents::new("files", types());

    // T1 inserts E1 and stays open; T2 inserts E2 and commits.
    let mut early = fx.tx("files", a).await;
    let e1 = files
        .publish(
            &mut early,
            NewEvent::new("dev.stube.files.file.created", file(), "{}"),
        )
        .await
        .unwrap();
    let e2 = publish(&fx, a).await;

    assert_eq!(
        sequence_once(&fx).await,
        0,
        "sequenced above an open transaction"
    );
    assert_eq!(positions(&fx, e2).await.0, None);

    early.commit().await.unwrap();
    assert_eq!(sequence_until(&fx, 2).await, 2);

    let (p1, _) = positions(&fx, e1).await;
    let (p2, _) = positions(&fx, e2).await;
    let (p1, p2) = (p1.unwrap(), p2.unwrap());
    assert!(
        p1 < p2,
        "the later-committing lower transaction got {p1}, not < {p2}"
    );
    // Every event got its position only after E1 was ready: nothing was visible before.
    assert_eq!(
        by_txid(&fx)
            .await
            .iter()
            .map(|(_, _, p)| *p)
            .collect::<Vec<_>>(),
        [Some(p1), Some(p2)]
    );
}

#[tokio::test]
async fn two_processes_never_commit_interleaved_positions() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let mut ids = Vec::new();
    for _ in 0..20 {
        ids.push(publish(&fx, a).await);
    }

    // One process holds the sequencer's lock: the other sequences nothing at all.
    let mut holder = fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('stube.events.sequencer'))")
        .fetch_one(holder.conn())
        .await
        .unwrap();
    assert_eq!(sequence_once(&fx).await, 0, "a second leader sequenced");
    holder.rollback().await.unwrap();

    let db_a = fx.db().clone();
    let db_b = fx.db().clone();
    let run = |db: stube_db::Db| async move {
        let mut total = 0_u64;
        for _ in 0..100 {
            let mut tx = db.instance_tx().await.unwrap();
            total += sequence(&mut tx).await.unwrap();
            tx.commit().await.unwrap();
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        total
    };
    let (count_a, count_b) = tokio::join!(run(db_a), run(db_b));
    let mut total = count_a + count_b;
    assert!(total <= 20, "sequenced more events than exist");
    for _ in 0..200 {
        if total >= 20 {
            break;
        }
        total += sequence_once(&fx).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(total, 20);

    let rows = by_txid(&fx).await;
    let positions: Vec<i64> = rows.iter().filter_map(|(_, _, p)| *p).collect();
    assert_eq!(positions.len(), 20, "an event was left unsequenced");
    let mut sorted = positions.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), 20, "two events share a position");
    assert_eq!(
        positions, sorted,
        "positions commit out of transaction-id order"
    );
    // And the events that got a position are the ones that were published.
    let mut published: Vec<Uuid> = ids.iter().map(EventId::uuid).collect();
    published.sort_unstable();
    let mut sequenced: Vec<Uuid> = {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let rows: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM core.events WHERE position IS NOT NULL")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        rows
    };
    sequenced.sort_unstable();
    assert_eq!(sequenced, published);
}

#[tokio::test]
async fn leader_connection_drop_discards_its_positions_and_new_leader_continues() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let e1 = publish(&fx, a).await;
    let e2 = publish(&fx, a).await;

    // The leader sequences, then its connection drops before the commit. Another test's
    // open transaction can hold the cluster-wide horizon, so the leader waits for its
    // batch instead of assuming it is ready.
    let mut leader = fx.db().instance_tx().await.unwrap();
    for _ in 0..200 {
        if sequence(&mut leader).await.unwrap() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(leader);

    assert_eq!(
        positions(&fx, e1).await.0,
        None,
        "a dropped leader kept its positions"
    );
    assert_eq!(positions(&fx, e2).await.0, None);

    // A new leader sequences both, each exactly once, in transaction-id order.
    assert_eq!(sequence_until(&fx, 2).await, 2);
    let (p1, _) = positions(&fx, e1).await;
    let (p2, _) = positions(&fx, e2).await;
    assert!(p1.unwrap() < p2.unwrap());
    assert_eq!(
        by_txid(&fx)
            .await
            .iter()
            .filter(|(_, _, p)| p.is_some())
            .count(),
        2
    );
}

#[tokio::test]
async fn consumers_skip_sequence_gaps() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let e1 = publish(&fx, a).await;
    let e2 = publish(&fx, a).await;
    let e3 = publish(&fx, a).await;
    assert_eq!(sequence_until(&fx, 3).await, 3);

    // A pruned or never-assigned position leaves a hole between e1 and e3.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.events WHERE id = $1")
        .bind(e2.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let patterns = [TypePattern::parse("dev.stube.files.**").unwrap()];
    let (first, second) = {
        let mut tx = fx.db().instance_tx().await.unwrap();
        let first = next_after(tx.conn(), a, 0, &patterns, i64::MAX)
            .await
            .unwrap()
            .expect("no event after 0");
        let second = next_after(tx.conn(), a, first.position, &patterns, i64::MAX)
            .await
            .unwrap()
            .expect("the consumer waited for the gap to be filled");
        tx.commit().await.unwrap();
        (first, second)
    };
    assert_eq!(first.id, e1);
    assert_eq!(
        second.id, e3,
        "the consumer stopped at the missing position"
    );
    assert!(second.position > first.position + 1);
}

#[tokio::test]
async fn open_writing_tx_raises_sequencer_lag() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let metrics = EventMetrics::default();
    assert_eq!(metrics.refresh_lag(fx.db()).await.unwrap(), 0.0);

    // An older, still-open transaction holds the sequencer's horizon.
    let mut holder = fx.db().instance_tx().await.unwrap();
    sqlx::query("SELECT pg_current_xact_id()")
        .fetch_one(holder.conn())
        .await
        .unwrap();
    let _event = publish(&fx, a).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.events SET created_at = now() - interval '30 seconds'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        sequence_once(&fx).await,
        0,
        "sequenced above the open transaction"
    );
    let lag = metrics.refresh_lag(fx.db()).await.unwrap();
    assert!(
        lag >= 29.0,
        "sequencer lag did not follow the open transaction: {lag}"
    );

    holder.rollback().await.unwrap();
    assert_eq!(sequence_until(&fx, 1).await, 1);
    assert_eq!(metrics.refresh_lag(fx.db()).await.unwrap(), 0.0);
}

#[tokio::test]
async fn household_positions_are_dense_per_household() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let mut a_ids = Vec::new();
    for _ in 0..3 {
        a_ids.push(publish(&fx, a).await);
    }
    let mut b_ids = Vec::new();
    for _ in 0..2 {
        b_ids.push(publish(&fx, b).await);
    }
    assert_eq!(sequence_until(&fx, 5).await, 5);

    let mut a_positions = Vec::new();
    for id in &a_ids {
        a_positions.push(positions(&fx, *id).await.1.unwrap());
    }
    assert_eq!(a_positions, [1, 2, 3]);
    let mut b_positions = Vec::new();
    for id in &b_ids {
        b_positions.push(positions(&fx, *id).await.1.unwrap());
    }
    assert_eq!(b_positions, [1, 2]);

    // A later batch continues the household's numbering from its head.
    let a4 = publish(&fx, a).await;
    assert_eq!(sequence_until(&fx, 1).await, 1);
    assert_eq!(positions(&fx, a4).await.1, Some(4));
    assert_eq!(head(&fx, a).await, 4);
    assert_eq!(head(&fx, b).await, 2);
}

#[tokio::test]
async fn other_household_commits_do_not_advance_household_head() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    publish(&fx, a).await;
    assert_eq!(sequence_until(&fx, 1).await, 1);
    assert_eq!(head(&fx, a).await, 1);

    publish(&fx, b).await;
    publish(&fx, b).await;
    assert_eq!(sequence_until(&fx, 2).await, 2);
    assert_eq!(
        head(&fx, a).await,
        1,
        "another household's events advanced A's head"
    );
    assert_eq!(head(&fx, b).await, 2);

    // The head is the highest assigned household_position, whatever the instance order.
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(HouseholdId, i64, i64)> = sqlx::query_as(
        "SELECT e.household_id, max(e.household_position), h.head FROM core.events e \
         JOIN core.event_household_heads h ON h.household_id = e.household_id \
         GROUP BY e.household_id, h.head",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    for (household, highest, stored) in rows {
        assert_eq!(
            highest, stored,
            "{household} head is not its highest position"
        );
    }
}

/// The sequencer's loop sequences without being called by hand.
#[tokio::test]
async fn sequencer_loop_sequences_within_a_second() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let metrics = EventMetrics::default();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let handle = tokio::spawn(sequencer::run_sequencer(
        fx.db().clone(),
        metrics.clone(),
        stopped,
    ));
    let id = publish(&fx, a).await;
    let mut sequenced = None;
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let (Some(position), _) = positions(&fx, id).await {
            sequenced = Some(position);
            break;
        }
    }
    stop.send_replace(true);
    let _ = handle.await;
    assert!(
        sequenced.is_some(),
        "the sequencer loop left the event unsequenced"
    );
    assert_eq!(metrics.lag(), 0.0);
}
