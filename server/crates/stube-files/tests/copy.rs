//! Copy behavior for managed Files nodes.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use common::{
    RecordedJobs, Storage, account_of, app, begin, call, context_with_recorders, grant, home,
    household, linked_file, member, migrated,
};
use http::{Method, StatusCode};
use serde_json::Value;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobId, JobOutcome};
use stube_sdk::{
    BlobError, BlobHash, BlobMeta, BlobRead, Blobs, BoxFuture, ByteRange, ByteStream, GlobalId,
    Grant, HouseholdTx, Module, Principal, PutReceipt, TxScope,
};
use uuid::Uuid;

const FILES: &str = "/api/files/v1/files";

#[derive(Default)]
struct BlobCalls {
    puts: AtomicUsize,
    reads: AtomicUsize,
}

struct CountedBlobs {
    inner: Arc<dyn Blobs>,
    calls: Arc<BlobCalls>,
}

impl Blobs for CountedBlobs {
    fn put<'a>(
        &'a self,
        scope: &'a TxScope,
        body: ByteStream,
        expect: Option<BlobHash>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
        self.calls.puts.fetch_add(1, Ordering::Relaxed);
        self.inner.put(scope, body, expect, media_type)
    }

    fn read<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
        self.calls.reads.fetch_add(1, Ordering::Relaxed);
        self.inner.read(scope, owner, hash, range)
    }

    fn reference<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        principal: &'a Principal,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        grant: Grant<'a>,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        self.inner
            .reference(tx, principal, hash, owner, grant, hint)
    }

    fn reference_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        receipt: &'a PutReceipt,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        self.inner
            .reference_scoped(tx, scope, hash, owner, receipt, hint)
    }

    fn reference_from_scoped<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        scope: &'a TxScope,
        hash: &'a BlobHash,
        source: &'a GlobalId,
        owner: &'a GlobalId,
        hint: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        self.inner
            .reference_from_scoped(tx, scope, hash, source, owner, hint)
    }

    fn release<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        owner: &'a GlobalId,
        hash: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>> {
        self.inner.release(tx, owner, hash)
    }
}

fn folder_gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

fn node_id(item: &Value) -> Uuid {
    Uuid::parse_str(item["id"].as_str().unwrap().rsplit(':').next().unwrap()).unwrap()
}

struct World {
    db: TestDb,
    storage: Storage,
    ctx: stube_sdk::ModuleCtx,
    household: stube_sdk::HouseholdId,
    alice: Principal,
    bob: Principal,
    alice_space: Uuid,
    alice_root: Uuid,
    bob_space: Uuid,
    bob_root: Uuid,
    blob_calls: Arc<BlobCalls>,
    jobs: Arc<RecordedJobs>,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let alice = member(db.db(), household, "member").await;
        let bob = member(db.db(), household, "member").await;
        let storage = Storage::unlimited(db.db());
        let blob_calls = Arc::new(BlobCalls::default());
        let blobs: Arc<dyn Blobs> = Arc::new(CountedBlobs {
            inner: storage.handle(),
            calls: Arc::clone(&blob_calls),
        });
        let (ctx, _, jobs) = context_with_recorders(db.db(), blobs, Value::Null);
        let (alice_space, alice_root) = home(&ctx, &alice).await;
        let (bob_space, bob_root) = home(&ctx, &bob).await;
        Self {
            db,
            storage,
            ctx,
            household,
            alice,
            bob,
            alice_space,
            alice_root,
            bob_space,
            bob_root,
            blob_calls,
            jobs,
        }
    }

    fn app(&self, principal: &Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal.clone(), "test")
    }

    async fn create_file(
        &self,
        principal: &Principal,
        parent: Uuid,
        name: &str,
        bytes: &[u8],
    ) -> Value {
        let hash = self
            .storage
            .upload(principal, bytes, Some("text/plain"))
            .await;
        let body = serde_json::json!({
            "parent": folder_gid(parent),
            "name": name,
            "blob": hash.to_string(),
        })
        .to_string();
        let (status, response) = call(
            self.app(principal),
            Method::POST,
            FILES,
            "test",
            None,
            Some(&body),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{response}");
        response
    }

    async fn copy(
        &self,
        principal: &Principal,
        source: Uuid,
        parent: Uuid,
        name: &str,
        key: &str,
    ) -> (StatusCode, Value) {
        let key = format!("\"{key}\"");
        call(
            self.app(principal),
            Method::POST,
            &format!("/api/files/v1/nodes/{source}/copy"),
            "test",
            Some(&key),
            Some(
                &serde_json::json!({
                    "parent": folder_gid(parent),
                    "name": name,
                })
                .to_string(),
            ),
        )
        .await
    }

    async fn create_folder(&self, parent: Uuid, name: &str) -> Uuid {
        let body = serde_json::json!({"parent": folder_gid(parent), "name": name}).to_string();
        let key = format!("\"copy-large-folder-{parent}-{name}\"");
        let (status, response) = call(
            self.app(&self.alice),
            Method::POST,
            "/api/files/v1/folders",
            "test",
            Some(&key),
            Some(&body),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED, "{response}");
        node_id(&response)
    }

    async fn create_file_folder(&self, parent: Uuid, total: usize) -> Uuid {
        let folder = self.create_folder(parent, "large-source").await;
        let seed = self
            .create_file(&self.alice, folder, "file-0000.txt", b"copy source")
            .await;
        let seed_id = node_id(&seed);
        let source_global = GlobalId::from_parts("files", "file", seed_id).unwrap();
        let hash: Vec<u8> = {
            let mut tx = begin(self.db.db(), self.household).await;
            let hash = sqlx::query_scalar(
                "SELECT blob_hash FROM m_files.nodes WHERE household_id = core.current_household() AND id = $1",
            )
            .bind(seed_id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            hash
        };
        let blob = BlobHash::from_bytes(hash.try_into().unwrap());
        let account = self.alice.account_id().unwrap().uuid();
        let space = self.alice_space;
        let blobs = self.ctx.blobs().unwrap();
        for start in (1..total).step_by(500) {
            let end = (start + 500).min(total);
            let ids: Vec<_> = (start..end).map(|_| Uuid::now_v7()).collect();
            let names: Vec<_> = (start..end)
                .map(|index| format!("file-{index:04}.txt"))
                .collect();
            let mut tx = begin(self.db.db(), self.household).await;
            sqlx::query(
                "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
                 name_key, origin, blob_hash, media_type, size, created_by, modified_by) \
                 SELECT core.current_household(), files.id, 'file', $3, $4, files.name, \
                 files.name, 'managed', $5, 'text/plain', 11, $6, $6 \
                 FROM unnest($1::uuid[], $2::text[]) AS files(id, name)",
            )
            .bind(&ids)
            .bind(&names)
            .bind(space)
            .bind(folder)
            .bind(blob.as_bytes().to_vec())
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
            let tuples: Vec<_> = ids
                .iter()
                .map(|id| {
                    TupleWrite::permanent(TupleKey::new(
                        ObjectRef::new("files/file", *id),
                        "parent",
                        SubjectRef::new("files/folder", folder),
                    ))
                })
                .collect();
            self.ctx
                .authz()
                .unwrap()
                .write(&mut tx, &self.alice, &tuples, &[])
                .await
                .unwrap();
            for (id, name) in ids.iter().zip(&names) {
                let owner = GlobalId::from_parts("files", "file", *id).unwrap();
                blobs
                    .reference(
                        &mut tx,
                        &self.alice,
                        &blob,
                        &owner,
                        Grant::Via(&source_global),
                        Some(name),
                    )
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
        }
        folder
    }

    async fn child_count(&self, parent: Uuid) -> i64 {
        let mut tx = begin(self.db.db(), self.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes \
             WHERE household_id = core.current_household() AND parent_id = $1",
        )
        .bind(parent)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }
}

async fn add_mount_with_external_file(world: &World, parent: Uuid) {
    let admin = member(world.db.db(), world.household, "owner").await;
    let mount_id = Uuid::now_v7();
    let mount_folder = Uuid::now_v7();
    let external_file = Uuid::now_v7();
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
         name_key, origin, mount_id, ext_path) VALUES \
         (core.current_household(), $1, 'folder', $2, $3, 'mount', 'mount', \
         'external', $4, '')",
    )
    .bind(mount_folder)
    .bind(world.alice_space)
    .bind(parent)
    .bind(mount_id)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, created_by) \
         VALUES (core.current_household(), $1, 'fixture', $2, 'ready', $3)",
    )
    .bind(mount_id)
    .bind(mount_folder)
    .bind(admin.account_id().unwrap().uuid())
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
         name_key, origin, mount_id, ext_path, size) VALUES \
         (core.current_household(), $1, 'file', $2, $3, 'photo.jpg', 'photo.jpg', \
         'external', $4, 'photo.jpg', 10)",
    )
    .bind(external_file)
    .bind(world.alice_space)
    .bind(mount_folder)
    .bind(mount_id)
    .execute(tx.conn())
    .await
    .unwrap();
    world
        .ctx
        .authz()
        .unwrap()
        .write(
            &mut tx,
            &admin,
            &[
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/folder", mount_folder),
                    "parent",
                    SubjectRef::new("files/folder", parent),
                )),
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/mount", mount_id),
                    "folder",
                    SubjectRef::new("files/folder", mount_folder),
                )),
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/file", external_file),
                    "parent",
                    SubjectRef::new("files/folder", mount_folder),
                )),
            ],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn file_copy_shares_blob_without_new_bytes() {
    let world = World::new().await;
    let source = world
        .create_file(&world.alice, world.alice_root, "source.txt", b"same bytes")
        .await;
    let source_id = node_id(&source);
    world.blob_calls.puts.store(0, Ordering::Relaxed);
    world.blob_calls.reads.store(0, Ordering::Relaxed);

    let (status, copy) = world
        .copy(
            &world.alice,
            source_id,
            world.alice_root,
            "copy.txt",
            "copy-file",
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{copy}");
    assert_ne!(node_id(&copy), source_id);
    assert_eq!(copy["blake3"], source["blake3"]);
    assert_eq!(world.blob_calls.puts.load(Ordering::Relaxed), 0);
    assert_eq!(world.blob_calls.reads.load(Ordering::Relaxed), 0);
    let hash: Vec<u8> = {
        let mut tx = begin(world.db.db(), world.household).await;
        let hash = sqlx::query_scalar(
            "SELECT blob_hash FROM m_files.nodes WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(source_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        hash
    };
    let (blob_count, reference_count): (i64, i64) = {
        let mut tx = begin(world.db.db(), world.household).await;
        let blob_count = sqlx::query_scalar(
            "SELECT count(*) FROM core.blobs WHERE household_id = core.current_household() AND hash = $1",
        )
        .bind(&hash)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let reference_count = sqlx::query_scalar(
            "SELECT count(*) FROM core.blob_refs WHERE household_id = core.current_household() AND hash = $1",
        )
        .bind(&hash)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (blob_count, reference_count)
    };
    assert_eq!(blob_count, 1, "the content-addressed bytes are stored once");
    assert_eq!(reference_count, 2, "both files reference the same blob");
}

#[tokio::test]
async fn copy_does_not_carry_shares() {
    let world = World::new().await;
    let source = world
        .create_file(&world.bob, world.bob_root, "shared.txt", b"private copy")
        .await;
    let source_id = node_id(&source);
    let carol = member(world.db.db(), world.household, "member").await;
    {
        let mut tx = begin(world.db.db(), world.household).await;
        grant(
            &mut tx,
            &world.bob,
            vec![
                (
                    ObjectRef::new("files/file", source_id),
                    "viewer",
                    account_of(&world.alice),
                ),
                (
                    ObjectRef::new("files/file", source_id),
                    "viewer",
                    account_of(&carol),
                ),
            ],
        )
        .await;
        tx.commit().await.unwrap();
    }

    let (status, copy) = world
        .copy(
            &world.alice,
            source_id,
            world.alice_root,
            "my-copy.txt",
            "copy-shared",
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let (status, problem) = call(
        world.app(&carol),
        Method::GET,
        &format!("/api/files/v1/nodes/{source_id}"),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{problem}");
    let (status, problem) = call(
        world.app(&carol),
        Method::GET,
        &format!("/api/files/v1/nodes/{}", node_id(&copy)),
        "test",
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
}

#[tokio::test]
async fn copy_retry_with_same_key_returns_same_node() {
    let world = World::new().await;
    let source = world
        .create_file(&world.alice, world.alice_root, "source.txt", b"bytes")
        .await;
    let source_id = node_id(&source);

    let (first_status, first) = world
        .copy(
            &world.alice,
            source_id,
            world.alice_root,
            "copy.txt",
            "copy-replay",
        )
        .await;
    let (replay_status, replay) = world
        .copy(
            &world.alice,
            source_id,
            world.alice_root,
            "copy.txt",
            "copy-replay",
        )
        .await;

    assert_eq!(first_status, StatusCode::CREATED, "{first}");
    assert_eq!(replay_status, StatusCode::CREATED, "{replay}");
    assert_eq!(node_id(&first), node_id(&replay));
    let count: i64 = {
        let mut tx = begin(world.db.db(), world.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes WHERE household_id = core.current_household() \
             AND parent_id = $1 AND name = 'copy.txt'",
        )
        .bind(world.alice_root)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    };
    assert_eq!(count, 1);

    let (status, problem) = world
        .copy(
            &world.alice,
            source_id,
            world.alice_root,
            "different.txt",
            "copy-replay",
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:idempotency-key-reused");
}

#[tokio::test]
async fn copy_from_invisible_source_is_not_found() {
    let world = World::new().await;
    let visible = world
        .create_file(&world.alice, world.alice_root, "visible.txt", b"visible")
        .await;
    let (status, copy) = world
        .copy(
            &world.alice,
            node_id(&visible),
            world.alice_root,
            "visible-copy.txt",
            "visible-control",
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{copy}");

    let hidden_source = {
        let mut tx = begin(world.db.db(), world.household).await;
        let source = linked_file(
            &mut tx,
            &world.bob,
            world.bob_space,
            world.bob_root,
            "hidden.txt",
        )
        .await;
        tx.commit().await.unwrap();
        source
    };
    let (status, problem) = world
        .copy(
            &world.alice,
            hidden_source,
            world.alice_root,
            "hidden-copy.txt",
            "invisible-source",
        )
        .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:not-found");
}

#[tokio::test]
async fn small_folder_copy_completes_in_request() {
    let world = World::new().await;
    let source_folder = {
        let mut tx = begin(world.db.db(), world.household).await;
        let folder = common::linked_folder(
            &mut tx,
            &world.alice,
            world.alice_space,
            world.alice_root,
            "source",
        )
        .await;
        tx.commit().await.unwrap();
        folder
    };
    world
        .create_file(&world.alice, source_folder, "inside.txt", b"copy me")
        .await;

    let (status, copy) = world
        .copy(
            &world.alice,
            source_folder,
            world.alice_root,
            "small-copy",
            "copy-small-folder",
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{copy}");
    let count: i64 = {
        let mut tx = begin(world.db.db(), world.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes \
             WHERE household_id = core.current_household() AND parent_id = $1 AND name = 'inside.txt'",
        )
        .bind(node_id(&copy))
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    };
    assert_eq!(count, 1);
}

#[tokio::test]
async fn copy_into_view_only_folder_is_forbidden() {
    let world = World::new().await;
    let source = world
        .create_file(&world.alice, world.alice_root, "source.txt", b"bytes")
        .await;
    let target = {
        let mut tx = begin(world.db.db(), world.household).await;
        let target = common::linked_folder(
            &mut tx,
            &world.bob,
            world.bob_space,
            world.bob_root,
            "viewer-target",
        )
        .await;
        grant(
            &mut tx,
            &world.bob,
            vec![(
                ObjectRef::new("files/folder", target),
                "viewer",
                account_of(&world.alice),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        target
    };
    let (status, problem) = world
        .copy(
            &world.alice,
            node_id(&source),
            target,
            "copy.txt",
            "copy-no-edit",
        )
        .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn copy_folder_with_external_descendant_is_read_only() {
    let world = World::new().await;
    let source_folder = {
        let mut tx = begin(world.db.db(), world.household).await;
        let folder = common::linked_folder(
            &mut tx,
            &world.alice,
            world.alice_space,
            world.alice_root,
            "source",
        )
        .await;
        tx.commit().await.unwrap();
        folder
    };
    add_mount_with_external_file(&world, source_folder).await;

    let (status, problem) = world
        .copy(
            &world.alice,
            source_folder,
            world.alice_root,
            "copy-with-mount",
            "copy-external-descendant",
        )
        .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:files:read-only");
    let count: i64 = {
        let mut tx = begin(world.db.db(), world.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes WHERE household_id = core.current_household() \
             AND parent_id = $1 AND name = 'copy-with-mount'",
        )
        .bind(world.alice_root)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    };
    assert_eq!(count, 0);
}

#[tokio::test]
async fn copy_of_2000_files_returns_202_and_completes() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 2000).await;

    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "large-copy",
            "copy-2000-files",
        )
        .await;

    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    assert!(response["job"].is_string(), "{response}");
    let jobs = world.jobs.of_kind("files.copy-tree");
    assert_eq!(jobs.len(), 1);
    let payload: stube_files::copy::CopyPayload = serde_json::from_str(&jobs[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");
    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}
    assert_eq!(world.child_count(node_id(&response["folder"])).await, 2000);
}

#[tokio::test]
async fn large_copy_completes_nested_tree_after_short_batch() {
    let world = World::new().await;
    let source = world.create_folder(world.alice_root, "nested-source").await;
    let nested = world.create_file_folder(source, 500).await;
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "nested-copy",
            "copy-nested-large",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let jobs = world.jobs.of_kind("files.copy-tree");
    let payload: stube_files::copy::CopyPayload = serde_json::from_str(&jobs[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");

    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}

    let nested_copy: Uuid = {
        let mut tx = begin(world.db.db(), world.household).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_files.nodes WHERE household_id = core.current_household() \
             AND parent_id = $1 AND name = 'large-source' AND trashed_at IS NULL",
        )
        .bind(payload.target)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    };
    assert_eq!(
        world.child_count(nested_copy).await,
        500,
        "source folder {nested}"
    );
}

#[tokio::test]
async fn a_copy_keeps_who_wrote_its_content() {
    let world = World::new().await;
    for (total, name, accepted) in [
        (3_i64, "few", StatusCode::CREATED),
        (501, "many", StatusCode::ACCEPTED),
    ] {
        let parent = world.create_folder(world.alice_root, name).await;
        let source = world
            .create_file_folder(parent, usize::try_from(total).unwrap())
            .await;
        let link = format!("stube:core:link:{}", Uuid::now_v7());
        let mut tx = begin(world.db.db(), world.household).await;
        sqlx::query("UPDATE m_files.nodes SET written_by = $2 WHERE parent_id = $1")
            .bind(source)
            .bind(&link)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let target = format!("{name}-copy");
        let (status, response) = world
            .copy(&world.alice, source, world.alice_root, &target, &target)
            .await;
        assert_eq!(status, accepted, "{response}");
        let scope = TxScope::for_job(world.household, "files.copy-tree");
        if let Some(job) = world.jobs.of_kind("files.copy-tree").first() {
            let payload = serde_json::from_str(&job.payload).unwrap();
            while !stube_files::copy::step(&world.ctx, &scope, &payload)
                .await
                .unwrap()
            {}
        }

        let mut tx = begin(world.db.db(), world.household).await;
        let kept: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes copy JOIN m_files.nodes folder \
                 ON folder.id = copy.parent_id AND folder.name = $1 WHERE copy.written_by = $2",
        )
        .bind(&target)
        .bind(&link)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(kept, total, "{name}");
    }
}

#[tokio::test]
async fn large_copy_does_not_restore_trashed_descendants() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query(
        "UPDATE m_files.nodes SET trashed_at = now() \
         WHERE household_id = core.current_household() AND id = ( \
           SELECT id FROM m_files.nodes WHERE household_id = core.current_household() \
            AND parent_id = $1 ORDER BY name DESC LIMIT 1)",
    )
    .bind(source)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "copy-live-only",
            "copy-live-only",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let payload: stube_files::copy::CopyPayload =
        serde_json::from_str(&world.jobs.of_kind("files.copy-tree")[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");

    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}

    assert_eq!(world.child_count(payload.target).await, 500);
}

#[tokio::test]
async fn large_copy_skips_external_descendants_attached_after_acceptance() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "copy-before-mount",
            "copy-before-mount",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    add_mount_with_external_file(&world, source).await;
    let payload: stube_files::copy::CopyPayload =
        serde_json::from_str(&world.jobs.of_kind("files.copy-tree")[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");

    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}

    assert_eq!(world.child_count(payload.target).await, 501);
}

#[tokio::test]
async fn large_copy_does_not_skip_unmapped_same_name_destination() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "copy-with-collision",
            "copy-with-collision",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let target = node_id(&response["folder"]);
    world
        .create_file(&world.alice, target, "file-0000.txt", b"caller-created")
        .await;
    let payload: stube_files::copy::CopyPayload =
        serde_json::from_str(&world.jobs.of_kind("files.copy-tree")[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");

    assert!(
        stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .is_err()
    );
    assert_eq!(world.child_count(target).await, 1);
}

#[tokio::test]
async fn copy_retry_with_same_key_returns_same_job() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;

    let (first_status, first) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "large-retry",
            "copy-large-retry",
        )
        .await;
    let (replay_status, replay) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "large-retry",
            "copy-large-retry",
        )
        .await;

    assert_eq!(first_status, StatusCode::ACCEPTED, "{first}");
    assert_eq!(replay_status, StatusCode::ACCEPTED, "{replay}");
    assert_eq!(first["job"], replay["job"]);
    assert_eq!(first["folder"]["id"], replay["folder"]["id"]);
    assert_eq!(world.jobs.of_kind("files.copy-tree").len(), 1);
}

#[tokio::test]
async fn copy_tree_job_retries_committed_batch_without_duplicates() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "copy-resume",
            "copy-resume",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let jobs = world.jobs.of_kind("files.copy-tree");
    let payload: stube_files::copy::CopyPayload = serde_json::from_str(&jobs[0].payload).unwrap();
    let scope = TxScope::for_job(world.household, "files.copy-tree");
    world.blob_calls.puts.store(0, Ordering::Relaxed);
    world.blob_calls.reads.store(0, Ordering::Relaxed);

    assert!(
        !stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .unwrap()
    );
    assert_eq!(world.child_count(payload.target).await, 500);
    assert_eq!(world.blob_calls.puts.load(Ordering::Relaxed), 0);
    assert_eq!(world.blob_calls.reads.load(Ordering::Relaxed), 0);
    assert_eq!(world.child_count(payload.target).await, 500);
    assert!(
        !stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .unwrap()
    );
    assert_eq!(world.child_count(payload.target).await, 501);
    assert!(
        stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .unwrap()
    );
    assert_eq!(world.child_count(payload.target).await, 501);
    assert!(
        stube_files::copy::step(&world.ctx, &scope, &payload)
            .await
            .unwrap()
    );
    assert_eq!(world.child_count(payload.target).await, 501);
}

struct NeverCancelled;

impl JobControl for NeverCancelled {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn copy_tree_job_runs_after_worker_context_ready() {
    let world = World::new().await;
    let source = world.create_file_folder(world.alice_root, 501).await;
    let (status, response) = world
        .copy(
            &world.alice,
            source,
            world.alice_root,
            "worker-copy",
            "copy-worker-context",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let job = world.jobs.of_kind("files.copy-tree").remove(0);

    stube_files::Files::default()
        .worker_context_ready(world.ctx.clone())
        .unwrap();
    let outcome = stube_files::copy::job_kind()
        .handler
        .run(
            JobCtx::new(
                JobId::new(),
                "files.copy-tree",
                Some(world.household),
                1,
                Arc::new(NeverCancelled),
            ),
            job.payload,
        )
        .await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.child_count(node_id(&response["folder"])).await, 501);
}

async fn accept_shared_copy(world: &World) -> (Uuid, stube_files::copy::CopyPayload) {
    let source = world.create_file_folder(world.alice_root, 501).await;
    let mut tx = begin(world.db.db(), world.household).await;
    grant(
        &mut tx,
        &world.alice,
        vec![(
            ObjectRef::new("files/folder", source),
            "viewer",
            account_of(&world.bob),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    let (status, response) = world
        .copy(
            &world.bob,
            source,
            world.bob_root,
            "accepted",
            "queued-scope",
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{response}");
    let payload = serde_json::from_str(&world.jobs.of_kind("files.copy-tree")[0].payload).unwrap();
    (source, payload)
}

#[tokio::test]
async fn queued_copy_excludes_later_children() {
    let world = World::new().await;
    let (source, payload) = accept_shared_copy(&world).await;
    world
        .create_file(&world.alice, source, "later.txt", b"after acceptance")
        .await;
    let scope = TxScope::for_job(world.household, "files.copy-tree");
    while !stube_files::copy::step(&world.ctx, &scope, &payload)
        .await
        .unwrap()
    {}
    assert_eq!(world.child_count(payload.target).await, 501);
}

async fn assert_revocation_stops_copy(
    world: &World,
    payload: &stube_files::copy::CopyPayload,
    object: Uuid,
    relation: &str,
) {
    let scope = TxScope::for_job(world.household, "files.copy-tree");
    assert!(
        !stube_files::copy::step(&world.ctx, &scope, payload)
            .await
            .unwrap()
    );
    let mut tx = begin(world.db.db(), world.household).await;
    common::revoke(
        &mut tx,
        &world.alice,
        vec![(
            ObjectRef::new("files/folder", object),
            relation,
            account_of(&world.bob),
        )],
    )
    .await;
    tx.commit().await.unwrap();
    let problem = stube_files::copy::step(&world.ctx, &scope, payload)
        .await
        .unwrap_err();
    assert_eq!(problem.status(), StatusCode::FORBIDDEN);
    assert_eq!(world.child_count(payload.target).await, 500);
}

#[tokio::test]
async fn queued_copy_stops_after_view_revocation() {
    let world = World::new().await;
    let (source, payload) = accept_shared_copy(&world).await;
    assert_revocation_stops_copy(&world, &payload, source, "viewer").await;
}

#[tokio::test]
async fn queued_copy_stops_after_edit_revocation() {
    let world = World::new().await;
    let (_, payload) = accept_shared_copy(&world).await;
    assert_revocation_stops_copy(&world, &payload, world.bob_root, "owner").await;
}

#[tokio::test]
async fn queued_copy_rejects_legacy_payload() {
    let world = World::new().await;
    let (source, payload) = accept_shared_copy(&world).await;
    let job = serde_json::json!({"source": source, "target": payload.target}).to_string();
    let result = stube_files::copy::job_kind()
        .handler
        .run(
            JobCtx::new(
                JobId::new(),
                "files.copy-tree",
                Some(world.household),
                1,
                Arc::new(NeverCancelled),
            ),
            job,
        )
        .await;
    assert_eq!(
        result,
        JobOutcome::Permanent {
            code: stube_sdk::jobs::ErrorCode::PAYLOAD_INVALID
        }
    );
    assert_eq!(world.child_count(payload.target).await, 0);
}
