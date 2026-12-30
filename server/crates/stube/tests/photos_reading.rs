//! An uploaded photo gets a vector in the search index: through the real server, its jobs and
//! its database, with a stand-in for `vips` and a fake photo worker.
//!
//! `STUBE_TEST_ML_URL` and `STUBE_TEST_ML_TOKEN` name a real worker with the model
//! `clip-xlmr-b32@1` instead. Then the vector must be the one the model's authors' own library
//! makes of the photo.
#![cfg(unix)]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/dav.rs"]
mod dav;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parity::Fixture;
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_ml_proto::catalog::Catalog;
use stube_ml_proto::testing::{FakeWorker, TOKEN, concept_vector, tagged};
use stube_sdk::Module;
use stube_sdk::db::sqlx;

const MODEL: &str = "clip-xlmr-b32@1";
const PHOTO: &str = "dog-lying.jpg";
const DEADLINE: Duration = Duration::from_secs(30);

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../stube-ml/tests/fixtures")
}

/// The vector of [`PHOTO`] that `stube-ml/tests/fixtures/README.md` describes.
fn reference() -> Vec<f32> {
    let golden = std::fs::read(fixtures().join("golden-vectors.json")).unwrap();
    let golden: serde_json::Value = serde_json::from_slice(&golden).unwrap();
    let vector = golden[MODEL]["images"][PHOTO].as_str().unwrap();
    vector
        .split(',')
        .map(|part| part.parse().unwrap())
        .collect()
}

async fn server(url: &str, token: &str) -> Fixture {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/photos-reading/runner.sh");
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::with_intelligence(
            stube_photos::reading::Reading::build,
        )),
    ];
    let env = [
        ("STUBE_MODULES__PHOTOS__VIPS_PATH", "/usr/bin/true"),
        ("STUBE_MODULES__PHOTOS__FFMPEG_PATH", "/usr/bin/false"),
        ("STUBE_MODULES__PHOTOS__FFPROBE_PATH", "/usr/bin/false"),
        (
            "STUBE_MODULES__PHOTOS__SANDBOX_RUNNER_PATH",
            runner.to_str().unwrap(),
        ),
        ("STUBE_MODULES__PHOTOS__ML_URL", url),
        ("STUBE_MODULES__PHOTOS__ML_TOKEN", token),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

async fn upload(f: &Fixture, photo: Vec<u8>) {
    let passwords = AppPasswords::new(f.db().clone(), Arc::new(SystemClock));
    let password = NewAppPassword {
        name: "uploader",
        scopes: &["files:read", "files:write"],
    };
    let password = passwords.create(f.account, f.home, &password).await;
    let basic = format!("parity:{}", password.unwrap().value.as_str());
    let basic = base64::engine::general_purpose::STANDARD.encode(basic);
    let addr = f.addr.clone();
    let put = move || dav::put(&addr, "/dav/files/home/photo.jpg", &basic, &photo);
    assert_eq!(tokio::task::spawn_blocking(put).await.unwrap(), 201);
}

/// The first row of `sql`, once it has one. The waits for
/// `photos.ml-kick` and `photos.ml-forget` are cut short.
async fn wait_for(admin: &sqlx::PgPool, sql: &'static str) -> String {
    let started = Instant::now();
    loop {
        for soon in [
            "UPDATE core.job_schedules SET next_run_at = now() WHERE name = 'photos.ml-kick'",
            "UPDATE core.jobs SET run_at = now() WHERE kind = 'photos.ml-forget'",
        ] {
            sqlx::query(soon).execute(admin).await.unwrap();
        }
        if let Some(found) = sqlx::query_scalar(sql).fetch_optional(admin).await.unwrap() {
            return found;
        }
        let late = started.elapsed() > DEADLINE;
        assert!(!late, "nothing found; the jobs: {:?}", jobs(admin).await);
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn jobs(admin: &sqlx::PgPool) -> Vec<(String, String, Option<String>)> {
    sqlx::query_as(
        "SELECT DISTINCT kind, state::text, error_code FROM core.jobs WHERE kind LIKE 'photos.%'",
    )
    .fetch_all(admin)
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_uploaded_photo_is_in_the_search_index_with_its_vector() {
    let photo = std::fs::read(fixtures().join("golden").join(PHOTO)).unwrap();
    let catalog = Catalog::embedded().unwrap();
    let fake = FakeWorker::start(catalog.get(&MODEL.parse().unwrap()).unwrap()).await;
    let fake = fake.unwrap();
    let real = std::env::var("STUBE_TEST_ML_URL").ok();
    let (url, token, expected) = match &real {
        Some(url) => (
            url.as_str(),
            std::env::var("STUBE_TEST_ML_TOKEN").unwrap(),
            reference(),
        ),
        None => (fake.url(), TOKEN.to_owned(), concept_vector("Hund", 512)),
    };
    let f = server(url, &token).await;
    let admin = f.admin_pool().await;

    upload(&f, tagged(&photo, "Hund")).await;

    let vector = wait_for(
        &admin,
        "SELECT embedding::text FROM core.search_embeddings \
         WHERE space = 'photos-clip-xlmr-b32-v1'",
    )
    .await;
    let vector: Vec<f32> = serde_json::from_str(&vector).unwrap();
    let same: f32 = vector.iter().zip(&expected).map(|(a, b)| a * b).sum();
    let distance = 1.0 - same;
    assert!(distance <= 0.01, "{distance}");
    f.stop().await;
}

const VECTORS: &str = "SELECT count(*)::text FROM core.search_embeddings HAVING count(*) > 0";

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_and_no_member_takes_the_vectors_out_of_the_index() {
    let photo = std::fs::read(fixtures().join("golden").join(PHOTO)).unwrap();
    let catalog = Catalog::embedded().unwrap();
    let fake = FakeWorker::start(catalog.get(&MODEL.parse().unwrap()).unwrap()).await;
    let fake = fake.unwrap();
    let f = server(fake.url(), TOKEN).await;
    let admin = f.admin_pool().await;
    upload(&f, tagged(&photo, "Hund")).await;
    wait_for(&admin, VECTORS).await;
    let switch_off = || {
        let token = f.token("user", "core:read core:write", "/api", f.home);
        let off = serde_json::json!({"semantic_search": false});
        let path = "/api/v1/settings/photos/household";
        f.rest(&token, "PATCH", path, Some(off))
    };

    let refused = switch_off();
    let forbidden = "urn:stube:problem:forbidden";
    assert_eq!((refused.status, refused.problem()), (403, forbidden));
    assert_eq!(wait_for(&admin, VECTORS).await, "1");

    f.own_home().await;
    let reply = switch_off();
    assert_eq!(reply.status, 200, "{}", reply.text);
    // The fixture's other household has no photo, and keeps the search.
    wait_for(
        &admin,
        "SELECT 'gone' WHERE NOT EXISTS (SELECT FROM core.search_embeddings) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_asset_embeddings) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_asset_state) \
           AND NOT EXISTS (SELECT FROM m_photos.ml_household_state \
                           JOIN m_photos.assets USING (household_id))",
    )
    .await;
    let documents = "SELECT count(*)::text FROM core.search_documents WHERE kind = 'photos/asset'";
    assert_eq!(
        wait_for(&admin, documents).await,
        "1",
        "words still find it"
    );
    f.stop().await;
}
