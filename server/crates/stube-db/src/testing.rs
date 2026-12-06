//! A throwaway database per test.
//!
//! Uses the server named by `STUBE_TEST_DATABASE_URL` (an admin URL) when
//! set, else starts a `pgvector/pgvector:pg16` container with the `docker`
//! command (removed again when the test ends). Each [`TestDb`]
//! creates its own database and a login role that is neither superuser nor
//! `BYPASSRLS` and has no `TEMP` privilege, and drops both when dropped.

use std::time::Duration;

use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Connection, Executor};
use url::Url;

use crate::{Db, DbError, DbSettings};

/// The environment variable naming an admin URL of a test server.
pub const TEST_DATABASE_URL: &str = "STUBE_TEST_DATABASE_URL";

/// A database and role created for one test and dropped with it.
#[derive(Debug)]
pub struct TestDb {
    db: Db,
    url: String,
    admin_url: String,
    name: String,
    container: Option<String>,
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
            let (url, container) = start_container().await?;
            (url, Some(container))
        };
        let name = format!("stube_test_{}", uuid::Uuid::now_v7().simple());
        let password = uuid::Uuid::now_v7().simple().to_string();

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
        let admin_in_db = with_database(&admin_url, &name, None)?;
        let mut conn = PgConnection::connect(&admin_in_db).await?;
        conn.execute("CREATE EXTENSION IF NOT EXISTS vector")
            .await?;
        conn.close().await?;

        let url = with_database(&admin_url, &name, Some((&name, &password)))?;
        let db = Db::connect_lazy(&DbSettings {
            url: url.clone(),
            max_connections,
            acquire_timeout: Duration::from_secs(10),
        })?;
        Ok(Self {
            db,
            url,
            admin_url,
            name,
            container,
        })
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
    ///
    /// # Errors
    ///
    /// [`DbError::InvalidUrl`] when the admin URL cannot be parsed.
    pub fn admin_url(&self) -> Result<String, DbError> {
        with_database(&self.admin_url, &self.name, None)
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let admin_url = self.admin_url.clone();
        let name = self.name.clone();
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
            if let Some(id) = container {
                let _ = std::process::Command::new("docker")
                    .args(["rm", "--force", &id])
                    .output();
            }
        });
        let _ = cleanup.join();
    }
}

/// `url` with its database replaced, and its credentials when given.
fn with_database(url: &str, database: &str, user: Option<(&str, &str)>) -> Result<String, DbError> {
    let mut url = Url::parse(url).map_err(|_| DbError::InvalidUrl)?;
    url.set_path(database);
    if let Some((name, password)) = user {
        url.set_username(name).map_err(|()| DbError::InvalidUrl)?;
        url.set_password(Some(password))
            .map_err(|()| DbError::InvalidUrl)?;
    }
    Ok(url.into())
}

/// Starts a throwaway PostgreSQL container; returns its admin URL and id.
async fn start_container() -> Result<(String, String), DbError> {
    let docker = |args: &[&str]| {
        let output = std::process::Command::new("docker").args(args).output();
        match output {
            Ok(o) if o.status.success() => Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned()),
            Ok(o) => Err(container_error(&String::from_utf8_lossy(&o.stderr))),
            Err(e) => Err(container_error(&format!(
                "{TEST_DATABASE_URL} is not set and docker is unavailable: {e}"
            ))),
        }
    };
    let id = docker(&[
        "run",
        "--detach",
        "--rm",
        "--env",
        "POSTGRES_PASSWORD=postgres",
        "--publish",
        "127.0.0.1::5432",
        "pgvector/pgvector:pg16",
    ])?;
    let address = docker(&["port", &id, "5432/tcp"])?;
    let url = format!("postgres://postgres:postgres@{address}/postgres");
    // The image restarts the server once after initialization; wait until
    // it accepts connections twice in a row.
    let mut ready = 0;
    for _ in 0..150 {
        if PgConnection::connect(&url).await.is_ok() {
            ready += 1;
            if ready == 2 {
                return Ok((url, id));
            }
        } else {
            ready = 0;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let _ = docker(&["rm", "--force", &id]);
    Err(container_error("the test container did not become ready"))
}

fn container_error(message: &str) -> DbError {
    DbError::Sqlx(sqlx::Error::Configuration(message.to_owned().into()))
}
