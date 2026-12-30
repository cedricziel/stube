//! A file that is gone from the disk waits for thirty days (files task 46.6, design D14):
//! nobody sees it, and at the same path it comes back with its id.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{
    FakeBlobs, RecordedEvents, account_of, app, call, context_with_recorders, grant, home,
    household, member, migrated,
};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_files::mounts::{AttachRequest, attach, detach, detach_step};
use stube_files::purge;
use stube_files::scan::{Report, scan_attachment};
use stube_sdk::authz::ObjectRef;
use stube_sdk::content::{ContentSource, Presence};
use stube_sdk::db::sqlx;
use stube_sdk::scope::TxScope;
use stube_sdk::{GlobalId, HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;
use uuid::Uuid;

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    member: Principal,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    space: Uuid,
    mount: Uuid,
    disk: PathBuf,
    _dir: TempDir,
}

impl World {
    /// `Media` in the owner's home, over a folder with one file that stays: an empty folder
    /// that had files counts as a disk that is away.
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let other = member(db.db(), household, "member").await;
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().canonicalize().unwrap();
        std::fs::write(disk.join("stays.txt"), b"stays").unwrap();
        let section = serde_json::json!({"external_mounts": {"media": {
            "path": disk, "read_only": true, "households": ["*"], "watch": false,
        }}});
        let (ctx, events, _) =
            context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
        let (space, root) = home(&ctx, &owner).await;
        let request = AttachRequest {
            config_id: "media".to_owned(),
            parent: format!("stube:files:folder:{root}"),
            name: "Media".to_owned(),
        };
        let mount = attach(&ctx, &owner, request).await.unwrap().id;
        let mount = mount.rsplit(':').next().unwrap().parse().unwrap();
        Self {
            db,
            household,
            owner,
            member: other,
            ctx,
            events,
            space,
            mount,
            disk,
            _dir: dir,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, "files.mount-scan")
    }

    fn write(&self, path: &str, bytes: &[u8]) {
        let path = self.disk.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    async fn scan(&self) -> Report {
        scan_attachment(&self.ctx, &self.scope(), self.mount, None)
            .await
            .unwrap()
    }

    async fn id(&self, path: &str) -> Option<Uuid> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query_scalar("SELECT id FROM m_files.nodes WHERE ext_path = $1")
            .bind(path)
            .fetch_optional(tx.conn())
            .await
            .unwrap()
    }

    /// What was said about `id`, in order, without the source.
    fn said(&self, id: Uuid) -> Vec<String> {
        let events = self.events.published();
        let about = events.iter().filter(|event| event.subject.uuid() == id);
        about
            .map(|event| event.type_.rsplit('.').next().unwrap().to_owned())
            .collect()
    }

    /// Whether the versions that `id`'s events name only rise.
    fn versions_rise(&self, id: Uuid) -> bool {
        let events = self.events.published();
        let about = events.iter().filter(|event| event.subject.uuid() == id);
        about
            .map(|event| event.subject_version.unwrap())
            .collect::<Vec<_>>()
            .is_sorted_by(|a, b| a < b)
    }

    async fn presence(&self, id: Uuid) -> Presence {
        let all = common::contributions();
        let source = all
            .get::<Box<dyn ContentSource>>()
            .map(|(_, source)| source)
            .find(|source| source.object_type() == "files/file")
            .unwrap();
        let file = GlobalId::from_parts("files", "file", id).unwrap();
        source
            .presence(&self.ctx, &self.scope(), &[file])
            .await
            .unwrap()[0]
    }

    async fn asks(&self, who: &Principal, method: Method, path: &str) -> (StatusCode, Value) {
        let app = app(&self.db, self.ctx.clone(), who.clone(), "test");
        let key = format!("\"{}\"", Uuid::now_v7());
        let body = (method == Method::POST).then_some("{}");
        call(app, method, path, "test", Some(&key), body).await
    }

    /// Lets everything that is missing be missing for `days` already.
    async fn wait(&self, days: i32) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.missing_nodes SET missing_since = now() - make_interval(days => $1)",
        )
        .bind(days)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn clean_up(&self) {
        let scope = TxScope::for_job(self.household, purge::RETENTION_KIND);
        purge::expire(&self.ctx, &scope).await.unwrap();
    }

    async fn set_state(&self, state: &str) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query("UPDATE m_files.mounts SET state = $1")
            .bind(state)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_was_away_for_one_scan_keeps_its_ids_and_shares() {
    let w = World::new().await;
    w.write("trip/a.jpg", b"a");
    w.scan().await;
    let (folder, file) = (
        w.id("trip").await.unwrap(),
        w.id("trip/a.jpg").await.unwrap(),
    );
    let object = ObjectRef::new("files/folder", folder);
    let mut tx = common::begin(w.db.db(), w.household).await;
    grant(
        &mut tx,
        &w.owner,
        vec![(object, "viewer", account_of(&w.member))],
    )
    .await;
    tx.commit().await.unwrap();
    std::fs::rename(w.disk.join("trip"), w.disk.with_extension("trip")).unwrap();
    assert_eq!(w.scan().await.deleted, 2);
    assert_eq!(w.id("trip/a.jpg").await, None);

    std::fs::rename(w.disk.with_extension("trip"), w.disk.join("trip")).unwrap();
    let report = w.scan().await;

    assert_eq!((report.created, report.updated), (2, 0), "{report:?}");
    assert_eq!(w.id("trip").await, Some(folder));
    assert_eq!(w.id("trip/a.jpg").await, Some(file));
    for id in [folder, file] {
        assert_eq!(w.said(id), ["created", "trashed", "restored"]);
        assert!(w.versions_rise(id));
    }
    for who in [&w.owner, &w.member] {
        let path = format!("/api/files/v1/nodes/{file}");
        let (status, body) = w.asks(who, Method::GET, &path).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn other_content_at_the_same_path_is_the_same_file_changed() {
    let w = World::new().await;
    w.write("a.jpg", b"before");
    w.scan().await;
    let file = w.id("a.jpg").await.unwrap();
    std::fs::remove_file(w.disk.join("a.jpg")).unwrap();
    w.scan().await;

    w.write("a.jpg", b"after, and longer");
    w.scan().await;

    assert_eq!(w.id("a.jpg").await, Some(file));
    assert_eq!(w.said(file), ["created", "trashed", "restored", "updated"]);
    assert!(w.versions_rise(file));
    let path = format!("/api/files/v1/nodes/{file}");
    let (_, body) = w.asks(&w.owner, Method::GET, &path).await;
    assert_eq!(body["size"], 17, "{body}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_path_or_another_kind_is_another_item() {
    let w = World::new().await;
    w.write("a.jpg", b"a");
    w.scan().await;
    let file = w.id("a.jpg").await.unwrap();
    std::fs::rename(w.disk.join("a.jpg"), w.disk.with_extension("a")).unwrap();
    w.scan().await;

    std::fs::rename(w.disk.with_extension("a"), w.disk.join("b.jpg")).unwrap();
    w.write("a.jpg/inside.jpg", b"b");
    w.scan().await;

    assert_ne!(w.id("b.jpg").await.unwrap(), file);
    assert_ne!(w.id("a.jpg").await.unwrap(), file, "a folder now");
    assert_eq!(w.said(file), ["created", "trashed"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_back_in_a_folder_renamed_to_its_old_place_belongs_to_that_folder() {
    let w = World::new().await;
    w.write("trip/a.jpg", b"a");
    w.scan().await;
    let file = w.id("trip/a.jpg").await.unwrap();
    std::fs::remove_dir_all(w.disk.join("trip")).unwrap();
    std::fs::create_dir(w.disk.join("new")).unwrap();
    w.scan().await;
    let folder = w.id("new").await.unwrap();

    std::fs::rename(w.disk.join("new"), w.disk.join("trip")).unwrap();
    w.write("trip/a.jpg", b"a");
    w.scan().await;

    assert_eq!(w.id("trip").await, Some(folder));
    assert_eq!(w.id("trip/a.jpg").await, Some(file));
    let mut tx = common::begin(w.db.db(), w.household).await;
    let parents: Vec<Uuid> = sqlx::query_scalar(
        "SELECT subject_id FROM core.authz_tuples WHERE object_id = $1 AND relation = 'parent'",
    )
    .bind(file)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    assert_eq!(parents, [folder]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_file_is_in_no_trash_and_answers_nobody() {
    let w = World::new().await;
    w.write("a.jpg", b"a");
    w.scan().await;
    let file = w.id("a.jpg").await.unwrap();
    std::fs::remove_file(w.disk.join("a.jpg")).unwrap();
    w.scan().await;

    let trash = format!("/api/files/v1/spaces/{}/trash", w.space);
    let (status, body) = w.asks(&w.owner, Method::GET, &trash).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"], serde_json::json!([]), "{body}");
    for (method, path) in [
        (Method::GET, format!("/api/files/v1/nodes/{file}")),
        (Method::GET, format!("/api/files/v1/files/{file}/content")),
        (Method::POST, format!("/api/files/v1/trash/{file}/restore")),
        (Method::DELETE, format!("/api/files/v1/trash/{file}")),
    ] {
        for who in [&w.owner, &w.member] {
            let (status, body) = w.asks(who, method.clone(), &path).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}: {body}");
        }
    }
    let (status, _) = w.asks(&w.owner, Method::DELETE, &trash).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let scope = TxScope::for_job(w.household, purge::PURGE_KIND);
    let all = purge::PurgeRequest::default();
    assert!(purge::purge_step(&w.ctx, &scope, &all).await.unwrap());
    assert_eq!(w.presence(file).await, Presence::Trashed, "still waits");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_thirty_days_it_is_deleted_and_comes_back_as_a_new_file() {
    let w = World::new().await;
    w.write("trip/a.jpg", b"a");
    w.scan().await;
    let (folder, file) = (
        w.id("trip").await.unwrap(),
        w.id("trip/a.jpg").await.unwrap(),
    );
    std::fs::remove_dir_all(w.disk.join("trip")).unwrap();
    w.scan().await;

    w.wait(29).await;
    w.clean_up().await;
    assert_eq!(w.presence(file).await, Presence::Trashed);
    w.wait(31).await;
    w.set_state("scanning").await;
    w.clean_up().await;
    assert_eq!(
        w.presence(file).await,
        Presence::Trashed,
        "a scan may find it"
    );
    w.set_state("ready").await;
    w.clean_up().await;

    assert_eq!(w.presence(file).await, Presence::Gone);
    for id in [folder, file] {
        assert_eq!(w.said(id), ["created", "trashed", "deleted"]);
    }
    let deleted = w.events.of_type("dev.stube.files.file.deleted");
    let data: Value = serde_json::from_str(&deleted[0].data).unwrap();
    assert_eq!(data["path"], "Media/trip/a.jpg");
    assert_eq!(data["live"], false);
    let mut tx = common::begin(w.db.db(), w.household).await;
    let tuples: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.authz_tuples WHERE object_id = ANY($1)")
            .bind([folder, file])
            .fetch_one(tx.conn())
            .await
            .unwrap();
    assert_eq!(tuples, 0);
    drop(tx);
    w.write("trip/a.jpg", b"a");
    w.scan().await;
    assert_ne!(w.id("trip/a.jpg").await.unwrap(), file);
}

#[tokio::test(flavor = "multi_thread")]
async fn detaching_deletes_what_is_missing_at_once() {
    let w = World::new().await;
    w.write("a.jpg", b"a");
    w.scan().await;
    let file = w.id("a.jpg").await.unwrap();
    std::fs::remove_file(w.disk.join("a.jpg")).unwrap();
    w.scan().await;

    let mount = format!("stube:files:mount:{}", w.mount);
    detach(&w.ctx, &w.owner, &mount).await.unwrap();
    while !detach_step(&w.ctx, &w.scope(), w.mount).await.unwrap() {}

    assert_eq!(w.presence(file).await, Presence::Gone);
    assert_eq!(w.said(file), ["created", "trashed", "deleted"]);
}
