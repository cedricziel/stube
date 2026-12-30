//! Crossings are private receipts written with value-free update events.
use super::{assert_hidden, assert_invalid, inventory, seed};
use crate::changes::authz::Household;
use std::collections::BTreeMap;
use std::sync::Arc;
use stube_db::records::RecordStore;
use stube_sdk::records::{ComparisonSource, Records, Role, Value};
use stube_sdk::{GlobalId, Problem};
use uuid::Uuid;

type Binding = (Uuid, i64, Uuid, Uuid, Uuid, Uuid);
const BINDING: &str = "SELECT creator_id, generation, collection_id, row_id, stock_field_id, minimum_field_id FROM core.record_comparisons WHERE binding_id = $1";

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
        let call = self
            .store
            .bind_comparison(&self.house.admin, source, binding, generation);
        call.await
    }

    async fn bind(&self, source: &ComparisonSource, generation: i64) {
        self.try_bind(source, generation).await.unwrap();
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
    let takeover = store.bind_comparison(actor, &fixture.source, binding, 2);
    assert_hidden(takeover.await);
    assert_eq!(fixture.bound().await, before);
    let disable = store.disable_comparison(actor, binding, 1);
    assert_hidden(disable.await);
    assert_eq!(fixture.bound().await, before);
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
    store.disable_comparison(admin, binding, 2).await.unwrap();
    assert_invalid(fixture.try_bind(&source, 1).await);
    assert_invalid(fixture.try_bind(&source, 2).await);
    store.disable_comparison(admin, binding, 2).await.unwrap();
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
            .bind_comparison(admin, &source, binding, 1)
            .await
            .unwrap();
    }
    let bob = fixture.house.bob.account_id().unwrap();
    let granted = store.grant(admin, None, fixture.table, 4, bob, Some(Role::Reader));
    assert_eq!(granted.await.unwrap().revision, 5);
    let before = fixture.bound().await;
    assert_eq!(before, fixture.expected_binding(&source, 1));
    let actor = &fixture.house.bob;
    let binding = fixture.binding;
    let takeover = store.bind_comparison(actor, &source, binding, 2).await;
    let unknown = store
        .bind_comparison(actor, &source, Uuid::now_v7(), 2)
        .await;
    assert_invalid(takeover);
    assert_invalid(unknown);
    assert_eq!(fixture.bound().await, before);
    fixture.bind(&source, 1).await;
    assert_eq!(fixture.bound().await, before);
}
