use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use stube_db::sealer::KeyRing;

use super::{
    Error, KnownMigrations, Object, Result, copy, data, directory, finish, newer, setting, verify,
};

fn check_key(manifest: &verify::Manifest, key: &str) -> Result<()> {
    let ring = KeyRing::parse(key).map_err(|_| Error::Key)?;
    let latest = manifest
        .key
        .versions
        .iter()
        .map(|v| v.version)
        .max()
        .ok_or(Error::Key)?;
    for v in &manifest.key.versions {
        if v.version != latest && !ring.versions().contains(&v.version) {
            continue;
        }
        let check = ring.key_check(v.version).ok_or(Error::Key)?;
        let digest = super::hex(&Sha256::digest(check));
        if v.fingerprint != format!("v{}:{}", v.version, &digest[..16]) {
            return Err(Error::Key);
        }
    }
    Ok(())
}

async fn empty(conn: &mut PgConnection) -> Result<()> {
    let sessions: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_stat_activity
        WHERE datname=current_database() AND usename='stube'",
    )
    .fetch_one(&mut *conn)
    .await?;
    if sessions != 0 {
        return Err(Error::Busy(sessions));
    }
    let occupied: bool = sqlx::query_scalar("SELECT EXISTS (
        SELECT FROM pg_class c JOIN pg_namespace n ON c.relnamespace=n.oid
        WHERE n.nspname NOT IN ('pg_catalog','information_schema') AND NOT starts_with(n.nspname,'pg_')
        AND c.relkind IN ('r','p','v','m','S','f') AND NOT EXISTS (
            SELECT FROM pg_depend d WHERE d.classid='pg_class'::regclass
            AND d.objid=c.oid AND d.deptype='e'))").fetch_one(conn).await?;
    if occupied {
        return Err(Error::Occupied);
    }
    Ok(())
}

/// A set without files can only be restored onto the file store it was made with.
fn needs_files(manifest: &verify::Manifest, keep_files: bool) -> Result<()> {
    if manifest.blobs.included() || keep_files {
        Ok(())
    } else {
        Err(Error::KeepFiles)
    }
}

/// The stored files the restored database lists whose content is not in `store`, as
/// `household/hash`, and how many there are. A file counts as there when its size is right.
fn missing(objects: &[Object], store: &Path) -> (usize, Vec<String>) {
    let gone: Vec<&Object> = objects
        .iter()
        .filter(|object| {
            object
                .path()
                .ok()
                .and_then(|path| fs::metadata(store.join(path)).ok())
                .is_none_or(|meta| !meta.is_file() || meta.len() != object.size)
        })
        .collect();
    let first = gone
        .iter()
        .take(10)
        .map(|object| format!("{}/{}", object.household, object.hash))
        .collect();
    (gone.len(), first)
}

/// What the restored database says is stored.
async fn stored(admin: &url::Url) -> Result<Vec<Object>> {
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    let rows: Vec<(uuid::Uuid, String, i64)> = sqlx::query_as(
        "SELECT household_id,encode(hash,'hex'),size FROM core.blobs WHERE state='present'",
    )
    .fetch_all(&mut conn)
    .await?;
    rows.into_iter()
        .map(|(household, hash, size)| {
            Ok(Object {
                household,
                hash,
                size: u64::try_from(size)
                    .map_err(|_| Error::Integrity("a blob size in core.blobs".to_owned()))?,
            })
        })
        .collect()
}

pub(super) async fn restore(
    path: &str,
    key_file: Option<&str>,
    keep_files: bool,
    known: &KnownMigrations,
) -> Result<PathBuf> {
    let set = Path::new(path);
    let manifest = verify::inspect(set).await?;
    newer::check(set, &manifest.stube_version, known).await?;
    needs_files(&manifest, keep_files)?;
    let target = setting("STUBE_SERVER__MASTER_KEY_FILE", "/keys/master.key");
    let source = match (target.try_exists()?, key_file) {
        (true, None) => target.as_path(),
        (false, Some(file)) => Path::new(file),
        // An earlier try may have written this key, and then the key is not what is wrong.
        (true, Some(_)) => {
            let (_, admin) = verify::credentials()?;
            empty(&mut PgConnection::connect(admin.as_str()).await?).await?;
            return Err(if data().try_exists()? {
                Error::Occupied
            } else {
                Error::Key
            });
        }
        (false, None) => return Err(Error::Key),
    };
    let key = fs::read_to_string(source).map_err(|_| Error::Key)?;
    check_key(&manifest, &key)?;
    let (app, admin) = verify::credentials()?;
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    empty(&mut conn).await?;
    let blobs = data();
    if keep_files {
        if !blobs.is_dir() {
            return Err(Error::NoFiles);
        }
        verify::load(set, &manifest, &app, &admin).await?;
        let new_key = key_file.map(|_| (target.as_path(), key.as_str()));
        finish::place_key(&admin, new_key, &manifest.created_at).await?;
        let (count, first) = missing(&stored(&admin).await?, &blobs);
        if count > 0 {
            return Err(Error::Missing { count, first });
        }
        return Ok(set.to_owned());
    }
    if blobs.try_exists()? {
        return Err(Error::Occupied);
    }
    let parent = blobs.parent().ok_or(Error::Config)?;
    directory(parent, true)?;
    let stage = tempfile::tempdir_in(parent)?;
    for object in &manifest.blobs.objects {
        let name = object.path()?;
        let dest = stage.path().join(&name);
        copy(&set.join("blobs").join(name), &dest)?;
        object.check(&dest)?;
    }
    for (name, hash) in &manifest.blobs.metadata {
        let dest = stage.path().join(name);
        copy(&set.join("blobs").join(name), &dest)?;
        if super::checksum(&dest)? != *hash {
            return Err(super::damaged(&set.join("blobs").join(name)));
        }
    }
    empty(&mut conn).await?;
    verify::load(set, &manifest, &app, &admin).await?;
    let new_key = key_file.map(|_| (target.as_path(), key.as_str()));
    finish::install(&admin, stage.path(), &blobs, new_key, &manifest.created_at).await?;
    Ok(set.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(hash: &str, size: u64) -> Object {
        Object {
            household: uuid::Uuid::nil(),
            hash: hash.repeat(64)[..64].to_owned(),
            size,
        }
    }

    #[test]
    fn a_database_only_set_needs_keep_files() -> Result<()> {
        let dir = crate::temp()?;
        let set = dir.path().join("s");
        fs::create_dir_all(&set)?;
        let manifest = serde_json::json!({"format":1,"kind":"pre-upgrade","status":"complete",
            "stube_version":"0.1.0","postgres_major":16,"applied_set_digest":"d".repeat(64),
            "created_at":"2026-01-01T00:00:00Z",
            "database":{"file":"database.dump","bytes":1,"sha256":"a".repeat(64)},
            "key":{"versions":[{"version":1,"fingerprint":"v1:1234567890abcdef"}]},
            "blobs":{"mode":"none","count":0,"bytes":0,"objects":[],"metadata":{}},
            "rows":{"core.blobs":0}});
        fs::write(set.join("manifest.json"), manifest.to_string())?;
        fs::write(set.join("database.dump"), b"x")?;
        let manifest = verify::inventory(&set)?;
        assert!(matches!(
            needs_files(&manifest, false),
            Err(Error::KeepFiles)
        ));
        assert!(needs_files(&manifest, true).is_ok());
        Ok(())
    }

    #[test]
    fn missing_files_are_listed() -> Result<()> {
        let store = crate::temp()?;
        let (kept, short, absent) = (object("a", 3), object("b", 3), object("c", 3));
        for (object, content) in [(&kept, "abc"), (&short, "ab")] {
            let path = store.path().join(object.path()?);
            fs::create_dir_all(path.parent().ok_or(Error::Config)?)?;
            fs::write(path, content)?;
        }
        let (count, first) = missing(&[kept, short, absent], store.path());
        assert_eq!(count, 2);
        assert_eq!(first.len(), 2);
        assert!(first[0].ends_with(&"b".repeat(64)), "{first:?}");
        assert!(first[1].ends_with(&"c".repeat(64)), "{first:?}");
        assert_eq!(missing(&[], store.path()), (0, Vec::new()));
        Ok(())
    }

    #[test]
    fn the_arguments_of_a_restore_are_read_in_any_order_and_once() {
        let read = |args: &[&'static str]| crate::restore_arguments(args);
        assert_eq!(read(&["--from", "s"]), Some(("s", None, false)));
        assert_eq!(
            read(&["--keep-files", "--from", "s", "--key-file", "k"]),
            Some(("s", Some("k"), true))
        );
        assert_eq!(read(&["--keep-files"]), None);
        assert_eq!(read(&["--from", "s", "--from", "t"]), None);
        assert_eq!(read(&["--from", "s", "--keep-files", "--keep-files"]), None);
        assert_eq!(read(&["--from"]), None);
    }
}
