use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use stube_db::sealer::KeyRing;

use super::{
    Error, KnownMigrations, Result, copy, data, directory, finish, newer, setting, verify,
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

pub(super) async fn restore(
    path: &str,
    key_file: Option<&str>,
    known: &KnownMigrations,
) -> Result<PathBuf> {
    let set = Path::new(path);
    let manifest = verify::inspect(set).await?;
    newer::check(set, &manifest.stube_version, known).await?;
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
