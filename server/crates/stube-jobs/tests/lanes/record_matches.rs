//! Trusted Records comparison matches on household lanes (G10).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{Delivered, deliver_lane};
use stube_jobs::subscriptions::{SubscriberInfo, Subscriptions};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, Events, NewEvent,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, GlobalId, HouseholdId};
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

async fn seed_records(fx: &Fixture, household: HouseholdId, module: &str, ids: Ids, row: Uuid) {
    let h = household.uuid();
    let (collection, stock, minimum) = ids;
    let cells = json!({ stock.to_string(): "19.75", minimum.to_string(): "25.00" });
    let sql = format!(
        "INSERT INTO core.record_collections (household_id, module, id, title, owner_id) VALUES ('{h}', '{module}', '{collection}', 'Pantry', gen_random_uuid()) ON CONFLICT DO NOTHING; INSERT INTO core.record_fields (household_id, module, collection_id, id, name, kind, ordinal) VALUES ('{h}', '{module}', '{collection}', '{stock}', 'Stock', 'decimal', 0), ('{h}', '{module}', '{collection}', '{minimum}', 'Minimum', 'decimal', 1) ON CONFLICT DO NOTHING; INSERT INTO core.record_rows (household_id, module, collection_id, id, revision, cells) VALUES ('{h}', '{module}', '{collection}', '{row}', 2, '{cells}'::jsonb) ON CONFLICT DO NOTHING"
    );
    exec(fx, household, sql).await;
}

async fn seed_binding(fx: &Fixture, household: HouseholdId, ids: Ids, seed: &Seed) {
    let h = household.uuid();
    let (id, generation, consumer, module, row, crossings) = seed;
    let consumer = (*consumer).map_or_else(|| "NULL".to_owned(), |name| format!("'{name}'"));
    let (collection, stock, minimum) = ids;
    let mut sql = format!(
        "INSERT INTO core.record_comparisons (household_id, binding_id, generation, module, collection_id, row_id, stock_field_id, minimum_field_id, creator_id, consumer) VALUES ('{h}', '{id}', {generation}, '{module}', '{collection}', '{row}', '{stock}', '{minimum}', gen_random_uuid(), {consumer});"
    );
    for &(event, generation, revision) in crossings {
        sql.push_str(&format!("INSERT INTO core.record_crossings (household_id, binding_id, generation, event_id, module, row_id, revision) VALUES ('{h}', '{id}', {generation}, '{event}', '{module}', '{row}', {revision});"));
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
    let alter = "ALTER TABLE core.record_comparisons ADD COLUMN IF NOT EXISTS consumer text";
    exec(&fx, a, alter.to_owned()).await;

    let ids = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let row_a = Uuid::now_v7();
    let row_b = Uuid::now_v7();
    seed_records(&fx, a, "tables", ids, row_a).await;
    seed_records(&fx, a, "tables", ids, row_b).await;
    seed_records(&fx, a, "other", ids, row_a).await;
    seed_records(&fx, b, "tables", ids, row_a).await;

    let pantry = Probe(Arc::default(), true);
    let other = Probe(Arc::default(), false);
    let mut subs = Subscriptions::new();
    for (name, probe) in [(PANTRY, pantry.clone()), (OTHER, other.clone())] {
        let sub = EventSubscriber::new(name, [UPDATED], Arc::new(probe)).record_matches();
        subs.register("workflows", sub).unwrap();
    }
    register(&fx, &subs).await;

    let collection = ids.0;
    let data = json!({
        "collection_id": format!("stube:tables:collection:{collection}"),
        "revision": 2,
        "changed_field_ids": [ids.1],
    });
    let subject = GlobalId::from_parts("tables", "record", row_a).unwrap();
    let event = NewEvent::new(UPDATED, subject, data.to_string()).subject_version(2);
    let mut tx = fx.tx("core", a).await;
    let event = ModuleEvents::records()
        .publish(&mut tx, event)
        .await
        .unwrap()
        .uuid();
    tx.commit().await.unwrap();

    let next = Uuid::now_v7;
    let (binding, ev_bad, stale, subj_bad, mod_bad, rev_bad, unowned) =
        (next(), next(), next(), next(), next(), next(), next());
    let p = Some(PANTRY);
    let both = vec![(event, 1, 2), (ev_bad, 1, 2)];
    let seeds: [Seed; 6] = [
        (binding, 1, p, "tables", row_a, both),
        (stale, 2, p, "tables", row_a, vec![(event, 1, 2)]),
        (subj_bad, 1, p, "tables", row_b, vec![(event, 1, 2)]),
        (mod_bad, 1, p, "other", row_a, vec![(event, 1, 2)]),
        (rev_bad, 1, p, "tables", row_a, vec![(event, 1, 1)]),
        (unowned, 1, None, "tables", row_a, vec![(event, 1, 2)]),
    ];
    for seed in seeds {
        seed_binding(&fx, a, ids, &seed).await;
    }
    let foreign = (binding, 1, p, "tables", row_a, vec![(event, 1, 2)]);
    seed_binding(&fx, b, ids, &foreign).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let info = subs.get(OTHER).unwrap();
    assert_eq!(deliver(&fx, info, OTHER).await, Delivered::Advanced);
    let seen = other.0.lock().unwrap().clone();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].3.is_empty(), "other subscriber saw a match");
    let left = receipts(&fx, a).await;
    assert!(left.contains(&(binding, event)), "other consumed receipt");

    let info = subs.get(PANTRY).unwrap();
    let before = lane(&fx, PANTRY, a).await;
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Failed);
    assert_eq!(lane(&fx, PANTRY, a).await, before);
    let left = receipts(&fx, a).await;
    assert!(left.contains(&(binding, event)), "failed consumed receipt");

    let sql = format!(
        "UPDATE core.event_lanes SET next_attempt_at = now() WHERE subscriber = '{PANTRY}'"
    );
    exec(&fx, a, sql).await;
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Advanced);
    let after = lane(&fx, PANTRY, a).await;
    assert_eq!(after.0, after.1, "cursor did not advance");
    assert!(after.0 > before.0);

    let seen = pantry.0.lock().unwrap().clone();
    assert_eq!(seen.len(), 2, "both attempts delivered");
    let expected_subject = format!("stube:tables:record:{row_a}");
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
        assert!(!debug.contains(&row_a.to_string()));
    }
    let mut left = receipts(&fx, a).await;
    left.sort_unstable();
    let mut wanted = vec![
        (binding, ev_bad),
        (stale, event),
        (subj_bad, event),
        (mod_bad, event),
        (rev_bad, event),
        (unowned, event),
    ];
    wanted.sort_unstable();
    assert_eq!(left, wanted, "invalid receipt was claimed");
    let b_left = receipts(&fx, b).await;
    assert_eq!(b_left, [(binding, event)], "foreign receipt claimed");
}
