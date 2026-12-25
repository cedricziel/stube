//! Consent grants (mcp-host task 4.3) against the real tables: a renewal replaces the
//! active approval instead of colliding with it, and the documented event is written in
//! the grant's transaction.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_mcp::approvals::{Approvals as _, PgApprovals};
use stube_mcp::consent::{APPROVAL_CREATED, Consent, ConsentTool, ToolAccess};
use stube_sdk::events::{EventError, EventId, Events, NewEvent};
use stube_sdk::mcp::{ConsentExtension as _, ConsentRequest};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{AccountId, ClientId, HouseholdId, Role};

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

fn tool(name: &str) -> ConsentTool {
    ConsentTool {
        name: name.to_owned(),
        title: name.to_owned(),
        scopes: vec!["core:read".to_owned()],
        access: ToolAccess::See,
        outside: false,
    }
}

/// Grants `scopes` through `consent`, as identity would in the consent flow's transaction.
async fn grant(
    consent: &Consent,
    db: &Db,
    household: HouseholdId,
    account: AccountId,
    scopes: &[String],
) {
    let client = ClientId::new("agent");
    let req = ConsentRequest::new("/mcp", household, account, &client, scopes, Role::Member);
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "mcp.consent.test"))
        .await
        .unwrap();
    consent
        .on_granted(
            &mut tx,
            &req,
            &BTreeMap::from([("unattended_writes".to_owned(), true)]),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn granting_again_replaces_the_active_approval() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let alice = account(db, "alice").await;
    let scopes = vec!["core:read".to_owned()];
    let approvals = Arc::new(PgApprovals::new(db.clone()));

    // The first grant exposes two tools; the second, after the catalog changed, one.
    let first = Consent::new(
        vec![tool("core_whoami"), tool("core_jobs")],
        approvals.clone(),
    );
    grant(&first, db, home, alice, &scopes).await;
    let renewed = Consent::new(vec![tool("core_whoami")], approvals.clone());
    grant(&renewed, db, home, alice, &scopes).await;

    let stored = approvals
        .lookup(home, alice, &ClientId::new("agent"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.tool_snapshot, ["core_whoami"]);
    // These tools only read, so the page offers no choice and a posted one is not recorded.
    assert!(!stored.unattended_writes);

    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(home, "mcp.consent.test"))
        .await
        .unwrap();
    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.mcp_approvals WHERE revoked_at IS NULL")
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(active, 1, "a renewal left more than one active approval");
}

/// Events that record what they were given.
#[derive(Default)]
struct Recording(Mutex<Vec<NewEvent>>);

impl Events for Recording {
    fn publish<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        event: NewEvent,
    ) -> stube_sdk::BoxFuture<'a, Result<EventId, EventError>> {
        self.0.lock().unwrap().push(event);
        Box::pin(async { Ok(EventId::new()) })
    }

    fn lanes_passed<'a>(
        &'a self,
        _: &'a TxScope,
        _: EventId,
    ) -> stube_sdk::BoxFuture<'a, Result<bool, EventError>> {
        Box::pin(async { Ok(true) })
    }
}

#[tokio::test]
async fn granting_records_the_documented_event() {
    let test_db = migrated().await;
    let db = test_db.db();
    let home = Households::new(db.clone()).create("Home").await.unwrap().id;
    let alice = account(db, "alice").await;
    let scopes = vec!["core:read".to_owned()];
    let events = Arc::new(Recording::default());
    let consent = Consent::new(
        vec![tool("core_whoami")],
        Arc::new(PgApprovals::new(db.clone())),
    )
    .with_events(events.clone());

    grant(&consent, db, home, alice, &scopes).await;

    let written = events.0.lock().unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].type_, APPROVAL_CREATED);
    assert!(
        written[0]
            .subject
            .to_string()
            .starts_with("stube:core:mcp-approval:"),
        "subject was {}",
        written[0].subject
    );
    let data: HashMap<String, String> = serde_json::from_str(&written[0].data).unwrap();
    assert_eq!(data["account_id"], alice.to_string());
    assert_eq!(data["client_id"], "agent");
}
