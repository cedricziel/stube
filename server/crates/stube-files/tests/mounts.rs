//! External mounts (files tasks 25.1 and 25.2, design D14): attaching a configured mount
//! as a folder, the household and role rules around it, and the read-only guard on
//! external entries.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{
    FakeBlobs, RecordedEvents, app, begin, call, call_with, context_with_recorders, household,
    member, migrated,
};
use http::{Method, StatusCode, header};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;
use uuid::Uuid;

/// The bearer token the harness accepts.
const TOKEN: &str = "test";

const MOUNT_UPDATED: &str = "dev.stube.files.mount.updated";
const NOTHING: [stube_sdk::NewEvent; 0] = [];

fn folder_gid(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    member: Principal,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    space: Uuid,
    root: Uuid,
    path: PathBuf,
    _dir: TempDir,
}

impl World {
    /// A world whose `media` mount lists `households` (UUIDs, or `"*"`).
    async fn new(households: &[&str]) -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let member = member(db.db(), household, "member").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let section = json!({
            "external_mounts": {
                "media": {
                    "path": path,
                    "read_only": true,
                    "households": households,
                }
            }
        });
        let (ctx, events, _) =
            context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
        let (space, root) = common::home(&ctx, &owner).await;
        Self {
            db,
            household,
            owner,
            member,
            ctx,
            events,
            space,
            root,
            path,
            _dir: dir,
        }
    }

    fn app(&self, principal: Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal, TOKEN)
    }

    /// `POST /mounts` for `media` below the home root.
    async fn attach_with(
        &self,
        name: &str,
        key: Option<&str>,
        app: axum::Router,
    ) -> (StatusCode, Value) {
        call(
            app,
            Method::POST,
            "/api/files/v1/mounts",
            TOKEN,
            key,
            Some(
                &json!({
                    "config_id": "media",
                    "parent": folder_gid(self.root),
                    "name": name,
                })
                .to_string(),
            ),
        )
        .await
    }

    /// Attaches `media` as `Media` and returns the body.
    async fn attach(&self) -> Value {
        let (status, body) = self
            .attach_with("Media", None, self.app(self.owner.clone()))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        body
    }

    /// An external file `name` below the mount folder `folder`.
    async fn external_file(&self, folder: Uuid, name: &str) -> Uuid {
        let mut tx = begin(self.db.db(), self.household).await;
        let mount: Uuid = sqlx::query_scalar(
            "SELECT mount_id FROM m_files.nodes \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(folder)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
               name_key, origin, mount_id, ext_path, size) \
             VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'external', $6, $4, 1)",
        )
        .bind(id)
        .bind(self.space)
        .bind(folder)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .bind(mount)
        .execute(tx.conn())
        .await
        .unwrap();
        self.ctx
            .authz()
            .unwrap()
            .write(
                &mut tx,
                &self.owner,
                &[stube_sdk::authz::TupleWrite::permanent(
                    stube_sdk::authz::TupleKey::new(
                        stube_sdk::authz::ObjectRef::new("files/file", id),
                        "parent",
                        stube_sdk::authz::SubjectRef::new("files/folder", folder),
                    ),
                )],
                &[],
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }
}

/// The mount folder's node id from an attach body.
fn folder_of(body: &Value) -> Uuid {
    body["folder"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

/// The current `ETag` of node `id`.
async fn etag(app: axum::Router, id: Uuid) -> String {
    let path = format!("/api/files/v1/nodes/{id}");
    let (status, headers, body) = call_with(app, Method::GET, &path, TOKEN, None, &[], None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    headers[header::ETAG].to_str().unwrap().to_owned()
}

fn problem_type(body: &Value) -> &str {
    body["type"].as_str().unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_creates_folder_and_mount() {
    let world = World::new(&["*"]).await;

    let body = world.attach().await;

    assert_eq!(body["state"], "scanning");
    assert_eq!(body["config_id"], "media");
    assert_eq!(body["root_changed"], false);
    let folder = folder_of(&body);
    let (status, _, node) = call_with(
        world.app(world.owner.clone()),
        Method::GET,
        &format!("/api/files/v1/nodes/{folder}"),
        TOKEN,
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{node}");
    assert_eq!(node["kind"], "folder");
    assert_eq!(node["origin"], "external");
    assert_eq!(node["name"], "Media");

    let (status, listed) = call(
        world.app(world.owner.clone()),
        Method::GET,
        "/api/files/v1/mounts",
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{listed}");
    assert_eq!(items[0]["folder"], body["folder"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_of_mount_not_allowed_for_household_is_not_found() {
    let other = Uuid::now_v7().to_string();
    let world = World::new(&[other.as_str()]).await;

    let (status, body) = world
        .attach_with("Media", None, world.app(world.owner.clone()))
        .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_attach() {
    let world = World::new(&["*"]).await;

    let (status, body) = world
        .attach_with("Media", None, world.app(world.member.clone()))
        .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:forbidden");
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_see_mounts() {
    let world = World::new(&["*"]).await;
    let id = world.attach().await["id"].as_str().unwrap().to_owned();

    for path in ["mounts", "mounts/available", &format!("mounts/{id}")] {
        let (status, body) = call(
            world.app(world.member.clone()),
            Method::GET,
            &format!("/api/files/v1/{path}"),
            TOKEN,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {body}");
        assert_eq!(problem_type(&body), "urn:stube:problem:forbidden");
    }
}

/// `PATCH /mounts/{id}` as `app` lets through.
async fn switch_off(app: axum::Router, id: &str) -> (StatusCode, Value) {
    let (path, off) = (
        format!("/api/files/v1/mounts/{id}"),
        r#"{"background_reading": false}"#,
    );
    call(app, Method::PATCH, &path, TOKEN, None, Some(off)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn only_who_manages_the_household_switches_reading_off() {
    let world = World::new(&["*"]).await;
    let attached = world.attach().await;
    assert_eq!(attached["background_reading"], true, "on from the start");
    let id = attached["id"].as_str().unwrap();

    let (status, body) = switch_off(world.app(world.member.clone()), id).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    let shown = stube_files::mounts::show(&world.ctx, &world.owner, id).await;
    assert!(shown.unwrap().background_reading);
    assert_eq!(world.events.of_type(MOUNT_UPDATED), NOTHING);

    let (status, body) = switch_off(world.app(world.owner.clone()), id).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["background_reading"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_that_changes_is_announced_once() {
    let world = World::new(&["*"]).await;
    let attached = world.attach().await;
    let id = attached["id"].as_str().unwrap();
    let switch = async |background_reading| {
        let change = stube_files::mounts::ChangeMount { background_reading };
        stube_files::mounts::change(&world.ctx, &world.owner, id, change)
            .await
            .unwrap();
    };

    switch(true).await;
    assert_eq!(world.events.of_type(MOUNT_UPDATED), NOTHING);
    switch(false).await;
    switch(false).await;
    switch(true).await;

    let told: Vec<Value> = world
        .events
        .of_type(MOUNT_UPDATED)
        .iter()
        .map(|event| serde_json::from_str(&event.data).unwrap())
        .collect();
    let said = |on: bool| {
        json!({
            "id": id,
            "folder": attached["folder"],
            "state": attached["state"],
            "background_reading": on,
        })
    };
    assert_eq!(told, [said(false), said(true)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_of_another_household_does_not_learn_that_a_mount_exists() {
    let db = migrated().await;
    let home = household(db.db(), "Home").await;
    let owner = member(db.db(), home, "owner").await;
    let next_door = household(db.db(), "Next door").await;
    let neighbour = member(db.db(), next_door, "owner").await;
    let dir = tempfile::tempdir().unwrap();
    let section = json!({"external_mounts": {"media": {
        "path": dir.path().canonicalize().unwrap(),
        "read_only": true,
        "households": [home.uuid()],
    }}});
    let (ctx, events, _) = context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
    let (_, root) = common::home(&ctx, &owner).await;
    let attached = stube_files::mounts::attach(
        &ctx,
        &owner,
        stube_files::mounts::AttachRequest {
            config_id: "media".to_owned(),
            parent: folder_gid(root),
            name: "Media".to_owned(),
        },
    )
    .await
    .unwrap();

    for path in ["mounts", "mounts/available"] {
        let (status, body) = call(
            app(&db, ctx.clone(), neighbour.clone(), TOKEN),
            Method::GET,
            &format!("/api/files/v1/{path}"),
            TOKEN,
            None,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["items"], json!([]), "{path}");
    }
    let (status, body) = call(
        app(&db, ctx.clone(), neighbour.clone(), TOKEN),
        Method::GET,
        &format!("/api/files/v1/mounts/{}", attached.id),
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let switched = switch_off(app(&db, ctx.clone(), neighbour, TOKEN), &attached.id).await;
    assert_eq!(switched, (StatusCode::NOT_FOUND, body));
    let shown = stube_files::mounts::show(&ctx, &owner, &attached.id).await;
    assert!(shown.unwrap().background_reading);
    assert_eq!(events.of_type(MOUNT_UPDATED), NOTHING);
    stube_files::watch::disarm(home);
}

#[tokio::test(flavor = "multi_thread")]
async fn second_attach_is_already_attached() {
    let world = World::new(&["*"]).await;
    world.attach().await;

    let (status, body) = world
        .attach_with("Again", Some("\"second\""), world.app(world.owner.clone()))
        .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        problem_type(&body),
        "urn:stube:problem:files:already-attached"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn responses_never_contain_host_path() {
    let world = World::new(&["*"]).await;
    let path = world.path.to_string_lossy().into_owned();

    let attached = world.attach().await.to_string();
    assert!(!attached.contains(&path), "{attached}");

    let (status, available) = call(
        world.app(world.owner.clone()),
        Method::GET,
        "/api/files/v1/mounts/available",
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{available}");
    assert!(!available.to_string().contains(&path), "{available}");
    assert_eq!(available["items"][0]["config_id"], "media");
    assert_eq!(available["items"][0]["attached"], true);

    let mount = serde_json::from_str::<Value>(&attached).unwrap();
    let id = mount["id"].as_str().unwrap();
    let (status, _, shown) = call_with(
        world.app(world.owner.clone()),
        Method::GET,
        &format!("/api/files/v1/mounts/{id}"),
        TOKEN,
        None,
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{shown}");
    assert!(!shown.to_string().contains(&path), "{shown}");
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_retry_with_same_key_creates_one_attachment() {
    let world = World::new(&["*"]).await;

    world
        .attach_with(
            "Media",
            Some("\"attach-once\""),
            world.app(world.owner.clone()),
        )
        .await;
    let (status, body) = world
        .attach_with(
            "Media",
            Some("\"attach-once\""),
            world.app(world.owner.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let (status, listed) = call(
        world.app(world.owner.clone()),
        Method::GET,
        "/api/files/v1/mounts",
        TOKEN,
        None,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{listed}");
    assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
}

#[tokio::test(flavor = "multi_thread")]
async fn rename_external_file_is_read_only() {
    let world = World::new(&["*"]).await;
    let folder = folder_of(&world.attach().await);
    let file = world.external_file(folder, "notes.txt").await;
    let app = world.app(world.owner.clone());
    let before = etag(app.clone(), file).await;

    let (status, _, body) = call_with(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        TOKEN,
        None,
        &[("if-match", &before)],
        Some(r#"{"name":"renamed.txt"}"#),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:files:read-only");
}

#[tokio::test(flavor = "multi_thread")]
async fn trash_external_file_is_read_only() {
    let world = World::new(&["*"]).await;
    let folder = folder_of(&world.attach().await);
    let file = world.external_file(folder, "notes.txt").await;
    let app = world.app(world.owner.clone());
    let before = etag(app.clone(), file).await;

    let (status, _, body) = call_with(
        app,
        Method::DELETE,
        &format!("/api/files/v1/nodes/{file}"),
        TOKEN,
        None,
        &[("if-match", &before)],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:files:read-only");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_into_mount_is_read_only() {
    let world = World::new(&["*"]).await;
    let folder = folder_of(&world.attach().await);
    // An external entry with the restored name already shows beside the mount, which must
    // not change the answer: the guard runs before name resolution.
    world.external_file(folder, "Restored").await;
    let trashed = {
        let mut tx = begin(world.db.db(), world.household).await;
        let id =
            common::linked_folder(&mut tx, &world.owner, world.space, world.root, "Restored").await;
        sqlx::query(
            "UPDATE m_files.nodes SET trashed_at = now(), trashed_by = $2, \
               trash_parent_id = $3, trash_name = 'Restored' \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(id)
        .bind(world.owner.account_id().unwrap().uuid())
        .bind(world.root)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    };
    let app = world.app(world.owner.clone());

    let (status, body) = call(
        app,
        Method::POST,
        &format!("/api/files/v1/trash/{trashed}/restore"),
        TOKEN,
        None,
        Some(&json!({ "parent": folder_gid(folder) }).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:files:read-only");
}

#[tokio::test(flavor = "multi_thread")]
async fn move_out_of_mount_is_read_only() {
    let world = World::new(&["*"]).await;
    let folder = folder_of(&world.attach().await);
    let file = world.external_file(folder, "notes.txt").await;
    let destination = {
        let mut tx = begin(world.db.db(), world.household).await;
        let id = common::linked_folder(&mut tx, &world.owner, world.space, world.root, "Elsewhere")
            .await;
        tx.commit().await.unwrap();
        id
    };
    let app = world.app(world.owner.clone());
    let before = etag(app.clone(), file).await;

    let (status, _, body) = call_with(
        app,
        Method::PATCH,
        &format!("/api/files/v1/nodes/{file}"),
        TOKEN,
        None,
        &[("if-match", &before)],
        Some(&json!({ "parent": folder_gid(destination) }).to_string()),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(problem_type(&body), "urn:stube:problem:files:read-only");
}
