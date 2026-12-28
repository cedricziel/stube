//! Events and the snapshot source (files tasks 12.1 to 12.3, design D10): every mutating
//! transaction publishes one event per changed node, trashing a folder publishes a verb for
//! each file below it, and subscribers declaring `backfill` receive the live files first.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

pub mod common;

use std::sync::Arc;

use common::{
    RecordedEvents, RecordedJobs, Storage, account_of, app, begin, context_with_recorders,
    household, member, migrated, send, space,
};
use http::{Method, StatusCode};
use serde_json::Value;
use stube_db::testing::TestDb;
use stube_files::events::{
    FILE_CREATED, FILE_MOVED, FILE_RESTORED, FILE_TRASHED, FOLDER_CREATED, FOLDER_MOVED,
    FOLDER_UPDATED, event_types,
};
use stube_files::place_recovery::announce;
use stube_files::snapshot::FilesSnapshot;
use stube_files::subtree::{self, SyncRequest};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::ErrorCode;
use stube_sdk::scope::TxScope;
use stube_sdk::snapshot::SnapshotSource;
use stube_sdk::{BlobHash, HouseholdId, ModuleCtx, Principal, SyncState};
use uuid::Uuid;

/// The bearer token every test app accepts.
const TOKEN: &str = "test-token";

/// The path of the create route.
const FILES: &str = "/api/files/v1/files";

/// The path of the folder route.
const FOLDERS: &str = "/api/files/v1/folders";

/// [`announce`], asked again while other tests on the server hold older transactions open.
async fn announce_settled(ctx: &ModuleCtx, tx: &mut stube_sdk::HouseholdTx, file: Uuid) {
    let mut told = announce(ctx, tx, file).await;
    while told == Err(ErrorCode::NOT_SETTLED) {
        told = announce(ctx, tx, file).await;
    }
    told.unwrap();
}

/// A household with a space root `alice` owns, a recording event and job service, and the
/// real blob store the upload route claims against.
struct World {
    db: TestDb,
    storage: Storage,
    household: HouseholdId,
    alice: Principal,
    space: Uuid,
    root: Uuid,
    ctx: ModuleCtx,
    events: Arc<RecordedEvents>,
    jobs: Arc<RecordedJobs>,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let household = household(db.db(), "A").await;
        let alice = member(db.db(), household, "owner").await;
        let storage = Storage::unlimited(db.db());
        let (ctx, events, jobs) = context_with_recorders(db.db(), storage.handle(), Value::Null);
        let mut tx = begin(db.db(), household).await;
        let (space, root) = space(&mut tx).await;
        common::grant(
            &mut tx,
            &alice,
            vec![(folder_object(root), "owner", account_of(&alice))],
        )
        .await;
        tx.commit().await.unwrap();
        Self {
            db,
            storage,
            household,
            alice,
            space,
            root,
            ctx,
            events,
            jobs,
        }
    }

    fn app(&self, principal: &Principal) -> axum::Router {
        app(&self.db, self.ctx.clone(), principal.clone(), TOKEN)
    }

    /// Creates `name` from a fresh upload and answers its UUID.
    async fn upload(&self, name: &str, bytes: &[u8]) -> Uuid {
        let hash = self.storage.upload(&self.alice, bytes, None).await;
        self.upload_with(name, &hash, self.root).await
    }

    /// Creates `name` below `parent` from the already uploaded `hash`.
    async fn upload_with(&self, name: &str, hash: &BlobHash, parent: Uuid) -> Uuid {
        let body = serde_json::json!({
            "parent": format!("stube:files:folder:{parent}"),
            "name": name,
            "blob": hash.to_string(),
        })
        .to_string();
        let (status, _, response) = send(
            self.app(&self.alice),
            Method::POST,
            FILES,
            TOKEN,
            &[("content-type", "application/json")],
            Some(body.as_bytes()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&response)
        );
        let item: Value = serde_json::from_slice(&response).unwrap();
        uuid_of(item["id"].as_str().unwrap())
    }

    /// Creates an empty folder `name` below `parent` and answers its UUID.
    async fn folder(&self, parent: Uuid, name: &str) -> Uuid {
        let body = serde_json::json!({
            "parent": format!("stube:files:folder:{parent}"),
            "name": name,
        })
        .to_string();
        let (status, _, response) = send(
            self.app(&self.alice),
            Method::POST,
            FOLDERS,
            TOKEN,
            &[("content-type", "application/json")],
            Some(body.as_bytes()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "{}",
            String::from_utf8_lossy(&response)
        );
        let item: Value = serde_json::from_slice(&response).unwrap();
        uuid_of(item["id"].as_str().unwrap())
    }

    /// A shared space `name` whose root `alice` owns.
    async fn shared_space(&self, name: &str) -> (Uuid, Uuid) {
        let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(self.db.db(), self.household).await;
        sqlx::query(
            "INSERT INTO m_files.spaces \
               (household_id, id, kind, name, name_key, root_id) \
             VALUES (core.current_household(), $1, 'shared', $2, $3, $4)",
        )
        .bind(space)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .bind(root)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes \
               (household_id, id, kind, space_id, name, name_key, origin) \
             VALUES (core.current_household(), $1, 'folder', $2, $3, $4, 'managed')",
        )
        .bind(root)
        .bind(space)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .execute(tx.conn())
        .await
        .unwrap();
        common::grant(
            &mut tx,
            &self.alice,
            vec![(folder_object(root), "owner", account_of(&self.alice))],
        )
        .await;
        tx.commit().await.unwrap();
        (space, root)
    }

    /// Renames or moves `id`.
    async fn patch(&self, id: Uuid, change: Value) {
        let (status, _, response) = send(
            self.app(&self.alice),
            Method::PATCH,
            &format!("/api/files/v1/nodes/{id}"),
            TOKEN,
            &[("content-type", "application/json")],
            Some(change.to_string().as_bytes()),
        )
        .await;
        let text = String::from_utf8_lossy(&response);
        assert_eq!(status, StatusCode::OK, "{text}");
    }

    async fn trash(&self, id: Uuid) {
        let (status, _, response) = send(
            self.app(&self.alice),
            Method::DELETE,
            &format!("/api/files/v1/nodes/{id}"),
            TOKEN,
            &[],
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "{}",
            String::from_utf8_lossy(&response)
        );
    }

    async fn restore(&self, id: Uuid) {
        let (status, _, response) = send(
            self.app(&self.alice),
            Method::POST,
            &format!("/api/files/v1/trash/{id}/restore"),
            TOKEN,
            &[("content-type", "application/json")],
            Some(b"{}"),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "{}",
            String::from_utf8_lossy(&response)
        );
    }

    /// Runs one `files.subtree-sync` batch at `limit` files, as the job loop does.
    async fn sync_step(&self, request: &SyncRequest, limit: usize) -> Option<Uuid> {
        let scope = TxScope::for_job(self.household, "files.test");
        subtree::step(&self.ctx, &scope, request, limit)
            .await
            .unwrap()
    }

    /// The events of `type_`.
    fn of_type(&self, type_: &str) -> Vec<stube_sdk::events::NewEvent> {
        self.events.of_type(type_)
    }

    /// The `data` of each event of `type_`, parsed.
    fn data(&self, type_: &str) -> Vec<Value> {
        self.of_type(type_)
            .iter()
            .map(|event| serde_json::from_str(&event.data).unwrap())
            .collect()
    }

    /// Runs the place recovery over every snapshot record, as the backfill does, and returns
    /// what it published.
    async fn recover_places(&self) -> Vec<stube_sdk::events::NewEvent> {
        let before = self.events.published().len();
        let records = self.snapshot().await;
        let mut tx = begin(self.db.db(), self.household).await;
        for (subject, _) in records {
            announce_settled(&self.ctx, &mut tx, uuid_of(&subject)).await;
        }
        tx.commit().await.unwrap();
        self.events.published().split_off(before)
    }

    /// Every node with all its columns.
    async fn nodes(&self) -> Vec<Value> {
        let mut tx = begin(self.db.db(), self.household).await;
        sqlx::query_scalar("SELECT to_jsonb(n) FROM m_files.nodes n ORDER BY id")
            .fetch_all(tx.conn())
            .await
            .unwrap()
    }

    /// Every snapshot record, paged as the backfill job pages.
    async fn snapshot(&self) -> Vec<(String, Value)> {
        let mut tx = begin(self.db.db(), self.household).await;
        let mut records = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let page = FilesSnapshot
                .page(&self.ctx, &mut tx, after.as_deref(), 500)
                .await
                .unwrap();
            for record in page.records {
                records.push((record.subject.to_string(), record.data));
            }
            match page.next {
                Some(next) => after = Some(next),
                None => break,
            }
        }
        tx.commit().await.unwrap();
        records
    }
}

fn folder_object(id: Uuid) -> stube_sdk::authz::ObjectRef {
    stube_sdk::authz::ObjectRef::new("files/folder", id)
}

fn uuid_of(gid: &str) -> Uuid {
    gid.rsplit(':').next().unwrap().parse().unwrap()
}

#[test]
fn file_event_types_are_not_client_visible() {
    let types = event_types();
    let declared: Vec<&str> = types.iter().map(|ty| ty.type_.as_str()).collect();
    for expected in [
        "dev.stube.files.file.created",
        "dev.stube.files.file.updated",
        "dev.stube.files.file.moved",
        "dev.stube.files.file.trashed",
        "dev.stube.files.file.restored",
        "dev.stube.files.file.deleted",
        "dev.stube.files.folder.created",
        "dev.stube.files.folder.updated",
        "dev.stube.files.folder.moved",
        "dev.stube.files.folder.trashed",
        "dev.stube.files.folder.restored",
        "dev.stube.files.folder.deleted",
        "dev.stube.files.mount.created",
        "dev.stube.files.mount.updated",
        "dev.stube.files.mount.deleted",
    ] {
        assert!(declared.contains(&expected), "{expected} is not declared");
    }
    for ty in &types {
        assert!(
            !ty.client_visible,
            "{} carries full paths and must stay server-only",
            ty.type_
        );
        assert_eq!(ty.read_permission, None, "{}", ty.type_);
    }
}

#[tokio::test]
async fn upload_publishes_one_created_event_with_blake3() {
    let world = World::new().await;
    let hash = world.storage.upload(&world.alice, b"hello", None).await;

    let id = world.upload_with("notes.txt", &hash, world.root).await;

    let created = world.of_type(FILE_CREATED);
    assert_eq!(created.len(), 1, "{:?}", world.events.published());
    assert_eq!(
        created[0].subject.to_string(),
        format!("stube:files:file:{id}")
    );
    let data = world.data(FILE_CREATED).remove(0);
    assert_eq!(data["id"], format!("stube:files:file:{id}"));
    assert_eq!(data["name"], "notes.txt");
    assert_eq!(data["path"], "notes.txt");
    assert_eq!(data["origin"], "managed");
    assert_eq!(data["blake3"], hash.to_string());
    assert_eq!(data["media_type"], "text/plain");
    assert_eq!(data["size"], 5);
    assert_eq!(data["live"], true);
    assert_eq!(data["space"], world.space.to_string());
    assert_eq!(data["parent"], format!("stube:files:folder:{}", world.root));
    assert!(data["content_version"].as_i64().unwrap() >= 1);

    // The event names its space's collection with the state *after* the change (D10).
    let event = created[0].clone();
    let collection = event
        .collection
        .clone()
        .expect("a request names a collection");
    assert_eq!(collection, format!("files/folder:{}", world.root));
    let state = event.collection_state.clone().expect("and its state");
    let mut tx = begin(world.db.db(), world.household).await;
    let set = world
        .ctx
        .changes()
        .unwrap()
        .since(
            &mut tx,
            &world.alice,
            &collection,
            &SyncState::new(state),
            500,
            &stube_files::changes::FilesChangeFilter::new(world.ctx.authz().unwrap()),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(
        set.created.is_empty() && set.updated.is_empty() && set.destroyed.is_empty(),
        "the state covers the upload: {set:?}"
    );
}

#[tokio::test]
async fn failed_move_publishes_nothing() {
    let world = World::new().await;
    world.upload("taken.txt", b"first").await;
    let other = world.upload("other.txt", b"second").await;
    let before = world.events.published().len();

    let body = serde_json::json!({ "name": "taken.txt" }).to_string();
    let (status, _, _) = send(
        world.app(&world.alice),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{other}"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.as_bytes()),
    )
    .await;

    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(world.events.published().len(), before);
    assert_eq!(world.of_type(FILE_MOVED).len(), 0);
    assert_eq!(world.of_type(FILE_CREATED).len(), 2);
}

#[tokio::test]
async fn rename_publishes_updated_with_name_change() {
    let world = World::new().await;
    let id = world.upload("old.txt", b"x").await;

    let body = serde_json::json!({ "name": "new.txt" }).to_string();
    let (status, _, _) = send(
        world.app(&world.alice),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.as_bytes()),
    )
    .await;

    assert_eq!(status, StatusCode::OK);
    let updated = world.data(stube_files::events::FILE_UPDATED);
    assert_eq!(updated.len(), 1, "{:?}", world.events.published());
    assert_eq!(updated[0]["name"], "new.txt");
    assert_eq!(updated[0]["path"], "new.txt");
    assert_eq!(updated[0]["changed"], serde_json::json!(["name"]));
    assert_eq!(updated[0]["old_path"], "old.txt");
}

fn folder_id(id: Uuid) -> String {
    format!("stube:files:folder:{id}")
}

#[tokio::test]
async fn folder_move_event_carries_old_path_and_old_parent() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let trip = world.folder(photos, "2026").await;
    let phone = world.folder(photos, "Pixel 9").await;

    world
        .patch(
            trip,
            serde_json::json!({ "parent": folder_id(phone), "name": "Trip" }),
        )
        .await;

    let moved = world.data(FOLDER_MOVED);
    assert_eq!(moved.len(), 1, "{:?}", world.events.published());
    assert_eq!(moved[0]["path"], "Photos/Pixel 9/Trip");
    assert_eq!(moved[0]["old_path"], "Photos/2026");
    assert_eq!(moved[0]["old_parent"], folder_id(photos));
}

#[tokio::test]
async fn folder_rename_event_carries_old_path() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let trips = world.folder(photos, "Trips").await;

    world
        .patch(trips, serde_json::json!({ "name": "Travel" }))
        .await;

    let updated = world.data(FOLDER_UPDATED);
    assert_eq!(updated.len(), 1, "{:?}", world.events.published());
    assert_eq!(updated[0]["path"], "Photos/Travel");
    assert_eq!(updated[0]["old_path"], "Photos/Trips");
    assert!(updated[0].get("old_parent").is_none());
}

#[tokio::test]
async fn ancestor_move_publishes_no_file_events() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    world.upload_with("1.jpg", &hash, trips).await;
    let kept = world.folder(world.root, "Kept").await;
    let before = world.events.published().len();

    world
        .patch(trips, serde_json::json!({ "parent": folder_id(kept) }))
        .await;

    let types: Vec<String> = world
        .events
        .published()
        .into_iter()
        .skip(before)
        .map(|event| event.type_)
        .collect();
    assert_eq!(types, [FOLDER_MOVED]);
}

#[tokio::test]
async fn cross_space_move_publishes_for_both_collections() {
    let world = World::new().await;
    let id = world.upload("trip.txt", b"x").await;
    let (_, family) = world.shared_space("Family").await;

    let body = serde_json::json!({ "parent": format!("stube:files:folder:{family}") }).to_string();
    let (status, _, response) = send(
        world.app(&world.alice),
        Method::PATCH,
        &format!("/api/files/v1/nodes/{id}"),
        TOKEN,
        &[("content-type", "application/json")],
        Some(body.as_bytes()),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&response)
    );

    let moved = world.of_type(FILE_MOVED);
    assert_eq!(moved.len(), 2, "{:?}", world.events.published());
    let mut collections: Vec<String> = moved
        .iter()
        .map(|event| event.collection.clone().expect("a collection"))
        .collect();
    collections.sort();
    let mut expected = vec![
        format!("files/folder:{}", world.root),
        format!("files/folder:{family}"),
    ];
    expected.sort();
    assert_eq!(collections, expected);
    assert_eq!(
        world.data(FILE_MOVED)[0]["changed"],
        serde_json::json!(["parent"])
    );
    assert_eq!(world.data(FILE_MOVED)[0]["old_path"], "trip.txt");
    assert_eq!(
        world.data(FILE_MOVED)[0]["old_parent"],
        folder_id(world.root)
    );
}

#[tokio::test]
async fn event_stream_hides_private_uploads_from_other_members() {
    // The SSE hub forwards only client-visible types (jobs-and-events group 16). No Files
    // type is, so the path an upload puts in its event data can never reach another
    // member's stream.
    let world = World::new().await;

    world.upload("secret.txt", b"x").await;

    let published = world.events.published();
    assert_eq!(published.len(), 1);
    let declaration = event_types()
        .into_iter()
        .find(|ty| ty.type_ == published[0].type_)
        .unwrap();
    assert!(!declaration.client_visible);
    let data = world.data(FILE_CREATED).remove(0);
    assert_eq!(
        data["path"], "secret.txt",
        "server-side subscribers need it"
    );
}

#[tokio::test]
async fn folder_creation_publishes_created_and_records_a_change() {
    let world = World::new().await;

    let id = world.folder(world.root, "Photos").await;

    let created = world.of_type(FOLDER_CREATED);
    assert_eq!(created.len(), 1);
    let data = world.data(FOLDER_CREATED).remove(0);
    assert_eq!(data["id"], format!("stube:files:folder:{id}"));
    assert_eq!(data["path"], "Photos");
    assert_eq!(data["live"], true);
    assert!(data.get("blake3").is_none(), "folders carry no content");
}

#[tokio::test]
async fn trashing_folder_emits_trashed_for_each_file() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let hashes = [
        world.storage.upload(&world.alice, b"one", None).await,
        world.storage.upload(&world.alice, b"two", None).await,
        world.storage.upload(&world.alice, b"three", None).await,
    ];
    for (index, hash) in hashes.iter().enumerate() {
        world
            .upload_with(&format!("{index}.jpg"), hash, photos)
            .await;
    }
    world.trash(photos).await;

    let enqueued = world.jobs.of_kind(subtree::KIND);
    assert_eq!(enqueued.len(), 1, "{:?}", world.jobs.enqueued());
    let request = SyncRequest {
        folder: photos,
        after: None,
    };
    while world.sync_step(&request, 500).await.is_some() {}

    let trashed = world.data(FILE_TRASHED);
    assert_eq!(trashed.len(), 3, "{:?}", world.events.published());
    for data in trashed {
        assert_eq!(data["live"], false);
        assert_eq!(
            data["path"],
            format!("Photos/{}", data["name"].as_str().unwrap())
        );
    }
}

/// Photos and Music delete by these events alone.
#[tokio::test]
async fn deleting_a_folder_for_good_names_every_file_before_it() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let year = world.folder(trips, "2026").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let files = [
        world.upload_with("1.jpg", &hash, trips).await,
        world.upload_with("2.jpg", &hash, year).await,
    ];
    world.trash(trips).await;

    let path = format!("/api/files/v1/trash/{trips}");
    let app = world.app(&world.alice);
    let (status, _, _) = send(app, Method::DELETE, &path, TOKEN, &[], None).await;

    assert_eq!(status, StatusCode::NO_CONTENT);
    let deleted: Vec<Uuid> = world
        .events
        .published()
        .iter()
        .filter(|event| event.type_.ends_with(".deleted"))
        .map(|event| event.subject.uuid())
        .collect();
    let at = |id: Uuid| deleted.iter().position(|deleted| *deleted == id).unwrap();
    assert_eq!(deleted.len(), 4);
    assert!(files.iter().all(|file| at(*file) < at(trips)));
    assert!(at(files[1]) < at(year));
}

#[tokio::test]
async fn trash_then_restore_converges_to_restored() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("one.jpg", &hash, photos).await;
    world.trash(photos).await;
    world.restore(photos).await;

    while world
        .sync_step(
            &SyncRequest {
                folder: photos,
                after: None,
            },
            500,
        )
        .await
        .is_some()
    {}

    let restored = world.data(FILE_RESTORED);
    assert_eq!(restored.len(), 1, "{:?}", world.events.published());
    assert_eq!(restored[0]["live"], true);
    assert_eq!(restored[0]["id"], format!("stube:files:file:{file}"));
    // The job read the folder's current state, so nothing was left trashed.
    assert_eq!(world.of_type(FILE_TRASHED).len(), 0);
}

/// A file that is deleted for good while the sync reads it gets no event after `deleted`.
#[tokio::test(flavor = "multi_thread")]
async fn subtree_sync_says_nothing_about_a_file_deleted_meanwhile() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("one.jpg", &hash, photos).await;
    world.trash(photos).await;
    let mut deleting = begin(world.db.db(), world.household).await;
    sqlx::query("DELETE FROM m_files.nodes WHERE id = $1")
        .bind(file)
        .execute(deleting.conn())
        .await
        .unwrap();
    let request = SyncRequest {
        folder: photos,
        after: None,
    };

    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        deleting.commit().await.unwrap();
    };
    tokio::join!(world.sync_step(&request, 500), commit);

    assert_eq!(world.of_type(FILE_TRASHED).len(), 0);
}

#[tokio::test]
async fn subtree_sync_resumes_after_crash() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let mut files = Vec::new();
    for index in 0..3 {
        let hash = world
            .storage
            .upload(&world.alice, format!("file{index}").as_bytes(), None)
            .await;
        files.push(
            world
                .upload_with(&format!("{index}.jpg"), &hash, photos)
                .await,
        );
    }
    world.trash(photos).await;
    let request = SyncRequest {
        folder: photos,
        after: None,
    };

    // The first run commits two files and dies before the third.
    let after = world.sync_step(&request, 2).await;
    assert!(after.is_some());
    assert_eq!(world.of_type(FILE_TRASHED).len(), 2);

    // The retried run starts at the stored cursor and finishes the rest.
    let request = SyncRequest {
        folder: photos,
        after,
    };
    assert!(world.sync_step(&request, 500).await.is_none());
    let trashed = world.data(FILE_TRASHED);
    assert_eq!(trashed.len(), 3);
    let ids: Vec<&str> = trashed
        .iter()
        .map(|data| data["id"].as_str().unwrap())
        .collect();
    for file in &files {
        assert_eq!(
            ids.iter()
                .filter(|id| **id == format!("stube:files:file:{file}"))
                .count(),
            1,
            "each file gets one event, {ids:?}"
        );
    }
}

/// A subscriber passes over a `deleted` that is older than the last event it knows.
#[tokio::test(flavor = "multi_thread")]
async fn a_permanent_delete_names_the_version_a_running_sync_gave_the_file() {
    let world = World::new().await;
    let folder = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("one.jpg", &hash, folder).await;
    world.trash(folder).await;
    let mut syncing = begin(world.db.db(), world.household).await;
    let version: i64 = sqlx::query_scalar(
        "UPDATE m_files.nodes SET version = core.next_version(version) WHERE id = $1 \
         RETURNING version",
    )
    .bind(file)
    .fetch_one(syncing.conn())
    .await
    .unwrap();

    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        syncing.commit().await.unwrap();
    };
    let deleting = stube_files::purge::delete_permanently(&world.ctx, &world.alice, folder);
    let (deleted, ()) = tokio::join!(deleting, commit);
    deleted.unwrap();

    assert_eq!(
        world.of_type(stube_files::events::FILE_DELETED)[0].subject_version,
        Some(version)
    );
}

/// The change is not committed when the sync starts. A restore in this place enqueued nothing
/// if the trash's own sync was still queued, so this run is the only one that can tell of it.
#[tokio::test(flavor = "multi_thread")]
async fn subtree_sync_tells_of_a_change_that_is_still_open() {
    for (above, change, trashed) in [
        (false, "trashed_at = NULL", false),
        (true, "trashed_at = NULL", false),
        (false, "trashed_at = now()", true),
        (true, "trashed_at = now()", true),
    ] {
        let world = World::new().await;
        let above_folder = world.folder(world.root, "Photos").await;
        let folder = world.folder(above_folder, "2026").await;
        let hash = world.storage.upload(&world.alice, b"one", None).await;
        world.upload_with("one.jpg", &hash, folder).await;
        let target = if above { above_folder } else { folder };
        if !trashed {
            world.trash(target).await;
        }
        let before = world.events.published().len();
        let mut changing = begin(world.db.db(), world.household).await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE m_files.nodes SET {change} WHERE id = $1"
        )))
        .bind(target)
        .execute(changing.conn())
        .await
        .unwrap();
        let request = SyncRequest::folder(folder);

        let commit = async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            changing.commit().await.unwrap();
        };
        tokio::join!(world.sync_step(&request, 500), commit);

        let told: Vec<String> = world.events.published()[before..]
            .iter()
            .map(|event| event.type_.clone())
            .collect();
        let expected = if trashed { FILE_TRASHED } else { FILE_RESTORED };
        assert_eq!(told, [expected], "above: {above}, {change}");
    }
}

/// A file that goes to the trash on its own while the sync of its folder's restore runs.
#[tokio::test(flavor = "multi_thread")]
async fn subtree_sync_tells_of_a_file_trashed_meanwhile() {
    let world = World::new().await;
    let folder = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("one.jpg", &hash, folder).await;
    let mut trashing = begin(world.db.db(), world.household).await;
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(file)
        .execute(trashing.conn())
        .await
        .unwrap();
    let request = SyncRequest::folder(folder);

    let commit = async {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        trashing.commit().await.unwrap();
    };
    tokio::join!(world.sync_step(&request, 500), commit);

    assert_eq!(world.of_type(FILE_RESTORED).len(), 0);
    assert_eq!(world.of_type(FILE_TRASHED).len(), 1);
}

/// While it waits, the sync holds no row, so the older change can still take any.
#[tokio::test(flavor = "multi_thread")]
async fn subtree_sync_holds_nothing_while_it_waits() {
    let world = World::new().await;
    let folder = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("one.jpg", &hash, folder).await;
    let mut older = begin(world.db.db(), world.household).await;
    sqlx::query("SELECT pg_current_xact_id()")
        .execute(older.conn())
        .await
        .unwrap();
    let request = SyncRequest::folder(folder);

    // Long enough for the sync to give up one transaction and start another.
    let change = async {
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        // Child before parent, as a restore into a folder takes them.
        for id in [file, folder] {
            sqlx::query(
                "UPDATE m_files.nodes SET version = core.next_version(version) WHERE id = $1",
            )
            .bind(id)
            .execute(older.conn())
            .await
            .unwrap();
        }
        assert_eq!(world.of_type(FILE_RESTORED).len(), 0, "it waits");
        older.commit().await.unwrap();
    };
    tokio::join!(world.sync_step(&request, 500), change);

    assert_eq!(world.of_type(FILE_RESTORED).len(), 1);
}

#[tokio::test]
async fn backfill_delivers_all_live_files_before_live_events() {
    let world = World::new().await;
    let photos = world.folder(world.root, "Photos").await;
    let mut existing = Vec::new();
    for index in 0..3 {
        let hash = world
            .storage
            .upload(&world.alice, format!("file{index}").as_bytes(), None)
            .await;
        existing.push(
            world
                .upload_with(&format!("{index}.jpg"), &hash, photos)
                .await,
        );
    }

    // The backfill job pages the source to its end before the lane delivers live events.
    let snapshot = world.snapshot().await;
    assert_eq!(snapshot.len(), 3);
    let mut ids: Vec<String> = snapshot.iter().map(|(id, _)| id.clone()).collect();
    ids.sort();
    let mut expected: Vec<String> = existing
        .iter()
        .map(|id| format!("stube:files:file:{id}"))
        .collect();
    expected.sort();
    assert_eq!(ids, expected);

    // A file created after the snapshot is not in it; it arrives as a live event.
    world.upload("late.jpg", b"late").await;
    assert_eq!(world.of_type(FILE_CREATED).len(), 4);
    assert_eq!(world.snapshot().await.len(), 4);
    for (_, data) in &snapshot {
        assert_eq!(data["origin"], "managed");
        assert_eq!(data["live"], true);
    }
}

#[tokio::test]
async fn files_snapshot_keeps_subject_version_in_metadata() {
    let world = World::new().await;
    world.upload("versioned.jpg", b"versioned").await;

    let mut tx = begin(world.db.db(), world.household).await;
    let page = FilesSnapshot
        .page(&world.ctx, &mut tx, None, 10)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(page.records.len(), 1);
    assert_eq!(page.records[0].subject_version, Some(2));
    assert!(page.records[0].data.get("subject_version").is_none());
}

#[tokio::test]
async fn snapshot_excludes_trashed_files() {
    let world = World::new().await;
    let kept = world.upload("kept.jpg", b"kept").await;
    let photos = world.folder(world.root, "Photos").await;
    let hash = world.storage.upload(&world.alice, b"gone", None).await;
    world.upload_with("gone.jpg", &hash, photos).await;
    world.trash(photos).await;
    let snapshot = world.snapshot().await;

    assert_eq!(snapshot.len(), 1, "{snapshot:?}");
    assert_eq!(snapshot[0].0, format!("stube:files:file:{kept}"));
}

#[tokio::test]
async fn snapshot_pages_are_stable_under_concurrent_inserts() {
    let world = World::new().await;
    let mut existing = Vec::new();
    for index in 0..5 {
        let hash = world
            .storage
            .upload(&world.alice, format!("file{index}").as_bytes(), None)
            .await;
        existing.push(
            world
                .upload_with(&format!("{index}.jpg"), &hash, world.root)
                .await,
        );
    }

    let mut tx = begin(world.db.db(), world.household).await;
    let first = FilesSnapshot
        .page(&world.ctx, &mut tx, None, 2)
        .await
        .unwrap();
    assert_eq!(first.records.len(), 2);
    tx.commit().await.unwrap();
    let after = first.next.clone().expect("a full page continues");

    world.upload("concurrent.jpg", b"concurrent").await;

    let mut tx = begin(world.db.db(), world.household).await;
    let mut seen: Vec<String> = first
        .records
        .iter()
        .map(|record| record.subject.to_string())
        .collect();
    let mut cursor = Some(after);
    while let Some(after) = cursor {
        let page = FilesSnapshot
            .page(&world.ctx, &mut tx, Some(&after), 2)
            .await
            .unwrap();
        seen.extend(page.records.iter().map(|record| record.subject.to_string()));
        cursor = page.next;
    }
    tx.commit().await.unwrap();

    let mut sorted = seen.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted, seen, "no file is delivered twice");
    for id in &existing {
        assert!(
            seen.contains(&format!("stube:files:file:{id}")),
            "every file that existed at page 1 is delivered"
        );
    }
}

/// Photos must know whose home a file is in; the event names the space, so it also names
/// the account a home space belongs to (family albums, design "Decisions of 2026-12-23").
#[tokio::test]
async fn home_file_event_names_its_account() {
    let world = World::new().await;
    let (_, home_root) = common::home(&world.ctx, &world.alice).await;
    let account = format!(
        "stube:core:account:{}",
        world.alice.account_id().unwrap().uuid()
    );
    let hash = world.storage.upload(&world.alice, b"at home", None).await;
    let at_home = world.upload_with("at-home.txt", &hash, home_root).await;
    // A space that is no home: the fixture's own is one.
    let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
    let mut tx = begin(world.db.db(), world.household).await;
    for statement in [
        "INSERT INTO m_files.spaces (household_id, id, kind, name, name_key, root_id) \
         VALUES (core.current_household(), $1, 'shared', 'Family', 'family', $2)",
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
         VALUES (core.current_household(), $2, 'folder', $1, 'Family', 'family', 'managed')",
    ] {
        sqlx::query(statement)
            .bind(space)
            .bind(root)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    common::grant(
        &mut tx,
        &world.alice,
        vec![(folder_object(root), "owner", account_of(&world.alice))],
    )
    .await;
    tx.commit().await.unwrap();
    let hash = world.storage.upload(&world.alice, b"for all", None).await;
    let shared = world.upload_with("shared.txt", &hash, root).await;

    let account_of_event = |id: Uuid| {
        let subject = format!("stube:files:file:{id}");
        let published = world.events.published();
        let event = published
            .iter()
            .find(|event| event.subject.to_string() == subject)
            .unwrap();
        serde_json::from_str::<Value>(&event.data).unwrap()["account"].clone()
    };
    assert_eq!(account_of_event(at_home), Value::String(account.clone()));
    assert_eq!(account_of_event(shared), Value::Null);

    // The backfill's records say the same.
    let mut tx = begin(world.db.db(), world.household).await;
    let page = FilesSnapshot
        .page(&world.ctx, &mut tx, None, 10)
        .await
        .unwrap();
    let mut accounts: Vec<(String, Value)> = page
        .records
        .iter()
        .map(|record| {
            let data = record.data.clone();
            (
                data["name"].as_str().unwrap().to_owned(),
                data["account"].clone(),
            )
        })
        .collect();
    accounts.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        accounts,
        [
            ("at-home.txt".to_owned(), Value::String(account)),
            ("shared.txt".to_owned(), Value::Null),
        ]
    );
}

/// The writer is the stored one. Neither the version, which starts above 1 after a restore,
/// nor the creator says who wrote the content.
#[tokio::test]
async fn file_data_says_who_wrote_the_content() {
    let world = World::new().await;
    let folder = world.folder(world.root, "Photos").await;
    let link = format!("stube:core:link:{}", Uuid::now_v7());
    let account = format!(
        "stube:core:account:{}",
        world.alice.account_id().unwrap().uuid()
    );
    let mut expected = std::collections::BTreeMap::new();
    for (name, writer) in [
        ("account.xmp", Some(&account)),
        ("link.xmp", Some(&link)),
        ("unknown.xmp", None),
    ] {
        let hash = world
            .storage
            .upload(&world.alice, name.as_bytes(), None)
            .await;
        let id = world.upload_with(name, &hash, folder).await;
        let mut tx = begin(world.db.db(), world.household).await;
        sqlx::query(
            "UPDATE m_files.nodes SET written_by = $2, content_version = 1700000000000001 \
              WHERE id = $1",
        )
        .bind(id)
        .bind(writer)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        expected.insert(name.to_owned(), writer.cloned());
    }
    let said = |data: Vec<Value>| {
        data.iter()
            .map(|data| {
                (
                    data["name"].as_str().unwrap().to_owned(),
                    data["written_by"].as_str().map(str::to_owned),
                )
            })
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let created = said(world.data(FILE_CREATED));
    assert!(
        created
            .values()
            .all(|writer| writer.as_ref() == Some(&account)),
        "{created:?}"
    );

    let snapshot = world.snapshot().await;
    assert_eq!(
        said(snapshot.into_iter().map(|(_, data)| data).collect()),
        expected
    );

    world.trash(folder).await;
    world.restore(folder).await;
    let request = SyncRequest {
        folder,
        after: None,
    };
    world.sync_step(&request, 500).await;
    assert_eq!(said(world.data(FILE_RESTORED)), expected);
}

#[tokio::test]
async fn place_recovery_names_the_path_of_live_files_below_changed_folders() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let year = world.folder(trips, "2026").await;
    let same = world.folder(world.root, "Same").await;
    let gone = world.folder(trips, "Gone").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let below = world.upload_with("1.jpg", &hash, year).await;
    world.upload_with("2.jpg", &hash, same).await;
    world.upload_with("3.jpg", &hash, gone).await;
    let trashed = world.upload_with("4.jpg", &hash, trips).await;
    world
        .patch(trips, serde_json::json!({ "name": "Travel" }))
        .await;
    world.trash(trashed).await;
    world.trash(gone).await;
    let nodes = world.nodes().await;

    let published = world.recover_places().await;

    assert_eq!(published.len(), 1, "{published:?}");
    let event = &published[0];
    let data: Value = serde_json::from_str(&event.data).unwrap();
    assert_eq!(event.type_, FILE_MOVED);
    assert_eq!(event.subject.uuid(), below);
    assert_eq!(data["path"], "Travel/2026/1.jpg");
    assert_eq!(data["live"], true);
    assert_eq!(data["changed"], serde_json::json!([]));
    assert!(data.get("old_path").is_none());
    // No stream wakes, and nothing about the file or its folders changes.
    assert_eq!(event.collection, None);
    assert_eq!(world.nodes().await, nodes);
}

/// A trash or move that is not committed yet decides what the recovery sees.
#[tokio::test(flavor = "multi_thread")]
async fn place_recovery_waits_for_the_change_before_it() {
    for (change, expected) in [
        (
            "UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1",
            None,
        ),
        (
            "UPDATE m_files.nodes SET name = 'Later' WHERE id = $1",
            Some("Later/1.jpg"),
        ),
    ] {
        let world = World::new().await;
        let trips = world.folder(world.root, "Trips").await;
        let hash = world.storage.upload(&world.alice, b"one", None).await;
        let file = world.upload_with("1.jpg", &hash, trips).await;
        world
            .patch(trips, serde_json::json!({ "name": "Travel" }))
            .await;
        let before = world.events.published().len();
        let mut changing = begin(world.db.db(), world.household).await;
        sqlx::query(change)
            .bind(trips)
            .execute(changing.conn())
            .await
            .unwrap();

        let mut tx = begin(world.db.db(), world.household).await;
        let ctx = world.ctx.clone();
        let recovery = tokio::spawn(async move {
            announce_settled(&ctx, &mut tx, file).await;
            tx.commit().await.unwrap();
        });
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        assert!(!recovery.is_finished(), "it waits");
        changing.commit().await.unwrap();
        recovery.await.unwrap();

        let paths: Vec<Value> = world.events.published()[before..]
            .iter()
            .map(|event| serde_json::from_str::<Value>(&event.data).unwrap()["path"].clone())
            .collect();
        assert_eq!(
            paths,
            expected.map(Value::from).into_iter().collect::<Vec<_>>()
        );
    }
}

/// Events are delivered in the order of their transactions' IDs, whoever commits last. A
/// writer can have its ID before it reaches the row, so the recovery waits for all older ones.
#[tokio::test(flavor = "multi_thread")]
async fn place_recovery_waits_for_an_older_transaction_that_has_changed_nothing_yet() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("1.jpg", &hash, trips).await;
    world
        .patch(trips, serde_json::json!({ "name": "Travel" }))
        .await;
    let before = world.events.published().len();
    let mut older = begin(world.db.db(), world.household).await;
    sqlx::query("SELECT pg_current_xact_id()")
        .execute(older.conn())
        .await
        .unwrap();

    let mut tx = begin(world.db.db(), world.household).await;
    let ctx = world.ctx.clone();
    let recovery = tokio::spawn(async move {
        announce_settled(&ctx, &mut tx, file).await;
        tx.commit().await.unwrap();
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    // It holds nothing meanwhile, so the older transaction goes on.
    sqlx::query("UPDATE m_files.nodes SET name = 'Later' WHERE id = $1")
        .bind(trips)
        .execute(older.conn())
        .await
        .unwrap();
    older.commit().await.unwrap();
    recovery.await.unwrap();

    let event = world.events.published().remove(before);
    let data: Value = serde_json::from_str(&event.data).unwrap();
    assert_eq!(data["path"], "Later/1.jpg");
}

/// An older transaction that stays open makes the backfill read the page again, which costs
/// it no attempt.
#[tokio::test]
async fn place_recovery_asks_for_the_page_again_while_an_older_transaction_is_open() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("1.jpg", &hash, trips).await;
    world
        .patch(trips, serde_json::json!({ "name": "Travel" }))
        .await;
    let before = world.events.published().len();
    let mut older = begin(world.db.db(), world.household).await;
    sqlx::query("SELECT pg_current_xact_id()")
        .execute(older.conn())
        .await
        .unwrap();

    let mut tx = begin(world.db.db(), world.household).await;
    let refused = announce(&world.ctx, &mut tx, file).await;

    assert_eq!(refused, Err(ErrorCode::NOT_SETTLED));
    assert_eq!(world.events.published().len(), before);
}

/// A page takes its transaction's ID first, so a change during the page is delivered after it.
/// The change does not have to wait for the page, nor does a mount scan.
#[tokio::test(flavor = "multi_thread")]
async fn place_recovery_blocks_no_later_change() {
    let world = World::new().await;
    let trips = world.folder(world.root, "Trips").await;
    let mounted = world.folder(trips, "Mounted").await;
    let hash = world.storage.upload(&world.alice, b"one", None).await;
    let file = world.upload_with("1.jpg", &hash, trips).await;
    let mut tx = begin(world.db.db(), world.household).await;
    let external = common::external_file(&mut tx, world.space, mounted, "2.jpg").await;
    tx.commit().await.unwrap();
    world
        .patch(trips, serde_json::json!({ "name": "Travel" }))
        .await;
    let before = world.events.published().len();
    let mut tx = begin(world.db.db(), world.household).await;
    announce_settled(&world.ctx, &mut tx, file).await;
    announce_settled(&world.ctx, &mut tx, external).await;
    let id = "SELECT pg_current_xact_id()::text::bigint";
    let page: i64 = sqlx::query_scalar(id).fetch_one(tx.conn()).await.unwrap();
    assert_eq!(world.events.published().len(), before + 2);

    let mut scan = begin(world.db.db(), world.household).await;
    for lock in [
        "SELECT id FROM m_files.mounts FOR UPDATE NOWAIT",
        "SELECT id FROM m_files.nodes FOR UPDATE NOWAIT",
    ] {
        sqlx::query(lock).execute(scan.conn()).await.unwrap();
    }
    let later: i64 = sqlx::query_scalar(id).fetch_one(scan.conn()).await.unwrap();

    assert!(page < later);
}
