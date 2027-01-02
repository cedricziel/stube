//! The sequencer (D7): assigns final positions in transaction-id order, from one
//! sequencing transaction at a time across all processes.
//!
//! `seq` is allocated at insert time, so reading by `seq` could skip an event whose
//! producer commits later. Positions are therefore taken only for events whose
//! transaction is below the oldest still-running one: no lower-ordered event can appear
//! afterwards. Leadership is a transaction-scoped advisory lock, so a process whose
//! connection drops loses its lock and its uncommitted positions together.

use std::collections::HashMap;
use std::time::Duration;

use stube_db::{Db, InstanceTx};
use stube_sdk::HouseholdId;
use stube_sdk::events::EventId;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use crate::held_back::{HeldBack, Note};
use crate::metrics::EventMetrics;
use crate::wakeup::{listen, wakeup};

/// Events sequenced per transaction.
pub const BATCH: i64 = 1000;

/// The channel the router and the SSE hub wake on after a batch committed.
pub const NOTIFY: &str = "core_events_sequenced";

/// The channel producers notify on commit (D7).
const PRODUCED: &str = "core_events";

/// The advisory lock one sequencing transaction holds.
const LOCK: &str = "stube.events.sequencer";

/// How long an idle sequencer sleeps before it looks again.
pub const POLL: Duration = Duration::from_secs(1);

/// How long it waits while an unsequenced event is blocked by an open transaction.
pub const BLOCKED_POLL: Duration = Duration::from_millis(100);

/// Assigns positions to every event that can no longer be overtaken, in transaction-id
/// order, together with its household's dense `household_position`, and wakes the
/// router. Returns how many it sequenced; none when another process is the leader or
/// nothing is ready yet.
///
/// # Errors
///
/// The database failed.
pub async fn sequence(tx: &mut InstanceTx) -> Result<u64, sqlx::Error> {
    let leader: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtext($1))")
        .bind(LOCK)
        .fetch_one(tx.conn())
        .await?;
    if !leader {
        return Ok(0);
    }
    let ready: Vec<(EventId, HouseholdId)> = sqlx::query_as(
        "SELECT id, household_id FROM core.events \
         WHERE position IS NULL AND txid < pg_snapshot_xmin(pg_current_snapshot()) \
         ORDER BY txid, seq LIMIT $1 FOR UPDATE",
    )
    .bind(BATCH)
    .fetch_all(tx.conn())
    .await?;
    if ready.is_empty() {
        return Ok(0);
    }
    let count = i64::try_from(ready.len()).unwrap_or(i64::MAX);
    let positions: Vec<i64> =
        sqlx::query_scalar("SELECT nextval('core.event_position') FROM generate_series(1, $1)")
            .bind(count)
            .fetch_all(tx.conn())
            .await?;
    let households: Vec<Uuid> = ready.iter().map(|(_, h)| h.uuid()).collect();
    let heads: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT household_id, head FROM core.event_household_heads \
         WHERE household_id = ANY($1)",
    )
    .bind(&households)
    .fetch_all(tx.conn())
    .await?;
    // Dense per household: each event continues its household's numbering, so a client
    // resuming from a household position never sees a hole (D8).
    let mut next: HashMap<Uuid, i64> = heads.into_iter().collect();
    let household_positions: Vec<i64> = ready
        .iter()
        .map(|(_, household)| {
            let head = next.entry(household.uuid()).or_insert(0);
            *head += 1;
            *head
        })
        .collect();
    let ids: Vec<Uuid> = ready.iter().map(|(id, _)| id.uuid()).collect();
    sqlx::query(
        "UPDATE core.events e SET position = p.position, household_position = p.household_position \
         FROM unnest($1::uuid[], $2::bigint[], $3::bigint[]) \
              AS p(id, position, household_position) \
         WHERE e.id = p.id",
    )
    .bind(&ids)
    .bind(&positions)
    .bind(&household_positions)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO core.event_household_heads (household_id, head) \
         SELECT household_id, max(household_position) FROM core.events \
         WHERE id = ANY($1) GROUP BY household_id \
         ON CONFLICT (household_id) DO UPDATE SET head = EXCLUDED.head",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await?;
    let Some(last) = positions.last() else {
        return Ok(0);
    };
    // Delivered only on commit, so no consumer wakes before the positions exist.
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(NOTIFY)
        .bind(last.to_string())
        .execute(tx.conn())
        .await?;
    Ok(u64::try_from(ready.len()).unwrap_or(u64::MAX))
}

/// Runs the sequencer until `stop` turns true: a batch per transaction, one more while
/// batches come back full, and the lag gauge refreshed between passes.
pub async fn run_sequencer(db: Db, metrics: EventMetrics, mut stop: watch::Receiver<bool>) {
    let mut listener = listen(&db, PRODUCED).await;
    let mut held = HeldBack::default();
    loop {
        if *stop.borrow() {
            return;
        }
        loop {
            match sequence_batch(&db).await {
                Ok(sequenced) => {
                    if sequenced < u64::try_from(BATCH).unwrap_or(u64::MAX) {
                        break;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "sequencing failed");
                    break;
                }
            }
        }
        // Ready-but-blocked events (an open transaction holds the horizon) must be picked
        // up promptly: the notification that woke this pass will not come again.
        let blocked = match metrics.refresh_lag(&db).await {
            Ok(lag) => {
                let age = Duration::try_from_secs_f64(lag).unwrap_or_default();
                match held.note(age, Instant::now()) {
                    Some(Note::Waiting) => {
                        let events = waiting(&db).await.ok();
                        tracing::warn!(
                            seconds = age.as_secs(),
                            events,
                            "events wait for an open transaction on the PostgreSQL server; \
                             search, activity and clean-up are behind"
                        );
                    }
                    Some(Note::Resumed) => tracing::info!("events are delivered again"),
                    None => {}
                }
                lag > 0.0
            }
            Err(error) => {
                tracing::warn!(%error, "refreshing the sequencer lag failed");
                false
            }
        };
        let wait = if blocked { BLOCKED_POLL } else { POLL };
        tokio::select! {
            () = wakeup(&mut listener) => {}
            () = tokio::time::sleep(wait) => {}
            changed = stop.changed() => if changed.is_err() || *stop.borrow() { return },
        }
    }
}

/// How many events have no position yet.
async fn waiting(db: &Db) -> Result<i64, stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    let events = sqlx::query_scalar("SELECT count(*) FROM core.events WHERE position IS NULL")
        .fetch_one(tx.conn())
        .await?;
    tx.commit().await?;
    Ok(events)
}

/// One sequencing transaction, committed; returns how many events it sequenced.
async fn sequence_batch(db: &Db) -> Result<u64, stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    let sequenced = sequence(&mut tx).await?;
    tx.commit().await?;
    Ok(sequenced)
}
