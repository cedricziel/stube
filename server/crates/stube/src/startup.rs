//! Startup (design D11): the listener is bound first, then the server waits for the
//! database, checks the role, migrates, checks the schema and the master key, and only
//! then becomes ready. Until then every route but `/healthz` and `/readyz` answers
//! `not-ready`.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::Request;
use axum::http::HeaderValue;
use axum::http::header::RETRY_AFTER;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;
use stube_db::invariants::{self, InvariantError};
use stube_db::master_key::{self, MasterKeyError};
use stube_db::migrate::{self, MigrateError};
use stube_db::{Db, DbError, DbSettings};
use stube_sdk::{CoreProblem, Problem};

use crate::config::CoreConfig;
use crate::update_record;
use crate::wasm_modules::AtStart;

const STARTING: u8 = 0;
const READY: u8 = 1;
const STOPPING: u8 = 2;

/// Seconds a client should wait before retrying while the server starts.
const RETRY_AFTER_SECONDS: &str = "5";

/// Where the server is in its life: starting, ready or stopping. Cheap to clone.
#[derive(Debug, Clone, Default)]
pub struct Readiness(Arc<AtomicU8>);

impl Readiness {
    /// A server that is starting.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Startup completed: serve every route.
    /// Has no effect once shutdown began: a stopping server never becomes ready.
    pub fn set_ready(&self) {
        let _ = self
            .0
            .compare_exchange(STARTING, READY, Ordering::AcqRel, Ordering::Acquire);
    }

    /// A server that is ready from the start, for routers without a startup phase.
    #[must_use]
    pub fn ready() -> Self {
        Self(Arc::new(AtomicU8::new(READY)))
    }

    /// Shutdown began.
    pub fn set_stopping(&self) {
        self.0.store(STOPPING, Ordering::Release);
    }

    /// Whether startup completed and shutdown has not begun.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.0.load(Ordering::Acquire) == READY
    }

    /// Whether startup has not completed yet.
    #[must_use]
    pub fn is_starting(&self) -> bool {
        self.0.load(Ordering::Acquire) == STARTING
    }
}

/// What `/readyz` reports: startup progress and a cached database probe.
#[derive(Debug, Default)]
pub struct Health {
    readiness: Readiness,
    migrations_applied: AtomicBool,
    db: OnceLock<Db>,
    /// When the database last answered the probe.
    last_ok: Mutex<Option<Instant>>,
}

/// How long a successful database probe is trusted.
const PROBE_CACHE: Duration = Duration::from_secs(1);
/// How long the probe may take.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

impl Health {
    /// Health for a server with `readiness`.
    #[must_use]
    pub fn new(readiness: Readiness) -> Arc<Self> {
        Arc::new(Self {
            readiness,
            ..Self::default()
        })
    }

    /// The `/readyz` route.
    pub fn routes(self: &Arc<Self>) -> Router {
        let health = Arc::clone(self);
        Router::new().route(
            "/readyz",
            get(move || {
                let health = Arc::clone(&health);
                async move { health.readyz().await }
            }),
        )
    }

    async fn readyz(&self) -> Response {
        let database = self.database_ok().await;
        let migrations = self.migrations_applied.load(Ordering::Acquire);
        let started = !self.readiness.is_starting();
        if database && self.readiness.is_ready() {
            return Json(json!({"status": "ready"})).into_response();
        }
        not_ready(Some(json!({
            "database": if database { "ok" } else { "failing" },
            "migrations": if migrations { "applied" } else { "pending" },
            "modules": if started { "started" } else { "starting" },
        })))
    }

    /// The schema is current: the server migrated it, or a worker found it already
    /// applied.
    pub(crate) fn migrations_current(&self) {
        self.migrations_applied.store(true, Ordering::Release);
    }

    /// The database, once startup created the pool.
    #[must_use]
    pub fn db(&self) -> Option<&Db> {
        self.db.get()
    }

    /// Closes the pool, if startup got as far as creating it.
    pub async fn close_database(&self) {
        if let Some(db) = self.db.get() {
            db.pool().close().await;
        }
    }

    /// `SELECT 1` within 2 s; a success is reused for 1 s.
    async fn database_ok(&self) -> bool {
        let Some(db) = self.db.get() else {
            return false;
        };
        let fresh = |at: &Option<Instant>| at.is_some_and(|at| at.elapsed() < PROBE_CACHE);
        if fresh(&self.last_ok.lock().unwrap_or_else(PoisonError::into_inner)) {
            return true;
        }
        let ok = matches!(
            tokio::time::timeout(PROBE_TIMEOUT, sqlx_ping(db)).await,
            Ok(Ok(()))
        );
        *self.last_ok.lock().unwrap_or_else(PoisonError::into_inner) = ok.then(Instant::now);
        ok
    }
}

/// Answers `not-ready` with `Retry-After` on every route but `/healthz` and `/readyz`
/// while the server is not ready.
pub fn with_readiness_gate(router: Router, readiness: Readiness) -> Router {
    router.layer(middleware::from_fn(move |request: Request, next: Next| {
        let readiness = readiness.clone();
        async move {
            // `/metrics` lives on the admin listener only; here it falls through to 404.
            let always_served = matches!(request.uri().path(), "/healthz" | "/readyz" | "/metrics");
            if always_served || readiness.is_ready() {
                return next.run(request).await;
            }
            not_ready(None)
        }
    }))
}

/// `not-ready` with `Retry-After`, and `checks` when given.
fn not_ready(checks: Option<serde_json::Value>) -> Response {
    let mut problem = Problem::core(CoreProblem::NotReady)
        .with_header(RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER_SECONDS));
    if let Some(checks) = checks {
        problem = problem.with_extension("checks", checks);
    }
    problem.into_response()
}

/// Why startup failed. Messages never contain the database URL or key material.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StartupError {
    /// The database pool could not be set up or did not answer in time.
    #[error("database: {0}")]
    Database(#[from] DbError),
    /// The database was not reachable within `database.connect_timeout`.
    #[error("database did not answer within {0:?}: {1}")]
    Unreachable(Duration, DbError),
    /// The database role or schema is unsafe.
    #[error("{0}")]
    Invariant(#[from] InvariantError),
    /// The database answered too late for its approved modules to be loaded.
    #[error(
        "the database was not ready when the installed modules were read; the next start loads them"
    )]
    InstalledUnread,
    /// Migrations failed.
    #[error("migrations: {0}")]
    Migrate(#[from] MigrateError),
    /// The master key file and the database disagree.
    #[error("master key: {0}")]
    MasterKey(#[from] MasterKeyError),
    /// A module failed to start; the modules started before it were stopped.
    #[error("module `{0}` did not start: {1}")]
    ModuleStart(&'static str, stube_sdk::ModuleError),
    /// A module's context could not be built.
    #[error("{0}")]
    ModuleContext(#[from] stube_sdk::ctx::MissingService),
    /// Two registrations expose the same metric name.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    MetricCollision(Vec<stube_sdk::MetricCollision>),
    /// The data directory could not be created.
    #[error("data directory {0}: {1}")]
    DataDir(String, std::io::ErrorKind),
    /// A credential verifier is missing: the gateway would serve every route
    /// anonymously.
    #[error("{0}")]
    Verifier(#[from] stube_gateway::MissingVerifier),
    /// Identity could not start.
    #[error("identity: {0}")]
    Identity(#[from] stube_identity::StartError),
    /// The blob backend or staging directory cannot be used.
    #[error("blob storage {0}")]
    Blobs(#[from] stube_blobs::BackendError),
    /// A search embedding space cannot be indexed.
    #[error("search: {0}")]
    Search(#[from] stube_search::SpacesError),
    /// A declared recurring job is invalid or could not be stored.
    #[error("{0}")]
    RecurringJobs(#[from] stube_jobs::schedule::DeclaredError),
}

/// Runs the core part of startup after the listener is bound (database, role,
/// migrations of the core and of `module_sources` in startup order, schema, master key,
/// the probed blob backend) and returns what it built. The caller starts the modules and then
/// calls [`Readiness::set_ready`].
///
/// # Errors
///
/// The first failing step; the caller exits non-zero.
pub async fn start(
    core: &CoreConfig,
    health: &Health,
    module_sources: Vec<migrate::MigrationSource>,
    blobs: &stube_blobs::BlobsConfig,
) -> Result<Started, StartupError> {
    let db = connect(core, health).await?;
    let mut sources = core_migration_sources();
    sources.extend(module_sources);
    let record_file = core.server.update_record_file();
    // What becomes of the copy step is decided and written before the first migration: they
    // commit one by one, and a start that dies half-way must not lose the decision.
    if let Ok(ledger) = update_record::before(&db, &sources).await {
        update_record::prepare(&record_file, ledger);
    }
    migrate::migrate(&db, &sources).await?;
    update_record::finish(&record_file);
    health.migrations_current();
    invariants::check_schema(&db).await?;
    // Before anything serves or runs a job.
    stube_db::versions::raise_floor(&db).await?;
    // A restored database lacks the trigram index; this builds it where the role may.
    stube_search::ensure_trigram(&db).await;

    open_services(db, core, blobs).await
}

/// Ends a start that could not read the installed modules although there are some: households
/// would be served without them. The service manager starts the process again.
///
/// # Errors
///
/// [`StartupError::InstalledUnread`], or the database failed.
pub(crate) async fn refuse_unread(db: &Db, at_start: &AtStart) -> Result<(), StartupError> {
    if at_start.unread && stube_db::module_packages::any_approved(db).await? {
        return Err(StartupError::InstalledUnread);
    }
    Ok(())
}

/// Opens the instance key and blob backend over an already-connected database.
async fn open_services(
    db: Db,
    core: &CoreConfig,
    blobs: &stube_blobs::BlobsConfig,
) -> Result<Started, StartupError> {
    let data_dir = &core.server.data_dir;
    std::fs::create_dir_all(data_dir)
        .map_err(|e| StartupError::DataDir(data_dir.display().to_string(), e.kind()))?;
    let key_file = core.server.key_file();
    let ring = master_key::open_key_ring(&db, &key_file).await?;
    let backend = stube_blobs::Backend::open(blobs, data_dir).await?;
    let blobs = stube_blobs::store::BlobStore::new(db.clone(), backend, blobs.into());
    if let Err(error) = blobs.check_storage().await {
        tracing::error!(
            %error,
            "uploads wait until storage is back: check that the right disk is mounted, \
             see docs/operations/storage.md"
        );
    }
    Ok(Started {
        blobs,
        db,
        sealer: stube_db::sealer::PgSealer::new(ring),
    })
}

/// Connects to a current database and opens core services without applying migrations.
/// Used by worker processes; the server remains the sole migration owner.
///
/// # Errors
///
/// The database is unavailable or behind, the schema is invalid, or the key/blob
/// services cannot be opened.
pub async fn start_current(
    core: &CoreConfig,
    health: &Health,
    module_sources: Vec<migrate::MigrationSource>,
    blobs: &stube_blobs::BlobsConfig,
) -> Result<Started, StartupError> {
    let db = connect_current(core, health, module_sources).await?;
    open_services(db, core, blobs).await
}

/// Connects to the database of `core` and waits for it, without migrating anything.
///
/// # Errors
///
/// The pool cannot be created, the database did not answer within
/// `database.connect_timeout`, or its role is unsafe.
pub async fn connect(core: &CoreConfig, health: &Health) -> Result<Db, StartupError> {
    let settings = DbSettings {
        url: core.database_url.expose().to_owned(),
        max_connections: core.database.max_connections,
        acquire_timeout: core.database.connect_timeout,
    };
    let db = Db::connect_lazy(&settings)?;
    let _ = health.db.set(db.clone());
    wait_for_database(&db, core.database.connect_timeout).await?;
    invariants::check_role(&db).await?;
    invariants::check_restore_finished(&db).await?;
    Ok(db)
}

/// The migrations the core crates own, in application order.
fn core_migration_sources() -> Vec<migrate::MigrationSource> {
    vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        // After identity: `core.web_sessions` references `core.accounts`.
        stube_web::migrations(),
        // After identity: its hooks attach to `core.memberships`.
        stube_authz::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_gateway::migrations(),
        stube_blobs::migrations(),
        stube_thumbnails::migrations(),
        stube_mcp::migrations(),
        // After identity: `send` reads `core.memberships`.
        stube_notify::migrations(),
        stube_tags::migrations(),
    ]
}

/// The newest migration this binary has of each source: what `stube restore` can serve.
#[must_use]
pub fn known_migrations(
    module_sources: Vec<migrate::MigrationSource>,
) -> std::collections::BTreeMap<String, u32> {
    core_migration_sources()
        .into_iter()
        .chain(module_sources)
        .map(|source| {
            let (key, version) = source.latest();
            (key.to_owned(), version)
        })
        .collect()
}

/// Connects to the database and checks that its schema is current, without migrating it:
/// the server owns migrations, so a process that does not, such as `stube worker`,
/// refuses to start while a migration is behind (Migration Plan).
///
/// # Errors
///
/// [`connect`]'s errors, [`StartupError::Migrate`] for the first pending or mismatched
/// migration, and [`StartupError::Invariant`] when a table the schema should have is
/// missing.
pub async fn connect_current(
    core: &CoreConfig,
    health: &Health,
    module_sources: Vec<migrate::MigrationSource>,
) -> Result<Db, StartupError> {
    let db = connect(core, health).await?;
    let mut sources = core_migration_sources();
    sources.extend(module_sources);
    migrate::require_current(&db, &sources).await?;
    health.migrations_current();
    invariants::check_schema(&db).await?;
    stube_db::versions::raise_floor(&db).await?;
    Ok(db)
}

/// What the core part of startup built.
#[derive(Debug)]
pub struct Started {
    /// The database pool.
    pub db: Db,
    /// The instance sealer.
    pub sealer: stube_db::sealer::PgSealer,
    /// The blob store over the probed backend.
    pub blobs: stube_blobs::store::BlobStore,
}

/// Retries `SELECT 1` with backoff until it succeeds or `timeout` passes.
async fn wait_for_database(db: &Db, timeout: Duration) -> Result<(), StartupError> {
    let deadline = Instant::now() + timeout;
    let mut delay = Duration::from_millis(100);
    loop {
        // A fresh connection per attempt, bounded by the time left, so the real cause
        // (refused, unknown host, starting up) is kept and the wait never overruns.
        let left = deadline.saturating_duration_since(Instant::now());
        let attempt = match tokio::time::timeout(left.min(PROBE_CONNECT), connect_once(db)).await {
            Ok(result) => result,
            Err(_) => Err(DbError::from(stube_sdk::db::sqlx::Error::PoolTimedOut)),
        };
        let Err(error) = attempt else {
            return Ok(());
        };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(StartupError::Unreachable(timeout, error));
        }
        tracing::info!(%error, "waiting for the database");
        tokio::time::sleep(delay.min(left)).await;
        delay = (delay * 2).min(Duration::from_secs(2));
    }
}

/// How long one connection attempt may take while waiting for the database.
const PROBE_CONNECT: Duration = Duration::from_secs(5);

/// Opens one connection outside the pool and runs `SELECT 1` on it.
async fn connect_once(db: &Db) -> Result<(), DbError> {
    use stube_sdk::db::sqlx::{ConnectOptions as _, Connection as _};

    let options = db.pool().connect_options();
    let mut connection = options.connect().await?;
    stube_sdk::db::sqlx::query("SELECT 1")
        .execute(&mut connection)
        .await?;
    connection.close().await?;
    Ok(())
}

async fn sqlx_ping(db: &Db) -> Result<(), DbError> {
    stube_sdk::db::sqlx::query("SELECT 1")
        .execute(db.pool())
        .await
        .map(|_| ())
        .map_err(DbError::from)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use stube_sdk::authz::{AuthzTypeDef, SubjectType};
    use stube_sdk::{Contributions, Manifest, Module, ModuleError};

    use crate::config::Sources;
    use crate::server;

    /// A module that declares a folder type granting share to `household:superadmin`.
    struct Files;

    impl Module for Files {
        fn manifest(&self) -> Manifest {
            Manifest::new("files", "0.1.0").contract("^1")
        }

        fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
            c.add(
                AuthzTypeDef::new("folder")
                    .relation("owner", [SubjectType::ACCOUNT])
                    .permission("share", ["owner", "household:superadmin"])
                    .visibility("share"),
            );
            Ok(())
        }
    }

    fn sources(dir: &tempfile::TempDir) -> Sources {
        Sources {
            config_arg: None,
            env: BTreeMap::from([(
                "STUBE_DATABASE__URL".to_owned(),
                "postgres://u@localhost/db".to_owned(),
            )]),
            cwd: dir.path().to_path_buf(),
        }
    }

    #[test]
    fn invalid_authz_declaration_fails_startup_naming_module() {
        let dir = tempfile::TempDir::new().unwrap();

        let error = server::load(&sources(&dir), vec![Box::new(Files)]).unwrap_err();

        let message = error.to_string();
        assert!(
            message.contains("`files`")
                && message.contains("files/folder")
                && message.contains("household:superadmin"),
            "{message}"
        );
    }

    #[test]
    fn web_section_is_checked_at_startup() {
        let dir = tempfile::TempDir::new().unwrap();
        let with = |pairs: &[(&str, &str)]| {
            let mut sources = sources(&dir);
            for (key, value) in pairs {
                sources.env.insert((*key).to_owned(), (*value).to_owned());
            }
            server::load(&sources, Vec::new())
        };
        let dev = ("STUBE_WEB__DEV_ORIGINS", r#"["http://localhost:5173"]"#);

        let error = with(&[
            dev,
            ("STUBE_SERVER__PUBLIC_URL", "https://home.example.net"),
        ])
        .unwrap_err()
        .to_string();
        assert!(
            error.contains("web.dev_origins") && error.contains("loopback"),
            "{error}"
        );
        assert!(with(&[dev]).is_ok());
        let error = with(&[("STUBE_WEB__DEV_ORIGIN", "x")])
            .unwrap_err()
            .to_string();
        assert!(error.contains("web.dev_origin"), "{error}");
    }

    #[test]
    fn builtin_authz_types_pass_startup() {
        let dir = tempfile::TempDir::new().unwrap();

        assert!(server::load(&sources(&dir), Vec::new()).is_ok());
    }
}
