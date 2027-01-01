//! Shared reads and calls for the repeat-execution tests.

use serde_json::Value;
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx::{self, PgPool};
use stube_sdk::jobs::{ExecutionState, JobError, JobId, Jobs as _};
use uuid::Uuid;

use super::setup::{Case, service};
use crate::fixture::begin;

pub(crate) const CONSUMER: &str = "pantry.stock";

pub(crate) async fn job_json(admin: &PgPool, job: JobId) -> Value {
    let text: String =
        sqlx::query_scalar("SELECT to_jsonb(j)::text FROM core.jobs j WHERE j.id = $1")
            .bind(job)
            .fetch_one(admin)
            .await
            .unwrap();
    serde_json::from_str(&text).unwrap()
}

pub(crate) async fn executions_json(admin: &PgPool, household: HouseholdId) -> Vec<Value> {
    let texts: Vec<String> = sqlx::query_scalar(
        "SELECT to_jsonb(e)::text FROM core.record_executions e \
         WHERE e.household_id = $1 ORDER BY e.job_id, e.execution_key",
    )
    .bind(household)
    .fetch_all(admin)
    .await
    .unwrap();
    texts
        .into_iter()
        .map(|text| serde_json::from_str(&text).unwrap())
        .collect()
}

pub(crate) async fn execution_key(admin: &PgPool, job: JobId) -> String {
    sqlx::query_scalar("SELECT execution_key::text FROM core.record_executions WHERE job_id = $1")
        .bind(job)
        .fetch_one(admin)
        .await
        .unwrap()
}

pub(crate) async fn items(
    admin: &PgPool,
    household: HouseholdId,
    list: Uuid,
) -> Vec<(String, bool)> {
    sqlx::query_as(
        "SELECT label, checked FROM m_tasks.shopping_items \
         WHERE household_id = $1 AND list_id = $2 AND deleted_at IS NULL ORDER BY id",
    )
    .bind(household)
    .bind(list)
    .fetch_all(admin)
    .await
    .unwrap()
}

pub(crate) async fn receipts(admin: &PgPool, household: HouseholdId) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT execution_key::text FROM m_tasks.action_receipts \
         WHERE household_id = $1 ORDER BY execution_key",
    )
    .bind(household)
    .fetch_all(admin)
    .await
    .unwrap()
}

pub(crate) async fn repeat(case: &Case, job: JobId) -> Result<(), JobError> {
    let mut tx = begin(&case.f, case.f.home).await;
    let result = service().repeat_execution(&mut tx, job).await;
    if result.is_ok() {
        tx.commit().await.unwrap();
    } else {
        tx.rollback().await.unwrap();
    }
    result
}

pub(crate) async fn states(case: &Case, jobs: &[JobId]) -> Vec<ExecutionState> {
    let mut tx = begin(&case.f, case.f.home).await;
    let result = service().execution_states(&mut tx, jobs).await.unwrap();
    tx.rollback().await.unwrap();
    result
}

pub(crate) async fn set_state(admin: &PgPool, job: JobId, state: &str) {
    sqlx::query("UPDATE core.jobs SET state = $2::core.job_state WHERE id = $1")
        .bind(job)
        .bind(state)
        .execute(admin)
        .await
        .unwrap();
}
