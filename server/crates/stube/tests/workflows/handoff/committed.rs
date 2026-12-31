//! Real Records stock crossings delivered through the household lane (task 11b.1).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::json;
use stube_db::records::RecordStore;
use stube_gateway::{PgChanges, SealedCursors, ZeroEpoch};
use stube_jobs::events::ModuleEvents;
use stube_jobs::lanes::{Delivered, Lane, claim_lanes, deliver_lane};
use stube_jobs::sequencer::sequence;
use stube_jobs::subscriptions::{Subscriptions, register_subscriptions, route};
use stube_sdk::db::sqlx;
use stube_sdk::events::EventId;
use stube_sdk::records::{
    ComparisonApproval, ComparisonSource, FieldKind, Records, SchemaChange, Value,
};
use stube_sdk::{GlobalId, HouseholdId, Principal, TxScope};
use stube_testkit::fakes::NoSealer;
use uuid::Uuid;

use super::{
    Harness, LABEL, PANTRY, assert_no_work, assert_opaque, enable_workflows, harness, jobs,
    reject_purchase_jobs, runs, subscriber,
};

const ACTION_SCOPES: &[&str] = &["tasks:write"];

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

/// A shared Pantry table with Stock and Minimum fields.
pub(super) struct PantryStock {
    records: RecordStore,
    actor: Principal,
    table: Uuid,
    stock: Uuid,
    minimum: Uuid,
}

#[derive(Clone, Copy)]
pub(super) struct Row {
    pub(super) id: Uuid,
    pub(super) revision: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Receipt {
    pub(super) binding: Uuid,
    pub(super) generation: i64,
    pub(super) event: EventId,
    pub(super) revision: i64,
    pub(super) approval: Option<Uuid>,
}

impl PantryStock {
    pub(super) async fn new(h: &Harness, actor: Principal) -> Self {
        let records = tables(h);
        let mut table = records.create(&actor, None, "Pantry").await.unwrap();
        for name in ["Stock", "Minimum"] {
            table = records
                .alter(
                    &actor,
                    None,
                    table.id,
                    table.revision,
                    SchemaChange::Add {
                        name: name.to_owned(),
                        kind: FieldKind::Decimal,
                    },
                )
                .await
                .unwrap();
        }
        let stock = table.fields[0].id;
        let minimum = table.fields[1].id;
        Self {
            records,
            actor,
            table: table.id,
            stock,
            minimum,
        }
    }

    pub(super) fn household(&self) -> HouseholdId {
        self.actor.household_id().unwrap()
    }

    pub(super) async fn insert_row(&self) -> Row {
        let cells = BTreeMap::from([
            (self.stock, Value::Decimal("3".into())),
            (self.minimum, Value::Decimal("3".into())),
        ]);
        let row = self
            .records
            .insert(&self.actor, None, self.table, cells)
            .await
            .unwrap();
        assert_eq!(row.revision, 1);
        Row {
            id: row.id,
            revision: row.revision,
        }
    }

    pub(super) fn source(&self, row: Uuid) -> ComparisonSource {
        ComparisonSource {
            collection: GlobalId::from_parts("tables", "collection", self.table).unwrap(),
            row: GlobalId::from_parts("tables", "record", row).unwrap(),
            stock: GlobalId::from_parts("tables", "field", self.stock).unwrap(),
            minimum: GlobalId::from_parts("tables", "field", self.minimum).unwrap(),
        }
    }

    pub(super) async fn patch(&self, row: &mut Row, value: &str) -> i64 {
        let edit = BTreeMap::from([(self.stock, Some(Value::Decimal(value.into())))]);
        let patched = self
            .records
            .patch(&self.actor, None, self.table, row.id, row.revision, edit)
            .await
            .unwrap();
        row.revision = patched.revision;
        patched.revision
    }

    pub(super) async fn bind(&self, source: &ComparisonSource, binding: Uuid, generation: i64) {
        self.records
            .bind_comparison(&self.actor, source, binding, generation, PANTRY)
            .await
            .unwrap();
    }

    pub(super) async fn bind_approved(
        &self,
        h: &Harness,
        row: Uuid,
        rule: GlobalId,
        binding: Uuid,
        generation: i64,
    ) {
        let source = self.source(row);
        self.bind(&source, binding, generation).await;
        let target = GlobalId::from_parts("tasks", "list", Uuid::now_v7()).unwrap();
        let approval = ComparisonApproval {
            rule,
            generation,
            binding,
            consumer: PANTRY.into(),
            source,
            action: "tasks.add-shopping-item".into(),
            input: json!({"list_id": target.to_string(), "label": LABEL}),
            target,
        };
        let scope = TxScope::from_principal(&self.actor).unwrap();
        let mut tx = h.begin(&scope).await;
        self.records
            .confirm_comparison_in(&mut tx, &self.actor, &approval, ACTION_SCOPES)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

pub(super) async fn receipts(
    h: &Harness,
    household: HouseholdId,
    binding: Uuid,
    row: Uuid,
) -> Vec<Receipt> {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = h.begin(&scope).await;
    let rows: Vec<(Uuid, i64, Uuid, i64, Option<Uuid>)> = sqlx::query_as(
        "SELECT binding_id, generation, event_id, revision, approval_id \
         FROM core.record_crossings \
         WHERE household_id = $1 AND binding_id = $2 AND row_id = $3 \
         ORDER BY revision",
    )
    .bind(household)
    .bind(binding)
    .bind(row)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    rows.into_iter()
        .map(|(binding, generation, event, revision, approval)| Receipt {
            binding,
            generation,
            event: EventId::from_uuid(event).unwrap(),
            revision,
            approval,
        })
        .collect()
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

async fn receipt_revisions(
    h: &Harness,
    household: HouseholdId,
    binding: Uuid,
    row: Uuid,
) -> Vec<i64> {
    receipts(h, household, binding, row)
        .await
        .iter()
        .map(|receipt| receipt.revision)
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn committed_stock_crossings_reach_jobs() {
    let h = harness().await;
    let home = h.f.home;
    let actor = h.principals[0].clone();
    enable_workflows(&h, home).await;

    let binding = Uuid::now_v7();
    let rule = h.seed_rule_at(&actor, LABEL, binding, 1, true).await;
    let stock = PantryStock::new(&h, actor).await;
    let mut row = stock.insert_row().await;
    stock
        .bind_approved(&h, row.id, rule.global, binding, 1)
        .await;

    sequence_all(&h).await;
    let subs = subscriptions(&h);
    register(&h, &subs).await;

    for value in ["2", "1", "3", "2"] {
        stock.patch(&mut row, value).await;
    }
    assert_eq!(row.revision, 5);
    assert_eq!(receipt_revisions(&h, home, binding, row.id).await, [2, 5]);

    sequence_all(&h).await;
    route_pantry(&h, &subs).await;
    reject_purchase_jobs(&h, true).await;
    assert_eq!(deliver_once(&h, &subs, home).await, Delivered::Failed);
    assert_no_work(&h, home).await;
    assert_eq!(receipt_revisions(&h, home, binding, row.id).await, [2, 5]);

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
    assert_eq!(
        receipt_revisions(&h, home, binding, row.id).await,
        Vec::<i64>::new()
    );
}
