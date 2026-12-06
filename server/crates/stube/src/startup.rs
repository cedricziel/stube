//! Startup (design D11): the listener is bound first, then the server waits for the
//! database, checks the role, migrates, checks the schema and the master key, and only
//! then becomes ready. Until then every route but `/healthz` and `/readyz` answers
//! `not-ready`.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::Request;
use axum::http::HeaderValue;
use axum::http::header::RETRY_AFTER;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use stube_db::invariants::{self, InvariantError};
use stube_db::master_key::{self, MasterKeyError};
use stube_db::migrate::{self, MigrateError};
use stube_db::{Db, DbError, DbSettings};
use stube_sdk::{CoreProblem, Problem};

use crate::config::CoreConfig;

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
    pub fn set_ready(&self) {
        self.0.store(READY, Ordering::Release);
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

/// Answers `not-ready` with `Retry-After` on every route but `/healthz` and `/readyz`
/// while the server is not ready.
pub fn with_readiness_gate(router: Router, readiness: Readiness) -> Router {
    router.layer(middleware::from_fn(move |request: Request, next: Next| {
        let readiness = readiness.clone();
        async move {
            let always_served = matches!(request.uri().path(), "/healthz" | "/readyz");
            if always_served || readiness.is_ready() {
                return next.run(request).await;
            }
            not_ready()
        }
    }))
}

fn not_ready() -> Response {
    Problem::core(CoreProblem::NotReady)
        .with_header(RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER_SECONDS))
        .into_response()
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
    /// Migrations failed.
    #[error("migrations: {0}")]
    Migrate(#[from] MigrateError),
    /// The master key file and the database disagree.
    #[error("master key: {0}")]
    MasterKey(#[from] MasterKeyError),
    /// The data directory could not be created.
    #[error("data directory {0}: {1}")]
    DataDir(String, std::io::ErrorKind),
}

/// Runs the startup sequence after the listener is bound and marks the server ready.
///
/// # Errors
///
/// The first failing step; the caller exits non-zero.
pub async fn start(core: &CoreConfig, readiness: &Readiness) -> Result<Db, StartupError> {
    let settings = DbSettings {
        url: core.database_url.expose().to_owned(),
        max_connections: core.database.max_connections,
        acquire_timeout: core.database.connect_timeout,
    };
    let db = Db::connect_lazy(&settings)?;
    wait_for_database(&db, core.database.connect_timeout).await?;
    invariants::check_role(&db).await?;
    migrate::migrate(&db, &[stube_db::core_migrations()]).await?;
    invariants::check_schema(&db).await?;

    let data_dir = &core.server.data_dir;
    std::fs::create_dir_all(data_dir)
        .map_err(|e| StartupError::DataDir(data_dir.display().to_string(), e.kind()))?;
    let key_file = core
        .server
        .master_key_file
        .clone()
        .unwrap_or_else(|| data_dir.join("master.key"));
    master_key::open_key_ring(&db, &key_file).await?;

    readiness.set_ready();
    tracing::info!("stube ready");
    Ok(db)
}

/// Retries `SELECT 1` with backoff until it succeeds or `timeout` passes.
async fn wait_for_database(db: &Db, timeout: Duration) -> Result<(), StartupError> {
    let deadline = Instant::now() + timeout;
    let mut delay = Duration::from_millis(100);
    loop {
        match sqlx_ping(db).await {
            Ok(()) => return Ok(()),
            Err(error) if Instant::now() + delay >= deadline => {
                return Err(StartupError::Unreachable(timeout, error));
            }
            Err(error) => {
                tracing::info!(%error, "waiting for the database");
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(2));
            }
        }
    }
}

async fn sqlx_ping(db: &Db) -> Result<(), DbError> {
    stube_sdk::db::sqlx::query("SELECT 1")
        .execute(db.pool())
        .await
        .map(|_| ())
        .map_err(DbError::from)
}
