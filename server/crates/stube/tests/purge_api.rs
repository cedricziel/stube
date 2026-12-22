//! A purge through the API of the shipped server removes what the core keeps for the
//! module: its jobs and schedules, permission tuples and share links.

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

use inprocess::{base_env, serve, sources, wait_ready};
use net::closed_port;
use stube::server;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::testing::TestDb;
use stube_identity::tokens::{jwt, keys};
use stube_sdk::db::sqlx;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{AccountId, Capability, HouseholdId, Manifest, Module};
use uuid::Uuid;

/// A module that is off until a household turns it on.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db])
    }
}

/// A new account that owns `household`.
async fn owner(db: &stube_db::Db, household: HouseholdId) -> AccountId {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', 'alice', 'Alice', now())",
    )
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'owner', now())",
    )
    .bind(household)
    .bind(account)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    account
}

/// An access token signed with the server's own key, as its token endpoint would
/// issue it.
async fn token(
    db: &stube_db::Db,
    master_key: &std::path::Path,
    addr: &str,
    account: AccountId,
    household: HouseholdId,
) -> String {
    let ring = stube_db::master_key::open_key_ring(db, master_key)
        .await
        .unwrap();
    let key = keys::SigningKeys::new(
        db.clone(),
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
        "jti": Uuid::now_v7(), "client_id": "stube-app",
        "scope": "core:read core:write core:admin",
        "hh": household.to_string(), "kind": "user", "sid": Uuid::now_v7(),
        "auth_time": now,
    });
    jwt::sign(&key, jwt::ACCESS_TYP, &claims).unwrap()
}

/// One request with `token` and, when not empty, the JSON `body`; returns the raw
/// response.
async fn send(addr: &str, method: &str, path: &str, token: &str, body: &str) -> String {
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Bearer {token}\r\n\
         Idempotency-Key: \"{method}-notes\"\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let addr = addr.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut stream = std::net::TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    })
    .await
    .unwrap()
}

async fn begin(db: &stube_db::Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

/// A tuple, a share link, a waiting job and a schedule of `module`.
async fn seed(db: &stube_db::Db, household: HouseholdId, module: &str) {
    let mut tx = begin(db, household).await;
    let object_type = format!("{module}/page");
    let object = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO core.authz_tuples \
           (id, household_id, object_type, object_id, relation, subject_type, subject_id) \
         VALUES ($1, $2, $3, $4, 'viewer', 'core/account', $5)",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(&object_type)
    .bind(object)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, expires_at, created_by) \
         VALUES ($1, $2, $3, $4, 'viewer', $5, now() + interval '1 day', $6)",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(&object_type)
    .bind(object)
    .bind(Uuid::now_v7().as_bytes().to_vec())
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, $2, 'idle', $3 || '.index', $3, '{}', 'scheduled')",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.job_schedules \
           (id, household_id, module, name, kind, payload, cron, next_run_at) \
         VALUES ($1, $2, $3, $3 || '.nightly', $3 || '.index', '{}', '0 0 1 1 *', \
                 now() + interval '1 day')",
    )
    .bind(Uuid::now_v7())
    .bind(household)
    .bind(module)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// What is left of `module`: tuples, working links, jobs and schedules.
async fn left(db: &stube_db::Db, household: HouseholdId, module: &str) -> [i64; 4] {
    let mut tx = begin(db, household).await;
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT \
           (SELECT count(*) FROM core.authz_tuples \
             WHERE household_id = $1 AND object_type = $2 || '/page'), \
           (SELECT count(*) FROM core.share_links \
             WHERE household_id = $1 AND object_type = $2 || '/page' AND revoked_at IS NULL), \
           (SELECT count(*) FROM core.jobs WHERE household_id = $1 AND module = $2), \
           (SELECT count(*) FROM core.job_schedules WHERE household_id = $1 AND module = $2)",
    )
    .bind(household)
    .bind(module)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    [counts.0, counts.1, counts.2, counts.3]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_purge_through_the_api_removes_jobs_tuples_and_share_links() {
    let test_db = TestDb::new().await.unwrap();
    let data = tempfile::tempdir().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&test_db, &addr);
    env.push(("STUBE_SERVER__PUBLIC_URL", format!("http://{addr}")));
    let config = sources(&env, &data);
    let running = serve(
        server::load(&config, vec![Box::new(Notes)]).unwrap(),
        axum::Router::new(),
    );
    wait_ready(&addr).await;
    let db = test_db.db().clone();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let account = owner(&db, household).await;
    let master_key = data.path().join("data/master.key");
    let token = token(&db, &master_key, &addr, account, household).await;
    seed(&db, household, "notes").await;
    seed(&db, household, "tasks").await;

    let module = "/api/v1/household/modules/notes";
    let off = send(&addr, "PUT", module, &token, r#"{"enabled":false}"#).await;
    assert!(off.starts_with("HTTP/1.1 200"), "{off}");
    let accepted = send(&addr, "DELETE", &format!("{module}/data"), &token, "").await;
    assert!(accepted.starts_with("HTTP/1.1 202"), "{accepted}");

    let purged = tokio::time::timeout(Duration::from_secs(60), async {
        while left(&db, household, "notes").await != [0; 4] {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    assert!(
        purged.is_ok(),
        "left of notes: {:?}",
        left(&db, household, "notes").await
    );
    assert_eq!(left(&db, household, "tasks").await, [1; 4]);
    running.shutdown().await.unwrap();
}
