//! The Postgres audit store (mcp-host task 8.2): a row lands in the household's own
//! transaction and holds the hash, never the arguments.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_mcp::audit::{AuditStore as _, Entry, Outcome, PgAuditStore};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, ClientId, HouseholdId};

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
    test_db
}

/// The `(tool, outcome, problem_type, count, hash length)` rows `household` can see.
async fn visible(
    db: &Db,
    household: HouseholdId,
) -> Vec<(String, String, Option<String>, i32, Option<i32>)> {
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "mcp.test"))
        .await
        .unwrap();
    let rows = sqlx::query_as(
        "SELECT tool, outcome, problem_type, count, octet_length(arguments_hmac) \
         FROM core.mcp_audit ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

fn entry(household: HouseholdId, outcome: Outcome) -> Entry {
    Entry {
        household,
        account: AccountId::new(),
        client: ClientId::new("agent"),
        tool: "core_whoami".to_owned(),
        arguments_hmac: Some([7; 32]),
        outcome,
        problem_type: Some("urn:stube:problem:not-found".to_owned()),
        protocol_version: "2026-07-28".to_owned(),
        duration_ms: 12,
        count: 1,
    }
}

#[tokio::test]
async fn pg_store_writes_one_row_in_the_households_scope() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let other = Households::new(db.clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let store = PgAuditStore::new(db.clone());

    store.write(entry(home, Outcome::ToolError)).await.unwrap();

    assert_eq!(
        visible(db, home).await,
        [(
            "core_whoami".to_owned(),
            "tool_error".to_owned(),
            Some("urn:stube:problem:not-found".to_owned()),
            1,
            Some(32)
        )]
    );
    assert!(
        visible(db, other).await.is_empty(),
        "another household saw the row"
    );
}
