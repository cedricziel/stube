//! The tool-call audit log (mcp-host task 8.2): one row per resolved call, in its own
//! household transaction, holding a keyed hash of the arguments and never their values.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use serde_json::{Value, json};
use sqlx::Row as _;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_mcp::approvals::Approval;
use stube_mcp::audit::{Audit, PgAuditStore};
use stube_mcp::auth::Approved;
use stube_mcp::catalog::{Catalog, Enablement};
use stube_mcp::config::McpConfig;
use stube_mcp::endpoint;
use stube_mcp::pipeline::Dispatch;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::mcp::{ToolAnnotations, ToolCallCtx, ToolSpec};
use stube_sdk::principal::Scopes;
use stube_sdk::scope::TxSource as _;
use stube_sdk::{
    AccountId, BoxFuture, ClientId, CoreProblem, HouseholdId, Jti, Principal, PrincipalKind,
    Problem,
};
use tower::ServiceExt;
use uuid::Uuid;

const ORIGIN: &str = "http://127.0.0.1:8080";

/// A registry with `demo` on for every household.
struct DemoOn;

impl HouseholdModules for DemoOn {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        module: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async move { Ok(module == "demo") })
    }

    fn enabled_set(
        &self,
        _: HouseholdId,
    ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(std::collections::BTreeSet::from(["demo".to_owned()])) })
    }
}

/// A dispatcher that answers what it was told, after `effect` ran in the call's scope.
struct Answer {
    db: Db,
    reply: Result<Value, Problem>,
    /// Whether to write a row in the call's own transaction and roll it back.
    roll_back: bool,
    /// How many calls reached the module.
    dispatched: Arc<AtomicUsize>,
}

impl Dispatch for Answer {
    fn call<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        ctx: &'a dyn ToolCallCtx,
        _: Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        self.dispatched.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if self.roll_back {
                let mut tx = ModuleTxSource::core(self.db.clone())
                    .begin(ctx.scope())
                    .await?;
                sqlx::query(
                    "INSERT INTO core.mcp_confirmations (nonce, household_id, expires_at) \
                     VALUES ($1, $2, now())",
                )
                .bind(Uuid::now_v7())
                .bind(ctx.principal().household_id().unwrap().uuid())
                .execute(tx.conn())
                .await
                .unwrap();
                tx.rollback().await?;
            }
            self.reply.clone()
        })
    }
}

struct Harness {
    dispatched: Arc<AtomicUsize>,
    test_db: TestDb,
    household: HouseholdId,
    account: AccountId,
    app: axum::Router,
}

impl Harness {
    async fn new(reply: Result<Value, Problem>, roll_back: bool) -> Self {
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
        let household = Households::new(test_db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let sealer = PgSealer::new(KeyRing::generate(1).unwrap().0);
        let audit = Arc::new(Audit::new(
            Arc::new(PgAuditStore::new(test_db.db().clone())),
            &sealer,
        ));
        let dispatched = Arc::new(AtomicUsize::new(0));
        let tool = ToolSpec::builder("get", "Get", "Gets a thing")
            .input_schema(json!({"type": "object", "additionalProperties": true}))
            .output_schema(json!({"type": "object"}))
            .annotations(ToolAnnotations::new(true, false, true, false))
            .build()
            .unwrap();
        let app = endpoint::router(
            &McpConfig::default(),
            ORIGIN,
            Arc::new(Catalog::new([("demo_get".to_owned(), tool)])),
            Arc::new(Enablement::new(Arc::new(DemoOn))),
            Arc::new(Answer {
                db: test_db.db().clone(),
                reply,
                roll_back,
                dispatched: Arc::clone(&dispatched),
            }),
            audit,
        );
        Self {
            dispatched,
            test_db,
            household,
            account: AccountId::new(),
            app,
        }
    }

    /// Calls `demo_get` with `arguments`, given as JSON text so its key order is kept.
    async fn call(&self, arguments: &str) {
        let principal = Principal::mint(
            PrincipalKind::Agent,
            Jti::new("t"),
            Scopes::from_iter(["demo:read"]),
        )
        .with_household_id(self.household)
        .with_account_id(self.account)
        .with_client_id(ClientId::new("agent"));
        let (status, _) = self.call_as(arguments, principal).await;
        assert!(status.is_success(), "{status}");
    }

    /// Calls `demo_get` as `principal`, which the bearer layer would have verified.
    async fn call_as(&self, arguments: &str, principal: Principal) -> (StatusCode, Value) {
        let body = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"demo_get","arguments":{arguments},"_meta":{{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{{}}}}}}}}"#
        );
        let mut request = Request::post("/mcp")
            .header(header::HOST, "127.0.0.1:8080")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT, "application/json, text/event-stream")
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/call")
            .header("mcp-name", "demo_get")
            .body(Body::from(body))
            .unwrap();
        request.extensions_mut().insert(principal);
        request.extensions_mut().insert(Approved(Arc::new(Approval {
            tool_snapshot: vec!["demo_get".to_owned()],
            scopes: vec!["demo:read".to_owned()],
            unattended_writes: false,
            version: 1,
        })));
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    /// Runs `sql` in the household's transaction and returns its rows.
    async fn rows(&self, sql: &'static str) -> Vec<sqlx::postgres::PgRow> {
        let mut tx = ModuleTxSource::core(self.test_db.db().clone())
            .begin(&stube_sdk::TxScope::for_job(self.household, "mcp.test"))
            .await
            .unwrap();
        let rows = sqlx::query(sql).fetch_all(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        rows
    }
}

#[tokio::test]
async fn successful_call_is_recorded() {
    let harness = Harness::new(Ok(json!({"id": "x"})), false).await;

    harness.call(r#"{"name":"Box"}"#).await;

    let rows = harness
        .rows(
            "SELECT account_id, client_id, tool, outcome, problem_type, protocol_version, count, \
             octet_length(arguments_hmac) AS hash_len FROM core.mcp_audit",
        )
        .await;
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row.get::<Uuid, _>("account_id"), harness.account.uuid());
    assert_eq!(row.get::<String, _>("client_id"), "agent");
    assert_eq!(row.get::<String, _>("tool"), "demo_get");
    assert_eq!(row.get::<String, _>("outcome"), "ok");
    assert_eq!(row.get::<Option<String>, _>("problem_type"), None);
    assert_eq!(row.get::<String, _>("protocol_version"), "2026-07-28");
    assert_eq!(row.get::<i32, _>("count"), 1);
    assert_eq!(row.get::<Option<i32>, _>("hash_len"), Some(32));
}

#[tokio::test]
async fn denied_call_records_not_found_problem() {
    let harness = Harness::new(Err(Problem::core(CoreProblem::NotFound)), false).await;

    harness.call("{}").await;

    let rows = harness
        .rows("SELECT outcome, problem_type FROM core.mcp_audit")
        .await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get::<String, _>("outcome"), "tool_error");
    assert_eq!(
        rows[0].get::<Option<String>, _>("problem_type").as_deref(),
        Some("urn:stube:problem:not-found")
    );
}

#[tokio::test]
async fn key_order_does_not_change_hash() {
    let harness = Harness::new(Ok(json!({})), false).await;

    harness
        .call(r#"{"ids":["a","b"],"filter":{"x":1,"y":[2,3]}}"#)
        .await;
    harness
        .call(r#"{"filter":{"y":[2,3],"x":1},"ids":["a","b"],"idempotency_key":"k1"}"#)
        .await;
    harness.call(r#"{"ids":["b","a"]}"#).await;

    let hashes: Vec<Vec<u8>> = harness
        .rows("SELECT arguments_hmac FROM core.mcp_audit ORDER BY id")
        .await
        .iter()
        .map(|row| row.get("arguments_hmac"))
        .collect();
    assert_eq!(
        hashes[0], hashes[1],
        "key order or the retry key changed it"
    );
    assert_ne!(hashes[0], hashes[2], "different arguments hashed alike");
}

#[tokio::test]
async fn rolled_back_call_is_still_recorded() {
    let harness = Harness::new(Err(Problem::core(CoreProblem::Internal)), true).await;

    harness.call("{}").await;

    let audit = harness
        .rows("SELECT outcome, problem_type FROM core.mcp_audit")
        .await;
    assert_eq!(audit.len(), 1, "the rolled-back call left no audit row");
    assert_eq!(audit[0].get::<String, _>("outcome"), "internal_error");
    let confirmations = harness.rows("SELECT 1 FROM core.mcp_confirmations").await;
    assert!(confirmations.is_empty(), "the call's own write survived");
}

#[tokio::test]
async fn arguments_are_not_stored() {
    let harness = Harness::new(Ok(json!({"secret": "result-secret-9917"})), false).await;

    harness
        .call(r#"{"name":"argument-secret-4471","idempotency_key":"key-secret-2208"}"#)
        .await;

    let rows = harness
        .rows("SELECT to_jsonb(a)::text AS row FROM core.mcp_audit a")
        .await;
    assert_eq!(rows.len(), 1);
    let stored = rows[0].get::<String, _>("row");
    for secret in [
        "argument-secret-4471",
        "key-secret-2208",
        "result-secret-9917",
    ] {
        assert!(!stored.contains(secret), "{secret} reached the audit row");
    }
}

#[tokio::test]
async fn call_without_client_identity_does_not_dispatch() {
    let harness = Harness::new(Ok(json!({})), false).await;
    // The bearer layer rejects such a token; the guard must hold without it too.
    let anonymous = Principal::mint(
        PrincipalKind::Agent,
        Jti::new("t"),
        Scopes::from_iter(["demo:read"]),
    )
    .with_household_id(harness.household)
    .with_account_id(harness.account);

    let (status, body) = harness.call_as("{}", anonymous).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["error"]["code"], -32603, "{body}");
    assert_eq!(harness.dispatched.load(Ordering::SeqCst), 0, "the tool ran");
    assert!(
        harness
            .rows("SELECT 1 FROM core.mcp_audit")
            .await
            .is_empty(),
        "a call that never ran was audited"
    );
}
