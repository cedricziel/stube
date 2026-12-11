//! `WebDAV` locks (Files task 23, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use common::{
    Storage, app_with_tokens, begin, context_with, household, linked_file, member, migrated, send,
};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_files::spaces::{Audience, NewSpace, SpaceRole};
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

const OWNER: &str = "owner";
const EDITOR: &str = "editor";

const LOCK_BODY: &[u8] = br#"<D:lockinfo xmlns:D="DAV:">
    <D:lockscope><D:exclusive/></D:lockscope>
    <D:locktype><D:write/></D:locktype>
    <D:owner>stube test</D:owner>
</D:lockinfo>"#;

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    editor: Principal,
    ctx: ModuleCtx,
    _storage: Storage,
    root: Uuid,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let editor = member(db.db(), household, "member").await;
        let storage = Storage::unlimited(db.db());
        let ctx = context_with(db.db(), storage.handle());
        let (_, root) = common::home(&ctx, &owner).await;
        Self {
            db,
            household,
            owner,
            editor,
            ctx,
            _storage: storage,
            root,
        }
    }

    fn app(&self) -> axum::Router {
        app_with_tokens(
            &self.db,
            self.ctx.clone(),
            &[(OWNER, self.owner.clone()), (EDITOR, self.editor.clone())],
        )
    }

    async fn file(&self, name: &str) -> Uuid {
        let (space, _) = common::home(&self.ctx, &self.owner).await;
        let mut tx = begin(self.db.db(), self.household).await;
        let id = linked_file(&mut tx, &self.owner, space, self.root, name).await;
        tx.commit().await.unwrap();
        id
    }

    async fn shared_file(&self, name: &str, role: SpaceRole) -> (String, Uuid) {
        let space = stube_files::spaces::create(
            &self.ctx,
            &self.owner,
            NewSpace {
                name: "Shared".to_owned(),
                audience: Audience::Members,
                role,
            },
        )
        .await
        .unwrap();
        let root = Uuid::parse_str(space.root.rsplit(':').next().unwrap()).unwrap();
        let mut tx = begin(self.db.db(), self.household).await;
        let id = linked_file(&mut tx, &self.owner, space.id, root, name).await;
        tx.commit().await.unwrap();
        (format!("/dav/files/spaces/Shared/{name}"), id)
    }

    async fn lock(&self, path: &str, body: &[u8], timeout: &str) -> (StatusCode, String) {
        let (status, _, response) = send(
            self.app(),
            Method::from_bytes(b"LOCK").unwrap(),
            path,
            OWNER,
            &[("content-type", "application/xml"), ("timeout", timeout)],
            Some(body),
        )
        .await;
        (status, String::from_utf8_lossy(&response).into_owned())
    }
}

fn lock_token(response: &str) -> String {
    response
        .split_once("urn:uuid:")
        .unwrap()
        .1
        .split_once('<')
        .unwrap()
        .0
        .to_owned()
}

async fn replay_lock_write_unlock(world: &World, path: &str, user_agent: &str, body: &[u8]) {
    let (status, response) = world.lock(path, body, "Second-600").await;
    assert_eq!(status, StatusCode::OK, "{user_agent}: {response}");
    let token = lock_token(&response);
    let (status, _, response) = send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[
            ("if", &format!("(<urn:uuid:{token}>)")),
            ("user-agent", user_agent),
        ],
        Some(b"transcript save"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{user_agent}: {response:?}");
    let (status, _, response) = send(
        world.app(),
        Method::from_bytes(b"UNLOCK").unwrap(),
        path,
        OWNER,
        &[
            ("lock-token", &format!("<urn:uuid:{token}>")),
            ("user-agent", user_agent),
        ],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{user_agent}: {response:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_put_with_token_unlock_succeeds() {
    let world = World::new().await;
    world.file("budget.xlsx").await;
    let path = "/dav/files/home/budget.xlsx";
    let (status, response) = world.lock(path, LOCK_BODY, "Second-600").await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let token = lock_token(&response);
    let propfind =
        br#"<D:propfind xmlns:D="DAV:"><D:prop><D:lockdiscovery/></D:prop></D:propfind>"#;
    let (status, _, response) = send(
        world.app(),
        Method::from_bytes(b"PROPFIND").unwrap(),
        path,
        OWNER,
        &[("depth", "0"), ("content-type", "application/xml")],
        Some(propfind),
    )
    .await;
    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(String::from_utf8_lossy(&response).contains(&token));

    let (status, _, response) = send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[("if", &format!("(<urn:uuid:{token}>)"))],
        Some(b"updated workbook"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{response:?}");
    let (status, _, response) = send(
        world.app(),
        Method::from_bytes(b"UNLOCK").unwrap(),
        path,
        OWNER,
        &[("lock-token", &format!("<urn:uuid:{token}>"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{response:?}");
    let (status, _, response) = send(
        world.app(),
        Method::from_bytes(b"PROPFIND").unwrap(),
        path,
        OWNER,
        &[("depth", "0"), ("content-type", "application/xml")],
        Some(propfind),
    )
    .await;
    assert_eq!(status, StatusCode::MULTI_STATUS);
    assert!(!String::from_utf8_lossy(&response).contains(&token));
    let (status, _, response) = send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[],
        Some(b"after unlock"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{response:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn refresh_preserves_owner_and_returns_discovery_without_a_new_token() {
    let world = World::new().await;
    world.file("plan.txt").await;
    let path = "/dav/files/home/plan.txt";
    let (status, body) = world.lock(path, LOCK_BODY, "Second-60").await;
    assert_eq!(status, StatusCode::OK);
    let token = lock_token(&body);
    let (status, headers, body) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        path,
        OWNER,
        &[("if", &format!("(<urn:uuid:{token}>)"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(!headers.contains_key("lock-token"));
    let discovery = String::from_utf8(body.to_vec()).unwrap();
    assert!(discovery.contains("stube test"));
    assert!(discovery.contains(&token));
}

#[tokio::test(flavor = "multi_thread")]
async fn put_without_token_on_locked_file_is_423() {
    let world = World::new().await;
    world.file("budget.xlsx").await;
    let path = "/dav/files/home/budget.xlsx";
    let (status, response) = world.lock(path, LOCK_BODY, "Second-600").await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let (status, _, response) = send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[],
        Some(b"missing lock token"),
    )
    .await;
    assert_eq!(status, StatusCode::LOCKED, "{response:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_on_unmapped_url_creates_empty_file() {
    let world = World::new().await;
    let path = "/dav/files/home/new-document.txt";
    let (status, response) = world.lock(path, LOCK_BODY, "Second-600").await;
    assert_eq!(status, StatusCode::CREATED, "{response}");
    assert!(response.contains("<D:lockdiscovery>"), "{response}");
    let (status, _, response) = send(world.app(), Method::GET, path, OWNER, &[], None).await;
    assert_eq!(status, StatusCode::OK, "{response:?}");
    assert!(response.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn viewer_cannot_lock() {
    let world = World::new().await;
    let (path, _) = world.shared_file("locked.txt", SpaceRole::Viewer).await;

    let (status, _, response) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        &path,
        EDITOR,
        &[("content-type", "application/xml")],
        Some(LOCK_BODY),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{response:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_rename_of_file_locked_by_other_account_is_files_locked() {
    let world = World::new().await;
    let (path, file) = world.shared_file("budget.xlsx", SpaceRole::Editor).await;
    let (status, response) = world.lock(&path, LOCK_BODY, "Second-600").await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let (status, _, body) = common::call_with(
        world.app(),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        EDITOR,
        None,
        &[],
        Some(r#"{"name":"renamed.xlsx"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:locked");
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_trash_of_file_locked_by_other_account_is_files_locked() {
    let world = World::new().await;
    let (_, file) = world.shared_file("budget.xlsx", SpaceRole::Editor).await;
    let (status, response) = world
        .lock(
            "/dav/files/spaces/Shared/budget.xlsx",
            LOCK_BODY,
            "Second-600",
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let (status, body) = common::call(
        world.app(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        EDITOR,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:locked");
}

#[tokio::test(flavor = "multi_thread")]
async fn lock_owner_rest_write_passes() {
    let world = World::new().await;
    let file = world.file("budget.xlsx").await;
    let (status, response) = world
        .lock("/dav/files/home/budget.xlsx", LOCK_BODY, "Second-600")
        .await;
    assert_eq!(status, StatusCode::OK, "{response}");

    let (status, body) = common::call(
        world.app(),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        OWNER,
        None,
        Some(r#"{"name":"renamed.xlsx"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["name"], "renamed.xlsx");
}

#[tokio::test(flavor = "multi_thread")]
async fn expired_lock_no_longer_blocks_writes() {
    let world = World::new().await;
    world.file("budget.xlsx").await;
    let path = "/dav/files/home/budget.xlsx";
    let (status, response) = world.lock(path, LOCK_BODY, "Second-1").await;
    assert_eq!(status, StatusCode::OK, "{response}");
    tokio::time::sleep(std::time::Duration::from_millis(1_100)).await;

    let (status, _, response) = send(
        world.app(),
        Method::PUT,
        path,
        OWNER,
        &[],
        Some(b"expired lock"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{response:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn finder_transcript_round_trip() {
    let world = World::new().await;
    world.file("finder.txt").await;
    replay_lock_write_unlock(
        &world,
        "/dav/files/home/finder.txt",
        "Finder/14.0",
        LOCK_BODY,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn windows_transcript_round_trip() {
    let world = World::new().await;
    world.file("windows.txt").await;
    let body = br#"<d:lockinfo xmlns:d="DAV:"><d:lockscope><d:exclusive/></d:lockscope>
        <d:locktype><d:write/></d:locktype><d:owner>Windows Mini-Redirector</d:owner></d:lockinfo>"#;
    replay_lock_write_unlock(
        &world,
        "/dav/files/home/windows.txt",
        "Microsoft-WebDAV-MiniRedir/10.0",
        body,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn gvfs_transcript_round_trip() {
    let world = World::new().await;
    world.file("gvfs.txt").await;
    let body = br#"<D:lockinfo xmlns:D="DAV:"><D:lockscope><D:exclusive/></D:lockscope>
        <D:locktype><D:write/></D:locktype><D:owner><D:href>gvfs</D:href></D:owner></D:lockinfo>"#;
    replay_lock_write_unlock(&world, "/dav/files/home/gvfs.txt", "gvfs/1.54", body).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rclone_transcript_round_trip() {
    let world = World::new().await;
    world.file("rclone.txt").await;
    let body = br#"<D:lockinfo xmlns:D="DAV:"><D:lockscope><D:exclusive/></D:lockscope>
        <D:locktype><D:write/></D:locktype></D:lockinfo>"#;
    replay_lock_write_unlock(&world, "/dav/files/home/rclone.txt", "rclone/v1", body).await;
}
