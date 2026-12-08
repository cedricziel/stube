//! Helpers shared by the Music tests: a migrated database, households, their members,
//! transactions and the authorization engine started as the server starts it.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

use stube_authz::engine::Engine;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::authz::AuthzTypeDef;
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::{AccountId, HouseholdId, Principal};

/// A database with the core's, Files' and Music's migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_blobs::migrations(),
            // Before any module source: it installs `btree_gin`, which Music's indexes use.
            stube_search::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, stube_files::MIGRATIONS),
            MigrationSource::module(stube_music::MODULE_ID, stube_music::migrations::MIGRATIONS),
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

/// A job transaction of `household` in Music's module.
pub async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_music::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "music.test"))
        .await
        .unwrap()
}

/// A transaction of `household` for `scope`.
pub async fn begin_as(db: &Db, scope: &TxScope) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_music::MODULE_ID)
        .unwrap()
        .begin(scope)
        .await
        .unwrap()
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
    let scopes: Scopes = ["core:read", "core:write", "files:read", "music:read"]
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

/// Every type the server compiles at startup for these tests: the core's built-ins,
/// Files' and Music's.
#[must_use]
pub fn types() -> Vec<(&'static str, &'static AuthzTypeDef)> {
    let core = Box::leak(Box::new(stube_authz::builtins::builtins()));
    let files = Box::leak(Box::new(stube_files::authz::types()));
    let music = Box::leak(Box::new(stube_music::authz::types()));
    core.iter()
        .map(|def| (stube_sdk::CORE_ID, def))
        .chain(files.iter().map(|def| ("files", def)))
        .chain(music.iter().map(|def| (stube_music::MODULE_ID, def)))
        .collect()
}

/// The sealer the engine and the cursors use, once per test binary.
pub fn sealer() -> Arc<dyn stube_sdk::sealer::Sealer> {
    static SEALER: std::sync::OnceLock<Arc<dyn stube_sdk::sealer::Sealer>> =
        std::sync::OnceLock::new();
    Arc::clone(SEALER.get_or_init(|| {
        let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
        Arc::new(stube_db::sealer::PgSealer::new(ring))
    }))
}

/// The authorization engine over the core built-ins and the Files and Music types, with
/// the cursor service the resolver's `list_objects` fast path needs.
#[must_use]
pub fn engine() -> Engine {
    let schema = stube_authz::schema::compile(types()).unwrap();
    Engine::new(Arc::new(schema))
        .with_cursors(Arc::new(stube_gateway::SealedCursors::new(sealer())))
}
