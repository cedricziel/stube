//! External mount scanning (files tasks 26.1 to 26.3, design D14): a scan reconciles the
//! rows with a host directory, skips what it must not read, resumes after a crash, and
//! follows changes, moves and removals.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]
#![expect(
    dead_code,
    reason = "the move and route tests land in tasks 26.2 and 26.3"
)]

pub mod common;

use std::path::PathBuf;
use std::sync::Arc;

use common::{
    FakeBlobs, RecordedEvents, RecordedJobs, app, call, context_with_recorders, home, household,
    member, migrated,
};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_sdk::scope::TxScope;
use stube_sdk::{HouseholdId, ModuleCtx, Principal};
use tempfile::TempDir;
use uuid::Uuid;

const SCAN_JOB: &str = "files.mount-scan";

const FILE_CREATED: &str = "dev.stube.files.file.created";
const FILE_UPDATED: &str = "dev.stube.files.file.updated";
const FILE_MOVED: &str = "dev.stube.files.file.moved";
const FILE_DELETED: &str = "dev.stube.files.file.deleted";
const FOLDER_CREATED: &str = "dev.stube.files.folder.created";

struct World {
    db: TestDb,
    household: HouseholdId,
    owner: Principal,
    member: Principal,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    jobs: Arc<RecordedJobs>,
    space: Uuid,
    root: Uuid,
    mount: Uuid,
    /// A second attachment the periodic scan compares against.
    fresh: Uuid,
    path: PathBuf,
    _dir: TempDir,
    _fresh_dir: TempDir,
}

impl World {
    /// A household with two attachments: `media` over the empty temporary directory at
    /// `path`, and `fresh` over another one.
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let member = member(db.db(), household, "member").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap();
        let fresh_dir = tempfile::tempdir().unwrap();
        let fresh_path = fresh_dir.path().canonicalize().unwrap();
        let section = serde_json::json!({
            "external_mounts": {
                "media": {
                    "path": path,
                    "read_only": true,
                    "households": ["*"],
                    "scan_interval": "15m",
                },
                "fresh": {
                    "path": fresh_path,
                    "read_only": true,
                    "households": ["*"],
                    "scan_interval": "15m",
                },
                // A configured path that is not there: attaching it is supported and
                // leaves the attachment `unavailable` (D14).
                "missing": {
                    "path": path.join("absent"),
                    "read_only": true,
                    "households": ["*"],
                    "scan_interval": "15m",
                }
            }
        });
        let (ctx, events, jobs) =
            context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
        let (space, root) = home(&ctx, &owner).await;
        let mount = attach(&ctx, &owner, root, "media", "Media").await;
        let fresh = attach(&ctx, &owner, root, "fresh", "Fresh").await;
        Self {
            db,
            household,
            owner,
            member,
            ctx,
            events,
            jobs,
            space,
            root,
            mount,
            fresh,
            path,
            _dir: dir,
            _fresh_dir: fresh_dir,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, SCAN_JOB)
    }

    /// The host path of the mount-relative `rel`.
    fn host(&self, rel: &str) -> PathBuf {
        self.path.join(rel)
    }

    /// Writes `bytes` at `rel`, creating its parent directories.
    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.host(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn app(&self, principal: &Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal.clone(), "test")
    }

    /// The global ID of an attachment.
    fn mount_gid(mount: Uuid) -> String {
        format!("stube:files:mount:{mount}")
    }

    /// The generation of `mount`'s last full scan, from its stored report.
    async fn generation(&self) -> i64 {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let generation: i64 = sqlx::query_scalar(
            "SELECT (last_scan->>'generation')::bigint FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        generation
    }

    /// Marks `mount` `scanning` at `generation` with a live lease, as a takeover would.
    async fn take_over(&self, generation: i64) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET state = 'scanning', scan_generation = $2, \
               scan_lease_until = now() + interval '5 minutes' \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .bind(generation)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Leaves `mount` `scanning` with a lease that already lapsed, as a crashed attempt
    /// would.
    async fn expire_lease(&self, mount: Uuid) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET state = 'scanning', \
               scan_generation = scan_generation + 1, \
               scan_lease_until = now() - interval '1 minute' \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Holds `mount`'s scan lease for five minutes, as a running attempt does.
    async fn hold_lease(&self, mount: Uuid) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET state = 'scanning', \
               scan_lease_until = now() + interval '5 minutes' \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Sets `mount`'s state.
    async fn set_state(&self, mount: Uuid, state: &str) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET state = $2 \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .bind(state)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The state of `mount`.
    async fn state_of(&self, mount: Uuid) -> String {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let state: String = sqlx::query_scalar(
            "SELECT state FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        state
    }

    /// Sets `mount`'s `last_scan_at`.
    async fn set_last_scan(&self, mount: Uuid, at: time::OffsetDateTime) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET last_scan_at = $2 \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .bind(at)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn scan(&self) -> stube_files::scan::Report {
        stube_files::scan::scan_attachment(&self.ctx, &self.scope(), self.mount, None)
            .await
            .unwrap()
    }

    /// The external row at `ext_path`: `(id, kind, size, ext_ino, ext_seen_scan,
    /// blob_hash, media_type, content_version)`.
    async fn row(&self, ext_path: &str) -> Option<Row> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let row = sqlx::query_as(
            "SELECT id, kind, size, ext_ino, ext_seen_scan, blob_hash, media_type, \
               content_version, mount_id, space_id \
             FROM m_files.nodes WHERE household_id = core.current_household() \
               AND ext_path = $1",
        )
        .bind(ext_path)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    /// Every external row's `ext_path`, sorted.
    async fn paths(&self) -> Vec<String> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let rows: Vec<(String,)> = sqlx::query_as(
            "SELECT ext_path FROM m_files.nodes WHERE household_id = core.current_household() \
               AND mount_id = $1 ORDER BY ext_path",
        )
        .bind(self.mount)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut paths: Vec<String> = rows.into_iter().map(|(path,)| path).collect();
        paths.sort();
        paths
    }

    /// The row's parent folder id at `ext_path`.
    async fn parent_of(&self, ext_path: &str) -> Option<Uuid> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let parent: Option<Uuid> = sqlx::query_scalar(
            "SELECT parent_id FROM m_files.nodes \
             WHERE household_id = core.current_household() AND ext_path = $1",
        )
        .bind(ext_path)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
        .flatten();
        tx.commit().await.unwrap();
        parent
    }

    /// The mount row's `last_scan_at`.
    async fn last_scan_at(&self) -> Option<time::OffsetDateTime> {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let at: Option<Option<time::OffsetDateTime>> = sqlx::query_scalar(
            "SELECT last_scan_at FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        at.flatten()
    }

    /// The mount row's `(state, last_scan, scan_generation)`.
    async fn state(&self) -> (String, Option<Value>, i64) {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let row = sqlx::query_as(
            "SELECT state, last_scan, scan_generation FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(self.mount)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    fn created(&self) -> usize {
        self.events.of_type(FILE_CREATED).len()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        stube_files::watch::disarm(self.household);
    }
}

/// One external row.
type Row = (
    Uuid,
    String,
    i64,
    Option<i64>,
    Option<i64>,
    Option<Vec<u8>>,
    Option<String>,
    i64,
    Option<Uuid>,
    Uuid,
);

/// A space-relative path an event's data names.
fn path_of(event: &stube_sdk::events::NewEvent) -> String {
    let data: Value = serde_json::from_str(&event.data).unwrap();
    data["path"].as_str().unwrap_or_default().to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn new_file_appears_within_a_minute_with_inotify() {
    let world = World::new().await;
    world.write("photos/new.jpg", &[0xff, 0xd8, 0xff, 0xe0, 1]);

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let recorded = stube_files::watch::pending(world.household);
        if recorded
            .iter()
            .any(|(mount, dir, _)| *mount == world.mount && dir == "photos")
        {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no watcher recorded the directory by the next tick: {recorded:?}"
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    // The household's periodic tick turns the record into a targeted scan, and the scan
    // finds the file.
    let before = world.jobs.of_kind(SCAN_JOB).len();
    let queued = stube_files::scan::periodic(&world.ctx, &world.scope())
        .await
        .unwrap();
    assert!(queued >= 1);
    let requests = world.jobs.of_kind(SCAN_JOB);
    assert!(
        requests[before..]
            .iter()
            .any(|request| request.payload.contains("photos")),
        "{requests:?}"
    );
    let report =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("photos"))
            .await
            .unwrap();
    // The targeted walk starts at `photos`, so it creates that folder too when the first
    // full scan has not run yet.
    assert!(report.created >= 1, "{report:?}");
    assert!(world.row("photos/new.jpg").await.is_some());
    let created = world.events.of_type(FILE_CREATED);
    assert!(
        created
            .iter()
            .any(|event| path_of(event).ends_with("photos/new.jpg")),
        "{:?}",
        world.events.published()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_limit_falls_back_to_periodic_and_sets_metric() {
    let world = World::new().await;
    // `missing` points at a path that is not there, so its watcher cannot start; the
    // attachment keeps working through the periodic scan instead.
    let body = serde_json::json!({
        "config_id": "missing",
        "parent": format!("stube:files:folder:{}", world.root),
        "name": "Missing",
    })
    .to_string();
    let (status, item) = call(
        world.app(&world.owner),
        Method::POST,
        "/api/files/v1/mounts",
        "test",
        Some("\"attach-watch-falls-back\""),
        Some(&body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    let missing: Uuid = item["id"]
        .as_str()
        .unwrap()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap();

    // A root that is not there yet is not a degradation: the recovery check arms the
    // watcher when it returns.
    assert!(!stube_files::watch::is_degraded(missing));
    assert!(!stube_files::watch::is_armed(world.household, missing));

    // A platform that refuses the watch degrades the attachment and sets the gauge.
    stube_files::watch::degrade_for_test(&world.ctx, missing);
    assert!(stube_files::watch::is_degraded(missing));
    assert_eq!(stube_files::watch::degraded_value(missing), 1);
    assert!(!stube_files::watch::is_armed(world.household, missing));
    // The attachment still shows up for the periodic schedule, which is the fallback.
    assert_eq!(world.state_of(missing).await, "unavailable");

    // A retry against a root that is still absent does not clear the degraded state or
    // its gauge.
    let scope = TxScope::for_job(world.household, "files.watch");
    stube_files::watch::arm_household(&world.ctx, &scope)
        .await
        .unwrap();
    assert!(stube_files::watch::is_degraded(missing));
    assert_eq!(stube_files::watch::degraded_value(missing), 1);

    // Recovery on a valid root resets the gauge, and a later failure sets it again.
    stube_files::watch::degrade_for_test(&world.ctx, world.mount);
    assert_eq!(stube_files::watch::degraded_value(world.mount), 1);
    let scope = TxScope::for_job(world.household, "files.watch");
    stube_files::watch::disarm(world.household);
    stube_files::watch::arm_household(&world.ctx, &scope)
        .await
        .unwrap();
    assert!(!stube_files::watch::is_degraded(world.mount));
    assert_eq!(stube_files::watch::degraded_value(world.mount), 0);

    // A later failure sets both again.
    stube_files::watch::degrade_for_test(&world.ctx, world.mount);
    assert!(stube_files::watch::is_degraded(world.mount));
    assert_eq!(stube_files::watch::degraded_value(world.mount), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn watcher_rearms_after_module_enabled() {
    let world = World::new().await;
    assert!(stube_files::watch::is_armed(world.household, world.mount));

    stube_files::watch::disarm(world.household);
    assert!(!stube_files::watch::is_armed(world.household, world.mount));

    let scope = TxScope::for_job(world.household, "files.watch");
    stube_files::watch::arm_household(&world.ctx, &scope)
        .await
        .unwrap();

    assert!(stube_files::watch::is_armed(world.household, world.mount));
    assert!(stube_files::watch::is_armed(world.household, world.fresh));

    // The lifecycle subscriber is contributed for both events.
    let contributions = common::contributions();
    let subscriber = contributions
        .get::<stube_sdk::events::EventSubscriber>()
        .find(|(_, subscriber)| subscriber.name == "files.watcher")
        .expect("Files watches its own enablement");
    assert!(
        subscriber
            .1
            .patterns
            .contains(&"dev.stube.core.module.enabled".to_owned()),
        "{:?}",
        subscriber.1.patterns
    );
    assert!(
        subscriber
            .1
            .patterns
            .contains(&"dev.stube.core.module.disabled".to_owned()),
        "{:?}",
        subscriber.1.patterns
    );
}

/// Files as a server runs it over `ctx`, with its watcher subscriber.
async fn started(ctx: &ModuleCtx) -> Arc<dyn stube_sdk::events::EventHandler> {
    let files = stube_files::Files::default();
    stube_sdk::Module::start(&files, ctx.clone()).await.unwrap();
    let contributions = common::contributions_of(files);
    let mut subscribers = contributions.get::<stube_sdk::events::EventSubscriber>();
    let (_, watcher) = subscribers
        .find(|(_, subscriber)| subscriber.name == "files.watcher")
        .unwrap();
    Arc::clone(&watcher.handler)
}

/// Delivers a core lifecycle event for `module` to the Files watcher subscriber.
async fn deliver_lifecycle(
    world: &World,
    watcher: &dyn stube_sdk::events::EventHandler,
    type_: &str,
    module: &str,
) {
    let tx = common::begin(world.db.db(), world.household).await;
    let scope = TxScope::for_event(world.household, "test");
    let mut delivery = stube_sdk::events::DeliveryTx::household(tx, scope);
    let envelope = stube_sdk::events::EventEnvelope::new(
        stube_sdk::events::EventId::new(),
        world.household,
        "core",
        type_,
        format!("stube:core:household:{}", world.household.uuid())
            .parse()
            .unwrap(),
        serde_json::json!({ "module": module }),
        time::OffsetDateTime::now_utc(),
    );
    watcher.handle(&mut delivery, &envelope).await.unwrap();
}

/// Waits until the watcher of `media` runs.
async fn armed(world: &World) {
    let started = std::time::Instant::now();
    while !stube_files::watch::is_armed(world.household, world.mount) {
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "not armed"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn watcher_rearms_on_the_lifecycle_delivery() {
    let world = World::new().await;
    let watcher = started(&world.ctx).await;
    stube_files::watch::disarm(world.household);
    assert!(!stube_files::watch::is_armed(world.household, world.mount));

    let enabled = "dev.stube.core.module.enabled";
    deliver_lifecycle(&world, &*watcher, enabled, "files").await;
    armed(&world).await;

    // Another module's enable leaves Files' watchers alone.
    stube_files::watch::disarm(world.household);
    deliver_lifecycle(&world, &*watcher, enabled, "photos").await;
    assert!(!stube_files::watch::is_armed(world.household, world.mount));

    // A Files disable stops them.
    let scope = TxScope::for_job(world.household, "files.watch");
    stube_files::watch::arm_household(&world.ctx, &scope)
        .await
        .unwrap();
    assert!(stube_files::watch::is_armed(world.household, world.mount));
    let disabled = "dev.stube.core.module.disabled";
    deliver_lifecycle(&world, &*watcher, disabled, "files").await;
    assert!(!stube_files::watch::is_armed(world.household, world.mount));
}

/// `world`'s mount in a context that reads the settings from `pool`.
fn context_reading_settings(world: &World, pool: &stube_db::Db) -> ModuleCtx {
    let settings = common::MemoryInstanceSettings::reading_from(pool);
    let media = serde_json::json!({
        "path": world.path, "read_only": true, "households": ["*"],
    });
    common::context_with_instance_settings(
        world.db.db(),
        serde_json::json!({"external_mounts": {"media": media}}),
        Arc::new(settings),
    )
}

/// Every connection of the pool of 5 but `free`.
async fn connections_but(world: &World, free: usize) -> Vec<stube_db::InstanceTx> {
    let mut taken = Vec::new();
    for _ in free..5 {
        taken.push(world.db.db().instance_tx().await.unwrap());
    }
    taken
}

/// A delivery holds a connection. When it waits for a second one, deliveries can use up the
/// pool and wait for each other.
#[tokio::test(flavor = "multi_thread")]
async fn turning_files_on_needs_one_connection_and_no_other_server() {
    let world = World::new().await;
    // The first server of this process has a database that no longer answers.
    let other = TestDb::with_max_connections(1).await.unwrap();
    let _silent = other.db().instance_tx().await.unwrap();
    started(&context_reading_settings(&world, other.db())).await;
    let watcher = started(&context_reading_settings(&world, world.db.db())).await;
    stube_files::watch::disarm(world.household);
    let taken = connections_but(&world, 1).await;

    let enabled = "dev.stube.core.module.enabled";
    let delivery = deliver_lifecycle(&world, &*watcher, enabled, "files");
    tokio::time::timeout(std::time::Duration::from_secs(3), delivery)
        .await
        .expect("the delivery waits for no second connection");

    drop(taken);
    armed(&world).await;

    // Files goes off again while the watchers still wait for a connection.
    stube_files::watch::disarm(world.household);
    let taken = connections_but(&world, 1).await;
    deliver_lifecycle(&world, &*watcher, enabled, "files").await;
    let last = world.db.db().instance_tx().await.unwrap();
    stube_files::watch::disarm(world.household);
    drop((taken, last));
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!stube_files::watch::is_armed(world.household, world.mount));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_asked_for_needs_one_connection() {
    let world = World::new().await;
    let ctx = context_reading_settings(&world, world.db.db());
    let id = World::mount_gid(world.mount);
    for accept_new_root in [None, Some(true)] {
        let mut tx = common::begin(world.db.db(), world.household).await;
        sqlx::query("UPDATE m_files.mounts SET state = 'unavailable' WHERE id = $1")
            .bind(world.mount)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let _taken = connections_but(&world, 1).await;
        let request = stube_files::scan::RescanRequest {
            accept_new_root,
            ..Default::default()
        };

        let scan = stube_files::scan::rescan(&ctx, &world.owner, &id, &request);

        tokio::time::timeout(std::time::Duration::from_secs(3), scan)
            .await
            .expect("the request waits for no second connection")
            .unwrap();
    }
}

#[test]
fn periodic_scan_schedule_is_contributed() {
    let contributions = common::contributions();

    let schedule = contributions
        .get::<stube_sdk::jobs::RecurringJob>()
        .find(|(_, job)| job.kind == stube_files::scan::PERIODIC_JOB)
        .expect("Files schedules the periodic scan");
    assert!(schedule.1.per_household);
    assert_eq!(schedule.1.cron, "*/1 * * * *");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_waits_for_the_attempt_holding_the_lease() {
    let world = World::new().await;
    world.hold_lease(world.mount).await;

    let scan =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, None).await;

    let error = scan.expect_err("a second attempt must not start");
    assert_eq!(error.type_uri(), "urn:stube:problem:files:scan-busy");
    assert_eq!(
        world.state_of(world.mount).await,
        "scanning",
        "the running attempt keeps its state"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watched_move_between_directories_keeps_the_id_and_moved_event() {
    let world = World::new().await;
    world.write("one/a.txt", b"moved");
    world.scan().await;
    let before = world.row("one/a.txt").await.unwrap().0;

    std::fs::create_dir_all(world.host("two")).unwrap();
    std::fs::rename(world.host("one/a.txt"), world.host("two/a.txt")).unwrap();
    // What the watcher queues for a rename that names both ends: their common ancestor.
    stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, None)
        .await
        .unwrap();

    assert_eq!(world.row("two/a.txt").await.unwrap().0, before, "same row");
    let moved = world.events.of_type(FILE_MOVED);
    assert!(
        moved
            .iter()
            .any(|event| path_of(event).ends_with("two/a.txt")),
        "{:?}",
        world.events.published()
    );
    assert_eq!(
        world.events.of_type(FILE_DELETED).len(),
        0,
        "a move is not a delete and a create"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_watched_rename_keeps_the_id_through_the_queue() {
    let world = World::new().await;
    world.write("one/a.txt", b"moved");
    world.write("two/keep.txt", b"kept");
    world.scan().await;
    let before = world.row("one/a.txt").await.unwrap().0;
    // Let the setup writes' debounce flush, then drop their records; only the rename may
    // be pending from here on.
    std::thread::sleep(std::time::Duration::from_millis(2600));
    let setup = stube_files::watch::pending(world.household);
    stube_files::watch::forget(world.household, &setup);

    std::fs::rename(world.host("one/a.txt"), world.host("two/a.txt")).unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let recorded = stube_files::watch::pending(world.household);
        if !recorded.is_empty() {
            assert!(
                recorded.iter().all(|(mount, dir, _)| *mount == world.mount
                    && (dir.is_empty() || dir == "one" || dir == "two")),
                "the rename is recorded inside the mount: {recorded:?}"
            );
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "no watcher recorded the rename within a minute"
        );
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let before_requests = world.jobs.of_kind(SCAN_JOB).len();
    stube_files::scan::periodic(&world.ctx, &world.scope())
        .await
        .unwrap();
    let requests = world.jobs.of_kind(SCAN_JOB);
    let queued: Vec<Value> = requests[before_requests.min(requests.len())..]
        .iter()
        .filter_map(|request| serde_json::from_str::<Value>(&request.payload).ok())
        .filter(|payload| payload["mount"] == world.mount.to_string())
        .collect();
    assert!(!queued.is_empty(), "the drain queued a scan");
    assert!(
        queued.iter().any(|payload| payload["dir"].is_null()),
        "two pending directories coalesce into one scan of their common ancestor: {queued:?}"
    );
    for payload in queued {
        let dir = payload["dir"].as_str();
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, dir)
            .await
            .unwrap();
    }

    assert_eq!(
        world.row("two/a.txt").await.unwrap().0,
        before,
        "the watched move keeps its row"
    );
    assert_eq!(
        world.events.of_type(FILE_DELETED).len(),
        0,
        "a paired rename is not a delete"
    );
    assert!(
        world
            .events
            .of_type(FILE_MOVED)
            .iter()
            .any(|event| path_of(event).ends_with("two/a.txt")),
        "{:?}",
        world.events.published()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_takeover_waits_for_the_fenced_transaction() {
    let world = World::new().await;
    // A fenced batch holds the mount row; a takeover cannot change the generation.
    let mut holder = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "SELECT scan_generation FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(world.mount)
    .execute(holder.conn())
    .await
    .unwrap();
    let mut takeover = common::begin(world.db.db(), world.household).await;
    let blocked = sqlx::query(
        "SELECT scan_generation FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE NOWAIT",
    )
    .bind(world.mount)
    .execute(takeover.conn())
    .await;
    let error = blocked.expect_err("the takeover must wait for the fence");
    assert_eq!(
        error
            .as_database_error()
            .and_then(sqlx::error::DatabaseError::code)
            .as_deref(),
        Some("55P03"),
        "{error}"
    );
    takeover.rollback().await.unwrap();
    holder.commit().await.unwrap();

    // Once the fenced transaction commits, the takeover proceeds.
    let mut takeover = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "SELECT scan_generation FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE NOWAIT",
    )
    .bind(world.mount)
    .execute(takeover.conn())
    .await
    .expect("the lock is free");
    takeover.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_lease_takeover_waits_for_the_fenced_scan() {
    let world = World::new().await;
    world.write("data/a.txt", b"a");
    world.scan().await;
    let generation = world.generation().await;
    world.expire_lease(world.mount).await;

    // An active attempt holds the mount row in a fenced transaction.
    let holder = stube_files::scan::hold_fence_for_test(
        &world.ctx,
        &world.scope(),
        world.mount,
        generation + 1,
    )
    .await
    .unwrap();
    let mut takeover = tokio::spawn(async move { world.scan().await });
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(300), &mut takeover)
            .await
            .is_err(),
        "the takeover must wait for the fenced transaction"
    );
    holder.commit().await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(10), takeover)
        .await
        .expect("the takeover proceeds once the fence commits")
        .expect("the scan succeeds");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_superseded_attempt_writes_nothing() {
    let world = World::new().await;
    world.write("data/a.txt", b"a");
    world.scan().await;
    let generation = world.generation().await;

    // A newer attempt takes the lease and bumps the generation while the old one is live.
    world.take_over(generation + 1).await;
    world.write("data/b.txt", b"b");

    let result = stube_files::scan::scan_with_generation(
        &world.ctx,
        &world.scope(),
        world.mount,
        Some("data"),
        generation,
    )
    .await;

    let error = result.expect_err("the superseded attempt must stop");
    assert_eq!(error.type_uri(), "urn:stube:problem:files:scan-superseded");
    assert!(
        world.row("data/b.txt").await.is_none(),
        "the stale attempt must not insert"
    );
    assert_eq!(
        world.state_of(world.mount).await,
        "scanning",
        "the takeover keeps the mount"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_lease_allows_a_new_attempt() {
    let world = World::new().await;
    world.expire_lease(world.mount).await;

    let report =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, None).await;

    assert!(report.is_ok(), "{report:?}");
    assert_eq!(world.state_of(world.mount).await, "ready");
}

#[tokio::test(flavor = "multi_thread")]
async fn rescan_of_an_unavailable_mount_is_conflict() {
    let world = World::new().await;
    world.set_state(world.mount, "unavailable").await;
    std::fs::remove_dir_all(world.host("")).unwrap();
    let before = world.jobs.of_kind(SCAN_JOB).len();

    let (status, body) = call(
        world.app(&world.owner),
        Method::POST,
        &format!(
            "/api/files/v1/mounts/{}/scan",
            World::mount_gid(world.mount)
        ),
        "test",
        Some("\"rescan-unavailable\""),
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:files:mount-not-ready");
    assert_eq!(world.jobs.of_kind(SCAN_JOB).len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn rescan_of_a_detaching_mount_is_not_found() {
    let world = World::new().await;
    world.set_state(world.mount, "detaching").await;
    let before = world.jobs.of_kind(SCAN_JOB).len();

    let (status, body) = call(
        world.app(&world.owner),
        Method::POST,
        &format!(
            "/api/files/v1/mounts/{}/scan",
            World::mount_gid(world.mount)
        ),
        "test",
        Some("\"rescan-detaching\""),
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
    assert_eq!(world.jobs.of_kind(SCAN_JOB).len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn rescan_of_an_unknown_mount_is_not_found() {
    let world = World::new().await;

    let (status, body) = call(
        world.app(&world.owner),
        Method::POST,
        &format!(
            "/api/files/v1/mounts/{}/scan",
            World::mount_gid(Uuid::now_v7())
        ),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_scan_that_failed_is_reported() {
    let world = World::new().await;
    world.write("a.txt", b"a");
    world.scan().await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "UPDATE m_files.mounts SET last_scan = '{\"generation\": 2, \"partial\": true}' \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(world.mount)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let shown = stube_files::mounts::show(&world.ctx, &world.owner, &World::mount_gid(world.mount))
        .await
        .unwrap();

    assert_eq!(
        shown.problem,
        Some(stube_files::mounts::MountProblem::ScanFailed)
    );
    assert_eq!(shown.last_scan, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_to_a_missing_root_does_not_queue_a_scan() {
    let world = World::new().await;
    let before = world.jobs.of_kind(SCAN_JOB).len();
    let body = serde_json::json!({
        "config_id": "missing",
        "parent": format!("stube:files:folder:{}", world.root),
        "name": "Missing",
    })
    .to_string();

    let (status, body) = call(
        world.app(&world.owner),
        Method::POST,
        "/api/files/v1/mounts",
        "test",
        Some("\"attach-missing\""),
        Some(&body),
    )
    .await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["state"], "unavailable", "{body}");
    assert_eq!(body["problem"], "missing", "{body}");
    assert_eq!(
        world.jobs.of_kind(SCAN_JOB).len(),
        before,
        "a scan that cannot start is not queued"
    );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn failed_scan_hands_the_attachment_back_to_the_schedule() {
    let world = World::new().await;
    world.write("sub/a.txt", b"a");
    world.scan().await;
    // A directory that is no longer safe to start at makes a targeted walk fail.
    std::fs::remove_dir_all(world.host("sub")).unwrap();
    std::os::unix::fs::symlink("/etc", world.host("sub")).unwrap();

    let scan =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("sub"))
            .await;

    assert!(scan.is_err(), "the walk refuses the symlinked start");
    assert_eq!(
        world.state_of(world.mount).await,
        "ready",
        "the schedule must get a failed attachment back"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn member_cannot_rescan() {
    let world = World::new().await;
    let before = world.jobs.of_kind(SCAN_JOB).len();

    let (status, body) = call(
        world.app(&world.member),
        Method::POST,
        &format!(
            "/api/files/v1/mounts/{}/scan",
            World::mount_gid(world.mount)
        ),
        "test",
        None,
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["type"], "urn:stube:problem:forbidden");
    assert_eq!(world.jobs.of_kind(SCAN_JOB).len(), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn rescan_retry_with_same_key_queues_one_job() {
    let world = World::new().await;
    let before = world.jobs.of_kind(SCAN_JOB).len();
    let path = format!(
        "/api/files/v1/mounts/{}/scan",
        World::mount_gid(world.mount)
    );

    let (status, first) = call(
        world.app(&world.owner),
        Method::POST,
        &path,
        "test",
        Some("\"rescan-once\""),
        Some("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{first}");
    assert!(
        first["job"]
            .as_str()
            .is_some_and(|job| job.starts_with("stube:core:job:"))
    );
    let (status, second) = call(
        world.app(&world.owner),
        Method::POST,
        &path,
        "test",
        Some("\"rescan-once\""),
        Some("{}"),
    )
    .await;

    assert_eq!(status, StatusCode::ACCEPTED, "{second}");
    assert_eq!(second, first, "the stored 202 is replayed");
    assert_eq!(world.jobs.of_kind(SCAN_JOB).len(), before + 1);
    let queued = world.jobs.of_kind(SCAN_JOB);
    assert!(
        queued
            .iter()
            .any(|request| request.payload.contains(&world.mount.to_string())),
        "{queued:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_interval_elapsed_enqueues_scan() {
    let world = World::new().await;
    let old = time::OffsetDateTime::now_utc() - time::Duration::hours(2);
    world.set_state(world.mount, "ready").await;
    world.set_state(world.fresh, "ready").await;
    world.set_last_scan(world.mount, old).await;
    world
        .set_last_scan(world.fresh, time::OffsetDateTime::now_utc())
        .await;
    let before = world.jobs.of_kind(SCAN_JOB).len();

    let queued = stube_files::scan::periodic(&world.ctx, &world.scope())
        .await
        .unwrap();

    assert_eq!(queued, 1);
    let requests = world.jobs.of_kind(SCAN_JOB);
    assert_eq!(requests.len(), before + 1);
    let last = requests.last().unwrap();
    assert!(last.payload.contains(&world.mount.to_string()), "{last:?}");
    assert!(!last.payload.contains(&world.fresh.to_string()), "{last:?}");

    // A mount scanned inside its interval is not queued again, and one the scan cannot
    // start on is left to its recovery or removal confirmation.
    world
        .set_last_scan(world.mount, time::OffsetDateTime::now_utc())
        .await;
    assert_eq!(
        stube_files::scan::periodic(&world.ctx, &world.scope())
            .await
            .unwrap(),
        0
    );
    world.set_state(world.mount, "unavailable").await;
    world.set_last_scan(world.mount, old).await;
    assert_eq!(
        stube_files::scan::periodic(&world.ctx, &world.scope())
            .await
            .unwrap(),
        0
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_enqueues_one_scan_per_attachment() {
    let world = World::new().await;

    let queued = world.jobs.of_kind(SCAN_JOB);
    assert_eq!(queued.len(), 2, "{queued:?}");
    for mount in [world.mount, world.fresh] {
        assert!(
            queued
                .iter()
                .any(|request| request.payload.contains(&mount.to_string())),
            "no job for {mount}: {queued:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_creates_rows_without_blobs_and_created_events() {
    let world = World::new().await;
    world.write("photos/one.jpg", &[0xff, 0xd8, 0xff, 0xe0, 1, 2, 3]);
    world.write("notes.txt", b"hello");
    world.write("README", b"no extension");

    let report = world.scan().await;

    assert_eq!(report.created, 4, "{report:?}");
    assert_eq!(report.skipped_symlinks, 0);
    assert_eq!(
        world.paths().await,
        ["", "README", "notes.txt", "photos", "photos/one.jpg"]
    );
    let photo = world.row("photos/one.jpg").await.unwrap();
    assert_eq!(photo.1, "file");
    assert_eq!(photo.2, 7, "size");
    assert!(photo.3.is_some(), "inode");
    assert!(photo.5.is_none(), "an external file has no blob");
    assert_eq!(photo.6.as_deref(), Some("image/jpeg"));
    assert_eq!(photo.8, Some(world.mount));
    assert_eq!(photo.9, world.space);

    let folder = world.row("photos").await.unwrap();
    assert_eq!(folder.1, "folder");
    assert!(folder.5.is_none());

    let created = world.events.of_type(FILE_CREATED);
    assert_eq!(created.len(), 3, "{:?}", world.events.published());
    let one = created
        .iter()
        .find(|e| path_of(e) == "Media/photos/one.jpg")
        .unwrap();
    let data: Value = serde_json::from_str(&one.data).unwrap();
    assert_eq!(data["origin"], "external");
    assert_eq!(data["blake3"], Value::Null);
    assert_eq!(data["mount"], format!("stube:files:mount:{}", world.mount));
    // The two attachments' mount folders published their own `created` events (D14),
    // and the scan found the one folder below this mount.
    assert_eq!(
        world.events.of_type(FOLDER_CREATED).len(),
        3,
        "{:?}",
        world.events.published()
    );
    assert_eq!(world.state().await.0, "ready");
}

/// After a restore a new row does not start at version 1, and its event says what it holds.
#[tokio::test(flavor = "multi_thread")]
async fn scan_created_events_carry_the_versions_of_their_rows() {
    let world = World::new().await;
    let admin = sqlx::PgPool::connect(world.db.admin_url()).await.unwrap();
    let mut conn = admin.acquire().await.unwrap();
    stube_db::versions::record_floor(&mut conn).await.unwrap();
    stube_db::versions::raise_floor(world.db.db())
        .await
        .unwrap();
    world.write("notes.txt", b"hello");

    world.scan().await;

    let (version, content): (i64, i64) = sqlx::query_as(
        "SELECT version, content_version FROM m_files.nodes WHERE name = 'notes.txt'",
    )
    .fetch_one(&admin)
    .await
    .unwrap();
    let created = world.events.of_type(FILE_CREATED);
    assert!(content > 1, "{content}");
    assert_eq!(created[0].subject_version, Some(version));
    let data: Value = serde_json::from_str(&created[0].data).unwrap();
    assert_eq!(data["content_version"], content);
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_skips_symlink_to_etc() {
    let world = World::new().await;
    std::os::unix::fs::symlink("/etc", world.host("etc")).unwrap();
    world.write("kept.txt", b"kept");

    let report = world.scan().await;

    assert_eq!(report.skipped_symlinks, 1, "{report:?}");
    assert_eq!(world.paths().await, ["", "kept.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_skips_fifo_and_device_nodes() {
    let world = World::new().await;
    // A FIFO and a socket stand in for the special files a scan must skip; a device
    // node needs CAP_MKNOD, which an unprivileged test does not have, and takes the same
    // branch as the FIFO.
    assert!(
        std::process::Command::new("mkfifo")
            .arg(world.host("pipe"))
            .status()
            .unwrap()
            .success()
    );
    std::os::unix::net::UnixListener::bind(world.host("socket")).unwrap();
    world.write("kept.txt", b"kept");

    let report = world.scan().await;

    assert_eq!(report.skipped_special, 2, "{report:?}");
    assert_eq!(world.paths().await, ["", "kept.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_resumes_after_crash_without_duplicates() {
    let world = World::new().await;
    world.write("a.txt", b"vanishes");
    world.write("keep.txt", b"kept");
    world.scan().await;
    // The stopped attempt committed both rows under its generation, then died before
    // the sweep; the host removed `a.txt` in between.
    let generation = world.state().await.2;
    std::fs::remove_file(world.host("a.txt")).unwrap();
    world.write("b.txt", b"new");
    {
        let mut tx = common::begin(world.db.db(), world.household).await;
        sqlx::query(
            "UPDATE m_files.mounts SET last_scan = $2::jsonb WHERE \
               household_id = core.current_household() AND id = $1",
        )
        .bind(world.mount)
        .bind(format!(
            "{{\"generation\": {generation}, \"partial\": true}}"
        ))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let created = world.created();

    let report = world.scan().await;

    assert_eq!(world.paths().await, ["", "b.txt", "keep.txt"]);
    assert_eq!(report.deleted, 1, "{report:?}");
    assert_eq!(report.created, 1, "{report:?}");
    assert_eq!(
        world.created(),
        created + 1,
        "the kept row is not recreated"
    );
    assert_eq!(
        world.state().await.2,
        generation + 1,
        "the retry walks again with its own generation"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn overwritten_file_emits_updated_content() {
    let world = World::new().await;
    world.write("notes.txt", b"short");
    world.scan().await;
    let before = world.row("notes.txt").await.unwrap();
    world.write("notes.txt", b"a much longer body");

    let report = world.scan().await;

    assert_eq!(report.updated, 1, "{report:?}");
    let after = world.row("notes.txt").await.unwrap();
    assert_eq!(after.0, before.0, "the same row");
    assert_eq!(after.7, before.7 + 1, "content_version");
    assert_eq!(after.2, 18, "size");
    let updated = world.events.of_type(FILE_UPDATED);
    assert_eq!(updated.len(), 1);
    let data: Value = serde_json::from_str(&updated[0].data).unwrap();
    assert_eq!(data["changed"], serde_json::json!(["content"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn renamed_on_host_emits_moved_with_same_id() {
    let world = World::new().await;
    world.write("old.txt", b"stable");
    world.scan().await;
    let before = world.row("old.txt").await.unwrap();
    std::fs::rename(world.host("old.txt"), world.host("new.txt")).unwrap();

    let report = world.scan().await;

    assert_eq!(report.moved, 1, "{report:?}");
    assert_eq!(report.created, 0);
    assert_eq!(report.deleted, 0);
    assert!(world.row("old.txt").await.is_none());
    let moved = world.row("new.txt").await.unwrap();
    assert_eq!(moved.0, before.0, "the inode's row moved");
    let events = world.events.of_type(FILE_MOVED);
    assert_eq!(events.len(), 1);
    assert_eq!(path_of(&events[0]), "Media/new.txt");
    let data: Value = serde_json::from_str(&events[0].data).unwrap();
    assert_eq!(data["old_path"], "Media/old.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn removed_on_host_emits_deleted() {
    let world = World::new().await;
    world.write("gone.txt", b"doomed");
    world.write("kept.txt", b"kept");
    world.scan().await;
    let id = world.row("gone.txt").await.unwrap().0;
    std::fs::remove_file(world.host("gone.txt")).unwrap();

    let report = world.scan().await;

    assert_eq!(report.deleted, 1, "{report:?}");
    assert!(world.row("gone.txt").await.is_none());
    assert_eq!(world.paths().await, ["", "kept.txt"]);
    let deleted = world.events.of_type(FILE_DELETED);
    assert_eq!(deleted.len(), 1);
    assert_eq!(
        deleted[0].subject.to_string(),
        format!("stube:files:file:{id}")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn second_scan_reuses_the_folder_id_for_new_children() {
    let world = World::new().await;
    world.write("photos/one.jpg", b"one");
    world.scan().await;
    let photos = world.row("photos").await.unwrap().0;
    world.write("photos/two.jpg", b"two");

    world.scan().await;

    assert_eq!(world.row("photos").await.unwrap().0, photos);
    assert_eq!(world.parent_of("photos/two.jpg").await, Some(photos));
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_replaced_by_file_removes_its_rows() {
    let world = World::new().await;
    world.write("docs/note.txt", b"note");
    world.scan().await;
    std::fs::remove_dir_all(world.host("docs")).unwrap();
    world.write("docs", b"now a file");

    world.scan().await;

    let docs = world.row("docs").await.unwrap();
    assert_eq!(docs.1, "file");
    assert_eq!(docs.2, 10);
    assert!(world.row("docs/note.txt").await.is_none());
    assert_eq!(world.paths().await, ["", "docs"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn edited_and_renamed_file_is_replaced() {
    let world = World::new().await;
    world.write("old.txt", b"before");
    world.scan().await;
    let before = world.row("old.txt").await.unwrap();
    std::fs::rename(world.host("old.txt"), world.host("new.txt")).unwrap();
    world.write("new.txt", b"after, and longer");

    world.scan().await;

    let after = world.row("new.txt").await.unwrap();
    assert_ne!(after.0, before.0, "content identity is not a move");
    assert_eq!(world.events.of_type(FILE_MOVED).len(), 0);
    assert_eq!(
        world.events.of_type(FILE_CREATED).len(),
        2,
        "the first scan and the replacement"
    );
    assert_eq!(world.events.of_type(FILE_DELETED).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_scan_of_an_unknown_directory_scans_the_whole_mount() {
    let world = World::new().await;
    world.write("newdir/file.txt", b"new");
    world.write("other.txt", b"other");

    let report =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("newdir"))
            .await
            .unwrap();

    assert_eq!(report.created, 3, "{report:?}");
    assert_eq!(
        world.paths().await,
        ["", "newdir", "newdir/file.txt", "other.txt"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_scan_refuses_a_symlinked_start() {
    let world = World::new().await;
    world.write("photos/one.jpg", b"one");
    world.scan().await;
    std::fs::remove_dir_all(world.host("photos")).unwrap();
    std::os::unix::fs::symlink("/etc", world.host("photos")).unwrap();

    let refused =
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("photos"))
            .await;

    assert!(refused.is_err(), "a symlinked start must not be listed");
    assert_eq!(world.paths().await, ["", "photos", "photos/one.jpg"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_scan_does_not_move_the_full_scan_clock() {
    let world = World::new().await;
    world.write("photos/one.jpg", b"one");
    world.scan().await;
    let scanned_at = world.last_scan_at().await;
    world.write("photos/two.jpg", b"two");

    stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("photos"))
        .await
        .unwrap();

    assert_eq!(
        world.last_scan_at().await,
        scanned_at,
        "the full scan clock"
    );
    assert_eq!(world.state().await.0, "ready");
}

#[tokio::test(flavor = "multi_thread")]
async fn entries_below_the_depth_limit_are_skipped() {
    let world = World::new().await;
    // The mount folder sits one level below the home root, so 32 components below it is
    // one more than `Chain::load` accepts.
    let deepest = (1..=32).fold(String::new(), |path, n| format!("{path}n{n}/"));
    world.write(&format!("{deepest}deep.txt"), b"too deep");

    let report = world.scan().await;

    assert_eq!(report.skipped_too_deep, 1, "{report:?}");
    assert!(world.row(deepest.trim_end_matches('/')).await.is_none());
    assert!(world.row(&format!("{deepest}deep.txt")).await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_scan_of_a_file_that_became_a_folder_scans_the_whole_mount() {
    let world = World::new().await;
    world.write("notes.txt", b"a file");
    world.scan().await;
    std::fs::remove_file(world.host("notes.txt")).unwrap();
    world.write("notes.txt/inner.txt", b"inside");

    stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("notes.txt"))
        .await
        .unwrap();

    assert_eq!(world.row("notes.txt").await.unwrap().1, "folder");
    assert_eq!(
        world.parent_of("notes.txt/inner.txt").await,
        Some(world.row("notes.txt").await.unwrap().0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn targeted_scan_removes_a_deleted_child() {
    let world = World::new().await;
    world.write("photos/one.jpg", b"one");
    world.write("photos/gone.jpg", b"gone");
    world.scan().await;
    std::fs::remove_file(world.host("photos/gone.jpg")).unwrap();

    stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, Some("photos"))
        .await
        .unwrap();

    assert!(world.row("photos/gone.jpg").await.is_none());
    assert!(world.row("photos/one.jpg").await.is_some());
    assert_eq!(world.events.of_type(FILE_DELETED).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn moved_folder_keeps_its_id_for_new_children() {
    let world = World::new().await;
    world.write("old/keep.jpg", b"kept");
    world.scan().await;
    let folder = world.row("old").await.unwrap().0;
    std::fs::rename(world.host("old"), world.host("new")).unwrap();
    world.write("new/add.txt", b"added");

    world.scan().await;

    assert_eq!(world.row("new").await.unwrap().0, folder);
    assert_eq!(world.parent_of("new/add.txt").await, Some(folder));
    assert!(world.row("old").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn renamed_folder_does_not_emit_child_moves() {
    let world = World::new().await;
    world.write("old/keep.jpg", b"kept");
    world.scan().await;
    let file = world.row("old/keep.jpg").await.unwrap().0;
    std::fs::rename(world.host("old"), world.host("new")).unwrap();

    world.scan().await;

    assert_eq!(world.row("new/keep.jpg").await.unwrap().0, file);
    assert!(world.row("old/keep.jpg").await.is_none());
    assert_eq!(
        world.events.of_type("dev.stube.files.folder.moved").len(),
        1
    );
    assert_eq!(world.events.of_type(FILE_MOVED).len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn renamed_folder_reconciles_more_than_one_batch_of_descendants_silently() {
    let world = World::new().await;
    for index in 0..501 {
        world.write(&format!("old/{index:04}.txt"), b"content");
    }
    world.scan().await;
    let first = world.row("old/0000.txt").await.unwrap().0;
    let last = world.row("old/0500.txt").await.unwrap().0;
    // Model a prior bounded batch committing before an interrupted folder move.
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "UPDATE m_files.nodes SET ext_path = 'new/0000.txt' \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND ext_path = 'old/0000.txt'",
    )
    .bind(world.mount)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    std::fs::rename(world.host("old"), world.host("new")).unwrap();

    let report = world.scan().await;

    assert_eq!(report.moved, 1, "{report:?}");
    assert_eq!(report.created, 0, "{report:?}");
    assert_eq!(report.deleted, 0, "{report:?}");
    assert_eq!(world.row("new/0000.txt").await.unwrap().0, first);
    assert_eq!(world.row("new/0500.txt").await.unwrap().0, last);
    assert_eq!(
        world.events.of_type("dev.stube.files.folder.moved").len(),
        1
    );
    assert_eq!(world.events.of_type(FILE_MOVED).len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn scan_does_not_restore_an_unavailable_mount() {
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

    assert!(
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), world.mount, None)
            .await
            .is_err()
    );
    assert_eq!(world.state().await.0, "unavailable");
}

#[tokio::test(flavor = "multi_thread")]
async fn replaced_folder_with_a_moved_out_child_reconciles_both() {
    let world = World::new().await;
    world.write("docs/note.txt", b"note");
    world.scan().await;
    std::fs::rename(world.host("docs/note.txt"), world.host("note.txt")).unwrap();
    std::fs::remove_dir(world.host("docs")).unwrap();
    world.write("docs", b"replaced");

    world.scan().await;

    assert_eq!(world.row("docs").await.unwrap().1, "file");
    assert_eq!(world.row("note.txt").await.unwrap().1, "file");
    assert!(world.row("docs/note.txt").await.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn device_change_at_the_same_path_is_a_content_change() {
    let world = World::new().await;
    world.write("notes.txt", b"same bytes");
    world.scan().await;
    let before = world.row("notes.txt").await.unwrap();
    // The same path now resolves to another device with the same inode, size and mtime:
    // the row's bytes are stale even though every other field matches.
    {
        let mut tx = common::begin(world.db.db(), world.household).await;
        sqlx::query(
            "UPDATE m_files.nodes SET ext_dev = ext_dev + 1 \
             WHERE household_id = core.current_household() AND ext_path = 'notes.txt'",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let report = world.scan().await;

    assert_eq!(report.updated, 1, "{report:?}");
    assert_eq!(
        world.row("notes.txt").await.unwrap().7,
        before.7 + 1,
        "content_version"
    );
}

/// Attaches configured mount `config_id` as `name` below `parent`; returns its row.
async fn attach(
    ctx: &ModuleCtx,
    owner: &Principal,
    parent: Uuid,
    config_id: &str,
    name: &str,
) -> Uuid {
    stube_files::mounts::attach(
        ctx,
        owner,
        stube_files::mounts::AttachRequest {
            config_id: config_id.to_owned(),
            parent: format!("stube:files:folder:{parent}"),
            name: name.to_owned(),
        },
    )
    .await
    .unwrap()
    .id
    .rsplit(':')
    .next()
    .unwrap()
    .parse()
    .unwrap()
}

/// Someone moves the attached folder: the move holds the folder and then changes permissions.
#[tokio::test]
async fn a_scan_takes_its_folder_before_permissions() {
    let world = World::new().await;
    world.write("old.txt", b"stable");
    world.scan().await;
    std::fs::rename(world.host("old.txt"), world.host("new.txt")).unwrap();
    let mut other = common::begin(world.db.db(), world.household).await;
    sqlx::query(
        "SELECT FROM m_files.nodes \
          WHERE id = (SELECT folder_id FROM m_files.mounts WHERE id = $1) FOR UPDATE",
    )
    .bind(world.mount)
    .execute(other.conn())
    .await
    .unwrap();

    let scope = world.scope();
    let scan = stube_files::scan::scan_attachment(&world.ctx, &scope, world.mount, None);
    let other = async {
        loop {
            sqlx::query("SELECT pg_stat_clear_snapshot()")
                .execute(other.conn())
                .await
                .unwrap();
            let waits: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                  WHERE datname = current_database() \
                    AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(other.conn())
            .await
            .unwrap();
            if waits {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        sqlx::query("SELECT FROM core.authz_revisions FOR UPDATE")
            .execute(other.conn())
            .await
            .unwrap();
        other.commit().await.unwrap();
    };
    let met = async { tokio::join!(scan, other).0 };
    let report = tokio::time::timeout(std::time::Duration::from_secs(30), met)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(report.moved, 1, "{report:?}");
}
