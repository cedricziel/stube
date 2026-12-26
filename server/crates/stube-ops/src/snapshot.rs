use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};
use time::{OffsetDateTime, format_description::well_known::Rfc3339, macros::format_description};
use url::Url;
use uuid::Uuid;

use super::{Error, Object, Result, checksum, copy, data, directory, pg, private, root, setting};

pub(super) async fn connect() -> Result<(Url, PgConnection)> {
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

/// A digest of the applied migrations, which says what state of the schema a set holds.
pub(super) async fn applied_digest(conn: &mut PgConnection) -> Result<String> {
    Ok(sqlx::query_scalar("SELECT encode(sha256(convert_to(string_agg(source || ':' || version || ':' || encode(checksum,'hex'), E'\\n' ORDER BY source,version),'UTF8')),'hex') FROM core.schema_migrations").fetch_one(conn).await?)
}

pub(super) async fn create(kind: &str, previous: Option<&Path>) -> Result<PathBuf> {
    let lock = File::open(root())?;
    lock.try_lock().map_err(|_| Error::Running)?;
    let result = attempt(kind, previous)
        .await
        .map_err(|error| cause(error, None));
    record(&root(), matches!(result, Err(Error::Full)));
    result
}

/// One backup run; a failed one leaves no set behind.
async fn attempt(kind: &str, previous: Option<&Path>) -> Result<PathBuf> {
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
        // Ask before removing the half-made set, which frees its space again.
        let error = cause(error, free(&set));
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
    pg::dump(url, snapshot, output.try_clone()?).await?;
    output.sync_all()?;
    let keys: Vec<(i32, String)> = sqlx::query_as("SELECT version, left(encode(sha256(key_check),'hex'),16) FROM core.sealing_keys ORDER BY version").fetch_all(&mut *tx).await?;
    if keys.is_empty() {
        return Err(Error::Config);
    }
    let versions: Vec<_> = keys
        .into_iter()
        .map(|(v, f)| json!({"version":v,"fingerprint":format!("v{v}:{f}")}))
        .collect();
    let digest = applied_digest(&mut tx).await?;
    let rows = super::verify::counts(&mut tx).await?;
    // A copy made before an update holds the database only; the files stay where they are.
    let blobs = if kind == "pre-upgrade" {
        json!({"metadata":{},"mode":"none","count":0,"bytes":0,"objects":[]})
    } else {
        objects(&mut tx, set, previous).await?
    };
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
    super::verify::inspect_manifest(set, ".manifest").await?;
    fs::rename(tmp, set.join("manifest.json"))?;
    File::open(set)?.sync_all()?;
    Ok(())
}

/// Left on the destination while its last backup attempt failed because it was full.
/// Empty, so it can be made when no data block is left; its time is when that happened.
const FULL_MARK: &str = ".stube-backup-full";

/// With less than this free, the write that failed cannot have had room.
const NO_ROOM: u64 = 64 * 1024;

/// The error to report for a failed run that left `free` bytes on the destination.
fn cause(error: Error, free: Option<u64>) -> Error {
    match error {
        Error::Storage(e)
            if matches!(
                e.kind(),
                io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
            ) =>
        {
            Error::Full
        }
        // `pg_dump` only says that it failed.
        Error::Database if free.is_some_and(|bytes| bytes < NO_ROOM) => Error::Full,
        other => other,
    }
}

/// The bytes this user can still write below `dir`, when the filesystem tells.
fn free(dir: &Path) -> Option<u64> {
    let stat = rustix::fs::statvfs(dir).ok()?;
    Some(stat.f_bavail.saturating_mul(stat.f_frsize))
}

/// Records in the database how a run went, for the server to tell an admin. A run that
/// found another one at work made no attempt. It never fails the run.
pub(super) async fn report<T>(result: &Result<T>) {
    let outcome = match result {
        Ok(_) => "ok",
        Err(Error::Running) => return,
        Err(Error::Full) => "full",
        Err(_) => "failed",
    };
    let recorded = async {
        let (_, mut conn) = connect().await?;
        sqlx::query("SELECT core.record_backup_outcome($1)")
            .bind(outcome)
            .execute(&mut conn)
            .await?;
        Result::Ok(())
    };
    if recorded.await.is_err() {
        let _ = writeln!(
            io::stderr(),
            "stube: could not record the backup's outcome in the database, so the server \
             does not show it"
        );
    }
}

/// Sets or clears the mark in `root`. It only informs, so failing to write it is logged.
fn record(root: &Path, full: bool) {
    let mark = root.join(FULL_MARK);
    let done = if full {
        File::create(&mark).map(drop)
    } else {
        match fs::remove_file(&mark) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    };
    if let Err(error) = done {
        let _ = writeln!(
            io::stderr(),
            "stube: could not update {}: {error}",
            mark.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn a_full_destination_is_named_only_when_certain() {
        let is_full = |error, free| matches!(cause(error, free), Error::Full);
        for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
            assert!(is_full(Error::Storage(kind.into()), None));
        }
        assert!(is_full(Error::Database, Some(0)));
        // `pg_dump` can fail for any reason while there is room.
        assert!(!is_full(Error::Database, Some(1 << 30)));
        assert!(!is_full(Error::Database, None));
        assert!(!is_full(
            Error::Storage(ErrorKind::PermissionDenied.into()),
            Some(0)
        ));
        assert!(!is_full(Error::Config, Some(0)));
    }

    #[test]
    fn the_full_mark_follows_the_last_attempt() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mark = dir.path().join(".stube-backup-full");
        record(dir.path(), false);
        assert!(!mark.exists());
        record(dir.path(), true);
        record(dir.path(), true);
        assert_eq!(fs::metadata(&mark)?.len(), 0);
        record(dir.path(), false);
        assert!(!mark.exists());
        Ok(())
    }
}
