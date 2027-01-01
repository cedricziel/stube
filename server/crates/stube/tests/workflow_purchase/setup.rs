//! A real Tables, Tasks and Workflows household whose approved pantry crossing feeds a
//! real worker. The non-live fixture keeps the server's Workflows subscriber out of the
//! way so tests control delivery and claiming themselves.

use serde_json::json;
use std::sync::Arc;
use stube_sdk::authz::{AuthzTypeDef, SubjectType as S};
use stube_sdk::db::sqlx::{self, PgPool};
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId, EventSubscriber, RecordMatch};
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    BoxFuture, Contributions, GlobalId, HouseholdId, Manifest, Migration, Module, ModuleCtx,
    ModuleError, Principal, TxScope,
};
use stube_workflows::Workflows;
use uuid::Uuid;

pub(crate) use crate::fixture::begin as begin_core;
use crate::fixture::{self, PantryStock, Row};
pub(crate) use crate::fixture::{
    PATIENCE, Receipt, pid, principal, wait_until, wait_until_blocked,
};
use crate::parity::Fixture;

pub(crate) const LABEL: &str = "Buy pantry rice";
pub(crate) const CONSUMER: &str = "workflows.pantry";
pub(crate) const PURCHASE: &str = "workflows.purchase";
pub(crate) const ACTION: &str = "tasks.add-shopping-item";
const UPDATED: &str = "dev.stube.records.record.updated";
pub(crate) const QUEUE: &str = "default";

/// The server side of Workflows: migrations and start, without a subscriber or job kind,
/// so tests hand crossings to the real subscriber themselves.
struct MigratingWorkflows(Workflows);

impl Module for MigratingWorkflows {
    fn manifest(&self) -> Manifest {
        self.0.manifest()
    }

    fn migrations(&self) -> &'static [Migration] {
        self.0.migrations()
    }

    fn start(&self, ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        self.0.start(ctx)
    }

    fn contribute(&self, out: &mut Contributions) -> Result<(), ModuleError> {
        // The server only needs the kind so its registry can hand the crossing to Jobs,
        // and the rule type so the history service can check ownership.
        out.add(
            AuthzTypeDef::new("rule")
                .relation("owner", [S::ACCOUNT])
                .permission("view", ["owner"])
                .permission("manage", ["owner"])
                .visibility("view"),
        );
        out.add(JobKind::new(PURCHASE, Arc::new(Placeholder)).max_attempts(5));
        Ok(())
    }
}

struct Placeholder;

impl JobHandler for Placeholder {
    fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async {
            JobOutcome::Permanent {
                code: ErrorCode::PAYLOAD_INVALID,
            }
        })
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub id: Uuid,
    pub label: String,
    pub checked: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct ReceiptRow {
    pub execution_key: String,
    pub item_id: Uuid,
    pub list_id: Uuid,
}

#[derive(Debug, Clone)]
pub(crate) struct RunState {
    pub status: String,
    pub uncertain: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Job {
    pub state: String,
    pub error_code: Option<String>,
    pub attempt: i32,
    pub max_attempts: i32,
    pub payload: String,
    pub dedup_key: Option<String>,
}

/// One shared pantry table, its bound rule and its approved crossing.
pub(crate) struct Pantry {
    pub household: HouseholdId,
    pub owner: Principal,
    pub member: Principal,
    pub table_revision: i64,
    pub binding: Uuid,
    pub generation: i64,
    pub rule_id: Uuid,
    pub list: Uuid,
    stock: PantryStock,
    row: Row,
    db: stube_db::Db,
}

impl Pantry {
    pub(crate) async fn patch_stock(&mut self, value: &str) -> i64 {
        self.stock.patch(&mut self.row, value).await
    }

    pub(crate) async fn receipts(&self) -> Vec<Receipt> {
        fixture::receipts(&self.db, self.household, self.binding, self.row.id).await
    }

    pub(crate) async fn update_rule(&self, generation: i64, enabled: bool) {
        let scope = TxScope::for_job(self.household, "workflows.test");
        let mut tx = fixture::begin_module(&self.db, "workflows", &scope).await;
        let changed = sqlx::query(
            "UPDATE m_workflows.rules \
             SET generation = $3, enabled = $4, revision = revision + 1, updated_at = now() \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(self.household)
        .bind(self.rule_id)
        .bind(generation)
        .bind(enabled)
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(changed, 1);
        tx.commit().await.unwrap();
    }

    pub(crate) async fn set_reader_grant(&mut self, granted: bool) {
        self.table_revision = self
            .stock
            .set_reader(&self.member, self.table_revision, granted)
            .await;
    }

    pub(crate) async fn disable_binding(&self) {
        self.stock
            .disable_comparison(&self.member, self.binding, self.generation, CONSUMER)
            .await;
    }
}

pub(crate) struct World {
    pub f: Fixture,
    pub subscriber: EventSubscriber,
    pub admin: PgPool,
    pub home: HouseholdId,
    pub other: HouseholdId,
    pub token: String,
    pub pantry: Pantry,
    pub(crate) db: stube_db::Db,
    pub(crate) workflows: Workflows,
}

impl World {
    pub(crate) async fn new() -> Self {
        Self::with_values("3", "3", LABEL).await
    }

    pub(crate) async fn live() -> Self {
        Self::build(true, "3", "3", LABEL).await
    }

    pub(crate) async fn with_values(stock: &str, minimum: &str, label: &str) -> Self {
        Self::build(false, stock, minimum, label).await
    }

    async fn build(live: bool, stock: &str, minimum: &str, label: &str) -> Self {
        let workflows = Workflows::default();
        let mut modules: Vec<Box<dyn Module>> = vec![
            Box::new(stube_tables::Tables::default()),
            Box::new(stube_tasks::Tasks::default()),
        ];
        if live {
            modules.push(Box::new(workflows.clone()));
        } else {
            modules.push(Box::new(MigratingWorkflows(workflows.clone())));
        }
        let env = if live {
            Vec::new()
        } else {
            vec![("STUBE_JOBS__QUEUES__DEFAULT__RUN_IN", "worker")]
        };
        let f = Fixture::with_modules_and_env(modules, &env).await;
        for household in [f.home, f.other] {
            for module in ["tables", "tasks", "workflows"] {
                fixture::choose(&f, household, module, true).await;
            }
        }
        let owner_account = f.new_member().await;
        let mut tx = f.db().instance_tx().await.unwrap();
        sqlx::query(
            "UPDATE core.memberships SET role = 'owner' WHERE household_id = $1 AND account_id = $2",
        )
        .bind(f.home)
        .bind(owner_account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let owner = principal(owner_account, f.home, &[]);
        let member = principal(f.account, f.home, &["tasks:write"]);
        let token = f.token("user", "core:read tasks:read tasks:write", "/api", f.home);
        let made = f.rest(
            &token,
            "POST",
            "/api/tasks/v1/lists",
            Some(json!({"name": "Pantry"})),
        );
        assert_eq!(made.status, 201, "{}", made.text);
        let list_text = made.body["id"].as_str().unwrap();
        let list = list_text.rsplit(':').next().unwrap().parse().unwrap();
        let list_global = fixture::gid("tasks", "list", list);
        let contributions =
            stube::server::contributions_for(vec![Box::new(workflows.clone())]).unwrap();
        let (_, subscriber) = contributions
            .get::<EventSubscriber>()
            .find(|(owner, sub)| *owner == "workflows" && sub.name == CONSUMER)
            .unwrap();
        let subscriber = subscriber.clone();
        let admin = f.admin_pool().await;
        let db = f.db().clone();
        let home = f.home;
        let other = f.other;
        let pantry = seed_pantry(
            &f,
            home,
            &owner,
            &member,
            list,
            list_global,
            Uuid::now_v7(),
            Uuid::now_v7(),
            1,
            label,
            stock,
            minimum,
        )
        .await;
        Self {
            f,
            subscriber,
            admin,
            home,
            other,
            token,
            pantry,
            db,
            workflows,
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "a pantry scenario names each value it binds"
    )]
    pub(crate) async fn seed_pantry_for(
        &self,
        household: HouseholdId,
        owner: &Principal,
        member: &Principal,
        list: Uuid,
        list_global: GlobalId,
        rule_id: Uuid,
        binding: Uuid,
        generation: i64,
        label: &str,
    ) -> Pantry {
        seed_pantry(
            &self.f,
            household,
            owner,
            member,
            list,
            list_global,
            rule_id,
            binding,
            generation,
            label,
            "3",
            "3",
        )
        .await
    }

    pub(crate) async fn deliver(&self, pantry: &Pantry, receipt: &Receipt) -> Result<(), String> {
        self.deliver_with_event(pantry, receipt, receipt.event)
            .await
    }

    pub(crate) async fn deliver_with_event(
        &self,
        pantry: &Pantry,
        receipt: &Receipt,
        event: EventId,
    ) -> Result<(), String> {
        let scope = TxScope::for_event(pantry.household, event.to_string());
        let tx = fixture::begin_module(&self.db, "workflows", &scope).await;
        let mut delivery = DeliveryTx::household(tx, scope);
        let row = fixture::gid("tables", "record", pantry.row.id);
        let matched = RecordMatch::mint_with_origin(
            receipt.binding,
            receipt.generation,
            row.clone(),
            receipt.revision,
            (pantry.household, event.uuid(), CONSUMER, receipt.approval),
        );
        assert!(delivery.attach_record_matches(vec![matched]));
        delivery.set_automation_parent(Some(event.uuid()));
        let envelope = EventEnvelope::new(
            event,
            pantry.household,
            "records",
            UPDATED,
            row,
            json!({
                "collection_id": fixture::gid("tables", "collection", pantry.stock.table_id()).to_string(),
                "revision": receipt.revision,
                "changed_field_ids": [fixture::gid("tables", "field", pantry.stock.stock_id()).to_string()],
            }),
            OffsetDateTime::now_utc(),
        )
        .with_subject_version(Some(receipt.revision));
        match self
            .subscriber
            .handler
            .handle(&mut delivery, &envelope)
            .await
        {
            Ok(()) => {
                delivery.into_household().unwrap().commit().await.unwrap();
                Ok(())
            }
            Err(error) => {
                if let Some(tx) = delivery.into_household() {
                    tx.rollback().await.unwrap();
                }
                Err(error.to_string())
            }
        }
    }
}

#[expect(
    clippy::too_many_arguments,
    reason = "a pantry scenario names each value it binds"
)]
async fn seed_pantry(
    f: &Fixture,
    household: HouseholdId,
    owner: &Principal,
    member: &Principal,
    list: Uuid,
    list_global: GlobalId,
    rule_id: Uuid,
    binding: Uuid,
    generation: i64,
    label: &str,
    initial_stock: &str,
    initial_minimum: &str,
) -> Pantry {
    let stock = PantryStock::new(f, owner.clone()).await;
    let row = stock.insert_row_with(initial_stock, initial_minimum).await;
    let source = stock.source(row.id);
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = fixture::begin_module(f.db(), "workflows", &scope).await;
    sqlx::query(
        "INSERT INTO m_workflows.rules \
           (household_id, id, owner_account_id, binding_id, generation, label, \
            collection_id, row_id, stock_field_id, minimum_field_id, list_id, \
            approved_scopes, enabled, revision) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, ARRAY[$12], true, 1)",
    )
    .bind(household)
    .bind(rule_id)
    .bind(member.account_id().unwrap())
    .bind(binding)
    .bind(generation)
    .bind(label)
    .bind(source.collection.to_string())
    .bind(source.row.to_string())
    .bind(source.stock.to_string())
    .bind(source.minimum.to_string())
    .bind(list_global.to_string())
    .bind("tasks:write")
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let collection_revision = stock.collection_revision().await;
    let table_revision = stock.set_reader(member, collection_revision, true).await;
    stock
        .approve(
            f,
            member,
            row.id,
            fixture::gid("workflows", "rule", rule_id),
            binding,
            generation,
            CONSUMER,
            ACTION,
            list_global,
            label,
        )
        .await;
    Pantry {
        household,
        owner: owner.clone(),
        member: member.clone(),
        table_revision,
        binding,
        generation,
        rule_id,
        list,
        stock,
        row,
        db: f.db().clone(),
    }
}
