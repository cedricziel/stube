//! `core.instance_audit`: what server admins changed for the whole server. Only they read
//! it, so its details may name a folder of the server (manage-mounts design D6).

use serde_json::Value;
use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use stube_sdk::{AccountId, InstanceAuditEntry};
use uuid::Uuid;

use crate::{Db, DbError, InstanceTx};

/// One stored entry.
#[derive(Debug, sqlx::FromRow)]
pub struct Entry {
    /// The entry's `UUIDv7`, in the order of writing.
    pub id: Uuid,
    /// When it was written.
    pub occurred_at: OffsetDateTime,
    /// Who did it; the account may be gone.
    pub account_id: Uuid,
    /// The module whose settings changed.
    pub module_id: String,
    /// What was done.
    pub action: String,
    /// What it was done to.
    pub object_id: String,
    /// What the module says about it.
    pub details: Value,
}

/// Writes `entry` in the transaction of the change it is about. Needs instance scope.
pub(crate) async fn record(
    conn: &mut PgConnection,
    module: &str,
    account: AccountId,
    entry: &InstanceAuditEntry,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.instance_audit \
           (id, account_id, module_id, action, object_id, details) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(Uuid::now_v7())
    .bind(account)
    .bind(module)
    .bind(entry.action())
    .bind(entry.object_id())
    .bind(entry.details())
    .execute(conn)
    .await?;
    Ok(())
}

/// Up to `limit` entries, newest first, older than the entry `before`.
///
/// # Errors
///
/// [`DbError`] when the database fails.
pub async fn list(db: &Db, before: Option<Uuid>, limit: i64) -> Result<Vec<Entry>, DbError> {
    let mut tx = db.instance_tx().await?;
    let entries = sqlx::query_as(
        "SELECT id, occurred_at, account_id, module_id, action, object_id, details \
         FROM core.instance_audit \
         WHERE $1::uuid IS NULL OR id < $1 ORDER BY id DESC LIMIT $2",
    )
    .bind(before)
    .bind(limit)
    .fetch_all(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(entries)
}

/// Deletes up to `limit` entries older than 365 days in `tx`, which is what the table's
/// guard allows; returns how many.
///
/// # Errors
///
/// The database failed.
pub async fn prune_batch(tx: &mut InstanceTx, limit: i64) -> Result<u64, sqlx::Error> {
    let deleted = sqlx::query(
        "DELETE FROM core.instance_audit WHERE id IN ( \
           SELECT id FROM core.instance_audit \
           WHERE occurred_at < now() - interval '365 days' LIMIT $1)",
    )
    .bind(limit)
    .execute(tx.conn())
    .await?;
    Ok(deleted.rows_affected())
}
