//! A picture that Photos has processed has a preview in the core: Photos hands over the
//! `thumb` it made, with its grant for the Files file, and the core decodes nothing
//! (`shared-thumbnails` D8).
//!
//! Derivation runs for real against a stand-in sandbox runner that writes a fixture, so
//! the test needs no `vips`.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use stube::config::Sources;
use stube::server;
use stube_db::testing::TestDb;
use stube_identity::bootstrap::{Bootstrap, FirstAdmin};
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_sdk::db::sqlx::{self, Connection as _, PgConnection};
use stube_sdk::{AccountId, HouseholdId, Module};
use tempfile::TempDir;

use inprocess::serve;
use net::closed_port;

const PICTURE: &[u8] = include_bytes!("../../stube-thumbnails/testdata/gps.jpg");
const DEADLINE: Duration = Duration::from_secs(60);

fn media_tools() -> impl Iterator<Item = (String, String)> {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/photos-hand-over/runner.sh");
    [
        ("VIPS_PATH", "/usr/bin/true".to_owned()),
        ("FFMPEG_PATH", "/usr/bin/false".to_owned()),
        ("FFPROBE_PATH", "/usr/bin/false".to_owned()),
        ("SANDBOX_RUNNER_PATH", runner.display().to_string()),
    ]
    .into_iter()
    .map(|(setting, value)| (format!("STUBE_MODULES__PHOTOS__{setting}"), value))
}

/// One HTTP/1.1 PUT with Basic credentials; returns the status code.
fn put(addr: &str, path: &str, basic: &str, body: &[u8]) -> u16 {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "PUT {path} HTTP/1.1\r\nHost: {addr}\r\nAuthorization: Basic {basic}\r\n\
         Content-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    stream.write_all(body).unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .unwrap()
}

struct Cold {
    addr: String,
    household: HouseholdId,
    basic: String,
}

/// Starts a fresh instance and completes first-run setup the way `/setup` does.
async fn cold_start(test_db: &TestDb, dir: &TempDir) -> (inprocess::Running, Cold) {
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = BTreeMap::from([
        ("STUBE_DATABASE__URL".to_owned(), test_db.url().to_owned()),
        ("STUBE_SERVER__LISTEN".to_owned(), addr.clone()),
        (
            "STUBE_SERVER__PUBLIC_URL".to_owned(),
            format!("http://{addr}"),
        ),
        (
            "STUBE_OBSERVABILITY__ADMIN_ENABLED".to_owned(),
            "false".to_owned(),
        ),
        (
            "STUBE_SERVER__DATA_DIR".to_owned(),
            dir.path().join("data").display().to_string(),
        ),
    ]);
    env.extend(media_tools());
    let sources = Sources {
        config_arg: None,
        env,
        cwd: dir.path().to_path_buf(),
    };
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::default()),
    ];
    let loaded = server::load(&sources, modules).unwrap();
    let running = serve(loaded, axum::Router::new());
    running.wait_ready(&addr).await;

    let data_dir = dir.path().join("data");
    let token = std::fs::read_to_string(data_dir.join(stube_identity::bootstrap::TOKEN_FILE))
        .unwrap()
        .trim()
        .to_owned();
    let bootstrap = Bootstrap::new(
        test_db.db().clone(),
        data_dir,
        format!("http://{addr}").parse().unwrap(),
    );
    let account = bootstrap
        .complete(&token, &FirstAdmin::new("alice", "Alice", "Home"))
        .await
        .unwrap();
    let household = household_of(test_db, account).await;
    let passwords = AppPasswords::new(test_db.db().clone(), Arc::new(SystemClock));
    let created = passwords
        .create(
            account,
            household,
            &NewAppPassword {
                name: "uploader",
                scopes: &["files:read", "files:write"],
            },
        )
        .await
        .unwrap();
    let basic = base64::engine::general_purpose::STANDARD
        .encode(format!("alice:{}", created.value.as_str()));
    (
        running,
        Cold {
            addr,
            household,
            basic,
        },
    )
}

async fn household_of(test_db: &TestDb, account: AccountId) -> HouseholdId {
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let id: HouseholdId =
        sqlx::query_scalar("SELECT household_id FROM core.memberships WHERE account_id = $1")
            .bind(account.uuid())
            .fetch_one(&mut admin)
            .await
            .unwrap();
    admin.close().await.unwrap();
    id
}

#[tokio::test]
async fn a_processed_picture_has_a_preview_without_decoding() {
    let test_db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (running, cold) = cold_start(&test_db, &dir).await;

    let (addr, basic) = (cold.addr.clone(), cold.basic.clone());
    let status = tokio::task::spawn_blocking(move || {
        put(&addr, "/dav/files/home/picture.jpg", &basic, PICTURE)
    })
    .await
    .unwrap();
    assert_eq!(status, 201);

    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let previews = "SELECT n.name || ' ' || t.state FROM core.thumbnails t \
        JOIN m_files.nodes n ON n.household_id = t.household_id AND n.id = t.owner_id \
        WHERE t.household_id = $1 AND t.owner_module = 'files' AND t.source_hash = $2";
    let started = Instant::now();
    let found: Vec<String> = loop {
        let found = sqlx::query_scalar(previews)
            .bind(cold.household)
            .bind(blake3::hash(PICTURE).as_bytes().as_slice())
            .fetch_all(&mut admin)
            .await
            .unwrap();
        if !found.is_empty() || started.elapsed() >= DEADLINE {
            break found;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    let assets: Vec<String> = sqlx::query_scalar(
        "SELECT state || ' ' || coalesce(error_code, '') FROM m_photos.assets",
    )
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(found, ["picture.jpg ready"], "assets: {assets:?}");
    let renders: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind = 'core.thumbnails.render'")
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(renders, 0);
    admin.close().await.unwrap();
    running.shutdown().await.unwrap();
}
