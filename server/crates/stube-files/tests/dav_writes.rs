//! `WebDAV` writes (files task 22.1, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use std::sync::Arc;

use axum::body::Bytes;
use common::{Storage, app_with_tokens_and_passwords, context_with, household, member, migrated};
use futures_util::stream;
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_files::{tree::OnConflict, uploads};
use stube_sdk::authz::{ObjectRef, SubjectRef};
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
    root: Uuid,
    viewer_root: Uuid,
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
        let (_, root) = common::home(&ctx, &owner).await;
        let (_, viewer_root) = common::home(&ctx, &viewer).await;
        Self {
            db,
            household,
            owner,
            viewer,
            read_only,
            ctx,
            _storage: storage,
            root,
            viewer_root,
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
        self.children_as(parent, OWNER).await
    }

    async fn children_as(&self, parent: Uuid, token: &str) -> Vec<Value> {
        let (status, _, body) = common::send(
            self.app(),
            Method::GET,
            &format!("/api/files/v1/folders/{parent}/children"),
            token,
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
        let (space, root) = common::home(&self.ctx, &self.viewer).await;
        let mut tx = common::begin(self.db.db(), self.household).await;
        let folder = common::linked_folder(&mut tx, &self.viewer, space, root, name).await;
        common::revoke(
            &mut tx,
            &self.viewer,
            vec![(
                ObjectRef::new("files/folder", folder),
                "parent",
                SubjectRef::new("files/folder", root),
            )],
        )
        .await;
        common::grant(
            &mut tx,
            &self.viewer,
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

    async fn seed_file(&self, name: &str, content: &[u8]) -> i64 {
        let bytes = Bytes::copy_from_slice(content);
        let body: stube_sdk::ByteStream =
            Box::pin(stream::once(async move { Ok::<_, std::io::Error>(bytes) }));
        let (_, file) = uploads::write(
            &self.ctx,
            &self.owner,
            self.root,
            name,
            Some("text/plain"),
            OnConflict::Fail,
            body,
        )
        .await
        .unwrap();
        file.content_version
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
            .children_as(world.viewer_root, VIEWER)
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
async fn mkcol_creates_folder_visible_over_rest() {
    let world = World::new(None).await;

    let (status, _, body) = common::send(
        world.app(),
        Method::from_bytes(b"MKCOL").unwrap(),
        "/dav/files/home/Letters/",
        OWNER,
        &[],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let folder = world
        .children(world.root)
        .await
        .into_iter()
        .find(|item| item["name"] == "Letters")
        .unwrap();
    assert_eq!(folder["kind"], "folder");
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

#[tokio::test(flavor = "multi_thread")]
async fn put_if_none_match_star_refuses_existing_file() {
    let world = World::new(None).await;
    let version = world.seed_file("conditional.txt", b"before").await;

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/conditional.txt",
        OWNER,
        &[("if-none-match", "*")],
        Some(b"after"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::PRECONDITION_FAILED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let file = world
        .children(world.root)
        .await
        .into_iter()
        .find(|item| item["name"] == "conditional.txt")
        .unwrap();
    assert_eq!(file["content_version"], version);
}

#[tokio::test(flavor = "multi_thread")]
async fn put_if_match_accepts_current_content_tag() {
    let world = World::new(None).await;
    world.seed_file("conditional.txt", b"before").await;
    let (read_status, headers, _) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/conditional.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(read_status, StatusCode::OK);
    let etag = headers.get("etag").unwrap().to_str().unwrap().to_owned();

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/conditional.txt",
        OWNER,
        &[("if-match", &etag)],
        Some(b"after"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "{}",
        String::from_utf8_lossy(&body)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn put_if_match_rejects_stale_content_tag() {
    let world = World::new(None).await;
    world.seed_file("conditional.txt", b"before").await;

    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/conditional.txt",
        OWNER,
        &[("if-match", "\"0\"")],
        Some(b"after"),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::PRECONDITION_FAILED,
        "{}",
        String::from_utf8_lossy(&body)
    );
}
