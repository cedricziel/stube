//! A throwaway database per test.
//!
//! Uses the server named by `STUBE_TEST_DATABASE_URL` (an admin URL) when
//! set, else starts a `pgvector/pgvector:0.8.7-pg19-trixie` container through
//! `testcontainers`, which needs a Docker socket or `DOCKER_HOST`. Each
//! [`TestDb`] creates its own database and a login role that is neither
//! superuser nor `BYPASSRLS` and has no `TEMP` privilege, and drops both, or
//! the container holding them, when dropped.
//!
//! A test that starts a whole Stube server uses up to about 20 connections. Give a server
//! that parallel tests share a `max_connections` for that: one that refuses connections
//! makes tests time out waiting for the pool.
//!
//! Containers are not shared between tests: `testcontainers` removes one only
//! when its handle drops, and a handle kept in a `static` never drops.

use std::fmt::Display;
use std::str::FromStr;
use std::time::Duration;

use sqlx::postgres::{PgConnectOptions, PgConnection};
use sqlx::{AssertSqlSafe, ConnectOptions, Connection, Executor};
use testcontainers::bollard::models::PortBinding;
use testcontainers::core::{IntoContainerPort, Mount, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt, TestcontainersError};

use crate::migrate::MigrationSource;
use crate::{Db, DbError, DbSettings};

/// The `core/db` migrations before `0015_record_approvals`, for upgrade tests.
///
/// Testing-only: production always applies the full [`crate::core_migrations`].
#[must_use]
pub fn core_migrations_before_record_approvals() -> MigrationSource {
    MigrationSource::core("db", &crate::CORE_DB_MIGRATIONS[..14])
}

/// The environment variable naming an admin URL of a test server.
pub const TEST_DATABASE_URL: &str = "STUBE_TEST_DATABASE_URL";

/// The server a test container runs. One literal, because the `search-latency`
/// harness reads it from this file.
const IMAGE: &str = "pgvector/pgvector:0.8.7-pg19-trixie";

/// A database and role created for one test and dropped with it.
#[derive(Debug)]
pub struct TestDb {
    db: Db,
    url: String,
    /// An admin URL for the test database.
    admin_url: String,
    _cleanup: Cleanup,
}

/// Drops the database, role and container; armed before any of them is
/// created, so a failed setup cleans up too.
#[derive(Debug)]
struct Cleanup {
    server_admin_url: String,
    name: String,
    container: Option<ContainerAsync<GenericImage>>,
}

impl TestDb {
    /// Creates a database with a pool of 5 connections.
    ///
    /// # Errors
    ///
    /// Any error creating the container, database or role.
    pub async fn new() -> Result<Self, DbError> {
        Self::with_max_connections(5).await
    }

    /// Creates a database with a pool of `max_connections`.
    ///
    /// # Errors
    ///
    /// Any error creating the container, database or role.
    pub async fn with_max_connections(max_connections: u32) -> Result<Self, DbError> {
        let (admin_url, container) = if let Ok(url) = std::env::var(TEST_DATABASE_URL) {
            (url, None)
        } else {
            let (url, container) = retry_port_clash(start_container)
                .await
                .map_err(|e| container_error(&e))?;
            (url, Some(container))
        };
        let name = format!("stube_test_{}", uuid::Uuid::now_v7().simple());
        let password = uuid::Uuid::now_v7().simple().to_string();
        let cleanup = Cleanup {
            server_admin_url: admin_url.clone(),
            name: name.clone(),
            container,
        };

        let mut admin = PgConnection::connect(&admin_url).await?;
        for statement in [
            format!("CREATE ROLE {name} LOGIN PASSWORD '{password}' NOSUPERUSER NOBYPASSRLS"),
            format!("CREATE DATABASE {name}"),
            format!("REVOKE TEMP ON DATABASE {name} FROM PUBLIC"),
            format!("GRANT CONNECT, CREATE ON DATABASE {name} TO {name}"),
        ] {
            admin.execute(AssertSqlSafe(statement)).await?;
        }
        admin.close().await?;
        let admin_db = PgConnectOptions::from_str(&admin_url)
            .map_err(|_| DbError::InvalidUrl)?
            .database(&name);
        let mut conn = PgConnection::connect_with(&admin_db).await?;
        conn.execute("CREATE EXTENSION IF NOT EXISTS vector")
            .await?;
        conn.close().await?;

        let url = admin_db
            .clone()
            .username(&name)
            .password(&password)
            .to_url_lossy()
            .to_string();
        let db = Db::connect_lazy(&DbSettings {
            url: url.clone(),
            max_connections,
            acquire_timeout: Duration::from_secs(10),
        })?;
        Ok(Self {
            db,
            url,
            admin_url: admin_db.to_url_lossy().to_string(),
            _cleanup: cleanup,
        })
    }

    /// Creates a database with the `core/db` migrations applied.
    ///
    /// # Errors
    ///
    /// Any error creating the database or applying the migrations.
    pub async fn migrated() -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let test_db = Self::new().await?;
        crate::migrate::migrate(test_db.db(), &[crate::core_migrations()]).await?;
        Ok(test_db)
    }

    /// The pool, connected as the test role.
    #[must_use]
    pub fn db(&self) -> &Db {
        &self.db
    }

    /// The connection URL of the test role.
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// An admin URL for the test database, for setting up states the test
    /// role cannot create (such as a superuser role).
    #[must_use]
    pub fn admin_url(&self) -> &str {
        &self.admin_url
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let admin_url = std::mem::take(&mut self.server_admin_url);
        let name = std::mem::take(&mut self.name);
        let container = self.container.take();
        // Drop runs inside the test's runtime; clean up on a fresh one.
        let cleanup = std::thread::spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            runtime.block_on(async {
                // The database and role go with their container.
                if let Some(container) = container {
                    let _ = container.rm().await;
                    return;
                }
                let Ok(mut admin) = PgConnection::connect(&admin_url).await else {
                    return;
                };
                let _ = admin
                    .execute(AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .await;
                let _ = admin
                    .execute(AssertSqlSafe(format!("DROP ROLE IF EXISTS {name}")))
                    .await;
            });
        });
        let _ = cleanup.join();
    }
}

/// Rootless Docker can pick a published port that a client socket on the host
/// already holds; the next attempt gets another port.
async fn retry_port_clash<T, E: Display>(
    mut start: impl AsyncFnMut() -> Result<T, E>,
) -> Result<T, E> {
    for _ in 1..5 {
        match start().await {
            Err(e) if e.to_string().contains("address already in use") => {}
            result => return result,
        }
    }
    start().await
}

/// Starts a throwaway PostgreSQL container; returns its admin URL and handle.
/// Dropping the handle removes the container.
async fn start_container() -> Result<(String, ContainerAsync<GenericImage>), TestcontainersError> {
    let (name, tag) = IMAGE.split_once(':').unwrap_or((IMAGE, "latest"));
    let container = GenericImage::new(name, tag)
        // The image first runs a temporary server that logs to stdout; only
        // the final one logs to stderr.
        .with_wait_for(WaitFor::message_on_stderr(
            "database system is ready to accept connections",
        ))
        .with_env_var("POSTGRES_PASSWORD", "postgres")
        // Throwaway data: kept in memory, so startup does not wait for the disk.
        .with_mount(Mount::tmpfs_mount("/var/lib/postgresql"))
        // Parallel tests start containers at once; the default is 60 s.
        .with_startup_timeout(Duration::from_secs(120))
        // Publish on loopback only; the default is every interface.
        .with_host_config_modifier(|host| {
            let loopback = PortBinding {
                host_ip: Some("127.0.0.1".to_owned()),
                host_port: Some(String::new()),
            };
            host.publish_all_ports = Some(false);
            host.port_bindings = Some([("5432/tcp".to_owned(), Some(vec![loopback]))].into());
        })
        .start()
        .await?;
    let port = container.get_host_port_ipv4(5432.tcp()).await?;
    let url = format!("postgres://postgres:postgres@127.0.0.1:{port}/postgres");
    Ok((url, container))
}

fn container_error(error: &TestcontainersError) -> DbError {
    let message =
        format!("{TEST_DATABASE_URL} is not set and the test container did not start: {error}");
    DbError::Sqlx(sqlx::Error::Configuration(message.into()))
}

#[cfg(test)]
mod tests {
    use super::retry_port_clash;

    const CLASH: &str = "error while calling RootlessKit PortManager.AddPort(): \
                         listen tcp4 127.0.0.1:32836: bind: address already in use";

    /// Starts that fail with `error` `failures` times; returns the result and
    /// the number of attempts.
    async fn start(failures: u32, error: &str) -> (Result<(), String>, u32) {
        let mut attempts = 0;
        let result = retry_port_clash(async || {
            attempts += 1;
            if attempts > failures {
                Ok(())
            } else {
                Err(error.to_owned())
            }
        })
        .await;
        (result, attempts)
    }

    #[tokio::test]
    async fn a_taken_port_is_retried_a_few_times_and_nothing_else_is() {
        assert_eq!(start(2, CLASH).await, (Ok(()), 3));
        assert_eq!(start(9, CLASH).await, (Err(CLASH.to_owned()), 5));
        assert_eq!(start(9, "no such image").await.1, 1);
    }
}
