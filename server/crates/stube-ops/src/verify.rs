use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use stube_db::{Db, DbSettings, invariants};
use url::Url;
use uuid::Uuid;

use super::{Error, Object, Result, checksum, damaged, finish, pg, setting};

#[derive(Deserialize)]
pub(super) struct Manifest {
    format: u32,
    status: String,
    pub(super) stube_version: String,
    postgres_major: u32,
    pub(super) applied_set_digest: String,
    pub kind: String,
    pub created_at: String,
    database: Dump,
    pub blobs: Blobs,
    rows: BTreeMap<String, i64>,
    pub key: Keys,
}

#[derive(Deserialize)]
struct Dump {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize)]
pub(super) struct Blobs {
    mode: String,
    count: usize,
    bytes: u64,
    pub objects: Vec<Object>,
    pub metadata: BTreeMap<PathBuf, String>,
}

impl Blobs {
    /// Whether the set carries the files, not only the database.
    pub(super) fn included(&self) -> bool {
        self.mode == "included"
    }
}

#[derive(Deserialize)]
pub(super) struct Keys {
    pub versions: Vec<Version>,
}

#[derive(Deserialize)]
pub(super) struct Version {
    pub version: u32,
    pub fingerprint: String,
}

/// A set carries its files (`included`) or none, which only a `pre-upgrade` set does.
fn blobs_fit(m: &Manifest) -> bool {
    let blobs = &m.blobs;
    match blobs.mode.as_str() {
        "included" => {
            m.kind != "pre-upgrade"
                && blobs.count == blobs.objects.len()
                && blobs.metadata.contains_key(Path::new("v1/README.txt"))
        }
        "none" => {
            m.kind == "pre-upgrade"
                && blobs.count == 0
                && blobs.bytes == 0
                && blobs.objects.is_empty()
                && blobs.metadata.is_empty()
        }
        _ => false,
    }
}

fn hexadecimal(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn inventory(set: &Path) -> Result<Manifest> {
    read_inventory(set, "manifest.json")
}

fn read_inventory(set: &Path, name: &str) -> Result<Manifest> {
    let manifest = set.join(name);
    let file = super::regular(&manifest)?;
    let m: Manifest = serde_json::from_reader(file).map_err(|_| damaged(&manifest))?;
    let dir = set.join("blobs");
    if m.format != 1
        || m.status != "complete"
        || m.stube_version.is_empty()
        || m.postgres_major < 16
        || !matches!(m.kind.as_str(), "manual" | "scheduled" | "pre-upgrade")
        || time::OffsetDateTime::parse(
            &m.created_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_err()
        || !hexadecimal(&m.applied_set_digest, 64)
        || !hexadecimal(&m.database.sha256, 64)
        || m.database.file != "database.dump"
        || m.database.bytes == 0
        || !blobs_fit(&m)
        || m.rows.is_empty()
        || m.key.versions.is_empty()
        || m.key.versions.iter().any(|k| {
            k.version == 0
                || !k
                    .fingerprint
                    .strip_prefix(&format!("v{}:", k.version))
                    .is_some_and(|s| hexadecimal(s, 16))
        })
    {
        return Err(damaged(&manifest));
    }
    let dump = set.join("database.dump");
    if super::regular(&dump)?.metadata()?.len() != m.database.bytes {
        return Err(damaged(&dump));
    }
    for (path, expected) in &m.blobs.metadata {
        let valid = match path
            .to_str()
            .unwrap_or_default()
            .split('/')
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["v1", "README.txt"] => true,
            ["v1", home, "manifest.jsonl" | "household.json"] => Uuid::parse_str(home).is_ok(),
            _ => false,
        };
        if !valid || !hexadecimal(expected, 64) {
            return Err(damaged(&manifest));
        }
        super::regular(&dir.join(path))?;
    }
    let mut total = 0u64;
    for object in &m.blobs.objects {
        let path = dir.join(object.path()?);
        if super::regular(&path)?.metadata()?.len() != object.size {
            return Err(damaged(&path));
        }
        total = total
            .checked_add(object.size)
            .ok_or_else(|| damaged(&manifest))?;
    }
    if total != m.blobs.bytes {
        return Err(damaged(&manifest));
    }
    Ok(m)
}

pub(super) async fn inspect(set: &Path) -> Result<Manifest> {
    inspect_manifest(set, "manifest.json").await
}

pub(super) async fn inspect_manifest(set: &Path, name: &str) -> Result<Manifest> {
    let m = read_inventory(set, name)?;
    let dump = set.join("database.dump");
    if checksum(&dump)? != m.database.sha256 {
        return Err(damaged(&dump));
    }
    pg::list(&dump).await?;
    for (path, expected) in &m.blobs.metadata {
        let path = set.join("blobs").join(path);
        if checksum(&path)? != *expected {
            return Err(damaged(&path));
        }
    }
    for object in &m.blobs.objects {
        object.check(&set.join("blobs").join(object.path()?))?;
    }
    Ok(m)
}

pub(super) async fn counts(conn: &mut PgConnection) -> Result<BTreeMap<String, i64>> {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I',schemaname,tablename) FROM pg_tables
         WHERE schemaname='core' OR starts_with(schemaname,'m_') ORDER BY 1",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut rows = BTreeMap::new();
    for table in tables {
        // Both identifiers are quoted by PostgreSQL's format(%I).
        let n = sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&mut *conn)
            .await?;
        rows.insert(table, n);
    }
    Ok(rows)
}

pub(super) fn credentials() -> Result<(Url, Url)> {
    let path = setting("STUBE_OPS__SECRETS_DIR", "/keys/db").join("app.url");
    let app = Url::parse(fs::read_to_string(path)?.trim()).map_err(|_| Error::Config)?;
    if app.username() != "stube" || app.query().is_some() {
        return Err(Error::Config);
    }
    if app.host_str() != std::env::var("STUBE_OPS__DB_HOST").ok().as_deref()
        || app.port().unwrap_or(5432)
            != std::env::var("STUBE_OPS__DB_PORT")
                .unwrap_or_else(|_| "5432".into())
                .parse::<u16>()
                .map_err(|_| Error::Config)?
        || app.path() != "/stube"
    {
        return Err(Error::Config);
    }
    let mut admin = app.clone();
    admin
        .set_username(&std::env::var("STUBE_OPS__ADMIN_USER").map_err(|_| Error::Config)?)
        .map_err(|()| Error::Config)?;
    let password = fs::read_to_string(
        std::env::var_os("STUBE_OPS__ADMIN_PASSWORD_FILE").ok_or(Error::Config)?,
    )?;
    admin
        .set_password(Some(password.trim()))
        .map_err(|()| Error::Config)?;
    Ok((app, admin))
}

/// The restored `table` does not hold what the manifest records.
fn wrong(table: &str) -> Error {
    Error::Integrity(format!("{table} differs from manifest.json"))
}

pub(super) async fn load(set: &Path, manifest: &Manifest, app: &Url, admin: &Url) -> Result<()> {
    let db = Db::connect_lazy(&DbSettings {
        url: app.to_string(),
        max_connections: 1,
        acquire_timeout: Duration::from_secs(10),
    })
    .map_err(|_| Error::Config)?;
    invariants::check_role(&db)
        .await
        .map_err(|_| Error::Config)?;
    finish::mark(admin).await?;
    // Schema-filtered dumps omit the extension supplying the UUID GIN operator class.
    PgConnection::connect(admin.as_str())
        .await?
        .execute("CREATE EXTENSION IF NOT EXISTS btree_gin WITH SCHEMA public")
        .await?;
    pg::restore(app, &set.join("database.dump")).await?;
    invariants::check_schema(&db)
        .await
        .map_err(|e| Error::Integrity(e.to_string()))?;
    // Only the offline owner reads restored data. The exclusive locks and
    // FORCE changes disappear together on rollback, including on errors.
    let mut inventory = db.pool().begin().await?;
    let forced: Vec<String> = sqlx::query_scalar(
        "SELECT format('%I.%I', nspname, relname) FROM pg_class
         JOIN pg_namespace ON pg_namespace.oid = relnamespace
         WHERE relforcerowsecurity AND (nspname='core' OR starts_with(nspname,'m_'))",
    )
    .fetch_all(&mut *inventory)
    .await?;
    for table in forced {
        inventory
            .execute(AssertSqlSafe(format!(
                "ALTER TABLE ONLY {table} NO FORCE ROW LEVEL SECURITY"
            )))
            .await?;
    }
    if manifest.blobs.included() {
        let mut objects = BTreeMap::new();
        for object in &manifest.blobs.objects {
            objects.insert((object.household, object.hash.as_str()), object.size);
        }
        let restored: Vec<(Uuid, String, i64)> = sqlx::query_as(
            "SELECT household_id,encode(hash,'hex'),size FROM core.blobs WHERE state='present'",
        )
        .fetch_all(&mut *inventory)
        .await?;
        if restored.len() != objects.len()
            || restored.iter().any(|(id, hash, size)| {
                objects.get(&(*id, hash.as_str())).copied() != u64::try_from(*size).ok()
            })
        {
            return Err(wrong("core.blobs"));
        }
    }
    let keys:Vec<(i32,String)>=sqlx::query_as(
        "SELECT version,left(encode(sha256(key_check),'hex'),16) FROM core.sealing_keys ORDER BY version"
    ).fetch_all(&mut *inventory).await?;
    if keys.len() != manifest.key.versions.len()
        || keys
            .iter()
            .zip(&manifest.key.versions)
            .any(|((version, digest), key)| {
                u32::try_from(*version) != Ok(key.version)
                    || format!("v{version}:{digest}") != key.fingerprint
            })
    {
        return Err(wrong("core.sealing_keys"));
    }
    let rows = counts(&mut inventory).await?;
    inventory.rollback().await?;
    db.pool().close().await;
    if rows != manifest.rows {
        let table = manifest
            .rows
            .keys()
            .chain(rows.keys())
            .find(|table| rows.get(*table) != manifest.rows.get(*table));
        return Err(wrong(table.map_or("a table", String::as_str)));
    }
    Ok(())
}

async fn scratch(set: &Path, m: &Manifest, app: &Url, admin: &Url) -> Result<()> {
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    conn.execute("CREATE EXTENSION vector").await?;
    load(set, m, app, admin).await?;
    finish::finish(admin, &m.created_at).await
}

// A disconnected backend may still commit CREATE DATABASE. A session
// lock survives those commits and is released when the backend exits.
async fn drill_lock(conn: &mut PgConnection, db: &str) -> Result<()> {
    sqlx::query("SELECT pg_advisory_lock(hashtextextended($1, 0))")
        .bind(db)
        .execute(conn)
        .await?;
    Ok(())
}

async fn cleanup(admin: &Url, db: &str, role: bool) -> Result<()> {
    for _ in 0..2 {
        let Ok(mut conn) = PgConnection::connect(admin.as_str()).await else {
            continue;
        };
        if !matches!(
            tokio::time::timeout(Duration::from_secs(30), drill_lock(&mut conn, db)).await,
            Ok(Ok(()))
        ) {
            continue;
        }
        if role {
            // Even if disabling the login fails, try both drops.
            let _ = conn
                .execute(AssertSqlSafe(format!("ALTER ROLE {db} NOLOGIN")))
                .await;
        }
        let removed = conn
            .execute(AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {db} WITH (FORCE)"
            )))
            .await
            .is_ok();
        let retired = !role
            || conn
                .execute(AssertSqlSafe(format!("DROP ROLE IF EXISTS {db}")))
                .await
                .is_ok();
        if removed && retired {
            return Ok(());
        }
    }
    Err(Error::Database)
}

fn finish(db: &str, verified: Result<()>, cleaned: Result<()>) -> Result<()> {
    if cleaned.is_err() {
        let _ = writeln!(
            std::io::stderr(),
            "scratch cleanup failed. Check database and role {db} before retrying"
        );
    }
    verified.and(cleaned)
}

pub(super) async fn verify(path: &str, deep: bool) -> Result<PathBuf> {
    let set = Path::new(path);
    let m = inspect(set).await?;
    if deep {
        let (mut app, mut admin) = credentials()?;
        let mut conn = PgConnection::connect(admin.as_str()).await?;
        let db = format!("stube_drill_{}", Uuid::now_v7().simple());
        app.set_username(&db).map_err(|()| Error::Config)?;
        app.set_path(&db);
        drill_lock(&mut conn, &db).await?;
        if let Err(error) = conn
            .execute(AssertSqlSafe(format!("CREATE DATABASE {db}")))
            .await
        {
            // A server rejection (including a name collision) owns nothing.
            // A lost response may follow a committed CREATE DATABASE.
            if error.as_database_error().is_none() {
                drop(conn);
                finish(&db, Err(Error::Database), cleanup(&admin, &db, false).await)?;
            }
            return Err(Error::Database);
        }
        admin.set_path(&db);
        let mut created = false;
        let result = async {
            // Mark the role for cleanup before COMMIT so even a lost
            // commit response cannot strand a successfully created login.
            let mut tx = conn.begin().await?;
            // Generate the short-lived password inside PostgreSQL so it
            // never appears in a client SQL statement or process arguments.
            tx.execute(AssertSqlSafe(format!(
                "DO $$ DECLARE pw text := gen_random_uuid()::text;
                 BEGIN
                   EXECUTE format('CREATE ROLE {db} LOGIN PASSWORD %L VALID UNTIL %L',
                                  pw, now() + interval '1 day');
                   PERFORM set_config('stube.drill_password', pw, false);
                 END $$"
            )))
            .await?;
            created = true;
            tx.commit().await?;
            let password: String =
                sqlx::query_scalar("SELECT current_setting('stube.drill_password')")
                    .fetch_one(&mut conn)
                    .await?;
            app.set_password(Some(&password))
                .map_err(|()| Error::Config)?;
            conn.execute(AssertSqlSafe(format!(
                "REVOKE ALL ON DATABASE {db} FROM PUBLIC;
                 GRANT CONNECT, CREATE ON DATABASE {db} TO {db}"
            )))
            .await?;
            scratch(set, &m, &app, &admin).await
        }
        .await;
        // The provisioning connection may have expired while pg_restore ran.
        drop(conn);
        admin.set_path("/stube");
        finish(&db, result, cleanup(&admin, &db, created).await)?;
    }
    Ok(set.to_owned())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[tokio::test]
    async fn a_set_the_server_may_not_read_is_not_called_damaged() -> Result<()> {
        let dir = crate::temp()?;
        let manifest = dir.path().join("manifest.json");
        fs::write(&manifest, "{}")?;
        fs::set_permissions(&manifest, fs::Permissions::from_mode(0o000))?;
        // Root reads any file, so there is nothing to deny.
        if fs::File::open(&manifest).is_ok() {
            return Ok(());
        }
        let set = dir.path().display().to_string();
        let Err(error) = verify(&set, false).await else {
            return Err(Error::Config);
        };
        let (status, message) = crate::explain(error, &["backup", "verify"]);
        assert_eq!(status, 1, "{message}");
        assert!(
            message.contains("permission denied") && message.contains("manifest.json"),
            "{message}"
        );
        assert!(!message.contains("checksum mismatch"), "{message}");
        Ok(())
    }

    #[test]
    fn cleanup_failure_preserves_verification_error() {
        assert!(matches!(
            finish("drill", Err(wrong("t")), Err(Error::Database)),
            Err(Error::Integrity(_))
        ));
        assert!(matches!(
            finish("drill", Ok(()), Err(Error::Database)),
            Err(Error::Database)
        ));
    }
}
