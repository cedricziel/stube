//! Folders before the files in them, and stored contents by hash ("Lock order" in
//! `src/tree.rs`), also when one write changes a whole folder.
//!
//! Each test plays a write that holds the folder and then wants a file in it, whose ID is
//! older than the folder's, or that holds one content and then wants another one. PostgreSQL
//! would end one of the two with SQLSTATE 40P01 if the other write already had the second.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "failed fixture setup fails the test"
)]

pub mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{
    FakeJobs, FixedSettings, RecordedJobs, Storage, app, begin, call, context_with_services, home,
    household, linked_file, linked_folder, member, migrated,
};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use stube_db::testing::TestDb;
use stube_files::copy::{self, CopyPayload};
use stube_files::mounts;
use stube_files::purge::{self, PurgeRequest};
use stube_files::spaces;
use stube_files::subtree::{self, SyncRequest};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BlobHash, HouseholdId, ModuleCtx, Principal};
use uuid::Uuid;

struct World {
    db: TestDb,
    ctx: ModuleCtx,
    household: HouseholdId,
    alice: Principal,
    space: Uuid,
    /// In the home folder.
    trip: Uuid,
    /// In `trip`.
    days: Uuid,
    /// In `days`, and older than it.
    note: Uuid,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "A").await;
        let alice = member(db.db(), household, "member").await;
        let ctx = context_with_services(
            db.db(),
            Storage::unlimited(db.db()).handle(),
            Value::Null,
            Arc::new(FixedSettings::default()),
            Arc::new(FakeJobs::default()),
        );
        let (space, root) = home(&ctx, &alice).await;
        let mut tx = begin(db.db(), household).await;
        let note = linked_file(&mut tx, &alice, space, root, "note.md").await;
        let trip = linked_folder(&mut tx, &alice, space, root, "Trip").await;
        let days = linked_folder(&mut tx, &alice, space, trip, "Days").await;
        sqlx::query("UPDATE m_files.nodes SET parent_id = $2 WHERE id = $1")
            .bind(note)
            .bind(days)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert!(note < days);
        Self {
            db,
            ctx,
            household,
            alice,
            space,
            trip,
            days,
            note,
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.household, "files.test")
    }

    async fn begin(&self) -> HouseholdTx {
        begin(self.db.db(), self.household).await
    }

    async fn send(&self, method: Method, path: &str, body: Option<&str>) -> StatusCode {
        let app = app(&self.db, self.ctx.clone(), self.alice.clone(), "test");
        let path = format!("/api/files/v1/{path}");
        call(app, method, &path, "test", None, body).await.0
    }

    /// Puts `ids` in the trash, one after the other, 60 days ago.
    async fn trash(&self, ids: &[Uuid]) {
        for id in ids {
            let status = self
                .send(Method::DELETE, &format!("nodes/{id}"), None)
                .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let mut tx = self.begin().await;
        sqlx::query(
            "UPDATE m_files.nodes SET trashed_at = now() - interval '60 days' \
             WHERE trashed_at IS NOT NULL",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Runs `write` while another one holds `days` and, once `write` waits, takes `note`.
    /// Both must get what they want.
    async fn beside<T>(&self, write: impl Future<Output = T>) -> T {
        let mut other = self.begin().await;
        lock(&mut other, self.days).await.unwrap();
        let other = async {
            until(&mut other, WAITS_FOR_ME).await;
            lock(&mut other, self.note).await.unwrap();
            other.commit().await.unwrap();
        };
        both(write, other).await
    }

    async fn left(&self) -> i64 {
        let mut tx = self.begin().await;
        sqlx::query_scalar("SELECT count(*) FROM m_files.nodes WHERE id = ANY($1)")
            .bind([self.trip, self.days, self.note])
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

const WAITS_FOR_ME: &str = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
    WHERE datname = current_database() AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))";
/// Another transaction has its ID.
const ONE_MORE_WRITES: &str = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
    WHERE datname = current_database() AND pid <> pg_backend_pid() AND backend_xid IS NOT NULL)";

async fn lock(tx: &mut HouseholdTx, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT FROM m_files.nodes WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(tx.conn())
        .await
        .map(drop)
}

/// Returns once `state` is true.
async fn until(tx: &mut HouseholdTx, state: &'static str) {
    loop {
        sqlx::query("SELECT pg_stat_clear_snapshot()")
            .execute(tx.conn())
            .await
            .unwrap();
        let reached: bool = sqlx::query_scalar(state)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        if reached {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

async fn both<T>(write: impl Future<Output = T>, other: impl Future<Output = ()>) -> T {
    let met = async { tokio::join!(write, other).0 };
    tokio::time::timeout(Duration::from_secs(30), met)
        .await
        .expect("the two writes meet and end")
}

#[tokio::test]
async fn the_job_after_a_restore_takes_folders_first() {
    let world = World::new().await;
    // The job starts to lock once every older transaction has ended, so the other write has
    // to begin after the job.
    let mut older = world.begin().await;
    lock(&mut older, world.trip).await.unwrap();
    let request = SyncRequest::folder(world.trip);
    let scope = world.scope();
    let job = subtree::step(&world.ctx, &scope, &request, 500);
    let other = async {
        until(&mut older, ONE_MORE_WRITES).await;
        let mut other = world.begin().await;
        lock(&mut other, world.days).await.unwrap();
        older.commit().await.unwrap();
        until(&mut other, WAITS_FOR_ME).await;
        lock(&mut other, world.note).await.unwrap();
        other.commit().await.unwrap();
    };

    assert_eq!(both(job, other).await.unwrap(), None);
}

#[tokio::test]
async fn deleting_a_folder_for_good_takes_folders_first() {
    let world = World::new().await;
    // The note was in the trash before its folder, so it is also marked by itself.
    world.trash(&[world.note, world.trip]).await;

    let deleted = purge::delete_permanently(&world.ctx, &world.alice, world.trip);

    assert!(world.beside(deleted).await.unwrap().is_none());
    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn a_step_of_the_delete_job_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.trip]).await;
    let scope = world.scope();
    assert_eq!(purge::expire(&world.ctx, &scope).await.unwrap(), 1);

    let request = PurgeRequest::default();
    let step = purge::purge_step(&world.ctx, &scope, &request);

    assert!(world.beside(step).await.unwrap());
    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn emptying_the_trash_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.note, world.days]).await;

    let emptied = purge::empty(&world.ctx, &world.alice, world.space);

    world.beside(emptied).await.unwrap();
}

#[tokio::test]
async fn the_end_of_the_retention_takes_folders_first() {
    let world = World::new().await;
    world.trash(&[world.note, world.days]).await;

    let scope = world.scope();
    let expired = purge::expire(&world.ctx, &scope);

    assert_eq!(world.beside(expired).await.unwrap(), 2);
}

/// The note lies beside the folder it moves into.
#[tokio::test]
async fn a_move_takes_folders_first() {
    let world = World::new().await;
    let up = format!("nodes/{}", world.note);
    let into = |folder: Uuid| format!(r#"{{"parent":"stube:files:folder:{folder}"}}"#);
    let body = into(world.trip);
    assert_eq!(
        world.send(Method::PATCH, &up, Some(&body)).await,
        StatusCode::OK
    );

    let body = into(world.days);
    let moved = world.send(Method::PATCH, &up, Some(&body));

    assert_eq!(world.beside(moved).await, StatusCode::OK);
}

/// What a write takes when it changes permissions.
const PERMISSIONS: &str = "SELECT FROM core.authz_revisions FOR UPDATE";

/// Files whose contents another write wants too.
struct Contents {
    db: TestDb,
    storage: Storage,
    jobs: Arc<RecordedJobs>,
    ctx: ModuleCtx,
    household: HouseholdId,
    alice: Principal,
    root: Uuid,
}

impl Contents {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "A").await;
        // Only an admin may create a shared space.
        let alice = member(db.db(), household, "admin").await;
        let storage = Storage::unlimited(db.db());
        let jobs = Arc::new(RecordedJobs::default());
        let ctx = context_with_services(
            db.db(),
            storage.handle(),
            Value::Null,
            Arc::new(FixedSettings::default()),
            jobs.clone(),
        );
        let (_, root) = home(&ctx, &alice).await;
        Self {
            db,
            storage,
            jobs,
            ctx,
            household,
            alice,
            root,
        }
    }

    async fn send(&self, method: Method, path: &str, body: Value) -> Value {
        let app = app(&self.db, self.ctx.clone(), self.alice.clone(), "test");
        let path = format!("/api/files/v1/{path}");
        let body = (!body.is_null()).then(|| body.to_string());
        let (status, answer) = call(app, method, &path, "test", None, body.as_deref()).await;
        assert!(status.is_success(), "{path}: {status} {answer}");
        answer
    }

    async fn folder(&self, name: &str) -> Uuid {
        let body = json!({"parent": format!("stube:files:folder:{}", self.root), "name": name});
        uuid_of(&self.send(Method::POST, "folders", body).await)
    }

    async fn create(&self, parent: Uuid, name: &str, text: &str) -> Uuid {
        let hash = self
            .storage
            .upload(&self.alice, text.as_bytes(), None)
            .await;
        let body = json!({"parent": format!("stube:files:folder:{parent}"), "name": name,
            "blob": hash.to_string()});
        uuid_of(&self.send(Method::POST, "files", body).await)
    }

    /// A shared space and its root folder.
    async fn shared_space(&self) -> (Uuid, Uuid) {
        let body = json!({"name": "Family", "audience": "members", "role": "editor"});
        let space = self.send(Method::POST, "spaces", body).await;
        let root = space["root"].as_str().unwrap().rsplit(':').next().unwrap();
        (
            space["id"]
                .as_str()
                .unwrap()
                .rsplit(':')
                .next()
                .unwrap()
                .parse()
                .unwrap(),
            root.parse().unwrap(),
        )
    }

    async fn save(&self, file: Uuid, text: &str) {
        let hash = self
            .storage
            .upload(&self.alice, text.as_bytes(), None)
            .await;
        let body = json!({"blob": hash.to_string()});
        self.send(Method::PUT, &format!("files/{file}/content"), body)
            .await;
    }

    async fn copy(&self, folder: Uuid) {
        let body = json!({"parent": format!("stube:files:folder:{}", self.root), "name": "Again"});
        self.send(Method::POST, &format!("nodes/{folder}/copy"), body)
            .await;
    }

    /// Moves or copies `from` over `to`, as an editor that saves through `WebDAV` does.
    async fn over(&self, method: &[u8], from: &str, to: &str) {
        let target = format!("http://files.test/dav/files/home/{to}");
        let (status, ..) = common::send(
            app(&self.db, self.ctx.clone(), self.alice.clone(), "test"),
            Method::from_bytes(method).unwrap(),
            &format!("/dav/files/home/{from}"),
            "test",
            &[("host", "files.test"), ("destination", &target)],
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    /// Copies `folder`, which is too large for one request, and answers the job for the rest.
    async fn queued_copy(&self, folder: Uuid) -> (TxScope, CopyPayload) {
        self.copy(folder).await;
        let queued = self.jobs.of_kind("files.copy-tree");
        let payload = serde_json::from_str(&queued[0].payload).unwrap();
        let scope = TxScope::for_job(self.household, "files.copy-tree");
        (scope, payload)
    }

    /// Puts more folders into "Trip" than one step copies. The API takes only IDs of version 7.
    async fn fill_trip(&self) {
        self.execute(
            "INSERT INTO m_files.nodes SELECT (jsonb_populate_record(n, jsonb_build_object( \
               'id', overlay(gen_random_uuid()::text PLACING '7' FROM 15 FOR 1), 'parent_id', n.id, 'name', 'Day ' || g, \
               'name_key', 'day ' || g))).* \
             FROM m_files.nodes n, generate_series(1, 500) g WHERE n.name = 'Trip'",
        )
        .await;
        self.execute(
            "INSERT INTO core.authz_tuples SELECT (jsonb_populate_record(t, jsonb_build_object( \
               'id', gen_random_uuid(), 'object_id', day.id, 'subject_id', day.parent_id))).* \
             FROM core.authz_tuples t \
             JOIN m_files.nodes trip ON trip.id = t.object_id AND trip.name = 'Trip' \
             JOIN m_files.nodes day ON day.parent_id = trip.id AND day.name LIKE 'Day %'",
        )
        .await;
    }

    /// The oldest and the newest folder with this name.
    async fn named(&self, name: &str) -> (Uuid, Uuid) {
        let mut tx = begin(self.db.db(), self.household).await;
        let found: Vec<Uuid> =
            sqlx::query_scalar("SELECT id FROM m_files.nodes WHERE name = $1 ORDER BY created_at")
                .bind(name)
                .fetch_all(tx.conn())
                .await
                .unwrap();
        (*found.first().unwrap(), *found.last().unwrap())
    }

    /// Runs `write` while another one holds `folder` and, once `write` waits, takes `wanted`.
    /// Both must get what they want.
    async fn beside_folder<T>(
        &self,
        folder: Uuid,
        wanted: &'static str,
        write: impl Future<Output = T>,
    ) -> T {
        let mut other = begin(self.db.db(), self.household).await;
        lock(&mut other, folder).await.unwrap();
        let other = async {
            until(&mut other, WAITS_FOR_ME).await;
            sqlx::query(wanted).execute(other.conn()).await.unwrap();
            other.commit().await.unwrap();
        };
        both(write, other).await
    }

    async fn execute(&self, statement: &'static str) {
        let mut tx = begin(self.db.db(), self.household).await;
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// How many files and folders, permissions and references to contents there are.
    async fn kept(&self) -> (i64, i64, i64) {
        let mut tx = begin(self.db.db(), self.household).await;
        sqlx::query_as(
            "SELECT (SELECT count(*) FROM m_files.nodes), \
               (SELECT count(*) FROM core.authz_tuples WHERE object_type LIKE 'files/%'), \
               (SELECT count(*) FROM core.blob_refs)",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    async fn delete_for_good(&self, folder: Uuid) {
        let path = format!("nodes/{folder}");
        self.send(Method::DELETE, &path, Value::Null).await;
        let left = purge::delete_permanently(&self.ctx, &self.alice, folder);
        assert!(left.await.unwrap().is_none());
    }

    /// Runs `write` while another one holds the content `held` and, once `write` waits, takes
    /// `wanted`, which comes later in the order. Both must get what they want.
    async fn beside<T>(&self, held: &str, wanted: &str, write: impl Future<Output = T>) -> T {
        assert!(hash(held) < hash(wanted));
        let mut other = begin(self.db.db(), self.household).await;
        assert_eq!(lock_content(&mut other, held).await.unwrap(), 1);
        let other = async {
            until(&mut other, WAITS_FOR_ME).await;
            assert_eq!(lock_content(&mut other, wanted).await.unwrap(), 1);
            other.commit().await.unwrap();
        };
        both(write, other).await
    }
}

fn uuid_of(item: &Value) -> Uuid {
    let id = item["id"].as_str().unwrap();
    id.rsplit(':').next().unwrap().parse().unwrap()
}

fn hash(text: &str) -> BlobHash {
    BlobHash::from_bytes(*blake3::hash(text.as_bytes()).as_bytes())
}

/// Three texts that begin with `text`, in the order of their hashes.
fn texts(text: &str) -> [String; 3] {
    let mut texts = [1, 2, 3].map(|n| format!("{text} {n}"));
    texts.sort_by_key(|text| *hash(text).as_bytes());
    texts
}

async fn lock_content(tx: &mut HouseholdTx, text: &str) -> Result<u64, sqlx::Error> {
    sqlx::query("SELECT FROM core.blobs WHERE hash = $1 FOR UPDATE")
        .bind(hash(text).as_bytes().as_slice())
        .execute(tx.conn())
        .await
        .map(|locked| locked.rows_affected())
}

#[tokio::test]
async fn a_save_takes_its_contents_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let note = world.create(world.root, "List.md", &low).await;
    world.create(world.root, "Other.md", &high).await;

    world.beside(&low, &high, world.save(note, &high)).await;
}

/// Outside a notebook a file keeps one earlier save, which the next one replaces.
#[tokio::test]
async fn a_save_also_takes_the_earlier_one_in_order() {
    let world = Contents::new().await;
    let [low, middle, high] = texts("Shoes");
    let list = world.create(world.root, "List.txt", &low).await;
    world.save(list, &middle).await;

    let upload = world.storage.upload(&world.alice, high.as_bytes(), None);
    assert_eq!(upload.await, hash(&high));
    world.beside(&low, &high, world.save(list, &high)).await;
}

#[tokio::test]
async fn a_copied_folder_takes_its_contents_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let folder = world.folder("Trip").await;
    world.create(folder, "1.md", &high).await;
    world.create(folder, "2.md", &low).await;

    world.beside(&low, &high, world.copy(folder)).await;
}

/// A large folder is copied by a job, which holds the contents of one batch at a time.
#[tokio::test]
async fn the_job_that_copies_a_folder_takes_the_contents_of_a_batch_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let folder = world.folder("Trip").await;
    world.create(folder, "1.md", &high).await;
    world.create(folder, "2.md", &low).await;
    world.fill_trip().await;
    let (scope, payload) = world.queued_copy(folder).await;

    let step = copy::step(&world.ctx, &scope, &payload);
    let done = world.beside(&low, &high, step).await;

    assert!(!done.unwrap(), "some folders are left for the next batch");
}

/// The job writes into two folders of the copy, and someone moves the second one.
#[tokio::test]
async fn the_job_that_copies_a_folder_takes_folders_before_permissions() {
    let world = Contents::new().await;
    let trip = world.folder("Trip").await;
    world.fill_trip().await;
    // The second step copies what is left in "Trip" first, and then the file in "Day 1".
    world.create(trip, "Late.md", "Shoes").await;
    let (day, _) = world.named("Day 1").await;
    world.create(day, "List.md", "Boots").await;
    let (scope, payload) = world.queued_copy(trip).await;
    assert!(!copy::step(&world.ctx, &scope, &payload).await.unwrap());
    let (_, copied) = world.named("Day 1").await;
    assert_ne!(copied, day);

    let step = copy::step(&world.ctx, &scope, &payload);
    let done = world.beside_folder(copied, PERMISSIONS, step).await;

    assert!(!done.unwrap());
}

/// Someone moves the attached folder while its last entries go.
#[tokio::test]
async fn removing_an_attached_folder_takes_folders_before_permissions() {
    let world = Contents::new().await;
    let folder = world.folder("Server").await;
    let mount = Uuid::now_v7();
    let mut tx = begin(world.db.db(), world.household).await;
    sqlx::query(
        "WITH mount AS (INSERT INTO m_files.mounts \
           (household_id, id, config_id, folder_id, state, created_by) \
           VALUES (core.current_household(), $1, 'fixture', $2, 'detaching', $1)) \
         UPDATE m_files.nodes SET origin = 'external', mount_id = $1, ext_path = '' WHERE id = $2",
    )
    .bind(mount)
    .bind(folder)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let scope = TxScope::for_job(world.household, "files.mount-detach");
    let step = mounts::detach_step(&world.ctx, &scope, mount);
    let done = world.beside_folder(folder, PERMISSIONS, step).await;

    assert!(!done.unwrap());
}

/// Someone creates a file in the space, which refers to the space after it locked the folder.
#[tokio::test]
async fn deleting_a_space_takes_its_folder_first() {
    for wanted in [PERMISSIONS, "SELECT FROM m_files.spaces FOR KEY SHARE"] {
        let world = Contents::new().await;
        let (space, root) = world.shared_space().await;

        let deleted = spaces::delete_space(&world.ctx, &world.alice, space);
        world.beside_folder(root, wanted, deleted).await.unwrap();
    }
}

#[tokio::test]
async fn renaming_a_space_takes_its_folder_first() {
    let world = Contents::new().await;
    let (space, root) = world.shared_space().await;

    let request = serde_json::from_value(json!({"name": "Holidays"})).unwrap();
    let renamed = spaces::rename(&world.ctx, &world.alice, space, request);
    let wanted = "SELECT FROM m_files.spaces FOR UPDATE";
    let renamed = world.beside_folder(root, wanted, renamed).await;

    assert_eq!(renamed.unwrap().name.as_deref(), Some("Holidays"));
}

#[tokio::test]
async fn a_file_moved_over_a_note_takes_all_contents_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    world.create(world.root, "List.md", &high).await;
    let new = world.create(world.root, "new.txt", &low).await;
    world.save(new, "Boots").await;

    let moved = world.over(b"MOVE", "new.txt", "List.md");
    world.beside(&low, &high, moved).await;
}

#[tokio::test]
async fn a_note_copied_over_a_note_takes_all_contents_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    world.create(world.root, "List.md", &low).await;
    world.create(world.root, "New.md", &high).await;

    let copied = world.over(b"COPY", "New.md", "List.md");
    world.beside(&low, &high, copied).await;
}

/// The earlier save of a file stays behind when the file moves to a shared space.
#[tokio::test]
async fn a_move_to_another_space_takes_permissions_before_contents() {
    let world = Contents::new().await;
    let list = world.create(world.root, "List.txt", "Shoes").await;
    world.save(list, "Boots").await;
    let body = json!({"name": "Family", "audience": "members", "role": "editor"});
    let family = world.send(Method::POST, "spaces", body).await;
    let mut other = begin(world.db.db(), world.household).await;
    sqlx::query("SELECT FROM core.authz_revisions FOR UPDATE")
        .execute(other.conn())
        .await
        .unwrap();

    let path = format!("nodes/{list}");
    let moved = world.send(Method::PATCH, &path, json!({"parent": family["root"]}));
    let other = async {
        until(&mut other, WAITS_FOR_ME).await;
        assert_eq!(lock_content(&mut other, "Shoes").await.unwrap(), 1);
        other.commit().await.unwrap();
    };
    both(moved, other).await;
}

#[tokio::test]
async fn the_earlier_saves_of_a_member_who_left_go_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let first = world.create(world.root, "First.txt", &high).await;
    world.save(first, "Boots").await;
    let second = world.create(world.root, "Second.txt", &low).await;
    world.save(second, "Socks").await;
    let mut tx = world.db.db().instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id = $1")
        .bind(world.alice.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let before = world.kept().await;

    let scope = TxScope::for_job(world.household, "files.trash-retention");
    let expired = purge::expire(&world.ctx, &scope);
    world.beside(&low, &high, expired).await.unwrap();

    let after = world.kept().await;
    assert_eq!(after, (before.0, before.1, before.2 - 2));
}

#[tokio::test]
async fn deleting_files_for_good_takes_their_contents_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let folder = world.folder("Trip").await;
    world.create(folder, "First.md", &high).await;
    world.create(folder, "Second.md", &low).await;

    let deleted = world.delete_for_good(folder);
    world.beside(&low, &high, deleted).await;
}

/// The permissions go first, and come back when a later step fails.
#[tokio::test]
async fn a_failed_delete_for_good_changes_nothing() {
    let world = Contents::new().await;
    let folder = world.folder("Trip").await;
    let first = world.create(folder, "First.md", "Shoes").await;
    world.save(first, "Boots").await;
    world.create(folder, "Second.md", "Socks").await;
    let path = format!("nodes/{folder}");
    world.send(Method::DELETE, &path, Value::Null).await;
    let before = world.kept().await;
    world
        .execute(
            "CREATE FUNCTION m_files.refuse() RETURNS trigger LANGUAGE plpgsql \
             AS $$ BEGIN RAISE 'refused'; END $$",
        )
        .await;
    world
        .execute(
            "CREATE TRIGGER refuse BEFORE DELETE ON m_files.nodes \
             FOR EACH ROW EXECUTE FUNCTION m_files.refuse()",
        )
        .await;

    let deleted = purge::delete_permanently(&world.ctx, &world.alice, folder).await;

    assert!(deleted.is_err());
    assert_eq!(world.kept().await, before);

    world.execute("DROP TRIGGER refuse ON m_files.nodes").await;
    let deleted = purge::delete_permanently(&world.ctx, &world.alice, folder).await;
    assert!(deleted.unwrap().is_none());
    let (nodes, tuples, refs) = world.kept().await;
    assert_eq!((nodes, refs), (before.0 - 3, 0));
    assert!(tuples < before.1);
}

/// The note's version is locked with its content, not after it.
#[tokio::test]
async fn deleting_a_note_for_good_takes_its_versions_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("Shoes");
    let folder = world.folder("Trip").await;
    let note = world.create(folder, "List.md", &low).await;
    world.save(note, &high).await;

    let deleted = world.delete_for_good(folder);
    world.beside(&low, &high, deleted).await;
}

#[tokio::test]
async fn a_rename_takes_the_contents_of_its_notes_in_order() {
    let world = Contents::new().await;
    let [low, high, _] = texts("[[List]]");
    let book = world.folder("Notes").await;
    let list = world.create(book, "List.md", "Shoes").await;
    world.create(book, "First.md", &high).await;
    world.create(book, "Second.md", &low).await;
    let body = json!({"folder": format!("stube:files:folder:{book}")});
    world.send(Method::POST, "notebooks", body).await;

    let path = format!("files/{list}/note-rename");
    let rename = world.send(Method::POST, &path, json!({"name": "Shoes"}));
    let renamed = world.beside(&low, &high, rename).await;
    assert_eq!(renamed["changed"], 2, "{renamed}");
}
