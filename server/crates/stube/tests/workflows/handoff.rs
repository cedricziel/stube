//! Durable crossing handoff to the Workflows job (household-workflows group 11).

#[path = "handoff/committed.rs"]
mod committed;

use serde_json::json;
use stube_sdk::db::sqlx;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventId, EventSubscriber, RecordMatch, SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{AllContributions, GlobalId, HouseholdId, Module, TxScope};
use stube_workflows::Workflows;
use uuid::Uuid;

use super::{Harness, MODULE, harness};
use committed::{PantryStock, Receipt, receipts};

const UPDATED: &str = "dev.stube.records.record.updated";
const PANTRY: &str = "workflows.pantry";
const PURCHASE: &str = "workflows.purchase";
const LABEL: &str = "Buy pantry rice";

async fn enable_workflows(h: &Harness, household: HouseholdId) {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, $2, true) \
         ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = true",
    )
    .bind(household)
    .bind(MODULE)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn subscriber(contributions: &AllContributions) -> EventSubscriber {
    let (_, sub) = contributions
        .get::<EventSubscriber>()
        .find(|(owner, sub)| *owner == MODULE && sub.name == PANTRY)
        .unwrap();
    assert_eq!(sub.patterns.len(), 1);
    assert_eq!(sub.patterns[0], UPDATED);
    assert!(sub.record_matches);
    assert_eq!(sub.scope, SubscriberScope::Household);
    assert!(!sub.backfill);
    sub.clone()
}

async fn restarted(h: &Harness) -> EventSubscriber {
    let module = Workflows::default();
    let contributions = stube::server::contributions_for(vec![Box::new(module.clone())]).unwrap();
    module.start(h.ctx.clone()).await.unwrap();
    subscriber(&contributions)
}

struct Request<'a> {
    event: EventId,
    revision: i64,
    replay: Option<&'a Receipt>,
    first: Option<Uuid>,
}

async fn send(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    request: Request<'_>,
) -> Result<(), ErrorCode> {
    let Request {
        event,
        revision,
        replay,
        first,
    } = request;
    let household = stock.household();
    let source = stock.source(row);
    let scope = TxScope::for_event(household, event.to_string());
    let tx = h.begin(&scope).await;
    let mut delivery = DeliveryTx::household(tx, scope);
    let matches: Vec<RecordMatch> = match replay {
        None => {
            let mut rows: Vec<(Uuid, i64, i64, Option<Uuid>)> = sqlx::query_as(
                "DELETE FROM core.record_crossings \
                 WHERE household_id = $1 AND event_id = $2 AND module = 'tables' \
                   AND row_id = $3 AND revision = $4 \
                 RETURNING binding_id, generation, revision, approval_id",
            )
            .bind(household)
            .bind(event.uuid())
            .bind(row)
            .bind(revision)
            .fetch_all(delivery.conn())
            .await
            .unwrap();
            rows.sort_unstable_by_key(|row| row.0);
            rows.into_iter()
                .map(|(binding, generation, revision, approval)| {
                    RecordMatch::mint_with_origin(
                        binding,
                        generation,
                        source.row.clone(),
                        revision,
                        (household, event.uuid(), PANTRY, approval),
                    )
                })
                .collect()
        }
        Some(receipt) => vec![RecordMatch::mint_with_origin(
            receipt.binding,
            receipt.generation,
            source.row.clone(),
            receipt.revision,
            (household, event.uuid(), PANTRY, receipt.approval),
        )],
    };
    if !matches.is_empty() {
        assert!(delivery.attach_record_matches(matches));
    }
    if let Some(first) = first {
        assert_eq!(
            delivery.record_matches().first().map(RecordMatch::binding),
            Some(first)
        );
    }
    delivery.set_automation_parent(Some(event.uuid()));
    let envelope = EventEnvelope::new(
        event,
        household,
        "records",
        UPDATED,
        source.row,
        json!({
            "collection_id": source.collection.to_string(),
            "revision": revision,
            "changed_field_ids": [source.stock.uuid()],
        }),
        OffsetDateTime::now_utc(),
    )
    .with_subject_version(Some(revision));
    match sub.handler.handle(&mut delivery, &envelope).await {
        Ok(()) => {
            delivery.into_household().unwrap().commit().await.unwrap();
            Ok(())
        }
        Err(code) => {
            if let Some(tx) = delivery.into_household() {
                tx.rollback().await.unwrap();
            }
            Err(code)
        }
    }
}

async fn deliver(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipt: &Receipt,
) -> Result<(), ErrorCode> {
    let request = Request {
        event: receipt.event,
        revision: receipt.revision,
        replay: None,
        first: None,
    };
    send(h, sub, stock, row, request).await
}

async fn deliver_expecting_first(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipt: &Receipt,
    first: Uuid,
) -> Result<(), ErrorCode> {
    let request = Request {
        event: receipt.event,
        revision: receipt.revision,
        replay: None,
        first: Some(first),
    };
    send(h, sub, stock, row, request).await
}

async fn replay(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipt: &Receipt,
) -> Result<(), ErrorCode> {
    let request = Request {
        event: receipt.event,
        revision: receipt.revision,
        replay: Some(receipt),
        first: None,
    };
    send(h, sub, stock, row, request).await
}

async fn replay_under(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipt: &Receipt,
    event: EventId,
) -> Result<(), ErrorCode> {
    let request = Request {
        event,
        revision: receipt.revision,
        replay: Some(receipt),
        first: None,
    };
    send(h, sub, stock, row, request).await
}

async fn batch(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipts: &[Receipt],
    replayed: bool,
) -> Result<(), ErrorCode> {
    for receipt in receipts {
        if replayed {
            replay(h, sub, stock, row, receipt).await?;
        } else {
            deliver(h, sub, stock, row, receipt).await?;
        }
    }
    Ok(())
}

async fn race_batch(
    h: &Harness,
    sub: &EventSubscriber,
    stock: &PantryStock,
    row: Uuid,
    receipts: &[Receipt],
    replayed: bool,
) {
    let (first, second) = tokio::join!(
        batch(h, sub, stock, row, receipts, replayed),
        batch(h, sub, stock, row, receipts, replayed),
    );
    assert!(first.is_ok() && second.is_ok(), "{first:?} {second:?}");
}

async fn runs(h: &Harness, household: HouseholdId) -> Vec<(Uuid, i64)> {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, revision FROM m_workflows.runs \
         WHERE household_id = $1 ORDER BY id",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn run_rules(h: &Harness, household: HouseholdId) -> Vec<Uuid> {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let rows: Vec<Uuid> = sqlx::query_scalar(
        "SELECT rule_id FROM m_workflows.runs WHERE household_id = $1 ORDER BY rule_id",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn executions(h: &Harness, household: HouseholdId) -> i64 {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.record_executions WHERE household_id = $1")
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn jobs(h: &Harness, household: HouseholdId) -> Vec<(Uuid, Option<String>, String, String)> {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    let rows: Vec<(Uuid, Option<String>, String, String)> = sqlx::query_as(
        "SELECT id, dedup_key, payload::text, state::text FROM core.jobs \
         WHERE household_id = $1 AND kind = $2 ORDER BY id",
    )
    .bind(household)
    .bind(PURCHASE)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows
}

async fn assert_no_work(h: &Harness, household: HouseholdId) {
    assert_eq!(runs(h, household).await, []);
    assert_eq!(jobs(h, household).await, []);
}

async fn expire_jobs(h: &Harness, household: HouseholdId) -> u64 {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    let changed = sqlx::query(
        "UPDATE core.jobs SET state = 'succeeded', finished_at = now(), updated_at = now() \
         WHERE household_id = $1 AND kind = $2 AND state IN ('scheduled', 'pending')",
    )
    .bind(household)
    .bind(PURCHASE)
    .execute(tx.conn())
    .await
    .unwrap()
    .rows_affected();
    tx.commit().await.unwrap();
    changed
}

async fn reject_purchase_jobs(h: &Harness, on: bool) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    let sql = if on {
        "CREATE OR REPLACE FUNCTION core.reject_purchase_jobs() RETURNS trigger \
         LANGUAGE plpgsql AS $$ BEGIN \
           IF NEW.kind = 'workflows.purchase' THEN RAISE EXCEPTION 'test enqueue failure'; END IF; \
           RETURN NEW; \
         END $$; \
         CREATE TRIGGER reject_purchase_jobs BEFORE INSERT ON core.jobs \
         FOR EACH ROW EXECUTE FUNCTION core.reject_purchase_jobs();"
    } else {
        "DROP TRIGGER IF EXISTS reject_purchase_jobs ON core.jobs; \
         DROP FUNCTION IF EXISTS core.reject_purchase_jobs();"
    };
    let run = sqlx::raw_sql(sqlx::AssertSqlSafe(sql));
    run.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

async fn update_rule(
    h: &Harness,
    household: HouseholdId,
    id: Uuid,
    generation: i64,
    label: &str,
    enabled: bool,
) {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let changed = sqlx::query(
        "UPDATE m_workflows.rules \
         SET generation = $3, label = $4, enabled = $5, \
             revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(household)
    .bind(id)
    .bind(generation)
    .bind(label)
    .bind(enabled)
    .execute(tx.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(changed, 1);
    tx.commit().await.unwrap();
}

fn assert_opaque(jobs: &[(Uuid, Option<String>, String, String)], label: &str) {
    for (_, dedup, payload, _) in jobs {
        assert!(
            dedup.is_none(),
            "matched job carried a dedup key: {dedup:?}"
        );
        assert!(
            !payload.contains(label),
            "shopping label leaked into job payload: {payload}"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reordered_duplicate_delivery_one_run() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;
    let binding = Uuid::now_v7();
    let rule = h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut row = stock.insert_row().await;
    stock
        .bind_approved(&h, row.id, rule.global, binding, 1)
        .await;
    for value in ["2", "1", "3", "2"] {
        stock.patch(&mut row, value).await;
    }
    let saved = receipts(&h, home, binding, row.id).await;
    let mut revisions: Vec<i64> = saved.iter().map(|receipt| receipt.revision).collect();
    revisions.sort_unstable();
    assert_eq!(revisions, [2, 5]);
    let rev5 = saved
        .iter()
        .find(|receipt| receipt.revision == 5)
        .copied()
        .unwrap();
    let rev2 = saved
        .iter()
        .find(|receipt| receipt.revision == 2)
        .copied()
        .unwrap();
    let events = [rev5, rev2, rev5, rev2];
    let sub = subscriber(&h.contributions);

    race_batch(&h, &sub, &stock, row.id, &events, false).await;
    assert_eq!(receipts(&h, home, binding, row.id).await, []);
    let first_runs = runs(&h, home).await;
    assert_eq!(first_runs.len(), 2, "expected one run per crossing");
    let mut revisions: Vec<i64> = first_runs.iter().map(|(_, revision)| *revision).collect();
    revisions.sort_unstable();
    assert_eq!(revisions, [2, 5]);
    let first_jobs = jobs(&h, home).await;
    assert_eq!(first_jobs.len(), 2, "expected one opaque job per run");
    assert_opaque(&first_jobs, LABEL);
    let job_ids: Vec<Uuid> = first_jobs.iter().map(|(id, ..)| *id).collect();
    assert_eq!(expire_jobs(&h, home).await, 2);

    let restarted = restarted(&h).await;
    let new_event = EventId::new();
    assert_ne!(new_event, rev5.event);
    replay_under(&h, &restarted, &stock, row.id, &rev5, new_event)
        .await
        .unwrap();
    assert_eq!(runs(&h, home).await, first_runs);
    let after_new_event = jobs(&h, home).await;
    assert_eq!(
        after_new_event.len(),
        2,
        "a new event for an existing run queued another job"
    );
    assert_eq!(
        after_new_event
            .iter()
            .map(|(id, ..)| *id)
            .collect::<Vec<_>>(),
        job_ids
    );

    race_batch(&h, &restarted, &stock, row.id, &[rev5, rev2], true).await;
    assert_eq!(runs(&h, home).await, first_runs);
    let after_jobs = jobs(&h, home).await;
    assert_eq!(after_jobs.len(), 2, "replay queued another job");
    assert_eq!(
        after_jobs.iter().map(|(id, ..)| *id).collect::<Vec<_>>(),
        job_ids
    );
    assert!(after_jobs.iter().all(|job| job.3 == "succeeded"));
    assert_opaque(&after_jobs, LABEL);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_deliveries_of_one_receipt_one_run() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;
    let binding = Uuid::now_v7();
    let rule = h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut row = stock.insert_row().await;
    stock
        .bind_approved(&h, row.id, rule.global, binding, 1)
        .await;
    stock.patch(&mut row, "2").await;
    let saved = receipts(&h, home, binding, row.id).await;
    assert_eq!(saved.len(), 1);
    let receipt = saved[0];
    assert!(receipt.approval.is_some());
    let sub = subscriber(&h.contributions);

    race_batch(&h, &sub, &stock, row.id, &[receipt], true).await;
    let run_rows = runs(&h, home).await;
    assert_eq!(run_rows.len(), 1);
    assert_eq!(run_rows[0].1, 2);
    let job_rows = jobs(&h, home).await;
    assert_eq!(job_rows.len(), 1);
    assert_opaque(&job_rows, LABEL);
    assert_eq!(executions(&h, home).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enqueue_rollback_preserves_receipt() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    let binding = Uuid::now_v7();
    let rule = h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut row = stock.insert_row().await;
    stock
        .bind_approved(&h, row.id, rule.global, binding, 1)
        .await;
    stock.patch(&mut row, "2").await;
    let saved = receipts(&h, home, binding, row.id).await;
    assert_eq!(saved.len(), 1);
    let receipt = saved[0];
    let sub = subscriber(&h.contributions);

    assert_eq!(
        deliver(&h, &sub, &stock, row.id, &receipt)
            .await
            .unwrap_err()
            .as_str(),
        "handoff-failed"
    );
    assert_no_work(&h, home).await;
    assert_eq!(receipts(&h, home, binding, row.id).await, vec![receipt]);

    enable_workflows(&h, home).await;
    reject_purchase_jobs(&h, true).await;
    assert!(deliver(&h, &sub, &stock, row.id, &receipt).await.is_err());
    assert_no_work(&h, home).await;
    assert_eq!(receipts(&h, home, binding, row.id).await, vec![receipt]);

    reject_purchase_jobs(&h, false).await;
    deliver(&h, &sub, &stock, row.id, &receipt).await.unwrap();
    assert_eq!(receipts(&h, home, binding, row.id).await, []);
    let first_runs = runs(&h, home).await;
    assert_eq!(first_runs.len(), 1);
    assert_eq!(first_runs[0].1, 2);
    let first_jobs = jobs(&h, home).await;
    assert_eq!(first_jobs.len(), 1);
    assert_opaque(&first_jobs, LABEL);
    let job_id = first_jobs[0].0;

    assert_eq!(expire_jobs(&h, home).await, 1);
    replay(&h, &sub, &stock, row.id, &receipt).await.unwrap();
    assert_eq!(runs(&h, home).await, first_runs);
    let after_jobs = jobs(&h, home).await;
    assert_eq!(after_jobs.len(), 1);
    assert_eq!(after_jobs[0].0, job_id);
    assert_eq!(after_jobs[0].3, "succeeded");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_generation_cannot_select_new_input() {
    let h = harness().await;
    let home = h.f.home;
    let other = h.f.other;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;
    let binding = Uuid::now_v7();
    let rule = h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut old_row = stock.insert_row().await;
    let mut new_row = stock.insert_row().await;
    stock
        .bind_approved(&h, old_row.id, rule.global.clone(), binding, 1)
        .await;
    stock.patch(&mut old_row, "2").await;
    let old_crossings = receipts(&h, home, binding, old_row.id).await;
    assert_eq!(old_crossings.len(), 1);
    let old_receipt = old_crossings[0];
    let sub = subscriber(&h.contributions);

    // The comparison rebinds to a new row at generation 2 while the rule is old.
    stock
        .bind_approved(&h, new_row.id, rule.global.clone(), binding, 2)
        .await;
    stock.patch(&mut new_row, "2").await;
    let first = receipts(&h, home, binding, new_row.id).await;
    assert_eq!(first.len(), 1);
    deliver(&h, &sub, &stock, new_row.id, &first[0])
        .await
        .unwrap();
    assert_no_work(&h, home).await;

    update_rule(&h, home, rule.id, 2, "Edited pantry rice", false).await;
    stock.patch(&mut new_row, "3").await;
    stock.patch(&mut new_row, "2").await;
    let disabled = receipts(&h, home, binding, new_row.id).await;
    assert_eq!(disabled.len(), 1);
    deliver(&h, &sub, &stock, new_row.id, &disabled[0])
        .await
        .unwrap();
    assert_no_work(&h, home).await;

    // Re-enabled at generation 2: stale generation 1 and foreign deliveries still do nothing.
    update_rule(&h, home, rule.id, 2, "Edited pantry rice", true).await;
    deliver(&h, &sub, &stock, old_row.id, &old_receipt)
        .await
        .unwrap();
    assert_no_work(&h, home).await;

    let other_stock = PantryStock::new(&h.f, h.principals[2].clone()).await;
    let mut other_row = other_stock.insert_row().await;
    let other_rule = GlobalId::from_parts("workflows", "rule", Uuid::now_v7()).unwrap();
    other_stock
        .bind_approved(&h, other_row.id, other_rule, binding, 2)
        .await;
    other_stock.patch(&mut other_row, "2").await;
    let foreign = receipts(&h, other, binding, other_row.id).await;
    assert_eq!(foreign.len(), 1);
    deliver(&h, &sub, &other_stock, other_row.id, &foreign[0])
        .await
        .unwrap();
    assert_no_work(&h, home).await;
    assert_no_work(&h, other).await;

    // The current generation and household act once.
    stock.patch(&mut new_row, "3").await;
    stock.patch(&mut new_row, "2").await;
    let current = receipts(&h, home, binding, new_row.id).await;
    assert_eq!(current.len(), 1);
    deliver(&h, &sub, &stock, new_row.id, &current[0])
        .await
        .unwrap();
    let home_runs = runs(&h, home).await;
    assert_eq!(home_runs.len(), 1);
    assert_eq!(home_runs[0].1, current[0].revision);
    let home_jobs = jobs(&h, home).await;
    assert_eq!(home_jobs.len(), 1);
    assert_opaque(&home_jobs, LABEL);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unapproved_crossing_leaves_no_run_or_job() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;
    let binding = Uuid::now_v7();
    h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut row = stock.insert_row().await;
    let source = stock.source(row.id);
    stock.bind(&actor, &source, binding, 1, PANTRY).await;
    stock.patch(&mut row, "2").await;
    let crossing = receipts(&h, home, binding, row.id).await;
    assert_eq!(crossing.len(), 1);
    let receipt = crossing[0];
    assert_eq!(receipt.approval, None);

    let sub = subscriber(&h.contributions);
    deliver(&h, &sub, &stock, row.id, &receipt).await.unwrap();
    assert_no_work(&h, home).await;
    assert_eq!(receipts(&h, home, binding, row.id).await, []);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_rule_does_not_block_another_rule() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;
    let stock = PantryStock::new(&h.f, actor.clone()).await;
    let mut row = stock.insert_row().await;
    let refused_binding = Uuid::now_v7();
    let approved_binding = Uuid::now_v7();
    assert!(refused_binding < approved_binding);
    let approved = h
        .seed_rule_at(&actor, LABEL, approved_binding, 1, true)
        .await;
    let refused = h
        .seed_rule_at(&actor, LABEL, refused_binding, 1, true)
        .await;
    assert_ne!(refused.id, approved.id);
    stock
        .bind_approved(&h, row.id, approved.global.clone(), approved_binding, 1)
        .await;
    let source = stock.source(row.id);
    stock
        .bind(&actor, &source, refused_binding, 1, PANTRY)
        .await;
    stock.patch(&mut row, "2").await;

    let good = receipts(&h, home, approved_binding, row.id).await;
    let bad = receipts(&h, home, refused_binding, row.id).await;
    assert_eq!(good.len(), 1);
    assert_eq!(bad.len(), 1);
    assert_eq!(good[0].event, bad[0].event);
    assert!(good[0].approval.is_some());
    assert_eq!(bad[0].approval, None);

    let sub = subscriber(&h.contributions);
    deliver_expecting_first(&h, &sub, &stock, row.id, &good[0], refused_binding)
        .await
        .unwrap();
    let home_runs = runs(&h, home).await;
    assert_eq!(home_runs.len(), 1);
    assert_eq!(home_runs[0].1, 2);
    assert_eq!(run_rules(&h, home).await, vec![approved.id]);
    let home_jobs = jobs(&h, home).await;
    assert_eq!(home_jobs.len(), 1);
    assert_opaque(&home_jobs, LABEL);
}
