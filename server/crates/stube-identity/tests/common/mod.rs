//! Shared fixtures for the identity integration tests. Each test binary
//! declares it `pub mod common;`, so helpers one binary leaves unused are
//! not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::{AccountId, HouseholdId};

/// A test database with the `core/db` and `core/identity` migrations.
#[derive(Debug)]
pub struct Fixture {
    /// The database.
    pub test_db: TestDb,
}

impl Fixture {
    /// A fresh, migrated database.
    pub async fn new() -> Self {
        let test_db = TestDb::new().await.unwrap();
        migrate(
            test_db.db(),
            &[stube_db::core_migrations(), stube_identity::migrations()],
        )
        .await
        .unwrap();
        Self { test_db }
    }

    /// The pool, as the test role.
    #[must_use]
    pub fn db(&self) -> &stube_db::Db {
        self.test_db.db()
    }

    /// Household transactions on the core tables.
    #[must_use]
    pub fn tx_source(&self) -> ModuleTxSource {
        ModuleTxSource::new(self.db().clone(), "core").unwrap()
    }

    /// Creates a household.
    pub async fn household(&self, name: &str) -> HouseholdId {
        Households::new(self.db().clone())
            .create(name)
            .await
            .unwrap()
            .id
    }

    /// Inserts a person account directly, in instance scope.
    pub async fn account(&self, username: &str) -> AccountId {
        let id = AccountId::new();
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', $2, $2, now())",
        )
        .bind(id)
        .bind(username)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// Inserts a membership directly, in instance scope.
    pub async fn member(&self, household: HouseholdId, account: AccountId, role: &str) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now())",
        )
        .bind(household)
        .bind(account)
        .bind(role)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Inserts a pending invitation directly, in instance scope.
    pub async fn invitation(&self, household: HouseholdId) {
        let mut tx = self.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.invitations \
               (id, household_id, token_hash, role, max_uses, expires_at, created_by) \
             VALUES (gen_random_uuid(), $1, gen_random_uuid()::text::bytea, 'member', 1, \
                     now() + interval '7 days', gen_random_uuid())",
        )
        .bind(household)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
}
