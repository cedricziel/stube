//! Prunes the change log (design §11): entries older than 30 days, in batches of whole
//! transactions, each batch in an `InstanceTx`.

use stube_db::{Db, DbError};

/// Transactions (sequence groups) deleted per batch.
const BATCH: i64 = 1000;

/// Deletes every entry committed more than 30 days ago, batch after batch; returns how
/// many. A batch deletes whole transactions, so a reader never sees part of one.
///
/// # Errors
///
/// When the database fails; batches committed before stay deleted.
pub async fn prune_changes(db: &Db) -> Result<u64, DbError> {
    let mut deleted = 0;
    loop {
        let mut tx = db.instance_tx().await?;
        let (entries, groups): (i64, i64) = sqlx::query_as(
            "WITH groups AS ( \
               SELECT DISTINCT household_id, collection, seq FROM core.change_log \
               WHERE committed_at < now() - interval '30 days' LIMIT $1), \
             gone AS ( \
               DELETE FROM core.change_log AS log USING groups \
               WHERE (log.household_id, log.collection, log.seq) \
                   = (groups.household_id, groups.collection, groups.seq) \
               RETURNING 1) \
             SELECT (SELECT count(*) FROM gone), (SELECT count(*) FROM groups)",
        )
        .bind(BATCH)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        deleted += entries.unsigned_abs();
        if groups < BATCH {
            return Ok(deleted);
        }
    }
}
