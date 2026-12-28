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
use inprocess::{base_env, serve, sources};
use stube::server;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_identity::accounts::Accounts;
use stube_identity::authn::session::{Amr, NewSession, Sessions};
use stube_identity::clock::{Clock as _, SystemClock};
use stube_sdk::db::sqlx;
use stube_sdk::{AccountId, HouseholdId, Role};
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
    start_with(db, dir, Vec::new()).await
}

/// [`start`] with `modules`.
async fn start_with(
    db: &TestDb,
    dir: &TempDir,
    modules: Vec<Box<dyn stube_sdk::Module>>,
) -> (String, inprocess::Running) {
    let addr = format!("127.0.0.1:{}", net::closed_port());
    let mut env = base_env(db, &addr);
    env.push(("STUBE_MCP__ENABLED", "true".to_owned()));
    env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
    let loaded = server::load(&sources(&env, dir), modules).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;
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
    register_with(
        addr,
        &serde_json::json!({
            "client_name": "Agent",
            "redirect_uris": [REDIRECT],
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
        }),
    )
}

/// Registers the client `metadata` describes and returns its ID.
fn register_with(addr: &str, metadata: &serde_json::Value) -> String {
    let reply = call(
        addr,
        "POST",
        "/oauth/register",
        &[("Content-Type", "application/json")],
        &metadata.to_string(),
    );
    assert_eq!(reply.status, 201, "{}", outcome(&reply));
    json(&reply)["client_id"].as_str().unwrap().to_owned()
}

/// A reply's status and OAuth error members, for failure messages: a body can carry tokens
/// or a CSRF value, so no assertion prints one.
fn outcome(reply: &Reply) -> String {
    let body = serde_json::from_str::<serde_json::Value>(&reply.body).ok();
    let member = |name: &str| {
        body.as_ref()
            .and_then(|body| body[name].as_str())
            .unwrap_or("-")
            .to_owned()
    };
    format!(
        "status {}, error {}, description {}",
        reply.status,
        member("error"),
        member("error_description")
    )
}

/// The JSON body of `reply`; a parse failure does not echo the body.
fn json(reply: &Reply) -> serde_json::Value {
    serde_json::from_str(&reply.body).unwrap()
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

/// The result of `tools/call` with `params` from a 2026-07-28 client with `capabilities`.
fn run_tool(
    addr: &str,
    access: &str,
    capabilities: &serde_json::Value,
    mut params: serde_json::Value,
) -> serde_json::Value {
    let name = params["name"].as_str().unwrap().to_owned();
    params["_meta"] = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": capabilities,
    });
    let called = call(
        addr,
        "POST",
        "/mcp",
        &[
            ("Authorization", &format!("Bearer {access}")),
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
            ("MCP-Protocol-Version", "2026-07-28"),
            ("Mcp-Method", "tools/call"),
            ("Mcp-Name", &name),
        ],
        &serde_json::json!({
            "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": params,
        })
        .to_string(),
    );
    assert_eq!(called.status, 200, "{}", outcome(&called));
    called.rpc()["result"].clone()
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
    answer_with(addr, cookie, page, decision, &[])
}

/// [`answer`] with `extra` form fields.
fn answer_with(
    addr: &str,
    cookie: &str,
    page: &Reply,
    decision: &str,
    extra: &[(&str, &str)],
) -> Reply {
    let mut fields = vec![
        ("csrf", page.field("csrf")),
        ("request", page.field("request")),
        ("decision", decision.to_owned()),
    ];
    fields.extend(
        extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned())),
    );
    let fields: Vec<_> = fields
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    call(
        addr,
        "POST",
        "/oauth/authorize",
        &[
            ("Cookie", cookie),
            ("Origin", &format!("http://{addr}")),
            ("Content-Type", "application/x-www-form-urlencoded"),
        ],
        &form(&fields),
    )
}

/// Makes `alice` a guest, waits until no approval has the unattended choice, and makes
/// them a member again.
async fn demote_and_promote(db: &TestDb) {
    let pool = sqlx::PgPool::connect(db.admin_url()).await.unwrap();
    let (household, alice): (HouseholdId, AccountId) =
        sqlx::query_as("SELECT household_id, account_id FROM core.memberships")
            .fetch_one(&pool)
            .await
            .unwrap();
    let owner = AccountId::new();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', 'olga', 'olga', now())",
    )
    .bind(owner)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'owner', now())",
    )
    .bind(household)
    .bind(owner)
    .execute(&pool)
    .await
    .unwrap();
    let accounts = Accounts::new(db.db().clone());
    accounts
        .change_role(household, owner, alice, Role::Guest)
        .await
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    while sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.mcp_approvals WHERE unattended_writes \
         AND revoked_at IS NULL)",
    )
    .fetch_one(&pool)
    .await
    .unwrap()
    {
        assert!(
            tokio::time::Instant::now() < deadline,
            "the choice outlived the demotion"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    accounts
        .change_role(household, owner, alice, Role::Member)
        .await
        .unwrap();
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
    assert!(page.body.contains("Who am I"), "{}", page.body);
    // `core:read` only reads, so the real tools promise nothing more.
    assert!(page.body.contains("can see"), "{}", page.body);
    assert!(!page.body.contains("change"), "{}", page.body);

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
    assert!(!page.body.contains("Who am I"), "{}", page.body);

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
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);

    let page = authorize_page(&addr, &cookie, &client, "core:read", "mcp");

    assert_eq!(page.status, 200, "{}", page.body);
    assert!(!page.body.contains("Who am I"), "{}", page.body);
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
    assert!(page.body.contains("Who am I"), "{}", page.body);
    assert!(
        page.body.contains("Account and household tools"),
        "{}",
        page.body
    );

    // Until the person answers, no approval exists; answering records it with the grant.
    assert_eq!(approvals(&db).await, 0);
    let granted = answer(&addr, &cookie, &page, "allow");
    assert_eq!(granted.status, 303, "{}", granted.body);
    let code = granted.location_param("code").unwrap();
    assert_eq!(approvals(&db).await, 1);

    let tokens = token_request(
        &addr,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    );
    assert_eq!(tokens.status, 200, "{}", outcome(&tokens));

    // The granted token opens an MCP session and lists the tools the approval allows.
    let names = listed_tools(&addr, json(&tokens)["access_token"].as_str().unwrap());
    assert!(names.contains(&"core_whoami".to_owned()), "{names:?}");
}

/// A token request of the public client `client`.
fn token_request(addr: &str, pairs: &[(&str, &str)]) -> Reply {
    call(
        addr,
        "POST",
        "/oauth/token",
        &[("Content-Type", "application/x-www-form-urlencoded")],
        &form(pairs),
    )
}

/// The tool names `tools/list` returns for `token`, over a fresh MCP session.
fn listed_tools(addr: &str, token: &str) -> Vec<String> {
    let initialize = rpc_post(
        addr,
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
    assert_eq!(initialize.status, 200, "{}", outcome(&initialize));
    assert_eq!(initialize.rpc()["result"]["serverInfo"]["name"], "stube");
    let session = initialize.header("mcp-session-id").map(str::to_owned);
    let _ = rpc_post(
        addr,
        token,
        session.as_deref(),
        &serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );
    let tools = rpc_post(
        addr,
        token,
        session.as_deref(),
        &serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    assert_eq!(tools.status, 200, "{}", outcome(&tools));
    tools.rpc()["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

/// The scopes a token response grants.
fn granted_scopes(tokens: &serde_json::Value) -> std::collections::BTreeSet<String> {
    tokens["scope"]
        .as_str()
        .unwrap()
        .split(' ')
        .map(str::to_owned)
        .collect()
}

/// A GET of `path` with no credentials, parsed as JSON.
fn discovery_document(addr: &str, path: &str) -> serde_json::Value {
    let reply = call(addr, "GET", path, &[], "");
    assert_eq!(reply.status, 200, "{path}: {}", outcome(&reply));
    json(&reply)
}

/// What a client learns before it asks the person, as the MCP authorization flow has it: the
/// anonymous `initialize` is challenged, and the challenge leads to the resource and to the
/// authorization server. Returns the challenge's scopes and the advertised resource.
fn discover(addr: &str) -> (String, String) {
    let challenged = call(
        addr,
        "POST",
        "/mcp",
        &[
            ("Content-Type", "application/json"),
            ("Accept", "application/json, text/event-stream"),
        ],
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"e2e","version":"1"}}}"#,
    );
    assert_eq!(challenged.status, 401, "{}", outcome(&challenged));
    let challenge = challenged.header("www-authenticate").unwrap();
    let quoted = |name: &str| {
        challenge
            .split(&format!("{name}=\""))
            .nth(1)
            .and_then(|rest| rest.split('"').next())
            .unwrap()
            .to_owned()
    };
    let scope = quoted("scope");
    assert!(
        !scope.contains(":write"),
        "the challenge names write scopes"
    );
    assert!(
        !scope.contains("core:admin"),
        "the challenge names core:admin"
    );
    let resource = discovery_document(
        addr,
        quoted("resource_metadata")
            .strip_prefix(&format!("http://{addr}"))
            .unwrap(),
    );
    let issuer = resource["authorization_servers"][0].as_str().unwrap();
    assert_eq!(issuer, format!("http://{addr}"));
    let server = discovery_document(addr, "/.well-known/oauth-authorization-server");
    assert_eq!(server["issuer"], issuer);
    for member in [
        "registration_endpoint",
        "authorization_endpoint",
        "token_endpoint",
    ] {
        assert!(server[member].is_string(), "{member} is not advertised");
    }
    let supports = |member: &str, value: &str| {
        server[member]
            .as_array()
            .is_some_and(|values| values.iter().any(|v| v == value))
    };
    assert!(supports("scopes_supported", "offline_access"));
    assert!(supports("token_endpoint_auth_methods_supported", "none"));
    assert!(supports("code_challenge_methods_supported", "S256"));
    (scope, resource["resource"].as_str().unwrap().to_owned())
}

/// A client that follows the MCP authorization flow the way Rakazo's MCP client does
/// (`packages/adapters/src/mcp/mcp-oauth.ts` over the MCP TypeScript SDK): it learns the
/// resource and authorization server from the 401 challenge, registers a public client,
/// asks for the challenge's scopes plus `offline_access` for the advertised resource, and
/// lists tools with the first and then the refreshed token. The consent page stays required
/// and the token never reaches `/api`. This is a synthetic request sequence, not that app.
#[tokio::test(flavor = "multi_thread")]
async fn discovered_public_client_with_offline_access_refreshes_and_lists_tools() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);

    let (challenged_scope, resource) = discover(&addr);
    assert_eq!(resource, format!("http://{addr}/mcp"));
    let client = register_with(
        &addr,
        &serde_json::json!({
            "redirect_uris": [REDIRECT],
            "client_name": "Rakazo",
            "grant_types": ["authorization_code", "refresh_token"],
            "response_types": ["code"],
            "token_endpoint_auth_method": "none",
            "application_type": "native",
        }),
    );

    // The person still has to consent, and sees the tools.
    let scope = format!("{challenged_scope} offline_access");
    let page = authorize_page(&addr, &cookie, &client, &scope, "mcp");
    assert_eq!(page.status, 200, "status {}", page.status);
    assert!(page.body.contains("Who am I"));
    assert_eq!(approvals(&db).await, 0);
    let granted = answer(&addr, &cookie, &page, "allow");
    assert_eq!(granted.status, 303, "status {}", granted.status);
    let code = granted.location_param("code").unwrap();
    assert_eq!(granted.location_param("state").as_deref(), Some("s1"));
    assert_eq!(approvals(&db).await, 1);

    // The public client sends its ID and the resource, and gets a refresh token.
    let tokens = token_request(
        &addr,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
            ("resource", &resource),
        ],
    );
    assert_eq!(tokens.status, 200, "{}", outcome(&tokens));
    let tokens = json(&tokens);
    let access = tokens["access_token"].as_str().unwrap().to_owned();
    let refresh = tokens["refresh_token"].as_str().unwrap().to_owned();
    // No broader access than asked.
    let requested: std::collections::BTreeSet<String> =
        scope.split(' ').map(str::to_owned).collect();
    assert_eq!(granted_scopes(&tokens), requested);
    let first = listed_tools(&addr, &access);
    assert!(first.contains(&"core_whoami".to_owned()), "{first:?}");

    // The MCP token is not an API credential.
    let api = call(
        &addr,
        "GET",
        "/api/v1/me/export",
        &[("Authorization", &format!("Bearer {access}"))],
        "",
    );
    assert_eq!(api.status, 401, "status {}", api.status);

    // Refresh as the SDK sends it: the client ID, the resource and the refresh token.
    let refreshed = token_request(
        &addr,
        &[
            ("grant_type", "refresh_token"),
            ("client_id", &client),
            ("refresh_token", &refresh),
            ("resource", &resource),
        ],
    );
    assert_eq!(refreshed.status, 200, "{}", outcome(&refreshed));
    let refreshed = json(&refreshed);
    assert!(
        refreshed["access_token"].as_str().unwrap() != access,
        "the refresh reissued the same access token"
    );
    assert!(
        refreshed["refresh_token"].as_str().unwrap() != refresh,
        "the refresh did not rotate the refresh token"
    );
    assert_eq!(granted_scopes(&refreshed), requested);
    assert_eq!(
        listed_tools(&addr, refreshed["access_token"].as_str().unwrap()),
        first
    );

    // Had that reply been lost, the client could ask once more. When it then uses what
    // it got, the old token is dead.
    let renew = |token: &str| {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", &client),
            ("refresh_token", token),
        ];
        token_request(&addr, &form)
    };
    let retried = renew(&refresh);
    assert_eq!(retried.status, 200, "{}", outcome(&retried));
    let next = renew(json(&retried)["refresh_token"].as_str().unwrap());
    assert_eq!(next.status, 200, "{}", outcome(&next));
    let replay = renew(&refresh);
    assert_eq!(replay.status, 400, "{}", outcome(&replay));

    // Consent stays required for the same client and scopes: again for `/mcp`, and for
    // `/api` as its own page, not the MCP one.
    let again = authorize_page(&addr, &cookie, &client, &scope, "mcp");
    assert_eq!(again.status, 200, "status {}", again.status);
    assert!(again.body.contains("Account and household tools"));
    let api_page = authorize_page(&addr, &cookie, &client, &scope, "api");
    assert_eq!(api_page.status, 200, "status {}", api_page.status);
    assert!(!api_page.body.contains("Account and household tools"));
}

/// With only `core:write` a client sees and runs the core's read tools: the page, the list
/// and the real services behind the call agree.
#[tokio::test(flavor = "multi_thread")]
async fn a_write_scope_lists_and_runs_the_read_tools_of_its_area() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) = start(&db, &dir).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);

    let page = authorize_page(&addr, &cookie, &client, "core:write", "mcp");
    assert!(page.body.contains("Activity feed"), "{}", page.body);
    assert!(!page.body.contains("Files tools"), "{}", page.body);
    let code = answer(&addr, &cookie, &page, "allow")
        .location_param("code")
        .unwrap();
    let tokens = token_request(
        &addr,
        &[
            ("grant_type", "authorization_code"),
            ("client_id", &client),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", VERIFIER),
        ],
    );
    let tokens = json(&tokens);
    let access = tokens["access_token"].as_str().unwrap();
    // The grant itself stays what the client asked for.
    assert_eq!(tokens["scope"], "core:write");
    let names = listed_tools(&addr, access);
    assert!(names.contains(&"core_activity".to_owned()), "{names:?}");
    assert!(
        names.iter().all(|name| name.starts_with("core_")),
        "{names:?}"
    );

    let result = run_tool(
        &addr,
        access,
        &serde_json::json!({}),
        serde_json::json!({"name": "core_activity", "arguments": {}}),
    );
    assert_eq!(result["isError"], false, "{result}");
}

/// An approval from the page asks before a tool overwrites a file; an app that cannot show
/// the question gets a refusal. The file does not exist, so the tool's own "not found"
/// shows that the confirmed call reached Files.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_asks_first_and_runs_once_confirmed() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) =
        start_with(&db, &dir, vec![Box::new(stube_files::Files::default())]).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);
    let approve = |extra: &[(&str, &str)]| {
        let page = authorize_page(&addr, &cookie, &client, "files:write", "mcp");
        let code = answer_with(&addr, &cookie, &page, "allow", extra)
            .location_param("code")
            .unwrap();
        let tokens = json(&token_request(
            &addr,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client),
                ("code", &code),
                ("redirect_uri", REDIRECT),
                ("code_verifier", VERIFIER),
            ],
        ));
        (page, tokens["access_token"].as_str().unwrap().to_owned())
    };
    let (page, access) = approve(&[]);
    let access = access.as_str();
    let file = "stube:files:file:0190aa00-0000-7000-8000-000000000001";
    let restore = serde_json::json!({
        "name": "files_restore_version",
        "arguments": {"id": file, "version": 1, "if_match": "\"x\"", "idempotency_key": "k1"},
    });
    let forms = serde_json::json!({"elicitation": {"form": {}}});

    let refused = run_tool(&addr, access, &serde_json::json!({}), restore.clone());
    let problem = &refused["_meta"]["dev.stube/problem"];
    assert_eq!(
        problem["type"], "urn:stube:problem:mcp:confirmation-required",
        "{refused}"
    );

    let asked = run_tool(&addr, access, &forms, restore.clone());
    assert_eq!(asked["resultType"], "input_required", "{asked}");
    let message = asked["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains(file), "{message}");

    let mut confirmed = restore.clone();
    confirmed["requestState"] = asked["requestState"].clone();
    confirmed["inputResponses"] =
        serde_json::json!({"confirm": {"action": "accept", "content": {"confirm": true}}});
    let ran = run_tool(&addr, access, &forms, confirmed);
    assert_eq!(
        ran["_meta"]["dev.stube/problem"]["type"], "urn:stube:problem:not-found",
        "{ran}"
    );

    // What the refusal tells the person to do: approve again with the box on the page.
    let label = page
        .body
        .find("Let it delete or overwrite without asking me")
        .unwrap();
    let start = page.body[..label].rfind("name=\"choice.").unwrap() + "name=\"".len();
    let box_name = page.body[start..].split('"').next().unwrap();
    let (_, access) = approve(&[(box_name, "on")]);
    let ran = run_tool(&addr, &access, &serde_json::json!({}), restore.clone());
    assert_eq!(
        ran["_meta"]["dev.stube/problem"]["type"], "urn:stube:problem:not-found",
        "{ran}"
    );

    // The choice ends with the membership it was made in, and a promotion does not bring
    // it back.
    demote_and_promote(&db).await;
    let refused = run_tool(&addr, &access, &serde_json::json!({}), restore);
    assert_eq!(
        refused["_meta"]["dev.stube/problem"]["type"],
        "urn:stube:problem:mcp:confirmation-required",
        "{refused}"
    );
}

/// An app lists its tools right after the person approved it again, and keeps that list:
/// it must show the new approval, not the one the server still remembers.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_approval_shows_in_the_next_list() {
    const WRITE: &str = "files_restore_version";
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (addr, _running) =
        start_with(&db, &dir, vec![Box::new(stube_files::Files::default())]).await;
    let cookie = format!("__Host-stube_session={}", signed_in_member(&db).await);
    let client = register(&addr);
    let approve = |scope: &str| {
        let page = authorize_page(&addr, &cookie, &client, scope, "mcp");
        let code = answer(&addr, &cookie, &page, "allow")
            .location_param("code")
            .unwrap();
        let tokens = json(&token_request(
            &addr,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", &client),
                ("code", &code),
                ("redirect_uri", REDIRECT),
                ("code_verifier", VERIFIER),
            ],
        ));
        tokens["access_token"].as_str().unwrap().to_owned()
    };
    let lists_write = |access: &str| listed_tools(&addr, access).contains(&WRITE.to_owned());

    let read = approve("files:read");
    assert!(!lists_write(&read));

    let write = approve("files:read files:write");
    assert!(lists_write(&write), "approved more");

    // The older token still carries the scope; the approval no longer does.
    approve("files:read");
    assert!(!lists_write(&write), "approved less");
}
