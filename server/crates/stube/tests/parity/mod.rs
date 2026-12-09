//! The parity harness (mcp-host task 6.1): one throwaway server with the demo module,
//! drives the same operation over REST and over `/mcp`, and compares what a client sees.

#![expect(
    dead_code,
    reason = "each test binary that includes the harness uses a different part of it"
)]
#![expect(
    unreachable_pub,
    reason = "the harness is included as a private module by two test binaries"
)]
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use serde_json::{Value, json};
use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::db::sqlx;
use stube_sdk::mcp::ToolSpec;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::time;
use stube_sdk::{AccountId, GlobalId, HouseholdId, RouteSpec};
use stube_testkit::demo::Demo;
use tempfile::TempDir;
use uuid::Uuid;

use crate::inprocess::{self, base_env, serve, sources, wait_ready};
use crate::net;

/// The MCP client id the fixture's approval names.
pub const CLIENT: &str = "parity";

/// A running server with one household, one account and the demo module.
pub struct Fixture {
    db: TestDb,
    dir: TempDir,
    /// The server's address.
    pub addr: String,
    running: Option<inprocess::Running>,
    /// The account's household.
    pub home: HouseholdId,
    /// A second household the account can join, for resolve and listing tests.
    pub other: HouseholdId,
    /// The account.
    pub account: AccountId,
    key: stube_identity::tokens::keys::ActiveKey,
}

impl Fixture {
    /// A migrated database and a started server with MCP on.
    pub async fn new() -> Self {
        let db = TestDb::new().await.unwrap();
        let dir = TempDir::new().unwrap();
        let addr = format!("127.0.0.1:{}", net::closed_port());
        let mut env = base_env(&db, &addr);
        env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
        env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
        let loaded = server::load(&sources(&env, &dir), vec![Box::new(Demo::new())]).unwrap();
        let running = serve(loaded, Router::new());
        wait_ready(&addr).await;

        let home = Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let other = Households::new(db.db().clone())
            .create("Other")
            .await
            .unwrap()
            .id;
        let account = AccountId::new();
        let mut tx = db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
             VALUES ($1, 'person', 'parity', 'Parity', now())",
        )
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(home)
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let key = signing_key(&db, &dir).await;
        let fixture = Self {
            db,
            dir,
            addr,
            running: Some(running),
            home,
            other,
            account,
            key,
        };
        fixture.approve().await;
        fixture
    }

    /// Stops the server.
    pub async fn stop(mut self) {
        if let Some(running) = self.running.take() {
            running.shutdown().await.unwrap();
        }
    }

    /// The database.
    #[must_use]
    pub fn db(&self) -> &Db {
        self.db.db()
    }

    /// The directory holding the server's data.
    #[must_use]
    pub fn dir(&self) -> &TempDir {
        &self.dir
    }

    /// Records the approval every MCP call in these tests runs under.
    async fn approve(&self) {
        let source = ModuleTxSource::core(self.db.db().clone());
        let mut tx = source
            .begin(&TxScope::for_job(self.home, "parity"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO core.mcp_approvals \
               (id, household_id, account_id, client_id, scopes, tool_snapshot) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Uuid::now_v7())
        .bind(self.home)
        .bind(self.account)
        .bind(CLIENT)
        .bind(vec![
            "core:read".to_owned(),
            "core:write".to_owned(),
            "demo:read".to_owned(),
            "demo:write".to_owned(),
        ])
        .bind(tool_names())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Adds the account to the other household.
    pub async fn join_other(&self) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'member', now())",
        )
        .bind(self.other)
        .bind(self.account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Removes the account from the other household.
    pub async fn leave_other(&self) {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(self.other)
            .bind(self.account)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A token for the fixture account.
    pub fn token(
        &self,
        kind: &str,
        scopes: &str,
        audience: &str,
        household: HouseholdId,
    ) -> String {
        token(
            &self.key,
            &self.addr,
            self.account,
            household,
            scopes,
            kind,
            audience,
        )
    }

    /// A REST call with `token`.
    pub fn rest(&self, token: &str, method: &str, path: &str, body: Option<Value>) -> Reply {
        let body = body.map(|body| body.to_string());
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ];
        if let Some(length) = body.as_ref().map(String::len) {
            headers.push(("Content-Length".to_owned(), length.to_string()));
        }
        request(&self.addr, method, path, &headers, body.as_deref())
    }

    /// A `tools/call` over `/mcp` with `token`.
    pub fn mcp_call(&self, token: &str, tool: &str, arguments: &Value) -> Reply {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": arguments,
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        })
        .to_string();
        let headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Accept".to_owned(),
                "application/json, text/event-stream".to_owned(),
            ),
            ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
            ("Mcp-Method".to_owned(), "tools/call".to_owned()),
            ("Mcp-Name".to_owned(), tool.to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        request(&self.addr, "POST", "/mcp", &headers, Some(&body))
    }

    /// Lists the tools visible to this MCP client with `token`.
    pub fn mcp_list(&self, token: &str) -> Reply {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/list",
            "params": {
                "_meta": {
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    "io.modelcontextprotocol/clientCapabilities": {},
                },
            },
        })
        .to_string();
        let headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Type".to_owned(), "application/json".to_owned()),
            (
                "Accept".to_owned(),
                "application/json, text/event-stream".to_owned(),
            ),
            ("MCP-Protocol-Version".to_owned(), "2026-07-28".to_owned()),
            ("Mcp-Method".to_owned(), "tools/list".to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        request(&self.addr, "POST", "/mcp", &headers, Some(&body))
    }
}

/// One HTTP/1.1 response.
pub struct Reply {
    /// The status.
    pub status: u16,
    /// The body, parsed as JSON (`Null` when empty).
    pub body: Value,
    /// The body as text.
    pub text: String,
}

impl Reply {
    /// The problem type of an error, when the body is an RFC 9457 document.
    #[must_use]
    pub fn problem(&self) -> &str {
        self.body["type"].as_str().unwrap_or_default()
    }

    /// The tool result's `structuredContent`.
    #[must_use]
    pub fn structured(&self) -> &Value {
        &self.body["result"]["structuredContent"]
    }

    /// The tool result's `_meta["dev.stube/problem"]`.
    #[must_use]
    pub fn tool_problem(&self) -> &Value {
        &self.body["result"]["_meta"]["dev.stube/problem"]
    }
}

/// The server's active signing key.
async fn signing_key(db: &TestDb, dir: &TempDir) -> stube_identity::tokens::keys::ActiveKey {
    use stube_identity::tokens::keys;

    let ring = stube_db::master_key::open_key_ring(db.db(), &dir.path().join("data/master.key"))
        .await
        .unwrap();
    keys::SigningKeys::new(
        db.db().clone(),
        Arc::new(stube_db::sealer::PgSealer::new(ring)),
        Arc::new(stube_identity::clock::SystemClock),
    )
    .active(keys::KeyAlg::EdDSA)
    .await
    .unwrap()
}

/// An access token for `account`.
fn token(
    key: &stube_identity::tokens::keys::ActiveKey,
    addr: &str,
    account: AccountId,
    household: HouseholdId,
    scopes: &str,
    kind: &str,
    audience: &str,
) -> String {
    use stube_identity::tokens::jwt;

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = serde_json::json!({
        "iss": format!("http://{addr}"), "sub": account.to_string(),
        "aud": format!("http://{addr}{audience}"), "exp": now + 600, "iat": now,
        "jti": Uuid::now_v7(), "client_id": CLIENT, "scope": scopes,
        "kind": kind, "sid": Uuid::now_v7(), "auth_time": now,
        "hh": household.to_string(),
    });
    jwt::sign(key, jwt::ACCESS_TYP, &claims).unwrap()
}

/// One HTTP/1.1 request over TCP; `headers` include `Authorization`.
fn request(
    addr: &str,
    method: &str,
    path: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> Reply {
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        head.push_str(name);
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    if let Some(body) = body {
        stream.write_all(body.as_bytes()).unwrap();
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    split_response(&raw)
}

/// Splits a raw HTTP response into status, headers and body.
fn split_response(raw: &[u8]) -> Reply {
    let end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .unwrap();
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .unwrap();
    let body = raw[end + 4..].to_vec();
    let text = String::from_utf8_lossy(&body).into_owned();
    let body = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or(Value::Null)
    };
    Reply { status, body, text }
}

/// The contributions of the compiled-in modules, for the coverage tests.
pub fn contributions() -> stube_sdk::contributions::AllContributions {
    server::contributions_for(vec![Box::new(Demo::new())]).unwrap()
}

/// Every contributed tool's full name.
pub fn tool_names() -> Vec<String> {
    contributions()
        .get::<ToolSpec>()
        .map(|(module, tool)| format!("{module}_{}", tool.action))
        .collect()
}

/// Every contributed tool with its owner.
pub fn tools() -> Vec<(&'static str, ToolSpec)> {
    contributions()
        .get::<ToolSpec>()
        .map(|(module, tool)| (module, tool.clone()))
        .collect()
}

/// The extra scopes of the route a tool mirrors, if there is one.
pub fn route_extra_scopes(owner: &str, tool: &ToolSpec) -> Option<Vec<String>> {
    let counterpart = tool.rest_counterpart.as_ref()?;
    contributions()
        .get::<RouteSpec>()
        .find(|(module, route)| {
            *module == owner
                && route.path == counterpart.path
                && route.method.as_str() == counterpart.method
        })
        .map(|(_, route)| route.meta.extra_scopes.clone())
}

/// Drops the fields that differ between two calls for the same object.
pub fn project(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("updated_at");
            for value in map.values_mut() {
                project(value);
            }
        }
        Value::Array(items) => {
            for item in items {
                project(item);
            }
        }
        _ => {}
    }
}

/// A demo item created over REST.
pub fn create_item(fixture: &Fixture, token: &str, name: &str) -> Value {
    let created = fixture.rest(
        token,
        "POST",
        "/api/demo/v1/items",
        Some(json!({"name": name})),
    );
    assert_eq!(created.status, 201, "{}", created.text);
    created.body
}

/// The ID of a demo item as a global id.
pub fn item_id(item: &Value) -> GlobalId {
    item["id"].as_str().unwrap().parse().unwrap()
}
