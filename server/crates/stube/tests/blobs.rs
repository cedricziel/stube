//! Blob reads through the HTTP surface (blob-storage tasks 6.1 to 6.3): authorization
//! through a viewable owner, ranges, and the caching and digest headers.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::io::{Read as _, Write as _};
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use base64::Engine as _;
use inprocess::{base_env, serve, sources};
use sha2::Digest as _;
use stube::server;
use stube_db::Db;
use stube_db::testing::TestDb;
use stube_sdk::authz::AuthzTypeDef;
use stube_sdk::{
    AccountId, Capability, Contributions, GlobalId, HouseholdId, Manifest, Module, ModuleError,
};
use tempfile::TempDir;
use uuid::Uuid;

/// A module whose `note` objects the household's managers may view.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Authz])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(
            AuthzTypeDef::new("note")
                .permission("view", ["household:manage"])
                .permission("manage", ["household:manage"])
                .visibility("view"),
        );
        Ok(())
    }
}

/// A running server on a fresh database with the notes module, and one household.
struct Fixture {
    db: TestDb,
    dir: TempDir,
    addr: String,
    running: Option<inprocess::Running>,
    household: HouseholdId,
    alice: (AccountId, String),
    bob: (AccountId, String),
    alice_read_only: String,
    root: String,
}

impl Fixture {
    async fn new() -> Self {
        let db = TestDb::new().await.unwrap();
        let dir = TempDir::new().unwrap();
        let (addr, running) = launch(&db, &dir).await;

        let household = stube_db::households::Households::new(db.db().clone())
            .create("Home")
            .await
            .unwrap()
            .id;
        let alice = add_member(db.db(), household, "alice", "owner").await;
        let bob = add_member(db.db(), household, "bob", "member").await;
        let root_account = add_instance_admin(db.db(), "root").await;
        let (alice_token, bob_token, alice_read_only, root) =
            mint(&db, &dir, &addr, household, alice, bob, root_account).await;
        Self {
            db,
            dir,
            addr,
            running: Some(running),
            household,
            alice: (alice, alice_token),
            bob: (bob, bob_token),
            alice_read_only,
            root,
        }
    }

    /// Stops the server and starts a new one on the same database and data directory, as a
    /// restart after a crash would; the accounts and uploads survive, the tokens are
    /// reissued for the new address.
    async fn restart(&mut self) {
        if let Some(running) = self.running.take() {
            running.shutdown().await.unwrap();
        }
        let (addr, running) = launch(&self.db, &self.dir).await;
        let (alice, bob, read_only, root) = mint(
            &self.db,
            &self.dir,
            &addr,
            self.household,
            self.alice.0,
            self.bob.0,
            self.root_account().await,
        )
        .await;
        self.addr = addr;
        self.running = Some(running);
        self.alice = (self.alice.0, alice);
        self.bob = (self.bob.0, bob);
        self.alice_read_only = read_only;
        self.root = root;
    }

    /// The instance administrator's account, by name.
    async fn root_account(&self) -> AccountId {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        let account: AccountId = stube_sdk::db::sqlx::query_scalar(
            "SELECT id FROM core.accounts WHERE username = 'root'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        account
    }

    /// An object no table backs: the authorization schema is all a read consults.
    fn note() -> GlobalId {
        GlobalId::from_parts("notes", "note", Uuid::now_v7()).unwrap()
    }

    /// Stores `content` for the fixture's household, referenced by `owner`.
    async fn seed(&self, owner: &GlobalId, content: &[u8]) -> String {
        self.seed_in(self.household, self.alice.0, owner, content)
            .await
    }

    /// Stores `content` for `household`, referenced by `owner` for `account`.
    async fn seed_in(
        &self,
        household: HouseholdId,
        account: AccountId,
        owner: &GlobalId,
        content: &[u8],
    ) -> String {
        let hash = blake3::hash(content).to_hex().to_string();
        let sha256 = sha2::Sha256::digest(content);
        let mut tx = household_tx(&self.db, household).await;
        stube_sdk::db::sqlx::query(
            "INSERT INTO core.blobs \
             (household_id, hash, size, sha256, media_type, state, unreferenced_since) \
             VALUES ($1, decode($2, 'hex'), $3, $4, 'application/octet-stream', 'present', NULL)",
        )
        .bind(household)
        .bind(&hash)
        .bind(i64::try_from(content.len()).unwrap())
        .bind(sha256.as_slice())
        .execute(tx.conn())
        .await
        .unwrap();
        stube_sdk::db::sqlx::query(
            "INSERT INTO core.blob_refs \
             (household_id, hash, owner_module, owner_type, owner_id, account_id) \
             VALUES ($1, decode($2, 'hex'), $3, $4, $5, $6)",
        )
        .bind(household)
        .bind(&hash)
        .bind(owner.module())
        .bind(owner.type_name())
        .bind(owner.uuid())
        .bind(account)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // The object itself, on the local backend.
        let path = self
            .dir
            .path()
            .join("data/blobs/v1")
            .join(household.uuid().to_string())
            .join(&hash[0..2])
            .join(&hash[2..4])
            .join(&hash);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
        hash
    }

    /// Stores `content` for `household` with no reference, so only a claim can hold it.
    async fn seed_unreferenced(&self, household: HouseholdId, content: &[u8]) -> String {
        let hash = blake3::hash(content).to_hex().to_string();
        let sha256 = sha2::Sha256::digest(content);
        let mut tx = household_tx(&self.db, household).await;
        stube_sdk::db::sqlx::query(
            "INSERT INTO core.blobs \
             (household_id, hash, size, sha256, media_type, state, unreferenced_since) \
             VALUES ($1, decode($2, 'hex'), $3, $4, 'application/octet-stream', 'present', now())",
        )
        .bind(household)
        .bind(&hash)
        .bind(i64::try_from(content.len()).unwrap())
        .bind(sha256.as_slice())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        hash
    }

    /// Writes a claim for `hash` to the fixture's account, expiring at `expires_at`.
    async fn claim(&self, hash: &str, expires_at: time::OffsetDateTime) {
        let mut tx = household_tx(&self.db, self.household).await;
        stube_sdk::db::sqlx::query(
            "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
             VALUES ($1, decode($2, 'hex'), $3, $4) \
             ON CONFLICT (household_id, hash, account_id) DO UPDATE SET expires_at = excluded.expires_at",
        )
        .bind(self.household)
        .bind(hash)
        .bind(self.alice.0)
        .bind(expires_at)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The claim expiry of `hash` for the fixture's account, if any.
    async fn claim_expiry(&self, hash: &str) -> Option<time::OffsetDateTime> {
        let mut tx = household_tx(&self.db, self.household).await;
        let expiry: Option<time::OffsetDateTime> = stube_sdk::db::sqlx::query_scalar(
            "SELECT expires_at FROM core.blob_claims \
             WHERE household_id = $1 AND hash = decode($2, 'hex') AND account_id = $3",
        )
        .bind(self.household)
        .bind(hash)
        .bind(self.alice.0)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        expiry
    }

    /// Moves `hash` to `state`, as a failed verification or a scrub would.
    async fn set_state(&self, hash: &str, state: &str) {
        let mut tx = household_tx(&self.db, self.household).await;
        stube_sdk::db::sqlx::query(
            "UPDATE core.blobs SET state = $3, pending_since = \
               CASE WHEN $3 = 'pending' THEN now() ELSE NULL END \
             WHERE household_id = $1 AND hash = decode($2, 'hex')",
        )
        .bind(self.household)
        .bind(hash)
        .bind(state)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// One request as `(account, bearer)`, with `headers` added.
    fn send(
        &self,
        who: &(AccountId, String),
        method: &str,
        path: &str,
        headers: &[(&str, String)],
    ) -> Reply {
        self.send_body(who, method, path, headers, None)
    }

    /// One request with a JSON `body`, as `(account, bearer)`.
    fn send_json(
        &self,
        who: &(AccountId, String),
        path: &str,
        body: &str,
        headers: &[(&str, String)],
    ) -> Reply {
        let mut headers = headers.to_vec();
        headers.push(("Content-Type", "application/json".to_owned()));
        self.send_body(who, "POST", path, &headers, Some(body))
    }

    fn send_body(
        &self,
        who: &(AccountId, String),
        method: &str,
        path: &str,
        headers: &[(&str, String)],
        body: Option<&str>,
    ) -> Reply {
        let mut lines: Vec<(String, String)> = headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), value.clone()))
            .collect();
        lines.push(("Authorization".to_owned(), format!("Bearer {}", who.1)));
        if let Some(body) = body {
            lines.push(("Content-Length".to_owned(), body.len().to_string()));
        }
        request_with(&self.addr, method, path, &lines, body)
    }
}

/// A transaction bound to `household`, for rows the tenant policies guard.
async fn household_tx(db: &TestDb, household: HouseholdId) -> stube_sdk::scope::HouseholdTx {
    stube_sdk::scope::TxSource::begin(
        &stube_db::ModuleTxSource::core(db.db().clone()),
        &stube_sdk::TxScope::for_job(household, "blobs.test"),
    )
    .await
    .unwrap()
}

/// An instance administrator with no household.
async fn add_instance_admin(db: &Db, name: &str) -> AccountId {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, instance_admin, created_at) \
         VALUES ($1, 'person', $2, $2, true, now())",
    )
    .bind(account)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

/// A member of `household`, with the token claim's face in the database.
async fn add_member(db: &Db, household: HouseholdId, name: &str, role: &str) -> AccountId {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, $2, now())",
    )
    .bind(account)
    .bind(name)
    .execute(tx.conn())
    .await
    .unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

/// A server on `db` with `dir`'s data, once ready.
async fn launch(db: &TestDb, dir: &TempDir) -> (String, inprocess::Running) {
    let addr = format!("127.0.0.1:{}", net::closed_port());
    let mut env = base_env(db, &addr);
    env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
    let loaded = server::load(&sources(&env, dir), vec![Box::new(Notes)]).unwrap();
    let running = serve(loaded, Router::new());
    running.wait_ready(&addr).await;
    (addr, running)
}

/// Tokens for the fixture's accounts at `addr`.
async fn mint(
    db: &TestDb,
    dir: &TempDir,
    addr: &str,
    household: HouseholdId,
    alice: AccountId,
    bob: AccountId,
    root: AccountId,
) -> (String, String, String, String) {
    // One signing key for every token: `active` mints a new key when called again.
    let key = signing_key(db, dir).await;
    (
        token(&key, addr, alice, Some(household), "core:read core:write"),
        token(&key, addr, bob, Some(household), "core:read core:write"),
        token(&key, addr, alice, Some(household), "core:read"),
        token(&key, addr, root, None, "instance:admin"),
    )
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

/// A `core:read` token for `account` in `household`, signed with `key`.
fn token(
    key: &stube_identity::tokens::keys::ActiveKey,
    addr: &str,
    account: AccountId,
    household: Option<HouseholdId>,
    scope: &str,
) -> String {
    use stube_identity::tokens::jwt;

    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let mut claims = serde_json::json!({
        "iss": format!("http://{addr}"), "sub": account.to_string(),
        "aud": format!("http://{addr}/api"), "exp": now + 600, "iat": now,
        "jti": Uuid::now_v7(), "client_id": "stube-app", "scope": scope,
        "kind": "user", "sid": Uuid::now_v7(),
        "auth_time": now,
    });
    if let Some(household) = household {
        claims["hh"] = serde_json::json!(household.to_string());
    }
    jwt::sign(key, jwt::ACCESS_TYP, &claims).unwrap()
}

/// One raw response.
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// One HTTP/1.1 request; `headers` are `(name, value)` including `Authorization`.
fn request_with(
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
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_owned(), value.trim().to_owned()))
        })
        .collect();
    let mut body = raw[end + 4..].to_vec();
    if header_value(&head, "transfer-encoding").is_some() {
        body = dechunk(&body);
    }
    Reply {
        status,
        headers,
        body,
    }
}

fn header_value(head: &str, name: &str) -> Option<String> {
    head.lines().skip(1).find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.eq_ignore_ascii_case(name)
            .then(|| value.trim().to_owned())
    })
}

/// The reader of a chunked body.
fn dechunk(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = body;
    loop {
        let end = rest.windows(2).position(|w| w == b"\r\n").unwrap();
        let size =
            usize::from_str_radix(std::str::from_utf8(&rest[..end]).unwrap().trim(), 16).unwrap();
        rest = &rest[end + 2..];
        if size == 0 {
            return out;
        }
        out.extend_from_slice(&rest[..size]);
        rest = &rest[size + 2..];
    }
}

fn content(size: usize) -> Vec<u8> {
    (0..size).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn get_blob_via_viewable_owner_returns_bytes_etag_and_stube_blake3() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let bytes = content(2048);
    let hash = fx.seed(&note, &bytes).await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[],
    );

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.body, bytes);
    assert_eq!(reply.header("etag"), Some(format!("\"{hash}\"").as_str()));
    assert_eq!(reply.header("stube-blake3"), Some(hash.as_str()));
    assert_eq!(reply.header("content-length"), Some("2048"));
    assert_eq!(
        reply.header("cache-control"),
        Some("private, max-age=31536000, immutable")
    );
    assert_eq!(reply.header("accept-ranges"), Some("bytes"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_blob_answers_with_the_stored_file_headers() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"plain words").await;
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query("UPDATE core.blobs SET media_type = 'text/html'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[],
    );

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        reply.header("content-type"),
        Some("application/octet-stream")
    );
    assert_eq!(reply.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(reply.header("content-security-policy"), Some("sandbox"));
    assert_eq!(reply.header("content-disposition"), Some("attachment"));
}

/// The route table puts the stored file headers on every route it mounts, refusals included,
/// and on nothing else.
#[tokio::test(flavor = "multi_thread")]
async fn every_route_of_the_table_answers_with_the_stored_file_headers() {
    let fx = Fixture::new().await;
    let openapi: serde_json::Value =
        serde_json::from_str(include_str!("../../../openapi.json")).unwrap();
    let mut mounted = 0;
    for (path, methods) in openapi["paths"].as_object().unwrap() {
        if methods.get("get").is_none()
            || path.starts_with("/.well-known/")
            || path == "/api/openapi.json"
        {
            continue;
        }
        let path = path
            .split('/')
            .map(|part| if part.starts_with('{') { "x" } else { part })
            .collect::<Vec<_>>()
            .join("/");
        let reply = fx.send(&fx.alice, "GET", &path, &[]);
        let Some(policy) = reply.header("content-security-policy") else {
            // A module this build leaves out answers from the fallback.
            assert_eq!(reply.status, 404, "{path} answers without a policy");
            continue;
        };
        assert!(policy.contains("sandbox"), "{path}: {policy}");
        assert_eq!(
            reply.header("x-content-type-options"),
            Some("nosniff"),
            "{path}"
        );
        mounted += 1;
    }
    assert!(mounted > 20, "only {mounted} routes answered");

    let page = fx.send(&fx.alice, "GET", "/login", &[]);
    assert!(
        !page
            .header("content-security-policy")
            .unwrap_or_default()
            .contains("sandbox"),
        "Stube's own pages keep their policy"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn head_reports_the_blob_without_a_body() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let bytes = content(2048);
    let hash = fx.seed(&note, &bytes).await;

    let reply = fx.send(
        &fx.alice,
        "HEAD",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[],
    );

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.body.len(), 0, "{}", reply.text());
    assert_eq!(reply.header("content-length"), Some("2048"));
    assert_eq!(reply.header("etag"), Some(format!("\"{hash}\"").as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn get_blob_without_view_on_via_is_404_identical_to_unknown_hash() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"secret").await;

    let denied = fx.send(
        &fx.bob,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[],
    );
    let unknown = fx.send(
        &fx.bob,
        "GET",
        &format!("/api/v1/blobs/{}?via={note}", "ab".repeat(32)),
        &[],
    );

    assert_eq!(denied.status, 404, "{}", denied.text());
    assert_eq!(
        denied.header("content-type"),
        unknown.header("content-type")
    );
    assert_eq!(denied.body, unknown.body);
    assert!(denied.text().contains("urn:stube:problem:not-found"));
    assert_eq!(denied.header("content-range"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn claim_alone_does_not_allow_read() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"claimed").await;
    // Alice holds a claim on the blob; the note does not reference another hash.
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.blob_claims (household_id, hash, account_id, expires_at) \
         VALUES ($1, decode($2, 'hex'), $3, now() + interval '1 day')",
    )
    .bind(fx.household)
    .bind(&hash)
    .bind(fx.alice.0)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={}", Fixture::note()),
        &[],
    );

    assert_eq!(reply.status, 404, "{}", reply.text());
    assert!(reply.text().contains("urn:stube:problem:not-found"));
}

#[tokio::test(flavor = "multi_thread")]
async fn via_of_disabled_module_is_404() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"bytes").await;
    let ghost = GlobalId::from_parts("ghost", "thing", Uuid::now_v7()).unwrap();

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={ghost}"),
        &[],
    );

    assert_eq!(reply.status, 404, "{}", reply.text());
    assert!(reply.text().contains("urn:stube:problem:not-found"));
}

#[tokio::test(flavor = "multi_thread")]
async fn range_request_returns_206_with_content_range() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let bytes = content(5000);
    let hash = fx.seed(&note, &bytes).await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[("Range", "bytes=1000-1999".to_owned())],
    );

    assert_eq!(reply.status, 206, "{}", reply.text());
    assert_eq!(reply.header("content-range"), Some("bytes 1000-1999/5000"));
    assert_eq!(reply.header("content-length"), Some("1000"));
    assert_eq!(reply.body, bytes[1000..2000]);
}

#[tokio::test(flavor = "multi_thread")]
async fn unsatisfiable_range_returns_416_range_not_satisfiable() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, &content(5000)).await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[("Range", "bytes=6000-".to_owned())],
    );

    assert_eq!(reply.status, 416, "{}", reply.text());
    assert_eq!(reply.header("content-range"), Some("bytes */5000"));
    assert!(
        reply
            .text()
            .contains("urn:stube:problem:blobs:range-not-satisfiable"),
        "{}",
        reply.text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn multiple_ranges_return_full_200() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let bytes = content(5000);
    let hash = fx.seed(&note, &bytes).await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[("Range", "bytes=0-1,4-5".to_owned())],
    );

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(reply.header("content-range"), None);
    assert_eq!(reply.body, bytes);
}

#[tokio::test(flavor = "multi_thread")]
async fn if_none_match_returns_304() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"cached").await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[("If-None-Match", format!("\"{hash}\""))],
    );

    assert_eq!(reply.status, 304, "{}", reply.text());
    assert_eq!(reply.body.len(), 0, "{}", reply.text());
    assert_eq!(reply.header("etag"), Some(format!("\"{hash}\"").as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn want_repr_digest_adds_sha256_repr_digest() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let bytes = b"digest me";
    let hash = fx.seed(&note, bytes).await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[("Want-Repr-Digest", "sha-256=10".to_owned())],
    );

    let digest = base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(bytes));
    assert_eq!(reply.status, 200, "{}", reply.text());
    assert_eq!(
        reply.header("repr-digest"),
        Some(format!("sha-256=:{digest}:").as_str())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn reading_corrupt_blob_returns_500_blob_corrupted() {
    let fx = Fixture::new().await;
    let note = Fixture::note();
    let hash = fx.seed(&note, b"altered on disk").await;
    fx.set_state(&hash, "corrupt").await;

    let reply = fx.send(
        &fx.alice,
        "GET",
        &format!("/api/v1/blobs/{hash}?via={note}"),
        &[],
    );

    assert_eq!(reply.status, 500, "{}", reply.text());
    assert!(
        reply
            .text()
            .contains("urn:stube:problem:blobs:blob-corrupted"),
        "{}",
        reply.text()
    );
}

/// A claim expiry three hours out, on a whole second so Postgres keeps it exactly.
fn in_three_hours() -> time::OffsetDateTime {
    let now = time::OffsetDateTime::now_utc();
    time::OffsetDateTime::from_unix_timestamp(now.unix_timestamp() + 3 * 3600).unwrap()
}

/// The JSON body of a check for `hashes`.
fn check_body(hashes: &[&str]) -> String {
    serde_json::json!({ "hashes": hashes }).to_string()
}

/// The `present` entries of a check response, as `(blake3, expires_at)`.
fn present(reply: &Reply) -> Vec<(String, String)> {
    let doc: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    doc["present"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["blake3"].as_str().unwrap().to_owned(),
                entry["expires_at"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// The `absent` entries of a check response.
fn absent(reply: &Reply) -> Vec<String> {
    let doc: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    doc["absent"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry.as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn check_reports_present_only_for_own_refs_or_claims() {
    let fx = Fixture::new().await;
    let referenced = fx.seed(&Fixture::note(), b"mine").await;
    let claimed = fx.seed_unreferenced(fx.household, b"claimed only").await;
    let expiry = in_three_hours();
    fx.claim(&claimed, expiry).await;
    let unknown = "ab".repeat(32);

    let reply = fx.send_json(
        &fx.alice,
        "/api/v1/blobs/check",
        &check_body(&[&referenced, &claimed, &unknown]),
        &[],
    );

    assert_eq!(reply.status, 200, "{}", reply.text());
    let present = present(&reply);
    assert_eq!(present.len(), 2, "{}", reply.text());
    assert_eq!(present[0].0, referenced);
    assert_eq!(present[1].0, claimed);
    // The claim-only blob keeps the expiry it had, the reference gets a fresh one.
    assert_eq!(
        present[1].1,
        expiry
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap()
    );
    assert_ne!(present[0].1, present[1].1);
    assert_eq!(absent(&reply), [unknown]);
}

#[tokio::test(flavor = "multi_thread")]
async fn check_reports_shared_but_unreferenced_hash_absent() {
    let fx = Fixture::new().await;
    let hash = fx.seed(&Fixture::note(), b"alice's").await;

    // Bob may not see that alice's account holds the blob.
    let reply = fx.send_json(&fx.bob, "/api/v1/blobs/check", &check_body(&[&hash]), &[]);

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(present(&reply).is_empty(), "{}", reply.text());
    assert_eq!(absent(&reply), [hash]);
}

#[tokio::test(flavor = "multi_thread")]
async fn check_reports_other_households_hash_absent() {
    let fx = Fixture::new().await;
    let other = stube_db::households::Households::new(fx.db.db().clone())
        .create("Other")
        .await
        .unwrap()
        .id;
    let hash = fx
        .seed_in(other, AccountId::new(), &Fixture::note(), b"elsewhere")
        .await;

    let reply = fx.send_json(&fx.alice, "/api/v1/blobs/check", &check_body(&[&hash]), &[]);

    assert_eq!(reply.status, 200, "{}", reply.text());
    assert!(present(&reply).is_empty(), "{}", reply.text());
    assert_eq!(absent(&reply), [hash]);
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_check_does_not_extend_claim_on_unreferenced_blob() {
    let fx = Fixture::new().await;
    let claimed = fx.seed_unreferenced(fx.household, b"claimed only").await;
    let expiry = in_three_hours();
    fx.claim(&claimed, expiry).await;

    for _ in 0..2 {
        let reply = fx.send_json(
            &fx.alice,
            "/api/v1/blobs/check",
            &check_body(&[&claimed]),
            &[],
        );
        assert_eq!(reply.status, 200, "{}", reply.text());
        assert_eq!(
            present(&reply),
            [(
                claimed.clone(),
                expiry
                    .format(&time::format_description::well_known::Rfc3339)
                    .unwrap()
            )]
        );
    }
    assert_eq!(fx.claim_expiry(&claimed).await, Some(expiry));
}

#[tokio::test(flavor = "multi_thread")]
async fn check_with_1001_hashes_is_400_validation() {
    let fx = Fixture::new().await;
    let hashes: Vec<String> = (0..1001).map(|_| "ab".repeat(32)).collect();
    let body = serde_json::json!({ "hashes": hashes }).to_string();

    let reply = fx.send_json(&fx.alice, "/api/v1/blobs/check", &body, &[]);

    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(
        reply.text().contains("urn:stube:problem:validation"),
        "{}",
        reply.text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn check_retried_with_same_idempotency_key_replays_without_extending_claims() {
    let fx = Fixture::new().await;
    let hash = fx.seed(&Fixture::note(), b"retry me").await;
    let body = check_body(&[&hash]);

    let first = fx.send_json(
        &fx.alice,
        "/api/v1/blobs/check",
        &body,
        &[("Idempotency-Key", "\"check-1\"".to_owned())],
    );
    assert_eq!(first.status, 200, "{}", first.text());
    let expiry = fx.claim_expiry(&hash).await.unwrap();

    let second = fx.send_json(
        &fx.alice,
        "/api/v1/blobs/check",
        &body,
        &[("Idempotency-Key", "\"check-1\"".to_owned())],
    );

    assert_eq!(second.status, 200, "{}", second.text());
    assert_eq!(second.body, first.body, "the replayed answer differs");
    assert_eq!(fx.claim_expiry(&hash).await, Some(expiry));
}

impl Fixture {
    /// The number of upload rows the instance sees.
    async fn upload_count(&self) -> i64 {
        let mut tx = self.db.db().instance_tx().await.unwrap();
        let count: i64 = stube_sdk::db::sqlx::query_scalar("SELECT count(*) FROM core.uploads")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        count
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn create_empty_upload_returns_201_location_offset_and_limit() {
    let fx = Fixture::new().await;

    let reply = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", "52428800".to_owned()),
        ],
        None,
    );

    assert_eq!(reply.status, 201, "{}", reply.text());
    let location = reply.header("location").unwrap();
    assert!(
        location.starts_with("/api/v1/uploads/"),
        "location {location}"
    );
    assert_eq!(reply.header("upload-complete"), Some("?0"));
    assert_eq!(reply.header("upload-offset"), Some("0"));
    assert_eq!(reply.header("upload-draft-interop-version"), Some("11"));
    let limit = reply.header("upload-limit").unwrap();
    assert!(limit.contains("max-age="), "limit {limit}");
    assert!(limit.contains("max-size=52428800"), "limit {limit}");
    assert_eq!(reply.body.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_upload_scope_opens_uploads_and_nothing_else() {
    let fx = Fixture::new().await;
    let key = signing_key(&fx.db, &fx.dir).await;
    let bearer = token(
        &key,
        &fx.addr,
        fx.alice.0,
        Some(fx.household),
        "core:upload",
    );
    let uploader = (fx.alice.0, bearer);

    let open = [("Upload-Complete", "?0".to_owned())];
    let created = fx.send_body(&uploader, "POST", "/api/v1/uploads", &open, None);
    assert_eq!(created.status, 201, "{}", created.text());
    let upload = created.header("location").unwrap().to_owned();
    let appended = fx.send_body(
        &uploader,
        "PATCH",
        &upload,
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "0".to_owned()),
            ("Upload-Complete", "?0".to_owned()),
        ],
        Some("half"),
    );
    assert_eq!(appended.status, 204, "{}", appended.text());
    let cancelled = fx.send(&uploader, "DELETE", &upload, &[]);
    assert_eq!(cancelled.status, 204, "{}", cancelled.text());
    let checked = fx.send_json(
        &uploader,
        "/api/v1/blobs/check",
        &check_body(&[&"ab".repeat(32)]),
        &[],
    );
    assert_eq!(checked.status, 200, "{}", checked.text());

    for (method, path, body) in [
        ("PATCH", "/api/v1/household", r#"{"name":"Mine"}"#),
        ("POST", "/api/v1/me/app-passwords", r#"{"name":"x"}"#),
        ("GET", "/api/v1/me/sessions", ""),
    ] {
        let json = [("Content-Type", "application/json".to_owned())];
        let body = (!body.is_empty()).then_some(body);
        let refused = fx.send_body(&uploader, method, path, &json, body);
        assert_eq!(refused.status, 403, "{method} {path}: {}", refused.text());
        assert!(refused.text().contains("urn:stube:problem:forbidden"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn create_without_the_upload_scope_is_403() {
    let fx = Fixture::new().await;

    let reply = fx.send_body(
        &(fx.alice.0, fx.alice_read_only.clone()),
        "POST",
        "/api/v1/uploads",
        &[("Upload-Complete", "?0".to_owned())],
        None,
    );

    assert_eq!(reply.status, 403, "{}", reply.text());
    assert!(reply.text().contains("urn:stube:problem:forbidden"));
    assert_eq!(fx.upload_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn create_without_household_is_403_household_required() {
    let fx = Fixture::new().await;

    let reply = fx.send_body(
        &(AccountId::new(), fx.root.clone()),
        "POST",
        "/api/v1/uploads",
        &[("Upload-Complete", "?0".to_owned())],
        None,
    );

    assert_eq!(reply.status, 403, "{}", reply.text());
    assert!(
        reply
            .text()
            .contains("urn:stube:problem:household-required"),
        "{}",
        reply.text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn create_retried_with_same_idempotency_key_returns_same_location() {
    let fx = Fixture::new().await;
    let headers = [
        ("Upload-Complete", "?0".to_owned()),
        ("Upload-Length", "10".to_owned()),
        ("Idempotency-Key", "\"create-1\"".to_owned()),
    ];

    let first = fx.send_body(&fx.alice, "POST", "/api/v1/uploads", &headers, None);
    let second = fx.send_body(&fx.alice, "POST", "/api/v1/uploads", &headers, None);

    assert_eq!(first.status, 201, "{}", first.text());
    assert_eq!(second.status, 201, "{}", second.text());
    assert_eq!(first.header("location"), second.header("location"));
    assert_eq!(first.header("upload-offset"), Some("0"));
    assert_eq!(fx.upload_count().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn create_complete_upload_returns_blob_result_without_repr_digest() {
    let fx = Fixture::new().await;
    let content = b"a small photo";
    let body = String::from_utf8(content.to_vec()).unwrap();

    let reply = fx.send_json(
        &fx.alice,
        "/api/v1/uploads",
        &body,
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "image/jpeg".to_owned()),
        ],
    );

    assert_eq!(reply.status, 201, "{}", reply.text());
    assert_eq!(reply.header("upload-complete"), Some("?1"));
    assert_eq!(reply.header("repr-digest"), None);
    let doc: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(doc["blake3"], blake3::hash(content).to_hex().to_string());
    assert_eq!(
        doc["sha256"],
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(content))
    );
    assert_eq!(doc["size"], content.len());
    assert_eq!(doc["media_type"], "image/jpeg");
    assert!(doc["claim_expires_at"].is_string());
    assert!(doc["upload_id"].is_string());
    assert!(reply.header("stube-blake3").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn completed_single_request_retry_replays_completion() {
    let fx = Fixture::new().await;
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", "5".to_owned()),
        ("Idempotency-Key", "\"single-1\"".to_owned()),
    ];

    let first = fx.send_json(&fx.alice, "/api/v1/uploads", "hello", &headers);
    let second = fx.send_json(&fx.alice, "/api/v1/uploads", "hello", &headers);

    assert_eq!(first.status, 201, "{}", first.text());
    assert_eq!(second.status, 201, "{}", second.text());
    // `last_response` is jsonb, so key order may differ; the answer is the same.
    let first: serde_json::Value = serde_json::from_slice(&first.body).unwrap();
    let second: serde_json::Value = serde_json::from_slice(&second.body).unwrap();
    assert_eq!(second, first);
    assert_eq!(fx.upload_count().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reused_creation_key_with_another_fingerprint_is_422() {
    let fx = Fixture::new().await;
    let create = |complete: &str, length: &str| {
        [
            ("Upload-Complete", complete.to_owned()),
            ("Upload-Length", length.to_owned()),
            ("Idempotency-Key", "\"shared-key\"".to_owned()),
        ]
    };

    let first = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &create("?0", "1048576"),
        None,
    );
    let reused = fx.send_json(&fx.alice, "/api/v1/uploads", "hello", &create("?1", "5"));

    assert_eq!(first.status, 201, "{}", first.text());
    assert_eq!(reused.status, 422, "{}", reused.text());
    assert!(
        reused
            .text()
            .contains("urn:stube:problem:idempotency-key-reused"),
        "{}",
        reused.text()
    );
    // The reused request wrote nothing: one upload row, and no blob for its body.
    assert_eq!(fx.upload_count().await, 1);
    let mut tx = fx.db.db().instance_tx().await.unwrap();
    let blobs: i64 = stube_sdk::db::sqlx::query_scalar("SELECT count(*) FROM core.blobs")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(blobs, 0);
}

impl Fixture {
    /// The upload id in a creation reply's `Location`.
    fn created_id(reply: &Reply) -> String {
        reply
            .header("location")
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap()
            .to_owned()
    }

    /// The household's reserved bytes across both quota levels.
    async fn reserved_bytes(&self) -> i64 {
        let mut tx = household_tx(&self.db, self.household).await;
        let reserved: i64 = stube_sdk::db::sqlx::query_scalar(
            "SELECT coalesce(sum(reserved_bytes), 0)::bigint FROM core.storage_usage",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        reserved
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn head_reports_durable_offset_and_no_store() {
    let fx = Fixture::new().await;
    let created = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", "100".to_owned()),
        ],
        None,
    );
    assert_eq!(created.status, 201, "{}", created.text());
    let id = Fixture::created_id(&created);

    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(head.status, 204, "{}", head.text());
    assert_eq!(head.header("upload-offset"), Some("0"));
    assert_eq!(head.header("upload-complete"), Some("?0"));
    assert_eq!(head.header("upload-length"), Some("100"));
    assert_eq!(head.header("cache-control"), Some("no-store"));
    assert!(head.header("upload-limit").unwrap().contains("max-age="));
    assert_eq!(head.header("upload-draft-interop-version"), Some("11"));
}

#[tokio::test(flavor = "multi_thread")]
async fn head_by_other_account_is_404() {
    let fx = Fixture::new().await;
    let created = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[("Upload-Complete", "?0".to_owned())],
        None,
    );
    let id = Fixture::created_id(&created);

    let head = fx.send(&fx.bob, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);

    // `HEAD` answers without a body; the problem type is still the content type.
    assert_eq!(head.status, 404);
    assert_eq!(
        head.header("content-type"),
        Some("application/problem+json")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn create_over_max_size_is_413() {
    let fx = Fixture::new().await;

    let reply = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", (1u64 << 62).to_string()),
        ],
        None,
    );

    assert_eq!(reply.status, 413, "{}", reply.text());
    assert_eq!(fx.upload_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn create_complete_with_mismatched_length_is_400_with_upload_complete_false() {
    let fx = Fixture::new().await;

    let reply = fx.send_json(
        &fx.alice,
        "/api/v1/uploads",
        "hello",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", "100".to_owned()),
        ],
    );

    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(reply.text().contains("inconsistent-upload-length"));
    assert_eq!(reply.header("upload-complete"), Some("?0"));
    let mut tx = fx.db.db().instance_tx().await.unwrap();
    let blobs: i64 = stube_sdk::db::sqlx::query_scalar("SELECT count(*) FROM core.blobs")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(blobs, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_removes_staging_releases_reservation_and_then_404() {
    let fx = Fixture::new().await;
    let created = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", "100".to_owned()),
        ],
        None,
    );
    let id = Fixture::created_id(&created);
    assert_eq!(fx.reserved_bytes().await, 200, "household and account");
    let staging = fx
        .dir
        .path()
        .join("data/staging")
        .join(fx.household.uuid().to_string())
        .join(format!("{id}.part"));
    std::fs::create_dir_all(staging.parent().unwrap()).unwrap();
    std::fs::write(&staging, b"partial").unwrap();

    let cancelled = fx.send(&fx.alice, "DELETE", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(cancelled.status, 204, "{}", cancelled.text());
    assert!(!staging.exists(), "the staging file outlived the cancel");
    assert_eq!(fx.reserved_bytes().await, 0);
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.status, 404, "{}", head.text());
}

/// A restore brings back the upload's row but not its staged bytes: the client is told the
/// upload is gone, so it starts over instead of retrying an append that cannot succeed.
#[tokio::test(flavor = "multi_thread")]
async fn an_upload_whose_staged_bytes_are_gone_is_404_and_released() {
    let fx = Fixture::new().await;
    for (first, keep) in [("HEAD", None), ("PATCH", Some(b"he".as_slice()))] {
        let created = fx.send_body(
            &fx.alice,
            "POST",
            "/api/v1/uploads",
            &[
                ("Upload-Complete", "?0".to_owned()),
                ("Upload-Length", "100".to_owned()),
            ],
            None,
        );
        let id = Fixture::created_id(&created);
        let appended = fx.patch(&id, 0, "hello", false);
        assert_eq!(appended.status, 204, "{}", appended.text());
        let staging = fx
            .dir
            .path()
            .join("data/staging")
            .join(fx.household.uuid().to_string())
            .join(format!("{id}.part"));
        match keep {
            Some(bytes) => std::fs::write(&staging, bytes).unwrap(),
            None => std::fs::remove_file(&staging).unwrap(),
        }

        let reply = if first == "HEAD" {
            fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[])
        } else {
            fx.patch(&id, 5, "world", false)
        };

        assert_eq!(reply.status, 404, "{first}: {}", reply.text());
        assert_eq!(fx.reserved_bytes().await, 0, "{first}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_by_other_account_is_404() {
    let fx = Fixture::new().await;
    let created = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[("Upload-Complete", "?0".to_owned())],
        None,
    );
    let id = Fixture::created_id(&created);

    let cancelled = fx.send(&fx.bob, "DELETE", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(cancelled.status, 404, "{}", cancelled.text());
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.status, 204, "{}", head.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn head_of_an_expired_upload_is_404() {
    let fx = Fixture::new().await;
    let created = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", "100".to_owned()),
        ],
        None,
    );
    let id = Fixture::created_id(&created);
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "UPDATE core.uploads SET last_activity_at = now() - interval '25 hours'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(head.status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn head_of_a_completed_upload_reports_its_final_length() {
    let fx = Fixture::new().await;
    let reply = fx.send_json(
        &fx.alice,
        "/api/v1/uploads",
        "hello",
        &[("Upload-Complete", "?1".to_owned())],
    );
    assert_eq!(reply.status, 201, "{}", reply.text());
    let id = Fixture::created_id(&reply);

    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(head.status, 204);
    assert_eq!(head.header("upload-complete"), Some("?1"));
    assert_eq!(head.header("upload-offset"), Some("5"));
    assert_eq!(head.header("upload-length"), Some("5"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_creation_retry_repeats_the_failure() {
    let fx = Fixture::new().await;
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", "100".to_owned()),
        ("Idempotency-Key", "\"failed-1\"".to_owned()),
    ];

    let first = fx.send_json(&fx.alice, "/api/v1/uploads", "hello", &headers);
    let retried = fx.send_json(&fx.alice, "/api/v1/uploads", "hello", &headers);

    assert_eq!(first.status, 400, "{}", first.text());
    assert_eq!(retried.status, 400, "{}", retried.text());
    assert!(retried.text().contains("inconsistent-upload-length"));
    assert_eq!(fx.upload_count().await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_quota_failed_creation_retry_repeats_the_quota_failure() {
    let fx = Fixture::new().await;
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         VALUES ($1, NULL, 5, $2)",
    )
    .bind(fx.household)
    .bind(fx.alice.0)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Idempotency-Key", "\"quota-1\"".to_owned()),
    ];

    let first = fx.send_json(&fx.alice, "/api/v1/uploads", "hello world", &headers);
    let retried = fx.send_json(&fx.alice, "/api/v1/uploads", "hello world", &headers);

    assert_eq!(first.status, 507, "{}", first.text());
    assert_eq!(retried.status, 507, "{}", retried.text());
    assert!(
        retried
            .text()
            .contains("urn:stube:problem:insufficient-storage"),
        "{}",
        retried.text()
    );
    assert_eq!(fx.upload_count().await, 1);
}

impl Fixture {
    /// Creates an empty upload of `length` bytes (or unknown), returning its id.
    fn open_upload(&self, length: Option<usize>) -> String {
        let mut headers = vec![("Upload-Complete", "?0".to_owned())];
        if let Some(length) = length {
            headers.push(("Upload-Length", length.to_string()));
        }
        let reply = self.send_body(&self.alice, "POST", "/api/v1/uploads", &headers, None);
        assert_eq!(reply.status, 201, "{}", reply.text());
        Fixture::created_id(&reply)
    }

    /// One append at `offset`, optionally completing.
    fn patch(&self, id: &str, offset: usize, body: &str, complete: bool) -> Reply {
        let mut headers = vec![
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", offset.to_string()),
        ];
        if complete {
            headers.push(("Upload-Complete", "?1".to_owned()));
        }
        self.send_body(
            &self.alice,
            "PATCH",
            &format!("/api/v1/uploads/{id}"),
            &headers,
            Some(body),
        )
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn append_advances_offset() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(11));

    let first = fx.patch(&id, 0, "hello ", false);
    assert_eq!(first.status, 204, "{}", first.text());
    assert_eq!(first.header("upload-offset"), Some("6"));
    assert_eq!(first.header("upload-complete"), Some("?0"));

    let second = fx.patch(&id, 6, "world", true);
    assert_eq!(second.status, 201, "{}", second.text());
    let doc: serde_json::Value = serde_json::from_slice(&second.body).unwrap();
    assert_eq!(
        doc["blake3"],
        blake3::hash(b"hello world").to_hex().to_string()
    );
    assert_eq!(doc["size"], 11);
}

#[tokio::test(flavor = "multi_thread")]
async fn append_with_wrong_offset_is_409_with_expected_and_provided_offset() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(11));

    let reply = fx.patch(&id, 5, "hello", false);

    assert_eq!(reply.status, 409, "{}", reply.text());
    let doc: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(
        doc["type"],
        "https://iana.org/assignments/http-problem-types#mismatching-upload-offset"
    );
    assert_eq!(doc["expected-offset"], 0);
    assert_eq!(doc["provided-offset"], 5);
    // The upload still starts where it did.
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.header("upload-offset"), Some("0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn append_with_wrong_media_type_is_415() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(5));

    let reply = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/octet-stream".to_owned()),
            ("Upload-Offset", "0".to_owned()),
        ],
        Some("hello"),
    );

    assert_eq!(reply.status, 415, "{}", reply.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn append_past_declared_length_is_400_with_upload_complete_false() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(3));

    let reply = fx.patch(&id, 0, "hello", false);

    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(reply.text().contains("inconsistent-upload-length"));
    assert_eq!(reply.header("upload-complete"), Some("?0"));
    // Nothing was acknowledged: HEAD still reports zero and a clean append completes.
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.header("upload-offset"), Some("0"));
    let done = fx.patch(&id, 0, "abc", true);
    assert_eq!(done.status, 201, "{}", done.text());
    let doc: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    assert_eq!(doc["blake3"], blake3::hash(b"abc").to_hex().to_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn staged_bytes_beyond_recorded_offset_are_truncated_on_next_access() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(11));
    let staging = fx
        .dir
        .path()
        .join("data/staging")
        .join(fx.household.uuid().to_string())
        .join(format!("{id}.part"));
    std::fs::create_dir_all(staging.parent().unwrap()).unwrap();
    // A stale tail longer than the new body: without truncation the hash would differ.
    std::fs::write(&staging, b"garbage that is much longer than the body").unwrap();

    let done = fx.patch(&id, 0, "hello world", true);

    assert_eq!(done.status, 201, "{}", done.text());
    let doc: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    assert_eq!(
        doc["blake3"],
        blake3::hash(b"hello world").to_hex().to_string()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_resumed_after_restart_has_correct_blake3() {
    let mut fx = Fixture::new().await;
    let id = fx.open_upload(None);

    let first = fx.patch(&id, 0, "hello ", false);
    assert_eq!(first.status, 204, "{}", first.text());

    // A new server on the same database and data directory resumes at the acknowledged
    // offset and completes with the right digest.
    fx.restart().await;
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.status, 204);
    assert_eq!(head.header("upload-offset"), Some("6"));

    let done = fx.patch(&id, 6, "world", true);
    assert_eq!(done.status, 201, "{}", done.text());
    let doc: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    assert_eq!(
        doc["blake3"],
        blake3::hash(b"hello world").to_hex().to_string()
    );
    assert_eq!(doc["size"], 11);
}

#[tokio::test(flavor = "multi_thread")]
async fn append_accepts_a_body_past_the_default_rest_limit() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let body = "x".repeat(2 * 1024 * 1024);

    let done = fx.patch(&id, 0, &body, true);

    assert_eq!(done.status, 201, "{}", done.text());
    let doc: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    assert_eq!(doc["size"], 2 * 1024 * 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn concurrent_append_is_409_conflict() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let addr = fx.addr.clone();
    let token = fx.alice.1.clone();
    // A first append that sends part of its body and then waits: it holds the upload's
    // lock while the server is still reading.
    let mut slow = tokio::net::TcpStream::connect(&addr).await.unwrap();
    let head = format!(
        "PATCH /api/v1/uploads/{id} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\
         Content-Type: application/partial-upload\r\nUpload-Offset: 0\r\n\
         Content-Length: 200000\r\nAuthorization: Bearer {token}\r\n\r\n"
    );
    tokio::io::AsyncWriteExt::write_all(&mut slow, head.as_bytes())
        .await
        .unwrap();
    tokio::io::AsyncWriteExt::write_all(&mut slow, &vec![7u8; 64 * 1024])
        .await
        .unwrap();
    tokio::io::AsyncWriteExt::flush(&mut slow).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let second = fx.patch(&id, 0, "x", false);
    assert_eq!(second.status, 409, "{}", second.text());
    assert!(second.text().contains("urn:stube:problem:conflict"));

    // The first append still finishes, and its bytes are the upload's.
    tokio::io::AsyncWriteExt::write_all(&mut slow, &vec![7u8; 200_000 - 64 * 1024])
        .await
        .unwrap();
    let mut raw = Vec::new();
    tokio::io::AsyncReadExt::read_to_end(&mut slow, &mut raw)
        .await
        .unwrap();
    let reply = split_response(&raw);
    assert_eq!(reply.status, 204, "{}", reply.text());
    assert_eq!(reply.header("upload-offset"), Some("200000"));
}

/// `sha-256=:<base64>:` for `content`.
fn sha256_digest(content: &[u8]) -> String {
    format!(
        "sha-256=:{}:",
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(content))
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_with_mismatching_blake3_fails_upload_400_digest_mismatch() {
    let fx = Fixture::new().await;
    let wrong = blake3::hash(b"not the body").to_hex().to_string();

    let reply = fx.send_json(
        &fx.alice,
        "/api/v1/uploads",
        "hello",
        &[
            ("Upload-Complete", "?1".to_owned()),
            ("Stube-Blake3", wrong),
        ],
    );

    assert_eq!(reply.status, 400, "{}", reply.text());
    assert!(
        reply
            .text()
            .contains("urn:stube:problem:blobs:digest-mismatch"),
        "{}",
        reply.text()
    );
    let mut tx = fx.db.db().instance_tx().await.unwrap();
    let blobs: i64 = stube_sdk::db::sqlx::query_scalar("SELECT count(*) FROM core.blobs")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(blobs, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn content_digest_mismatch_keeps_previous_offset() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);

    let mismatched = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "0".to_owned()),
            ("Content-Digest", sha256_digest(b"not the body")),
        ],
        Some("hello"),
    );
    assert_eq!(mismatched.status, 400, "{}", mismatched.text());
    assert!(
        mismatched
            .text()
            .contains("urn:stube:problem:blobs:digest-mismatch"),
        "{}",
        mismatched.text()
    );
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.header("upload-offset"), Some("0"));

    // The same bytes with the right digest go through.
    let matching = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "0".to_owned()),
            ("Content-Digest", sha256_digest(b"hello")),
        ],
        Some("hello"),
    );
    assert_eq!(matching.status, 204, "{}", matching.text());
    assert_eq!(matching.header("upload-offset"), Some("5"));
}

#[tokio::test(flavor = "multi_thread")]
async fn unsupported_digest_algorithm_is_ignored() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(5));

    let reply = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "0".to_owned()),
            ("Content-Digest", "md5=:bm90IGEgZGlnZXN0:".to_owned()),
            ("Repr-Digest", "md5=:bm90IGEgZGlnZXN0:".to_owned()),
        ],
        Some("hello"),
    );

    assert_eq!(reply.status, 204, "{}", reply.text());
    let done = fx.patch(&id, 5, "", true);
    assert_eq!(done.status, 201, "{}", done.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn append_retried_with_same_idempotency_key_replays_without_appending() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let headers = [
        ("Content-Type", "application/partial-upload".to_owned()),
        ("Upload-Offset", "0".to_owned()),
        ("Idempotency-Key", "\"append-1\"".to_owned()),
    ];

    let first = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &headers,
        Some("hello "),
    );
    let retried = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &headers,
        Some("hello "),
    );

    assert_eq!(first.status, 204, "{}", first.text());
    assert_eq!(first.header("upload-offset"), Some("6"));
    assert_eq!(retried.status, 204, "{}", retried.text());
    assert_eq!(retried.header("upload-offset"), Some("6"));
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.header("upload-offset"), Some("6"));

    // A different request under the same key is refused.
    let reused = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "6".to_owned()),
            ("Idempotency-Key", "\"append-1\"".to_owned()),
        ],
        Some("world"),
    );
    assert_eq!(reused.status, 422, "{}", reused.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_completion_removes_the_staged_bytes() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let first = fx.patch(&id, 0, "hello", false);
    assert_eq!(first.status, 204, "{}", first.text());
    let staging = fx
        .dir
        .path()
        .join("data/staging")
        .join(fx.household.uuid().to_string())
        .join(format!("{id}.part"));
    assert!(staging.exists());

    let failed = fx.send_body(
        &fx.alice,
        "PATCH",
        &format!("/api/v1/uploads/{id}"),
        &[
            ("Content-Type", "application/partial-upload".to_owned()),
            ("Upload-Offset", "5".to_owned()),
            ("Upload-Complete", "?1".to_owned()),
            (
                "Stube-Blake3",
                blake3::hash(b"not the body").to_hex().to_string(),
            ),
        ],
        Some(""),
    );

    assert_eq!(failed.status, 400, "{}", failed.text());
    assert!(
        failed
            .text()
            .contains("urn:stube:problem:blobs:digest-mismatch"),
        "{}",
        failed.text()
    );
    assert!(!staging.exists(), "the staged bytes outlived the failure");
}

#[tokio::test(flavor = "multi_thread")]
async fn repeat_completion_replays_201() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let done = fx.patch(&id, 0, "hello", true);
    assert_eq!(done.status, 201, "{}", done.text());
    let body: serde_json::Value = serde_json::from_slice(&done.body).unwrap();

    // The client lost the response and asks again at the final offset.
    let again = fx.patch(&id, 5, "", true);

    assert_eq!(again.status, 201, "{}", again.text());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&again.body).unwrap(),
        body
    );
    assert_eq!(again.header("upload-complete"), Some("?1"));
}

/// The `claim_expires_at` of a completion, parsed as RFC 3339.
fn completion_claim(doc: &serde_json::Value) -> time::OffsetDateTime {
    assert!(
        doc["claim_expires_at"].is_string(),
        "claim_expires_at is not a string: {doc}"
    );
    let text = doc["claim_expires_at"].as_str().unwrap();
    time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
        .map_err(|error| format!("{text}: {error}"))
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn append_completion_and_its_replay_match_the_completion_schema() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);

    let done = fx.patch(&id, 0, "hello", true);

    assert_eq!(done.status, 201, "{}", done.text());
    let doc: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    for key in ["upload_id", "blake3", "sha256", "size", "media_type"] {
        assert!(doc.get(key).is_some(), "{key} missing: {doc}");
    }
    assert_eq!(doc["upload_id"], id);
    assert_eq!(doc["size"], 5);
    // The claim is the one `check` reports for the blob the upload produced.
    let hash = doc["blake3"].as_str().unwrap();
    let checked = fx.send_json(&fx.alice, "/api/v1/blobs/check", &check_body(&[hash]), &[]);
    let (_, expires_at) = present(&checked).remove(0);
    let expected =
        time::OffsetDateTime::parse(&expires_at, &time::format_description::well_known::Rfc3339)
            .unwrap();
    assert_eq!(completion_claim(&doc), expected, "{doc}");

    // The client lost the response and asks again at the final offset.
    let again = fx.patch(&id, 5, "", true);

    assert_eq!(again.status, 201, "{}", again.text());
    assert_eq!(again.body, done.body, "{}", again.text());
    assert_eq!(
        completion_claim(&serde_json::from_slice(&again.body).unwrap()),
        expected
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_completion_stored_in_the_legacy_array_form_replays_as_rfc_3339() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let done = fx.patch(&id, 0, "hello", true);
    assert_eq!(done.status, 201, "{}", done.text());
    // What an earlier server stored: the claim expiry in time's compact tuple form.
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "UPDATE core.uploads SET last_response = jsonb_set(last_response, \
         '{claim_expires_at}', '[2026,348,14,51,15,481361000,0,0,0]'::jsonb)",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let again = fx.patch(&id, 5, "", true);

    assert_eq!(again.status, 201, "{}", again.text());
    let doc: serde_json::Value = serde_json::from_slice(&again.body).unwrap();
    assert_eq!(
        doc["claim_expires_at"], "2026-12-14T14:51:15.481361Z",
        "{doc}"
    );
    assert_eq!(doc["blake3"], blake3::hash(b"hello").to_hex().to_string());
}

impl Fixture {
    /// Creates an empty upload with the idempotency key `key`, completes it with `content`
    /// and returns its id, the completing answer and the creation's headers for a retry.
    fn created_and_completed(
        &self,
        key: &str,
        content: &str,
    ) -> (String, Reply, Vec<(&'static str, String)>) {
        let headers = vec![
            ("Upload-Complete", "?0".to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        let created = self.send_body(&self.alice, "POST", "/api/v1/uploads", &headers, None);
        assert_eq!(created.status, 201, "{}", created.text());
        let id = Fixture::created_id(&created);
        let done = self.patch(&id, 0, content, true);
        assert_eq!(done.status, 201, "{}", done.text());
        (id, done, headers)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_replay_of_a_completed_upload_returns_the_stored_bytes() {
    let fx = Fixture::new().await;
    let (_, done, headers) = fx.created_and_completed("replay-bytes", "hello");

    let replay = fx.send_body(&fx.alice, "POST", "/api/v1/uploads", &headers, None);

    assert_eq!(replay.status, 201, "{}", replay.text());
    assert_eq!(replay.header("upload-complete"), Some("?1"));
    assert_eq!(replay.body, done.body, "{}", replay.text());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_replay_of_a_legacy_completion_answers_rfc_3339() {
    let fx = Fixture::new().await;
    let (_, done, headers) = fx.created_and_completed("replay-legacy", "hello");
    let done: serde_json::Value = serde_json::from_slice(&done.body).unwrap();
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "UPDATE core.uploads SET last_response = jsonb_set(last_response, \
         '{claim_expires_at}', '[2026,348,14,51,15,481361000,0,0,0]'::jsonb)",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let replay = fx.send_body(&fx.alice, "POST", "/api/v1/uploads", &headers, None);

    assert_eq!(replay.status, 201, "{}", replay.text());
    let doc: serde_json::Value = serde_json::from_slice(&replay.body).unwrap();
    for key in ["upload_id", "blake3", "sha256", "size", "media_type"] {
        assert_eq!(doc[key], done[key], "{key}: {doc}");
    }
    assert_eq!(
        doc["claim_expires_at"], "2026-12-14T14:51:15.481361Z",
        "{doc}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn append_after_completion_is_409_upload_completed() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let done = fx.patch(&id, 0, "hello", true);
    assert_eq!(done.status, 201, "{}", done.text());

    let appended = fx.patch(&id, 5, "more", false);

    assert_eq!(appended.status, 409, "{}", appended.text());
    assert!(
        appended
            .text()
            .contains("urn:stube:problem:blobs:upload-completed"),
        "{}",
        appended.text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn head_during_committing_reports_incomplete() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(Some(5));
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query("UPDATE core.uploads SET state = 'committing'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);

    assert_eq!(head.status, 204);
    assert_eq!(head.header("upload-complete"), Some("?0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn create_over_household_quota_is_507_scope_household() {
    let fx = Fixture::new().await;
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         VALUES ($1, NULL, 5, $2)",
    )
    .bind(fx.household)
    .bind(fx.alice.0)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let reply = fx.send_body(
        &fx.alice,
        "POST",
        "/api/v1/uploads",
        &[
            ("Upload-Complete", "?0".to_owned()),
            ("Upload-Length", "10".to_owned()),
        ],
        None,
    );

    assert_eq!(reply.status, 507, "{}", reply.text());
    let doc: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
    assert_eq!(doc["scope"], "household");
    assert_eq!(fx.upload_count().await, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn append_over_account_quota_is_507_and_offset_unchanged() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let mut tx = household_tx(&fx.db, fx.household).await;
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.storage_quotas (household_id, account_id, limit_bytes, updated_by) \
         VALUES ($1, $2, 5, $2)",
    )
    .bind(fx.household)
    .bind(fx.alice.0)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let appended = fx.patch(&id, 0, "more than five", false);

    assert_eq!(appended.status, 507, "{}", appended.text());
    let doc: serde_json::Value = serde_json::from_slice(&appended.body).unwrap();
    assert_eq!(doc["scope"], "account");
    let head = fx.send(&fx.alice, "HEAD", &format!("/api/v1/uploads/{id}"), &[]);
    assert_eq!(head.header("upload-offset"), Some("0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn completion_writes_upload_completed_outbox_event() {
    let fx = Fixture::new().await;
    let id = fx.open_upload(None);
    let done = fx.patch(&id, 0, "hello", true);
    assert_eq!(done.status, 201, "{}", done.text());

    let mut tx = fx.db.db().instance_tx().await.unwrap();
    let (subject, data): (String, serde_json::Value) = stube_sdk::db::sqlx::query_as(
        "SELECT subject, envelope->'data' FROM core.events \
         WHERE type = 'dev.stube.core.upload.completed'",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(subject, format!("stube:core:upload:{id}"));
    assert_eq!(data["blake3"], blake3::hash(b"hello").to_hex().to_string());
    assert_eq!(data["size"], 5);
}
