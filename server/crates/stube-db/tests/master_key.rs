//! The master key file and `core.sealing_keys` at startup.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use stube_db::master_key::{MasterKeyError, open_key_ring};
use stube_db::sealer::KeyRing;
use stube_db::testing::TestDb;
use tempfile::TempDir;

fn key_path(dir: &TempDir) -> PathBuf {
    dir.path().join("data").join("master.key")
}

fn write_owner_only(path: &Path, text: &str) -> std::io::Result<()> {
    std::fs::write(path, text)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
}

async fn recorded_versions(test_db: &TestDb) -> sqlx::Result<Vec<i32>> {
    let mut tx = test_db
        .db()
        .instance_tx()
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    let versions = sqlx::query_scalar("SELECT version FROM core.sealing_keys ORDER BY version")
        .fetch_all(tx.conn())
        .await?;
    tx.rollback()
        .await
        .map_err(|e| sqlx::Error::Protocol(e.to_string()))?;
    Ok(versions)
}

#[tokio::test]
async fn first_start_creates_owner_only_key_file() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);

    let ring = open_key_ring(test_db.db(), &path).await.unwrap();

    assert_eq!(ring.versions(), [1]);
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(recorded_versions(&test_db).await.unwrap(), [1]);
    // The next start reads the same key.
    let again = open_key_ring(test_db.db(), &path).await.unwrap();
    assert_eq!(again.key_check(1), ring.key_check(1));
}

#[tokio::test]
async fn missing_key_after_use_refuses_start() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);
    open_key_ring(test_db.db(), &path).await.unwrap();
    std::fs::remove_file(&path).unwrap();

    let err = open_key_ring(test_db.db(), &path).await.unwrap_err();

    assert!(
        matches!(err, MasterKeyError::MissingAfterUse { .. }),
        "{err}"
    );
    let message = err.to_string();
    assert!(
        message.contains("server.master_key_file") && message.contains("backup"),
        "{message}"
    );
    assert!(!path.exists(), "a new key must not replace the lost one");
}

#[tokio::test]
async fn foreign_key_refuses_start_without_printing_keys() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);
    open_key_ring(test_db.db(), &path).await.unwrap();
    let original = std::fs::read_to_string(&path).unwrap();
    let (_, foreign) = KeyRing::generate(1).unwrap();
    write_owner_only(&path, &foreign).unwrap();

    let err = open_key_ring(test_db.db(), &path).await.unwrap_err();

    assert!(
        matches!(err, MasterKeyError::Foreign { version: 1, .. }),
        "{err}"
    );
    let message = err.to_string();
    assert!(message.contains("server.master_key_file"), "{message}");
    for key in [&original, &*foreign] {
        let encoded = key.trim().split_once(':').unwrap().1;
        assert!(!message.contains(encoded), "{message}");
    }
}

#[tokio::test]
async fn world_readable_key_file_refuses_start() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);
    open_key_ring(test_db.db(), &path).await.unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();

    let err = open_key_ring(test_db.db(), &path).await.unwrap_err();

    let message = err.to_string();
    assert!(
        matches!(err, MasterKeyError::Permissions { .. }),
        "{message}"
    );
    assert!(
        message.contains("0600") && message.contains(path.to_str().unwrap()),
        "{message}"
    );
}

#[tokio::test]
async fn start_succeeds_after_retiring_old_version() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);
    open_key_ring(test_db.db(), &path).await.unwrap();
    let v1 = std::fs::read_to_string(&path).unwrap();
    let (_, v2) = KeyRing::generate(2).unwrap();

    // Rotation: version 2 is added and recorded.
    write_owner_only(&path, &format!("{v1}{}", *v2)).unwrap();
    assert_eq!(
        open_key_ring(test_db.db(), &path).await.unwrap().versions(),
        [1, 2]
    );
    assert_eq!(recorded_versions(&test_db).await.unwrap(), [1, 2]);

    // Retirement: version 1 leaves the file.
    write_owner_only(&path, &v2).unwrap();
    assert_eq!(
        open_key_ring(test_db.db(), &path).await.unwrap().versions(),
        [2]
    );

    // The newest recorded version may not leave the file.
    write_owner_only(&path, &v1).unwrap();
    let err = open_key_ring(test_db.db(), &path).await.unwrap_err();
    assert!(
        matches!(err, MasterKeyError::NewestMissing { version: 2, .. }),
        "{err}"
    );
}

#[tokio::test]
async fn unreadable_key_directory_is_not_reported_as_missing() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);
    open_key_ring(test_db.db(), &path).await.unwrap();
    let data = path.parent().unwrap();
    std::fs::set_permissions(data, std::fs::Permissions::from_mode(0o000)).unwrap();

    let result = open_key_ring(test_db.db(), &path).await;
    std::fs::set_permissions(data, std::fs::Permissions::from_mode(0o700)).unwrap();

    let err = result.unwrap_err();
    assert!(matches!(err, MasterKeyError::Io { .. }), "{err}");
}

#[tokio::test]
async fn first_start_leaves_no_temporary_file() {
    let test_db = TestDb::migrated().await.unwrap();
    let dir = TempDir::new().unwrap();
    let path = key_path(&dir);

    open_key_ring(test_db.db(), &path).await.unwrap();

    let names: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["master.key"]);
}
