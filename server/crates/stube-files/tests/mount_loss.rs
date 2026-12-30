//! Mount loss, removal holds and detach (files tasks 27.2 to 27.4, design D14): a full
//! scan refuses a missing, empty or replaced root without deleting rows, a recovery check
//! brings the same root back, a large removal waits for an admin, and detaching deletes
//! the rows but never the host directory.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{
    FakeBlobs, RecordedEvents, RecordedJobs, app, call_with, context_with_instance_settings,
    context_with_recorders, context_with_section, home, household, member, migrated,
};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, HouseholdId, ModuleCtx, Principal, Problem};
use tempfile::TempDir;
use uuid::Uuid;

const SCAN_JOB: &str = "files.mount-scan";
const TOKEN: &str = "test";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    member: Principal,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    jobs: Arc<RecordedJobs>,
    mount: Uuid,
    path: PathBuf,
    _dir: TempDir,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let member_ = member(db.db(), household, "member").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let section = serde_json::json!({
            "external_mounts": {
                "media": {
                    "path": path,
                    "read_only": true,
                    "households": ["*"],
                    "scan_interval": "15m",
                }
            }
        });
        let (ctx, events, jobs) =
            context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
        let (_space, root) = home(&ctx, &owner).await;
        let mount = stube_files::mounts::attach(
            &ctx,
            &owner,
            stube_files::mounts::AttachRequest {
                config_id: "media".to_owned(),
                parent: format!("stube:files:folder:{root}"),
                name: "Media".to_owned(),
            },
        )
        .await
        .unwrap()
        .id
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();
        Self {
            db,
            household,
            owner,
            member: member_,
            ctx,
            events,
            jobs,
            mount,
            path,
            _dir: dir,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, SCAN_JOB)
    }

    fn app(&self, principal: &Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal.clone(), TOKEN)
    }

    fn host(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.host(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    async fn scan(&self) -> stube_files::scan::Report {
        stube_files::scan::scan_attachment(&self.ctx, &self.scope(), self.mount, None)
            .await
            .unwrap()
    }

    async fn state(&self) -> String {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let state: String = sqlx::query_scalar(
            "SELECT state FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        state
    }

    async fn held(&self) -> Option<i64> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let held: Option<i64> = sqlx::query_scalar(
            "SELECT held_removals FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        held
    }

    async fn row(&self, ext_path: &str) -> Option<Uuid> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let row: Option<(Uuid,)> = sqlx::query_as(
            "SELECT id FROM m_files.nodes WHERE household_id = core.current_household() \
               AND mount_id = $1 AND ext_path = $2",
        )
        .bind(self.mount)
        .bind(ext_path)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row.map(|(id,)| id)
    }

    async fn rows(&self) -> i64 {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let count = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes WHERE household_id = core.current_household() \
               AND mount_id = $1",
        )
        .bind(self.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        count
    }

    /// Makes the attachment old enough for the recovery pass, which skips new ones.
    async fn age(&self) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET created_at = now() - interval '10 seconds' \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    fn mount_gid(&self) -> String {
        format!("stube:files:mount:{}", self.mount)
    }

    async fn rescan(&self, body: &str) -> (StatusCode, Value) {
        static KEY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let key = format!(
            "\"loss-{}\"",
            KEY.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let (status, _, body) = call_with(
            self.app(&self.owner),
            Method::POST,
            &format!("/api/files/v1/mounts/{}/scan", self.mount_gid()),
            TOKEN,
            Some(&key),
            &[],
            Some(body),
        )
        .await;
        (status, body)
    }

    /// The attachment as a household admin sees it.
    async fn shown(&self) -> Value {
        let item = stube_files::mounts::show(&self.ctx, &self.owner, &self.mount_gid())
            .await
            .unwrap();
        serde_json::to_value(item).unwrap()
    }

    async fn detach(&self) -> (StatusCode, Value) {
        let (status, _, body) = call_with(
            self.app(&self.owner),
            Method::DELETE,
            &format!("/api/files/v1/mounts/{}", self.mount_gid()),
            TOKEN,
            Some("\"detach-once\""),
            &[],
            None,
        )
        .await;
        (status, body)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        stube_files::watch::disarm(self.household);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unmounted_dataset_marks_unavailable_without_deletes() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.write("dir/b.txt", b"b");
    world.scan().await;
    let rows = world.rows().await;

    // The dataset goes away: an empty directory remains where the root was.
    std::fs::rename(&world.path, world.path.with_extension("gone")).unwrap();
    std::fs::create_dir(&world.path).unwrap();
    world.scan().await;

    assert_eq!(world.state().await, "unavailable");
    assert_eq!(world.rows().await, rows, "no row is deleted");
    let deleted = world.events.of_type("dev.stube.files.file.trashed");
    assert_eq!(deleted.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn empty_root_marks_unavailable_without_deletes() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.write("dir/b.txt", b"b");
    world.scan().await;
    let rows = world.rows().await;

    // The dataset is unmounted but its mount point remains: an ordinary empty directory
    // with the same identity must not be taken as "everything was deleted".
    for entry in std::fs::read_dir(&world.path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path).unwrap();
        } else {
            std::fs::remove_file(&path).unwrap();
        }
    }
    world.scan().await;

    assert_eq!(world.state().await, "unavailable");
    assert_eq!(world.rows().await, rows, "no row is deleted");
    assert_eq!(
        world.events.of_type("dev.stube.files.file.trashed").len(),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmed_run_reholds_when_the_count_changed() {
    let world = held_world(200, 130).await;
    let (status, body) = world.rescan(r#"{"confirm_removals": 130}"#).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");

    // Ten more files disappear between the confirmation and the run.
    for index in 130..140 {
        std::fs::remove_file(world.host(&format!("data/{index:04}.txt"))).unwrap();
    }
    let report = stube_files::scan::scan_confirmed(&world.ctx, &world.scope(), world.mount, 130)
        .await
        .unwrap();

    assert_eq!(report.deleted, 0, "nothing is deleted on a changed count");
    assert_eq!(world.state().await, "removal_held");
    assert_eq!(world.held().await, Some(140));
    assert_eq!(world.rows().await, 202);
}

#[tokio::test(flavor = "multi_thread")]
async fn unavailable_download_is_503_with_retry_after() {
    let world = World::new().await;
    world.write("a.txt", b"hello");
    world.scan().await;
    let file = world.row("a.txt").await.unwrap();
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "UPDATE m_files.mounts SET state = 'unavailable', unavailable_since = now() \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(world.mount)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (status, headers, body) = call_with(
        world.app(&world.owner),
        Method::GET,
        &format!("/api/files/v1/files/{file}/content"),
        TOKEN,
        None,
        &[],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:mount-unavailable");
    assert_eq!(headers.get("retry-after").unwrap(), "300");
}

#[tokio::test(flavor = "multi_thread")]
async fn root_with_new_identity_waits_for_admin() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    let rows = world.rows().await;

    // The dataset is recreated. The replacement is allocated before the old root is
    // removed, so the file system cannot hand its inode to the new directory and mask
    // the identity change.
    let replacement = world.path.with_extension("replacement");
    std::fs::create_dir(&replacement).unwrap();
    std::fs::write(replacement.join("new.txt"), b"new").unwrap();
    std::fs::remove_dir_all(&world.path).unwrap();
    std::fs::rename(&replacement, &world.path).unwrap();
    world.scan().await;

    assert_eq!(world.state().await, "unavailable");
    assert_eq!(world.rows().await, rows, "the old rows remain");

    // A plain rescan cannot take over the new root.
    let (status, body) = world.rescan("{}").await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:mount-not-ready");

    // An admin accepts it; the attachment is ready and scans.
    let (status, body) = world.rescan(r#"{"accept_new_root": true}"#).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(world.state().await, "ready");
    assert!(
        world
            .jobs
            .of_kind(SCAN_JOB)
            .iter()
            .any(|request| request.payload.contains(&world.mount.to_string())),
        "the accepted root starts a scan"
    );
}

/// The folder starts to overlap the server's own while the server runs, for example by a
/// bind mount. Nobody can bring it back, and nothing that was known is lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_overlaps_the_servers_own_stays_unavailable() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    let rows = world.rows().await;
    std::fs::create_dir(world.host(common::SERVER_FOLDER)).unwrap();
    world.write("new.txt", b"new");

    world.scan().await;

    assert_eq!(world.state().await, "unavailable");
    assert_eq!(world.rows().await, rows, "nothing is listed or removed");
    assert_eq!(world.shown().await["problem"], "server_folder");

    for body in ["{}", r#"{"accept_new_root": true}"#] {
        let (status, answer) = world.rescan(body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{answer}");
        assert_eq!(answer["type"], "urn:stube:problem:files:mount-not-ready");
        assert!(
            !answer.to_string().contains(&*world.path.to_string_lossy()),
            "no server path: {answer}"
        );
    }
    world.age().await;
    stube_files::mounts::recover_attachments(&world.ctx, &world.scope())
        .await
        .unwrap();
    assert_eq!(world.state().await, "unavailable");

    // Whoever attaches it now is told the same.
    let other = household(world.db.db(), "Other").await;
    let owner = member(world.db.db(), other, "owner").await;
    let (_space, root) = home(&world.ctx, &owner).await;
    let request = stube_files::mounts::AttachRequest {
        config_id: "media".to_owned(),
        parent: format!("stube:files:folder:{root}"),
        name: "Media".to_owned(),
    };
    let attached = stube_files::mounts::attach(&world.ctx, &owner, request).await;
    assert_eq!(
        attached.unwrap().problem,
        Some(stube_files::mounts::MountProblem::ServerFolder)
    );

    // It no longer overlaps: the recovery pass brings it back.
    std::fs::remove_dir(world.host(common::SERVER_FOLDER)).unwrap();
    world.age().await;
    stube_files::mounts::recover_attachments(&world.ctx, &world.scope())
        .await
        .unwrap();
    assert_eq!(world.state().await, "ready");
}

#[tokio::test(flavor = "multi_thread")]
async fn returning_root_triggers_full_scan() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    world.age().await;

    let gone = world.path.with_extension("gone");
    std::fs::rename(&world.path, &gone).unwrap();
    world.scan().await;
    assert_eq!(world.state().await, "unavailable");
    let before = world.jobs.of_kind(SCAN_JOB).len();

    // The same directory comes back: the recovery pass re-enables it and scans.
    std::fs::rename(&gone, &world.path).unwrap();
    let changed = stube_files::mounts::recover_attachments(&world.ctx, &world.scope())
        .await
        .unwrap();

    assert!(changed >= 1);
    assert_eq!(world.state().await, "ready");
    assert!(
        world.jobs.of_kind(SCAN_JOB).len() > before,
        "a full scan is queued"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_admin_sees_what_a_scan_found_and_what_is_wrong() {
    let world = World::new().await;
    world.write("dir/a.txt", b"a");
    std::os::unix::fs::symlink("/etc", world.host("link")).unwrap();
    world.scan().await;

    let shown = world.shown().await;
    assert_eq!(shown["problem"], Value::Null, "{shown}");
    assert_eq!(shown["entries"], 2);
    assert_eq!(shown["last_scan"]["created"], 2);
    assert_eq!(shown["last_scan"]["skipped_symlinks"], 1);

    // The disk is gone, its mount point included.
    let gone = world.path.with_extension("gone");
    std::fs::rename(&world.path, &gone).unwrap();
    world.scan().await;
    let shown = world.shown().await;
    assert_eq!(shown["state"], "unavailable");
    assert_eq!(shown["problem"], "missing", "{shown}");
    assert_eq!(shown["entries"], 2, "what was known stays listed");

    // Only the empty mount point is there: another directory, but no other disk.
    std::fs::create_dir(&world.path).unwrap();
    let shown = world.shown().await;
    assert_eq!(shown["problem"], "empty", "{shown}");

    std::fs::write(world.host("new.txt"), b"new").unwrap();
    let shown = world.shown().await;
    assert_eq!(shown["problem"], "replaced", "{shown}");
    assert_eq!(shown["root_changed"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_asked_for_brings_a_returned_disk_back_at_once() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    let gone = world.path.with_extension("gone");
    std::fs::rename(&world.path, &gone).unwrap();
    world.scan().await;

    let (status, body) = world.rescan("{}").await;
    assert_eq!(status, StatusCode::CONFLICT, "still gone: {body}");
    let before = world.jobs.of_kind(SCAN_JOB).len();

    std::fs::rename(&gone, &world.path).unwrap();
    let (status, body) = world.rescan("{}").await;

    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(world.state().await, "ready");
    assert_eq!(world.jobs.of_kind(SCAN_JOB).len(), before + 1);
}

/// A mount with `total` files, scanned, whose host lost `removed` of them.
async fn held_world(total: usize, removed: usize) -> World {
    let world = World::new().await;
    for index in 0..total {
        world.write(&format!("data/{index:04}.txt"), b"x");
    }
    world.scan().await;
    for index in 0..removed {
        std::fs::remove_file(world.host(&format!("data/{index:04}.txt"))).unwrap();
    }
    world.scan().await;
    world
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_60_percent_holds_removals() {
    let world = held_world(200, 130).await;

    assert_eq!(world.state().await, "removal_held");
    assert_eq!(world.held().await, Some(130));
    assert_eq!(world.rows().await, 202, "nothing is deleted while held");
    let deleted = world.events.of_type("dev.stube.files.file.trashed");
    assert_eq!(deleted.len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn confirm_with_wrong_count_is_removal_count_changed() {
    let world = held_world(200, 130).await;

    let (status, body) = world.rescan(r#"{"confirm_removals": 129}"#).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["type"],
        "urn:stube:problem:files:removal-count-changed"
    );

    let (status, body) = world.rescan(r#"{"confirm_removals": 130}"#).await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(world.state().await, "ready");
    let queued = world.jobs.of_kind(SCAN_JOB);
    let payload: Value = serde_json::from_str(&queued.last().unwrap().payload).unwrap();
    assert_eq!(
        payload["confirm_removals"],
        serde_json::json!(130),
        "the confirmed count reaches the queued scan"
    );

    // The confirmed run deletes the held removals.
    let report = stube_files::scan::scan_confirmed(&world.ctx, &world.scope(), world.mount, 130)
        .await
        .unwrap();
    assert_eq!(report.deleted, 130, "{report:?}");
    assert_eq!(
        world.rows().await,
        72,
        "the folders and the kept files remain"
    );
    assert_eq!(
        world.events.of_type("dev.stube.files.file.trashed").len(),
        130
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_confirm_removals() {
    let world = held_world(200, 130).await;

    let (status, _, body) = call_with(
        world.app(&world.member),
        Method::POST,
        &format!("/api/files/v1/mounts/{}/scan", world.mount_gid()),
        TOKEN,
        Some("\"member-confirm\""),
        &[],
        Some(r#"{"confirm_removals": 130}"#),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(world.state().await, "removal_held");
    assert_eq!(world.rows().await, 202);
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_deletes_rows_with_events_and_keeps_host_dir() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.write("dir/b.txt", b"b");
    world.scan().await;

    let accepted = stube_files::mounts::detach(&world.ctx, &world.owner, &world.mount_gid())
        .await
        .unwrap();
    assert!(accepted.job.starts_with("stube:core:job:"));
    while !stube_files::mounts::detach_step(&world.ctx, &world.scope(), world.mount)
        .await
        .unwrap()
    {}

    assert_eq!(world.rows().await, 0, "every row is gone");
    let mut tx = common::begin(world.db.db(), world.household).await;
    let mounts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.mounts WHERE household_id = core.current_household()",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(mounts, 0, "the mount row is gone");
    assert_eq!(
        world.events.of_type("dev.stube.files.file.deleted").len(),
        2
    );
    assert_eq!(
        world.events.of_type("dev.stube.files.mount.deleted").len(),
        1
    );
    assert!(
        world.host("a.txt").is_file(),
        "the host directory is untouched"
    );
    assert!(world.host("dir/b.txt").is_file());
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_with_the_module_turned_off_is_not_found_and_changes_nothing() {
    let world = World::new().await;
    world.jobs.turn_module_off();

    let (status, body) = world.detach().await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
    assert_ne!(world.state().await, "detaching");
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_requires_an_idempotency_key() {
    let world = World::new().await;
    let (status, _, body) = call_with(
        world.app(&world.owner),
        Method::DELETE,
        &format!("/api/files/v1/mounts/{}", world.mount_gid()),
        TOKEN,
        None,
        &[],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:validation");
    assert_eq!(world.state().await, "scanning");
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_detach() {
    let world = World::new().await;
    let (status, _, body) = call_with(
        world.app(&world.member),
        Method::DELETE,
        &format!("/api/files/v1/mounts/{}", world.mount_gid()),
        TOKEN,
        Some("\"member-detach\""),
        &[],
        None,
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(world.state().await, "scanning");
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_accept_new_root() {
    let world = World::new().await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "UPDATE m_files.mounts SET state = 'unavailable' \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(world.mount)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (status, _, body) = call_with(
        world.app(&world.member),
        Method::POST,
        &format!("/api/files/v1/mounts/{}/scan", world.mount_gid()),
        TOKEN,
        Some("\"member-accept\""),
        &[],
        Some(r#"{"accept_new_root": true}"#),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(world.state().await, "unavailable");
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_retry_with_same_key_returns_same_job() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;

    let (first, body) = world.detach().await;
    assert_eq!(first, StatusCode::ACCEPTED, "{body}");
    let before = world.jobs.enqueued().len();
    let (second, again) = world.detach().await;

    assert_eq!(second, StatusCode::ACCEPTED, "{again}");
    assert_eq!(again, body, "the stored 202 is replayed");
    assert_eq!(world.jobs.enqueued().len(), before, "no second job");
}

#[tokio::test(flavor = "multi_thread")]
async fn household_removed_from_allow_list_becomes_unavailable() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    world.age().await;
    let rows = world.rows().await;

    // The configured mount no longer allows this household.
    let section = serde_json::json!({
        "external_mounts": {
            "media": {
                "path": world.path,
                "read_only": true,
                "households": [],
                "scan_interval": "15m",
            }
        }
    });
    let narrowed = context_with_section(world.db.db(), Arc::new(FakeBlobs::default()), section);
    stube_files::mounts::recover_attachments(&narrowed, &world.scope())
        .await
        .unwrap();

    assert_eq!(world.state().await, "unavailable");
    assert_eq!(
        world.rows().await,
        rows,
        "the rows remain until an admin detaches"
    );
    let shown = stube_files::mounts::show(&narrowed, &world.owner, &world.mount_gid())
        .await
        .unwrap();
    assert_eq!(
        shown.problem,
        Some(stube_files::mounts::MountProblem::NotAllowed)
    );
}

/// Reads of the settings when a scan starts, before its first batch.
const READS_AT_THE_START: usize = 2;

/// Admits every household to `media` the first `admitted` times it is asked, and none after
/// that. Refuses every change.
struct WithdrawnAfter {
    admitted: usize,
    asked: std::sync::atomic::AtomicUsize,
}

impl WithdrawnAfter {
    fn new(admitted: usize) -> Arc<Self> {
        Arc::new(Self {
            admitted,
            asked: std::sync::atomic::AtomicUsize::new(0),
        })
    }
}

impl stube_sdk::InstanceSettings for WithdrawnAfter {
    fn get(&self) -> BoxFuture<'_, Result<Value, Problem>> {
        let asked = self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let households: &[&str] = if asked < self.admitted { &["*"] } else { &[] };
        Box::pin(async move { Ok(serde_json::json!({"mounts": {"media": households}})) })
    }

    fn put<'a>(&'a self, _: &'a Principal, _: &'a Value) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::Forbidden)) })
    }

    fn patch<'a>(
        &'a self,
        _: &'a Principal,
        _: &'a Value,
    ) -> BoxFuture<'a, Result<Value, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::Forbidden)) })
    }

    fn current(&self) -> BoxFuture<'_, Result<stube_sdk::InstanceDocument, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::Forbidden)) })
    }

    fn change<'a>(
        &'a self,
        _: &'a Principal,
        _: &'a Value,
        _: &'a stube_sdk::IfMatch,
        _: &'a stube_sdk::InstanceAuditEntry,
    ) -> BoxFuture<'a, Result<stube_sdk::InstanceDocument, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::Forbidden)) })
    }

    fn last_restore(&self) -> BoxFuture<'_, Result<Option<String>, Problem>> {
        Box::pin(async { Ok(None) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_household_withdrawn_during_a_scan_gets_nothing_more() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    let section = serde_json::json!({
        "external_mounts": {"media": {"path": world.path, "read_only": true, "households": []}}
    });
    let withdrawn = WithdrawnAfter::new(READS_AT_THE_START);
    let ctx = context_with_instance_settings(world.db.db(), section.clone(), withdrawn);

    let scan = stube_files::scan::scan_attachment(&ctx, &world.scope(), world.mount, None).await;

    assert!(scan.is_err(), "{scan:?}");
    assert!(world.row("a.txt").await.is_none());

    // The refusal above came from the one batch only if a scan that may finish reads once more
    // than at its start.
    let admitted = WithdrawnAfter::new(usize::MAX);
    let ctx = context_with_instance_settings(world.db.db(), section, admitted.clone());

    let scan = stube_files::scan::scan_attachment(&ctx, &world.scope(), world.mount, None).await;

    assert!(scan.is_ok(), "{scan:?}");
    assert!(world.row("a.txt").await.is_some());
    let asked = admitted.asked.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(asked, READS_AT_THE_START + 1);
}

/// Photos deletes what this calls gone, so only a missing row may be.
#[tokio::test(flavor = "multi_thread")]
async fn only_a_file_without_a_row_is_gone() {
    use stube_sdk::GlobalId;
    use stube_sdk::content::{ContentSource, Presence};

    let world = World::new().await;
    world.write("a.txt", b"a");
    world.write("b.txt", b"b");
    world.scan().await;
    let mounted = world.row("a.txt").await.unwrap();
    let missing = world.row("b.txt").await.unwrap();
    std::fs::remove_file(world.host("b.txt")).unwrap();
    world.scan().await;
    let (space, root) = home(&world.ctx, &world.owner).await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    let folder = common::folder(&mut tx, space, root, "Old").await;
    let inside = common::file(&mut tx, space, folder, "inside.txt").await;
    let live = common::file(&mut tx, space, root, "live.txt").await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    std::fs::rename(&world.path, world.path.with_extension("gone")).unwrap();
    world.scan().await;
    assert_eq!(world.state().await, "unavailable");

    let all = common::contributions();
    let source = all
        .get::<Box<dyn ContentSource>>()
        .map(|(_, source)| source)
        .find(|source| source.object_type() == "files/file")
        .unwrap();
    let files = [live, inside, mounted, missing, Uuid::now_v7()]
        .map(|id| GlobalId::from_parts("files", "file", id).unwrap());
    let answer = source.presence(&world.ctx, &world.scope(), &files).await;
    let expected = [
        Presence::Present,
        Presence::Trashed,
        Presence::Present,
        Presence::Trashed,
        Presence::Gone,
    ];
    assert_eq!(answer.unwrap(), expected);

    let empty = household(world.db.db(), "Empty").await;
    let scope = TxScope::for_job(empty, SCAN_JOB);
    let answer = source.presence(&world.ctx, &scope, &files).await;
    assert_eq!(answer.unwrap(), [Presence::Unknown; 5], "no space at all");
}
