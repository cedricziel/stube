//! `WebDAV` writes (files task 22.1, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use std::fmt::Write as _;
use std::sync::Arc;
use std::time::Duration;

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
    storage: Storage,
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
            storage,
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

const MIB: usize = 1 << 20;

#[tokio::test(flavor = "multi_thread")]
async fn a_put_larger_than_the_default_body_limit_is_stored() {
    let world = World::new(None).await;
    let content = vec![7u8; 3 * MIB];
    let length = content.len().to_string();

    let (status, ..) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/photo.raw",
        OWNER,
        &[("content-length", &length)],
        Some(&content),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _, body) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/photo.raw",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body[..] == content[..]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_put_over_the_upload_limit_is_413_and_stores_nothing() {
    let mut world = World::new(None).await;
    world.storage = Storage::with_max_size(world.db.db(), 2 * MIB as u64);
    world.ctx = context_with(world.db.db(), world.storage.handle());

    let (status, ..) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/big.bin",
        OWNER,
        &[],
        Some(&vec![0; 2 * MIB + 1]),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);

    let (status, ..) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/big.bin",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_oversized_xml_body_is_413() {
    let world = World::new(None).await;
    let oversized = vec![b' '; MIB + 1];
    for method in ["PROPFIND", "PROPPATCH", "LOCK"] {
        let (status, ..) = common::send(
            world.app(),
            Method::from_bytes(method.as_bytes()).unwrap(),
            "/dav/files/home/",
            OWNER,
            &[("depth", "0")],
            Some(&oversized),
        )
        .await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{method}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_put_that_is_cut_off_leaves_the_old_file() {
    use tower::ServiceExt as _;

    let world = World::new(None).await;
    let path = "/dav/files/home/letter.txt";
    let (status, ..) = common::send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[],
        Some(b"the old letter"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let chunks = stream::iter([
        Ok(Bytes::from(vec![1; 2 * MIB])),
        Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof)),
    ]);
    let request = http::Request::put(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {OWNER}"))
        .body(axum::body::Body::from_stream(chunks))
        .unwrap();
    let response = world.app().oneshot(request).await.unwrap();
    assert!(!response.status().is_success(), "{}", response.status());

    let (status, _, body) = common::send(world.app(), Method::GET, path, OWNER, &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], b"the old letter");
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

/// More nodes than one batch: the request copies them batch by batch itself.
#[tokio::test(flavor = "multi_thread")]
async fn copy_of_more_than_one_batch_copies_every_node() {
    let mut world = World::new(None).await;
    let (ctx, events, _) =
        common::context_with_recorders(world.db.db(), world.storage.handle(), Value::Null);
    world.ctx = ctx;
    let (space, _) = common::home(&world.ctx, &world.owner).await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    let source = common::linked_folder(&mut tx, &world.owner, space, world.root, "large").await;
    let children: Vec<(Uuid,)> = sqlx::query_as(
        "INSERT INTO m_files.nodes (id, household_id, kind, space_id, parent_id, name, name_key, origin) \
         SELECT gen_random_uuid(), core.current_household(), 'folder', space_id, $1, \
                'child-' || n::text, 'child-' || n::text, 'managed' \
         FROM m_files.nodes, generate_series(1, 501) n WHERE id = $1 RETURNING id",
    )
    .bind(source)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let parents = children.into_iter().map(|(id,)| {
        (
            ObjectRef::new("files/folder", id),
            "parent",
            SubjectRef::new("files/folder", source),
        )
    });
    common::grant(&mut tx, &world.owner, parents.collect()).await;
    tx.commit().await.unwrap();
    let (status, _, body) = common::send(
        world.app(),
        Method::PUT,
        "/dav/files/home/large/note.txt",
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

    let before = events.published().len();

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
    let (status, _, content) = common::send(
        world.app(),
        Method::GET,
        "/dav/files/home/copied/note.txt",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&content[..], b"hello WebDAV");
    let mut tx = common::begin(world.db.db(), world.household).await;
    let copied: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.nodes c JOIN m_files.nodes f \
           ON (c.household_id, c.parent_id) = (f.household_id, f.id) \
         WHERE f.parent_id = $1 AND f.name = 'copied'",
    )
    .bind(world.root)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(copied, 502);
    let created: Vec<String> = events.published()[before..]
        .iter()
        .filter(|event| event.type_.ends_with(".created"))
        .map(|event| event.subject.to_string())
        .collect();
    let subjects: std::collections::BTreeSet<&String> = created.iter().collect();
    assert_eq!(
        (created.len(), subjects.len()),
        (503, 503),
        "one per node, and one for the folder itself"
    );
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
    // Rows inserted a moment ago have no statistics yet, and the subtree query is then
    // planned as if they were not there: seconds instead of milliseconds.
    sqlx::query("ANALYZE m_files.nodes")
        .execute(tx.conn())
        .await
        .unwrap();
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

/// What a client holds from the old server must not match anything written after a
/// restore, or its conditional `PUT` overwrites newer content.
#[tokio::test(flavor = "multi_thread")]
async fn a_tag_from_before_a_restore_matches_nothing_written_after_it() {
    let world = World::new(None).await;
    world.seed_file("notes.txt", b"one").await;
    let put = async |path: &str, headers: &[(&str, &str)], body: &[u8]| {
        common::send(world.app(), Method::PUT, path, OWNER, headers, Some(body)).await
    };
    let tag = async |path: &str| {
        let (_, headers, _) = common::send(world.app(), Method::GET, path, OWNER, &[], None).await;
        headers.get("etag").unwrap().to_str().unwrap().to_owned()
    };
    let notes = "/dav/files/home/notes.txt";
    let (status, _, _) = put(notes, &[], b"two, after the backup").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let held = tag(notes).await;

    // The restore: the row is back at the backup, and the floor is raised.
    let admin = sqlx::PgPool::connect(world.db.admin_url()).await.unwrap();
    sqlx::query("UPDATE m_files.nodes SET content_version = content_version - 1")
        .execute(&admin)
        .await
        .unwrap();
    stube_db::versions::record_floor(&mut admin.acquire().await.unwrap())
        .await
        .unwrap();
    stube_db::versions::raise_floor(world.db.db())
        .await
        .unwrap();

    let (status, _, _) = put(notes, &[], b"written since the restore").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _, _) = put(notes, &[("if-match", &held)], b"the old client's copy").await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    let (_, _, kept) = common::send(world.app(), Method::GET, notes, OWNER, &[], None).await;
    assert_eq!(&kept[..], b"written since the restore");

    // A file made again at a path gets no tag the old server gave there either.
    let (status, _, _) = put("/dav/files/home/again.txt", &[], b"new").await;
    assert_eq!(status, StatusCode::CREATED);
    let new = tag("/dav/files/home/again.txt").await;
    let number: i64 = new.trim_matches('"').parse().unwrap();
    assert!(number > 1_700_000_000_000_000, "{new}");
}

/// What accounts and the household have set aside for uploads in progress.
async fn reserved(world: &World) -> i64 {
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query_scalar(
        "SELECT COALESCE(sum(reserved_bytes), 0)::bigint FROM core.storage_usage \
         WHERE household_id = core.current_household()",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_put_that_stalls_ends_frees_its_reservation_and_keeps_the_old_file() {
    use futures_util::StreamExt as _;
    use tower::ServiceExt as _;

    let mut world = World::new(None).await;
    world.storage = Storage::with_upload_expiry(world.db.db(), Duration::from_secs(2));
    world.ctx = context_with(world.db.db(), world.storage.handle());
    let path = "/dav/files/home/letter.txt";
    let (status, ..) = common::send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[],
        Some(b"the old letter"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let before = reserved(&world).await;

    // Some bytes arrive, then nothing, and the connection stays open.
    let chunks = stream::iter([Ok::<_, std::io::Error>(Bytes::from(vec![1; 2 * MIB]))])
        .chain(stream::pending());
    let request = http::Request::put(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {OWNER}"))
        .body(axum::body::Body::from_stream(chunks))
        .unwrap();
    let response = tokio::time::timeout(Duration::from_secs(30), world.app().oneshot(request))
        .await
        .expect("the stalled upload ends")
        .unwrap();

    assert_eq!(response.status(), StatusCode::REQUEST_TIMEOUT);
    assert_eq!(reserved(&world).await, before);
    let (status, _, body) = common::send(world.app(), Method::GET, path, OWNER, &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], b"the old letter");
}
