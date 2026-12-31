//! Shared helpers and the real Pantry Records fixture for the workflow test targets.

#![expect(dead_code, reason = "shared by several integration test targets")]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use stube_db::records::RecordStore;
use stube_db::{Db, ModuleTxSource};
use stube_gateway::{PgChanges, SealedCursors, ZeroEpoch};
use stube_jobs::events::ModuleEvents;
use stube_sdk::db::sqlx::{self, PgConnection};
use stube_sdk::events::EventId;
use stube_sdk::records::{
    ComparisonApproval, ComparisonSource, FieldKind, Records as _, Role as Grant, SchemaChange,
    Value as Cell,
};
use stube_sdk::{
    AccountId, GlobalId, HouseholdId, HouseholdTx, Jti, Principal, PrincipalKind, Role, Scopes,
    TxScope, TxSource as _,
};
use stube_testkit::fakes::NoSealer;
use uuid::Uuid;

use crate::parity::Fixture;

pub(crate) const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) fn gid(module: &str, kind: &str, id: Uuid) -> GlobalId {
    GlobalId::from_parts(module, kind, id).unwrap()
}

pub(crate) fn principal(account: AccountId, household: HouseholdId, scopes: &[&str]) -> Principal {
    let scopes = Scopes::from_iter(scopes.iter().copied());
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

pub(crate) fn record_store(f: &Fixture) -> RecordStore {
    let core = stube_authz::builtins::builtins();
    let collection = stube_sdk::records::collection_type();
    let record = stube_sdk::records::record_type("tables");
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|definition| (stube_sdk::CORE_ID, definition))
            .chain([("tables", &collection), ("tables", &record)]),
    )
    .unwrap();
    RecordStore::new(
        f.db().clone(),
        "tables",
        Arc::new(stube_authz::engine::Engine::new(Arc::new(schema))),
        Arc::new(PgChanges::new(Arc::new(NoSealer), Arc::new(ZeroEpoch))),
        Arc::new(ModuleEvents::records()),
        Arc::new(SealedCursors::new(Arc::new(NoSealer))),
    )
    .unwrap()
    .with_comparisons()
}

pub(crate) async fn begin_core(db: &Db, scope: &TxScope) -> HouseholdTx {
    ModuleTxSource::core(db.clone()).begin(scope).await.unwrap()
}

pub(crate) async fn begin_module(db: &Db, module: &str, scope: &TxScope) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), module)
        .unwrap()
        .begin(scope)
        .await
        .unwrap()
}

pub(crate) async fn begin(f: &Fixture, household: HouseholdId) -> HouseholdTx {
    begin_core(f.db(), &TxScope::for_job(household, "test")).await
}

pub(crate) async fn choose(f: &Fixture, household: HouseholdId, module: &str, enabled: bool) {
    let mut tx = begin(f, household).await;
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (household_id, module_id) DO UPDATE SET enabled = EXCLUDED.enabled",
    )
    .bind(household)
    .bind(module)
    .bind(enabled)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub(crate) async fn pid(conn: &mut PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .unwrap()
}

/// Waits until `expected` backends wait, directly or not, for `blocker`.
pub(crate) async fn wait_until_blocked(
    conn: &mut PgConnection,
    blocker: i32,
    expected: usize,
) -> Vec<i32> {
    let wait = async {
        loop {
            let waiting: Vec<i32> = sqlx::query_scalar(
                "WITH RECURSIVE blocked(pid) AS ( \
                 SELECT $1::int UNION SELECT l.pid FROM pg_locks l \
                 JOIN blocked b ON b.pid = ANY(pg_blocking_pids(l.pid)) \
                 WHERE NOT l.granted) SELECT pid FROM blocked WHERE pid <> $1 ORDER BY pid",
            )
            .bind(blocker)
            .fetch_all(&mut *conn)
            .await
            .unwrap();
            if waiting.len() == expected {
                return waiting;
            }
            assert!(waiting.len() < expected, "unexpected blocked: {waiting:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(PATIENCE, wait).await.unwrap()
}

pub(crate) async fn wait_until<F, Fut, T>(what: &str, mut generate: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        if let Some(value) = generate().await {
            return value;
        }
        assert!(tokio::time::Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// A shared Pantry table with Stock and Minimum fields.
pub(crate) struct PantryStock {
    records: RecordStore,
    actor: Principal,
    table: Uuid,
    stock: Uuid,
    minimum: Uuid,
}

#[derive(Clone, Copy)]
pub(crate) struct Row {
    pub(crate) id: Uuid,
    pub(crate) revision: i64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Receipt {
    pub(crate) binding: Uuid,
    pub(crate) generation: i64,
    pub(crate) event: EventId,
    pub(crate) revision: i64,
    pub(crate) approval: Option<Uuid>,
}

impl PantryStock {
    pub(crate) async fn new(f: &Fixture, actor: Principal) -> Self {
        let records = record_store(f);
        let mut table = records.create(&actor, None, "Pantry").await.unwrap();
        for name in ["Stock", "Minimum"] {
            let change = SchemaChange::Add {
                name: name.to_owned(),
                kind: FieldKind::Decimal,
            };
            table = records
                .alter(&actor, None, table.id, table.revision, change)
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

    pub(crate) fn actor(&self) -> &Principal {
        &self.actor
    }

    pub(crate) fn table_id(&self) -> Uuid {
        self.table
    }

    pub(crate) fn stock_id(&self) -> Uuid {
        self.stock
    }

    pub(crate) fn household(&self) -> HouseholdId {
        self.actor.household_id().unwrap()
    }

    pub(crate) async fn insert_row(&self) -> Row {
        self.insert_row_with("3", "3").await
    }

    pub(crate) async fn insert_row_with(&self, stock: &str, minimum: &str) -> Row {
        let cells = BTreeMap::from([
            (self.stock, Cell::Decimal(stock.into())),
            (self.minimum, Cell::Decimal(minimum.into())),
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

    pub(crate) fn source(&self, row: Uuid) -> ComparisonSource {
        ComparisonSource {
            collection: GlobalId::from_parts("tables", "collection", self.table).unwrap(),
            row: GlobalId::from_parts("tables", "record", row).unwrap(),
            stock: GlobalId::from_parts("tables", "field", self.stock).unwrap(),
            minimum: GlobalId::from_parts("tables", "field", self.minimum).unwrap(),
        }
    }

    pub(crate) async fn patch(&self, row: &mut Row, value: &str) -> i64 {
        let edit = BTreeMap::from([(self.stock, Some(Cell::Decimal(value.into())))]);
        let patched = self
            .records
            .patch(&self.actor, None, self.table, row.id, row.revision, edit)
            .await
            .unwrap();
        row.revision = patched.revision;
        row.revision
    }

    pub(crate) async fn bind(
        &self,
        actor: &Principal,
        source: &ComparisonSource,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) {
        self.records
            .bind_comparison(actor, source, binding, generation, consumer)
            .await
            .unwrap();
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "the shared approval helper names its whole comparison"
    )]
    pub(crate) async fn approve(
        &self,
        f: &Fixture,
        actor: &Principal,
        row: Uuid,
        rule: GlobalId,
        binding: Uuid,
        generation: i64,
        consumer: &str,
        action: &str,
        list: GlobalId,
        label: &str,
    ) {
        let source = self.source(row);
        self.bind(actor, &source, binding, generation, consumer)
            .await;
        let approval = ComparisonApproval {
            rule,
            generation,
            binding,
            consumer: consumer.into(),
            source,
            action: action.into(),
            input: json!({"list_id": list.to_string(), "label": label}),
            target: list,
        };
        let scope = TxScope::from_principal(actor).unwrap();
        let mut tx = begin_core(f.db(), &scope).await;
        self.records
            .confirm_comparison_in(&mut tx, actor, &approval, &["tasks:write"])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    pub(crate) async fn collection_revision(&self) -> i64 {
        self.records
            .list(&self.actor)
            .await
            .unwrap()
            .iter()
            .find(|listed| listed.id == self.table)
            .unwrap()
            .revision
    }

    pub(crate) async fn set_reader(&self, member: &Principal, revision: i64, granted: bool) -> i64 {
        let updated = self
            .records
            .grant(
                &self.actor,
                None,
                self.table,
                revision,
                member.account_id().unwrap(),
                granted.then_some(Grant::Reader),
            )
            .await
            .unwrap();
        updated.revision
    }

    pub(crate) async fn disable_comparison(
        &self,
        actor: &Principal,
        binding: Uuid,
        generation: i64,
        consumer: &str,
    ) {
        self.records
            .disable_comparison(actor, binding, generation, consumer)
            .await
            .unwrap();
    }
}

pub(crate) async fn receipts(
    db: &Db,
    household: HouseholdId,
    binding: Uuid,
    row: Uuid,
) -> Vec<Receipt> {
    let scope = TxScope::for_job(household, "workflows.test");
    let mut tx = begin_module(db, "workflows", &scope).await;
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
