//! Managed node copies (files task 10.3, design D8).

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use common::{
    Storage, account_of, app, begin, call, context_with, grant, home, household, linked_file,
    member, migrated,
};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use uuid::Uuid;

const FILES: &str = "/api/files/v1/files";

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
    alice: stube_sdk::Principal,
    bob: stube_sdk::Principal,
    alice_space: Uuid,
    alice_root: Uuid,
    bob_space: Uuid,
    bob_root: Uuid,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let alice = member(db.db(), household, "member").await;
        let bob = member(db.db(), household, "member").await;
        let storage = Storage::unlimited(db.db());
        let ctx = context_with(db.db(), storage.handle());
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
        }
    }

    fn app(&self, principal: &stube_sdk::Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal.clone(), "test")
    }

    async fn create_file(
        &self,
        principal: &stube_sdk::Principal,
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
        principal: &stube_sdk::Principal,
        source: Uuid,
        parent: Uuid,
        name: &str,
        key: &str,
    ) -> (StatusCode, Value) {
        call(
            self.app(principal),
            Method::POST,
            &format!("/api/files/v1/nodes/{source}/copy"),
            "test",
            Some(key),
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
}

#[tokio::test]
async fn file_copy_shares_blob_without_new_bytes() {
    let world = World::new().await;
    let source = world
        .create_file(&world.alice, world.alice_root, "source.txt", b"same bytes")
        .await;
    let source_id = node_id(&source);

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
    {
        let mut tx = begin(world.db.db(), world.household).await;
        grant(
            &mut tx,
            &world.bob,
            vec![(
                ObjectRef::new("files/file", source_id),
                "viewer",
                account_of(&world.alice),
            )],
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
        world.app(&world.bob),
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
}
