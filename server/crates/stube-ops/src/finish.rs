//! The last step of a restore. The restored database holds the sync positions of the
//! moment of the backup, while clients may hold later ones, so every position from
//! before the restore must stop working. A marker keeps the server from starting on a
//! restore that stopped before this step.

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use sqlx::{Connection, Executor, PgConnection};
use stube_db::invariants::RESTORE_MARKER;
use stube_db::{backups, restores, versions};
use url::Url;

use super::{Error, Result, private};

/// Marks the database as holding a restore that has not finished.
pub(super) async fn mark(admin: &Url) -> Result<()> {
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    conn.execute(sqlx::AssertSqlSafe(format!(
        "CREATE SCHEMA IF NOT EXISTS {RESTORE_MARKER}"
    )))
    .await?;
    Ok(())
}

/// Puts the checked files and, for a new instance, the key in place, and only then
/// finishes: a restore that fails or stops before that stays marked.
pub(super) async fn install(
    admin: &Url,
    stage: &Path,
    blobs: &Path,
    key: Option<(&Path, &str)>,
    backup_taken_at: &str,
) -> Result<()> {
    sync_directories(stage)?;
    fs::rename(stage, blobs)?;
    sync_parent(blobs)?;
    place_key(admin, key, backup_taken_at).await
}

/// The same for a restore that keeps the files where they are.
pub(super) async fn place_key(
    admin: &Url,
    key: Option<(&Path, &str)>,
    backup_taken_at: &str,
) -> Result<()> {
    if let Some((target, key)) = key {
        let mut file = private(target)?;
        file.write_all(key.as_bytes())?;
        file.sync_all()?;
        sync_parent(target)?;
    }
    finish(admin, backup_taken_at).await
}

/// Syncs the names in `path` and below; the files themselves were synced when copied.
fn sync_directories(path: &Path) -> Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            sync_directories(&entry.path())?;
        }
    }
    File::open(path)?.sync_all()?;
    Ok(())
}

fn sync_parent(path: &Path) -> Result<()> {
    File::open(path.parent().ok_or(Error::Config)?)?.sync_all()?;
    Ok(())
}

/// Gives every household an ACL epoch no server has issued, so every sync state from
/// before answers 410, records the restore and the floor of the version numbers, and
/// removes the marker, in one transaction.
///
/// The dump rewinds the revision sequence to the backup, and the old server went on
/// issuing from there. It counts up, so the sequence first jumps to the time of this
/// restore in microseconds, and at least 2^32 past the backup.
pub(super) async fn finish(admin: &Url, backup_taken_at: &str) -> Result<()> {
    let mut conn = PgConnection::connect(admin.as_str()).await?;
    let mut tx = conn.begin().await?;
    tx.execute(
        "SELECT setval('core.authz_revision_seq', greatest(
            (extract(epoch FROM clock_timestamp()) * 1000000)::bigint,
            (SELECT last_value FROM core.authz_revision_seq) + 4294967296))",
    )
    .await?;
    tx.execute(
        "INSERT INTO core.authz_revisions (household_id, revision, acl_epoch)
         SELECT id, nextval('core.authz_revision_seq'), nextval('core.authz_revision_seq')
           FROM core.households
         ON CONFLICT (household_id) DO UPDATE SET acl_epoch = EXCLUDED.acl_epoch",
    )
    .await?;
    restores::record(&mut tx, backup_taken_at).await?;
    versions::record_floor(&mut tx).await?;
    backups::forget(&mut tx).await?;
    tx.execute(sqlx::AssertSqlSafe(format!("DROP SCHEMA {RESTORE_MARKER}")))
        .await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use sqlx::Row;
    use stube_db::invariants::{InvariantError, check_restore_finished};
    use stube_db::testing::TestDb;

    use super::*;

    const TAKEN: &str = "2026-01-02T03:04:05Z";

    const HOUSEHOLDS: &str = "INSERT INTO core.households (id, name) VALUES \
        ('0190aa00-0000-7000-8000-000000000001', 'shared something'), \
        ('0190aa00-0000-7000-8000-000000000002', 'never did')";

    async fn epochs(conn: &mut PgConnection) -> Result<Vec<i64>> {
        Ok(
            sqlx::query("SELECT acl_epoch FROM core.authz_revisions ORDER BY household_id")
                .fetch_all(conn)
                .await?
                .iter()
                .map(|row| row.get(0))
                .collect(),
        )
    }

    #[tokio::test]
    async fn a_restore_that_cannot_place_its_files_or_key_stays_marked()
    -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let db = TestDb::new().await?;
        stube_db::migrate::migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
            ],
        )
        .await?;
        let admin = Url::parse(db.admin_url())?;
        let dir = tempfile::tempdir()?;
        let stage = dir.path().join("stage");
        fs::create_dir(&stage)?;
        mark(&admin).await.map_err(|_| "mark")?;

        // The rename fails: something with content stands where the files go.
        let taken = dir.path().join("taken");
        fs::create_dir(&taken)?;
        fs::write(taken.join("file"), "")?;
        assert!(install(&admin, &stage, &taken, None, TAKEN).await.is_err());
        assert!(check_restore_finished(db.db()).await.is_err());

        // The key fails: its directory is not there.
        let blobs = dir.path().join("blobs");
        let nowhere = dir.path().join("missing/master.key");
        assert!(
            install(&admin, &stage, &blobs, Some((&nowhere, "key")), TAKEN)
                .await
                .is_err()
        );
        assert!(check_restore_finished(db.db()).await.is_err());

        fs::create_dir(&stage)?;
        let key = dir.path().join("master.key");
        install(
            &admin,
            &stage,
            &dir.path().join("placed"),
            Some((&key, "key")),
            TAKEN,
        )
        .await
        .map_err(|_| "install")?;
        check_restore_finished(db.db()).await?;
        assert_eq!(fs::read_to_string(key)?, "key");
        Ok(())
    }

    #[tokio::test]
    async fn finishing_leaves_every_household_at_an_epoch_the_old_server_cannot_reach()
    -> std::result::Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let db = TestDb::new().await?;
        stube_db::migrate::migrate(
            db.db(),
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
            ],
        )
        .await?;
        let admin = Url::parse(db.admin_url())?;
        let mut conn = PgConnection::connect(admin.as_str()).await?;
        conn.execute(HOUSEHOLDS).await?;
        conn.execute(
            "INSERT INTO core.authz_revisions (household_id, revision, acl_epoch) \
             VALUES ('0190aa00-0000-7000-8000-000000000001', 7, 41)",
        )
        .await?;
        conn.execute("SELECT setval('core.authz_revision_seq', 50)")
            .await?;
        // As the backup carried it, and as a restore without privileges leaves the function.
        conn.execute("SELECT core.record_backup_outcome('ok')")
            .await?;
        conn.execute("GRANT EXECUTE ON FUNCTION core.record_backup_outcome(text) TO PUBLIC")
            .await?;

        mark(&admin).await.map_err(|_| "mark")?;
        // A restore checks the schema while the marker stands.
        stube_db::invariants::check_schema(db.db()).await?;
        assert!(matches!(
            check_restore_finished(db.db()).await,
            Err(InvariantError::UnfinishedRestore)
        ));

        finish(&admin, "2026-01-02T03:04:05Z")
            .await
            .map_err(|_| "finish")?;
        check_restore_finished(db.db()).await?;
        let (rows, public): (i64, bool) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM core.backup_status), \
                    has_function_privilege('public', 'core.record_backup_outcome(text)', 'EXECUTE')",
        )
        .fetch_one(&mut conn)
        .await?;
        assert_eq!((rows, public), (0, false));
        let first = epochs(&mut conn).await.map_err(|_| "epochs")?;
        assert_eq!(first.len(), 2);
        // Far past anything the old server, which counts up from 50, hands out.
        assert!(
            first.iter().all(|epoch| *epoch > 50 + (1 << 32)),
            "{first:?}"
        );

        // A second restore moves on again.
        mark(&admin).await.map_err(|_| "mark")?;
        // A database that already holds a record, as one restored from a later backup does,
        // gains a second entry under a new id.
        finish(&admin, "2026-01-02T03:04:05Z")
            .await
            .map_err(|_| "finish")?;
        let restores: serde_json::Value = sqlx::query_scalar(
            "SELECT value FROM core.module_instance_settings WHERE module_id = 'core/restores'",
        )
        .fetch_one(&mut conn)
        .await?;
        assert_eq!(restores.as_array().map(Vec::len), Some(2), "{restores}");
        assert_eq!(restores[0]["backup_taken_at"], "2026-01-02T03:04:05Z");
        assert_ne!(restores[0]["id"], restores[1]["id"]);
        // What a server start raises `core.next_version` to.
        versions::raise_floor(db.db()).await?;
        let floor: i64 = sqlx::query_scalar("SELECT core.next_version(0)")
            .fetch_one(&mut conn)
            .await?;
        assert!(floor > 1_700_000_000_000_000, "{floor}");
        let second = epochs(&mut conn).await.map_err(|_| "epochs")?;
        assert!(second.iter().min() > first.iter().max(), "{second:?}");
        Ok(())
    }
}
