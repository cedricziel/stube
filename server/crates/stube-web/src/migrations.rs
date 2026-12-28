//! The migrations of `core/web`, applied after `core/identity`, whose
//! `core.accounts` they reference.

use stube_db::migrate::MigrationSource;
use stube_sdk::Migration;

const MIGRATIONS: [Migration; 4] = [
    Migration {
        version: 1,
        name: "web_sessions",
        sql: include_str!("../migrations/0001_web_sessions.sql"),
    },
    Migration {
        version: 2,
        name: "web_desktops",
        sql: include_str!("../migrations/0002_web_desktops.sql"),
    },
    Migration {
        version: 3,
        name: "web_handoffs",
        sql: include_str!("../migrations/0003_web_handoffs.sql"),
    },
    Migration {
        version: 4,
        name: "web_handoff_token_time",
        sql: include_str!("../migrations/0004_web_handoff_token_time.sql"),
    },
];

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
    use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};

    use super::*;

    async fn household_tx(db: &stube_db::Db, household: stube_sdk::HouseholdId) -> HouseholdTx {
        ModuleTxSource::new(db.clone(), "core")
            .unwrap()
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn web_desktops_is_tenant_isolated() {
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
        let households = Households::new(db.clone());
        let a = households.create("A").await.unwrap().id;
        let b = households.create("B").await.unwrap().id;
        let account = uuid::Uuid::now_v7();
        let insert = "INSERT INTO core.web_desktops (household_id, account_id, state) \
                      VALUES ($1, $2, '{\"v\":1}')";

        let mut tx = household_tx(db, a).await;
        sqlx::query(insert)
            .bind(a)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        // A household transaction cannot write another household's row.
        let foreign = sqlx::query(insert)
            .bind(b)
            .bind(account)
            .execute(tx.conn())
            .await;
        assert!(foreign.is_err(), "wrote a row of another household");
        tx.rollback().await.unwrap();

        let mut tx = household_tx(db, a).await;
        sqlx::query(insert)
            .bind(a)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut tx = household_tx(db, b).await;
        let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM core.web_desktops")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(seen, 0, "household B sees A's desktop");
        let deleted = sqlx::query("DELETE FROM core.web_desktops")
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(deleted, 0);
        tx.commit().await.unwrap();

        // The household purge runs in an instance transaction.
        let mut tx = db.instance_tx().await.unwrap();
        let purged = sqlx::query("DELETE FROM core.web_desktops WHERE household_id = $1")
            .bind(a)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(purged, 1);
        tx.commit().await.unwrap();
    }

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
