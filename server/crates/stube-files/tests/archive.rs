//! Folder archive access and streamed ZIP format (Files task 9.3).

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use std::sync::Arc;

use async_zip::base::read::seek::ZipFileReader;
use common::{
    FakeBlobs, account_of, app, begin, context_with, file_with_content, folder, grant, household,
    member, migrated, request, space,
};
use futures_lite::io::{AsyncReadExt, Cursor};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Blobs, HouseholdId, Principal};
use uuid::Uuid;

const TOKEN: &str = "test-token";

async fn base() -> (TestDb, Principal, Principal, HouseholdTx, Uuid, Uuid) {
    let test_db = migrated().await;
    let household_id: HouseholdId = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), household_id, "member").await;
    let bob = member(test_db.db(), household_id, "member").await;
    let mut tx = begin(test_db.db(), household_id).await;
    let (space, root) = space(&mut tx).await;
    (test_db, alice, bob, tx, space, root)
}

fn archive_app(db: &TestDb, blobs: &Arc<FakeBlobs>, principal: &Principal) -> axum::Router {
    let blobs: Arc<dyn Blobs> = blobs.clone();
    app(db, context_with(db.db(), blobs), principal.clone(), TOKEN)
}

fn archive_path(id: Uuid) -> String {
    format!("/api/files/v1/folders/{id}/archive")
}

async fn zip_entries(bytes: Vec<u8>) -> Vec<(String, Vec<u8>)> {
    let mut archive = ZipFileReader::new(Cursor::new(bytes)).await.unwrap();
    let names: Vec<String> = archive
        .file()
        .entries()
        .iter()
        .map(|entry| String::from_utf8(entry.filename().as_bytes().to_vec()).unwrap())
        .collect();
    let mut entries = Vec::with_capacity(names.len());
    for (index, name) in names.into_iter().enumerate() {
        let mut reader = archive.reader_with_entry(index).await.unwrap();
        let mut contents = Vec::new();
        reader.read_to_end(&mut contents).await.unwrap();
        entries.push((name, contents));
    }
    entries
}

#[tokio::test]
async fn archive_omits_invisible_subfolder() {
    let (db, alice, _, mut tx, space_id, root) = base().await;
    let visible = folder(&mut tx, space_id, root, "visible").await;
    let hidden = folder(&mut tx, space_id, root, "private").await;
    let blobs = Arc::new(FakeBlobs::default());
    let visible_hash = blobs.store([1; 32], b"visible bytes", Some("text/plain"));
    let hidden_hash = blobs.store([2; 32], b"private bytes", Some("text/plain"));
    let visible_file = file_with_content(
        &mut tx,
        space_id,
        visible,
        "readme.txt",
        &visible_hash,
        Some("text/plain"),
        13,
    )
    .await;
    let _hidden_file = file_with_content(
        &mut tx,
        space_id,
        hidden,
        "secret.txt",
        &hidden_hash,
        Some("text/plain"),
        13,
    )
    .await;
    grant(
        &mut tx,
        &alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(&alice),
            ),
            (
                ObjectRef::new("files/folder", visible),
                "parent",
                SubjectRef::new("files/folder", root),
            ),
            (
                ObjectRef::new("files/file", visible_file),
                "parent",
                SubjectRef::new("files/folder", visible),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();

    let app = archive_app(&db, &blobs, &alice);
    let (status, headers, body) = request(app, Method::GET, &archive_path(root), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(headers[http::header::CONTENT_TYPE], "application/zip");
    assert!(
        headers[http::header::CONTENT_DISPOSITION]
            .to_str()
            .unwrap()
            .starts_with("attachment; filename=\"root.zip\"")
    );
    assert_eq!(headers[http::header::CACHE_CONTROL], "private, no-cache");
    assert_eq!(headers[http::header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert!(!headers.contains_key(http::header::CONTENT_LENGTH));
    let entries = zip_entries(body.to_vec()).await;
    assert!(entries.iter().any(|(name, bytes)| {
        name == "visible/readme.txt" && bytes.as_slice() == b"visible bytes"
    }));
    assert!(!entries.iter().any(|(name, _)| name.starts_with("private/")));
    assert!(!entries.iter().any(|(_, bytes)| bytes == b"private bytes"));
}

#[tokio::test]
async fn archive_sizes_follow_the_blob_not_the_catalogue() {
    let (db, alice, _, mut tx, space_id, root) = base().await;
    let blobs = Arc::new(FakeBlobs::default());
    let hash = blobs.store([3; 32], b"small fixture", Some("application/octet-stream"));
    let file = file_with_content(
        &mut tx,
        space_id,
        root,
        "large.bin",
        &hash,
        Some("application/octet-stream"),
        i64::from(u32::MAX) + 1,
    )
    .await;
    grant(
        &mut tx,
        &alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(&alice),
            ),
            (
                ObjectRef::new("files/file", file),
                "parent",
                SubjectRef::new("files/folder", root),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();

    let app = archive_app(&db, &blobs, &alice);
    let (status, _, body) = request(app, Method::GET, &archive_path(root), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    // The catalogue says 4 GiB, the blob is 13 bytes, and the archive is written from the blob:
    // nothing in it needs ZIP64, which is what keeps it readable by `ditto` on a Mac.
    assert!(!body.windows(4).any(|window| window == b"PK\x06\x06"));
    assert!(
        zip_entries(body.to_vec())
            .await
            .iter()
            .any(|(name, _)| name == "large.bin")
    );
}

#[tokio::test]
async fn archive_report_avoids_existing_managed_name() {
    let (db, alice, _, mut tx, space_id, root) = base().await;
    let blobs = Arc::new(FakeBlobs::default());
    let managed_hash = blobs.store([4; 32], b"original bytes", Some("text/plain"));
    let managed = file_with_content(
        &mut tx,
        space_id,
        root,
        "_stube-skipped.txt",
        &managed_hash,
        Some("text/plain"),
        14,
    )
    .await;
    let external = Uuid::now_v7();
    let mount = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (
            household_id, id, kind, space_id, parent_id, name, name_key, origin, mount_id, ext_path
         ) VALUES (core.current_household(), $1, 'file', $2, $3, 'external.bin', 'external.bin',
                  'external', $4, 'external.bin')",
    )
    .bind(external)
    .bind(space_id)
    .bind(root)
    .bind(mount)
    .execute(tx.conn())
    .await
    .unwrap();
    grant(
        &mut tx,
        &alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(&alice),
            ),
            (
                ObjectRef::new("files/file", managed),
                "parent",
                SubjectRef::new("files/folder", root),
            ),
            (
                ObjectRef::new("files/file", external),
                "parent",
                SubjectRef::new("files/folder", root),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();

    let app = archive_app(&db, &blobs, &alice);
    let (status, _, body) = request(app, Method::GET, &archive_path(root), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let entries = zip_entries(body.to_vec()).await;
    assert_eq!(
        entries
            .iter()
            .filter(|(name, _)| name == "_stube-skipped.txt")
            .count(),
        1
    );
    assert!(entries.iter().any(|(name, bytes)| {
        name == "_stube-skipped.txt" && bytes.as_slice() == b"original bytes"
    }));
    assert!(entries.iter().any(|(name, bytes)| {
        name == "_stube-skipped-1.txt" && bytes.as_slice() == b"external.bin\n"
    }));
}

#[tokio::test]
async fn archive_of_invisible_folder_is_not_found() {
    let (db, _, bob, mut tx, space_id, root) = base().await;
    let private = folder(&mut tx, space_id, root, "private").await;
    grant(
        &mut tx,
        &bob,
        vec![(
            ObjectRef::new("files/folder", root),
            "owner",
            account_of(&bob),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    let blobs = Arc::new(FakeBlobs::default());

    let app = archive_app(&db, &blobs, &bob);
    let (root_status, _, root_body) =
        request(app.clone(), Method::GET, &archive_path(root), TOKEN, &[]).await;
    assert_eq!(
        root_status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&root_body)
    );
    let (status, headers, body) =
        request(app, Method::GET, &archive_path(private), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        headers[http::header::CONTENT_TYPE],
        "application/problem+json"
    );
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
}

async fn trip_archive(router: &axum::Router, root: Uuid) -> Vec<(String, Vec<u8>)> {
    let (status, _, body) =
        request(router.clone(), Method::GET, &archive_path(root), TOKEN, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let mut entries = zip_entries(body.to_vec()).await;
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    entries
}

async fn save_trip_file(
    router: &axum::Router,
    root: Uuid,
    name: &str,
    blob: &stube_sdk::BlobHash,
    conflict: &str,
    key: &str,
) -> (StatusCode, serde_json::Value) {
    let body = serde_json::json!({
        "parent": format!("stube:files:folder:{root}"),
        "name": name,
        "blob": blob.to_string(),
        "on_conflict": conflict,
    });
    let (status, _, bytes) = common::send(
        router.clone(),
        Method::POST,
        "/api/files/v1/files",
        TOKEN,
        &[
            ("content-type", "application/json"),
            ("idempotency-key", key),
        ],
        Some(body.to_string().as_bytes()),
    )
    .await;
    (status, serde_json::from_slice(&bytes).unwrap())
}

#[tokio::test]
async fn offline_directions_round_trip() {
    let (db, alice, bob, mut tx, _, root) = base().await;
    let editor = (
        ObjectRef::new("files/folder", root),
        "editor",
        account_of(&bob),
    );
    grant(
        &mut tx,
        &alice,
        vec![
            (
                ObjectRef::new("files/folder", root),
                "owner",
                account_of(&alice),
            ),
            editor.clone(),
        ],
    )
    .await;
    tx.commit().await.unwrap();

    let storage = common::Storage::unlimited(db.db());
    let ctx = context_with(db.db(), storage.handle());
    let owner = app(&db, ctx.clone(), alice.clone(), TOKEN);
    let traveler = app(&db, ctx, bob.clone(), TOKEN);
    let original = "# Chalet\n[Map](map.svg)\nTurn left at the café.\n";
    let map = br#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M5 5V40H0"/></svg>"#;
    let note = "directions.md";
    for (name, bytes, key) in [
        (note, original.as_bytes(), "\"note\""),
        ("map.svg", map.as_slice(), "\"map\""),
    ] {
        let hash = storage.upload(&alice, bytes, None).await;
        let (status, _) = save_trip_file(&owner, root, name, &hash, "rename", key).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    let extracted = trip_archive(&traveler, root).await;
    let attachment = ("map.svg".to_owned(), map.to_vec());
    assert_eq!(
        extracted,
        [
            (note.to_owned(), original.as_bytes().to_vec()),
            attachment.clone()
        ]
    );
    let local = std::str::from_utf8(&extracted[0].1)
        .unwrap()
        .replace("left", "right");
    let remote = original.replace("café", "bridge");
    let changed = storage.upload(&alice, remote.as_bytes(), None).await;
    let (status, _) = save_trip_file(&owner, root, note, &changed, "replace", "\"online\"").await;
    assert_eq!(status, StatusCode::OK);

    let returned = storage.upload(&bob, local.as_bytes(), None).await;
    for _ in 0..2 {
        let (status, item) =
            save_trip_file(&traveler, root, note, &returned, "rename", "\"offline\"").await;
        assert_eq!(status, StatusCode::CREATED, "{item}");
        assert_eq!(item["name"], "directions (1).md");
    }
    let expected = [
        ("directions (1).md".to_owned(), local.into_bytes()),
        (note.to_owned(), remote.into_bytes()),
        attachment,
    ];
    assert_eq!(trip_archive(&owner, root).await, expected);

    let mut tx = begin(db.db(), alice.household_id().unwrap()).await;
    common::revoke(&mut tx, &alice, vec![editor]).await;
    tx.commit().await.unwrap();
    let (status, _, body) = request(
        traveler.clone(),
        Method::GET,
        &archive_path(root),
        TOKEN,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&body).unwrap()["type"],
        "urn:stube:problem:not-found"
    );
    let fresh = storage.upload(&bob, b"Another edit", None).await;
    let (status, problem) =
        save_trip_file(&traveler, root, note, &fresh, "rename", "\"denied\"").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
    assert_eq!(trip_archive(&owner, root).await, expected);
}
