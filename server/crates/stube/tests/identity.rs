//! Identity wired into the server: migrations, the first-run setup token and
//! the pages.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/net.rs"]
#[expect(
    dead_code,
    reason = "this target does not use every shared network helper"
)]
mod net;

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt as _;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use net::{closed_port, get};
use stube_db::testing::TestDb;

/// Kills the server when dropped, also when an assertion fails.
struct Killed {
    child: Child,
    stderr_path: std::path::PathBuf,
}

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The server on `db`, at `http://{addr}`, once it is ready.
fn serve(db: &TestDb, dir: &tempfile::TempDir, addr: &str) -> Result<Killed, String> {
    let tools = install_media_tool_stubs(dir);
    let stderr_path = dir.path().join("server.stderr");
    let stderr = File::create(&stderr_path).unwrap();
    let search_path = std::env::join_paths(std::iter::once(tools.clone()).chain(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()),
    ))
    .unwrap();
    let mut server = Killed {
        child: Command::new(env!("CARGO_BIN_EXE_stube"))
            .current_dir(dir.path())
            .env_clear()
            .env("PATH", search_path)
            .env("STUBE_PHOTOS_SANDBOX", tools.join("stube-photos-sandbox"))
            .env("STUBE_SERVER__LISTEN", addr)
            .env("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}"))
            .env("STUBE_SERVER__DATA_DIR", dir.path().join("data"))
            .env("STUBE_DATABASE__URL", db.url())
            .env("STUBE_OBSERVABILITY__ADMIN_ENABLED", "false")
            .stdout(Stdio::null())
            .stderr(Stdio::from(stderr))
            .spawn()
            .unwrap(),
        stderr_path,
    };
    wait_until_ready(&mut server, addr)?;
    Ok(server)
}

fn install_media_tool_stubs(dir: &tempfile::TempDir) -> std::path::PathBuf {
    // These server tests exercise identity routes, not media decoding. Keep the
    // production startup prerequisite check enabled while supplying inert executables.
    let tools = dir.path().join("photos-tools");
    fs::create_dir(&tools).unwrap();
    for name in ["vips", "ffmpeg", "ffprobe", "stube-photos-sandbox"] {
        let path = tools.join(name);
        fs::write(&path, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    tools
}

fn wait_until_ready(server: &mut Killed, addr: &str) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if get(addr, "/readyz").is_some_and(|response| status(&response) == "200") {
            return Ok(());
        }
        if let Some(exit) = server.child.try_wait().unwrap() {
            let stderr = fs::read_to_string(&server.stderr_path).unwrap_or_default();
            return Err(format!(
                "server exited before /readyz: status={exit}; stderr={stderr}"
            ));
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "server did not become ready; stderr={}",
                fs::read_to_string(&server.stderr_path).unwrap_or_default()
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A same-origin form POST with an empty body.
fn post_with_origin(addr: &str, path: &str) -> String {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "POST {path} HTTP/1.1\r\nHost: {addr}\r\nOrigin: http://{addr}\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: 0\r\n\
         Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

fn status(response: &str) -> &str {
    response.split(' ').nth(1).unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn setup_page_reachable_on_fresh_start() {
    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let dir = tempfile::TempDir::new().unwrap();
    let _server = serve(&db, &dir, &addr).unwrap();
    let token_file = dir.path().join("data").join("setup-token");
    let token = fs::read_to_string(&token_file).unwrap();
    let token = token.trim();
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(&token_file).unwrap().permissions())
            & 0o777,
        0o600
    );

    let setup = get(&addr, &format!("/setup?token={token}")).unwrap();
    assert_eq!(status(&setup), "200", "{setup}");
    assert!(setup.contains("Set up Stube"), "{setup}");
    assert!(
        setup
            .to_ascii_lowercase()
            .contains("frame-ancestors 'none'"),
        "{setup}"
    );
    let wrong = get(&addr, "/setup?token=wrong").unwrap();
    assert_eq!(status(&wrong), "404", "{wrong}");
    let login = get(&addr, "/login").unwrap();
    assert_eq!(status(&login), "200", "{login}");
    // Routes with their own path parameters work under the binary's
    // wildcard mount: no session, so the delete form sends to sign-in.
    let delete = post_with_origin(
        &addr,
        "/account/security/passkeys/0190b4a2-6c4e-7b55-8000-000000000001/delete",
    );
    assert_eq!(status(&delete), "303", "{delete}");
    // Discovery points at the OAuth metadata, and the JWK Set is served.
    let stube = get(&addr, "/.well-known/stube").unwrap();
    assert!(
        stube.contains("/.well-known/openid-configuration"),
        "{stube}"
    );
    assert!(
        stube.contains("/.well-known/oauth-authorization-server"),
        "{stube}"
    );
    let openid = get(&addr, "/.well-known/openid-configuration").unwrap();
    assert_eq!(status(&openid), "200", "{openid}");
    let jwks = get(&addr, "/oauth/jwks.json").unwrap();
    assert_eq!(status(&jwks), "200", "{jwks}");
    assert!(
        jwks.contains(r#""alg":"RS256""#) && jwks.contains(r#""alg":"EdDSA""#),
        "{jwks}"
    );
    // Identity's REST routes are mounted behind the gateway: without a
    // bearer token, `/api/v1/me` is 401 `unauthenticated`, not 404.
    let me = get(&addr, "/api/v1/me").unwrap();
    assert_eq!(status(&me), "401", "{me}");
    assert!(me.contains("urn:stube:problem:unauthenticated"), "{me}");
    // So is the shell's UI manifest, which the core contributes too.
    let manifest = get(&addr, "/api/v1/ui/manifest").unwrap();
    assert_eq!(status(&manifest), "401", "{manifest}");
    // Other paths keep the core's problem answers.
    let missing = get(&addr, "/does-not-exist").unwrap();
    assert!(missing.contains("application/problem+json"), "{missing}");
}

/// One HTTP/1.1 GET with the header line `header`; returns the raw response.
fn get_with(addr: &str, path: &str, header: &str) -> String {
    use std::io::{Read as _, Write as _};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {addr}\r\n{header}\r\n\
         Connection: close\r\n\r\n"
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[tokio::test(flavor = "multi_thread")]
async fn api_accepts_identity_issued_token() {
    use std::sync::Arc;
    use stube_identity::tokens::{jwt, keys};

    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let dir = tempfile::TempDir::new().unwrap();
    let _server = serve(&db, &dir, &addr).unwrap();

    // A member of a household, and an access token signed with the
    // server's own key, as its token endpoint would issue it.
    let household = stube_db::households::Households::new(db.db().clone())
        .create("Home")
        .await
        .unwrap()
        .id;
    let account = stube_sdk::AccountId::new();
    let mut tx = db.db().instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', 'alice', 'Alice', now())",
    )
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let ring = stube_db::master_key::open_key_ring(db.db(), &dir.path().join("data/master.key"))
        .await
        .unwrap();
    let key = keys::SigningKeys::new(
        db.db().clone(),
        Arc::new(stube_db::sealer::PgSealer::new(ring)),
        Arc::new(stube_identity::clock::SystemClock),
    )
    .active(keys::KeyAlg::EdDSA)
    .await
    .unwrap();
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = serde_json::json!({
        "iss": format!("http://{addr}"), "sub": account.to_string(),
        "aud": format!("http://{addr}/api"), "exp": now + 600, "iat": now,
        "jti": uuid::Uuid::now_v7(), "client_id": "stube-app", "scope": "core:read",
        "hh": household.to_string(), "kind": "user", "sid": uuid::Uuid::now_v7(),
        "auth_time": now,
    });
    let token = jwt::sign(&key, jwt::ACCESS_TYP, &claims).unwrap();

    let me = get_with(
        &addr,
        "/api/v1/me",
        &format!("Authorization: Bearer {token}"),
    );
    assert_eq!(status(&me), "200", "{me}");
    assert!(me.contains("alice"), "{me}");
    let forged = get_with(
        &addr,
        "/api/v1/me",
        &format!("Authorization: Bearer {token}x"),
    );
    assert_eq!(status(&forged), "401", "{forged}");
    // Identity's sign-in session cookie never authenticates `/api`.
    let cookie = get_with(
        &addr,
        "/api/v1/me",
        &format!("Cookie: __Host-stube_session={token}"),
    );
    assert_eq!(status(&cookie), "401", "{cookie}");
}

/// The invitation page through the binary's own mount of identity's pages:
/// a path parameter of the mount must not reach the page's extractor too.
#[tokio::test(flavor = "multi_thread")]
async fn invite_page_served_under_the_server_mount() {
    use std::sync::Arc;

    let db = TestDb::new().await.unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let dir = tempfile::TempDir::new().unwrap();
    let _server = serve(&db, &dir, &addr).unwrap();

    let unknown = get(&addr, "/invite/AbCdEf123").unwrap();
    assert_eq!(status(&unknown), "404", "{unknown}");
    assert!(unknown.contains("text/html"), "{unknown}");
    assert!(
        unknown.contains("This invitation is not valid"),
        "{unknown}"
    );

    // A link to "Home", created by its owner.
    let accounts = stube_identity::accounts::Accounts::new(db.db().clone());
    let owner = accounts
        .create(stube_identity::accounts::NewAccount::person("olga", "Olga"))
        .await
        .unwrap()
        .id;
    let household = accounts.create_household(owner, "Home").await.unwrap().id;
    let created = stube_identity::invitations::Invitations::new(
        db.db().clone(),
        format!("http://{addr}").parse().unwrap(),
        Arc::new(stube_identity::clock::SystemClock),
    )
    .create(household, owner, stube_sdk::Role::Member, 7, 1)
    .await
    .unwrap();
    let path = created.url.strip_prefix(&format!("http://{addr}")).unwrap();

    let page = get(&addr, path).unwrap();
    assert_eq!(status(&page), "200", "{page}");
    assert!(page.contains("Join Home"), "{page}");
    // So does its form: an empty one is shown again, asking for a name.
    let submit = post_with_origin(&addr, path);
    assert_eq!(status(&submit), "422", "{submit}");
    assert!(submit.contains("Join Home"), "{submit}");
}
