//! Fixtures shared by the Photos tests: a migrated database, households and their
//! transactions.

#![expect(dead_code, reason = "each test module uses a subset of the fixtures")]

use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

/// A database with the core's, the identity's, the authorization's and Photos'
/// migrations applied.
pub(crate) async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module(crate::MODULE_ID, crate::migrations::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// A new household.
pub(crate) async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A job transaction of `household`.
pub(crate) async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), crate::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "photos.test"))
        .await
        .unwrap()
}
