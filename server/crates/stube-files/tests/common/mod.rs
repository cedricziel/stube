//! Helpers shared by the database tests: a migrated database, households, their
//! transactions and spaces. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use uuid::Uuid;

/// A database with the core's and Files' migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            MigrationSource::module("files", stube_files::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// A new household.
pub async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A job transaction of `household`.
pub async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), "files")
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}

/// A space with its root folder; returns `(space, root)`.
pub async fn space(tx: &mut HouseholdTx) -> (Uuid, Uuid) {
    let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id) \
         VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
    )
    .bind(space)
    .bind(Uuid::now_v7())
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
         VALUES (core.current_household(), $1, 'folder', $2, 'root', 'root', 'managed')",
    )
    .bind(root)
    .bind(space)
    .execute(tx.conn())
    .await
    .unwrap();
    (space, root)
}

/// A managed folder `name` below `parent`.
pub async fn folder(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin) VALUES (core.current_household(), $1, 'folder', $2, $3, $4, $5, 'managed')",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .execute(tx.conn())
    .await
    .unwrap();
    id
}
