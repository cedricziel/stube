//! Fixtures shared by the Photos tests: a migrated database, households, their
//! transactions and the authorization engine over the core built-ins, `files/file` and
//! Photos' own types.

use std::sync::Arc;

use stube_authz::engine::Engine;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{AccountId, CORE_ID, HouseholdId, Principal};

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

/// An event delivery transaction for `event` in `household`.
pub(crate) async fn begin_event(
    db: &Db,
    household: HouseholdId,
    event: &str,
) -> (HouseholdTx, TxScope) {
    let scope = TxScope::for_event(household, event);
    let tx = ModuleTxSource::new(db.clone(), crate::MODULE_ID)
        .unwrap()
        .begin(&scope)
        .await
        .unwrap();
    (tx, scope)
}

/// The authorization engine over the core built-ins, the fake `files/file` type and
/// Photos' types.
pub(crate) fn engine() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_testkit::fake_files::authz_type();
    let photos = crate::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|def| (CORE_ID, def))
            .chain(std::iter::once(("files", &files)))
            .chain(photos.iter().map(|def| ("photos", def))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

/// A user principal with a fresh account and a membership with `role` in `household`.
pub(crate) async fn member(db: &Db, household: HouseholdId, role: &str) -> Principal {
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
    let scopes: Scopes = ["core:read", "core:write", "photos:read", "photos:write"]
        .into_iter()
        .collect();
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(match role {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "guest" => Role::Guest,
            _ => Role::Member,
        })
}
