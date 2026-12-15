//! A household's first `WebDAV` uploads are eventually extracted and queued for derivation
//! without a second PUT, through the live `file.created` delivery.
//!
//! The PUTs wait until every Photos snapshot backfill lane has finished on the empty
//! household, so the `photos.files` snapshot cannot carry the files and a lost live event
//! would leave them without an asset. The claim is eventual extraction plus a derive
//! enqueue: not zero retries, finished thumbnails, `ready` assets or a visible Library (the
//! media tools are inert stubs, so derivation never runs).
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::Value;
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

const SNAPSHOT_LANE: &str = "photos.files";
const LIVE_LANE: &str = "photos.files.live";
const DEADLINE: Duration = Duration::from_secs(60);
/// Flat files in the home folder, named after the original household that lost one, with
/// the EXIF capture month each carries. No share grants exist when they are uploaded.
const FILES: [(&str, usize); 4] = [
    ("shared-july", 7),
    ("shared-june", 6),
    ("private-may", 5),
    ("albumonly-april", 4),
];

fn iterations() -> usize {
    std::env::var("STUBE_FIRST_UPLOAD_ITERATIONS")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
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

/// One JSON object per uploaded file: its `file.created` events, asset row and Photos jobs
/// with their attempts and errors. Both the assertions and the failure dump read it.
const FILES_SQL: &str = "SELECT coalesce(jsonb_agg(jsonb_build_object( \
    'name', n.name, \
    'events', (SELECT coalesce(jsonb_agg(jsonb_build_object('position', e.position, \
        'household_position', e.household_position, \
        'content_version', (e.envelope->'data'->>'content_version')::bigint, \
        'subject_version', e.envelope->>'subjectversion') ORDER BY e.seq), '[]') \
      FROM core.events e WHERE e.household_id = n.household_id \
        AND e.type = 'dev.stube.files.file.created' AND e.subject LIKE '%' || n.id::text), \
    'asset', (SELECT jsonb_build_object('id', a.id, 'state', a.state, \
        'error_code', a.error_code, 'content_version', a.content_version) \
      FROM m_photos.assets a WHERE a.household_id = n.household_id AND a.file_id = n.id), \
    'jobs', (SELECT coalesce(jsonb_agg(jsonb_build_object('kind', j.kind, 'state', j.state, \
        'attempt', j.attempt, 'error_code', j.error_code, 'dedup_key', j.dedup_key, \
        'content_version', (j.payload->>'content_version')::bigint, 'run_at', j.run_at) \
        ORDER BY j.created_at), '[]') \
      FROM core.jobs j JOIN m_photos.assets a ON a.id::text = j.payload->>'asset' \
      WHERE j.household_id = n.household_id AND a.file_id = n.id \
        AND j.kind IN ('photos.extract', 'photos.derive'))) ORDER BY n.name), '[]') \
  FROM m_files.nodes n WHERE n.household_id = $1 AND n.kind = 'file'";

/// The household's Photos lanes. `position` and `target` are instance-wide
/// `core.events.position` values, not `household_position`: stube-jobs `route_batch` seeds
/// a lane at `position - 1` of its first matching event, and `backfill::start` snapshots at
/// the household's `max(position)`.
const LANES_SQL: &str = "SELECT coalesce(jsonb_agg(jsonb_build_object( \
    'subscriber', subscriber, 'position', position, 'target', target, 'attempt', attempt, \
    'error_code', error_code, 'backfill_state', backfill_state) ORDER BY subscriber), '[]') \
  FROM core.event_lanes WHERE household_id = $1 AND subscriber LIKE 'photos%'";

/// The files and lanes as of now.
async fn observe(admin: &mut PgConnection, household: HouseholdId) -> (Value, Value) {
    let mut read = async |sql| {
        sqlx::query_scalar::<_, Value>(sql)
            .bind(household)
            .fetch_one(&mut *admin)
            .await
            .unwrap()
    };
    (read(FILES_SQL).await, read(LANES_SQL).await)
}

/// Polls until `done` holds for the observation or `limit` passes; returns the last one.
async fn poll(
    admin: &mut PgConnection,
    household: HouseholdId,
    limit: Duration,
    done: impl Fn(&Value, &Value) -> bool,
) -> (Value, Value) {
    let started = Instant::now();
    loop {
        let (files, lanes) = observe(admin, household).await;
        if done(&files, &lanes) || started.elapsed() >= limit {
            return (files, lanes);
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// The snapshot lane exists and no Photos lane is still backfilling.
fn backfill_finished(lanes: &Value) -> bool {
    let lanes = lanes.as_array().unwrap();
    lanes.iter().any(|lane| lane["subscriber"] == SNAPSHOT_LANE)
        && lanes.iter().all(|lane| lane["backfill_state"] == "none")
}

/// What is still wrong; empty once every file was extracted and queued for derivation at the
/// content version its `file.created` event announced, and the live lane passed those events.
fn problems(files: &Value, lanes: &Value) -> Vec<String> {
    let files = files.as_array().unwrap();
    let mut problems = Vec::new();
    if files.len() != FILES.len() {
        problems.push(format!(
            "{} files exist, expected {}",
            files.len(),
            FILES.len()
        ));
    }
    let mut last_event = 0;
    for file in files {
        let name = &file["name"];
        let [event] = file["events"].as_array().unwrap().as_slice() else {
            problems.push(format!("{name}: expected one file.created event"));
            continue;
        };
        let (Some(position), false) = (
            event["position"].as_i64(),
            event["household_position"].is_null(),
        ) else {
            problems.push(format!("{name}: file.created is not sequenced"));
            continue;
        };
        last_event = last_event.max(position);
        let asset = &file["asset"];
        let Some(version) = asset["content_version"].as_i64() else {
            problems.push(format!("{name}: no asset row"));
            continue;
        };
        if event["content_version"] != asset["content_version"] {
            problems.push(format!("{name}: event and asset content_version differ"));
        }
        let key = format!("extract:{}:{version}", asset["id"].as_str().unwrap());
        let has = |kind: &str, state: Option<&str>, dedup: Option<&str>| {
            file["jobs"].as_array().unwrap().iter().any(|job| {
                job["kind"] == kind
                    && job["content_version"].as_i64() == Some(version)
                    && state.is_none_or(|state| job["state"] == state)
                    && dedup.is_none_or(|dedup| job["dedup_key"] == dedup)
            })
        };
        if !has("photos.extract", Some("succeeded"), Some(&key)) {
            problems.push(format!("{name}: no succeeded {key} job"));
        }
        if !has("photos.derive", None, None) {
            problems.push(format!(
                "{name}: no derive job at content_version {version}"
            ));
        }
    }
    let live = lanes
        .as_array()
        .unwrap()
        .iter()
        .find(|lane| lane["subscriber"] == LIVE_LANE);
    match live {
        None => problems.push(format!("no {LIVE_LANE} lane")),
        Some(lane) => {
            if lane["position"].as_i64() < Some(last_event) || lane["position"] != lane["target"] {
                problems.push(format!(
                    "{LIVE_LANE} has not passed event position {last_event}"
                ));
            }
            if !lane["error_code"].is_null() || lane["attempt"] != 0 {
                problems.push(format!("{LIVE_LANE} has an error or a pending attempt"));
            }
        }
    }
    problems
}

#[expect(
    clippy::print_stderr,
    reason = "the per-round table is read with --nocapture"
)]
async fn round(index: usize) {
    let test_db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let (running, cold) = cold_start(&test_db, &dir).await;
    let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();

    let (_, before) = poll(
        &mut admin,
        cold.household,
        Duration::from_secs(30),
        |_, lanes| backfill_finished(lanes),
    )
    .await;
    assert!(
        backfill_finished(&before),
        "the backfill never finished: {before:#}"
    );

    let (addr, basic) = (cold.addr.clone(), cold.basic.clone());
    let statuses = tokio::task::spawn_blocking(move || {
        FILES.map(|(name, month)| {
            put(
                &addr,
                &format!("/dav/files/home/{name}.jpg"),
                &basic,
                &photo(month),
            )
        })
    })
    .await
    .unwrap();
    assert_eq!(statuses, [201; 4], "the first PUTs create the files");

    let started = Instant::now();
    let (files, lanes) = poll(&mut admin, cold.household, DEADLINE, |files, lanes| {
        problems(files, lanes).is_empty()
    })
    .await;
    let remaining = problems(&files, &lanes);
    assert!(
        remaining.is_empty(),
        "a first upload was not extracted and queued for derivation within {:?} of its single \
         PUT, with the snapshot backfill finished before it.\nproblems: {remaining:#?}\n\
         lanes before the PUTs: {before:#}\nlanes now: {lanes:#}\nfiles: {files:#}",
        started.elapsed()
    );
    let positions: Vec<_> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["events"][0]["position"].clone())
        .collect();
    let live = lanes
        .as_array()
        .unwrap()
        .iter()
        .find(|lane| lane["subscriber"] == LIVE_LANE)
        .unwrap();
    eprintln!(
        "round {index}: settled in {:?}; file.created positions {positions:?}; live lane {}/{}",
        started.elapsed(),
        live["position"],
        live["target"]
    );
    admin.close().await.unwrap();
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn first_uploads_after_the_backfill_are_extracted_via_live_delivery_without_reupload() {
    for index in 0..iterations() {
        round(index).await;
    }
}
