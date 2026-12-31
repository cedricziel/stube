//! Trusted Records comparison matches on household lanes (G10).

use std::fmt::Write as _;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{DeliverError, Delivered, deliver_lane};
use stube_jobs::subscriptions::{SubscriberInfo, Subscriptions};
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, Events, NewEvent, RecordMatch,
    SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, CORE_ID, GlobalId, HouseholdId};
use uuid::Uuid;

use super::{SERIAL, claim, lane, register, route_all, sequence_all};
use crate::common::Fixture;

const UPDATED: &str = "dev.stube.records.record.updated";
const PANTRY: &str = "workflows.pantry";
const OTHER: &str = "workflows.other";

type OriginSeen = (HouseholdId, Uuid, String, Option<Uuid>);
type MatchSeen = (Uuid, i64, String, i64, String, Option<OriginSeen>);
type Observed = (String, Option<i64>, Value, Vec<MatchSeen>, Vec<RecordMatch>);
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
            let mints = tx.record_matches().to_vec();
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
                        m.origin().map(|(household, event, subscriber, approval)| {
                            (household, event, subscriber.to_owned(), approval)
                        }),
                    )
                })
                .collect();
            let fail = self.1 && self.0.lock().unwrap().is_empty();
            let entry = (
                ev.subject.to_string(),
                ev.subject_version,
                ev.data.clone(),
                matches,
                mints,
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

async fn seed_approval(
    fx: &Fixture,
    household: HouseholdId,
    column_ids: Ids,
    row: Uuid,
    binding: Uuid,
    generation: i64,
    approval: Uuid,
) {
    let h = household.uuid();
    let (collection, stock, minimum) = column_ids;
    let target = format!("stube:tasks:list:{}", Uuid::now_v7());
    let sql = format!(
        "INSERT INTO core.record_approvals (household_id, binding_id, approval_id, rule, generation, module, collection_id, row_id, stock_field_id, minimum_field_id, creator_id, consumer, approved_scopes, action, target, input) VALUES ('{h}', '{binding}', '{approval}', 'workflows.rule', {generation}, 'tables', '{collection}', '{row}', '{stock}', '{minimum}', gen_random_uuid(), '{PANTRY}', ARRAY['workflows'], 'tasks.add-shopping-item', '{target}', '{{}}'::jsonb)"
    );
    exec(fx, household, sql).await;
}

#[expect(
    clippy::too_many_arguments,
    reason = "test fixture mirrors one crossing row"
)]
async fn seed_crossing(
    fx: &Fixture,
    household: HouseholdId,
    binding: Uuid,
    generation: i64,
    module: &str,
    row: Uuid,
    event: Uuid,
    revision: i64,
) {
    let h = household.uuid();
    let sql = format!(
        "INSERT INTO core.record_crossings (household_id, binding_id, generation, event_id, module, row_id, revision) VALUES ('{h}', '{binding}', {generation}, '{event}', '{module}', '{row}', {revision});"
    );
    exec(fx, household, sql).await;
}

async fn crossing_stamps(fx: &Fixture, household: HouseholdId) -> Vec<(Uuid, Option<Uuid>)> {
    let mut tx = fx.tx("core", household).await;
    let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "SELECT binding_id, approval_id FROM core.record_crossings ORDER BY binding_id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

async fn live_approval(fx: &Fixture, household: HouseholdId, binding: Uuid) -> Option<Uuid> {
    let mut tx = fx.tx("core", household).await;
    let approval: Option<Uuid> = sqlx::query_scalar(
        "SELECT approval_id FROM core.record_approvals WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(household.uuid())
    .bind(binding)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    approval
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
    for (subject, version, observed, matches, _) in &seen {
        assert_eq!(subject, &expected_subject);
        assert_eq!(*version, Some(2));
        assert_eq!(observed, &data);
        let text = observed.to_string();
        assert!(!text.contains("19.75") && !text.contains("25.00"));
        assert_eq!(matches.len(), 1, "expected one trusted match");
        let (matched_binding, generation, row, revision, debug, origin) = &matches[0];
        assert_eq!(*matched_binding, binding);
        assert_eq!(*generation, 1);
        assert_eq!(row, &expected_subject);
        assert_eq!(*revision, 2);
        assert!(!debug.contains(&binding.to_string()));
        assert!(!debug.contains(&row_event.to_string()));
        assert_eq!(
            origin,
            &Some((a, event, PANTRY.to_owned(), None)),
            "unapproved legacy receipt has no authority"
        );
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
    for (_, _, _, matches, _) in &observations {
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

#[expect(clippy::too_many_lines, reason = "one end-to-end lane scenario")]
#[tokio::test]
async fn consumed_match_keeps_its_original_approval() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let b = fx.household("B").await;
    let column_ids = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let row_event = Uuid::now_v7();
    seed_records(&fx, a, "tables", column_ids, row_event).await;
    seed_records(&fx, b, "tables", column_ids, row_event).await;

    let probe = Probe(Arc::default(), true);
    let mut subs = Subscriptions::new();
    let subscriber =
        EventSubscriber::new(PANTRY, [UPDATED], Arc::new(probe.clone())).record_matches();
    subs.register("workflows", subscriber).unwrap();
    register(&fx, &subs).await;

    let data = json!({
        "collection_id": format!("stube:tables:collection:{}", column_ids.0),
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

    let (
        paid_binding,
        plain_binding,
        foreign_binding,
        approval,
        replacement,
        later,
        foreign_approval,
    ) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let no_crossings: Vec<Crossing> = Vec::new();
    let paid_seed = (
        paid_binding,
        1,
        Some(PANTRY),
        "tables",
        row_event,
        no_crossings.clone(),
    );
    let plain_seed = (
        plain_binding,
        1,
        Some(PANTRY),
        "tables",
        row_event,
        no_crossings.clone(),
    );
    let foreign_seed = (
        foreign_binding,
        1,
        Some(PANTRY),
        "tables",
        row_event,
        no_crossings,
    );
    seed_binding(&fx, a, column_ids, &paid_seed).await;
    seed_approval(&fx, a, column_ids, row_event, paid_binding, 1, approval).await;
    seed_crossing(&fx, a, paid_binding, 1, "tables", row_event, event, 2).await;

    let h = a.uuid();
    let sql = format!(
        "UPDATE core.record_approvals SET approval_id = '{replacement}' WHERE household_id = '{h}' AND binding_id = '{paid_binding}'"
    );
    exec(&fx, a, sql).await;

    seed_binding(&fx, a, column_ids, &plain_seed).await;
    seed_crossing(&fx, a, plain_binding, 1, "tables", row_event, event, 2).await;

    seed_binding(&fx, b, column_ids, &foreign_seed).await;
    seed_approval(
        &fx,
        b,
        column_ids,
        row_event,
        foreign_binding,
        1,
        foreign_approval,
    )
    .await;
    seed_crossing(&fx, b, foreign_binding, 1, "tables", row_event, event, 2).await;

    let expected_stamps = {
        let mut stamps = vec![(paid_binding, Some(approval)), (plain_binding, None)];
        stamps.sort_unstable();
        stamps
    };
    assert_eq!(
        crossing_stamps(&fx, a).await,
        expected_stamps,
        "crossings were not stamped when committed"
    );
    assert_eq!(
        crossing_stamps(&fx, b).await,
        [(foreign_binding, Some(foreign_approval))]
    );
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let info = subs.get(PANTRY).unwrap();
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Failed);
    assert_eq!(
        crossing_stamps(&fx, a).await,
        expected_stamps,
        "failed delivery did not roll back its receipt consumption"
    );
    assert_eq!(receipts(&fx, a).await.len(), 2);
    assert_eq!(receipts(&fx, b).await, [(foreign_binding, event)]);
    seed_approval(&fx, a, column_ids, row_event, plain_binding, 1, later).await;
    assert_eq!(
        live_approval(&fx, a, plain_binding).await,
        Some(later),
        "later approval was not stored for the plain binding"
    );
    assert_eq!(
        crossing_stamps(&fx, a).await,
        expected_stamps,
        "later approval changed a rolled-back crossing stamp"
    );

    let sql = format!(
        "UPDATE core.event_lanes SET next_attempt_at = now() WHERE subscriber = '{PANTRY}'"
    );
    exec(&fx, a, sql).await;
    assert_eq!(deliver(&fx, info, PANTRY).await, Delivered::Advanced);
    assert!(receipts(&fx, a).await.is_empty(), "receipts not consumed");
    assert_eq!(
        receipts(&fx, b).await,
        [(foreign_binding, event)],
        "foreign household receipt was consumed"
    );

    let seen = probe.0.lock().unwrap().clone();
    assert_eq!(
        seen.len(),
        2,
        "expected one failed and one successful attempt"
    );
    let expected_subject = format!("stube:tables:record:{row_event}");
    let mut attempts = Vec::new();
    for (subject, version, observed, matches, mints) in &seen {
        assert_eq!(subject, &expected_subject);
        assert_eq!(*version, Some(2));
        assert_eq!(
            observed, &data,
            "public event payload gained private metadata"
        );
        let text = observed.to_string();
        for hidden in [event, approval, replacement, later, foreign_approval] {
            assert!(!text.contains(&hidden.to_string()));
        }
        assert_eq!(matches.len(), 2);
        assert_eq!(mints.len(), 2);
        let paid_index = matches
            .iter()
            .position(|matched| matched.0 == paid_binding)
            .unwrap();
        let plain_index = matches
            .iter()
            .position(|matched| matched.0 == plain_binding)
            .unwrap();
        let paid = &matches[paid_index];
        let plain = &matches[plain_index];
        let expected_paid = Some((a, event, PANTRY.to_owned(), Some(approval)));
        let expected_plain = Some((a, event, PANTRY.to_owned(), None));
        assert_eq!(
            paid.5, expected_paid,
            "approved crossing lost or replaced its stamp"
        );
        assert_eq!(
            plain.5, expected_plain,
            "unapproved crossing borrowed a later or foreign approval"
        );
        for matched in [paid, plain] {
            let debug = &matched.4;
            for hidden in [
                paid_binding,
                plain_binding,
                foreign_binding,
                row_event,
                event,
                approval,
                replacement,
                later,
                foreign_approval,
                a.uuid(),
                b.uuid(),
            ] {
                assert!(
                    !debug.contains(&hidden.to_string()),
                    "{debug} leaked {hidden}"
                );
            }
            assert!(!debug.contains(PANTRY), "{debug} leaked its subscriber");
        }
        let paid_mint = mints[paid_index].clone();
        let plain_mint = mints[plain_index].clone();
        assert!(
            !paid_mint.same_mint(&plain_mint),
            "two rules on one event shared a mint"
        );
        attempts.push((paid.5.clone(), plain.5.clone(), paid_mint, plain_mint));
    }
    assert_eq!(attempts[0].0, attempts[1].0, "retry changed the stamp");
    assert_eq!(attempts[0].1, attempts[1].1, "retry changed the stamp");
    assert!(
        !attempts[0].2.same_mint(&attempts[1].2),
        "retry reused the delivery's mint identity"
    );
    assert!(
        !attempts[0].3.same_mint(&attempts[1].3),
        "retry reused the delivery's mint identity"
    );
}

#[tokio::test]
async fn uncommitted_rebind_blocks_delivery_before_its_receipts() {
    let _guard = SERIAL.lock().await;
    let fx = Fixture::new().await;
    let home = fx.household("Home").await;
    let (columns, row) = (
        (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()),
        Uuid::now_v7(),
    );
    seed_records(&fx, home, "tables", columns, row).await;
    let probe = Probe(Arc::default(), false);
    let mut subs = Subscriptions::new();
    let subscriber =
        EventSubscriber::new(PANTRY, [UPDATED], Arc::new(probe.clone())).record_matches();
    subs.register("workflows", subscriber).unwrap();
    register(&fx, &subs).await;
    let data = json!({
        "collection_id": format!("stube:tables:collection:{}", columns.0),
        "revision": 2,
        "changed_field_ids": [columns.1],
    });
    let subject = GlobalId::from_parts("tables", "record", row).unwrap();
    let event = NewEvent::new(UPDATED, subject, data.to_string()).subject_version(2);
    let mut tx = fx.tx("core", home).await;
    let event = ModuleEvents::records()
        .publish(&mut tx, event)
        .await
        .unwrap()
        .uuid();
    tx.commit().await.unwrap();
    let binding = Uuid::now_v7();
    let crossings = vec![(event, 1, 2)];
    let seed = (binding, 1, Some(PANTRY), "tables", row, crossings);
    seed_binding(&fx, home, columns, &seed).await;
    sequence_all(&fx).await;
    route_all(&fx, &subs).await;

    let mut rebind = fx.tx("core", home).await;
    sqlx::query("UPDATE core.record_comparisons SET generation = 2 WHERE binding_id = $1")
        .bind(binding)
        .execute(rebind.conn())
        .await
        .unwrap();
    let release = async {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM pg_locks \
                 WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(rebind.conn())
            .await
            .unwrap()
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("delivery did not wait for the binding");
        // A source deletion clears the receipts next, so the delivery must not hold them.
        sqlx::query("SELECT 1 FROM core.record_crossings WHERE binding_id = $1 FOR UPDATE NOWAIT")
            .bind(binding)
            .execute(rebind.conn())
            .await
            .unwrap();
        rebind.commit().await.unwrap();
    };
    let info = subs.get(PANTRY).unwrap();
    let (delivered, ()) = tokio::join!(deliver(&fx, info, PANTRY), release);
    assert_eq!(delivered, Delivered::Advanced);
    let observed = probe.0.lock().unwrap().clone();
    assert_eq!(observed.len(), 1);
    assert!(
        observed[0].3.is_empty(),
        "delivered a superseded generation"
    );
    assert_eq!(receipts(&fx, home).await, [(binding, event)]);
}
