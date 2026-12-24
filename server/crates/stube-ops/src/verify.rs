use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sqlx::{AssertSqlSafe, Connection, Executor, PgConnection};
use stube_db::{Db, DbSettings, invariants};
use url::Url;
use uuid::Uuid;

use super::{Error, Object, Result, checksum, pg, setting};

#[derive(Deserialize)]
pub(super) struct Manifest {
    format: u32,
    status: String,
    stube_version: String,
    postgres_major: u32,
    applied_set_digest: String,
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

#[derive(Deserialize)]
pub(super) struct Keys {
    pub versions: Vec<Version>,
}

#[derive(Deserialize)]
pub(super) struct Version {
    pub version: u32,
    pub fingerprint: String,
}

fn hexadecimal(value: &str, length: usize) -> bool {
    value.len() == length && value.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn inventory(set: &Path) -> Result<Manifest> {
    let file = super::regular(&set.join("manifest.json"))?;
    let m: Manifest = serde_json::from_reader(file).map_err(|_| Error::Integrity)?;
    let dir = set.join("blobs");
    if m.format != 1
        || m.status != "complete"
        || m.stube_version.is_empty()
        || m.postgres_major < 16
        || !matches!(m.kind.as_str(), "manual" | "scheduled")
        || time::OffsetDateTime::parse(
            &m.created_at,
            &time::format_description::well_known::Rfc3339,
        )
        .is_err()
        || !hexadecimal(&m.applied_set_digest, 64)
        || !hexadecimal(&m.database.sha256, 64)
        || m.database.file != "database.dump"
        || m.database.bytes == 0
        || super::regular(&set.join("database.dump"))?
            .metadata()?
            .len()
            != m.database.bytes
        || m.blobs.mode != "included"
        || m.blobs.count != m.blobs.objects.len()
        || m.rows.is_empty()
        || m.key.versions.is_empty()
        || m.key.versions.iter().any(|k| {
            k.version == 0
                || !k
                    .fingerprint
                    .strip_prefix(&format!("v{}:", k.version))
                    .is_some_and(|s| hexadecimal(s, 16))
        })
        || !m.blobs.metadata.contains_key(Path::new("v1/README.txt"))
    {
        return Err(Error::Integrity);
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
            return Err(Error::Integrity);
        }
        super::regular(&dir.join(path))?;
    }
    let mut total = 0u64;
    for object in &m.blobs.objects {
        if super::regular(&dir.join(object.path()?))?.metadata()?.len() != object.size {
            return Err(Error::Integrity);
        }
        total = total.checked_add(object.size).ok_or(Error::Integrity)?;
    }
    if total != m.blobs.bytes {
        return Err(Error::Integrity);
    }
    Ok(m)
}

pub(super) async fn inspect(set: &Path) -> Result<Manifest> {
    let m = inventory(set)?;
    let dump = set.join("database.dump");
    if checksum(&dump)? != m.database.sha256 {
        return Err(Error::Integrity);
    }
    pg::list(&dump).await?;
    for (path, expected) in &m.blobs.metadata {
        if checksum(&set.join("blobs").join(path))? != *expected {
            return Err(Error::Integrity);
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

pub(super) async fn load(
    set: &Path,
    manifest: &Manifest,
    app: &Url,
    admin: &mut PgConnection,
) -> Result<()> {
    let db = Db::connect_lazy(&DbSettings {
        url: app.to_string(),
        max_connections: 1,
        acquire_timeout: Duration::from_secs(10),
    })
    .map_err(|_| Error::Config)?;
    invariants::check_role(&db)
        .await
        .map_err(|_| Error::Config)?;
    // Schema-filtered dumps omit the extension supplying the UUID GIN operator class.
    admin
        .execute("CREATE EXTENSION IF NOT EXISTS btree_gin WITH SCHEMA public")
        .await?;
    pg::restore(app, &set.join("database.dump")).await?;
    invariants::check_schema(&db)
        .await
        .map_err(|_| Error::Integrity)?;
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
        return Err(Error::Integrity);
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
        return Err(Error::Integrity);
    }
    let rows = counts(&mut inventory).await?;
    inventory.rollback().await?;
    db.pool().close().await;
    if rows != manifest.rows {
        return Err(Error::Integrity);
    }
    Ok(())
}

async fn scratch(set: &Path, m: &Manifest, app: &Url, admin: &Url) -> Result<()> {
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    conn.execute("CREATE EXTENSION vector").await?;
    load(set, m, app, &mut conn).await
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
        admin.set_path(&db);
        conn.execute(AssertSqlSafe(format!("CREATE DATABASE {db}")))
            .await?;
        let mut created = false;
        let result = async {
            // Generate the short-lived password inside PostgreSQL so it
            // never appears in a client SQL statement or process arguments.
            conn.execute(AssertSqlSafe(format!(
                "DO $$ DECLARE pw text := gen_random_uuid()::text;
                 BEGIN
                   EXECUTE format('CREATE ROLE {db} LOGIN PASSWORD %L VALID UNTIL %L',
                                  pw, now() + interval '1 day');
                   PERFORM set_config('stube.drill_password', pw, false);
                 END $$"
            )))
            .await?;
            created = true;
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
        let mut conn = PgConnection::connect(admin.as_str()).await?;
        if created {
            conn.execute(AssertSqlSafe(format!("ALTER ROLE {db} NOLOGIN")))
                .await?;
        }
        conn.execute(AssertSqlSafe(format!("DROP DATABASE {db} WITH (FORCE)")))
            .await?;
        if created {
            conn.execute(AssertSqlSafe(format!("DROP ROLE {db}")))
                .await?;
        }
        result?;
    }
    Ok(set.to_owned())
}
