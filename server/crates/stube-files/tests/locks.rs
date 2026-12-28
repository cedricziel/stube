//! `WebDAV` locks (Files task 23, design D13).

#![expect(clippy::unwrap_used, reason = "test fixtures fail by panicking")]

pub mod common;

use common::{
    Storage, app_with_tokens, begin, context_with, household, linked_file, member, migrated, send,
};
use http::{Method, StatusCode};
use stube_db::testing::TestDb;
use stube_files::spaces::{Audience, NewSpace, SpaceRole};
use stube_sdk::jobs::{JobControl, JobError};
use stube_sdk::{BoxFuture, HouseholdTx};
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
    storage: Storage,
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
            storage,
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
        let body = Box::pin(futures_util::stream::iter([Ok(bytes::Bytes::from_static(
            b"original",
        ))]));
        let (status, item) = stube_files::uploads::write(
            &self.ctx,
            &self.owner,
            self.root,
            name,
            None,
            stube_files::tree::OnConflict::Fail,
            body,
        )
        .await
        .unwrap();
        assert_eq!(status, StatusCode::CREATED);
        item.id.parse::<stube_sdk::GlobalId>().unwrap().uuid()
    }

    async fn shared_space(&self, role: SpaceRole) -> stube_files::spaces::Space {
        stube_files::spaces::create(
            &self.ctx,
            &self.owner,
            NewSpace {
                name: "Shared".to_owned(),
                audience: Audience::Members,
                role,
            },
        )
        .await
        .unwrap()
    }

    async fn shared_file(&self, name: &str, role: SpaceRole) -> (String, Uuid) {
        let space = self.shared_space(role).await;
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
    assert!(String::from_utf8_lossy(&response).contains("<D:lockroot>"));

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
async fn only_the_lock_creator_can_release_a_shared_file() {
    let world = World::new().await;
    let (path, _) = world.shared_file("draft.txt", SpaceRole::Editor).await;
    let (status, body) = world.lock(&path, LOCK_BODY, "Second-600").await;
    assert_eq!(status, StatusCode::OK);
    let token = format!("<urn:uuid:{}>", lock_token(&body));
    for (actor, expected) in [
        (EDITOR, StatusCode::CONFLICT),
        (OWNER, StatusCode::NO_CONTENT),
    ] {
        let (status, _, _) = send(
            world.app(),
            Method::from_bytes(b"UNLOCK").unwrap(),
            &path,
            actor,
            &[("lock-token", &token)],
            None,
        )
        .await;
        assert_eq!(status, expected);
    }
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
async fn rest_creation_in_a_locked_collection_requires_its_owner() {
    let world = World::new().await;
    let space = world.shared_space(SpaceRole::Editor).await;
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        "/dav/files/spaces/Shared/",
        OWNER,
        &[("depth", "0")],
        Some(LOCK_BODY),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for (actor, principal, expected) in [
        (EDITOR, &world.editor, StatusCode::CONFLICT),
        (OWNER, &world.owner, StatusCode::CREATED),
    ] {
        let hash = world.storage.upload(principal, b"draft", None).await;
        let body = serde_json::json!({"parent": space.root, "name": "draft.txt", "blob": hash.to_string()});
        let (status, response) = common::call(
            world.app(),
            Method::POST,
            "/api/files/v1/files",
            actor,
            None,
            Some(&body.to_string()),
        )
        .await;
        assert_eq!(status, expected, "{response}");
        if status == StatusCode::CONFLICT {
            assert_eq!(response["type"], "urn:stube:problem:files:locked");
        }
    }
}

#[tokio::test]
async fn rest_move_checks_both_parent_collection_locks() {
    let world = World::new().await;
    let space = world.shared_space(SpaceRole::Editor).await;
    let root = Uuid::parse_str(space.root.rsplit(':').next().unwrap()).unwrap();
    let mut tx = begin(world.db.db(), world.household).await;
    let folder = common::linked_folder(&mut tx, &world.owner, space.id, root, "Drafts").await;
    let inside = linked_file(&mut tx, &world.owner, space.id, folder, "inside.txt").await;
    let outside = linked_file(&mut tx, &world.owner, space.id, root, "outside.txt").await;
    tx.commit().await.unwrap();
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        "/dav/files/spaces/Shared/Drafts/",
        OWNER,
        &[("depth", "0")],
        Some(LOCK_BODY),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let to_root = serde_json::json!({"parent": space.root}).to_string();
    let folder_id = format!("stube:files:folder:{folder}");
    let to_folder = serde_json::json!({"parent": folder_id}).to_string();
    for (file, change) in [
        (inside, to_root.as_str()),
        (outside, to_folder.as_str()),
        (inside, r#"{"name":"new.txt"}"#),
    ] {
        let (status, problem) = common::call(
            world.app(),
            Method::PATCH,
            &format!("/api/files/v1/nodes/{file}"),
            EDITOR,
            None,
            Some(change),
        )
        .await;
        assert_eq!(status, StatusCode::CONFLICT, "{problem}");
        assert_eq!(problem["type"], "urn:stube:problem:files:locked");
    }

    let path = format!("/api/files/v1/nodes/{outside}");
    let (status, item) = common::call(
        world.app(),
        Method::PATCH,
        &path,
        OWNER,
        None,
        Some(&to_folder),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["parent"], folder_id);
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.dav_locks SET expires_at = clock_timestamp() WHERE node_id = $1")
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (status, item) = common::call(
        world.app(),
        Method::PATCH,
        &path,
        EDITOR,
        None,
        Some(&to_root),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{item}");
    assert_eq!(item["parent"], space.root);
}

#[tokio::test]
async fn pending_settlement_waits_for_the_file_lock_owner() {
    let world = World::new().await;
    let space = world.shared_space(SpaceRole::Editor).await;
    let hash = world
        .storage
        .upload(&world.editor, b"draft", Some("text/plain"))
        .await;
    let body =
        serde_json::json!({"parent": space.root, "name": "draft.txt", "blob": hash.to_string()})
            .to_string();
    let create = |actor| {
        common::call(
            world.app(),
            Method::POST,
            "/api/files/v1/files",
            actor,
            None,
            Some(body.as_str()),
        )
    };
    let (status, item) = create(EDITOR).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = Uuid::parse_str(item["id"].as_str().unwrap().rsplit(':').next().unwrap()).unwrap();
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.nodes SET size = 0, media_type = NULL WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (status, _) = world
        .lock("/dav/files/spaces/Shared/draft.txt", LOCK_BODY, "Second-60")
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, problem) = create(EDITOR).await;
    assert_eq!(status, StatusCode::CONFLICT, "{problem}");
    assert_eq!(problem["type"], "urn:stube:problem:files:locked");
    let (status, settled) = create(OWNER).await;
    assert_eq!(status, StatusCode::OK, "{settled}");
    assert_eq!(settled["id"], item["id"]);
    assert_eq!(settled["size"], 5);
}

#[tokio::test]
async fn restored_collection_and_children_can_take_fresh_locks() {
    let world = World::new().await;
    let (space, _) = common::home(&world.ctx, &world.owner).await;
    let mut tx = begin(world.db.db(), world.household).await;
    let folder = common::linked_folder(&mut tx, &world.owner, space, world.root, "Docs").await;
    linked_file(&mut tx, &world.owner, space, folder, "draft").await;
    tx.commit().await.unwrap();
    let paths = ["/dav/files/home/Docs/", "/dav/files/home/Docs/draft"];
    for path in paths {
        let (status, _, _) = send(
            world.app(),
            Method::from_bytes(b"LOCK").unwrap(),
            path,
            OWNER,
            &[("depth", "0")],
            Some(LOCK_BODY),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, _) = common::call(
        world.app(),
        Method::DELETE,
        &format!("/api/files/v1/nodes/{folder}"),
        OWNER,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = common::call(
        world.app(),
        Method::POST,
        &format!("/api/files/v1/trash/{folder}/restore"),
        OWNER,
        None,
        Some("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    for path in paths {
        let (status, _, _) = send(
            world.app(),
            Method::from_bytes(b"LOCK").unwrap(),
            path,
            OWNER,
            &[("depth", "0")],
            Some(LOCK_BODY),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
}

#[tokio::test]
async fn sweep_removes_expired_locks_and_keeps_active_locks() {
    use stube_sdk::Module;
    use stube_sdk::jobs::{JobCtx, JobId, JobKind, JobOutcome};
    let world = World::new().await;
    let expired = world.file("expired.txt").await;
    let active = world.file("active.txt").await;
    for name in ["expired.txt", "active.txt"] {
        assert_eq!(
            world
                .lock(&format!("/dav/files/home/{name}"), LOCK_BODY, "Second-600")
                .await
                .0,
            StatusCode::OK
        );
    }
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.dav_locks SET expires_at=clock_timestamp() WHERE node_id=$1")
        .bind(expired)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    stube_files::Files::default()
        .worker_context_ready(world.ctx.clone())
        .unwrap();
    let all = common::contributions();
    let (_, kind) = all
        .get::<JobKind>()
        .find(|(_, k)| k.kind == "files.dav-lock-sweep")
        .unwrap();
    let job = JobCtx::new(
        JobId::new(),
        "files.dav-lock-sweep",
        Some(world.household),
        1,
        std::sync::Arc::new(NeverCancelled),
    );
    assert_eq!(kind.handler.run(job, "{}".into()).await, JobOutcome::Done);
    let mut tx = begin(world.db.db(), world.household).await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT node_id FROM m_files.dav_locks")
        .fetch_all(tx.conn())
        .await
        .unwrap();
    assert_eq!(ids, vec![active]);
}

#[tokio::test]
async fn tagged_refresh_matches_decoded_path_and_all_list_conditions() {
    let world = World::new().await;
    world.file("plan.txt").await;
    let path = "/dav/files/home/plan.txt";
    let (status, body) = world.lock(path, LOCK_BODY, "Second-60").await;
    assert_eq!(status, StatusCode::OK);
    let token = lock_token(&body);
    for (conditions, expected) in [
        (
            format!(
                r#"<http://stube.test/dav/files/home/%70lan.txt> (<urn:uuid:{token}> ["stale"])"#
            ),
            StatusCode::PRECONDITION_FAILED,
        ),
        (
            format!(
                r#"</dav/files/home/%70lan.txt> (["stale"]) (<urn:uuid:{token}> Not ["stale"])"#
            ),
            StatusCode::OK,
        ),
    ] {
        let (status, _, _) = send(
            world.app(),
            Method::from_bytes(b"LOCK").unwrap(),
            path,
            OWNER,
            &[("host", "stube.test"), ("if", &conditions)],
            None,
        )
        .await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
async fn refresh_accepts_alternative_tags_and_independent_token_submission() {
    let world = World::new().await;
    world.file("plan.txt").await;
    let path = "/dav/files/home/plan.txt";
    let (status, body) = world.lock(path, LOCK_BODY, "Second-60").await;
    assert_eq!(status, StatusCode::OK);
    let token = lock_token(&body);
    let condition = format!(
        r#"<{path}> (<urn:uuid:{token}> ["stale"]) </dav/files/home/absent> (Not ["stale"])"#
    );
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        path,
        OWNER,
        &[("if", &condition)],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn lock_creation_and_release_respect_preconditions() {
    let world = World::new().await;
    let path = "/dav/files/home/new.txt";
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        path,
        OWNER,
        &[("if-match", "*")],
        Some(LOCK_BODY),
    )
    .await;
    assert_eq!(status, StatusCode::PRECONDITION_FAILED);
    let (status, body) = world.lock(path, LOCK_BODY, "Second-60").await;
    assert_eq!(status, StatusCode::CREATED);
    let token = format!("<urn:uuid:{}>", lock_token(&body));
    for (condition, expected) in [
        (r#"(["stale"])"#, StatusCode::PRECONDITION_FAILED),
        (
            r#"</dav/files/home/> (Not ["stale"])"#,
            StatusCode::NO_CONTENT,
        ),
    ] {
        let (status, _, _) = send(
            world.app(),
            Method::from_bytes(b"UNLOCK").unwrap(),
            path,
            OWNER,
            &[("if", condition), ("lock-token", &token)],
            None,
        )
        .await;
        assert_eq!(status, expected);
    }
}

#[tokio::test]
async fn origin_form_refresh_accepts_the_configured_https_scheme() {
    let world = World::new().await;
    world.file("plan.txt").await;
    let path = "/dav/files/home/plan.txt";
    let (status, body) = world.lock(path, LOCK_BODY, "Second-60").await;
    assert_eq!(status, StatusCode::OK);
    let token = lock_token(&body);
    for (scheme, expected) in [("https", StatusCode::OK), ("http", StatusCode::BAD_REQUEST)] {
        let condition = format!("<{scheme}://stube.test{path}> (<urn:uuid:{token}>)");
        let (status, _, _) = send(
            world.app().layer(axum::Extension(http::uri::Scheme::HTTPS)),
            Method::from_bytes(b"LOCK").unwrap(),
            path,
            OWNER,
            &[("host", "stube.test"), ("if", &condition)],
            None,
        )
        .await;
        assert_eq!(status, expected, "{scheme}");
    }
}

#[tokio::test]
async fn collection_depth_zero_lock_controls_new_members() {
    let world = World::new().await;
    let root = "/dav/files/home/";
    let (default_status, _) = world.lock(root, LOCK_BODY, "Second-60").await;
    assert_eq!(default_status, StatusCode::BAD_REQUEST);
    let (status, headers, _) = send(
        world.app(),
        Method::from_bytes(b"LOCK").unwrap(),
        root,
        OWNER,
        &[("depth", "0")],
        Some(LOCK_BODY),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let token = headers["lock-token"].to_str().unwrap();
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"MKCOL").unwrap(),
        "/dav/files/home/drafts",
        OWNER,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::LOCKED);
    let (status, _, _) = send(
        world.app(),
        Method::from_bytes(b"MKCOL").unwrap(),
        "/dav/files/home/drafts",
        OWNER,
        &[("if", &format!("<{root}> ({token})"))],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
}
