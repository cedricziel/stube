//! Snapshot backfill lane startup integration tests.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{Done, Fixture};
use stube_jobs::KindRegistry;
use stube_jobs::backfill::{KIND, on_lifecycle, start_for_new_lanes};
use stube_jobs::subscriptions::Subscriptions;
use stube_jobs::subscriptions::register_subscriptions;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::JobKind;
use stube_sdk::{BoxFuture, CORE_ID};

struct Ignore;

impl EventHandler for Ignore {
    fn handle<'a>(
        &'a self,
        _tx: &'a mut DeliveryTx,
        _event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), stube_sdk::jobs::ErrorCode>> {
        Box::pin(async { Ok(()) })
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
                Arc::new(Ignore),
            )
            .backfill(),
        )
        .unwrap();
    subscriptions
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
