//! `WebDAV` writes (files task 22.1, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use std::fmt::Write as _;
use std::sync::Arc;

use axum::body::Bytes;
use common::{Storage, app_with_tokens_and_passwords, context_with, household, member, migrated};
use futures_util::stream;
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_files::{tree::OnConflict, uploads};
use stube_sdk::authz::{ObjectRef, SubjectRef};
use stube_sdk::db::sqlx;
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

    /// How many `Create` activities the household has recorded.
    async fn create_activities(&self) -> i64 {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM core.activities \
             WHERE household_id = core.current_household() AND type = 'Create'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// The accounts that recorded a `Create` for `object`.
    async fn creators_of(&self, object: Uuid) -> Vec<Uuid> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let actors = sqlx::query_scalar(
            "SELECT actor_id FROM core.activities \
             WHERE household_id = core.current_household() AND object_id = $1 AND type = 'Create'",
        )
        .bind(object)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        actors
    }

    /// Every activity the household has recorded: type, actor kind and id, object kind
    /// and id.
    async fn activities(&self) -> Vec<(String, String, Uuid, String, Uuid)> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let rows = sqlx::query_as(
            "SELECT type, actor_kind, actor_id, object_kind, object_id FROM core.activities \
             WHERE household_id = core.current_household() ORDER BY id",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    /// The nodes directly below `parent`.
    async fn child_count(&self, parent: Uuid) -> i64 {
        let mut tx = common::begin(self.db.db(), self.household).await;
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

    /// The id of the owner's child `name` of `parent`.
    async fn child_id(&self, parent: Uuid, name: &str) -> Uuid {
        let children = self.children(parent).await;
        let child = children.iter().find(|item| item["name"] == name).unwrap();
        Uuid::parse_str(child["id"].as_str().unwrap().rsplit(':').next().unwrap()).unwrap()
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

#[tokio::test(flavor = "multi_thread")]
async fn move_overwrite_f_onto_existing_is_412() {
    let world = World::new(None).await;
    world.seed_file("source.txt", b"source").await;
    world.seed_file("target.txt", b"target").await;

    let (status, _, _) = common::send(
        world.app(),
        Method::from_bytes(b"MOVE").unwrap(),
        "/dav/files/home/source.txt",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/target.txt"),
            ("overwrite", "F"),
        ],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    assert_eq!(world.children(world.root).await.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn move_overwrite_t_trashes_target() {
    let world = World::new(None).await;
    world.seed_file("source.txt", b"source").await;
    world.seed_file("target.txt", b"target").await;

    let (status, _, _) = common::send(
        world.app(),
        Method::from_bytes(b"MOVE").unwrap(),
        "/dav/files/home/source.txt",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/target.txt"),
            ("overwrite", "T"),
        ],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(world.children(world.root).await.len(), 1);
    let (status, _, _) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/target.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let mut tx = common::begin(world.db.db(), world.household).await;
    let trashed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.nodes WHERE household_id = core.current_household() \
         AND name = 'target.txt' AND trashed_at IS NOT NULL)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(trashed);
}

#[tokio::test(flavor = "multi_thread")]
async fn foreign_destination_is_502() {
    let world = World::new(None).await;
    world.seed_file("source.txt", b"source").await;

    let (status, _, _) = common::send(
        world.app(),
        Method::from_bytes(b"MOVE").unwrap(),
        "/dav/files/home/source.txt",
        OWNER,
        &[
            ("host", "files.test"),
            (
                "destination",
                "https://elsewhere.invalid/dav/files/home/target.txt",
            ),
        ],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(world.children(world.root).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_over_10000_nodes_is_refused_before_copying() {
    let world = World::new(None).await;
    let (space, _) = common::home(&world.ctx, &world.owner).await;
    let household = world.household;
    let mut tx = common::begin(world.db.db(), household).await;
    let source = common::linked_folder(&mut tx, &world.owner, space, world.root, "large").await;
    let children: Vec<(Uuid,)> = sqlx::query_as(
        "INSERT INTO m_files.nodes (id, household_id, kind, space_id, parent_id, name, name_key, origin) \
         SELECT gen_random_uuid(), core.current_household(), 'folder', space_id, $1, \
                'child-' || n::text, 'child-' || n::text, 'managed' \
         FROM m_files.nodes, generate_series(1, 10001) n WHERE id = $1 RETURNING id",
    )
    .bind(source)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    common::grant(
        &mut tx,
        &world.owner,
        children
            .into_iter()
            .map(|(id,)| {
                (
                    ObjectRef::new("files/folder", id),
                    "parent",
                    SubjectRef::new("files/folder", source),
                )
            })
            .collect(),
    )
    .await;
    tx.commit().await.unwrap();

    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/large/",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/copied/"),
        ],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert!(String::from_utf8_lossy(&response).contains("copy-too-large"));
    assert!(
        world
            .children(world.root)
            .await
            .iter()
            .all(|item| item["name"] != "copied")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn copy_records_create_activity_for_the_requester() {
    let world = World::new(None).await;
    world.seed_file("source.txt", b"body").await;

    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/source.txt",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/copy.txt"),
        ],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let children = world.children(world.root).await;
    let copy = children
        .iter()
        .find(|item| item["name"] == "copy.txt")
        .unwrap();
    let copy_id =
        Uuid::parse_str(copy["id"].as_str().unwrap().rsplit(':').next().unwrap()).unwrap();
    assert_eq!(
        world.creators_of(copy_id).await,
        vec![world.owner.account_id().unwrap().uuid()]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn denied_copy_records_no_activity() {
    let world = World::new(None).await;
    world.seed_file("source.txt", b"body").await;
    let before = world.create_activities().await;

    let (status, _, _) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/source.txt",
        READ_ONLY,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/denied.txt"),
        ],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(world.create_activities().await, before);
}

/// Seeds the owner's `large` folder with `descendants` subfolders, each with its parent tuple
/// written as the owner, and returns its id.
async fn seed_large_folder(world: &World, descendants: i32) -> Uuid {
    let (space, _) = common::home(&world.ctx, &world.owner).await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    let source = common::linked_folder(&mut tx, &world.owner, space, world.root, "large").await;
    let children: Vec<(Uuid,)> = sqlx::query_as(
        "INSERT INTO m_files.nodes (id, household_id, kind, space_id, parent_id, name, name_key, origin) \
         SELECT gen_random_uuid(), core.current_household(), 'folder', space_id, $1, \
                'child-' || n::text, 'child-' || n::text, 'managed' \
         FROM m_files.nodes, generate_series(1, $2) n WHERE id = $1 RETURNING id",
    )
    .bind(source)
    .bind(descendants)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    common::grant(
        &mut tx,
        &world.owner,
        children
            .into_iter()
            .map(|(id,)| {
                (
                    ObjectRef::new("files/folder", id),
                    "parent",
                    SubjectRef::new("files/folder", source),
                )
            })
            .collect(),
    )
    .await;
    tx.commit().await.unwrap();
    source
}

#[tokio::test(flavor = "multi_thread")]
async fn batched_dav_copy_records_one_root_activity_for_the_requester() {
    // More than one copy batch (500), under the 10000-node WebDAV limit.
    const DESCENDANTS: i32 = 600;
    let world = World::new(None).await;
    seed_large_folder(&world, DESCENDANTS).await;
    let before = world.activities().await;

    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/large/",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/copied/"),
        ],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let copied = world.child_id(world.root, "copied").await;
    assert_eq!(
        world.child_count(copied).await,
        i64::from(DESCENDANTS),
        "the job batches copied every descendant"
    );
    let after = world.activities().await;
    assert_eq!(
        after.len(),
        before.len() + 1,
        "one activity for the whole copy, none per descendant: {after:?}"
    );
    assert_eq!(
        after
            .iter()
            .filter(|row| row.4 == copied)
            .collect::<Vec<_>>(),
        vec![&(
            "Create".to_owned(),
            "core/account".to_owned(),
            world.owner.account_id().unwrap().uuid(),
            "files/folder".to_owned(),
            copied,
        )]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn batched_dav_copy_carries_uploaded_file_content() {
    const DESCENDANTS: i32 = 600;
    let world = World::new(None).await;
    seed_large_folder(&world, DESCENDANTS).await;
    let (status, _, response) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/large/notes.txt",
        OWNER,
        &[],
        Some(b"kept across the batches"),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&response)
    );

    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/large/",
        OWNER,
        &[
            ("host", "files.test"),
            ("destination", "http://files.test/dav/files/home/copied/"),
        ],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let copied = world.child_id(world.root, "copied").await;
    assert_eq!(world.child_count(copied).await, i64::from(DESCENDANTS) + 1);
    let (status, _, body) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/copied/notes.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], b"kept across the batches");
}

#[tokio::test(flavor = "multi_thread")]
async fn destination_acl_denied_copy_records_no_activity() {
    let world = World::new(None).await;
    let (space, _) = common::home(&world.ctx, &world.viewer).await;
    let shared = world.share_viewer_folder("Shared").await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    common::linked_folder(&mut tx, &world.viewer, space, world.viewer_root, "source").await;
    tx.commit().await.unwrap();
    let before = world.activities().await;

    // The viewer's token carries the files write scope; only the ACL on the destination
    // refuses.
    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"COPY").unwrap(),
        "/dav/files/home/source/",
        VIEWER,
        &[
            ("host", "files.test"),
            (
                "destination",
                "http://files.test/dav/files/home/Shared/copied/",
            ),
        ],
        None,
    )
    .await;

    assert_eq!(
        status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&response)
    );
    assert_eq!(world.activities().await, before);
    assert!(
        world
            .children_as(shared, VIEWER)
            .await
            .iter()
            .all(|item| item["name"] != "copied")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn proppatch_stores_dead_property_and_refuses_live() {
    let world = World::new(None).await;
    world.seed_file("property.txt", b"body").await;
    let patch = br#"<D:propertyupdate xmlns:D="DAV:" xmlns:X="urn:test">
        <D:set><D:prop><X:color>blue</X:color></D:prop></D:set>
    </D:propertyupdate>"#;

    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"PROPPATCH").unwrap(),
        "/dav/files/home/property.txt",
        OWNER,
        &[("content-type", "application/xml")],
        Some(patch),
    )
    .await;

    assert_eq!(
        status,
        StatusCode::MULTI_STATUS,
        "{}",
        String::from_utf8_lossy(&response)
    );
    let find = br#"<D:propfind xmlns:D="DAV:" xmlns:X="urn:test"><D:prop><X:color/></D:prop></D:propfind>"#;
    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"PROPFIND").unwrap(),
        "/dav/files/home/property.txt",
        OWNER,
        &[("depth", "0")],
        Some(find),
    )
    .await;
    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(String::from_utf8_lossy(&response).contains("blue"));
    let live = br#"<D:propertyupdate xmlns:D="DAV:"><D:remove><D:prop><D:getetag/></D:prop></D:remove></D:propertyupdate>"#;
    let (status, _, response) = common::send(
        world.app(),
        Method::from_bytes(b"PROPPATCH").unwrap(),
        "/dav/files/home/property.txt",
        OWNER,
        &[("content-type", "application/xml")],
        Some(live),
    )
    .await;
    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(String::from_utf8_lossy(&response).contains("403"));
}

#[tokio::test(flavor = "multi_thread")]
async fn proppatch_over_64_properties_is_refused() {
    let world = World::new(None).await;
    world.seed_file("property.txt", b"body").await;
    let mut properties = String::new();
    for index in 0..65 {
        write!(&mut properties, "<X:p{index}>v</X:p{index}>").unwrap();
    }
    let body = format!(
        "<D:propertyupdate xmlns:D=\"DAV:\" xmlns:X=\"urn:test\"><D:set><D:prop>{properties}</D:prop></D:set></D:propertyupdate>"
    );

    let (status, _, _) = common::send(
        world.app(),
        Method::from_bytes(b"PROPPATCH").unwrap(),
        "/dav/files/home/property.txt",
        OWNER,
        &[("content-type", "application/xml")],
        Some(body.as_bytes()),
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn repeated_put_with_idempotency_key_header_is_ignored() {
    let world = World::new(None).await;
    for contents in [b"first".as_slice(), b"second".as_slice()] {
        let (status, _, _) = common::send(
            world.app(),
            Method::PUT,
            "/dav/files/home/retry.txt",
            OWNER,
            &[("idempotency-key", "same-key")],
            Some(contents),
        )
        .await;
        assert!([StatusCode::CREATED, StatusCode::NO_CONTENT].contains(&status));
    }
    let (status, _, body) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/retry.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"second");
}
