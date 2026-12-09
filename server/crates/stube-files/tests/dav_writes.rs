//! `WebDAV` writes (files task 22.1, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{Storage, app_with_tokens_and_passwords, context_with, household, member, migrated};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_sdk::authz::ObjectRef;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

const OWNER: &str = "owner";
const VIEWER: &str = "viewer";
const READ_ONLY: &str = "read-only";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    viewer: Principal,
    read_only: Principal,
    ctx: ModuleCtx,
    _storage: Storage,
    space: Uuid,
    root: Uuid,
}

impl World {
    async fn new(account_quota: Option<u64>) -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let viewer = member(db.db(), household, "member").await;
        let read_only = common::principal_with(&owner, &["files:read"]);
        let storage = account_quota.map_or_else(
            || Storage::unlimited(db.db()),
            |bytes| Storage::with_account_quota(db.db(), bytes),
        );
        let ctx = context_with(db.db(), storage.handle());
        let (space, root) = common::home(&ctx, &owner).await;
        Self {
            db,
            household,
            owner,
            viewer,
            read_only,
            ctx,
            _storage: storage,
            space,
            root,
        }
    }

    fn app(&self) -> axum::Router {
        app_with_tokens_and_passwords(
            &self.db,
            self.ctx.clone(),
            &[
                (OWNER, self.owner.clone()),
                (VIEWER, self.viewer.clone()),
                (READ_ONLY, self.read_only.clone()),
            ],
            Arc::new(common::OnePassword {
                username: "readonly".to_owned(),
                password: "read-only-password".to_owned(),
                principal: self.read_only.clone(),
            }),
        )
    }

    async fn children(&self, parent: Uuid) -> Vec<Value> {
        let (status, _, body) = common::send(
            self.app(),
            Method::GET,
            &format!("/api/files/v1/folders/{parent}/children"),
            OWNER,
            &[],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
        serde_json::from_slice::<Value>(&body).unwrap()["items"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn share_viewer_folder(&self, name: &str) -> Uuid {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let folder = common::linked_folder(&mut tx, &self.owner, self.space, self.root, name).await;
        common::grant(
            &mut tx,
            &self.owner,
            vec![(
                ObjectRef::new("files/folder", folder),
                "viewer",
                common::account_of(&self.viewer),
            )],
        )
        .await;
        tx.commit().await.unwrap();
        folder
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn put_creates_file_visible_over_rest() {
    let world = World::new(None).await;

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/letter.txt",
        OWNER,
        &[("content-type", "text/plain")],
        Some(b"hello WebDAV"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let children = world.children(world.root).await;
    let file = children
        .iter()
        .find(|item| item["name"] == "letter.txt")
        .unwrap();
    assert_eq!(file["size"], 12);
}

#[tokio::test(flavor = "multi_thread")]
async fn put_by_viewer_is_403() {
    let world = World::new(None).await;
    world.share_viewer_folder("Shared").await;

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/Shared/private.txt",
        VIEWER,
        &[],
        Some(b"no write"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert!(
        world
            .children(world.root)
            .await
            .iter()
            .all(|item| item["name"] != "private.txt")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn put_over_quota_is_507() {
    let world = World::new(Some(1)).await;

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/too-large.txt",
        OWNER,
        &[],
        Some(b"two bytes"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::INSUFFICIENT_STORAGE,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(world.children(world.root).await, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn mkcol_with_missing_parent_is_409() {
    let world = World::new(None).await;

    let (status, _, body) = common::send(
        world.app(),
        Method::from_bytes(b"MKCOL").unwrap(),
        "/dav/files/home/missing/child/",
        OWNER,
        &[],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "{}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(world.children(world.root).await, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn read_only_app_password_cannot_mkcol() {
    let world = World::new(None).await;

    let (status, _, body) = common::send_raw(
        world.app(),
        Method::from_bytes(b"MKCOL").unwrap(),
        "/dav/files/home/readonly/",
        &[(
            "authorization",
            "Basic cmVhZG9ubHk6cmVhZC1vbmx5LXBhc3N3b3Jk",
        )],
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(world.children(world.root).await, Vec::<Value>::new());
}
