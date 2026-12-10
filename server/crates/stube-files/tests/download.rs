//! Downloads (files tasks 9.1 and 9.2, design D7): single ranges with `If-Range`, the
//! disposition allow list, and the headers that keep content out of the shell's origin.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{
    FakeBlobs, account_of, app, begin, context_with, file_with_content, grant, household, member,
    migrated, request, space,
};
use http::header::{self, HeaderValue};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_sdk::authz::ObjectRef;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Blobs, HouseholdId, Principal};
use uuid::Uuid;

/// The bearer token every test app accepts.
const TOKEN: &str = "test-token";

/// The sandbox CSP of every content response.
const SANDBOX: &str = "sandbox; default-src 'none'; img-src 'self'; media-src 'self'";

/// A household with an owned space root, a member who owns it and one who does not.
async fn base() -> (TestDb, Principal, Principal, HouseholdTx, Uuid, Uuid) {
    let test_db = migrated().await;
    let h: HouseholdId = household(test_db.db(), "A").await;
    let alice = member(test_db.db(), h, "member").await;
    let bob = member(test_db.db(), h, "member").await;
    let mut tx = begin(test_db.db(), h).await;
    let (space, root) = space(&mut tx).await;
    (test_db, alice, bob, tx, space, root)
}

/// Gives `alice` the root and the `chain` of nodes ending at the file, so she views all of
/// it; `bob` gets nothing.
async fn grant_owned(tx: &mut HouseholdTx, alice: &Principal, root: Uuid, chain: &[Uuid]) {
    let mut tuples = vec![(
        ObjectRef::new("files/folder", root),
        "owner",
        account_of(alice),
    )];
    let mut parent = root;
    for id in chain {
        tuples.push((
            ObjectRef::new("files/file", *id),
            "parent",
            stube_sdk::authz::SubjectRef::new("files/folder", parent),
        ));
        parent = *id;
    }
    grant(tx, alice, tuples).await;
}

/// The app `principal` uses over `db`, whose blob store serves `blobs`.
fn app_for(db: &TestDb, blobs: &Arc<FakeBlobs>, principal: &Principal) -> axum::Router {
    let blobs: Arc<dyn Blobs> = blobs.clone();
    app(db, context_with(db.db(), blobs), principal.clone(), TOKEN)
}

fn path(id: Uuid) -> String {
    format!("/api/files/v1/files/{id}/content")
}

/// A file `name` of `content` in the root, owned by alice, and the app she downloads with.
async fn owned_file(
    name: &str,
    media_type: &str,
    content: &[u8],
) -> (
    TestDb,
    Principal,
    Principal,
    Arc<FakeBlobs>,
    axum::Router,
    Uuid,
) {
    let (db, alice, bob, mut tx, space, root) = base().await;
    let blobs = FakeBlobs::default();
    let hash = blobs.store([7; 32], content, Some(media_type));
    let id = file_with_content(
        &mut tx,
        space,
        root,
        name,
        &hash,
        Some(media_type),
        i64::try_from(content.len()).unwrap(),
    )
    .await;
    grant_owned(&mut tx, &alice, root, &[id]).await;
    tx.commit().await.unwrap();
    let blobs = Arc::new(blobs);
    let app = app_for(&db, &blobs, &alice);
    (db, alice, bob, blobs, app, id)
}

#[tokio::test]
async fn range_resume_returns_206_with_content_range() {
    let content: Vec<u8> = (0..1000_u32).map(|i| (i % 251) as u8).collect();
    let (_db, _, _, _, app, id) =
        owned_file("resume.bin", "application/octet-stream", &content).await;
    let (status, headers, body) = request(app.clone(), Method::GET, &path(id), TOKEN, &[]).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    assert_eq!(body.as_ref(), content.as_slice());
    let etag = headers[header::ETAG].to_str().unwrap().to_owned();

    let (status, headers, body) = request(
        app,
        Method::GET,
        &path(id),
        TOKEN,
        &[("range", "bytes=600-"), ("if-range", &etag)],
    )
    .await;

    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(body.as_ref(), &content[600..]);
    assert_eq!(headers[header::CONTENT_RANGE], "bytes 600-999/1000");
    assert_eq!(headers[header::ACCEPT_RANGES], "bytes");
    assert_eq!(
        headers[header::CONTENT_LENGTH],
        HeaderValue::from_static("400")
    );
}

#[tokio::test]
async fn large_video_seeks_via_partial_content() {
    let size = 64 * 1024 * 1024 + 1;
    let content = vec![0x5a; size];
    let (_db, _, _, _, app, id) = owned_file("home-video.mp4", "video/mp4", &content).await;
    let last = (size - 1).to_string();

    let (status, headers, body) = request(
        app,
        Method::GET,
        &format!("{}?disposition=inline", path(id)),
        TOKEN,
        &[("range", &format!("bytes={last}-{last}"))],
    )
    .await;

    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers[header::CONTENT_RANGE],
        "bytes 67108864-67108864/67108865"
    );
    assert_eq!(headers[header::CONTENT_LENGTH], "1");
    assert_eq!(headers[header::CONTENT_TYPE], "video/mp4");
    assert_eq!(body.as_ref(), &[0x5a]);
}

#[tokio::test]
async fn if_range_with_old_etag_returns_full_200() {
    let content: Vec<u8> = (0..1000_u32).map(|i| (i % 251) as u8).collect();
    let (_db, _, _, _, app, id) =
        owned_file("resume.bin", "application/octet-stream", &content).await;

    let (status, headers, body) = request(
        app,
        Method::GET,
        &path(id),
        TOKEN,
        &[("range", "bytes=600-"), ("if-range", "\"0\"")],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), content.as_slice());
    assert!(!headers.contains_key(header::CONTENT_RANGE));
}

#[tokio::test]
async fn range_beyond_size_is_416() {
    let content: Vec<u8> = vec![1; 1000];
    let (_db, _, _, _, app, id) =
        owned_file("resume.bin", "application/octet-stream", &content).await;

    let (status, headers, body) = request(
        app,
        Method::GET,
        &path(id),
        TOKEN,
        &[("range", "bytes=5000-")],
    )
    .await;

    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(headers[header::CONTENT_RANGE], "bytes */1000");
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        problem["type"],
        "urn:stube:problem:blobs:range-not-satisfiable"
    );
}

#[tokio::test]
async fn if_none_match_with_the_current_etag_returns_304() {
    let (_db, _, _, _, app, id) = owned_file("note.txt", "text/plain", b"hello").await;
    let (_, headers, _) = request(app.clone(), Method::GET, &path(id), TOKEN, &[]).await;
    let etag = headers[header::ETAG].to_str().unwrap().to_owned();

    let (status, headers, body) = request(
        app,
        Method::GET,
        &path(id),
        TOKEN,
        &[("if-none-match", &etag)],
    )
    .await;

    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert_eq!(headers[header::ETAG].to_str().unwrap(), etag);
    assert!(body.is_empty());
}

#[tokio::test]
async fn stale_if_match_returns_412() {
    let (_db, _, _, _, app, id) = owned_file("note.txt", "text/plain", b"hello").await;

    let (status, _, body) =
        request(app, Method::GET, &path(id), TOKEN, &[("if-match", "\"0\"")]).await;

    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
}

#[tokio::test]
async fn html_is_always_attachment_with_sandbox_csp() {
    let (_db, _, _, _, app, id) =
        owned_file("page.html", "text/html", b"<script>x()</script>").await;

    let (status, headers, _) = request(
        app,
        Method::GET,
        &format!("{}?disposition=inline", path(id)),
        TOKEN,
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disposition.starts_with("attachment; "), "{disposition}");
    assert!(disposition.contains("filename*=UTF-8''page.html"));
    assert_eq!(headers[header::CONTENT_SECURITY_POLICY], SANDBOX);
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
    assert_eq!(headers[header::CACHE_CONTROL], "private, no-cache");
}

#[tokio::test]
async fn jpeg_inline_has_nosniff_and_filename_star() {
    let (_db, _, _, _, app, id) = owned_file("Bild ä.jpg", "image/jpeg", b"\xff\xd8\xff").await;

    let (status, headers, _) = request(
        app,
        Method::GET,
        &format!("{}?disposition=inline", path(id)),
        TOKEN,
        &[],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let disposition = headers[header::CONTENT_DISPOSITION].to_str().unwrap();
    assert!(disposition.starts_with("inline; "), "{disposition}");
    // The non-ASCII name travels percent encoded, and the fallback stays ASCII.
    assert!(
        disposition.contains("filename*=UTF-8''Bild%20%C3%A4.jpg"),
        "{disposition}"
    );
    assert_eq!(headers["x-content-type-options"], "nosniff");
}

#[tokio::test]
async fn download_of_invisible_file_is_not_found() {
    let (db, _, bob, blobs, _, id) = owned_file("private.txt", "text/plain", b"secret").await;
    let app = app_for(&db, &blobs, &bob);

    let (status, headers, body) = request(app, Method::GET, &path(id), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
}

#[tokio::test]
async fn unauthorized_media_returns_no_bytes() {
    let secret = [0x93; 64];
    let (db, _, bob, blobs, _, id) = owned_file("private-video.mp4", "video/mp4", &secret).await;
    let app = app_for(&db, &blobs, &bob);

    let (status, headers, body) = request(
        app,
        Method::GET,
        &format!("{}?disposition=inline", path(id)),
        TOKEN,
        &[("range", "bytes=0-63")],
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
    assert!(!body.windows(secret.len()).any(|window| window == secret));
}

#[tokio::test]
async fn folder_has_no_content() {
    let (db, alice, _, mut tx, space, root) = base().await;
    let sub = common::folder(&mut tx, space, root, "sub").await;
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
                ObjectRef::new("files/folder", sub),
                "parent",
                stube_sdk::authz::SubjectRef::new("files/folder", root),
            ),
        ],
    )
    .await;
    tx.commit().await.unwrap();

    let app = app_for(&db, &Arc::new(FakeBlobs::default()), &alice);
    let (status, _, _) = request(app, Method::GET, &path(sub), TOKEN, &[]).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn managed_content_reads_the_authorized_revision() {
    use stube_sdk::ctx::SharedMetrics;
    use stube_sdk::db::sqlx;
    use stube_sdk::scope::TxScope;
    use stube_sdk::{ByteRange, Manifest};

    let (db, alice, bob, blobs, app, id) = owned_file("cover.jpg", "image/jpeg", b"first").await;
    let service = stube_blobs::ContentService::new(
        Arc::new(common::contributions()),
        &[Manifest::new("reader", "0.1.0").content_reads(&["files/file"])],
        Arc::new(common::AllModules),
        Arc::new(common::engine()),
        db.db().clone(),
        &SharedMetrics::default(),
    );
    service.register(&context_with(db.db(), blobs.clone()));
    let reader = service.bind("reader");
    let object = format!("stube:files:file:{id}").parse().unwrap();
    let scope = TxScope::from_principal(&alice).unwrap();
    let other = household(db.db(), "B").await;
    let outsider = member(db.db(), other, "member").await;
    for denied in [bob, outsider] {
        let denied = TxScope::from_principal(&denied).unwrap();
        let problem = reader
            .read(&denied, &object, ByteRange::Full)
            .await
            .unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:not-found");
    }

    let read = reader
        .read(&scope, &object, ByteRange::Bounded { first: 1, last: 3 })
        .await
        .unwrap();
    assert_eq!(read.range, 1..4);
    assert_eq!(read.meta.size, 5);
    assert_eq!(read.meta.media_type.as_deref(), Some("image/jpeg"));
    let first_modified_at = read.meta.modified_at;
    let first_tag = read.meta.etag;
    assert_eq!(first_tag, "\"c1-0707070707070707\"");
    let bytes = axum::body::to_bytes(axum::body::Body::from_stream(read.body), 5)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"irs");

    let (status, _, body) = common::send(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(br#"{"name":"front.jpg"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let renamed = reader.read(&scope, &object, ByteRange::Full).await.unwrap();
    assert_eq!(renamed.meta.etag, first_tag);
    assert_eq!(renamed.meta.modified_at, first_modified_at);

    let hash = blobs.store([8; 32], b"second", Some("image/png"));
    let mut tx = begin(db.db(), scope.household()).await;
    sqlx::query(
        "UPDATE m_files.nodes SET blob_hash = $2, size = 6, media_type = 'image/png', \
         modified_at = '2000-01-01 UTC', content_version = content_version + 1, \
         version = version + 1 WHERE id = $1",
    )
    .bind(id)
    .bind(hash)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let replaced = reader.read(&scope, &object, ByteRange::Full).await.unwrap();
    assert!(replaced.meta.modified_at > first_modified_at);
    assert_eq!(replaced.range, 0..6);
    assert_eq!(replaced.meta.media_type.as_deref(), Some("image/png"));
    assert_eq!(replaced.meta.etag, "\"c2-0808080808080808\"");
    let bytes = axum::body::to_bytes(axum::body::Body::from_stream(replaced.body), 6)
        .await
        .unwrap();
    assert_eq!(&bytes[..], b"second");
}
