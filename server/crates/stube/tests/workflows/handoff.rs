//! Durable crossing handoff to the Workflows job (household-workflows group 11).

use serde_json::json;
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{Delivered, Lane, claim_lanes, deliver_lane};
use stube_jobs::sequencer::sequence;
use stube_jobs::subscriptions::{Subscriptions, register_subscriptions, route};
use stube_sdk::db::sqlx;
use stube_sdk::events::{EventSubscriber, Events, NewEvent, SubscriberScope};
use stube_sdk::{AccountId, AllContributions, GlobalId, HouseholdId, Module, TxScope};
use stube_workflows::Workflows;
use uuid::Uuid;

use super::{Harness, MODULE, harness};

const UPDATED: &str = "dev.stube.records.record.updated";
const PANTRY: &str = "workflows.pantry";
const PURCHASE: &str = "workflows.purchase";
const LABEL: &str = "Buy pantry rice";
const STOCK: &str = "2.000001";
const MINIMUM: &str = "3.000001";

struct Pantry {
    collection: Uuid,
    stock: Uuid,
    minimum: Uuid,
}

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

async fn seed_pantry(h: &Harness, household: HouseholdId) -> Pantry {
    let pantry = Pantry {
        collection: Uuid::now_v7(),
        stock: Uuid::now_v7(),
        minimum: Uuid::now_v7(),
    };
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    sqlx::query(
        "INSERT INTO core.record_collections (household_id, module, id, title, owner_id) \
         VALUES ($1, 'tables', $2, 'Pantry', $3)",
    )
    .bind(household)
    .bind(pantry.collection)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    for (id, name, ordinal) in [
        (pantry.stock, "Stock", 0_i32),
        (pantry.minimum, "Minimum", 1_i32),
    ] {
        sqlx::query(
            "INSERT INTO core.record_fields \
               (household_id, module, collection_id, id, name, kind, ordinal) \
             VALUES ($1, 'tables', $2, $3, $4, 'decimal', $5)",
        )
        .bind(household)
        .bind(pantry.collection)
        .bind(id)
        .bind(name)
        .bind(ordinal)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    pantry
}

async fn seed_row(h: &Harness, household: HouseholdId, pantry: &Pantry, row: Uuid, revision: i64) {
    let cells = json!({
        pantry.stock.to_string(): STOCK,
        pantry.minimum.to_string(): MINIMUM,
    });
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    sqlx::query(
        "INSERT INTO core.record_rows \
           (household_id, module, collection_id, id, revision, cells) \
         VALUES ($1, 'tables', $2, $3, $4, $5::jsonb)",
    )
    .bind(household)
    .bind(pantry.collection)
    .bind(row)
    .bind(revision)
    .bind(cells.to_string())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn seed_comparison(
    h: &Harness,
    household: HouseholdId,
    pantry: &Pantry,
    binding: Uuid,
    generation: i64,
    row: Uuid,
    creator: AccountId,
) {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    sqlx::query(
        "INSERT INTO core.record_comparisons \
           (household_id, binding_id, generation, module, collection_id, row_id, \
            stock_field_id, minimum_field_id, creator_id, consumer) \
         VALUES ($1, $2, $3, 'tables', $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (household_id, binding_id) DO UPDATE SET \
           generation = EXCLUDED.generation, \
           module = EXCLUDED.module, \
           collection_id = EXCLUDED.collection_id, \
           row_id = EXCLUDED.row_id, \
           stock_field_id = EXCLUDED.stock_field_id, \
           minimum_field_id = EXCLUDED.minimum_field_id, \
           creator_id = EXCLUDED.creator_id, \
           consumer = EXCLUDED.consumer",
    )
    .bind(household)
    .bind(binding)
    .bind(generation)
    .bind(pantry.collection)
    .bind(row)
    .bind(pantry.stock)
    .bind(pantry.minimum)
    .bind(creator)
    .bind(PANTRY)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn publish_crossing(
    h: &Harness,
    household: HouseholdId,
    pantry: &Pantry,
    binding: Uuid,
    generation: i64,
    row: Uuid,
    revision: i64,
) {
    let collection = GlobalId::from_parts("tables", "collection", pantry.collection).unwrap();
    let subject = GlobalId::from_parts("tables", "record", row).unwrap();
    let data = json!({
        "collection_id": collection.to_string(),
        "revision": revision,
        "changed_field_ids": [pantry.stock],
    });
    let event = NewEvent::new(UPDATED, subject, data.to_string()).subject_version(revision);
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let event_id = ModuleEvents::records()
        .publish(&mut tx, event)
        .await
        .unwrap()
        .uuid();
    sqlx::query(
        "INSERT INTO core.record_crossings \
           (household_id, binding_id, generation, event_id, module, row_id, revision) \
         VALUES ($1, $2, $3, $4, 'tables', $5, $6)",
    )
    .bind(household)
    .bind(binding)
    .bind(generation)
    .bind(event_id)
    .bind(row)
    .bind(revision)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn subscriptions_from(contributions: &AllContributions) -> Subscriptions {
    let discovered = contributions.get::<EventSubscriber>().any(|(owner, sub)| {
        *owner == MODULE
            && sub.name == PANTRY
            && sub.record_matches
            && sub.scope == SubscriberScope::Household
            && !sub.backfill
            && sub.patterns.len() == 1
            && sub.patterns[0] == UPDATED
    });
    assert!(
        discovered,
        "Workflows must contribute the trusted {PANTRY} subscriber for {UPDATED}"
    );
    let subs = Subscriptions::from_contributions(contributions).unwrap();
    assert!(subs.get(PANTRY).is_some());
    subs
}

async fn register(h: &Harness, subs: &Subscriptions) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    register_subscriptions(&mut tx, subs).await.unwrap();
    tx.commit().await.unwrap();
}

async fn route_pantry(h: &Harness, subs: &Subscriptions) {
    let info = subs.get(PANTRY).unwrap();
    let mut tx = h.f.db().instance_tx().await.unwrap();
    route(&mut tx, info).await.unwrap();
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
    deliver_lane(h.f.db(), info, &[], &lane).await.unwrap()
}

async fn deliver_concurrently(h: &Harness, subs: &Subscriptions) -> [Delivered; 2] {
    let lane = claim(h, PANTRY).await;
    let info = subs.get(PANTRY).unwrap();
    let (first, second) = tokio::join!(
        deliver_lane(h.f.db(), info, &[], &lane),
        deliver_lane(h.f.db(), info, &[], &lane),
    );
    [first.unwrap(), second.unwrap()]
}

fn assert_concurrent_one_winner(outcomes: [Delivered; 2]) {
    assert!(outcomes.contains(&Delivered::Advanced), "{outcomes:?}");
    assert!(outcomes.contains(&Delivered::LeaseLost), "{outcomes:?}");
}

async fn restarted_subscriptions(h: &Harness) -> Subscriptions {
    let module = Workflows::default();
    let contributions = stube::server::contributions_for(vec![Box::new(module.clone())]).unwrap();
    let subs = subscriptions_from(&contributions);
    module.start(h.ctx.clone()).await.unwrap();
    subs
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

async fn receipt_count(h: &Harness, household: HouseholdId) -> i64 {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.record_crossings WHERE household_id = $1")
            .bind(household)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn lane_state(h: &Harness, subscriber: &str, household: HouseholdId) -> (i64, i64) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    let row: (i64, i64) = sqlx::query_as(
        "SELECT position, target FROM core.event_lanes \
         WHERE subscriber = $1 AND household_id = $2",
    )
    .bind(subscriber)
    .bind(household)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    row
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

async fn reject_purchase_jobs(h: &Harness, on: bool) {
    let mut tx = h.f.db().instance_tx().await.unwrap();
    if on {
        sqlx::query(
            r#"CREATE OR REPLACE FUNCTION core.reject_purchase_jobs()
               RETURNS trigger LANGUAGE plpgsql AS $$
               BEGIN
                 IF NEW.kind = 'workflows.purchase' THEN
                   RAISE EXCEPTION 'test enqueue failure';
                 END IF;
                 RETURN NEW;
               END $$"#,
        )
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "CREATE TRIGGER reject_purchase_jobs BEFORE INSERT ON core.jobs \
             FOR EACH ROW EXECUTE FUNCTION core.reject_purchase_jobs()",
        )
        .execute(tx.conn())
        .await
        .unwrap();
    } else {
        sqlx::query("DROP TRIGGER IF EXISTS reject_purchase_jobs ON core.jobs")
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query("DROP FUNCTION IF EXISTS core.reject_purchase_jobs()")
            .execute(tx.conn())
            .await
            .unwrap();
    }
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
        if let Some(dedup) = dedup {
            assert!(!dedup.contains(label), "label leaked in dedup key: {dedup}");
        }
        assert!(
            !payload.contains(label),
            "shopping label leaked into job payload: {payload}"
        );
        for value in [STOCK, MINIMUM] {
            assert!(
                !payload.contains(value),
                "cell value leaked into job payload: {payload}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reordered_duplicate_delivery_one_run() {
    let h = harness().await;
    let home = h.f.home;
    enable_workflows(&h, home).await;
    let pantry = seed_pantry(&h, home).await;
    let row = Uuid::now_v7();
    seed_row(&h, home, &pantry, row, 5).await;
    let binding = Uuid::now_v7();
    let creator = h.principals[0].account_id().unwrap();
    seed_comparison(&h, home, &pantry, binding, 1, row, creator).await;
    h.seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    let subs = subscriptions_from(&h.contributions);
    register(&h, &subs).await;

    for revision in [5, 2, 5, 2] {
        publish_crossing(&h, home, &pantry, binding, 1, row, revision).await;
    }
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_concurrent_one_winner(deliver_concurrently(&h, &subs).await);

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

    let restarted = restarted_subscriptions(&h).await;
    register(&h, &restarted).await;
    for revision in [5, 2] {
        publish_crossing(&h, home, &pantry, binding, 1, row, revision).await;
    }
    sequence_all(&h).await;
    route_pantry(&h, &restarted).await;
    assert_concurrent_one_winner(deliver_concurrently(&h, &restarted).await);

    assert_eq!(runs(&h, home).await, first_runs);
    let after_jobs = jobs(&h, home).await;
    assert_eq!(after_jobs.len(), 2, "replay queued another job");
    assert_eq!(
        after_jobs.iter().map(|(id, ..)| *id).collect::<Vec<_>>(),
        job_ids
    );
    assert!(after_jobs.iter().all(|job| job.3 == "succeeded"));
    assert_opaque(&after_jobs, LABEL);
    assert_eq!(receipt_count(&h, home).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enqueue_rollback_preserves_receipt() {
    let h = harness().await;
    let home = h.f.home;
    enable_workflows(&h, home).await;
    let pantry = seed_pantry(&h, home).await;
    let row = Uuid::now_v7();
    seed_row(&h, home, &pantry, row, 2).await;
    let binding = Uuid::now_v7();
    let creator = h.principals[0].account_id().unwrap();
    seed_comparison(&h, home, &pantry, binding, 1, row, creator).await;
    h.seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    let subs = subscriptions_from(&h.contributions);
    register(&h, &subs).await;
    publish_crossing(&h, home, &pantry, binding, 1, row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    let before = lane_state(&h, PANTRY, home).await;

    reject_purchase_jobs(&h, true).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Failed);
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());
    assert_eq!(receipt_count(&h, home).await, 1, "receipt was not restored");
    assert_eq!(lane_state(&h, PANTRY, home).await, before);

    reject_purchase_jobs(&h, false).await;
    reset_failed_lane(&h, home).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    let first_runs = runs(&h, home).await;
    assert_eq!(first_runs.len(), 1);
    assert_eq!(first_runs[0].1, 2);
    let first_jobs = jobs(&h, home).await;
    assert_eq!(first_jobs.len(), 1);
    assert_opaque(&first_jobs, LABEL);
    let job_id = first_jobs[0].0;

    assert_eq!(expire_jobs(&h, home).await, 1);
    publish_crossing(&h, home, &pantry, binding, 1, row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    assert_eq!(runs(&h, home).await, first_runs);
    let after_jobs = jobs(&h, home).await;
    assert_eq!(after_jobs.len(), 1);
    assert_eq!(after_jobs[0].0, job_id);
    assert_eq!(after_jobs[0].3, "succeeded");
    assert_eq!(receipt_count(&h, home).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_generation_cannot_select_new_input() {
    let h = harness().await;
    let home = h.f.home;
    let other = h.f.other;
    enable_workflows(&h, home).await;
    enable_workflows(&h, other).await;
    let creator = h.principals[0].account_id().unwrap();
    let home_pantry = seed_pantry(&h, home).await;
    let other_pantry = seed_pantry(&h, other).await;
    let old_row = Uuid::now_v7();
    let new_row = Uuid::now_v7();
    let other_row = Uuid::now_v7();
    seed_row(&h, home, &home_pantry, old_row, 2).await;
    seed_row(&h, home, &home_pantry, new_row, 2).await;
    seed_row(&h, other, &other_pantry, other_row, 2).await;
    let binding = Uuid::now_v7();
    let rule = h
        .seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    seed_comparison(&h, home, &home_pantry, binding, 1, old_row, creator).await;
    let subs = subscriptions_from(&h.contributions);
    register(&h, &subs).await;

    // The comparison rebinds to a new row at the same revision while the rule is old.
    seed_comparison(&h, home, &home_pantry, binding, 2, new_row, creator).await;
    publish_crossing(&h, home, &home_pantry, binding, 2, new_row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());

    update_rule(&h, home, rule.id, 2, "Edited pantry rice", false).await;
    publish_crossing(&h, home, &home_pantry, binding, 2, new_row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());

    // Re-enabled at generation 2, a foreign household's identical binding still does nothing.
    update_rule(&h, home, rule.id, 2, "Edited pantry rice", true).await;
    seed_comparison(&h, other, &other_pantry, binding, 2, other_row, creator).await;
    publish_crossing(&h, other, &other_pantry, binding, 2, other_row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_eq!(deliver_once(&h, &subs, other).await, Delivered::Advanced);
    assert!(runs(&h, home).await.is_empty());
    assert!(runs(&h, other).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());
    assert!(jobs(&h, other).await.is_empty());

    // The current generation and household act once.
    publish_crossing(&h, home, &home_pantry, binding, 2, new_row, 2).await;
    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Advanced);
    let home_runs = runs(&h, home).await;
    assert_eq!(home_runs.len(), 1);
    assert_eq!(home_runs[0].1, 2);
    let home_jobs = jobs(&h, home).await;
    assert_eq!(home_jobs.len(), 1);
    assert_opaque(&home_jobs, LABEL);
}
