//! Opening the content of a mounted file (files tasks 24.1 and 24.2): only the file the
//! scan recorded, only while its mount is there and offered, and what changed is scanned.

#![expect(clippy::unwrap_used, reason = "fixtures fail the test by panicking")]

pub mod common;

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;

use common::{FakeBlobs, RecordedJobs, context_with_recorders, home, household, member, migrated};
use http::StatusCode;
use stube_db::testing::TestDb;
use stube_files::external;
use stube_sdk::scope::TxScope;
use stube_sdk::{HouseholdId, ModuleCtx, Problem};
use tempfile::TempDir;
use uuid::Uuid;

const SCAN: &str = "files.mount-scan";

struct World {
    db: TestDb,
    household: HouseholdId,
    ctx: ModuleCtx,
    jobs: Arc<RecordedJobs>,
    mount: Uuid,
    path: PathBuf,
    _dir: TempDir,
}

impl World {
    /// `media` with `album/song.txt`, attached and scanned.
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "Home").await;
        let owner = member(db.db(), household, "owner").await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().canonicalize().unwrap().join("media");
        std::fs::create_dir_all(path.join("album")).unwrap();
        std::fs::write(path.join("album/song.txt"), b"song").unwrap();
        let section = serde_json::json!({"external_mounts": {"media": {
            "path": path, "read_only": true, "households": [household.uuid()], "watch": false,
        }}});
        let (ctx, _, jobs) =
            context_with_recorders(db.db(), Arc::new(FakeBlobs::default()), section);
        let (_, root) = home(&ctx, &owner).await;
        let request = stube_files::mounts::AttachRequest {
            config_id: "media".to_owned(),
            parent: format!("stube:files:folder:{root}"),
            name: "Media".to_owned(),
        };
        let mount = stube_files::mounts::attach(&ctx, &owner, request)
            .await
            .unwrap()
            .id
            .parse::<stube_sdk::GlobalId>()
            .unwrap()
            .uuid();
        let world = Self {
            db,
            household,
            ctx,
            jobs,
            mount,
            path,
            _dir: dir,
        };
        stube_files::scan::scan_attachment(&world.ctx, &world.scope(), mount, None)
            .await
            .unwrap();
        world
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, SCAN)
    }

    async fn node(&self, rel: &str) -> Uuid {
        let mut tx = common::begin(self.db.db(), self.household).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_files.nodes WHERE mount_id = $1 AND ext_path = $2",
        )
        .bind(self.mount)
        .bind(rel)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        id
    }

    async fn read(&self, node: Uuid) -> Result<String, Problem> {
        let mut opened = external::open(&self.ctx, &self.scope(), node).await?;
        let mut text = String::new();
        opened.file.read_to_string(&mut text).unwrap();
        Ok(text)
    }

    /// The scans of one folder asked for since `before`.
    fn scans(&self, before: usize) -> Vec<String> {
        self.jobs.of_kind(SCAN)[before..]
            .iter()
            .map(|request| request.dedup_key.clone().unwrap())
            .collect()
    }
}

fn unavailable(problem: &Problem) {
    assert_eq!(problem.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(problem.type_uri().ends_with("mount-unavailable"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scanned_file_is_read_and_a_changed_one_is_read_as_it_is_now() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let before = world.jobs.of_kind(SCAN).len();
    assert_eq!(world.read(song).await.unwrap(), "song");
    assert_eq!(world.scans(before), Vec::<String>::new());

    std::fs::write(world.path.join("album/song.txt"), b"longer song").unwrap();
    assert_eq!(world.read(song).await.unwrap(), "longer song");
    assert_eq!(
        world.scans(before),
        [format!("scan:{}:dir:album", world.mount)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn replaced_inode_returns_not_found_and_queues_rescan() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let before = world.jobs.of_kind(SCAN).len();
    std::fs::write(world.path.join("new"), b"other").unwrap();
    std::fs::rename(world.path.join("new"), world.path.join("album/song.txt")).unwrap();

    let problem = world.read(song).await.unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        world.scans(before),
        [format!("scan:{}:dir:album", world.mount)]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_swapped_for_a_link_reads_nothing_outside() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let outside = world.path.with_file_name("outside");
    std::fs::rename(world.path.join("album"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, world.path.join("album")).unwrap();

    let problem = world.read(song).await.unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disk_that_is_away_is_unavailable_before_any_scan_noticed() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let gone = world.path.with_file_name("gone");
    std::fs::rename(&world.path, &gone).unwrap();
    unavailable(&world.read(song).await.unwrap_err());

    // An unmounted disk leaves its empty mount point.
    std::fs::create_dir(&world.path).unwrap();
    unavailable(&world.read(song).await.unwrap_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mount_without_a_recorded_root_is_unavailable() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let mut tx = common::begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.mounts SET root_dev = NULL, root_ino = NULL WHERE id = $1")
        .bind(world.mount)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    unavailable(&world.read(song).await.unwrap_err());
}

/// The answer can change while the server runs, for example by a bind mount.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_overlaps_the_servers_own_is_not_opened() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    world.read(song).await.unwrap();
    std::fs::create_dir(world.path.join(common::SERVER_FOLDER)).unwrap();

    unavailable(&world.read(song).await.unwrap_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn another_household_opens_nothing() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    let other = household(world.db.db(), "Other").await;

    let problem = external::open(&world.ctx, &TxScope::for_job(other, SCAN), song)
        .await
        .unwrap_err();

    assert_eq!(problem.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_no_longer_offered_is_unavailable() {
    let world = World::new().await;
    let song = world.node("album/song.txt").await;
    // The same database under settings that offer the folder to nobody.
    let section = serde_json::json!({"external_mounts": {"media": {
        "path": world.path, "read_only": true, "households": [],
    }}});
    let (ctx, _, _) =
        context_with_recorders(world.db.db(), Arc::new(FakeBlobs::default()), section);

    unavailable(
        &external::open(&ctx, &world.scope(), song)
            .await
            .unwrap_err(),
    );
}
