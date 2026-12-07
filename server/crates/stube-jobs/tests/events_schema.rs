//! Row-level security of the event tables (task 11.1): a household transaction sees only
//! its own events and lanes and none of the subscriber watermarks.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::Fixture;
use stube_db::invariants;
use stube_sdk::HouseholdId;
use uuid::Uuid;

/// Writes an unsequenced event in `household`, as a publish would.
async fn event(fx: &Fixture, household: HouseholdId) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = fx.tx("files", household).await;
    sqlx::query(
        "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
         VALUES ($1, $2, 'dev.stube.files.file.created', 'files', 'stube:files:file:x', '{}')",
    )
    .bind(id)
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn subscription_and_lanes(fx: &Fixture, households: &[HouseholdId]) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.event_subscriptions (subscriber, scanned, last_seen_at) \
         VALUES ('photos.indexer', 0, now())",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    for household in households {
        sqlx::query(
            "INSERT INTO core.event_lanes (subscriber, household_id, position, target) \
             VALUES ('photos.indexer', $1, 0, 1)",
        )
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn household_tx_sees_only_its_events() {
    let fx = Fixture::new().await;
    invariants::check_schema(fx.db()).await.unwrap();
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let a_event = event(&fx, a).await;
    event(&fx, b).await;

    let mut tx = fx.tx("files", a).await;
    let seen: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM core.events")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, [a_event]);

    let foreign = sqlx::query(
        "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
         VALUES ($1, $2, 'dev.stube.files.file.created', 'files', 'stube:files:file:x', '{}')",
    )
    .bind(Uuid::now_v7())
    .bind(b)
    .execute(tx.conn())
    .await;
    assert!(foreign.is_err(), "published into another household");
}

#[tokio::test]
async fn instance_tx_cannot_insert_event() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;

    let mut tx = fx.db().instance_tx().await.unwrap();
    let inserted = sqlx::query(
        "INSERT INTO core.events (id, household_id, type, module, subject, envelope) \
         VALUES ($1, $2, 'dev.stube.files.file.created', 'files', 'stube:files:file:x', '{}')",
    )
    .bind(Uuid::now_v7())
    .bind(a)
    .execute(tx.conn())
    .await;
    tx.rollback().await.unwrap();

    assert!(
        inserted.is_err(),
        "an instance transaction wrote an event outside a producer's household transaction"
    );
}

#[tokio::test]
async fn household_tx_sees_only_its_lanes() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    subscription_and_lanes(&fx, &[a, b]).await;

    let mut tx = fx.tx("photos", a).await;
    let seen: Vec<HouseholdId> = sqlx::query_scalar("SELECT household_id FROM core.event_lanes")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(seen, [a]);
    let moved = sqlx::query("UPDATE core.event_lanes SET position = 1")
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(moved, 1, "advanced a lane of another household");
}

#[tokio::test]
async fn household_tx_cannot_read_event_subscriptions() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    subscription_and_lanes(&fx, &[a]).await;

    let mut tx = fx.tx("photos", a).await;
    let seen: Vec<String> = sqlx::query_scalar("SELECT subscriber FROM core.event_subscriptions")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert!(seen.is_empty(), "a household read {seen:?}");
    let scanned = sqlx::query("UPDATE core.event_subscriptions SET scanned = 99")
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(scanned, 0);
}
