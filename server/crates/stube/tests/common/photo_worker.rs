//! A server whose Photos is read by a photo worker, with a stand-in for `vips`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_ml_proto::catalog::Catalog;
use stube_ml_proto::testing::{FakeWorker, TOKEN, tagged};
use stube_sdk::Module;
use stube_sdk::db::sqlx;

use crate::dav;
use crate::parity::Fixture;

pub(crate) const MODEL: &str = "clip-xlmr-b32@1";
/// A dog that the published model finds for "Hund"; `dog-lying.jpg` is just beyond the limit.
pub(crate) const PHOTO: &str = "dog-resting.jpg";
/// The search documents that have a vector.
pub(crate) const VECTORS: &str =
    "SELECT count(*)::text FROM core.search_embeddings HAVING count(*) > 0";
const DEADLINE: Duration = Duration::from_secs(30);

pub(crate) async fn fake_worker() -> FakeWorker {
    let catalog = Catalog::embedded().unwrap();
    let model = |key: &str| catalog.get(&key.parse().unwrap()).unwrap().clone();
    let models = vec![model(MODEL), model("faces-yunet-sface@1")];
    FakeWorker::start_with(models).await.unwrap()
}

/// The worker that `STUBE_TEST_ML_URL` and `STUBE_TEST_ML_TOKEN` name, with the model [`MODEL`],
/// or a fake one.
pub(crate) struct Worker {
    pub(crate) url: String,
    pub(crate) token: String,
    pub(crate) fake: Option<FakeWorker>,
}

pub(crate) async fn worker() -> Worker {
    if let Ok(url) = std::env::var("STUBE_TEST_ML_URL") {
        let token = std::env::var("STUBE_TEST_ML_TOKEN").unwrap();
        return Worker {
            url,
            token,
            fake: None,
        };
    }
    let fake = fake_worker().await;
    Worker {
        url: fake.url().to_owned(),
        token: TOKEN.to_owned(),
        fake: Some(fake),
    }
}

/// A photo that the fake worker takes for one of `concept`.
pub(crate) fn photo_of(concept: &str) -> Vec<u8> {
    let photo = std::fs::read(fixtures().join("golden").join(PHOTO)).unwrap();
    tagged(&photo, concept)
}

pub(crate) fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../stube-ml/tests/fixtures")
}

pub(crate) async fn server(url: &str, token: &str) -> Fixture {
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
        // A test asks more in a minute than an assistant may.
        ("STUBE_MCP__RATE_LIMIT__TOOL_CALL_BURST", "1000"),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

pub(crate) async fn upload(f: &Fixture, photo: Vec<u8>) {
    upload_as(f, "photo.jpg", photo).await;
}

pub(crate) async fn upload_as(f: &Fixture, name: &str, photo: Vec<u8>) {
    let passwords = AppPasswords::new(f.db().clone(), Arc::new(SystemClock));
    let password = NewAppPassword {
        name: "uploader",
        scopes: &["files:read", "files:write"],
    };
    let password = passwords.create(f.account, f.home, &password).await;
    let basic = format!("parity:{}", password.unwrap().value.as_str());
    let basic = base64::engine::general_purpose::STANDARD.encode(basic);
    let (addr, path) = (f.addr.clone(), format!("/dav/files/home/{name}"));
    let put = move || dav::put(&addr, &path, &basic, &photo);
    assert_eq!(tokio::task::spawn_blocking(put).await.unwrap(), 201);
}

/// The first row of `sql`, once it has one. The waits for `photos.ml-kick` and
/// `photos.ml-forget`, and for a model that was still loading, are cut short.
pub(crate) async fn wait_for(admin: &sqlx::PgPool, sql: &'static str) -> String {
    let started = Instant::now();
    loop {
        for soon in [
            "UPDATE core.job_schedules SET next_run_at = now() WHERE name = 'photos.ml-kick'",
            "UPDATE core.jobs SET run_at = now() WHERE kind = 'photos.ml-forget'",
            "UPDATE core.jobs SET run_at = now() \
             WHERE kind IN ('photos.ml-process', 'photos.faces-detect') AND state = 'scheduled' AND run_at > now()",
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
