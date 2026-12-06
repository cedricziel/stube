//! Module lifecycle in the server: configuration before binding, migrations and start in
//! startup order, disabled modules, start failures and graceful shutdown.
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/net.rs"]
mod net;

use std::collections::BTreeMap;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::Router;
use axum::routing::get as route_get;
use serde_json::Value;
use stube::config::Sources;
use stube::server::{self, Loaded};
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx::{self, Connection as _};
use stube_sdk::{
    BoxFuture, Capability, Contributions, HouseholdId, Manifest, Migration, Module, ModuleCtx,
    ModuleError, WellKnownClaim,
};
use tempfile::TempDir;
use tokio::sync::oneshot;

use net::{closed_port, get, wait_for};

type Events = Arc<Mutex<Vec<String>>>;

fn events(log: &Events) -> Vec<String> {
    log.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// A module that records its lifecycle in `events`.
struct Recorder {
    id: &'static str,
    requires: &'static [&'static str],
    secret_keys: &'static [&'static str],
    migrations: &'static [Migration],
    accepts: &'static [&'static str],
    fail_start: bool,
    events: Events,
    section: Arc<Mutex<Option<Value>>>,
}

impl Recorder {
    fn new(id: &'static str, events: &Events) -> Self {
        Self {
            id,
            requires: &[],
            secret_keys: &[],
            migrations: &[],
            accepts: &[],
            fail_start: false,
            events: Arc::clone(events),
            section: Arc::default(),
        }
    }
}

impl Module for Recorder {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.id, "0.1.0")
            .contract("^1")
            .requires(self.requires)
            .secret_keys(self.secret_keys)
            .capabilities(&[Capability::Db])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let target: &'static str = Box::leak(format!("/dav/{}/", self.id).into_boxed_str());
        contributions.add(WellKnownClaim::new(self.id, target));
        Ok(())
    }

    fn migrations(&self) -> &'static [Migration] {
        self.migrations
    }

    fn validate_config(&self, section: &Value) -> Result<(), ModuleError> {
        *self.section.lock().unwrap_or_else(PoisonError::into_inner) = Some(section.clone());
        for key in section.as_object().into_iter().flat_map(|t| t.keys()) {
            if !self.accepts.contains(&key.as_str()) {
                return Err(ModuleError(format!("unknown key `{key}`")));
            }
        }
        Ok(())
    }

    fn start(&self, _ctx: ModuleCtx) -> BoxFuture<'_, Result<(), ModuleError>> {
        Box::pin(async move {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("start:{}", self.id));
            if self.fail_start {
                Err(ModuleError("cannot start".into()))
            } else {
                Ok(())
            }
        })
    }

    fn stop(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("stop:{}", self.id));
        })
    }
}

/// A table that passes the schema invariants: own schema, `household_id`, isolation.
static FILES_MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "items",
    sql: "CREATE TABLE items (id uuid PRIMARY KEY, household_id uuid NOT NULL);
          SELECT core.enable_tenant_isolation('items');",
}];

static PHOTOS_MIGRATIONS: [Migration; 1] = [Migration {
    version: 1,
    name: "albums",
    sql: "CREATE TABLE albums (id uuid PRIMARY KEY, household_id uuid NOT NULL);
          SELECT core.enable_tenant_isolation('albums');",
}];

/// Sources with `env`, a fresh working directory and data directory.
fn sources(env: &[(&str, String)], dir: &TempDir) -> Sources {
    let mut vars: BTreeMap<String, String> = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect();
    vars.insert(
        "STUBE_SERVER__DATA_DIR".into(),
        dir.path().join("data").display().to_string(),
    );
    Sources {
        config_arg: None,
        env: vars,
        cwd: dir.path().to_path_buf(),
    }
}

/// A running in-process server.
struct Running {
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<Result<(), server::ServeError>>,
}

impl Running {
    async fn shutdown(mut self) -> Result<(), server::ServeError> {
        let _ = self.stop.take().unwrap().send(());
        self.task.await.unwrap()
    }
}

fn serve(loaded: Loaded, routes: Router) -> Running {
    let (stop, stopped) = oneshot::channel();
    let task = tokio::spawn(server::serve(loaded, routes, async move {
        let _ = stopped.await;
    }));
    Running {
        stop: Some(stop),
        task,
    }
}

fn base_env(db: &TestDb, addr: &str) -> Vec<(&'static str, String)> {
    vec![
        ("STUBE_SERVER__LISTEN", addr.to_owned()),
        ("STUBE_DATABASE__URL", db.url().to_owned()),
    ]
}

async fn wait_ready(addr: &str) {
    let addr = addr.to_owned();
    tokio::task::spawn_blocking(move || {
        wait_for(&addr, "/readyz", Duration::from_secs(60), |r| {
            r.starts_with("HTTP/1.1 200")
        })
    })
    .await
    .unwrap();
}

async fn admin(db: &TestDb) -> sqlx::PgConnection {
    sqlx::PgConnection::connect(db.admin_url()).await.unwrap()
}

#[test]
fn unknown_module_key_fails_before_bind() {
    let log = Events::default();
    let mut files = Recorder::new("files", &log);
    files.accepts = &["root"];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let env = [
        ("STUBE_SERVER__LISTEN", addr.clone()),
        (
            "STUBE_DATABASE__URL",
            "postgres://u@localhost/db".to_owned(),
        ),
        ("STUBE_MODULES__FILES__ROT", "/srv/files".to_owned()),
    ];

    let error = server::load(&sources(&env, &dir), vec![Box::new(files)]).unwrap_err();

    let message = error.to_string();
    assert!(
        message.contains("modules.files") && message.contains("rot"),
        "{message}"
    );
    assert!(TcpListener::bind(&addr).is_ok(), "the listener was bound");
}

#[test]
fn disabled_requirement_fails_before_bind() {
    let log = Events::default();
    let mut photos = Recorder::new("photos", &log);
    photos.requires = &["files"];
    let dir = TempDir::new().unwrap();
    let env = [
        (
            "STUBE_DATABASE__URL",
            "postgres://u@localhost/db".to_owned(),
        ),
        ("STUBE_MODULES__FILES__ENABLED", "false".to_owned()),
    ];

    let error = server::load(
        &sources(&env, &dir),
        vec![Box::new(photos), Box::new(Recorder::new("files", &log))],
    )
    .unwrap_err();

    let message = error.to_string();
    assert!(
        message.contains("`photos`") && message.contains("`files`") && message.contains("disabled"),
        "{message}"
    );
}

#[test]
fn module_secret_read_from_file() {
    let log = Events::default();
    let mut music = Recorder::new("music", &log);
    music.secret_keys = &["api_token"];
    music.accepts = &["api_token"];
    let section = Arc::clone(&music.section);
    let dir = TempDir::new().unwrap();
    let token_file = dir.path().join("token");
    std::fs::write(&token_file, "token-123456\n").unwrap();
    let env = [
        (
            "STUBE_DATABASE__URL",
            "postgres://u@localhost/db".to_owned(),
        ),
        (
            "STUBE_MODULES__MUSIC__API_TOKEN_FILE",
            token_file.display().to_string(),
        ),
    ];

    let loaded = server::load(&sources(&env, &dir), vec![Box::new(music)]).unwrap();

    let seen = section.lock().unwrap().clone().unwrap();
    assert_eq!(seen["api_token"], "token-123456");
    assert!(loaded.secrets.contains(&"token-123456".to_owned()));
}

#[tokio::test(flavor = "multi_thread")]
async fn required_module_migrated_and_started_first() {
    let db = TestDb::new().await.unwrap();
    let log = Events::default();
    let mut photos = Recorder::new("photos", &log);
    photos.requires = &["files"];
    photos.migrations = &PHOTOS_MIGRATIONS;
    let mut files = Recorder::new("files", &log);
    files.migrations = &FILES_MIGRATIONS;
    let modules: Vec<Box<dyn Module>> = vec![Box::new(photos), Box::new(files)];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), modules).unwrap();

    let running = serve(loaded, Router::new());
    wait_ready(&addr).await;

    assert_eq!(events(&log), ["start:files", "start:photos"]);
    let sources: Vec<String> = sqlx::query_scalar(
        "SELECT source FROM core.schema_migrations \
         WHERE source LIKE 'm\\_%' ORDER BY applied_at",
    )
    .fetch_all(&mut admin(&db).await)
    .await
    .unwrap();
    assert_eq!(sources, ["m_files", "m_photos"]);
    running.shutdown().await.unwrap();
    assert_eq!(
        events(&log),
        ["start:files", "start:photos", "stop:photos", "stop:files"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_module_contributes_nothing() {
    let db = TestDb::new().await.unwrap();
    let log = Events::default();
    let mut photos = Recorder::new("photos", &log);
    photos.migrations = &PHOTOS_MIGRATIONS;
    let mut files = Recorder::new("files", &log);
    files.migrations = &FILES_MIGRATIONS;
    let modules: Vec<Box<dyn Module>> = vec![Box::new(photos), Box::new(files)];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&db, &addr);
    env.push(("STUBE_MODULES__PHOTOS__ENABLED", "false".to_owned()));
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();

    let running = serve(loaded, Router::new());
    wait_ready(&addr).await;

    assert_eq!(events(&log), ["start:files"]);
    let discovery = {
        let addr = addr.clone();
        tokio::task::spawn_blocking(move || get(&addr, "/.well-known/stube").unwrap())
            .await
            .unwrap()
    };
    assert!(discovery.contains(r#""id":"files""#), "{discovery}");
    assert!(!discovery.contains("photos"), "{discovery}");
    let schemas: Vec<String> = sqlx::query_scalar(
        "SELECT nspname::text FROM pg_namespace WHERE nspname LIKE 'm\\_%' ORDER BY 1",
    )
    .fetch_all(&mut admin(&db).await)
    .await
    .unwrap();
    assert_eq!(schemas, ["m_files"]);
    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn disabled_module_data_survives_reenable() {
    let db = TestDb::new().await.unwrap();
    let dir = TempDir::new().unwrap();
    let household = uuid_v7();
    for (round, enabled) in [(0, true), (1, false), (2, true)] {
        let log = Events::default();
        let mut files = Recorder::new("files", &log);
        files.migrations = &FILES_MIGRATIONS;
        let modules: Vec<Box<dyn Module>> = vec![Box::new(files)];
        let addr = format!("127.0.0.1:{}", closed_port());
        let mut env = base_env(&db, &addr);
        env.push(("STUBE_MODULES__FILES__ENABLED", enabled.to_string()));
        let loaded = server::load(&sources(&env, &dir), modules).unwrap();

        let running = serve(loaded, Router::new());
        wait_ready(&addr).await;
        if round == 0 {
            sqlx::query("INSERT INTO m_files.items (id, household_id) VALUES ($1, $1)")
                .bind(household)
                .execute(&mut admin(&db).await)
                .await
                .unwrap();
        }
        running.shutdown().await.unwrap();
    }

    let mut admin = admin(&db).await;
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM m_files.items WHERE id = $1")
        .bind(household)
        .fetch_one(&mut admin)
        .await
        .unwrap();
    assert_eq!(rows, 1);
    let applied: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.schema_migrations WHERE source = 'm_files'")
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert_eq!(applied, 1);
}

/// A fresh version 7 UUID, as the household id column holds.
fn uuid_v7() -> HouseholdId {
    HouseholdId::new()
}

#[tokio::test(flavor = "multi_thread")]
async fn start_failure_stops_started_modules_in_reverse() {
    let db = TestDb::new().await.unwrap();
    let log = Events::default();
    let mut c = Recorder::new("c", &log);
    c.fail_start = true;
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(Recorder::new("a", &log)),
        Box::new(Recorder::new("b", &log)),
        Box::new(c),
    ];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), modules).unwrap();

    let error = server::serve(loaded, Router::new(), std::future::pending())
        .await
        .unwrap_err();

    assert!(error.to_string().contains("`c`"), "{error}");
    assert_eq!(
        events(&log),
        ["start:a", "start:b", "start:c", "stop:b", "stop:a"]
    );
}

/// Sets its flag when dropped: shows that a handler was cancelled.
struct Dropped(Arc<AtomicBool>);

impl Drop for Dropped {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

/// A route that answers after `delay`; `dropped` turns true once its handler is gone.
fn slow_route(delay: Duration, dropped: &Arc<AtomicBool>) -> Router {
    let dropped = Arc::clone(dropped);
    Router::new().route(
        "/slow",
        route_get(move || {
            let guard = Dropped(Arc::clone(&dropped));
            async move {
                tokio::time::sleep(delay).await;
                drop(guard);
                "done"
            }
        }),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn in_flight_request_completes_on_sigterm() {
    let db = TestDb::new().await.unwrap();
    let log = Events::default();
    let modules: Vec<Box<dyn Module>> = vec![Box::new(Recorder::new("files", &log))];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let loaded = server::load(&sources(&base_env(&db, &addr), &dir), modules).unwrap();
    let running = serve(loaded, slow_route(Duration::from_secs(1), &Arc::default()));
    wait_ready(&addr).await;

    let request = {
        let addr = addr.clone();
        tokio::task::spawn_blocking(move || get(&addr, "/slow"))
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let log_at_signal = events(&log);
    let outcome = running.shutdown().await;

    let response = request.await.unwrap().unwrap();
    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.ends_with("done"), "{response}");
    outcome.unwrap();
    assert_eq!(log_at_signal, ["start:files"]);
    assert_eq!(events(&log), ["start:files", "stop:files"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_timeout_aborts_and_stops_modules() {
    let db = TestDb::new().await.unwrap();
    let log = Events::default();
    let modules: Vec<Box<dyn Module>> = vec![Box::new(Recorder::new("files", &log))];
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = base_env(&db, &addr);
    env.push(("STUBE_SERVER__SHUTDOWN_TIMEOUT", "300ms".to_owned()));
    let loaded = server::load(&sources(&env, &dir), modules).unwrap();
    let handler_dropped = Arc::new(AtomicBool::new(false));
    let running = serve(
        loaded,
        slow_route(Duration::from_secs(30), &handler_dropped),
    );
    wait_ready(&addr).await;

    let request = {
        let addr = addr.clone();
        tokio::task::spawn_blocking(move || get(&addr, "/slow"))
    };
    tokio::time::sleep(Duration::from_millis(200)).await;
    let started = Instant::now();
    running.shutdown().await.unwrap();

    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(events(&log), ["start:files", "stop:files"]);
    let response = request.await.unwrap();
    assert!(
        response.as_ref().is_none_or(|r| !r.contains("done")),
        "{response:?}"
    );
}
