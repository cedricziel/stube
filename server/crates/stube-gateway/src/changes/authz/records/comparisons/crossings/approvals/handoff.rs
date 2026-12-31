//! One host-issued execution per approved crossing and delivery.
use std::sync::Arc;

use serde_json::{Value, json};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::events::{DeliveryTx, EventId, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobCtx, JobError, JobHandler, JobKind, JobOutcome, Jobs};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, HouseholdId};
use uuid::Uuid;

use super::super::{Fixture, OTHER, PANTRY, edit};
use super::{REQUIRED, approval, approval_id, approval_row, confirm_with, ready, scoped};
use crate::testing::household;

pub(super) const KIND: &str = "workflows.purchase";

struct Done;

impl JobHandler for Done {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

pub(super) fn service() -> ModuleJobs {
    let mut registry = KindRegistry::default();
    registry.register("workflows", JobKind::new(KIND, Arc::new(Done)));
    ModuleJobs::new("workflows", Arc::new(registry))
}

pub(super) fn request(run: Uuid) -> EnqueueRequest {
    EnqueueRequest::new(KIND, json!({"run_id": run.to_string()}).to_string())
}

pub(super) async fn delivery(
    fixture: &Fixture,
    event: EventId,
    matched: RecordMatch,
) -> DeliveryTx {
    let scope = TxScope::for_event(fixture.house.home, event.to_string());
    let mut delivery = DeliveryTx::household(fixture.house.tx().await, scope);
    delivery.set_automation_parent(Some(event.uuid()));
    assert!(delivery.attach_record_matches(vec![matched]));
    delivery
}

async fn open(case: &Case, matches: Vec<RecordMatch>) -> DeliveryTx {
    let mut tx = delivery(&case.fixture, case.event, matches[0].clone()).await;
    assert!(tx.attach_record_matches(matches));
    tx
}

type Rule = (Uuid, Uuid, String, Value);
type Origin = (HouseholdId, Uuid, &'static str, Option<Uuid>);
type JobRow = (Uuid, Value, Option<Uuid>);

struct Case {
    fixture: Fixture,
    event: EventId,
    rule1: Rule,
    rule2: Rule,
}

async fn confirm(fixture: &Fixture, generation: i64) -> Rule {
    let actor = scoped(&fixture.house.bob, REQUIRED);
    let spec = approval(fixture, generation);
    let done = confirm_with(fixture, &actor, &spec, REQUIRED).await;
    done.unwrap();
    let saved = approval_row(fixture).await.unwrap();
    (
        fixture.binding,
        approval_id(&saved),
        spec.rule.to_string(),
        spec.input,
    )
}

async fn bound(fixture: &Fixture, generation: i64) -> Fixture {
    let mut fresh = fixture.clone();
    fresh.binding = Uuid::now_v7();
    let fx = &fresh;
    let store = &fx.store;
    let call = store.bind_comparison(&fx.house.bob, &fx.source, fx.binding, generation, PANTRY);
    call.await.unwrap();
    fresh
}

async fn setup() -> Case {
    let fixture = ready().await;
    let second = bound(&fixture, 1).await;
    let (rule1, rule2) = (confirm(&fixture, 1).await, confirm(&second, 1).await);
    let (row, stock) = (fixture.source.row.uuid(), fixture.source.stock.uuid());
    assert_eq!(fixture.patch(row, 1, edit(stock, "2")).await, 2);
    let (first, second) = (fixture.receipts().await, second.receipts().await);
    assert_eq!((first.len(), second.len(), first[0].3), (1, 1, second[0].3));
    let event = EventId::from_uuid(first[0].3).unwrap();
    Case {
        fixture,
        event,
        rule1,
        rule2,
    }
}

impl Case {
    fn minted(&self, rule: &Rule, approval: Option<Uuid>) -> RecordMatch {
        let origin = (self.fixture.house.home, self.event.uuid(), PANTRY, approval);
        self.at(rule, origin)
    }

    fn at(&self, rule: &Rule, origin: Origin) -> RecordMatch {
        RecordMatch::mint_with_origin(rule.0, 1, self.fixture.source.row.clone(), 2, origin)
    }
}

async fn state(case: &Case) -> (Vec<JobRow>, Vec<Value>) {
    let mut tx = case.fixture.house.tx().await;
    let home = case.fixture.house.home.uuid();
    let job_sql = "SELECT id, payload, automation_parent FROM core.jobs \
                   WHERE household_id = $1 AND kind = $2 ORDER BY id";
    let job_query = sqlx::query_as::<_, JobRow>(job_sql).bind(home).bind(KIND);
    let jobs = job_query.fetch_all(tx.conn()).await.unwrap();
    let exec_sql = "SELECT to_jsonb(e) FROM core.record_executions e \
                    WHERE e.household_id = $1 ORDER BY e.rule";
    let exec_query = sqlx::query_scalar::<_, Value>(exec_sql).bind(home);
    let rows = exec_query.fetch_all(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    (jobs, rows)
}

async fn rejected(case: &Case, attached: Vec<RecordMatch>, call: &RecordMatch) {
    let service = service();
    let mut delivery = open(case, attached).await;
    let req = request(Uuid::now_v7());
    let error = service.enqueue_matched(&mut delivery, call, req).await;
    assert_eq!(error, Err(JobError::Forbidden));
    delivery.into_household().unwrap().commit().await.unwrap();
    let (jobs, rows) = state(case).await;
    assert!(jobs.is_empty() && rows.is_empty(), "rejected wrote state");
}

async fn rejects_wrong_matches(case: &Case) {
    let rule = &case.rule1;
    let valid = case.minted(rule, Some(rule.1));
    let equal = case.minted(rule, Some(rule.1));
    assert_eq!(valid, equal);
    rejected(case, vec![valid], &equal).await;
    let missing = case.minted(rule, None);
    rejected(case, vec![missing.clone()], &missing).await;
    let stamp = case.minted(rule, Some(case.rule2.1));
    rejected(case, vec![stamp.clone()], &stamp).await;
    let (home, event, approval) = (case.fixture.house.home, case.event.uuid(), Some(rule.1));
    let wrong_event = case.at(rule, (home, Uuid::now_v7(), PANTRY, approval));
    rejected(case, vec![wrong_event.clone()], &wrong_event).await;
    let other = household(&case.fixture.house.db, "other").await;
    let foreign = case.at(rule, (other, event, PANTRY, approval));
    rejected(case, vec![foreign.clone()], &foreign).await;
    let subscriber = case.at(rule, (home, event, OTHER, approval));
    rejected(case, vec![subscriber.clone()], &subscriber).await;
}

async fn rejects_stale_and_disabled(case: &Case) {
    let stale = bound(&case.fixture, 2).await;
    let rule = confirm(&stale, 2).await;
    let mut tx = stale.house.tx().await;
    let sql = "UPDATE core.record_approvals SET generation = 1 \
               WHERE household_id = $1 AND binding_id = $2";
    let query = sqlx::query(sql).bind(stale.house.home).bind(stale.binding);
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let matched = case.minted(&rule, Some(rule.1));
    rejected(case, vec![matched.clone()], &matched).await;

    let disabled = bound(&case.fixture, 1).await;
    let rule = confirm(&disabled, 1).await;
    let store = &disabled.store;
    let call = store.disable_comparison(&disabled.house.bob, disabled.binding, 1, PANTRY);
    call.await.unwrap();
    assert!(approval_row(&disabled).await.is_none());
    let matched = case.minted(&rule, Some(rule.1));
    rejected(case, vec![matched.clone()], &matched).await;
}

async fn verify_committed(case: &Case, first: (Uuid, Uuid), second: (Uuid, Uuid)) {
    let (job_rows, rows) = state(case).await;
    assert_eq!(job_rows.len(), 2, "expected one job per rule");
    assert_eq!(rows.len(), 2, "expected one execution per rule");
    let mut keys = Vec::new();
    for (rule, (job, run)) in [(&case.rule1, first), (&case.rule2, second)] {
        let row = rows
            .iter()
            .find(|row| row["rule"].as_str() == Some(rule.2.as_str()));
        let row = row.expect("missing rule execution");
        let key = row["execution_key"].as_str();
        let key = key.expect("missing execution key");
        assert_ne!(key, "00000000-0000-0000-0000-000000000000");
        keys.push(key.to_owned());
        assert_eq!(row["household_id"], json!(case.fixture.house.home.uuid()));
        assert_eq!(row["binding_id"], json!(rule.0));
        assert_eq!(row["generation"], json!(1));
        assert_eq!(row["module"], "tables");
        assert_eq!(row["row_id"], json!(case.fixture.source.row.uuid()));
        assert_eq!(row["revision"], json!(2));
        assert_eq!(row["action"], "tasks.add-shopping-item");
        assert_eq!(row["event_id"], json!(case.event.uuid()));
        assert_eq!(row["approval_id"], json!(rule.1));
        assert_eq!(row["job_id"], json!(job));
        let job_row = job_rows.iter().find(|candidate| candidate.0 == job);
        let job_row = job_row.expect("missing job");
        assert_eq!(job_row.1, json!({"run_id": run.to_string()}));
        assert_eq!(job_row.2, Some(case.event.uuid()));
    }
    assert_ne!(keys[0], keys[1], "rules shared an execution key");
}

async fn enqueue(tx: &mut DeliveryTx, pair: [&RecordMatch; 2], runs: [Uuid; 2]) -> [Uuid; 2] {
    let service = service();
    let (one, two) = (request(runs[0]), request(runs[1]));
    let first = service.enqueue_matched(tx, pair[0], one).await.unwrap();
    let second = service.enqueue_matched(tx, pair[1], two).await.unwrap();
    [first.uuid(), second.uuid()]
}

async fn execution_keys(tx: &mut DeliveryTx) -> Vec<(Uuid, Uuid)> {
    let sql = "SELECT binding_id, execution_key FROM core.record_executions ORDER BY 1";
    sqlx::query_as(sql).fetch_all(tx.conn()).await.unwrap()
}

async fn rejects_reuse(case: &Case, matched: &RecordMatch) {
    let before = state(case).await.1;
    let service = service();
    let mut delivery = open(case, vec![matched.clone()]).await;
    let clone = matched.clone();
    for candidate in [matched, &clone] {
        let req = request(Uuid::now_v7());
        let result = service.enqueue_matched(&mut delivery, candidate, req).await;
        assert_eq!(result, Err(JobError::Forbidden));
    }
    delivery.into_household().unwrap().commit().await.unwrap();
    let (jobs, rows) = state(case).await;
    assert_eq!((jobs.len(), rows), (2, before), "reuse changed work");
}

#[tokio::test]
async fn approval_cannot_move_to_another_crossing() {
    let case = setup().await;
    assert_ne!(case.rule1.2, case.rule2.2);
    assert_ne!(case.rule1.1, case.rule2.1);
    assert_ne!(case.rule1.3, case.rule2.3);
    let first1 = case.minted(&case.rule1, Some(case.rule1.1));
    let first2 = case.minted(&case.rule2, Some(case.rule2.1));
    let first_matches = vec![first1.clone(), first2.clone()];
    let mut first = open(&case, first_matches).await;
    let first_runs = [Uuid::now_v7(), Uuid::now_v7()];
    let first_jobs = enqueue(&mut first, [&first1, &first2], first_runs).await;
    assert_ne!(first_jobs[0], first_jobs[1]);
    let first_keys = execution_keys(&mut first).await;
    assert_eq!(first_keys.len(), 2);
    first.into_household().unwrap().rollback().await.unwrap();
    let (jobs, rows) = state(&case).await;
    assert!(jobs.is_empty() && rows.is_empty(), "rollback kept work");

    rejects_wrong_matches(&case).await;
    rejects_stale_and_disabled(&case).await;
    let (jobs, rows) = state(&case).await;
    assert!(jobs.is_empty() && rows.is_empty());

    let retry1 = case.minted(&case.rule1, Some(case.rule1.1));
    let retry2 = case.minted(&case.rule2, Some(case.rule2.1));
    let (run1, run2) = (Uuid::now_v7(), Uuid::now_v7());
    let retry_matches = vec![retry1.clone(), retry2.clone()];
    let mut retry = open(&case, retry_matches).await;
    let jobs = enqueue(&mut retry, [&retry1, &retry2], [run1, run2]).await;
    let retry_keys = execution_keys(&mut retry).await;
    assert_eq!(retry_keys, first_keys, "a redelivery changed the key");
    retry.into_household().unwrap().commit().await.unwrap();
    verify_committed(&case, (jobs[0], run1), (jobs[1], run2)).await;
    rejects_reuse(&case, &retry1).await;
    rejects_reuse(&case, &retry2).await;
}

#[tokio::test]
async fn lapsed_grant_refuses_matched_enqueue() {
    let case = setup().await;
    let mut tx = case.fixture.house.tx().await;
    // Waiting inside the transaction would hold the grant; the lapse must follow commit.
    sqlx::query(
        "UPDATE core.authz_tuples SET expires_at = clock_timestamp() + interval '1 second' \
         WHERE household_id = $1 AND id = ( \
           SELECT tuple_id FROM core.record_approvals \
           WHERE household_id = $1 AND approval_id = $2)",
    )
    .bind(case.fixture.house.home)
    .bind(case.rule1.1)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert!(approval_row(&case.fixture).await.is_some());
    let matched = case.minted(&case.rule1, Some(case.rule1.1));
    rejected(&case, vec![matched.clone()], &matched).await;
}

#[tokio::test]
async fn matched_enqueue_refuses_a_dedup_key() {
    let case = setup().await;
    let matched = case.minted(&case.rule1, Some(case.rule1.1));
    let mut delivery = open(&case, vec![matched.clone()]).await;
    let req = request(Uuid::now_v7()).dedup_key("shared");
    let error = service()
        .enqueue_matched(&mut delivery, &matched, req)
        .await;
    assert!(matches!(
        error,
        Err(JobError::Invalid {
            field: "dedup_key",
            ..
        })
    ));
}

#[tokio::test]
async fn refused_match_does_not_undo_an_accepted_one() {
    let case = setup().await;
    let accepted = case.minted(&case.rule1, Some(case.rule1.1));
    let refused = case.minted(&case.rule2, None);
    let mut delivery = open(&case, vec![accepted.clone(), refused.clone()]).await;
    let service = service();
    let req = || request(Uuid::now_v7());
    let job = service
        .enqueue_matched(&mut delivery, &accepted, req())
        .await;
    // Reuse fails after the job was written; the missing stamp fails before.
    for again in [&accepted, &refused] {
        let error = service.enqueue_matched(&mut delivery, again, req()).await;
        assert_eq!(error, Err(JobError::Forbidden));
    }
    delivery.into_household().unwrap().commit().await.unwrap();
    let (jobs, rows) = state(&case).await;
    assert_eq!((jobs.len(), rows.len()), (1, 1));
    assert_eq!(jobs[0].0, job.unwrap().uuid());
}
