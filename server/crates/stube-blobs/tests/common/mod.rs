//! Fixtures shared by the integration tests: a migrated test database, households and
//! household transactions. Each test binary declares it `pub mod common;`, so helpers
//! one binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

/// A test database with the core and blob migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[stube_db::core_migrations(), stube_blobs::migrations()],
    )
    .await
    .unwrap();
    test_db
}

/// A new household named `name`.
pub async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A transaction bound to `household`, as a job of the files module would open one.
pub async fn tx(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), "files")
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}
