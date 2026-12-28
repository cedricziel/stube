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
    let runner =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/photos-hand-over/runner.sh");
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

/// Starts a server over `test_db` and `dir`.
async fn start(test_db: &TestDb, dir: &TempDir) -> (inprocess::Running, String) {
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

    (running, addr)
}

/// Starts a fresh instance and completes first-run setup the way `/setup` does.
async fn cold_start(test_db: &TestDb, dir: &TempDir) -> (inprocess::Running, Cold) {
    let (running, addr) = start(test_db, dir).await;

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

/// A library with one processed picture, as `PICTURE` above.
struct Library {
    test_db: TestDb,
    dir: TempDir,
    household: HouseholdId,
    running: Option<inprocess::Running>,
    admin: PgConnection,
}

async fn processed_library() -> Library {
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
    let admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
    let mut library = Library {
        test_db,
        dir,
        household: cold.household,
        running: Some(running),
        admin,
    };
    let found = library.wait(PREVIEWS, "picture.jpg ready").await;
    assert_eq!(found, ["picture.jpg ready"]);
    library
}

/// The pictures that have a preview in the core, with its state.
const PREVIEWS: &str = "SELECT n.name || ' ' || t.state FROM core.thumbnails t \
    JOIN m_files.nodes n ON n.household_id = t.household_id AND n.id = t.owner_id \
    WHERE t.owner_module = 'files'";
/// The Photos jobs that hand a preview over, with their state.
const HANDOVERS: &str = "SELECT state::text FROM core.jobs WHERE kind = 'photos.hand-over'";
/// What Photos keeps about its pictures.
const PHOTOS_ROWS: &str = "SELECT to_jsonb(a)::text FROM m_photos.assets a \
    UNION ALL SELECT to_jsonb(d)::text FROM m_photos.derivatives d ORDER BY 1";

impl Library {
    async fn strings(&mut self, sql: &'static str) -> Vec<String> {
        sqlx::query_scalar(sql)
            .fetch_all(&mut self.admin)
            .await
            .unwrap()
    }

    /// Polls `sql` until it returns exactly `expected` or the deadline passes.
    async fn wait(&mut self, sql: &'static str, expected: &str) -> Vec<String> {
        let started = Instant::now();
        loop {
            let found = self.strings(sql).await;
            if found == [expected] || started.elapsed() >= DEADLINE {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Restarts as an upgrade from before the handover existed, after `change` to the
    /// library: no preview in the core and no lane of the handover.
    async fn restart_as_upgrade(&mut self, change: &'static str) {
        self.running.take().unwrap().shutdown().await.unwrap();
        for sql in [
            "DELETE FROM core.thumbnails",
            // Or a job of the first run would satisfy the check for this one.
            "DELETE FROM core.jobs WHERE kind = 'photos.hand-over'",
            "DELETE FROM core.event_lanes WHERE subscriber = 'photos.preview-handover'",
            "DELETE FROM core.event_subscriptions WHERE subscriber = 'photos.preview-handover'",
            change,
        ] {
            sqlx::query(sql).execute(&mut self.admin).await.unwrap();
        }
        self.running = Some(start(&self.test_db, &self.dir).await.0);
    }

    async fn stop(mut self) {
        self.running.take().unwrap().shutdown().await.unwrap();
        self.admin.close().await.unwrap();
    }
}

#[tokio::test]
async fn a_processed_picture_has_a_preview_without_decoding() {
    // The fixture waits for the preview.
    let mut library = processed_library().await;

    let source = blake3::hash(PICTURE);
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.thumbnails WHERE household_id = $1 AND source_hash = $2",
    )
    .bind(library.household)
    .bind(source.as_bytes().as_slice())
    .fetch_one(&mut library.admin)
    .await
    .unwrap();
    assert_eq!(held, 1);
    let renders = library
        .strings("SELECT state::text FROM core.jobs WHERE kind = 'core.thumbnails.render'")
        .await;
    assert_eq!(renders, Vec::<String>::new());
    library.stop().await;
}

#[tokio::test]
async fn existing_thumbs_are_handed_over_and_photos_keeps_its_rows() {
    let mut library = processed_library().await;
    let before = library.strings(PHOTOS_ROWS).await;

    library.restart_as_upgrade("SELECT 1").await;

    let found = library.wait(PREVIEWS, "picture.jpg ready").await;
    assert_eq!(found, ["picture.jpg ready"]);
    assert_eq!(library.strings(PHOTOS_ROWS).await, before);
    library.stop().await;
}

#[tokio::test]
async fn a_missing_thumb_blob_is_skipped() {
    let mut library = processed_library().await;

    library
        .restart_as_upgrade(
            "UPDATE m_photos.derivatives SET blob_hash = repeat('a', 64) WHERE variant = 'thumb'",
        )
        .await;

    let jobs = library.wait(HANDOVERS, "succeeded").await;
    assert_eq!(jobs, ["succeeded"]);
    assert_eq!(library.strings(PREVIEWS).await, Vec::<String>::new());
    library.stop().await;
}

#[tokio::test]
async fn a_stored_webp_preview_carries_no_exif_or_xmp() {
    let mut library = processed_library().await;
    let decoded = include_bytes!("data/photos-hand-over/thumb.webp");
    let clean = stube_image_size::webp::without_metadata(decoded).unwrap();
    assert!(clean.len() < decoded.len());

    let stored = library
        .strings(
            "SELECT blob_hash || ' ' || bytes FROM m_photos.derivatives \
             WHERE variant = 'thumb' AND format = 'webp'",
        )
        .await;

    assert_eq!(
        stored,
        [format!("{} {}", blake3::hash(&clean).to_hex(), clean.len())]
    );
    library.stop().await;
}
