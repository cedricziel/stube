//! Helpers shared by the database tests: a migrated database, households, their
//! transactions and spaces. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};

use stube_authz::engine::Engine;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{AccountId, HouseholdId, Principal};
use uuid::Uuid;

/// A database with the core's and Files' migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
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

/// A user principal with a fresh account and a membership with `role` in `household`.
pub async fn member(db: &Db, household: HouseholdId, role: &str) -> Principal {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Test', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account.uuid())
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(match role {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "guest" => Role::Guest,
            _ => Role::Member,
        })
}

/// The authorization engine over the core built-ins and the Files types.
#[must_use]
pub fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|d| (stube_sdk::CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}
