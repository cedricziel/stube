//! Collecting unused blobs on a running server: what a shared album, its cover, the
//! trash or an export still uses survives, and what nothing uses goes.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::time::{Duration, Instant};

use parity::Fixture;
use serde_json::{Value, json};
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::{Backend, BlobsConfig};
use stube_db::ModuleTxSource;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{BlobHash, HouseholdId};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write photos:read photos:write";

async fn fixture() -> Fixture {
    let mut env: Vec<(String, String)> = vec![
        ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
        ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
    ];
    env.extend(photos_tools::startup_env());
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let modules: Vec<Box<dyn stube_sdk::Module>> = vec![
        Box::new(stube_files::Files::default()),
        Box::new(stube_photos::Photos::default()),
    ];
    Fixture::with_modules_and_env(modules, &env).await
}

fn id_of(value: &Value) -> Uuid {
    value["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// Uploads `content`; its hash.
fn upload(f: &Fixture, token: &str, content: &str) -> String {
    let headers = [
        ("Upload-Complete", "?1".to_owned()),
        ("Upload-Length", content.len().to_string()),
        ("Content-Type", "text/plain".to_owned()),
    ];
    let upload = f.rest_with_headers(token, "POST", "/api/v1/uploads", &headers, Some(content));
    assert_eq!(upload.status, 201, "{}", upload.text);
    upload.body["blake3"].as_str().unwrap().to_owned()
}

fn file(f: &Fixture, token: &str, name: &str, hash: &str) -> Uuid {
    let spaces = f.rest(token, "GET", "/api/files/v1/spaces", None);
    let root = spaces.body["items"][0]["root"].as_str().unwrap();
    let made = f.rest_with_idempotency(
        token,
        "POST",
        "/api/files/v1/files",
        Some(json!({"parent": root, "name": name, "blob": hash})),
        name,
    );
    assert_eq!(made.status, 201, "{}", made.text);
    id_of(&made.body)
}

/// Every blob row of the household, and whether its object is there.
async fn blobs(f: &Fixture) -> Vec<(String, bool)> {
    let mut tx = f.db().instance_tx().await.unwrap();
    let rows: Vec<(HouseholdId, Vec<u8>)> =
        sqlx::query_as("SELECT household_id, hash FROM core.blobs ORDER BY hash")
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    let mut found = Vec::new();
    for (household, hash) in rows {
        let hash = BlobHash::from_bytes(hash.try_into().unwrap());
        let key = stube_blobs::layout::object_key(household, &hash);
        let there = f
            .dir()
            .path()
            .join("data/blobs")
            .join(key.as_ref())
            .is_file();
        found.push((hash.to_string(), there));
    }
    found
}

async fn sql(f: &Fixture, statement: &'static str) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(statement).execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
}

/// A photo in a shared album, as its cover, then in the trash; its file and content.
async fn shared_then_trashed(f: &Fixture, token: &str) -> (Uuid, String) {
    let photo = upload(f, token, "a photo");
    let node = file(f, token, "a.jpg", &photo);
    let asset = Uuid::now_v7();
    let mut tx = ModuleTxSource::new(f.db().clone(), "photos")
        .unwrap()
        .begin(&TxScope::for_job(f.home, "test"))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
         kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
         taken_source) VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 7, 'a.jpg', \
         '', 'ready', '2026-07-12 10:00:00', '2026-07-12 10:00:00', 'exif')",
    )
    .bind(f.home)
    .bind(asset)
    .bind(node)
    .execute(tx.conn())
    .await
    .unwrap();
    let made = f.rest(
        token,
        "POST",
        "/api/photos/v1/albums",
        Some(json!({"title": "Trip"})),
    );
    assert_eq!(made.status, 201, "{}", made.text);
    let album = id_of(&made.body);
    sqlx::query(
        "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(f.home)
    .bind(album)
    .bind(asset)
    .bind(f.account)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("UPDATE m_photos.albums SET cover_asset_id = $1 WHERE id = $2")
        .bind(asset)
        .bind(album)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let friend = f.new_member().await;
    let share = json!({
        "object": format!("stube:photos:album:{album}"),
        "subject": format!("stube:core:account:{}", friend.uuid()),
        "role": "contributor",
    });
    let shared = f.rest(token, "POST", "/api/v1/shares", Some(share));
    assert_eq!(shared.status, 201, "{}", shared.text);
    let trashed = f.rest(
        token,
        "DELETE",
        &format!("/api/files/v1/nodes/{node}"),
        None,
    );
    assert_eq!(trashed.status, 204, "{}", trashed.text);

    (node, photo)
}

/// An export of the account's data, whose archive only the export refers to.
fn export_everything(f: &Fixture, token: &str) {
    let asked = f.rest_with_idempotency(
        token,
        "POST",
        "/api/v1/exports",
        Some(json!({"scope": "account"})),
        "gc-export",
    );
    assert_eq!(asked.status, 202, "{}", asked.text);
    let export = asked.body["id"].as_str().unwrap().to_owned();
    let started = Instant::now();
    loop {
        let read = f.rest(token, "GET", &format!("/api/v1/exports/{export}"), None);
        if read.body["status"] == "complete" {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(60), "{}", read.text);
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn what_an_album_the_trash_or_an_export_uses_survives_a_collection() {
    let f = fixture().await;
    let token = f.token_for(f.account, "user", SCOPES, "/api");

    let (node, photo) = shared_then_trashed(&f, &token).await;
    export_everything(&f, &token);

    // And one upload nothing ever referred to.
    let unused = upload(&f, &token, "never used");
    sql(
        &f,
        "UPDATE core.blob_claims SET expires_at = now() - interval '1 second'",
    )
    .await;

    let data_dir = f.dir().path().join("data");
    let mut config = BlobsConfig::default();
    config.gc_delete = true;
    config.gc_grace = Duration::ZERO;
    let store = BlobStore::new(
        f.db().clone(),
        Backend::open(&config, &data_dir).await.unwrap(),
        StoreSettings::from(&config),
    );
    let before = blobs(&f).await;

    let collected = store.collect_garbage(&|| false).await.unwrap();

    let after = blobs(&f).await;
    assert_eq!(collected.removed, 1, "{collected:?}");
    let expected: Vec<_> = before
        .into_iter()
        .filter(|(hash, _)| *hash != unused)
        .collect();
    assert_eq!(after, expected);
    assert!(after.len() >= 2, "the photo and the export: {after:?}");
    assert!(after.iter().all(|(_, there)| *there), "{after:?}");
    assert!(after.iter().any(|(hash, _)| *hash == photo));

    let restored = f.rest_with_idempotency(
        &token,
        "POST",
        &format!("/api/files/v1/trash/{node}/restore"),
        Some(json!({})),
        "gc-restore",
    );
    assert_eq!(restored.status, 200, "{}", restored.text);
    f.stop().await;
}
