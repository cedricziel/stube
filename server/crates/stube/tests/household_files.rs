//! Deleting a household's data leaves a mounted folder alone (household-deletion
//! design D2). Real: the mount, its scan, the stored files and the sweep of the rows.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::time::{Duration, Instant};

use parity::Fixture;
use serde_json::json;
use stube::household_purge;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::{Backend, BlobsConfig};
use stube_db::households::Households;
use stube_sdk::db::sqlx;

const MOUNTS: &str = "/api/files/v1/mounts";

#[tokio::test(flavor = "multi_thread")]
async fn a_mounted_folder_keeps_its_files() {
    let disk = tempfile::tempdir().unwrap();
    let media = disk.path().canonicalize().unwrap();
    std::fs::create_dir(media.join("2026")).unwrap();
    std::fs::write(media.join("2026/letter.txt"), "mine").unwrap();
    let env = [
        ("STUBE_MODULES__FILES__ENABLED", "true"),
        (
            "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__PATH",
            media.to_str().unwrap(),
        ),
        (
            "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__READ_ONLY",
            "true",
        ),
        (
            "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__HOUSEHOLDS",
            r#"["*"]"#,
        ),
        (
            "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__WATCH",
            "false",
        ),
    ];
    let f =
        Fixture::with_modules_and_env(vec![Box::new(stube_files::Files::default())], &env).await;
    f.own_home().await;
    let owner = f.token("user", "core:read files:read files:write", "/api", f.home);
    let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
    let home = &spaces.body["items"][0]["root"];
    let attach = json!({"config_id": "media", "parent": home, "name": "Media"});
    let mount = f.rest_with_idempotency(&owner, "POST", MOUNTS, Some(attach), "attach");
    assert_eq!(mount.status, 201, "{}", mount.text);
    let pool = f.admin_pool().await;
    let known =
        "SELECT count(*) FROM m_files.nodes WHERE household_id = $1 AND name = 'letter.txt'";
    let count = || sqlx::query_scalar::<_, i64>(known).bind(f.home);
    let started = Instant::now();
    while count().fetch_one(&pool).await.unwrap() == 0 {
        assert!(started.elapsed() < Duration::from_secs(60), "not scanned");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    Households::new(f.db().clone())
        .soft_delete(f.home)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.households SET deleted_at = now() - interval '30 days', \
         tracked_since = now() - interval '30 days' WHERE id = $1",
    )
    .bind(f.home)
    .execute(&pool)
    .await
    .unwrap();
    household_purge::start(f.db(), f.home).await.unwrap();
    let config = BlobsConfig::default();
    let backend = Backend::open(&config, &f.data_dir()).await.unwrap();
    BlobStore::new(f.db().clone(), backend, StoreSettings::from(&config))
        .purge_household(f.home)
        .await
        .unwrap();
    household_purge::delete_rows(f.db(), f.home).await.unwrap();

    assert_eq!(count().fetch_one(&pool).await.unwrap(), 0);
    let letter = std::fs::read_to_string(media.join("2026/letter.txt"));
    assert_eq!(letter.unwrap(), "mine");
}
