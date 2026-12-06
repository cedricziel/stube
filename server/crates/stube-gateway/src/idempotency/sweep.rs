//! Deletes expired idempotency records (design §8) in batches of 1000, each in an
//! `InstanceTx`.

use stube_db::{Db, DbError};

/// Records deleted per transaction.
const BATCH: i64 = 1000;

/// Deletes every record past its `expires_at`, batch after batch; returns how many.
///
/// # Errors
///
/// When the database fails; batches committed before stay deleted.
pub async fn sweep_expired(db: &Db) -> Result<u64, DbError> {
    let mut deleted = 0;
    loop {
        let mut tx = db.instance_tx().await?;
        let batch = sqlx::query(
            "DELETE FROM core.idempotency_keys WHERE ctid IN ( \
               SELECT ctid FROM core.idempotency_keys WHERE expires_at < now() LIMIT $1)",
        )
        .bind(BATCH)
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        deleted += batch;
        if batch < BATCH.unsigned_abs() {
            return Ok(deleted);
        }
    }
}
