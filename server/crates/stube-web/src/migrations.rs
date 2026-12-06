//! The migrations of `core/web`, applied after `core/identity`, whose
//! `core.accounts` they reference.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

const MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "web_sessions",
    sql: include_str!("../migrations/0001_web_sessions.sql"),
}];

/// The web desktop's tables' migrations, tracked as `core/web` in schema
/// `core`.
#[must_use]
pub fn migrations() -> MigrationSource {
    MigrationSource::core("web", &MIGRATIONS)
}

#[cfg(test)]
mod tests {
    use stube_db::ModuleTxSource;
    use stube_db::households::Households;
    use stube_db::migrate::migrate;
    use stube_db::testing::TestDb;
    use stube_sdk::scope::{TxScope, TxSource as _};

    use super::*;

    #[tokio::test]
    async fn web_sessions_invisible_to_household_tx() {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db();
        migrate(
            db,
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                migrations(),
            ],
        )
        .await
        .unwrap();
        let household = Households::new(db.clone()).create("Home").await.unwrap().id;
        let account = uuid::Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', 'alice', 'Alice', now())",
        )
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.web_sessions (id, token_hash, account_id, household_id, \
               csrf_secret, created_at, last_seen_at, idle_expires_at, absolute_expires_at) \
             VALUES ($1, $2, $3, $4, $2, now(), now(), now(), now())",
        )
        .bind(uuid::Uuid::now_v7())
        .bind([7u8; 32].as_slice())
        .bind(account)
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Even its own household's transaction sees no session.
        let source = ModuleTxSource::new(db.clone(), "core").unwrap();
        let mut tx = source
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap();
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM core.web_sessions")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(rows, 0);
        let deleted = sqlx::query("DELETE FROM core.web_sessions")
            .execute(tx.conn())
            .await
            .map(|done| done.rows_affected());
        assert!(matches!(deleted, Ok(0) | Err(_)), "{deleted:?}");
        let insert = sqlx::query(
            "INSERT INTO core.web_sessions (id, token_hash, account_id, csrf_secret, \
               created_at, last_seen_at, idle_expires_at, absolute_expires_at) \
             VALUES (gen_random_uuid(), $1, $2, $1, now(), now(), now(), now())",
        )
        .bind([8u8; 32].as_slice())
        .bind(account)
        .execute(tx.conn())
        .await;
        assert!(
            insert.is_err(),
            "a household transaction wrote a web session"
        );
    }
}
