//! A household's first uploads over `WebDAV` reach Photos without a re-upload.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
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
use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};
use tempfile::TempDir;

use inprocess::{serve, wait_ready};
use net::closed_port;

const DEADLINE: Duration = Duration::from_secs(60);
const MONTHS: [&str; 4] = ["July", "August", "September", "October"];

fn iterations() -> usize {
    std::env::var("STUBE_FIRST_UPLOAD_ITERATIONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
}

/// How long the instance idles between setup and the first upload.
fn idle() -> Duration {
    std::env::var("STUBE_FIRST_UPLOAD_IDLE_MS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(Duration::ZERO, Duration::from_millis)
}

/// A JPEG whose EXIF capture date is in `month` (7 for July) of 2024.
fn photo(month: usize) -> Vec<u8> {
    jpeg_with_exif(&tiff(
        vec![(tag::MAKE, TiffValue::Ascii("First upload camera".into()))],
        vec![(
            tag::DATE_TIME_ORIGINAL,
            TiffValue::Ascii(format!("2024:{month:02}:15 12:00:00")),
        )],
        Vec::new(),
    ))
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
    env.extend(photos_tools::startup_env());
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
    wait_ready(&addr).await;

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

/// Assets that exist with their extraction job finished and a derive job queued for
/// them, by file name.
async fn settled(admin: &mut PgConnection, household: HouseholdId) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT n.name FROM m_files.nodes n \
         JOIN m_photos.assets a ON a.household_id = n.household_id AND a.file_id = n.id \
         WHERE n.household_id = $1 AND n.kind = 'file' \
           AND EXISTS (SELECT 1 FROM core.jobs j WHERE j.household_id = a.household_id \
                         AND j.kind = 'photos.extract' AND j.state = 'succeeded' \
                         AND j.payload->>'asset' = a.id::text \
                         AND (j.payload->>'content_version')::bigint = a.content_version) \
           AND EXISTS (SELECT 1 FROM core.jobs d WHERE d.household_id = a.household_id \
                         AND d.kind = 'photos.derive' AND d.payload->>'asset' = a.id::text) \
         ORDER BY n.name",
    )
    .bind(household)
    .fetch_all(admin)
    .await
    .unwrap()
}

/// Everything needed to tell a lost event from a delayed job, per uploaded file.
async fn diagnostics(admin: &mut PgConnection, household: HouseholdId) -> String {
    let mut out = String::new();
    let files: Vec<(uuid::Uuid, String, i64)> = sqlx::query_as(
        "SELECT id, name, content_version FROM m_files.nodes \
         WHERE household_id = $1 AND kind = 'file' ORDER BY name",
    )
    .bind(household)
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    for (file, name, content_version) in files {
        writeln!(out, "file {name} {file} content_version={content_version}").unwrap();
        let asset: Option<(uuid::Uuid, String, Option<String>, i64)> = sqlx::query_as(
            "SELECT id, state, error_code, content_version FROM m_photos.assets \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(household)
        .bind(file)
        .fetch_optional(&mut *admin)
        .await
        .unwrap();
        writeln!(out, "  asset: {asset:?}").unwrap();
        let events: Vec<(String, Option<i64>)> = sqlx::query_as(
            "SELECT type, household_position FROM core.events \
             WHERE household_id = $1 AND subject LIKE '%' || $2 || '%' ORDER BY seq",
        )
        .bind(household)
        .bind(file.to_string())
        .fetch_all(&mut *admin)
        .await
        .unwrap();
        writeln!(out, "  events: {events:?}").unwrap();
        if let Some((asset, ..)) = asset {
            let jobs: Vec<(String, String, i32, Option<String>, String)> = sqlx::query_as(
                "SELECT kind, state::text, attempt, error_code, run_at::text FROM core.jobs \
                 WHERE household_id = $1 AND payload->>'asset' = $2 ORDER BY created_at",
            )
            .bind(household)
            .bind(asset.to_string())
            .fetch_all(&mut *admin)
            .await
            .unwrap();
            writeln!(
                out,
                "  jobs (kind, state, attempt, error, run_at): {jobs:?}"
            )
            .unwrap();
        }
    }
    let lanes: Vec<(String, i64, i64, i32, Option<String>)> = sqlx::query_as(
        "SELECT subscriber, position, target, attempt, error_code FROM core.event_lanes \
         WHERE household_id = $1 AND subscriber LIKE 'photos%' ORDER BY subscriber",
    )
    .bind(household)
    .fetch_all(&mut *admin)
    .await
    .unwrap();
    writeln!(
        out,
        "photos lanes (subscriber, position, target, attempt, error): {lanes:?}"
    )
    .unwrap();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn first_uploads_on_a_cold_instance_all_become_assets_without_reupload() {
    for round in 0..iterations() {
        let test_db = TestDb::new().await.unwrap();
        let dir = TempDir::new().unwrap();
        let (running, cold) = cold_start(&test_db, &dir).await;
        tokio::time::sleep(idle()).await;
        let addr = cold.addr.clone();
        let basic = cold.basic.clone();

        let statuses = tokio::task::spawn_blocking(move || {
            MONTHS
                .iter()
                .enumerate()
                .map(|(index, month)| {
                    put(
                        &addr,
                        &format!("/dav/files/home/{month}.jpg"),
                        &basic,
                        &photo(7 + index),
                    )
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap();
        assert_eq!(statuses, [201; 4], "round {round}: first PUTs create files");

        let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
        let started = Instant::now();
        let mut names = Vec::new();
        while started.elapsed() < DEADLINE {
            names = settled(&mut admin, cold.household).await;
            if names.len() == MONTHS.len() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        let mut expected: Vec<String> = MONTHS.iter().map(|m| format!("{m}.jpg")).collect();
        expected.sort();
        assert_eq!(
            names,
            expected,
            "round {round}: after {:?} without re-upload\n{}",
            started.elapsed(),
            diagnostics(&mut admin, cold.household).await
        );
        admin.close().await.unwrap();
        running.shutdown().await.unwrap();
    }
}
