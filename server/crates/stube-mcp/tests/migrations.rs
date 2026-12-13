//! The MCP tables' schema and row-level security (mcp-host task 4.1): the startup policy
//! check accepts them, and a household transaction sees only its own approvals.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource, invariants};
use stube_mcp::approvals::{Approvals as _, PgApprovals};
use stube_sdk::scope::{TxScope, TxSource};
use stube_sdk::{AccountId, ClientId, HouseholdId};
use uuid::Uuid;

async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_mcp::migrations(),
        ],
    )
    .await
    .unwrap();
    invariants::check_schema(test_db.db()).await.unwrap();
    test_db
}

/// A transaction in `household`, as identity would open one for a consent.
async fn tx(db: &Db, household: HouseholdId) -> stube_sdk::scope::HouseholdTx {
    ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "mcp.test"))
        .await
        .unwrap()
}

/// An account, as identity would make one.
async fn account(db: &Db, name: &str) -> AccountId {
    let id = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, $2, now())",
    )
    .bind(id)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

/// Inserts an approval for `household` and commits.
async fn approve(db: &Db, household: HouseholdId, account: AccountId) {
    let mut tx = tx(db, household).await;
    sqlx::query(
        "INSERT INTO core.mcp_approvals \
         (id, household_id, account_id, client_id, scopes, tool_snapshot) \
         VALUES ($1, $2, $3, 'agent', ARRAY['core:read'], ARRAY['core_whoami'])",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn approvals_rls_hides_other_households() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let other = Households::new(db.clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let alice = account(db, "alice").await;
    let bob = account(db, "bob").await;
    approve(db, home, alice).await;
    approve(db, other, bob).await;

    let mut own = tx(db, home).await;
    let visible: i64 = sqlx::query_scalar("SELECT count(*) FROM core.mcp_approvals")
        .fetch_one(own.conn())
        .await
        .unwrap();
    own.commit().await.unwrap();
    assert_eq!(visible, 1, "a household saw another's approval");

    // The other household keeps its own.
    let mut theirs = tx(db, other).await;
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM core.mcp_approvals")
        .fetch_one(theirs.conn())
        .await
        .unwrap();
    theirs.commit().await.unwrap();
    assert_eq!(kept, 1);
}

#[tokio::test]
async fn pg_approvals_reads_the_active_approval() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let alice = account(db, "alice").await;
    approve(db, home, alice).await;
    let approvals = PgApprovals::new(db.clone());

    let found = approvals
        .lookup(home, alice, &ClientId::new("agent"))
        .await
        .unwrap()
        .unwrap();

    assert_eq!(found.tool_snapshot, ["core_whoami"]);
    assert_eq!(found.scopes, ["core:read"]);
    assert!(!found.unattended_writes);
    // The version is the approval's time, so a real row has a non-zero one.
    assert!(found.version > 0);
    assert!(
        approvals
            .lookup(home, alice, &ClientId::new("other"))
            .await
            .unwrap()
            .is_none(),
        "another client saw the approval"
    );
}

#[tokio::test]
async fn pg_approvals_ignores_a_revoked_row() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let alice = account(db, "alice").await;
    approve(db, home, alice).await;
    let mut revoke = tx(db, home).await;
    sqlx::query("UPDATE core.mcp_approvals SET revoked_at = now() WHERE account_id = $1")
        .bind(alice)
        .execute(revoke.conn())
        .await
        .unwrap();
    revoke.commit().await.unwrap();

    let found = PgApprovals::new(db.clone())
        .lookup(home, alice, &ClientId::new("agent"))
        .await
        .unwrap();

    assert!(found.is_none(), "a revoked approval still answered");
}

/// Inserts an audit row for `household` through `conn`.
async fn insert_audit(
    conn: &mut sqlx::PgConnection,
    household: HouseholdId,
    account: AccountId,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO core.mcp_audit \
         (id, household_id, account_id, client_id, tool, outcome, protocol_version, duration_ms) \
         VALUES ($1, $2, $3, 'agent', 'core_whoami', 'ok', '2026-07-28', 3)",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(account)
    .execute(conn)
    .await
}

/// Inserts one audit row for `household` and commits.
async fn audit(db: &Db, household: HouseholdId, account: AccountId) {
    let mut tx = tx(db, household).await;
    insert_audit(tx.conn(), household, account).await.unwrap();
    tx.commit().await.unwrap();
}

/// Audit rows visible to a transaction in `household`.
async fn visible_audit(db: &Db, household: HouseholdId) -> i64 {
    let mut tx = tx(db, household).await;
    let rows = sqlx::query_scalar("SELECT count(*) FROM core.mcp_audit")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn audit_rls_hides_other_households() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let other = Households::new(db.clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let alice = account(db, "alice").await;
    let bob = account(db, "bob").await;
    audit(db, home, alice).await;
    audit(db, other, bob).await;

    assert_eq!(
        visible_audit(db, home).await,
        1,
        "a household saw another's audit"
    );
    assert_eq!(visible_audit(db, other).await, 1);

    // A household transaction cannot write a row for another household.
    let mut foreign = tx(db, home).await;
    let smuggled = insert_audit(foreign.conn(), other, bob).await;
    assert!(smuggled.is_err(), "a household wrote into another's audit");
}

#[tokio::test]
async fn instance_scope_deletes_audit_across_households() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let other = Households::new(db.clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let alice = account(db, "alice").await;
    let bob = account(db, "bob").await;
    audit(db, home, alice).await;
    audit(db, other, bob).await;

    // Retention and the household purge run in instance scope over every household.
    let mut instance = db.instance_tx().await.unwrap();
    let removed = sqlx::query("DELETE FROM core.mcp_audit")
        .execute(instance.conn())
        .await
        .unwrap()
        .rows_affected();
    instance.commit().await.unwrap();

    assert_eq!(removed, 2, "instance scope missed another household's rows");
    assert_eq!(visible_audit(db, home).await, 0);
    assert_eq!(visible_audit(db, other).await, 0);
}
