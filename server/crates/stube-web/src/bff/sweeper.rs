//! Deletes expired web sessions (design D16) and expired handoff codes (D28):
//! every hour, past their idle or absolute expiry, in batches of 1000, each in
//! an `InstanceTx`. A request already refuses an expired session or code; the
//! sweeper removes the ones nobody comes back with.

use std::time::Duration;

use stube_db::{Db, DbError};
use time::OffsetDateTime;

use super::BffServices;

/// How often the sweeper runs.
const SWEEP_INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Sessions deleted per transaction.
const BATCH: u16 = 1000;

/// Deletes every session past its idle or absolute expiry at `now`, batch
/// after batch; returns how many.
///
/// # Errors
///
/// When the database fails; batches committed before stay deleted.
pub(super) async fn sweep_expired(db: &Db, now: OffsetDateTime) -> Result<u64, DbError> {
    let mut deleted = 0;
    loop {
        let mut tx = db.instance_tx().await?;
        let batch = sqlx::query(
            // The outer condition is checked again on a row a request
            // extended meanwhile, which the subquery alone would not be.
            "DELETE FROM core.web_sessions WHERE id IN ( \
               SELECT id FROM core.web_sessions \
               WHERE idle_expires_at <= $1 OR absolute_expires_at <= $1 LIMIT $2) \
             AND (idle_expires_at <= $1 OR absolute_expires_at <= $1)",
        )
        .bind(now)
        .bind(i32::from(BATCH))
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        deleted += batch;
        // A short batch is not the end: the recheck may have skipped rows a
        // request extended, with more expired rows behind them.
        if batch == 0 {
            return Ok(deleted);
        }
    }
}

/// Deletes every handoff code past its expiry at `now`, in batches like
/// [`sweep_expired`]; returns how many. A request already refuses an expired
/// code; this removes the ones nobody redeemed.
///
/// # Errors
///
/// When the database fails; batches committed before stay deleted.
pub(super) async fn sweep_handoffs(db: &Db, now: OffsetDateTime) -> Result<u64, DbError> {
    let mut deleted = 0;
    loop {
        let mut tx = db.instance_tx().await?;
        let batch = sqlx::query(
            "DELETE FROM core.web_handoffs WHERE code_hash IN ( \
               SELECT code_hash FROM core.web_handoffs WHERE expires_at <= $1 LIMIT $2)",
        )
        .bind(now)
        .bind(i32::from(BATCH))
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        deleted += batch;
        if batch < u64::from(BATCH) {
            return Ok(deleted);
        }
    }
}

/// The web session sweeper; it stops when dropped.
#[derive(Debug)]
pub struct WebSessionSweeper(tokio::task::AbortHandle);

impl WebSessionSweeper {
    /// Sweeps `bff`'s sessions now and every hour after.
    #[must_use]
    pub fn spawn(bff: &BffServices) -> Self {
        let (db, clock) = (bff.db.clone(), bff.clock.clone());
        let task = tokio::spawn(async move {
            let mut every = tokio::time::interval(SWEEP_INTERVAL);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                match sweep_expired(&db, clock.now()).await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired web sessions"),
                    Err(error) => tracing::warn!(%error, "could not sweep web sessions"),
                }
                match sweep_handoffs(&db, clock.now()).await {
                    Ok(deleted) => tracing::debug!(deleted, "swept expired handoff codes"),
                    Err(error) => tracing::warn!(%error, "could not sweep handoff codes"),
                }
            }
        });
        Self(task.abort_handle())
    }
}

impl Drop for WebSessionSweeper {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[cfg(test)]
mod tests {
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use time::Duration;
    use uuid::Uuid;

    use super::*;

    /// Inserts a session of `account` expiring at `idle` and `absolute`.
    async fn session(
        db: &Db,
        account: Uuid,
        idle: OffsetDateTime,
        absolute: OffsetDateTime,
    ) -> Uuid {
        let id = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.web_sessions (id, token_hash, account_id, csrf_secret, \
               created_at, last_seen_at, idle_expires_at, absolute_expires_at) \
             VALUES ($1, sha256($1::text::bytea), $2, sha256($1::text::bytea), \
               $3, $3, $3, $4)",
        )
        .bind(id)
        .bind(account)
        .bind(idle)
        .bind(absolute)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn deletes_idle_and_absolute_expired() {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db();
        migrate(
            db,
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let account = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', 'alice', 'Alice', now())",
        )
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let (later, earlier) = (now + Duration::hours(1), now - Duration::seconds(1));
        let live = session(db, account, later, now + Duration::days(60)).await;
        session(db, account, earlier, now + Duration::days(60)).await;
        // `idle_expires_at` never passes `absolute_expires_at` in practice;
        // either deadline alone ends the session.
        session(db, account, later, earlier).await;
        session(db, account, now, later).await;

        assert_eq!(sweep_expired(db, now).await.unwrap(), 3);
        let mut tx = db.instance_tx().await.unwrap();
        let left: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM core.web_sessions")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(left, [live]);
        assert_eq!(sweep_expired(db, now).await.unwrap(), 0);

        // More than one batch.
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.web_sessions (id, token_hash, account_id, csrf_secret, \
               created_at, last_seen_at, idle_expires_at, absolute_expires_at) \
             SELECT gen_random_uuid(), sha256(i::text::bytea), $1, sha256(i::text::bytea), \
               $2, $2, $2, $2 FROM generate_series(1, 2500) AS i",
        )
        .bind(account)
        .bind(earlier)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(sweep_expired(db, now).await.unwrap(), 2500);
    }

    #[tokio::test]
    async fn sweeper_deletes_expired_codes() {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db();
        migrate(
            db,
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        let account = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', 'alice', 'Alice', now())",
        )
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let insert = |at: OffsetDateTime, count: i32| async move {
            let mut tx = db.instance_tx().await.unwrap();
            sqlx::query(
                "INSERT INTO core.web_handoffs \
                   (code_hash, account_id, household_id, parent_sid, scopes, expires_at) \
                 SELECT sha256((random() * i)::text::bytea || i::text::bytea), $1, \
                   gen_random_uuid(), gen_random_uuid(), '{core:read}', $2 \
                 FROM generate_series(1, $3) AS i",
            )
            .bind(account)
            .bind(at)
            .bind(count)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        };
        insert(now + Duration::seconds(1), 2).await;
        // Expired exactly now, and more than one batch of earlier ones.
        insert(now, 1).await;
        insert(now - Duration::minutes(5), 2500).await;

        assert_eq!(sweep_handoffs(db, now).await.unwrap(), 2501);
        let mut tx = db.instance_tx().await.unwrap();
        let left: i64 = sqlx::query_scalar("SELECT count(*) FROM core.web_handoffs")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(left, 2, "unexpired codes stay");
        assert_eq!(sweep_handoffs(db, now).await.unwrap(), 0);
    }
}
