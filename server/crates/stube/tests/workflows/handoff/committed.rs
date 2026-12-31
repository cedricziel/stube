//! Real Records stock crossings delivered through the household lane (task 11b.1).

use std::collections::BTreeMap;
use std::sync::Arc;

use stube_db::records::RecordStore;
use stube_gateway::{PgChanges, SealedCursors, ZeroEpoch};
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{Delivered, Lane, claim_lanes, deliver_lane};
use stube_jobs::sequencer::sequence;
use stube_jobs::subscriptions::{Subscriptions, register_subscriptions, route};
use stube_sdk::db::sqlx;
use stube_sdk::records::{ComparisonSource, FieldKind, Records, SchemaChange, Value};
use stube_sdk::{GlobalId, HouseholdId, TxScope};
use stube_testkit::fakes::NoSealer;
use uuid::Uuid;

use super::{
    Harness, LABEL, PANTRY, assert_no_work, assert_opaque, enable_workflows, harness, jobs,
    reject_purchase_jobs, runs, subscriber,
};

fn tables(h: &Harness) -> RecordStore {
    let core = stube_authz::builtins::builtins();
    let collection = stube_sdk::records::collection_type();
    let record = stube_sdk::records::record_type("tables");
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|definition| (stube_sdk::CORE_ID, definition))
            .chain([("tables", &collection), ("tables", &record)]),
    )
    .unwrap();
    let authz: Arc<dyn stube_sdk::authz::Authz> =
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema)));
    RecordStore::new(
        h.f.db().clone(),
        "tables",
        authz,
        Arc::new(PgChanges::new(Arc::new(NoSealer), Arc::new(ZeroEpoch))),
        Arc::new(ModuleEvents::records()),
        Arc::new(SealedCursors::new(Arc::new(NoSealer))),
    )
    .unwrap()
    .with_comparisons()
}

fn subscriptions(h: &Harness) -> Subscriptions {
    subscriber(&h.contributions);
    let subs = Subscriptions::from_contributions(&h.contributions).unwrap();
    assert!(subs.get(PANTRY).is_some());
    subs
}

async fn register(h: &Harness, subs: &Subscriptions) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, subs).await.unwrap();
    tx.commit().await.unwrap();
}

async fn sequence_all(h: &Harness) {
    let mut missing: i64 = 1;
    for _ in 0..300 {
        let mut tx = h.f.db().instance_tx().await.unwrap();
        missing = sqlx::query_scalar("SELECT count(*) FROM core.events WHERE position IS NULL")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        if missing == 0 {
            tx.commit().await.unwrap();
            return;
        }
        sequence(&mut tx).await.unwrap();
        tx.commit().await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert_eq!(missing, 0, "events stayed unsequenced");
}

async fn route_pantry(h: &Harness, subs: &Subscriptions) {
    let info = subs.get(PANTRY).unwrap();
    let mut tx = h.f.db().instance_tx().await.unwrap();
    route(&mut tx, info).await.unwrap();
    tx.commit().await.unwrap();
}

async fn claim(h: &Harness, subscriber: &str) -> Lane {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    let mut lanes = claim_lanes(&mut tx, subscriber, 1).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(lanes.len(), 1, "expected one due lane for {subscriber}");
    lanes.remove(0)
}

async fn deliver_once(h: &Harness, subs: &Subscriptions, household: HouseholdId) -> Delivered {
    let lane = claim(h, PANTRY).await;
    assert_eq!(lane.household, household);
    let info = subs.get(PANTRY).unwrap();
    deliver_lane(h.f.db(), info, &[super::MODULE], &lane)
        .await
        .unwrap()
}

async fn reset_failed_lane(h: &Harness, household: HouseholdId) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.event_lanes SET next_attempt_at = now() \
         WHERE subscriber = $1 AND household_id = $2",
    )
    .bind(PANTRY)
    .bind(household)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn receipt_revisions(h: &Harness, household: HouseholdId) -> Vec<i64> {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let revisions = sqlx::query_scalar(
        "SELECT revision FROM core.record_crossings \
         WHERE household_id = $1 ORDER BY revision",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    revisions
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn committed_stock_crossings_reach_jobs() {
    let h = harness().await;
    let home = h.f.home;
    let actor = &h.principals[0];
    enable_workflows(&h, home).await;

    let binding = Uuid::now_v7();
    h.seed_rule_at(actor, LABEL, binding, 1, true).await;
    let records = tables(&h);
    let mut table = records.create(actor, None, "Pantry").await.unwrap();
    for name in ["Stock", "Minimum"] {
        table = records
            .alter(
                actor,
                None,
                table.id,
                table.revision,
                SchemaChange::Add {
                    name: name.into(),
                    kind: FieldKind::Decimal,
                },
            )
            .await
            .unwrap();
    }
    let stock = table.fields[0].id;
    let minimum = table.fields[1].id;
    let cells = BTreeMap::from([
        (stock, Value::Decimal("3".into())),
        (minimum, Value::Decimal("3".into())),
    ]);
    let row = records.insert(actor, None, table.id, cells).await.unwrap();
    assert_eq!(row.revision, 1);
    let source = ComparisonSource {
        collection: GlobalId::from_parts("tables", "collection", table.id).unwrap(),
        row: GlobalId::from_parts("tables", "record", row.id).unwrap(),
        stock: GlobalId::from_parts("tables", "field", stock).unwrap(),
        minimum: GlobalId::from_parts("tables", "field", minimum).unwrap(),
    };
    records
        .bind_comparison(actor, &source, binding, 1, PANTRY)
        .await
        .unwrap();

    sequence_all(&h).await;
    let subs = subscriptions(&h);
    register(&h, &subs).await;

    let mut revision = row.revision;
    for value in ["2", "1", "3", "2"] {
        let edit = BTreeMap::from([(stock, Some(Value::Decimal(value.into())))]);
        let patched = records
            .patch(actor, None, table.id, row.id, revision, edit)
            .await
            .unwrap();
        revision = patched.revision;
    }
    assert_eq!(revision, 5);
    assert_eq!(receipt_revisions(&h, home).await, [2, 5]);

    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    reject_purchase_jobs(&h, true).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Failed);
    assert_no_work(&h, home).await;
    assert_eq!(receipt_revisions(&h, home).await, [2, 5]);

    reject_purchase_jobs(&h, false).await;
    reset_failed_lane(&h, home).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    let run_rows = runs(&h, home).await;
    assert_eq!(run_rows.len(), 2, "expected one run per crossing");
    let mut run_ids: Vec<Uuid> = run_rows.iter().map(|(id, _)| *id).collect();
    run_ids.sort_unstable();
    run_ids.dedup();
    assert_eq!(run_ids.len(), 2, "expected two distinct runs");
    let mut run_revisions: Vec<i64> = run_rows.iter().map(|(_, revision)| *revision).collect();
    run_revisions.sort_unstable();
    assert_eq!(run_revisions, [2, 5]);
    let job_rows = jobs(&h, home).await;
    assert_eq!(job_rows.len(), 2, "expected one opaque job per run");
    let payloads: Vec<serde_json::Value> = job_rows
        .iter()
        .map(|(_, _, payload, _)| serde_json::from_str(payload).unwrap())
        .collect();
    for run_id in &run_ids {
        let expected = serde_json::json!({"run_id": run_id.to_string()});
        assert!(
            payloads.contains(&expected),
            "missing job payload for run {run_id}"
        );
    }
    assert_opaque(&job_rows, LABEL);
    assert_eq!(receipt_revisions(&h, home).await, Vec::<i64>::new());
}
