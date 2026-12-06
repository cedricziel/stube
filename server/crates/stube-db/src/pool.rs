//! The connection pool.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use sqlx::Executor;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions};

/// Run on every connection returned to the pool. `RESET ALL` leaves the role
/// alone, and neither it nor `DISCARD TEMP` releases advisory locks or
/// `LISTEN`s. (`DISCARD ALL` would also drop sqlx's prepared statements.)
const RELEASE_HYGIENE: &str = "DISCARD TEMP; RESET ALL; RESET SESSION AUTHORIZATION; \
     RESET ROLE; SELECT pg_advisory_unlock_all(); UNLISTEN *";

/// Pool settings, from `[database]`.
#[derive(Clone)]
pub struct DbSettings {
    /// The connection URL; a secret, never formatted.
    pub url: String,
    /// Upper bound of open connections.
    pub max_connections: u32,
    /// How long acquiring a connection may take.
    pub acquire_timeout: Duration,
}

impl fmt::Debug for DbSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbSettings")
            .field("url", &"[redacted]")
            .field("max_connections", &self.max_connections)
            .field("acquire_timeout", &self.acquire_timeout)
            .finish()
    }
}

/// A database error. Messages never contain the connection URL.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DbError {
    /// `database.url` is not a PostgreSQL connection URL.
    #[error("`database.url` is not a valid PostgreSQL connection URL")]
    InvalidUrl,
    /// A module id does not give a plain lowercase schema name.
    #[error("module id `{id}` does not give a valid schema name")]
    InvalidModuleId {
        /// The module id.
        id: String,
    },
    /// A statement changed the transaction's scope settings; it was rolled
    /// back.
    #[error("the transaction's scope settings changed inside it; rolled back")]
    BindingChanged,
    /// A query failed.
    #[error(transparent)]
    Sqlx(#[from] sqlx::Error),
}

/// The connection pool shared by the core and every module.
#[derive(Debug, Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    /// Creates the pool without connecting.
    ///
    /// Every connection runs with `statement_timeout = 30s` and
    /// `idle_in_transaction_session_timeout = 60s`; on release it drops temp
    /// objects, settings, role changes, advisory locks and `LISTEN`s, so no
    /// session state reaches the next user.
    ///
    /// # Errors
    ///
    /// [`DbError::InvalidUrl`] when the URL cannot be parsed.
    pub fn connect_lazy(settings: &DbSettings) -> Result<Self, DbError> {
        let options = PgConnectOptions::from_str(&settings.url)
            .map_err(|_| DbError::InvalidUrl)?
            .options([
                ("statement_timeout", "30s"),
                ("idle_in_transaction_session_timeout", "60s"),
            ]);
        let pool = PgPoolOptions::new()
            .max_connections(settings.max_connections)
            .acquire_timeout(settings.acquire_timeout)
            .after_release(|conn, _| {
                Box::pin(async move {
                    conn.execute(RELEASE_HYGIENE).await?;
                    Ok(true)
                })
            })
            .connect_lazy_with(options);
        Ok(Self { pool })
    }

    /// The underlying pool.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}
