//! Schema `m_music` (music tasks 3.2): the core startup policy check accepts it and a
//! household sees only its own rows.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, invariants};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{TxScope, TxSource};
use uuid::Uuid;

/// A database migrated as the server does it: the core sources first, then Music's schema.
/// `core/search` is part of the core and installs `btree_gin`, which `tracks_genres` uses.
async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_search::migrations(),
            MigrationSource::module(stube_music::MODULE_ID, stube_music::migrations::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// A job transaction of `household`, as Music's own jobs will open one.
async fn begin(db: &Db, household: HouseholdId) -> stube_sdk::scope::HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_music::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "music.test"))
        .await
        .unwrap()
}

#[tokio::test]
async fn passes_schema_only_lexer() {
    // `migrate` refuses a migration that is not schema-only before it connects.
    let test_db = migrated().await;
    let applied: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.schema_migrations WHERE source = 'm_music'")
            .fetch_one(test_db.db().pool())
            .await
            .unwrap();

    assert_eq!(
        usize::try_from(applied).unwrap(),
        stube_music::migrations::MIGRATIONS.len()
    );
}

#[tokio::test]
async fn startup_invariants_accept_the_schema() {
    let test_db = migrated().await;

    invariants::check_schema(test_db.db()).await.unwrap();
}

#[tokio::test]
async fn a_household_sees_only_its_own_artists() {
    let test_db = migrated().await;
    let db = test_db.db();
    let mine = Households::new(db.clone()).create("Mine").await.unwrap().id;
    let other = Households::new(db.clone())
        .create("Other")
        .await
        .unwrap()
        .id;

    let mut tx = begin(db, mine).await;
    sqlx::query(
        "INSERT INTO m_music.artists (household_id, id, name, sort_name, name_key) \
         VALUES (core.current_household(), $1, 'Low', 'low', 'low')",
    )
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    for (household, expected) in [(mine, 1_i64), (other, 0_i64)] {
        let mut tx = begin(db, household).await;
        let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM m_music.artists")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(seen, expected, "{household:?}");
    }
}
