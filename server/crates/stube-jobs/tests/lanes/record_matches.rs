//! Trusted Records comparison matches on household lanes (G10).

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{DeliverError, Delivered, deliver_lane};
use stube_jobs::subscriptions::{SubscriberInfo, Subscriptions};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, Events, NewEvent, SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, CORE_ID, GlobalId, HouseholdId};
use uuid::Uuid;

use super::{SERIAL, claim, lane, register, route_all, sequence_all};
use crate::common::Fixture;

const UPDATED: &str = "dev.stube.records.record.updated";
const PANTRY: &str = "workflows.pantry";
const OTHER: &str = "workflows.other";

type MatchSeen = (Uuid, i64, String, i64, String);
type Observed = (String, Option<i64>, Value, Vec<MatchSeen>);
type Crossing = (Uuid, i64, i64);
type Consumer = Option<&'static str>;
type Seed = (Uuid, i64, Consumer, &'static str, Uuid, Vec<Crossing>);
type Ids = (Uuid, Uuid, Uuid);

#[derive(Clone)]
struct Probe(Arc<Mutex<Vec<Observed>>>, bool);

impl EventHandler for Probe {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        ev: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let matches: Vec<MatchSeen> = tx
                .record_matches()
                .iter()
                .map(|m| {
                    (
                        m.binding(),
                        m.generation(),
                        m.row().to_string(),
                        m.revision(),
                        format!("{m:?}"),
                    )
                })
                .collect();
            let fail = self.1 && self.0.lock().unwrap().is_empty();
            let entry = (
                ev.subject.to_string(),
                ev.subject_version,
                ev.data.clone(),
                matches,
            );
            self.0.lock().unwrap().push(entry);
            if fail {
                return Err(ErrorCode::PAYLOAD_INVALID);
            }
            Ok(())
        })
    }
}

async fn exec(fx: &Fixture, household: HouseholdId, sql: String) {
    let mut tx = fx.tx("core", household).await;
    let run = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
    run.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

async fn seed_records(
    fx: &Fixture,
    household: HouseholdId,
    module: &str,
    column_ids: Ids,
    row: Uuid,
) {
    let h = household.uuid();
    let (collection, stock, minimum) = column_ids;
    let cells = json!({ stock.to_string(): "19.75", minimum.to_string(): "25.00" });
    let sql = format!(
        "INSERT INTO core.record_collections (household_id, module, id, title, owner_id) VALUES ('{h}', '{module}', '{collection}', 'Pantry', gen_random_uuid()) ON CONFLICT DO NOTHING; INSERT INTO core.record_fields (household_id, module, collection_id, id, name, kind, ordinal) VALUES ('{h}', '{module}', '{collection}', '{stock}', 'Stock', 'decimal', 0), ('{h}', '{module}', '{collection}', '{minimum}', 'Minimum', 'decimal', 1) ON CONFLICT DO NOTHING; INSERT INTO core.record_rows (household_id, module, collection_id, id, revision, cells) VALUES ('{h}', '{module}', '{collection}', '{row}', 2, '{cells}'::jsonb) ON CONFLICT DO NOTHING"
    );
    exec(fx, household, sql).await;
}

async fn seed_binding(fx: &Fixture, household: HouseholdId, column_ids: Ids, seed: &Seed) {
    let h = household.uuid();
    let (binding, generation, consumer, module, row, crossings) = seed;
    let consumer = (*consumer).map_or_else(|| "NULL".to_owned(), |name| format!("'{name}'"));
    let (collection, stock, minimum) = column_ids;
    let mut sql = format!(
        "INSERT INTO core.record_comparisons (household_id, binding_id, generation, module, collection_id, row_id, stock_field_id, minimum_field_id, creator_id, consumer) VALUES ('{h}', '{binding}', {generation}, '{module}', '{collection}', '{row}', '{stock}', '{minimum}', gen_random_uuid(), {consumer});"
    );
    for &(event, crossing_generation, revision) in crossings {
        write!(
            sql,
            "INSERT INTO core.record_crossings (household_id, binding_id, generation, event_id, module, row_id, revision) VALUES ('{h}', '{binding}', {crossing_generation}, '{event}', '{module}', '{row}', {revision});"
        )
        .unwrap();
    }
    exec(fx, household, sql).await;
}

async fn receipts(fx: &Fixture, household: HouseholdId) -> Vec<(Uuid, Uuid)> {
    let mut tx = fx.tx("core", household).await;
    let query =
        sqlx::query_as("SELECT binding_id, event_id FROM core.record_crossings ORDER BY 1, 2");
    let rows: Vec<(Uuid, Uuid)> = query.fetch_all(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn deliver(fx: &Fixture, info: &SubscriberInfo, subscriber: &str) -> Delivered {
    let claimed = claim(fx, subscriber, 1).await;
    assert_eq!(claimed.len(), 1);
    deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap()
}

#[expect(clippy::too_many_lines, reason = "one end-to-end lane scenario")]
#[tokio::test]
async fn foreign_receipt_never_claimed() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;

    let column_ids = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let row_event = Uuid::now_v7();
    let row_other = Uuid::now_v7();
    seed_records(&fx, a, "tables", column_ids, row_event).await;
    seed_records(&fx, a, "tables", column_ids, row_other).await;
    seed_records(&fx, a, "other", column_ids, row_event).await;
    seed_records(&fx, b, "tables", column_ids, row_event).await;

    let pantry_probe = Probe(Arc::default(), true);
    let other_probe = Probe(Arc::default(), false);
    let mut subs = Subscriptions::new();
    for (name, probe) in [(PANTRY, pantry_probe.clone()), (OTHER, other_probe.clone())] {
        let subscriber = EventSubscriber::new(name, [UPDATED], Arc::new(probe)).record_matches();
        subs.register("workflows", subscriber).unwrap();
    }
    subs.register(
        CORE_ID,
        EventSubscriber::new(
            "core.instance-probe",
            [UPDATED],
            Arc::new(other_probe.clone()),
        )
        .scope(SubscriberScope::Instance),
    )
    .unwrap();
    register(&fx, &subs).await;

    let collection = column_ids.0;
    let data = json!({
        "collection_id": format!("stube:tables:collection:{collection}"),
        "revision": 2,
        "changed_field_ids": [column_ids.1],
    });
    let subject = GlobalId::from_parts("tables", "record", row_event).unwrap();
    let event = NewEvent::new(UPDATED, subject, data.to_string()).subject_version(2);
    let mut tx = fx.tx("core", a).await;
    let event = ModuleEvents::records()
        .publish(&mut tx, event)
        .await
        .unwrap()
        .uuid();
    tx.commit().await.unwrap();

    let next_id = Uuid::now_v7;
    let (
        binding,
        bad_event,
        stale_generation,
        wrong_subject,
        wrong_module,
        wrong_revision,
        unowned,
    ) = (
        next_id(),
        next_id(),
        next_id(),
        next_id(),
        next_id(),
        next_id(),
        next_id(),
    );
    let consumer = Some(PANTRY);
    let both = vec![(event, 1, 2), (bad_event, 1, 2)];
    let setups: [Seed; 6] = [
        (binding, 1, consumer, "tables", row_event, both),
        (
            stale_generation,
            2,
            consumer,
            "tables",
            row_event,
            vec![(event, 1, 2)],
        ),
        (
            wrong_subject,
            1,
            consumer,
            "tables",
            row_other,
            vec![(event, 1, 2)],
        ),
        (
            wrong_module,
            1,
            consumer,
            "other",
            row_event,
            vec![(event, 1, 2)],
        ),
        (
            wrong_revision,
            1,
            consumer,
            "tables",
            row_event,
            vec![(event, 1, 1)],
        ),
        (unowned, 1, None, "tables", row_event, vec![(event, 1, 2)]),
    ];
    for entry in setups {
        seed_binding(&fx, a, column_ids, &entry).await;
    }
    let foreign = (
        binding,
        1,
        consumer,
        "tables",
        row_event,
        vec![(event, 1, 2)],
    );
    seed_binding(&fx, b, column_ids, &foreign).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let info = subs.get(OTHER).unwrap();
    assert_eq!(deliver(&fx, info, OTHER).await, Delivered::Advanced);
    let seen = other_probe.0.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].3.is_empty(), "other subscriber saw a match");
    let remaining = receipts(&fx, a).await;
    assert!(
        remaining.contains(&(binding, event)),
        "other consumed receipt"
    );

    let info = subs.get(PANTRY).unwrap();
    let claimed = claim(&fx, PANTRY, 1).await;
    assert_eq!(claimed.len(), 1);
    let before = lane(&fx, PANTRY, a).await;
    assert!(matches!(
        deliver_lane(fx.db(), subs.get(OTHER).unwrap(), &[], &claimed[0]).await,
        Err(DeliverError::Mismatch)
    ));
    assert_eq!(lane(&fx, PANTRY, a).await, before);
    assert!(pantry_probe.0.lock().unwrap().is_empty());
    assert_eq!(other_probe.0.lock().unwrap().len(), 1);
    assert!(matches!(
        deliver_lane(
            fx.db(),
            subs.get("core.instance-probe").unwrap(),
            &[],
            &claimed[0],
        )
        .await,
        Err(DeliverError::Mismatch)
    ));
    assert_eq!(lane(&fx, PANTRY, a).await, before);
    assert!(pantry_probe.0.lock().unwrap().is_empty());
    assert_eq!(
        other_probe.0.lock().unwrap().len(),
        1,
        "handler ran on a cross-scope claim"
    );
    assert_eq!(
        deliver_lane(fx.db(), info, &[], &claimed[0]).await.unwrap(),
        Delivered::Failed
    );
    assert_eq!(lane(&fx, PANTRY, a).await, before);
    let remaining = receipts(&fx, a).await;
    assert!(
        remaining.contains(&(binding, event)),
        "failed consumed receipt"
    );

    let sql = format!(
        "UPDATE core.event_lanes SET next_attempt_at = now() WHERE subscriber = '{PANTRY}'"
    );
    exec(&fx, a, sql).await;
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Advanced);
    let after = lane(&fx, PANTRY, a).await;
    assert_eq!(after.0, after.1, "cursor did not advance");
    assert!(after.0 > before.0);

    let seen = pantry_probe.0.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "both attempts delivered");
    let expected_subject = format!("stube:tables:record:{row_event}");
    for (subject, version, observed, matches) in &seen {
        assert_eq!(subject, &expected_subject);
        assert_eq!(*version, Some(2));
        assert_eq!(observed, &data);
        let text = observed.to_string();
        assert!(!text.contains("19.75") && !text.contains("25.00"));
        assert_eq!(matches.len(), 1, "expected one trusted match");
        let (matched_binding, generation, row, revision, debug) = &matches[0];
        assert_eq!(*matched_binding, binding);
        assert_eq!(*generation, 1);
        assert_eq!(row, &expected_subject);
        assert_eq!(*revision, 2);
        assert!(!debug.contains(&binding.to_string()));
        assert!(!debug.contains(&row_event.to_string()));
    }
    let mut remaining = receipts(&fx, a).await;
    remaining.sort_unstable();
    let mut wanted = vec![
        (binding, bad_event),
        (stale_generation, event),
        (wrong_subject, event),
        (wrong_module, event),
        (wrong_revision, event),
        (unowned, event),
    ];
    wanted.sort_unstable();
    assert_eq!(remaining, wanted, "invalid receipt was claimed");
    let foreign_remaining = receipts(&fx, b).await;
    assert_eq!(
        foreign_remaining,
        [(binding, event)],
        "foreign receipt claimed"
    );
}

#[tokio::test]
async fn wrong_collection_keeps_receipt() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let column_ids = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let row_event = Uuid::now_v7();
    seed_records(&fx, a, "tables", column_ids, row_event).await;

    let probe = Probe(Arc::default(), false);
    let mut subs = Subscriptions::new();
    let subscriber =
        EventSubscriber::new(PANTRY, [UPDATED], Arc::new(probe.clone())).record_matches();
    subs.register("workflows", subscriber).unwrap();
    register(&fx, &subs).await;

    let wrong = GlobalId::from_parts("tables", "collection", Uuid::now_v7()).unwrap();
    let data = [
        json!({"revision": 2, "changed_field_ids": [column_ids.1]}),
        json!({"collection_id": "malformed", "revision": 2, "changed_field_ids": [column_ids.1]}),
        json!({"collection_id": 42, "revision": 2, "changed_field_ids": [column_ids.1]}),
        json!({"collection_id": wrong.to_string(), "revision": 2, "changed_field_ids": [column_ids.1]}),
    ];
    let mut crossings = Vec::new();
    for data in data {
        let subject = GlobalId::from_parts("tables", "record", row_event).unwrap();
        let event = NewEvent::new(UPDATED, subject, data.to_string()).subject_version(2);
        let mut tx = fx.tx("core", a).await;
        let event = ModuleEvents::records()
            .publish(&mut tx, event)
            .await
            .unwrap()
            .uuid();
        tx.commit().await.unwrap();
        crossings.push((event, 1, 2));
    }
    let binding = Uuid::now_v7();
    let seed = (
        binding,
        1,
        Some(PANTRY),
        "tables",
        row_event,
        crossings.clone(),
    );
    seed_binding(&fx, a, column_ids, &seed).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let info = subs.get(PANTRY).unwrap();
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Advanced);
    let observations = probe.0.lock().unwrap().clone();
    assert_eq!(observations.len(), 4, "not all events delivered");
    for (_, _, _, matches) in &observations {
        assert!(matches.is_empty(), "invalid collection matched");
    }
    let mut remaining = receipts(&fx, a).await;
    remaining.sort_unstable();
    let mut wanted: Vec<_> = crossings
        .iter()
        .map(|&(event, _, _)| (binding, event))
        .collect();
    wanted.sort_unstable();
    assert_eq!(remaining, wanted, "invalid collection consumed receipt");
}
