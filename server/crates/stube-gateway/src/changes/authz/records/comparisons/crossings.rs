//! Crossings are private receipts written with value-free update events.
use super::{assert_hidden, assert_invalid, inventory, seed};
use crate::changes::authz::Household;
use crate::idempotency::PgIdempotency;
use crate::testing::{household, household_tx, sealer};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;
use stube_db::records::RecordStore;
use stube_sdk::records::{ComparisonSource, Records, Role, Value};
use stube_sdk::{GlobalId, IdemBegin, IdemKey, Idempotency, IdempotencyCompletion, Problem};
use uuid::Uuid;

type Receipt = (Uuid, Uuid, i64, Uuid, Uuid, i64, String);
type Event = (String, String, serde_json::Value, i64);
type Cells = BTreeMap<Uuid, Option<Value>>;
type Binding = (Uuid, i64, Uuid, Uuid, Uuid, Uuid);
const RECEIPTS: &str = "SELECT household_id, binding_id, generation, event_id, row_id, revision, module FROM core.record_crossings WHERE binding_id = $1 ORDER BY revision";
const BINDING: &str = "SELECT creator_id, generation, collection_id, row_id, stock_field_id, minimum_field_id FROM core.record_comparisons WHERE binding_id = $1";
const EVENTS: &str = "SELECT e.type, e.subject, e.envelope->'data', (e.envelope->>'subjectversion')::bigint FROM core.record_crossings c JOIN core.events e ON e.id = c.event_id WHERE c.binding_id = $1 ORDER BY c.revision";
const UPDATED_EVENTS: &str =
    "SELECT count(*) FROM core.events WHERE type = 'dev.stube.records.record.updated'";
const BLOCKED_TIMEOUT: Duration = Duration::from_secs(5);
const PANTRY: &str = "workflows.pantry";
const OTHER: &str = "workflows.other";

async fn fetch_receipts(conn: &mut sqlx::PgConnection, binding: Uuid) -> Vec<Receipt> {
    let query = sqlx::query_as(RECEIPTS).bind(binding);
    query.fetch_all(conn).await.unwrap()
}

fn edit(field: Uuid, value: &str) -> Cells {
    BTreeMap::from([(field, Some(Value::Decimal(value.into())))])
}

#[derive(Clone)]
struct Fixture {
    house: Arc<Household>,
    store: Arc<RecordStore>,
    source: ComparisonSource,
    table: Uuid,
    binding: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        let (house, records, table, _) = inventory().await;
        let (source, _) = seed(&records, &house.admin, table).await;
        Self {
            house: Arc::new(house),
            store: Arc::new(records),
            source,
            table,
            binding: Uuid::now_v7(),
        }
    }

    fn with_comparisons(mut self) -> Self {
        let records = Arc::try_unwrap(self.store).expect("sole fixture owner");
        self.store = Arc::new(records.with_comparisons());
        self
    }

    fn expected_binding(&self, source: &ComparisonSource, generation: i64) -> Binding {
        let creator = self.house.admin.account_id().unwrap().uuid();
        let collection = source.collection.uuid();
        let row = source.row.uuid();
        let stock = source.stock.uuid();
        let minimum = source.minimum.uuid();
        (creator, generation, collection, row, stock, minimum)
    }

    async fn bound(&self) -> Binding {
        let mut tx = self.house.tx().await;
        let query = sqlx::query_as(BINDING).bind(self.binding);
        let binding = query.fetch_one(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        binding
    }

    async fn try_bind(&self, source: &ComparisonSource, generation: i64) -> Result<(), Problem> {
        let binding = self.binding;
        let call =
            self.store
                .bind_comparison(&self.house.admin, source, binding, generation, PANTRY);
        call.await
    }

    async fn consumer_state(&self) -> (Option<String>, i64, Option<Uuid>) {
        let mut tx = self.house.tx().await;
        let query = sqlx::query_as(
            "SELECT consumer, generation, collection_id FROM core.record_comparisons WHERE binding_id = $1",
        );
        let state = query.bind(self.binding).fetch_one(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        state
    }

    async fn row_bindings(&self) -> i64 {
        let mut tx = self.house.tx().await;
        let query = sqlx::query_scalar(
            "SELECT count(*) FROM core.record_comparisons WHERE module = 'tables' AND row_id = $1",
        );
        let count = query
            .bind(self.source.row.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }

    async fn bind(&self, source: &ComparisonSource, generation: i64) {
        self.try_bind(source, generation).await.unwrap();
    }

    async fn patch(&self, row: Uuid, revision: i64, cells: Cells) -> i64 {
        let call = self
            .store
            .patch(&self.house.admin, None, self.table, row, revision, cells);
        let patched = call.await.unwrap();
        assert_eq!(patched.revision, revision + 1);
        patched.revision
    }

    async fn receipts(&self) -> Vec<Receipt> {
        let mut tx = self.house.tx().await;
        let rows = fetch_receipts(tx.conn(), self.binding).await;
        tx.commit().await.unwrap();
        rows
    }

    async fn revisions(&self) -> Vec<i64> {
        self.receipts().await.iter().map(|r| r.5).collect()
    }

    async fn second_row(&self) -> ComparisonSource {
        let cells: BTreeMap<Uuid, Value> = BTreeMap::from([
            (self.source.stock.uuid(), Value::Decimal("4".into())),
            (self.source.minimum.uuid(), Value::Decimal("3".into())),
        ]);
        let store = &self.store;
        let call = store.insert(&self.house.admin, None, self.table, cells);
        let row = call.await.unwrap().id;
        ComparisonSource {
            row: GlobalId::from_parts("tables", "record", row).unwrap(),
            ..self.source.clone()
        }
    }

    fn assert_receipt(&self, receipt: &Receipt, generation: i64, row: Uuid, revision: i64) {
        let home = self.house.home.uuid();
        assert_eq!(receipt.0, home);
        assert_eq!(receipt.1, self.binding);
        assert_eq!(receipt.2, generation);
        assert_eq!(receipt.4, row);
        assert_eq!(receipt.5, revision);
        assert_eq!(receipt.6, "tables");
    }

    async fn reject_invalid(&self, source: &ComparisonSource, generation: i64) {
        let before = self.bound().await;
        assert_invalid(self.try_bind(source, generation).await);
        assert_eq!(self.bound().await, before);
    }
}

#[tokio::test]
async fn same_generation_bind_requires_identical_source() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    fixture.bind(&source, 1).await;
    fixture.bind(&source, 1).await;
    let expected = fixture.expected_binding(&source, 1);
    assert_eq!(fixture.bound().await, expected);
    let second = fixture.second_row().await;
    let swapped = ComparisonSource {
        stock: source.minimum.clone(),
        minimum: source.stock.clone(),
        ..source.clone()
    };
    let wrong = ComparisonSource {
        row: GlobalId::from_parts("other", "record", source.row.uuid()).unwrap(),
        ..source
    };
    fixture.reject_invalid(&second, 1).await;
    fixture.reject_invalid(&swapped, 1).await;
    let before = fixture.bound().await;
    assert_hidden(fixture.try_bind(&wrong, 1).await);
    assert_eq!(fixture.bound().await, before);
}

#[tokio::test]
async fn different_owner_with_reader_access_cannot_take_over_binding() {
    let fixture = Fixture::new().await.with_comparisons();
    fixture.bind(&fixture.source, 1).await;
    let admin = &fixture.house.admin;
    let store = &fixture.store;
    let table = fixture.table;
    let bob = fixture.house.bob.account_id().unwrap();
    let granted = store.grant(admin, None, table, 4, bob, Some(Role::Reader));
    assert_eq!(granted.await.unwrap().revision, 5);
    let check = store.check_comparison(&fixture.house.bob, &fixture.source);
    check.await.unwrap();
    let before = fixture.bound().await;
    assert_eq!(before, fixture.expected_binding(&fixture.source, 1));
    let actor = &fixture.house.bob;
    let binding = fixture.binding;
    let takeover = store.bind_comparison(actor, &fixture.source, binding, 2, PANTRY);
    assert_hidden(takeover.await);
    assert_eq!(fixture.bound().await, before);
    let disable = store.disable_comparison(actor, binding, 1, PANTRY);
    assert_hidden(disable.await);
    assert_eq!(fixture.bound().await, before);
}

#[tokio::test]
async fn another_consumer_cannot_rebind_or_disable() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    let second = fixture.second_row().await;
    let store = &fixture.store;
    let admin = &fixture.house.admin;
    let binding = fixture.binding;
    let pantry = (Some(PANTRY.to_owned()), 1, Some(source.collection.uuid()));

    fixture.bind(&source, 1).await;
    assert_eq!(fixture.consumer_state().await, pantry);
    fixture
        .patch(source.row.uuid(), 1, edit(source.stock.uuid(), "2"))
        .await;
    let receipts = fixture.receipts().await;
    assert_eq!(receipts.len(), 1, "initial crossing receipt");
    let before = fixture.bound().await;
    assert_eq!(before, fixture.expected_binding(&source, 1));

    fixture.bind(&source, 1).await;
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, pantry);
    assert_eq!(
        fixture.receipts().await,
        receipts,
        "exact retry lost receipts"
    );

    assert_hidden(
        store
            .bind_comparison(admin, &source, binding, 1, OTHER)
            .await,
    );
    assert_hidden(
        store
            .bind_comparison(admin, &second, binding, 2, OTHER)
            .await,
    );
    assert_hidden(store.disable_comparison(admin, binding, 1, OTHER).await);
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, pantry);
    assert_eq!(
        fixture.receipts().await,
        receipts,
        "other consumer mutated receipts"
    );

    fixture.bind(&second, 2).await;
    assert_eq!(fixture.bound().await, fixture.expected_binding(&second, 2));
    assert_eq!(
        fixture.consumer_state().await,
        (Some(PANTRY.to_owned()), 2, Some(second.collection.uuid()))
    );
    store
        .disable_comparison(admin, binding, 2, PANTRY)
        .await
        .unwrap();
    let disabled = (Some(PANTRY.to_owned()), 2, None);
    assert_eq!(fixture.consumer_state().await, disabled);
    assert_hidden(
        store
            .bind_comparison(admin, &second, binding, 3, OTHER)
            .await,
    );
    assert_hidden(store.disable_comparison(admin, binding, 2, OTHER).await);
    assert_eq!(fixture.consumer_state().await, disabled);

    fixture.bind(&second, 3).await;
    assert_eq!(fixture.bound().await, fixture.expected_binding(&second, 3));
    assert_eq!(
        fixture.consumer_state().await,
        (Some(PANTRY.to_owned()), 3, Some(second.collection.uuid()))
    );
    fixture
        .patch(second.row.uuid(), 1, edit(second.stock.uuid(), "2"))
        .await;
    let legacy_receipts = fixture.receipts().await;
    assert_eq!(legacy_receipts.len(), 1, "generation-three receipt");
    let mut tx = fixture.house.tx().await;
    let sql = "UPDATE core.record_comparisons SET consumer = NULL WHERE binding_id = $1";
    let query = sqlx::query(sql).bind(binding);
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let legacy = fixture.bound().await;
    assert_eq!(legacy, fixture.expected_binding(&second, 3));
    let legacy_state = (None, 3, Some(second.collection.uuid()));
    assert_eq!(fixture.consumer_state().await, legacy_state);

    assert_hidden(
        store
            .bind_comparison(admin, &second, binding, 3, PANTRY)
            .await,
    );
    assert_hidden(
        store
            .bind_comparison(admin, &source, binding, 4, PANTRY)
            .await,
    );
    assert_hidden(store.disable_comparison(admin, binding, 3, PANTRY).await);
    assert_eq!(fixture.bound().await, legacy);
    assert_eq!(fixture.consumer_state().await, legacy_state);
    assert_eq!(
        fixture.receipts().await,
        legacy_receipts,
        "legacy receipt lost"
    );
}

#[tokio::test]
async fn disabled_binding_rejects_delayed_registration() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    fixture.bind(&source, 1).await;
    fixture.bind(&source, 2).await;
    let admin = &fixture.house.admin;
    let binding = fixture.binding;
    let store = &fixture.store;
    store
        .disable_comparison(admin, binding, 2, PANTRY)
        .await
        .unwrap();
    assert_invalid(fixture.try_bind(&source, 1).await);
    assert_invalid(fixture.try_bind(&source, 2).await);
    store
        .disable_comparison(admin, binding, 2, PANTRY)
        .await
        .unwrap();
    let table = fixture.table;
    store
        .delete(admin, None, table, source.row.uuid(), 1)
        .await
        .unwrap();
    let other = fixture.second_row().await;
    assert_invalid(fixture.try_bind(&other, 1).await);
    assert_invalid(fixture.try_bind(&other, 2).await);
    fixture.bind(&other, 3).await;
    let expected = fixture.expected_binding(&other, 3);
    assert_eq!(fixture.bound().await, expected);
}

#[tokio::test]
async fn active_source_deletion_retains_binding_generation() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    fixture.bind(&source, 1).await;
    let admin = &fixture.house.admin;
    let store = &fixture.store;
    let other = store.create(admin, None, "Other").await.unwrap();
    let (second, _) = seed(store, admin, other.id).await;
    fixture.bind(&second, 2).await;
    store
        .delete(admin, None, other.id, second.row.uuid(), 1)
        .await
        .unwrap();
    let mut tx = fixture.house.tx().await;
    for sql in [
        "DELETE FROM core.record_fields WHERE module = 'tables' AND collection_id = $1",
        "DELETE FROM core.record_collections WHERE module = 'tables' AND id = $1",
    ] {
        sqlx::query(sql)
            .bind(other.id)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_invalid(fixture.try_bind(&source, 1).await);
    fixture.bind(&source, 3).await;
    let expected = fixture.expected_binding(&source, 3);
    assert_eq!(fixture.bound().await, expected);
}

#[tokio::test]
async fn full_row_rejects_foreign_and_unknown_bindings_but_allows_exact_retry() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    fixture.bind(&source, 1).await;
    let admin = &fixture.house.admin;
    let store = &fixture.store;
    for _ in 1..16 {
        let binding = Uuid::now_v7();
        store
            .bind_comparison(admin, &source, binding, 1, PANTRY)
            .await
            .unwrap();
    }
    let bob = fixture.house.bob.account_id().unwrap();
    let granted = store.grant(admin, None, fixture.table, 4, bob, Some(Role::Reader));
    assert_eq!(granted.await.unwrap().revision, 5);
    let before = fixture.bound().await;
    assert_eq!(before, fixture.expected_binding(&source, 1));
    let pantry = (Some(PANTRY.to_owned()), 1, Some(source.collection.uuid()));
    assert_eq!(fixture.consumer_state().await, pantry);
    assert_eq!(fixture.row_bindings().await, 16);
    let actor = &fixture.house.bob;
    let binding = fixture.binding;
    let takeover = store
        .bind_comparison(actor, &source, binding, 2, PANTRY)
        .await;
    let unknown = store
        .bind_comparison(actor, &source, Uuid::now_v7(), 2, PANTRY)
        .await;
    assert_invalid(takeover);
    assert_invalid(unknown);
    assert_eq!(fixture.bound().await, before);

    let identical = |result: Result<(), Problem>| {
        let error = result.unwrap_err();
        assert_invalid(Err(error.clone()));
        serde_json::to_value(&error).unwrap()
    };
    let other_existing = store
        .bind_comparison(admin, &source, binding, 2, OTHER)
        .await;
    let other_unknown = store
        .bind_comparison(admin, &source, Uuid::now_v7(), 2, OTHER)
        .await;
    assert_eq!(identical(other_existing), identical(other_unknown));
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, pantry);
    assert_eq!(fixture.row_bindings().await, 16);

    let mut tx = fixture.house.tx().await;
    let legacy_sql = "UPDATE core.record_comparisons SET consumer = NULL WHERE binding_id = $1";
    let query = sqlx::query(legacy_sql).bind(binding);
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    let legacy = (None, 1, Some(source.collection.uuid()));
    assert_eq!(fixture.consumer_state().await, legacy);
    let legacy_existing = store
        .bind_comparison(admin, &source, binding, 2, PANTRY)
        .await;
    let legacy_unknown = store
        .bind_comparison(admin, &source, Uuid::now_v7(), 2, PANTRY)
        .await;
    assert_eq!(identical(legacy_existing), identical(legacy_unknown));
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, legacy);
    assert_eq!(fixture.row_bindings().await, 16);

    let mut tx = fixture.house.tx().await;
    let restore_sql = "UPDATE core.record_comparisons SET consumer = $2 WHERE binding_id = $1";
    let query = sqlx::query(restore_sql).bind(binding).bind(PANTRY);
    query.execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(fixture.consumer_state().await, pantry);
    fixture.bind(&source, 1).await;
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, pantry);
    assert_eq!(fixture.row_bindings().await, 16);
}

#[tokio::test]
async fn malformed_consumer_name_is_rejected() {
    let fixture = Fixture::new().await.with_comparisons();
    let source = fixture.source.clone();
    fixture.bind(&source, 1).await;
    let store = &fixture.store;
    let admin = &fixture.house.admin;
    let binding = fixture.binding;
    let before = fixture.bound().await;
    let pantry = (Some(PANTRY.to_owned()), 1, Some(source.collection.uuid()));
    for consumer in [
        "",
        "pantry",
        "workflows.",
        ".pantry",
        "workflows..pantry",
        "Workflows.pantry",
        "workflows.Pantry",
        "workflows.1pantry",
        "workflows.pan/try",
    ] {
        let bind = store.bind_comparison(admin, &source, binding, 2, consumer);
        assert_invalid(bind.await);
        let disable = store.disable_comparison(admin, binding, 1, consumer);
        assert_invalid(disable.await);
    }
    assert_eq!(fixture.bound().await, before);
    assert_eq!(fixture.consumer_state().await, pantry);
}

#[tokio::test]
async fn higher_generation_rebind_isolates_old_receipts() {
    let fixture = Fixture::new().await.with_comparisons();
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    let second = fixture.second_row().await;
    let row2 = second.row.uuid();
    fixture.bind(&fixture.source, 1).await;
    fixture.patch(row, 1, edit(stock, "2")).await;
    let old = fixture.receipts().await;
    assert_eq!(old.len(), 1, "first crossing receipt");
    fixture.assert_receipt(&old[0], 1, row, 2);
    let old_event = old[0].3;
    fixture.bind(&second, 2).await;
    let expected = fixture.expected_binding(&second, 2);
    assert_eq!(fixture.bound().await, expected);
    fixture.reject_invalid(&fixture.source, 1).await;
    fixture.patch(row2, 1, edit(stock, "2")).await;
    let receipts = fixture.receipts().await;
    let current: Vec<_> = receipts.iter().filter(|r| r.2 == 2).collect();
    assert_eq!(current.len(), 1, "one current-generation receipt");
    let receipt = current[0];
    fixture.assert_receipt(receipt, 2, row2, 2);
    assert_ne!(receipt.3, old_event, "new crossing has a distinct event");
    for old in receipts.iter().filter(|r| r.2 != 2) {
        let fields = (old.2, old.4, old.5, old.3);
        assert_eq!(fields, (1, row, 2, old_event), "stays in generation 1");
    }
}

#[tokio::test]
async fn rapid_rearm_yields_two_receipts() {
    let fixture = Fixture::new().await;
    assert_hidden(fixture.try_bind(&fixture.source, 11).await);
    let fixture = fixture.with_comparisons();
    fixture.bind(&fixture.source, 11).await;
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    let minimum = fixture.source.minimum.uuid();
    for (revision, next) in [(1, "2"), (2, "1"), (3, "3"), (4, "2")] {
        fixture.patch(row, revision, edit(stock, next)).await;
    }
    assert_eq!(fixture.revisions().await, [2, 5], "rapid crossings");
    let exact = |suffix| format!("-9007199254740993.000000000000000{suffix}");
    let mut cells = edit(stock, &exact(1));
    cells.insert(minimum, Some(Value::Decimal(exact(2))));
    fixture.patch(row, 5, cells).await;
    fixture.patch(row, 6, edit(stock, &exact(3))).await;
    fixture.patch(row, 7, edit(minimum, &exact(4))).await;
    fixture.patch(row, 8, edit(stock, &exact(5))).await;
    let rows = fixture.receipts().await;
    assert_eq!(rows.iter().map(|r| r.5).collect::<Vec<_>>(), [2, 5, 7, 9]);
    let ids: BTreeSet<Uuid> = rows.iter().map(|r| r.3).collect();
    assert_eq!(ids.len(), rows.len(), "each receipt owns one event");
    for receipt in &rows {
        fixture.assert_receipt(receipt, 11, row, receipt.5);
    }
    let mut tx = fixture.house.tx().await;
    let query = sqlx::query_as(EVENTS).bind(fixture.binding);
    let events: Vec<Event> = query.fetch_all(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(events.len(), rows.len());
    for ((kind, subject, data, version), receipt) in events.iter().zip(&rows) {
        assert_eq!(kind, "dev.stube.records.record.updated");
        assert_eq!(subject, &format!("stube:tables:record:{row}"));
        assert_eq!(*version, receipt.5);
        let expected = serde_json::json!({
            "collection_id": fixture.source.collection.to_string(),
            "revision": receipt.5,
            "changed_field_ids": [stock],
        });
        assert_eq!(*data, expected, "update events carry no cell values");
    }
    fixture
        .store
        .disable_comparison(&fixture.house.admin, fixture.binding, 11, PANTRY)
        .await
        .unwrap();
    assert_eq!(fixture.receipts().await, Vec::<Receipt>::new());
}

#[tokio::test]
async fn blank_low_and_rollback_emit_none() {
    let fixture = Fixture::new().await.with_comparisons();
    let admin = &fixture.house.admin;
    let store = &fixture.store;
    let table = fixture.table;
    let call = store.open(admin, table);
    let note = call.await.unwrap().fields[0].id;
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    let minimum = fixture.source.minimum.uuid();
    let mut revision = fixture.patch(row, 1, edit(stock, "2")).await;
    fixture.bind(&fixture.source, 1).await;
    let clear = |field| BTreeMap::from([(field, None)]);
    for cells in [
        BTreeMap::from([(note, Some(Value::Text("Pantry".into())))]),
        clear(stock),
        edit(stock, "1"),
        edit(stock, "4"),
        clear(minimum),
        edit(minimum, "3"),
    ] {
        revision = fixture.patch(row, revision, cells).await;
    }
    assert_eq!(fixture.revisions().await, Vec::<i64>::new());
    let db = fixture.house.db.db().clone();
    let idempotency = Arc::new(PgIdempotency::new(db, sealer()).unwrap());
    let key = IdemKey {
        principal: admin,
        key: "rb",
        fingerprint: [7; 32],
        sealed: false,
    };
    let begin = idempotency.begin(key).await.unwrap();
    let IdemBegin::Execute(ticket) = begin else {
        panic!()
    };
    let completion = IdempotencyCompletion::new(idempotency, ticket);
    completion.abandon().await;
    let cells = edit(stock, "2");
    let crossed = store.patch(admin, Some(&completion), table, row, revision, cells);
    assert!(crossed.await.is_err());
    let kept = store.get(admin, table, row).await.unwrap();
    assert_eq!(kept.revision, revision);
    assert_eq!(kept.cells.get(&stock), Some(&Value::Decimal("4".into())));
    assert_eq!(fixture.revisions().await, Vec::<i64>::new());
    let mut tx = fixture.house.tx().await;
    let query = sqlx::query_scalar(UPDATED_EVENTS);
    let updated: i64 = query.fetch_one(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(updated, 7);
}

#[tokio::test]
async fn foreign_receipt_invisible() {
    let fixture = Fixture::new().await.with_comparisons();
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    fixture.bind(&fixture.source, 1).await;
    fixture.patch(row, 1, edit(stock, "2")).await;
    let home = fixture.receipts().await;
    let event = home[0].3;
    let other = household(&fixture.house.db, "other").await;
    let foreign = fixture.house.admin.clone().with_household_id(other);
    let store = &fixture.store;
    let table = fixture.table;
    let denied = store.patch(&foreign, None, table, row, 2, edit(stock, "4"));
    assert_hidden(denied.await.map(|_| ()));
    let binding = Uuid::now_v7();
    let denied = store.bind_comparison(&foreign, &fixture.source, binding, 1, PANTRY);
    assert_hidden(denied.await);
    let mut tx = household_tx(&fixture.house.db, other).await;
    assert_eq!(
        fetch_receipts(tx.conn(), fixture.binding).await,
        Vec::<Receipt>::new()
    );
    let sql = "SELECT count(*) FROM core.events WHERE id = $1";
    let query = sqlx::query_scalar(sql).bind(event);
    let seen: i64 = query.fetch_one(tx.conn()).await.unwrap();
    assert_eq!(seen, 0, "foreign household cannot see receipt event");
    tx.commit().await.unwrap();
    assert_eq!(fixture.revisions().await.len(), 1);
}

async fn released<T>(handle: tokio::task::JoinHandle<T>) -> T {
    let wait = tokio::time::timeout(BLOCKED_TIMEOUT, handle);
    wait.await.expect("worker stayed blocked").unwrap()
}

async fn wait_until_blocked(guard: &mut sqlx::PgConnection, blocker: i32, expected: usize) {
    tokio::time::timeout(BLOCKED_TIMEOUT, async {
        loop {
            let query = sqlx::query_scalar(
                "WITH RECURSIVE blocked(pid) AS ( \
                 SELECT $1::int UNION SELECT l.pid FROM pg_locks l \
                 JOIN blocked b ON b.pid = ANY(pg_blocking_pids(l.pid)) \
                 WHERE NOT l.granted) SELECT pid FROM blocked \
                 WHERE pid <> $1 ORDER BY pid",
            )
            .bind(blocker);
            let waiting: Vec<i32> = query.fetch_all(&mut *guard).await.unwrap();
            if waiting.len() == expected {
                break;
            }
            assert!(waiting.len() < expected, "unexpected blocked: {waiting:?}");
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("contender did not block");
}

#[tokio::test]
async fn concurrent_bind_and_patch_serialize_under_collection_lock() {
    let fixture = Fixture::new().await.with_comparisons();
    let mut guard = fixture.house.tx().await;
    let query = sqlx::query("SELECT id FROM core.record_collections WHERE id = $1 FOR UPDATE");
    let lock = query.bind(fixture.table);
    lock.execute(guard.conn()).await.unwrap();
    let query = sqlx::query_scalar("SELECT pg_backend_pid()");
    let guard_pid: i32 = query.fetch_one(guard.conn()).await.unwrap();
    let binder = {
        let task = fixture.clone();
        tokio::spawn(async move { task.bind(&task.source, 1).await })
    };
    wait_until_blocked(guard.conn(), guard_pid, 1).await;
    let patcher = {
        let task = fixture.clone();
        tokio::spawn(async move {
            let row = task.source.row.uuid();
            let stock = task.source.stock.uuid();
            task.patch(row, 1, edit(stock, "2")).await
        })
    };
    wait_until_blocked(guard.conn(), guard_pid, 2).await;
    guard.commit().await.unwrap();
    let patch_revision = released(patcher).await;
    assert_eq!(patch_revision, 2);
    released(binder).await;
    let rows = fixture.receipts().await;
    assert_eq!(rows.len(), 1, "binder first yields one crossing");
    fixture.assert_receipt(&rows[0], 1, fixture.source.row.uuid(), 2);
    let row = fixture.source.row.uuid();
    let stock = fixture.source.stock.uuid();
    fixture.patch(row, 2, edit(stock, "3")).await;
    fixture.patch(row, 3, edit(stock, "2")).await;
    let revisions = fixture.revisions().await;
    assert_eq!(revisions, [2, 4], "rearmed binding stays active");
}

mod approvals;
mod dispatch;
mod transactions;
