use serde_json::{Value, json};
use stube_sdk::db::sqlx;
use stube_sdk::{GlobalId, HouseholdTx};
use uuid::Uuid;

use crate::fixture::begin;
use crate::parity::Fixture;

pub(crate) async fn insert_own_row(tx: &mut HouseholdTx, id: Uuid) {
    sqlx::query("INSERT INTO m_rules.own_rows (household_id, id) VALUES ($1, $2)")
        .bind(tx.household())
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
}

async fn scalar(f: &Fixture, sql: &'static str) -> i64 {
    let mut tx = begin(f, f.home).await;
    let value = sqlx::query_scalar(sql).fetch_one(tx.conn()).await.unwrap();
    tx.rollback().await.unwrap();
    value
}

pub(crate) async fn own_rows(f: &Fixture) -> i64 {
    scalar(f, "SELECT count(*) FROM m_rules.own_rows").await
}

pub(crate) async fn binding_count(f: &Fixture, binding: Uuid) -> i64 {
    let mut tx = begin(f, f.home).await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.record_comparisons WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(f.home)
    .bind(binding)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

pub(crate) async fn approval_count(f: &Fixture, binding: Uuid) -> i64 {
    let mut tx = begin(f, f.home).await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.record_approvals WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(f.home)
    .bind(binding)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

pub(crate) async fn approval_scopes(f: &Fixture, binding: Uuid) -> Option<Vec<String>> {
    let mut tx = begin(f, f.home).await;
    let scopes = sqlx::query_scalar(
        "SELECT approved_scopes FROM core.record_approvals WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(f.home)
    .bind(binding)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    scopes
}

pub(crate) async fn binding_state(
    f: &Fixture,
    binding: Uuid,
) -> Option<(Option<Uuid>, i64, String)> {
    let mut tx = begin(f, f.home).await;
    let state = sqlx::query_as(
        "SELECT collection_id, generation, consumer FROM core.record_comparisons \
         WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(f.home)
    .bind(binding)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    state
}

pub(crate) fn input(list: &GlobalId, label: &str) -> Value {
    json!({"list_id": list.to_string(), "label": label})
}
