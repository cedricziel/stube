use std::sync::OnceLock;

use bytes::Bytes;
use serde_json::json;
use stube_db::testing::TestDb;
use stube_ml_proto::catalog::Catalog;
use stube_ml_proto::testing::{FakeWorker, TOKEN, tagged};
use stube_sdk::HouseholdId;
use stube_sdk::blobs::{Blobs, ByteStream};
use stube_sdk::jobs::JobId;
use stube_sdk::scope::TxScope;

use super::*;
use crate::extract::tests::{
    JobControl, JobsRecorder, MemoryBlobs, configured_context, insert_asset,
};
use crate::search::tests::Queue;
use crate::test_support::{begin, household, migrated};

const PICTURE: &[u8] = b"\xff\xd8\xff synthetic";

/// Stores a vector of a photo by hand.
const VECTOR: &str = "INSERT INTO m_photos.ml_asset_embeddings \
                        (household_id, asset_id, model_key, asset_revision, embedding) \
                      VALUES (core.current_household(), $1, 'older@1', 1, '{1}')";

/// A household whose Photos reads through a fake worker.
struct World {
    test_db: TestDb,
    home: HouseholdId,
    blobs: Arc<MemoryBlobs>,
    jobs: Arc<JobsRecorder>,
    search: Arc<Queue>,
    _worker: FakeWorker,
    reading: Reading,
}

impl World {
    async fn new() -> Self {
        Self::with(json!({}), true).await
    }

    async fn with(settings: serde_json::Value, has_worker: bool) -> Self {
        let test_db = migrated().await;
        let home = household(test_db.db(), "Photos").await;
        let key = PhotosConfig::default().clip_key().unwrap().unwrap();
        let catalog = Catalog::embedded().unwrap();
        let worker = FakeWorker::start(catalog.get(&key).unwrap()).await.unwrap();
        let mut config = crate::test_support::pairing_off();
        if has_worker {
            config["ml_url"] = json!(worker.url());
            config["ml_token"] = json!(TOKEN);
        }
        let blobs = Arc::new(MemoryBlobs::default());
        let service: Arc<dyn Blobs> = blobs.clone();
        let jobs = Arc::new(JobsRecorder::default());
        let search = Arc::new(Queue::default());
        let ctx = configured_context(
            config,
            test_db.db(),
            Vec::new(),
            service,
            Some(settings),
            Arc::clone(&jobs),
            Arc::clone(&search),
        );
        let store = PhotosStore::new(Arc::new(OnceLock::from(ctx)));
        Self {
            test_db,
            home,
            blobs,
            jobs,
            search,
            _worker: worker,
            reading: Reading::new(store),
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.home, "photos.test")
    }

    /// A ready photo of `concept`, as `photos.derive` leaves it.
    async fn photo(&self, concept: &str) -> Uuid {
        self.photo_of(tagged(PICTURE, concept)).await
    }

    async fn photo_of(&self, preview: Vec<u8>) -> Uuid {
        let db = self.test_db.db();
        let (asset, _) = insert_asset(db, self.home, None, "image/jpeg", "a.jpg", 4).await;
        let body: ByteStream = Box::pin(futures_util::stream::once(async move {
            Ok(Bytes::from(preview))
        }));
        let scope = self.scope();
        let stored = self.blobs.put(&scope, body, None, Some("image/jpeg"));
        let (meta, _) = stored.await.unwrap();
        let mut tx = begin(db, self.home).await;
        sqlx::query(
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
             blob_hash, width, height, bytes) VALUES ($1, $2, 'preview', 'jpeg', $3, 4, 4, 9)",
        )
        .bind(self.home)
        .bind(asset)
        .bind(meta.hash.to_string())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        self.run(
            "UPDATE m_photos.assets SET state = 'ready' WHERE id = $1",
            asset,
        )
        .await;
        self.ready(asset, AssetKind::Photo).await;
        asset
    }

    /// Tells the implementation that `asset` has a preview at its current revision.
    async fn ready(&self, asset: Uuid, kind: AssetKind) {
        let ctx = self.reading.store.ctx().unwrap();
        let wants = crate::settings::wants(ctx, &self.scope()).await.unwrap();
        let mut tx = begin(self.test_db.db(), self.home).await;
        let revision = sqlx::query_scalar("SELECT revision FROM m_photos.assets WHERE id = $1")
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let asset = AssetRef {
            id: asset,
            revision,
            kind,
        };
        self.reading
            .preview_ready(&mut tx, asset, wants)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn run(&self, statement: &'static str, asset: Uuid) {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query(statement)
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    fn job(&self, kind: &str) -> JobCtx {
        JobCtx::new(JobId::new(), kind, Some(self.home), 1, Arc::new(JobControl))
    }

    /// Runs `photos.ml-kick` and says whether it asked for the reading.
    async fn kick(&self) -> bool {
        self.jobs.0.lock().unwrap().clear();
        let kick = Kick(self.reading.clone());
        let outcome = kick.run(self.job(KICK), "{}".to_owned()).await;
        assert_eq!(outcome, JobOutcome::Done);
        self.queued()
    }

    fn queued(&self) -> bool {
        let jobs = self.jobs.0.lock().unwrap();
        assert!(
            jobs.iter()
                .all(|job| job.dedup_key.as_deref() == Some("process"))
        );
        jobs.iter().any(|job| job.kind == PROCESS)
    }

    /// Each photo that has a row: whether it waits, its failures and its last error.
    async fn row(&self, asset: Uuid) -> Option<(bool, i16, Option<String>)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT clip_needed, clip_failures, last_error FROM m_photos.ml_asset_state \
             WHERE asset_id = $1",
        )
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }

    async fn vectors(&self) -> i64 {
        self.count("SELECT count(*) FROM m_photos.ml_asset_embeddings")
            .await
    }

    async fn count(&self, query: &'static str) -> i64 {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_scalar(query)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn preview_ready_creates_state_row() {
    let world = World::new().await;

    let photo = world.photo("Hund").await;

    assert_eq!(world.row(photo).await, Some((true, 0, None)));
}

#[tokio::test]
async fn a_video_is_not_read() {
    let world = World::new().await;
    let db = world.test_db.db();
    let (clip, _) = insert_asset(db, world.home, None, "video/mp4", "a.mp4", 4).await;

    world.ready(clip, AssetKind::Video).await;

    assert_eq!(world.row(clip).await, None);
}

#[tokio::test]
async fn semantic_search_off_queues_no_embedding() {
    let world = World::with(json!({"semantic_search": false}), true).await;

    let photo = world.photo("Hund").await;

    assert_eq!(world.row(photo).await, None);
    assert!(!world.kick().await);
}

#[tokio::test]
async fn kick_enqueues_process_for_due_rows() {
    let world = World::new().await;
    assert!(!world.kick().await, "no photo waits");

    let photo = world.photo("Hund").await;
    assert!(world.kick().await);

    let later = "UPDATE m_photos.ml_asset_state SET next_attempt_at = now() + interval '1 hour' \
                 WHERE asset_id = $1";
    world.run(later, photo).await;
    assert!(!world.kick().await, "it waits for later");
}

#[tokio::test]
async fn deleted_asset_removes_its_vector_in_same_transaction() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.run(VECTOR, photo).await;
    let mut tx = begin(world.test_db.db(), world.home).await;

    delete(&world, &mut tx, photo).await;

    let left: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM m_photos.ml_asset_embeddings) \
              + (SELECT count(*) FROM m_photos.ml_asset_state)",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(left, 0);
    assert_eq!(*world.search.removals.lock().unwrap(), [(photo, i64::MAX)]);
}

#[tokio::test]
async fn rolled_back_delete_keeps_the_vector() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.run(VECTOR, photo).await;
    let mut tx = begin(world.test_db.db(), world.home).await;

    delete(&world, &mut tx, photo).await;
    drop(tx);

    assert_eq!(world.vectors().await, 1);
    assert_eq!(world.row(photo).await, Some((true, 0, None)));
}

async fn delete(world: &World, tx: &mut HouseholdTx, photo: Uuid) {
    world.reading.asset_deleted(tx, photo).await.unwrap();
    sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
        .bind(photo)
        .execute(tx.conn())
        .await
        .unwrap();
}
