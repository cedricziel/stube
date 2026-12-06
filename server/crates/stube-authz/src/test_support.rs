//! A migrated test database with households, accounts and memberships.

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::HouseholdId;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

/// A database with the `core/db`, `core/identity` and `core/authz` migrations.
pub(crate) struct Fixture {
    pub(crate) test_db: TestDb,
}

impl Fixture {
    pub(crate) async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                crate::migrations(),
            ],
        )
        .await
        .unwrap();
        Self { test_db }
    }

    pub(crate) fn db(&self) -> &stube_db::Db {
        self.test_db.db()
    }

    pub(crate) async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// A household transaction on the core tables.
    pub(crate) async fn tx(&self, household: HouseholdId) -> HouseholdTx {
        ModuleTxSource::new(self.db().clone(), "core")
            .unwrap()
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap()
    }
}
