use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use time::{OffsetDateTime, format_description::well_known::Rfc3339, macros::format_description};
use url::Url;
use uuid::Uuid;

use super::{Error, Object, Result, checksum, copy, data, directory, pg, private, root, setting};

async fn connect() -> Result<(Url, PgConnection)> {
    let path = setting("STUBE_OPS__SECRETS_DIR", "/keys/db").join("backup.url");
    let url = Url::parse(fs::read_to_string(path)?.trim()).map_err(|_| Error::Config)?;
    if url.username() != "stube_backup" || url.query().is_some() {
        return Err(Error::Config);
    }
    let mut conn = PgConnection::connect(url.as_str()).await?;
    let safe: bool = sqlx::query_scalar("SELECT rolbypassrls AND NOT (rolsuper OR rolcreaterole OR rolcreatedb OR rolreplication)
        AND pg_has_role('pg_read_all_data','USAGE')
        AND NOT has_database_privilege(current_database(),'CREATE,TEMP')
        AND NOT EXISTS (SELECT FROM pg_namespace WHERE has_schema_privilege(oid,'CREATE'))
        AND NOT EXISTS (SELECT FROM pg_class WHERE CASE WHEN relkind='S' THEN has_sequence_privilege(oid,'UPDATE,USAGE') ELSE false END)
        AND NOT EXISTS (SELECT FROM pg_class WHERE relnamespace <> 'pg_catalog'::regnamespace
            AND relkind IN ('r','p','v','f') AND
            (has_table_privilege(oid,'INSERT,UPDATE,DELETE,TRUNCATE,TRIGGER')
            OR has_any_column_privilege(oid,'INSERT,UPDATE')))
        AND NOT EXISTS (SELECT FROM pg_roles WHERE rolname NOT IN ('stube_backup','pg_read_all_data') AND pg_has_role(oid,'MEMBER'))
        FROM pg_roles WHERE rolname=current_user").fetch_one(&mut conn).await?;
    if !safe {
        return Err(Error::Config);
    }
    Ok((url, conn))
}

async fn objects(conn: &mut PgConnection, set: &Path, previous: Option<&Path>) -> Result<Value> {
    let rows: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT household_id,encode(hash,'hex'),size FROM core.blobs WHERE state='present'",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut list = Vec::new();
    let mut bytes = 0u64;
    let blobs = set.join("blobs");
    for (household, hash, size) in rows {
        let obj = Object {
            household,
            hash,
            size: size
                .try_into()
                .map_err(|_| Error::Integrity("a blob size in core.blobs".to_owned()))?,
        };
        let path = obj.path()?;
        let dest = blobs.join(&path);
        let source = data().join(&path);
        if !source.is_file() {
            return Err(super::damaged(&source));
        }
        let mut linked = false;
        if let Some(previous) = previous {
            let old = previous.join("blobs").join(&path);
            if obj.check(&old).is_ok() {
                directory(dest.parent().ok_or(Error::Config)?, true)?;
                linked = fs::hard_link(old, &dest).is_ok();
            }
        }
        if !linked {
            copy(&source, &dest)?;
        }
        obj.check(&dest)?;
        bytes += obj.size;
        list.push(obj);
    }
    let mut metadata = std::collections::BTreeMap::new();
    let homes: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM core.households")
        .fetch_all(&mut *conn)
        .await?;
    for home in homes {
        for name in ["household.json", "manifest.jsonl"] {
            let path = Path::new("v1").join(home.to_string()).join(name);
            if data().join(&path).try_exists()? {
                copy(&data().join(&path), &blobs.join(&path))?;
                metadata.insert(path.clone(), checksum(&blobs.join(path))?);
            }
        }
    }
    let readme = "v1/README.txt";
    copy(&data().join(readme), &blobs.join(readme))?;
    metadata.insert(PathBuf::from(readme), checksum(&blobs.join(readme))?);
    Ok(
        json!({"metadata":metadata,"mode":"included","count":list.len(),"bytes":bytes,"objects":list}),
    )
}

pub(super) async fn create(kind: &str, previous: Option<&Path>) -> Result<PathBuf> {
    let lock = File::open(root())?;
    lock.try_lock().map_err(|_| Error::Config)?;
    let (url, mut conn) = connect().await?;
    let mut tx = conn.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let (snapshot, major): (String, i32) = sqlx::query_as(
        "SELECT pg_export_snapshot(),current_setting('server_version_num')::int/10000",
    )
    .fetch_one(&mut *tx)
    .await?;
    let now = OffsetDateTime::now_utc();
    let timestamp = now
        .format(format_description!(
            "[year][month][day]T[hour][minute][second].[subsecond]Z"
        ))
        .map_err(|_| Error::Config)?;
    let version = env!("CARGO_PKG_VERSION");
    let parent = root().join(kind);
    directory(&parent, true)?;
    let set = parent.join(format!("{timestamp}-{version}"));
    // Fails when the directory exists, so what follows only ever removes this run's own.
    directory(&set, false)?;
    let written = write(kind, &set, previous, now, &url, &snapshot, major, tx).await;
    if let Err(error) = written {
        // The first failure is the one to report.
        let _ = fs::remove_dir_all(&set);
        return Err(error);
    }
    Ok(set)
}

/// Fills the new directory `set`, the manifest last.
#[expect(
    clippy::too_many_arguments,
    reason = "the second half of `create`, split so that its failure can be cleaned up"
)]
async fn write(
    kind: &str,
    set: &Path,
    previous: Option<&Path>,
    now: OffsetDateTime,
    url: &Url,
    snapshot: &str,
    major: i32,
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    let dump = set.join("database.dump");
    let output = private(&dump)?;
    // Check the same snapshot as the dump. Asking pg_dump for an absent
    // extension would break backups on servers with word search alone.
    let trigram: bool =
        sqlx::query_scalar("SELECT to_regclass('core.search_documents_title_trgm') IS NOT NULL")
            .fetch_one(&mut *tx)
            .await?;
    pg::dump(url, snapshot, trigram, output.try_clone()?).await?;
    output.sync_all()?;
    let keys: Vec<(i32, String)> = sqlx::query_as("SELECT version, left(encode(sha256(key_check),'hex'),16) FROM core.sealing_keys ORDER BY version").fetch_all(&mut *tx).await?;
    if keys.is_empty() {
        return Err(Error::Config);
    }
    let versions: Vec<_> = keys
        .into_iter()
        .map(|(v, f)| json!({"version":v,"fingerprint":format!("v{v}:{f}")}))
        .collect();
    let digest: String = sqlx::query_scalar("SELECT encode(sha256(convert_to(string_agg(source || ':' || version || ':' || encode(checksum,'hex'), E'\\n' ORDER BY source,version),'UTF8')),'hex') FROM core.schema_migrations").fetch_one(&mut *tx).await?;
    let rows = super::verify::counts(&mut tx).await?;
    let blobs = objects(&mut tx, set, previous).await?;
    tx.commit().await?;
    let manifest = json!({
        "format":1,"kind":kind,"status":"complete","stube_version":version,
        "created_at":now.format(&Rfc3339).map_err(|_|Error::Config)?,
        "postgres_major":major,"applied_set_digest":digest,
        "database":{"file":"database.dump","bytes":output.metadata()?.len(),"sha256":checksum(&dump)?},
        "rows":rows,"blobs":blobs,"key":{"versions":versions}
    });
    let tmp = set.join(".manifest");
    let mut file = private(&tmp)?;
    file.write_all(manifest.to_string().as_bytes())?;
    file.sync_all()?;
    fs::rename(tmp, set.join("manifest.json"))?;
    File::open(set)?.sync_all()?;
    Ok(())
}
