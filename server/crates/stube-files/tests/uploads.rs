//! Creating and replacing a file's content (files tasks 8.1 to 8.3, design D7): the blob
//! reference of a create, the replace that releases the old blob, and the server-side
//! write's quota refusal.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use common::{
    Storage, account_of, app, begin, context_with, grant, household, member, migrated,
    principal_with, request, revoke, send, space,
};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_files::tree::OnConflict;
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::{BlobHash, HouseholdId, ModuleCtx, Principal, TxScope};
use uuid::Uuid;

/// The bearer token every test app accepts.
const TOKEN: &str = "test-token";

/// The path of the create route.
const FILES: &str = "/api/files/v1/files";

/// A household whose space root `alice` owns and `bob` only exists in.
#[path = "uploads/note_versions.rs"]
mod note_versions;

struct World {
    db: TestDb,
    storage: Storage,
    alice: Principal,
    bob: Principal,
    root: Uuid,
}

impl World {
    async fn new() -> Self {
        Self::with_storage().await
    }

    async fn with_storage() -> Self {
        let db = migrated().await;
        let h: HouseholdId = household(db.db(), "A").await;
        let alice = member(db.db(), h, "member").await;
        let bob = member(db.db(), h, "member").await;
        let mut tx = begin(db.db(), h).await;
        let (_, root) = space(&mut tx).await;
        grant(
            &mut tx,
            &alice,
            vec![(folder(root), "owner", account_of(&alice))],
        )
        .await;
        tx.commit().await.unwrap();
        let storage = Storage::unlimited(db.db());
        Self {
            db,
            storage,
            alice,
            bob,
            root,
        }
    }

    /// The module context the server hands Files.
    fn context(&self) -> ModuleCtx {
        context_with(self.db.db(), self.storage.handle())
    }

    fn app(&self, principal: &Principal) -> axum::Router {
        app(
            &self.db,
            context_with(self.db.db(), self.storage.handle()),
            principal.clone(),
            TOKEN,
        )
    }

    /// Every reference in the household as `(owner id, hint)`.
    async fn refs(&self, h: HouseholdId) -> Vec<(Uuid, Option<String>)> {
        let mut tx = begin(self.db.db(), h).await;
        let rows = sqlx::query_as("SELECT owner_id, hint FROM core.blob_refs ORDER BY hint")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    /// The file rows below the root.
    async fn file_count(&self, h: HouseholdId) -> i64 {
        let mut tx = begin(self.db.db(), h).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes \
             WHERE household_id = core.current_household() AND parent_id = $1",
        )
        .bind(self.root)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }
}

fn folder(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/folder", id)
}

fn file(id: Uuid) -> ObjectRef {
    ObjectRef::new("files/file", id)
}

fn parent_of(root: Uuid) -> SubjectRef {
    SubjectRef::new("files/folder", root)
}

/// The JSON body of a create.
fn create_body(root: Uuid, name: &str, hash: &BlobHash) -> Vec<u8> {
    serde_json::json!({
        "parent": format!("stube:files:folder:{root}"),
        "name": name,
        "blob": hash.to_string(),
    })
    .to_string()
    .into_bytes()
}

/// The JSON body of a replace.
fn replace_body(hash: &BlobHash) -> Vec<u8> {
    serde_json::json!({ "blob": hash.to_string() })
        .to_string()
        .into_bytes()
}

/// The UUID of a `stube:files:<kind>:<uuid>` id.
fn uuid_of(id: &str) -> Uuid {
    Uuid::parse_str(id.rsplit(':').next().unwrap()).unwrap()
}

#[tokio::test]
async fn upload_then_create_references_blob() {
    let world = World::new().await;
    let hash = world
        .storage
        .upload(&world.alice, b"trip video", Some("video/mp4"))
        .await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "trip.mp4", &hash)),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let item: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(item["size"], 10);
    assert_eq!(item["media_type"], "video/mp4");
    assert_eq!(item["blake3"], hash.to_string());
    assert_eq!(item["origin"], "managed");
    // The blob is referenced from the new file, under its space-relative hint.
    let refs = world.refs(world.alice.household_id().unwrap()).await;
    assert_eq!(refs.len(), 1);
    assert_eq!(
        refs[0].0.to_string(),
        item["id"].as_str().unwrap().rsplit(':').next().unwrap()
    );
    assert!(
        refs[0].1.as_deref().unwrap().ends_with("/trip.mp4"),
        "{:?}",
        refs[0].1
    );
}

#[tokio::test]
async fn media_type_falls_back_to_the_name() {
    let world = World::new().await;
    let hash = world.storage.upload(&world.alice, b"fLaC", None).await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "song.flac", &hash)),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
    let item: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(item["media_type"], "audio/flac");
}

#[tokio::test]
async fn create_with_unclaimed_hash_is_not_found() {
    let world = World::new().await;
    // Bob uploaded it; alice holds no claim of her own.
    let hash = world.storage.upload(&world.bob, b"bobs bytes", None).await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "bobs.txt", &hash)),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        0
    );
}

#[tokio::test]
async fn create_without_the_upload_scope_is_forbidden() {
    let world = World::new().await;
    let hash = world.storage.upload(&world.alice, b"scoped", None).await;
    let scoped = principal_with(&world.alice, &["files:read", "files:write"]);

    let (status, _, body) = send(
        world.app(&scoped),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "scoped.txt", &hash)),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:forbidden");
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        0
    );
}

#[tokio::test]
async fn create_needs_only_the_upload_scope_beside_its_own() {
    let world = World::new().await;
    let hash = world.storage.upload(&world.alice, b"narrow", None).await;
    let scoped = principal_with(&world.alice, &["files:read", "files:write", "core:upload"]);

    let (status, _, _) = send(
        world.app(&scoped),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "narrow.txt", &hash)),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn create_retry_with_same_key_creates_one_file() {
    let world = World::new().await;
    let hash = world.storage.upload(&world.alice, b"retried", None).await;
    let body = create_body(world.root, "once.txt", &hash);

    for _ in 0..2 {
        let (status, _, body_bytes) = send(
            world.app(&world.alice),
            Method::POST,
            FILES,
            TOKEN,
            &[
                ("content-type", "application/json"),
                ("idempotency-key", "\"create-once\""),
            ],
            Some(&body),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&body_bytes)
        );
    }

    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        1
    );
}

/// Creates `name` from a fresh upload and answers the file's UUID.
async fn create_file(world: &World, name: &str, bytes: &[u8]) -> Uuid {
    let hash = world.storage.upload(&world.alice, bytes, None).await;
    let (status, _, body) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, name, &hash)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let item: serde_json::Value = serde_json::from_slice(&body).unwrap();
    item["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
async fn create_with_on_conflict_replace_keeps_the_id() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let replacement = world.storage.upload(&world.alice, b"second", None).await;
    let mut body: serde_json::Value =
        serde_json::from_slice(&create_body(world.root, "notes.txt", &replacement)).unwrap();
    body["on_conflict"] = serde_json::json!("replace");

    let (status, _, response) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.to_string().as_bytes()),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let item: serde_json::Value = serde_json::from_slice(&response).unwrap();
    // The same file, with new content: no second row, and the old blob is released.
    assert_eq!(uuid_of(item["id"].as_str().unwrap()), id);
    assert_eq!(item["content_version"], 2);
    assert_eq!(item["size"], 6);
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        1
    );
    let refs = world.refs(world.alice.household_id().unwrap()).await;
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].0, id);
}

#[tokio::test]
async fn replace_releases_previous_blob() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let replacement = world.storage.upload(&world.alice, b"second", None).await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(&replace_body(&replacement)),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    let item: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(item["blake3"], replacement.to_string());
    assert_eq!(item["content_version"], 2);
    assert_eq!(item["size"], 6);
    // Only the new blob is referenced now.
    let refs = world.refs(world.alice.household_id().unwrap()).await;
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].0, id);
    assert!(refs[0].1.as_deref().unwrap().ends_with("/notes.txt"));
}

/// The file's persisted `content_version` and live blob-reference count.
async fn stored_version_and_refs(world: &World, id: Uuid) -> (i64, i64) {
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    let version = sqlx::query_scalar("SELECT content_version FROM m_files.nodes WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let refs = sqlx::query_scalar("SELECT count(*) FROM core.blob_refs WHERE owner_id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    (version, refs)
}

/// A preview goes with its file's content reference: a trashed file keeps both, and a
/// permanent delete releases them.
#[tokio::test]
async fn a_trashed_file_keeps_its_content_reference_until_deleted_for_good() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;

    for (path, references) in [("nodes", 1), ("trash", 0)] {
        let (status, _, _) = send(
            world.app(&world.alice),
            Method::DELETE,
            &format!("/api/files/v1/{path}/{id}"),
            TOKEN,
            &[],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{path}");

        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        let held: i64 =
            sqlx::query_scalar("SELECT count(*) FROM core.blob_refs WHERE owner_id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(held, references, "{path}");
    }
}

#[tokio::test]
async fn replace_retry_with_same_key_bumps_content_version_once() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let replacement = world.storage.upload(&world.alice, b"second", None).await;
    let path = format!("/api/files/v1/files/{id}/content");
    let body = replace_body(&replacement);
    let replace = |key: &'static str, body: Vec<u8>| {
        let app = world.app(&world.alice);
        let path = path.clone();
        async move {
            send(
                app,
                Method::PUT,
                &path,
                TOKEN,
                &[
                    ("content-type", "application/json"),
                    ("idempotency-key", key),
                ],
                Some(&body),
            )
            .await
        }
    };

    let (first_status, first_headers, first) = replace("\"replace-once\"", body.clone()).await;
    assert_eq!(
        first_status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&first)
    );
    assert!(!first_headers.contains_key(stube_gateway::IDEMPOTENCY_REPLAYED));
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 1));

    // The client lost the response and repeats the request with the same key.
    let (status, headers, replayed) = replace("\"replace-once\"", body).await;

    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&replayed)
    );
    assert_eq!(replayed, first, "the stored response is returned");
    assert!(headers.contains_key(stube_gateway::IDEMPOTENCY_REPLAYED));
    let item: serde_json::Value = serde_json::from_slice(&replayed).unwrap();
    assert_eq!(item["content_version"], 2);
    assert_eq!(item["blake3"], replacement.to_string());
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 1));

    // Control: a replacement with a new key and a new blob runs and bumps the version, so
    // the route does advance `content_version`; only the retry above was suppressed.
    let third = world.storage.upload(&world.alice, b"third", None).await;
    let (status, headers, fresh) = replace("\"replace-again\"", replace_body(&third)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&fresh)
    );
    assert!(!headers.contains_key(stube_gateway::IDEMPOTENCY_REPLAYED));
    let item: serde_json::Value = serde_json::from_slice(&fresh).unwrap();
    assert_eq!(item["content_version"], 3);
    assert_eq!(stored_version_and_refs(&world, id).await, (3, 1));
}

#[tokio::test]
async fn replace_with_stale_etag_is_412() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let replacement = world.storage.upload(&world.alice, b"second", None).await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json"), ("if-match", "\"7\"")],
        Some(&replace_body(&replacement)),
    )
    .await;

    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:precondition-failed");
    // Nothing moved: the old blob is still the file's.
    let refs = world.refs(world.alice.household_id().unwrap()).await;
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].0, id);
}

#[tokio::test]
async fn replace_without_view_on_the_parent_returns_no_parent() {
    let world = World::new().await;
    let id = create_file(&world, "shared.txt", b"first").await;
    // Alice keeps `edit` on the file through a direct grant while the root stops being
    // hers, so she cannot view the folder the file sits in (files design D27).
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    revoke(
        &mut tx,
        &world.alice,
        vec![(folder(world.root), "owner", account_of(&world.alice))],
    )
    .await;
    grant(
        &mut tx,
        &world.alice,
        vec![(file(id), "editor", account_of(&world.alice))],
    )
    .await;
    tx.commit().await.unwrap();
    let replacement = world.storage.upload(&world.alice, b"second", None).await;

    let (status, _, response) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(&replace_body(&replacement)),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let item: serde_json::Value = serde_json::from_slice(&response).unwrap();
    // The parent folder's id is not the caller's to learn.
    assert_eq!(item["parent"], serde_json::Value::Null);
    // ...and the stat route agrees.
    let (status, _, stat) = request(
        world.app(&world.alice),
        Method::GET,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stat: serde_json::Value = serde_json::from_slice(&stat).unwrap();
    assert_eq!(stat["parent"], serde_json::Value::Null);
}

#[tokio::test]
async fn replace_external_file_is_read_only() {
    let world = World::new().await;
    let id = Uuid::now_v7();
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    let space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(world.root)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, mount_id, ext_path, ext_dev, ext_ino, ext_mtime_ns) \
         VALUES (core.current_household(), $1, 'file', $2, $3, 'movie.mkv', 'movie.mkv', \
         'external', $4, '', 1, 1, 1)",
    )
    .bind(id)
    .bind(space)
    .bind(world.root)
    .bind(Uuid::now_v7())
    .execute(tx.conn())
    .await
    .unwrap();
    grant(
        &mut tx,
        &world.alice,
        vec![
            (file(id), "parent", parent_of(world.root)),
            (file(id), "editor", account_of(&world.alice)),
        ],
    )
    .await;
    tx.commit().await.unwrap();
    let replacement = world.storage.upload(&world.alice, b"new", None).await;

    let (status, _, body) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(&replace_body(&replacement)),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:files:read-only");
}

#[tokio::test]
async fn concurrent_replaces_with_the_same_etag_leave_one_winner() {
    let world = World::new().await;
    let id = create_file(&world, "race.txt", b"first").await;
    let first = world.storage.upload(&world.alice, b"second", None).await;
    let second = world.storage.upload(&world.alice, b"third", None).await;

    // Two replaces send the same `If-Match`: the row lock makes one wait, and it then
    // sees the version the other committed.
    let send_one = |hash: BlobHash| {
        let app = world.app(&world.alice);
        async move {
            send(
                app,
                Method::PUT,
                &format!("/api/files/v1/files/{id}/content"),
                TOKEN,
                &[("content-type", "application/json"), ("if-match", "\"1\"")],
                Some(&replace_body(&hash)),
            )
            .await
            .0
        }
    };
    let (a, b) = tokio::join!(send_one(first), send_one(second));

    let mut statuses = [a, b];
    statuses.sort_by_key(StatusCode::as_u16);
    assert_eq!(statuses, [StatusCode::OK, StatusCode::PRECONDITION_FAILED]);
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        1
    );
}

#[tokio::test]
async fn replace_hint_names_the_file_once() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let replacement = world.storage.upload(&world.alice, b"second", None).await;

    let (status, _, _) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(&replace_body(&replacement)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let refs = world.refs(world.alice.household_id().unwrap()).await;
    let hint = refs[0].1.as_deref().unwrap();
    assert!(hint.ends_with("/notes.txt"), "{hint}");
    assert!(!hint.ends_with("/notes.txt/notes.txt"), "{hint}");
}

#[tokio::test]
async fn create_with_a_file_as_parent_is_not_a_folder() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let hash = world.storage.upload(&world.alice, b"nested", None).await;
    let mut body: serde_json::Value =
        serde_json::from_slice(&create_body(world.root, "nested.txt", &hash)).unwrap();
    body["parent"] = serde_json::json!(format!("stube:files:file:{id}"));

    let (status, _, response) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.to_string().as_bytes()),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    let problem: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:files:not-a-folder");
}

#[tokio::test]
async fn create_with_an_invisible_file_as_parent_is_not_found() {
    let world = World::new().await;
    let id = create_file(&world, "notes.txt", b"first").await;
    let hash = world.storage.upload(&world.bob, b"nested", None).await;
    let mut body: serde_json::Value =
        serde_json::from_slice(&create_body(world.root, "nested.txt", &hash)).unwrap();
    body["parent"] = serde_json::json!(format!("stube:files:file:{id}"));

    let (status, _, response) = send(
        world.app(&world.bob),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.to_string().as_bytes()),
    )
    .await;

    // Bob cannot view the file, so its existence is not confirmed either way.
    assert_eq!(status, StatusCode::NOT_FOUND);
    let problem: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
}

#[tokio::test]
async fn stale_settlement_keeps_the_newer_content_metadata() {
    let world = World::new().await;
    let hash = world
        .storage
        .upload(&world.alice, b"same bytes", Some("text/plain"))
        .await;
    // Create, then replace with the *same* blob under another media type: the owner keeps
    // referencing `hash`, so a settlement for it can still read the blob's metadata, and
    // only the content version tells the two requests apart.
    let (_, item) = common::call(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        None,
        Some(&String::from_utf8(create_body(world.root, "settle.txt", &hash)).unwrap()),
    )
    .await;
    let id = uuid_of(item["id"].as_str().unwrap());
    let (status, _, _) = send(
        world.app(&world.alice),
        Method::PUT,
        &format!("/api/files/v1/files/{id}/content"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(
            serde_json::json!({ "blob": hash.to_string(), "media_type": "text/csv" })
                .to_string()
                .as_bytes(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The create's settlement resumes late, with the version it committed (1): the row is
    // at version 2 by now, so it must leave the replacement's media type alone.
    let scope = TxScope::from_principal(&world.alice).unwrap();
    let settled = stube_files::uploads::settle(
        &world.context(),
        &scope,
        &world.alice,
        id,
        &hash,
        1,
        Some("text/plain"),
        stube_files::events::Verb::Created,
    )
    .await
    .expect("a same-hash settlement still reads the blob");

    assert_eq!(settled.media_type.as_deref(), Some("text/csv"));
    let (status, _, stat) = request(
        world.app(&world.alice),
        Method::GET,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stat: serde_json::Value = serde_json::from_slice(&stat).unwrap();
    assert_eq!(stat["size"], 10);
    assert_eq!(stat["media_type"], "text/csv");
}

#[tokio::test]
async fn settlement_advances_the_metadata_version() {
    let world = World::new().await;
    let hash = world
        .storage
        .upload(&world.alice, b"versioned", Some("text/plain"))
        .await;
    let (status, item) = common::call(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        None,
        Some(&String::from_utf8(create_body(world.root, "v.txt", &hash)).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = uuid_of(item["id"].as_str().unwrap());

    // A client that read the size-zero row holds ETag "1"; the settlement that filled in
    // the metadata must not let it answer that tag with 304.
    let (status, headers, _) = request(
        world.app(&world.alice),
        Method::GET,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[("if-none-match", "\"1\"")],
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["etag"], "\"2\"");
}

#[tokio::test]
async fn retried_create_completes_a_pending_settlement() {
    let world = World::new().await;
    let hash = world
        .storage
        .upload(&world.alice, b"trip bytes", Some("video/mp4"))
        .await;
    let body = String::from_utf8(create_body(world.root, "trip.mp4", &hash)).unwrap();
    let (status, item) = common::call(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        None,
        Some(body.as_str()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let id = uuid_of(item["id"].as_str().unwrap());
    // The settled file, rolled back to the state an interrupted settlement leaves.
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    sqlx::query("UPDATE m_files.nodes SET size = 0, media_type = NULL WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (status, _, response) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.as_bytes()),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let item: serde_json::Value = serde_json::from_slice(&response).unwrap();
    assert_eq!(uuid_of(item["id"].as_str().unwrap()), id);
    assert_eq!(item["size"], 10);
    assert_eq!(item["media_type"], "video/mp4");
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        1
    );
}

/// A create that the backup holds unsettled is completed by its retry after the restore,
/// whether its row predates a restore or comes from an earlier one. A replace that is
/// left unsettled after the restore is still no create.
#[tokio::test]
async fn a_retried_create_is_completed_after_a_restore() {
    for restored_before in [false, true] {
        let world = World::new().await;
        let admin = sqlx::PgPool::connect(world.db.admin_url()).await.unwrap();
        let restore = async || {
            let mut conn = admin.acquire().await.unwrap();
            stube_db::versions::record_floor(&mut conn).await.unwrap();
            stube_db::versions::raise_floor(world.db.db())
                .await
                .unwrap();
        };
        let pause = async |on: bool| {
            let change = if on {
                "ADD CONSTRAINT pause_settlement CHECK (size = 0) NOT VALID"
            } else {
                "DROP CONSTRAINT pause_settlement"
            };
            let sql = format!("ALTER TABLE m_files.nodes {change}");
            sqlx::query(sqlx::AssertSqlSafe(sql))
                .execute(&admin)
                .await
                .unwrap();
        };
        let create = async |name: &str| {
            let hash = world
                .storage
                .upload(&world.alice, b"trip bytes", Some("video/mp4"))
                .await;
            let body = create_body(world.root, name, &hash);
            let header = [("content-type", "application/json")];
            let app = world.app(&world.alice);
            send(app, Method::POST, FILES, TOKEN, &header, Some(&body)).await
        };
        if restored_before {
            restore().await;
        }
        pause(true).await;
        let (status, _, _) = create("trip.mp4").await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        pause(false).await;
        restore().await;

        let (status, _, response) = create("trip.mp4").await;
        let text = String::from_utf8_lossy(&response);
        assert_eq!(status, StatusCode::OK, "{restored_before} {text}");
        let item: serde_json::Value = serde_json::from_slice(&response).unwrap();
        assert_eq!(item["size"], 10);
        assert_eq!(item["media_type"], "video/mp4");

        let id = create_file(&world, "old.txt", b"old").await;
        restore().await;
        sqlx::query("UPDATE m_files.nodes SET content_version = 1, version = 1 WHERE id = $1")
            .bind(id)
            .execute(&admin)
            .await
            .unwrap();
        pause(true).await;
        let hash = world
            .storage
            .upload(&world.alice, b"trip bytes", Some("video/mp4"))
            .await;
        let body = String::from_utf8(create_body(world.root, "old.txt", &hash)).unwrap();
        let body = body.replacen('{', "{\"on_conflict\":\"replace\",", 1);
        let header = [("content-type", "application/json")];
        let app = world.app(&world.alice);
        let (status, _, _) = send(
            app,
            Method::POST,
            FILES,
            TOKEN,
            &header,
            Some(body.as_bytes()),
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        pause(false).await;
        let (status, _, _) = create("old.txt").await;
        assert_eq!(status, StatusCode::CONFLICT, "{restored_before}");
    }
}

#[tokio::test]
async fn server_side_write_over_quota_is_insufficient_storage_and_creates_nothing() {
    let world = World::new().await;
    let storage = Storage::with_account_quota(world.db.db(), 3);
    let ctx = context_with(world.db.db(), storage.handle());

    let body: stube_sdk::ByteStream = Box::pin(futures_util::stream::iter([Ok(
        bytes::Bytes::from(vec![7_u8; 5]),
    )]));
    let error = stube_files::uploads::write(
        &ctx,
        &world.alice,
        world.root,
        "too-big.bin",
        None,
        OnConflict::Fail,
        body,
    )
    .await
    .unwrap_err();

    assert_eq!(error.type_uri(), "urn:stube:problem:insufficient-storage");
    assert_eq!(
        world.file_count(world.alice.household_id().unwrap()).await,
        0
    );
    assert_eq!(
        world.refs(world.alice.household_id().unwrap()).await,
        Vec::new()
    );
}

impl World {
    async fn editor(&self, id: Uuid) {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        grant(
            &mut tx,
            &self.alice,
            vec![(file(id), "editor", account_of(&self.bob))],
        )
        .await;
        tx.commit().await.unwrap();
    }

    async fn home() -> Self {
        let mut world = Self::new().await;
        world.root = common::home(&world.context(), &world.alice).await.1;
        world
    }

    async fn retained(&self) -> Vec<(Uuid, i64, Vec<u8>)> {
        let mut tx = begin(self.db.db(), self.alice.household_id().unwrap()).await;
        sqlx::query_as(
            "SELECT v.file_id, v.content_version, r.hash FROM m_files.previous_versions v
             JOIN core.blob_refs r ON r.owner_id = v.file_id AND r.owner_type = 'history'
               AND r.owner_module = 'files' AND r.hash = v.blob_hash
             JOIN core.blobs b ON b.hash = r.hash
             WHERE b.unreferenced_since IS NULL",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    async fn overwrite(&self, actor: &Principal, id: Uuid, bytes: &[u8]) -> StatusCode {
        let hash = self.storage.upload(actor, bytes, None).await;
        send(
            self.app(actor),
            Method::PUT,
            &format!("{FILES}/{id}/content"),
            TOKEN,
            &[("content-type", "application/json")],
            Some(&replace_body(&hash)),
        )
        .await
        .0
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn home_overwrite_survives_gc_across_writers() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"first").await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"wrong").await,
        StatusCode::NOT_FOUND
    );
    world.editor(id).await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"second").await,
        StatusCode::OK
    );
    let first = world.storage.upload(&world.alice, b"first", None).await;
    // Expire claims and the grace for anything unreferenced. The declined
    // upload is collected, while both distinct saves must survive.
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    sqlx::query("UPDATE core.blob_claims SET expires_at = now() - interval '1 hour'")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("UPDATE core.blobs SET unreferenced_since = now() - interval '8 days' WHERE unreferenced_since IS NOT NULL")
        .execute(tx.conn()).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(world.storage.collect().await, 1);
    for bytes in [b"second".as_slice(), b"third"] {
        assert_eq!(world.retained().await, [(id, 1, first.as_bytes().to_vec())]);
        let (status, _, _) = send(
            world.app(&world.alice),
            Method::PUT,
            "/dav/files/home/budget.txt",
            TOKEN,
            &[("content-type", "text/plain")],
            Some(bytes),
        )
        .await;
        assert!(status.is_success(), "{status}");
    }
    let second = world.storage.upload(&world.bob, b"second", None).await;
    assert_eq!(
        world.retained().await,
        [(id, 3, second.as_bytes().to_vec())]
    );
    assert_eq!(
        world.refs(world.alice.household_id().unwrap()).await.len(),
        2
    );
}

#[tokio::test]
async fn history_quota_failure_preserves_both_versions() {
    let mut world = World::home().await;
    world.storage = Storage::with_account_quota(world.db.db(), 7);
    let id = create_file(&world, "budget.txt", b"budget").await;
    world.editor(id).await;
    assert_eq!(world.overwrite(&world.bob, id, b"BB").await, StatusCode::OK);
    let before = world.retained().await;
    // The editor can afford C. The owner still has a six-byte claim on
    // "budget", so retaining BB would take the owner past seven bytes.
    assert_eq!(
        world.overwrite(&world.bob, id, b"C").await,
        StatusCode::INSUFFICIENT_STORAGE
    );
    assert_eq!(world.retained().await, before);
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 2));
}

#[tokio::test]
async fn history_never_follows_copy_or_purge() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"first").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"second").await,
        StatusCode::OK
    );
    let before = world.retained().await;
    assert_eq!(before.len(), 1);
    let node = format!("/api/files/v1/nodes/{id}");
    let copy =
        serde_json::json!({"parent":format!("stube:files:folder:{}",world.root),"name":"copy.txt"});
    for (method, path, body) in [
        (
            Method::PATCH,
            node.clone(),
            Some(serde_json::json!({"name":"renamed.txt"})),
        ),
        (Method::POST, format!("{node}/copy"), Some(copy)),
        (Method::DELETE, node, None),
        (Method::DELETE, format!("/api/files/v1/trash/{id}"), None),
    ] {
        assert_eq!(world.retained().await, before);
        let (status, _, response) = send(
            world.app(&world.alice),
            method,
            &path,
            TOKEN,
            &[("content-type", "application/json")],
            body.map(|b| b.to_string()).as_deref().map(str::as_bytes),
        )
        .await;
        assert!(status.is_success(), "{path} {status} {response:?}");
    }
    assert_eq!(world.retained().await, Vec::new());
    assert_eq!(
        world.refs(world.alice.household_id().unwrap()).await.len(),
        1
    );
}

#[tokio::test]
async fn history_ends_when_the_file_leaves_home() {
    let mut world = World::new().await;
    let shared = world.root;
    world.root = common::home(&world.context(), &world.alice).await.1;
    let id = create_file(&world, "budget.txt", b"first").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    assert_eq!(world.retained().await.len(), 1);
    let (status, _) = common::call(
        world.app(&world.alice),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        None,
        Some(&format!(r#"{{"parent":"stube:files:folder:{shared}"}}"#)),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(world.retained().await, Vec::new());
    assert_eq!(
        world.refs(world.alice.household_id().unwrap()).await.len(),
        1
    );
}

#[tokio::test]
async fn retention_releases_history_after_membership_loss() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"first").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    let h = world.alice.household_id().unwrap();
    let scope = TxScope::for_job(h, "files.trash-retention");
    stube_files::purge::expire(&world.context(), &scope)
        .await
        .unwrap();
    assert_eq!(world.retained().await.len(), 1);
    let mut tx = world.db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
        .bind(h)
        .bind(world.alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The request may already have passed the gateway when membership ends.
    let path = format!("{FILES}/{id}/versions");
    let args = serde_json::json!({"id":format!("stube:files:file:{id}")});
    let error = world
        .tool(&world.alice, "versions", args)
        .await
        .unwrap_err();
    assert_eq!(error.status(), StatusCode::NOT_FOUND);
    let (status, body) = common::call(
        world.app(&world.alice),
        Method::GET,
        &path,
        TOKEN,
        None,
        None,
    )
    .await;
    // A fresh HTTP request is rejected before dispatch by the gateway.
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.get("previous").is_none());
    stube_files::purge::expire(&world.context(), &scope)
        .await
        .unwrap();
    assert_eq!(world.retained().await, Vec::new());
    assert_eq!(world.refs(h).await.len(), 1);
}

#[tokio::test]
async fn history_cannot_renew_editor_claims() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    let original = world.storage.upload(&world.alice, b"budget", None).await;
    world.editor(id).await;
    assert_eq!(
        world.overwrite(&world.bob, id, b"empty").await,
        StatusCode::OK
    );
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    revoke(
        &mut tx,
        &world.alice,
        vec![(file(id), "editor", account_of(&world.bob))],
    )
    .await;
    sqlx::query("UPDATE core.blob_claims SET expires_at=now()-interval '1 hour'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(!world.storage.can_claim(&world.bob, original).await);
    assert!(world.storage.can_claim(&world.alice, original).await);
}

#[tokio::test]
async fn history_uses_committed_blob_size_before_settlement() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    let h = world.alice.household_id().unwrap();
    let mut tx = begin(world.db.db(), h).await;
    sqlx::query(
        "UPDATE m_files.nodes SET size=0,media_type=NULL,pending_media_type='text/csv' WHERE id=$1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    let mut tx = begin(world.db.db(), h).await;
    let row: (i64, String) =
        sqlx::query_as("SELECT size,media_type FROM m_files.previous_versions WHERE file_id=$1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(row, (6, "text/csv".to_owned()));
}

#[tokio::test]
async fn pending_replacement_is_not_a_retried_create() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    let hash = world.storage.upload(&world.alice, b"budget", None).await;
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    sqlx::query("UPDATE m_files.nodes SET size=0,media_type=NULL,content_version=2 WHERE id=$1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, _, _) = send(
        world.app(&world.alice),
        Method::POST,
        FILES,
        TOKEN,
        &[("content-type", "application/json")],
        Some(&create_body(world.root, "budget.txt", &hash)),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

struct ToolCaller<'a>(&'a Principal, TxScope);
impl stube_sdk::mcp::ToolCallCtx for ToolCaller<'_> {
    fn principal(&self) -> &Principal {
        self.0
    }
    fn scope(&self) -> &TxScope {
        &self.1
    }
    fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}
    fn is_cancelled(&self) -> bool {
        false
    }
}

impl World {
    async fn tool(
        &self,
        p: &Principal,
        action: &str,
        args: serde_json::Value,
    ) -> Result<serde_json::Value, stube_sdk::Problem> {
        use stube_sdk::Module as _;
        let files = stube_files::Files::default();
        files.worker_context_ready(self.context()).unwrap();
        files
            .call_tool(&ToolCaller(p, TxScope::from_principal(p)?), action, args)
            .await
    }
}

#[tokio::test]
async fn versions_rest_mcp_owner_only() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    let path = format!("{FILES}/{id}/versions");
    let args = serde_json::json!({"id":format!("stube:files:file:{id}")});
    let empty = world
        .tool(&world.alice, "versions", args.clone())
        .await
        .unwrap();
    assert!(empty["previous"].is_null());
    let h = world.alice.household_id().unwrap();
    let mut tx = begin(world.db.db(), h).await;
    grant(
        &mut tx,
        &world.alice,
        vec![(file(id), "editor", account_of(&world.bob))],
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(world.overwrite(&world.bob, id, b"B").await, StatusCode::OK);
    let (status, body) = common::call(
        world.app(&world.alice),
        Method::GET,
        &path,
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["previous"]["version"], 1);
    assert_eq!(body["previous"]["size"], 6);
    assert!(body["previous"]["replaced_at"].is_string());
    assert_eq!(body["content_etag"], "\"2\"");
    assert_eq!(
        world
            .tool(&world.alice, "versions", args.clone())
            .await
            .unwrap(),
        body
    );
    let foreign = household(world.db.db(), "B").await;
    let other = member(world.db.db(), foreign, "owner").await;
    for denied in [&world.bob, &other] {
        let (status, body) =
            common::call(world.app(denied), Method::GET, &path, TOKEN, None, None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let error = world
            .tool(denied, "versions", args.clone())
            .await
            .unwrap_err();
        assert_eq!(error.type_uri(), "urn:stube:problem:not-found");
        assert_eq!(body["type"], error.type_uri());
    }
    let link = Principal::mint_link(
        stube_sdk::GlobalId::from_parts("core", "link", Uuid::now_v7()).unwrap(),
        h,
        stube_sdk::principal::Jti::new("link"),
        world.alice.scopes().clone(),
    );
    assert_eq!(
        world
            .tool(&link, "versions", args)
            .await
            .unwrap_err()
            .status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn restore_rest_mcp_swaps_once() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    grant(
        &mut tx,
        &world.alice,
        vec![(file(id), "viewer", account_of(&world.bob))],
    )
    .await;
    tx.commit().await.unwrap();
    let home = stube_files::spaces::list(&world.context(), &world.alice)
        .await
        .unwrap()
        .into_iter()
        .find(|space| space.kind == stube_files::spaces::SpaceKind::Home)
        .unwrap();
    let since =
        percent_encoding::utf8_percent_encode(&home.state, percent_encoding::NON_ALPHANUMERIC);
    let delta = format!(
        "/api/files/v1/spaces/{}/changes?since={since}&max_changes=10",
        home.id
    );
    let (ctx, events, _) = common::context_with_recorders(
        world.db.db(),
        world.storage.handle(),
        serde_json::Value::Null,
    );
    let path = format!("{FILES}/{id}/versions/1/restore");
    let router = app(&world.db, ctx, world.alice.clone(), TOKEN);
    let restore = || {
        common::call_with(
            router.clone(),
            Method::POST,
            &path,
            TOKEN,
            Some("\"restore\""),
            &[("if-match", "\"2\"")],
            None,
        )
    };
    let (status, _, first) = restore().await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["content_etag"], "\"3\"");
    assert_eq!(first["previous"]["version"], 2);
    let (status, headers, replay) = restore().await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers["idempotency-replayed"], "true");
    assert_eq!(replay, first);
    assert_eq!(events.of_type("dev.stube.files.file.updated").len(), 1);
    assert_restored_budget(&world, id, &delta).await;
    let content = format!("{FILES}/{id}/content");
    let args =
        serde_json::json!({"id":format!("stube:files:file:{id}"),"version":2,"if_match":"\"3\""});
    let undone = world
        .tool(&world.alice, "restore_version", args.clone())
        .await
        .unwrap();
    assert_eq!(undone["previous"]["version"], 3);
    assert_eq!(
        world
            .tool(&world.alice, "restore_version", args)
            .await
            .unwrap_err()
            .status(),
        StatusCode::PRECONDITION_FAILED
    );
    assert_eq!(
        request(router.clone(), Method::GET, &content, TOKEN, &[])
            .await
            .2
            .as_ref(),
        b"B"
    );
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    revoke(
        &mut tx,
        &world.alice,
        vec![(folder(world.root), "owner", account_of(&world.alice))],
    )
    .await;
    tx.commit().await.unwrap();
    assert_eq!(restore().await.0, StatusCode::NOT_FOUND);
}

async fn assert_restored_budget(world: &World, id: Uuid, delta: &str) {
    let (status, changes) = common::call(
        world.app(&world.alice),
        Method::GET,
        delta,
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{changes}");
    assert_eq!(
        changes["updated"],
        serde_json::json!([format!("stube:files:file:{id}")])
    );
    let content = format!("{FILES}/{id}/content");
    assert_eq!(
        request(world.app(&world.alice), Method::GET, &content, TOKEN, &[])
            .await
            .2
            .as_ref(),
        b"budget"
    );
    let recipient = world.app(&world.bob);
    assert_eq!(
        request(recipient.clone(), Method::GET, &content, TOKEN, &[])
            .await
            .2
            .as_ref(),
        b"budget"
    );
    assert_eq!(
        common::call(
            recipient,
            Method::GET,
            &format!("{FILES}/{id}/versions"),
            TOKEN,
            None,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn restore_rechecks_access_and_tag() {
    let world = World::home().await;
    let id = create_file(&world, "budget.txt", b"budget").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    grant(
        &mut tx,
        &world.alice,
        vec![(file(id), "editor", account_of(&world.bob))],
    )
    .await;
    tx.commit().await.unwrap();
    let path = format!("{FILES}/{id}/versions/1/restore");
    for (actor, tag, status, problem) in [
        (
            &world.bob,
            "\"2\"",
            StatusCode::NOT_FOUND,
            "urn:stube:problem:not-found",
        ),
        (
            &world.alice,
            "\"1\"",
            StatusCode::PRECONDITION_FAILED,
            "urn:stube:problem:precondition-failed",
        ),
        (
            &world.alice,
            "*",
            StatusCode::PRECONDITION_FAILED,
            "urn:stube:problem:precondition-failed",
        ),
    ] {
        let (actual, _, body) = common::call_with(
            world.app(actor),
            Method::POST,
            &path,
            TOKEN,
            None,
            &[("if-match", tag)],
            None,
        )
        .await;
        assert_eq!(actual, status);
        assert_eq!(body["type"], problem);
        let args =
            serde_json::json!({"id":format!("stube:files:file:{id}"),"version":1,"if_match":tag});
        assert_eq!(
            world
                .tool(actor, "restore_version", args)
                .await
                .unwrap_err()
                .type_uri(),
            problem
        );
    }
    assert_eq!(stored_version_and_refs(&world, id).await, (2, 2));
    assert_eq!(
        world.overwrite(&world.bob, id, b"newer").await,
        StatusCode::OK
    );
    let (actual, _, _) = common::call_with(
        world.app(&world.alice),
        Method::POST,
        &path,
        TOKEN,
        None,
        &[("if-match", "\"2\"")],
        None,
    )
    .await;
    assert_eq!(actual, StatusCode::PRECONDITION_FAILED);
    assert_eq!(stored_version_and_refs(&world, id).await, (3, 2));
    assert_eq!(
        request(
            world.app(&world.alice),
            Method::GET,
            &format!("{FILES}/{id}/content"),
            TOKEN,
            &[]
        )
        .await
        .2
        .as_ref(),
        b"newer"
    );
}

#[tokio::test]
async fn restore_at_maximum_file_depth() {
    let mut world = World::home().await;
    let (space, _) = common::home(&world.context(), &world.alice).await;
    let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
    for _ in 1..stube_files::tree::MAX_DEPTH {
        world.root = common::linked_folder(&mut tx, &world.alice, space, world.root, "sub").await;
    }
    // Give view directly so view -> edit does not need a 33rd hop.
    // The own and edit walks still traverse all 32 parents.
    grant(
        &mut tx,
        &world.alice,
        vec![(folder(world.root), "viewer", account_of(&world.alice))],
    )
    .await;
    tx.commit().await.unwrap();
    let id = create_file(&world, "budget.txt", b"budget").await;
    assert_eq!(
        world.overwrite(&world.alice, id, b"B").await,
        StatusCode::OK
    );
    let args =
        serde_json::json!({"id":format!("stube:files:file:{id}"),"version":1,"if_match":"\"2\""});
    let restored = world
        .tool(&world.alice, "restore_version", args)
        .await
        .unwrap();
    assert_eq!(restored["previous"]["version"], 2);
}

mod guarded {
    use super::*;
    use serde_json::{Value, json};

    fn intent(world: &World, hash: &BlobHash) -> Value {
        json!({"guarded":{"blob":hash.to_string(),"parent":world.root,"name":"notes.txt"}})
    }

    async fn put(world: &World, id: Uuid, body: &Value, tag: &str, key: &str) -> StatusCode {
        let mut headers = vec![("content-type", "application/json")];
        if !tag.is_empty() {
            headers.push(("if-match", tag));
        }
        if !key.is_empty() {
            headers.push(("idempotency-key", key));
        }
        send(
            world.app(&world.alice),
            Method::PUT,
            &format!("{FILES}/{id}/content"),
            TOKEN,
            &headers,
            Some(body.to_string().as_bytes()),
        )
        .await
        .0
    }

    #[tokio::test]
    async fn legacy_server_rejects_guarded_body() {
        let world = World::home().await;
        let id = create_file(&world, "notes.txt", b"first").await;
        let hash = world.storage.upload(&world.alice, b"second", None).await;
        let mut body = intent(&world, &hash);
        // The original decoder is still used for ordinary PUT.
        assert!(
            serde_json::from_value::<stube_files::uploads::ReplaceContent>(body.clone()).is_err()
        );
        for tag in ["", "*", r#""1", "2""#, r#""2""#] {
            assert_eq!(
                put(&world, id, &body, tag, "").await,
                StatusCode::PRECONDITION_FAILED
            );
        }
        for malformed in [
            json!({"check":[world.root,"notes.txt"]}),
            json!({"guarded":[world.root,"notes.txt",hash.to_string()]}),
            json!({"guarded":body["guarded"],"check":{"parent":world.root,"name":"notes.txt"}}),
        ] {
            assert_eq!(
                put(&world, id, &malformed, r#""1""#, "").await,
                StatusCode::BAD_REQUEST
            );
        }
        body["guarded"]["name"] = json!("Notes.txt");
        assert_eq!(
            put(&world, id, &body, "\"1\"", "").await,
            StatusCode::PRECONDITION_FAILED
        );
        body["blob"] = json!(hash.to_string());
        assert_eq!(
            put(&world, id, &body, "\"1\"", "").await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(stored_version_and_refs(&world, id).await, (1, 1));
        assert_eq!(
            put(&world, id, &json!({"blob":hash.to_string()}), "", "").await,
            StatusCode::OK
        );
    }

    #[tokio::test]
    async fn gateway_checks_destination_without_publishing() {
        let world = World::home().await;
        let id = create_file(&world, "notes.txt", b"first").await;
        let check = json!({"check":{"parent":world.root,"name":"notes.txt"}});
        assert!(
            serde_json::from_value::<stube_files::uploads::ReplaceContent>(check.clone()).is_err()
        );
        assert_eq!(
            put(&world, id, &check, r#""1""#, "").await,
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            put(&world, id, &check, r#""1""#, r#""check""#).await,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            put(&world, id, &check, r#""2""#, "").await,
            StatusCode::PRECONDITION_FAILED
        );
        assert_eq!(stored_version_and_refs(&world, id).await, (1, 1));
        assert_eq!(world.retained().await, Vec::new());

        let outside = World::new().await;
        let other = create_file(&outside, "notes.txt", b"first").await;
        let check = json!({"check":{"parent":outside.root,"name":"notes.txt"}});
        assert_eq!(
            put(&outside, other, &check, r#""1""#, "").await,
            StatusCode::PRECONDITION_FAILED
        );
    }

    #[tokio::test]
    async fn guarded_replace_races_parent_move() {
        let world = World::home().await;
        let id = create_file(&world, "notes.txt", b"first").await;
        let hash = world.storage.upload(&world.alice, b"second", None).await;
        let body = intent(&world, &hash);
        let (space, root) = common::home(&world.context(), &world.alice).await;
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        let other = common::linked_folder(&mut tx, &world.alice, space, root, "other").await;
        sqlx::query("UPDATE m_files.nodes SET parent_id = $1 WHERE id = $2")
            .bind(other)
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        let pending = put(&world, id, &body, "\"1\"", "");
        tokio::pin!(pending);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(100), &mut pending)
                .await
                .is_err()
        );
        tx.commit().await.unwrap();
        assert_eq!(pending.await, StatusCode::PRECONDITION_FAILED);
        assert_eq!(stored_version_and_refs(&world, id).await, (1, 1));
    }

    #[tokio::test]
    async fn direct_editor_cannot_confirm_hidden_home_parent() {
        let world = World::home().await;
        let id = create_file(&world, "notes.txt", b"first").await;
        let hash = world.storage.upload(&world.alice, b"second", None).await;
        let body = intent(&world, &hash);
        assert_eq!(
            put(&world, id, &body, r#""1""#, r#""save""#).await,
            StatusCode::OK
        );
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        revoke(
            &mut tx,
            &world.alice,
            vec![(folder(world.root), "owner", account_of(&world.alice))],
        )
        .await;
        grant(
            &mut tx,
            &world.alice,
            vec![(file(id), "editor", account_of(&world.alice))],
        )
        .await;
        tx.commit().await.unwrap();
        let next = world.storage.upload(&world.alice, b"third", None).await;
        for parent in [world.root, Uuid::nil()] {
            let check = json!({"check":{"parent":parent,"name":"notes.txt"}});
            let mut publish = intent(&world, &next);
            publish["guarded"]["parent"] = json!(parent);
            for request in [check, publish] {
                assert_eq!(
                    put(&world, id, &request, r#""2""#, "").await,
                    StatusCode::PRECONDITION_FAILED
                );
            }
        }
        assert_eq!(
            put(&world, id, &body, r#""1""#, r#""save""#).await,
            StatusCode::PRECONDITION_FAILED
        );
        assert_eq!(stored_version_and_refs(&world, id).await.0, 2);
    }

    #[tokio::test]
    async fn revoked_write_precedes_mismatch() {
        let world = World::home().await;
        let id = create_file(&world, "notes.txt", b"first").await;
        let hash = world.storage.upload(&world.alice, b"second", None).await;
        let body = intent(&world, &hash);
        for _ in 0..2 {
            assert_eq!(
                put(&world, id, &body, "\"1\"", "\"guarded\"").await,
                StatusCode::OK
            );
        }
        assert_eq!(world.retained().await.len(), 1);
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        revoke(
            &mut tx,
            &world.alice,
            vec![(folder(world.root), "owner", account_of(&world.alice))],
        )
        .await;
        grant(
            &mut tx,
            &world.alice,
            vec![(file(id), "viewer", account_of(&world.alice))],
        )
        .await;
        tx.commit().await.unwrap();
        let check = json!({"check":{"parent":world.root,"name":"notes.txt"}});
        assert_eq!(
            put(&world, id, &check, r#""1""#, "").await,
            StatusCode::FORBIDDEN
        );
        for key in ["", "\"guarded\""] {
            assert_eq!(
                put(&world, id, &body, "\"1\"", key).await,
                StatusCode::FORBIDDEN
            );
        }
        let mut tx = begin(world.db.db(), world.alice.household_id().unwrap()).await;
        revoke(
            &mut tx,
            &world.alice,
            vec![(file(id), "viewer", account_of(&world.alice))],
        )
        .await;
        tx.commit().await.unwrap();
        assert_eq!(
            put(&world, id, &check, r#""1""#, "").await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            put(&world, id, &body, r#""1""#, r#""guarded""#).await,
            StatusCode::NOT_FOUND
        );
        assert_eq!(stored_version_and_refs(&world, id).await.0, 2);
    }
}
