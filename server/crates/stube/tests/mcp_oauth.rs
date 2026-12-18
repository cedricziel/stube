//! A person connects an MCP client through the real server: dynamic registration, the
//! consent page with the agent's tools, the token exchange and an authenticated `/mcp`
//! session, with no approval row inserted by hand (identity task 26.1).
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use inprocess::{base_env, serve, sources, wait_ready};
use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_identity::authn::session::{Amr, NewSession, Sessions};
use stube_identity::clock::{Clock as _, SystemClock};
use stube_sdk::AccountId;
use stube_sdk::db::sqlx;
use tempfile::TempDir;

/// The PKCE verifier and its S256 challenge.
const VERIFIER: &str = "dBjftJeZ4CVP-mJ92ZrkzKC8TRQZbm6jM0jrlZdaGT8";
const CHALLENGE: &str = "DzmZcb-I32eGqv06eqerygHF82lRjY3K_gBxYjLiEBs";
const REDIRECT: &str = "http://127.0.0.1:9/callback";

/// One HTTP response, read.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The query parameter `name` of the `Location` header.
    fn location_param(&self, name: &str) -> Option<String> {
        let location = self.header("location")?;
        let url = url::Url::parse(location)
            .or_else(|_| url::Url::parse("http://x").unwrap().join(location))
            .ok()?;
        url.query_pairs()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.into_owned())
    }

    /// The value of the hidden form field `name`.
    fn field(&self, name: &str) -> String {
        let marker = format!("name=\"{name}\" value=\"");
        let start = self.body.find(&marker).unwrap() + marker.len();
        let end = self.body[start..].find('"').unwrap();
        self.body[start..start + end].to_owned()
    }

    /// The JSON-RPC message a response carries, plain or as one server-sent event.
    fn rpc(&self) -> serde_json::Value {
        let json = self
            .body
            .lines()
            .filter_map(|line| line.strip_prefix("data:"))
            .map(str::trim)
            .find(|data| !data.is_empty())
            .unwrap_or(self.body.as_str());
        serde_json::from_str(json).unwrap()
    }
}

/// Decodes a chunked body.
fn dechunk(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        out.push_str(&tail[..size]);
        rest = &tail[size + 2..];
    }
    out
}

/// One request over a fresh connection.
fn call(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Reply {
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let mut request = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (name, value) in headers {
        write!(request, "{name}: {value}\r\n").unwrap();
    }
    write!(request, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .unwrap();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let chunked = headers.iter().any(|(name, value)| {
        name.eq_ignore_ascii_case("transfer-encoding") && value.contains("chunked")
    });
    Reply {
        status,
        headers,
        body: if chunked {
            dechunk(body)
        } else {
            body.to_owned()
        },
    }
}

fn form(pairs: &[(&str, &str)]) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// Starts a server with `[mcp]` enabled and returns its address and handle.
async fn start(db: &TestDb, dir: &TempDir) -> (String, inprocess::Running) {
    let addr = format!("127.0.0.1:{}", net::closed_port());
    let mut env = base_env(db, &addr);
    env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
    env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
    let loaded = server::load(&sources(&env, dir), Vec::new()).unwrap();
    let running = serve(loaded, Router::new());
    wait_ready(&addr).await;
    (addr, running)
}

/// A member `alice` of a household `Home`, signed in; returns the session cookie value.
async fn signed_in_member(db: &TestDb) -> String {
    let household = Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let account = AccountId::new();
    let mut tx = db.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', 'alice', 'alice', now())",
    )
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let clock = Arc::new(SystemClock);
    let (token, _) = Sessions::new(db.db().clone(), clock.clone())
        .create(NewSession {
            account,
            restricted: false,
            amr: vec![Amr::Hwk],
            auth_time: clock.now(),
            ip: None,
            user_agent: None,
        })
        .await
        .unwrap();
    token.expose().to_owned()
}

/// Registers a public client with the loopback redirect and returns its ID.
fn register(addr: &str) -> String {
    let body = serde_json::json!({
        "client_name": "Agent",
        "redirect_uris": [REDIRECT],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    })
    .to_string();
    let reply = call(
        addr,
        "POST",
        "/oauth/register",
        &[("Content-Type", "application/json")],
        &body,
    );
    assert_eq!(reply.status, 201, "{}", reply.body);
    let client: serde_json::Value = serde_json::from_str(&reply.body).unwrap();
    client["client_id"].as_str().unwrap().to_owned()
}

fn rpc_post(addr: &str, token: &str, session: Option<&str>, body: &serde_json::Value) -> Reply {
    let body = body.to_string();
    let authorization = format!("Bearer {token}");
    let mut headers = vec![
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
        ("Authorization", authorization.as_str()),
        ("MCP-Protocol-Version", "2025-11-25"),
    ];
    if let Some(session) = session {
        headers.push(("Mcp-Session-Id", session));
    }
    call(addr, "POST", "/mcp", &headers, &body)
}

/// The authorization page of `client` for `scope` at `resource` (`api` or `mcp`).
fn authorize_page(addr: &str, cookie: &str, client: &str, scope: &str, resource: &str) -> Reply {
    let query = form(&[
        ("response_type", "code"),
        ("client_id", client),
        ("redirect_uri", REDIRECT),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
        ("scope", scope),
        ("resource", &format!("http://{addr}/{resource}")),
        ("state", "s1"),
    ]);
    call(
        addr,
        "GET",
        &format!("/oauth/authorize?{query}"),
        &[("Cookie", cookie)],
        "",
    )
}

/// Answers `page` with `decision`.
fn answer(addr: &str, cookie: &str, page: &Reply, decision: &str) -> Reply {
    call(
        addr,
        "POST",
        "/oauth/authorize",
        &[
            ("Cookie", cookie),
            ("Origin", &format!("http://{addr}")),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form(&[
            ("csrf", &page.field("csrf")),
            ("request", &page.field("request")),
            ("decision", decision),
        ]),
    )
}

/// The number of active MCP approvals.
async fn approvals(db: &TestDb) -> i64 {
    let pool = sqlx::PgPool::connect(db.admin_url()).await.unwrap();
    sqlx::query_scalar("SELECT count(*) FROM core.mcp_approvals WHERE revoked_at IS NULL")
        .fetch_one(&pool)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn declining_the_mcp_consent_records_no_approval_and_no_code() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);
    let page = authorize_page(&addr, &cookie, &client, "core:read", "mcp");
    assert!(page.body.contains("core_whoami"), "{}", page.body);

    let declined = answer(&addr, &cookie, &page, "deny");

    assert_eq!(
        declined.location_param("error").as_deref(),
        Some("access_denied")
    );
    assert!(declined.location_param("code").is_none());
    assert_eq!(approvals(&db).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn api_consent_lists_no_agent_tools_and_records_no_approval() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);
    let page = authorize_page(&addr, &cookie, &client, "core:read", "api");
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains("core_whoami"), "{}", page.body);

    let granted = answer(&addr, &cookie, &page, "allow");

    assert!(granted.location_param("code").is_some(), "{}", granted.body);
    assert_eq!(approvals(&db).await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn with_mcp_disabled_consent_shows_no_tools_and_mcp_is_not_served() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", net::closed_port());
    let mut env = base_env(&db, &addr);
    env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
    let loaded = server::load(&sources(&env, &dir), Vec::new()).unwrap();
    let _running = serve(loaded, Router::new());
    wait_ready(&addr).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);

    let page = authorize_page(&addr, &cookie, &client, "core:read", "mcp");

    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains("core_whoami"), "{}", page.body);
    assert_eq!(
        call(
            &addr,
            "POST",
            "/mcp",
            &[("Content-Type", "application/json")],
            "{}"
        )
        .status,
        404
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn consent_then_token_opens_an_mcp_session_with_its_tools() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);

    // The client asks for the MCP audience; the person sees what the agent may do.
    let page = authorize_page(&addr, &cookie, &client, "core:read", "mcp");
    assert_eq!(page.status, 200, "{}", page.body);
    assert!(page.body.contains("core_whoami"), "{}", page.body);
    assert!(page.body.contains("The agent may use"), "{}", page.body);

    // Until the person answers, no approval exists; answering records it with the grant.
    assert_eq!(approvals(&db).await, 0);
    let granted = answer(&addr, &cookie, &page, "allow");
    assert_eq!(granted.status, 303, "{}", granted.body);
    let code = granted.location_param("code").unwrap();
    assert_eq!(approvals(&db).await, 1);

    let tokens = call(
        &addr,
        "POST",
        "/oauth/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        &form(&[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ]),
    );
    assert_eq!(tokens.status, 200, "{}", tokens.body);
    let tokens: serde_json::Value = serde_json::from_str(&tokens.body).unwrap();
    let token = tokens["access_token"].as_str().unwrap();

    // The granted token opens an MCP session and lists the tools the approval allows.
    let initialize = rpc_post(
        &addr,
        token,
        None,
        &serde_json::json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "e2e", "version": "1"},
            },
        }),
    );
    assert_eq!(initialize.status, 200, "{}", initialize.body);
    assert_eq!(initialize.rpc()["result"]["serverInfo"]["name"], "stube");
    let session = initialize.header("mcp-session-id").map(str::to_owned);
    let _ = rpc_post(
        &addr,
        token,
        session.as_deref(),
        &serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    let tools = rpc_post(
        &addr,
        token,
        session.as_deref(),
        &serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    assert_eq!(tools.status, 200, "{}", tools.body);
    let names: Vec<String> = tools.rpc()["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect();
    assert!(names.contains(&"core_whoami".to_owned()), "{names:?}");
}
