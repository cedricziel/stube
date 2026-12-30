//! People who leave the household, come back or delete their account, and what they added.
use super::parity::Fixture;
use serde_json::json;
use std::time::Duration;
use stube_sdk::{
    AccountId, GlobalId,
    db::sqlx::{self, AssertSqlSafe},
    events::NewEvent,
};
use tokio::time::sleep;

async fn publish(f: &Fixture, type_: &str, account: AccountId) {
    let subject = GlobalId::from_parts("core", "account", account.uuid()).unwrap();
    let data = json!({"account": subject.to_string()}).to_string();
    let mut tx = f.db().instance_tx().await.unwrap();
    let event = NewEvent::new(format!("dev.stube.core.{type_}"), subject, data);
    stube_jobs::events::publish_instance(&mut tx, f.home, event)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Waits until as many of the added ones in `table` are so.
async fn reaches(f: &Fixture, table: &str, what: &str, wanted: i64) {
    let sql = format!("SELECT count(*) FROM {table} WHERE added AND {what}");
    let pool = f.admin_pool().await;
    let mut found = -1;
    for _ in 0..400 {
        found = sqlx::query_scalar(AssertSqlSafe(sql.clone()))
            .fetch_one(&pool)
            .await
            .unwrap();
        if found == wanted {
            return;
        }
        sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(found, wanted, "{sql}");
}

/// They leave, and `count` that they added wait for them.
pub(crate) async fn leave(f: &Fixture, account: AccountId, table: &str, count: i64) {
    f.leave_home(account).await;
    publish(f, "membership.removed", account).await;
    reaches(f, table, "left_at IS NOT NULL", count).await;
}

/// They are a member again and own what they did.
pub(crate) async fn join(f: &Fixture, account: AccountId, table: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id,account_id,role,created_at)
         VALUES ($1,$2,'member',now())",
    )
    .bind(f.home)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    publish(f, "membership.created", account).await;
    reaches(f, table, "left_at IS NOT NULL", 0).await;
}

/// Their account is deleted, and the `count` that others see stay behind.
pub(crate) async fn vanish(f: &Fixture, account: AccountId, table: &str, count: i64) {
    f.leave_home(account).await;
    publish(f, "account.deleted", account).await;
    reaches(f, table, "account_id IS NULL", count).await;
}

pub(crate) async fn set_role(f: &Fixture, account: AccountId, role: &str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.memberships SET role=$1 WHERE account_id=$2")
        .bind(role)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}
