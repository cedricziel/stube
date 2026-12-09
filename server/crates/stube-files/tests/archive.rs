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
async fn archive_uses_zip64_for_large_entries() {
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
    assert!(body.windows(4).any(|window| window == b"PK\x06\x06"));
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
