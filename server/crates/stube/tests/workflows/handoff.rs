//! Durable crossing handoff to the Workflows job (household-workflows group 11).

use serde_json::json;
use stube_sdk::db::sqlx;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventId, EventSubscriber, RecordMatch, SubscriberScope,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{AllContributions, GlobalId, HouseholdId, Module, TxScope};
use stube_workflows::Workflows;
use uuid::Uuid;

use super::{Harness, MODULE, harness};

const UPDATED: &str = "dev.stube.records.record.updated";
const PANTRY: &str = "workflows.pantry";
const PURCHASE: &str = "workflows.purchase";
const LABEL: &str = "Buy pantry rice";

fn subscriber(contributions: &AllContributions) -> EventSubscriber {
    let (_, sub) = contributions
        .get::<EventSubscriber>()
        .find(|(owner, sub)| *owner == MODULE && sub.name == PANTRY)
        .expect("Workflows must contribute the trusted workflows.pantry subscriber");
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

async fn deliver(
    h: &Harness,
    sub: &EventSubscriber,
    household: HouseholdId,
    binding: Uuid,
    generation: i64,
    row: Uuid,
    revision: i64,
) -> Result<(), ErrorCode> {
    let event_id = EventId::new();
    let scope = TxScope::for_event(household, event_id.to_string());
    let tx = h.begin(&scope).await;
    let mut delivery = DeliveryTx::household(tx, scope);
    let subject = GlobalId::from_parts("tables", "record", row).unwrap();
    let collection = GlobalId::from_parts("tables", "collection", Uuid::now_v7()).unwrap();
    let data = json!({
        "collection_id": collection.to_string(),
        "revision": revision,
        "changed_field_ids": [Uuid::now_v7()],
    });
    let event = EventEnvelope::new(
        event_id,
        household,
        "records",
        UPDATED,
        subject.clone(),
        data,
        stube_sdk::time::OffsetDateTime::now_utc(),
    )
    .with_subject_version(Some(revision));
    assert!(delivery.attach_record_matches(vec![RecordMatch::mint(
        binding, generation, subject, revision,
    )]));
    delivery.set_automation_parent(Some(event_id.uuid()));
    if let Err(code) = sub.handler.handle(&mut delivery, &event).await {
        return Err(code);
    }
    delivery.into_household().unwrap().commit().await.unwrap();
    Ok(())
}

async fn deliver_batch(
    h: &Harness,
    sub: &EventSubscriber,
    household: HouseholdId,
    binding: Uuid,
    generation: i64,
    row: Uuid,
    revisions: &[i64],
) -> Result<(), ErrorCode> {
    for &revision in revisions {
        deliver(h, sub, household, binding, generation, row, revision).await?;
    }
    Ok(())
}

async fn race_batch(
    h: &Harness,
    sub: &EventSubscriber,
    household: HouseholdId,
    binding: Uuid,
    generation: i64,
    row: Uuid,
    revisions: &[i64],
) {
    let (first, second) = tokio::join!(
        deliver_batch(h, sub, household, binding, generation, row, revisions),
        deliver_batch(h, sub, household, binding, generation, row, revisions),
    );
    assert!(first.is_ok() || second.is_ok(), "{first:?} {second:?}");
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
        if let Some(dedup) = dedup {
            assert!(!dedup.contains(label), "label leaked in dedup key: {dedup}");
        }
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
    let binding = Uuid::now_v7();
    let row = Uuid::now_v7();
    h.seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    let sub = subscriber(&h.contributions);

    race_batch(&h, &sub, home, binding, 1, row, &[5, 2, 5, 2]).await;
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
    race_batch(&h, &restarted, home, binding, 1, row, &[5, 2]).await;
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
async fn enqueue_rollback_preserves_receipt() {
    let h = harness().await;
    let home = h.f.home;
    let binding = Uuid::now_v7();
    let row = Uuid::now_v7();
    h.seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    let sub = subscriber(&h.contributions);

    reject_purchase_jobs(&h, true).await;
    assert!(deliver(&h, &sub, home, binding, 1, row, 2).await.is_err());
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());

    reject_purchase_jobs(&h, false).await;
    deliver(&h, &sub, home, binding, 1, row, 2).await.unwrap();
    let first_runs = runs(&h, home).await;
    assert_eq!(first_runs.len(), 1);
    assert_eq!(first_runs[0].1, 2);
    let first_jobs = jobs(&h, home).await;
    assert_eq!(first_jobs.len(), 1);
    assert_opaque(&first_jobs, LABEL);
    let job_id = first_jobs[0].0;

    assert_eq!(expire_jobs(&h, home).await, 1);
    deliver(&h, &sub, home, binding, 1, row, 2).await.unwrap();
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
    let binding = Uuid::now_v7();
    let new_row = Uuid::now_v7();
    let other_row = Uuid::now_v7();
    let rule = h
        .seed_rule_at(&h.principals[0], LABEL, binding, 1, true)
        .await;
    let sub = subscriber(&h.contributions);

    // The comparison rebinds to a new row at generation 2 while the rule is old.
    deliver(&h, &sub, home, binding, 2, new_row, 2)
        .await
        .unwrap();
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());

    update_rule(&h, home, rule.id, 2, "Edited pantry rice", false).await;
    deliver(&h, &sub, home, binding, 2, new_row, 2)
        .await
        .unwrap();
    assert!(runs(&h, home).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());

    // Re-enabled at generation 2, a foreign household's identical binding still does nothing.
    update_rule(&h, home, rule.id, 2, "Edited pantry rice", true).await;
    deliver(&h, &sub, other, binding, 2, other_row, 2)
        .await
        .unwrap();
    assert!(runs(&h, home).await.is_empty());
    assert!(runs(&h, other).await.is_empty());
    assert!(jobs(&h, home).await.is_empty());
    assert!(jobs(&h, other).await.is_empty());

    // The current generation and household act once.
    deliver(&h, &sub, home, binding, 2, new_row, 2)
        .await
        .unwrap();
    let home_runs = runs(&h, home).await;
    assert_eq!(home_runs.len(), 1);
    assert_eq!(home_runs[0].1, 2);
    let home_jobs = jobs(&h, home).await;
    assert_eq!(home_jobs.len(), 1);
    assert_opaque(&home_jobs, LABEL);
}
