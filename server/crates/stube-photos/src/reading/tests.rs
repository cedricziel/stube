mod correcting;
mod deleting;
mod faces;
mod grouping;
mod listing;
mod merging;
mod naming;
mod purging;
mod searching;
mod seeing;
mod taking_off;

use std::sync::{Mutex, OnceLock};

use bytes::Bytes;
use serde_json::json;
use stube_db::testing::TestDb;
use stube_ml_proto::catalog::Catalog;
use stube_ml_proto::testing::{FakeWorker, TOKEN, concept_vector, tagged};
use stube_ml_proto::wire::WorkerProblem;
use stube_sdk::HouseholdId;
use stube_sdk::blobs::{Blobs, ByteStream};
use stube_sdk::jobs::JobId;
use stube_sdk::scope::TxScope;

use super::*;
use crate::extract::tests::{
    EventRecorder, JobControl, JobsRecorder, MemoryBlobs, StoredSettings, configured_context,
    insert_asset,
};
use crate::search::tests::Queue;
use crate::test_support::{begin, household, migrated};

const PICTURE: &[u8] = b"\xff\xd8\xff synthetic";
const CALL: &str = "/v1/image-embeddings";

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
    events: Arc<EventRecorder>,
    settings: Arc<StoredSettings>,
    worker: FakeWorker,
    configuration: PhotosConfig,
    reading: Reading,
}

impl World {
    async fn new() -> Self {
        Self::with(json!({}), true).await
    }

    async fn with(settings: serde_json::Value, has_worker: bool) -> Self {
        Self::build(settings, has_worker, 512, 200_000).await
    }

    /// A worker whose vectors have `dimension` components.
    async fn of_dimension(dimension: usize) -> Self {
        Self::build(json!({}), true, dimension, 200_000).await
    }

    async fn build(
        settings: serde_json::Value,
        has_worker: bool,
        dimension: usize,
        largest_library: u32,
    ) -> Self {
        let test_db = migrated().await;
        let home = household(test_db.db(), "Photos").await;
        let key = PhotosConfig::default().clip_key().unwrap().unwrap();
        let catalog = Catalog::embedded().unwrap();
        let mut model = catalog.get(&key).unwrap().clone();
        model.dimension = dimension;
        let key = PhotosConfig::default().face_key().unwrap().unwrap();
        let faces = catalog.get(&key).unwrap().clone();
        let worker = FakeWorker::start_with(vec![model, faces]).await.unwrap();
        let mut config = crate::test_support::pairing_off();
        config["max_library_set"] = json!(largest_library);
        if has_worker {
            config["ml_url"] = json!(worker.url());
            config["ml_token"] = json!(TOKEN);
        }
        let configuration = PhotosConfig::parse(&config).unwrap();
        let blobs = Arc::new(MemoryBlobs::default());
        let service: Arc<dyn Blobs> = blobs.clone();
        let jobs = Arc::new(JobsRecorder::default());
        let search = Arc::new(Queue::default());
        let events = Arc::new(EventRecorder::default());
        let settings = Arc::new(StoredSettings(Mutex::new(settings)));
        let ctx = configured_context(
            config,
            test_db.db(),
            Vec::new(),
            service,
            Some(Arc::clone(&settings)),
            (Arc::clone(&jobs), Arc::clone(&events)),
            Arc::clone(&search),
        );
        let reading = Reading::new(PhotosStore::new(Arc::new(OnceLock::from(ctx))));
        reading.configure(&configuration).unwrap();
        Self {
            test_db,
            home,
            blobs,
            jobs,
            search,
            events,
            settings,
            worker,
            configuration,
            reading,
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
        let asset = self.library_photo_of(preview).await;
        self.ready(asset, AssetKind::Photo).await;
        asset
    }

    /// A ready photo of `concept` that was there before the photo worker.
    async fn library_photo(&self, concept: &str) -> Uuid {
        self.library_photo_of(tagged(PICTURE, concept)).await
    }

    async fn library_photo_of(&self, preview: Vec<u8>) -> Uuid {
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
        asset
    }

    /// Tells the implementation that `asset` has a preview at its current revision.
    async fn ready(&self, asset: Uuid, kind: AssetKind) {
        self.ready_from(asset, kind, false).await;
    }

    async fn ready_from(&self, asset: Uuid, kind: AssetKind, mounted: bool) {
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
            mounted,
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
        self.queued_job(PROCESS, "process").is_some()
    }

    fn queued_job(&self, kind: &str, dedup_key: &str) -> Option<EnqueueRequest> {
        let jobs = self.jobs.0.lock().unwrap();
        let job = jobs.iter().find(|job| job.kind == kind)?;
        assert_eq!(job.dedup_key.as_deref(), Some(dedup_key));
        Some(job.clone())
    }

    fn switch(&self, on: bool) {
        *self.settings.0.lock().unwrap() = json!({"semantic_search": on});
    }

    /// Runs `photos.ml-kick` and says when it wants `photos.ml-forget` to run, if at all.
    async fn kick_to_forget(&self) -> Option<OffsetDateTime> {
        self.kick().await;
        self.queued_job(FORGET, "forget")?.run_at
    }

    async fn forget(&self) {
        let forget = forget::Handler(self.reading.clone());
        let outcome = forget.run(self.job(FORGET), "{}".to_owned()).await;
        assert_eq!(outcome, JobOutcome::Done);
    }

    /// The rows left in any table of the reading.
    async fn left(&self) -> i64 {
        self.vectors().await
            + self.rows().await
            + self
                .count("SELECT count(*) FROM m_photos.ml_household_state")
                .await
    }

    async fn process(&self) -> JobOutcome {
        self.process_for(Duration::from_secs(60)).await
    }

    async fn process_for(&self, budget: Duration) -> JobOutcome {
        self.process_with(budget, Duration::ZERO).await
    }

    /// `patience` is how long the reading waits for a worker that broke.
    async fn process_with(&self, budget: Duration, patience: Duration) -> JobOutcome {
        let mut handler = batch::Handler::new(self.reading.clone(), Work::Search);
        handler.budget = budget;
        handler.patience = patience;
        handler.run(self.job(PROCESS), "{}".to_owned()).await
    }

    /// Each photo that has a row: whether it waits, its failures and its last error.
    async fn row(&self, asset: Uuid) -> Option<(bool, i16, Option<String>)> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_as(
            "SELECT needed, failures, last_error FROM m_photos.ml_asset_state \
             WHERE asset_id = $1",
        )
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }

    async fn vector(&self, asset: Uuid) -> Option<Vec<f32>> {
        let mut tx = begin(self.test_db.db(), self.home).await;
        sqlx::query_scalar(
            "SELECT embedding FROM m_photos.ml_asset_embeddings \
             WHERE asset_id = $1 AND model_key = 'clip-xlmr-b32@1'",
        )
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }

    /// Each search document queued since the last call: its photo, revision and vector.
    fn documents(&self) -> Vec<(Uuid, i64, Option<Vec<f32>>)> {
        let documents = std::mem::take(&mut *self.search.documents.lock().unwrap());
        documents
            .into_iter()
            .map(|document| {
                let vector = document.embeddings.into_iter().next().map(|embedding| {
                    assert_eq!(embedding.space, "photos-clip-xlmr-b32-v1");
                    embedding.vector
                });
                (document.id.uuid(), document.revision, vector)
            })
            .collect()
    }

    /// Whether the first reading of the library is complete.
    async fn library_is_read(&self) -> bool {
        self.count("SELECT count(library_read_at) FROM m_photos.ml_household_state")
            .await
            == 1
    }

    async fn rows(&self) -> i64 {
        self.count("SELECT count(*) FROM m_photos.ml_asset_state")
            .await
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

    /// Runs the reading and `meanwhile` while the worker computes the first batch.
    async fn during<F: Future<Output = ()>>(&self, meanwhile: F) -> JobOutcome {
        let gate = self.worker.hold().await;
        let meanwhile = async {
            while self.worker.batches().is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            meanwhile.await;
            drop(gate);
        };
        tokio::join!(self.process(), meanwhile).0
    }
}

fn dog() -> Vec<f32> {
    concept_vector("Hund", 512)
}

fn retried(outcome: &JobOutcome) -> (&str, Option<Duration>) {
    match outcome {
        JobOutcome::Retry { after, code } => (code.as_str(), *after),
        other => panic!("{other:?}"),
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
async fn same_revision_does_not_requeue() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    assert_eq!(world.process().await, JobOutcome::Done);

    world.ready(photo, AssetKind::Photo).await;
    assert_eq!(world.row(photo).await, Some((false, 0, None)));
    let changed = "UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1";
    world.run(changed, photo).await;
    world.ready(photo, AssetKind::Photo).await;
    assert_eq!(world.row(photo).await, Some((true, 0, None)));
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
async fn without_a_worker_photos_wait_and_nothing_is_queued() {
    let world = World::with(json!({}), false).await;
    let photo = world.photo("Hund").await;

    assert!(!world.kick().await);
    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.row(photo).await, Some((true, 0, None)));
    assert_eq!(world.worker.batches(), Vec::<usize>::new());
}

#[tokio::test]
async fn uploaded_photo_gets_embedding() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    let other = world.photo("Strand").await;
    assert!(world.kick().await);

    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.vector(photo).await, Some(dog()));
    assert_eq!(
        world.vector(other).await,
        Some(concept_vector("Strand", 512))
    );
    assert_eq!(world.row(photo).await, Some((false, 0, None)));
    assert!(!world.kick().await);
}

#[tokio::test]
async fn a_new_picture_replaces_the_vector_of_any_model() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.run(VECTOR, photo).await;
    world.kick().await;

    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.vector(photo).await, Some(dog()));
    assert_eq!(world.vectors().await, 1);
}

#[tokio::test]
async fn revision_change_during_inference_is_not_overwritten() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;

    let changed = "UPDATE m_photos.assets SET revision = revision + 1, state = 'pending' \
                   WHERE id = $1";
    let outcome = world.during(world.run(changed, photo)).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.vector(photo).await, None);
    assert_eq!(world.row(photo).await, Some((true, 0, None)));
}

#[tokio::test]
async fn a_photo_deleted_during_inference_does_not_stop_the_others() {
    let world = World::new().await;
    let gone = world.photo("Hund").await;
    let kept = world.photo("Hund").await;
    world.kick().await;

    let delete = "DELETE FROM m_photos.assets WHERE id = $1";
    let outcome = world.during(world.run(delete, gone)).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.vector(kept).await, Some(dog()));
    assert_eq!(world.vectors().await, 1);
    assert_eq!(world.worker.batches(), [2]);
}

#[tokio::test]
async fn a_photo_somebody_is_changing_does_not_stop_the_others() {
    let world = World::new().await;
    let busy = world.photo("Hund").await;
    let kept = world.photo("Hund").await;
    world.kick().await;
    let mut change = begin(world.test_db.db(), world.home).await;
    sqlx::query("UPDATE m_photos.assets SET revision = revision + 1 WHERE id = $1")
        .bind(busy)
        .execute(change.conn())
        .await
        .unwrap();

    let outcome = world.process_for(Duration::ZERO).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.vector(kept).await, Some(dog()));
    assert_eq!(world.vector(busy).await, None);
    change.commit().await.unwrap();
    assert_eq!(world.process().await, JobOutcome::Done);
    assert_eq!(world.vector(busy).await, Some(dog()));
}

#[tokio::test]
async fn results_are_dropped_when_the_search_was_switched_off_meanwhile() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;

    let off = "UPDATE m_photos.ml_household_state SET is_on = $1 IS NULL";
    let outcome = world.during(world.run(off, photo)).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.vectors().await, 0);
}

#[tokio::test]
async fn no_transaction_is_open_while_the_worker_computes() {
    let world = World::new().await;
    world.photo("Hund").await;
    world.kick().await;

    let open = Mutex::new(None);
    let outcome = world
        .during(async {
            let others = "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                          AND pid <> pg_backend_pid() AND xact_start IS NOT NULL \
                          AND backend_type = 'client backend'";
            *open.lock().unwrap() = Some(world.count(others).await);
        })
        .await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(*open.lock().unwrap(), Some(0));
}

#[tokio::test]
async fn a_batch_reads_at_most_64_mib() {
    let world = World::new().await;
    for _ in 0..3 {
        let photo = world.photo("Hund").await;
        let large = "UPDATE m_photos.derivatives SET bytes = 30 * 1024 * 1024 WHERE asset_id = $1";
        world.run(large, photo).await;
    }
    world.kick().await;

    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.worker.batches(), [2, 1]);
    assert_eq!(world.vectors().await, 3);
}

#[tokio::test]
async fn job_yields_after_time_budget() {
    let world = World::new().await;
    for _ in 0..5 {
        world.photo("Hund").await;
    }
    world.kick().await;
    world.jobs.0.lock().unwrap().clear();

    assert_eq!(world.process_for(Duration::ZERO).await, JobOutcome::Done);

    assert_eq!(world.worker.batches(), [4]);
    assert!(world.queued(), "the next job reads the last photo");
    world.jobs.0.lock().unwrap().clear();
    assert_eq!(world.process_for(Duration::ZERO).await, JobOutcome::Done);
    assert!(!world.queued());
    assert_eq!(world.vectors().await, 5);
}

#[tokio::test]
async fn worker_down_retries_without_failing_assets() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    assert_eq!(
        world
            .reading
            .worker(Work::Search)
            .unwrap()
            .unwrap()
            .state()
            .await,
        WorkerState::Ready
    );

    for (problem, code, after) in [
        (WorkerProblem::Internal, "ml-unavailable", None),
        (WorkerProblem::Overloaded, "ml-overloaded", None),
        (
            WorkerProblem::ModelUnavailable,
            "ml-model-unavailable",
            Some(Duration::from_secs(600)),
        ),
    ] {
        world.worker.fail_with(Some(problem));
        assert_eq!(retried(&world.process().await), (code, after));
        assert_eq!(world.row(photo).await, Some((true, 0, None)));
        assert!(world.kick().await, "it can be read at once");
    }

    world.worker.fail_with(None);
    assert_eq!(world.process().await, JobOutcome::Done);
    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn a_worker_without_the_model_is_asked_again_later() {
    let world = World::new().await;
    world.photo("Hund").await;
    world.worker.change_info(|info| info.models.clear());
    world.kick().await;

    let outcome = world.process().await;

    let later = Some(Duration::from_secs(600));
    assert_eq!(retried(&outcome), ("ml-model-mismatch", later));
    assert_eq!(world.worker.requests(CALL), 0);
}

#[tokio::test]
async fn a_vector_of_another_dimension_is_not_stored() {
    let world = World::of_dimension(768).await;
    let photo = world.photo("Hund").await;
    world.kick().await;

    let outcome = world.process().await;

    assert_eq!(retried(&outcome), ("ml-unavailable", None));
    assert_eq!(world.vectors().await, 0);
    assert_eq!(world.documents(), []);
    assert_eq!(world.row(photo).await, Some((true, 0, None)));
}

/// Makes every photo that waits for its next attempt due.
const NOW: &str = "UPDATE m_photos.ml_asset_state SET next_attempt_at = now() \
                   WHERE needed AND $1 IS NOT NULL";

#[tokio::test]
async fn a_photo_that_breaks_the_worker_does_not_stop_the_others() {
    let world = World::new().await;
    world.worker.break_at("Absturz", &[]);
    let bad = world.photo("Absturz").await;
    let mut good = Vec::new();
    for _ in 0..3 {
        good.push(world.photo("Hund").await);
    }
    world.kick().await;

    for failures in 1..=5 {
        assert_eq!(world.process().await, JobOutcome::Done);
        let failed = Some("worker-failed".to_owned());
        let row = Some((failures < 5, failures, failed));
        assert_eq!(world.row(bad).await, row);
        for photo in &good {
            assert_eq!(world.row(*photo).await, Some((false, 0, None)));
        }
        world.run(NOW, bad).await;
    }

    assert_eq!(world.vectors().await, 3);
    assert!(!world.kick().await, "nothing waits any more");
}

#[tokio::test]
async fn a_photo_that_ends_the_worker_is_blamed_once_it_is_back() {
    let world = World::new().await;
    world
        .worker
        .break_at("Absturz", &[Duration::from_millis(300)]);
    let bad = world.photo("Absturz").await;
    let good = world.photo("Hund").await;
    world.kick().await;

    let (budget, patience) = (Duration::from_secs(60), Duration::from_secs(20));
    let outcome = world.process_with(budget, patience).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.vector(good).await, Some(dog()));
    assert_eq!(world.row(bad).await.unwrap().1, 1);
}

#[tokio::test]
async fn a_worker_that_stays_away_blames_no_photo_and_keeps_what_was_read() {
    let world = World::new().await;
    let good = world.photo("Hund").await;
    let bad = world.photo("Absturz").await;
    world.kick().await;
    // It is back at once after the batch, and stays away after the bad photo alone.
    let away = [Duration::ZERO, Duration::from_secs(600)];
    world.worker.break_at("Absturz", &away);

    let outcome = world.process().await;

    assert_eq!(retried(&outcome), ("ml-unavailable", None));
    assert_eq!(world.vector(good).await, Some(dog()));
    assert_eq!(world.row(bad).await, Some((true, 0, None)));
}

#[tokio::test]
async fn a_worker_that_fails_at_every_picture_blames_none() {
    let world = World::new().await;
    let photos = [world.photo("Hund").await, world.photo("Hund").await];
    world.kick().await;
    world.worker.break_at("", &[]);

    let outcome = world.process().await;

    assert_eq!(retried(&outcome), ("ml-unavailable", None));
    for photo in photos {
        assert_eq!(world.row(photo).await, Some((true, 0, None)));
    }
}

#[tokio::test]
async fn fifth_invalid_image_marks_failed() {
    let world = World::new().await;
    let broken = world.photo_of(b"no picture".to_vec()).await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    let error = Some("image-invalid".to_owned());

    for failures in 1..=5 {
        assert_eq!(world.process().await, JobOutcome::Done);
        let waits = failures < 5;
        assert_eq!(
            world.row(broken).await,
            Some((waits, failures, error.clone()))
        );
        assert!(!world.kick().await, "not before its time");
        let mut tx = begin(world.test_db.db(), world.home).await;
        let minutes: f64 = sqlx::query_scalar(
            "UPDATE m_photos.ml_asset_state s SET next_attempt_at = now() \
             FROM m_photos.ml_asset_state old \
             WHERE s.asset_id = $1 AND old.asset_id = s.asset_id \
             RETURNING (extract(epoch FROM old.next_attempt_at - now()) / 60)::float8",
        )
        .bind(broken)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let expected = 4_f64.powi(i32::from(failures) - 1);
        assert!(
            (minutes - expected).abs() < 0.5,
            "{minutes} after {failures}"
        );
    }

    assert!(!world.kick().await);
    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn a_read_photo_is_queued_for_search_with_its_vector_at_its_revision() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    let broken = world.photo_of(b"no picture".to_vec()).await;
    world.kick().await;

    world.process().await;

    let revision = "SELECT max(revision) FROM m_photos.assets";
    let revision = world.count(revision).await;
    assert_eq!(world.documents(), [(photo, revision, Some(dog()))]);
    assert_eq!(world.vector(broken).await, None);
}

#[tokio::test]
async fn a_photo_the_index_cannot_take_is_read_again() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    world
        .search
        .fail
        .store(true, std::sync::atomic::Ordering::SeqCst);

    let outcome = world.process().await;

    assert_eq!(retried(&outcome), (crate::search::INDEX_FAILED, None));
    assert_eq!(world.vector(photo).await, None);
    assert_eq!(world.row(photo).await, Some((true, 0, None)));
    assert!(world.kick().await);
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
    let people = world.reading.people_in(tx, photo).await.unwrap();
    world.reading.asset_deleted(tx, photo).await.unwrap();
    sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
        .bind(photo)
        .execute(tx.conn())
        .await
        .unwrap();
    world.reading.people_left(tx, &people).await.unwrap();
}

#[tokio::test]
async fn existing_library_is_backfilled() {
    let world = World::new().await;
    let photo = world.library_photo("Hund").await;
    world.library_photo("Strand").await;
    let db = world.test_db.db();
    let (clip, _) = insert_asset(db, world.home, None, "video/mp4", "a.mp4", 4).await;
    let made = "UPDATE m_photos.assets SET state = 'ready' WHERE id = $1";
    world.run(made, clip).await;
    assert_eq!(world.rows().await, 0);

    assert!(world.kick().await);
    assert!(!world.library_is_read().await);
    assert_eq!(world.process().await, JobOutcome::Done);
    assert!(!world.kick().await);

    assert_eq!(world.vector(photo).await, Some(dog()));
    assert_eq!(world.vectors().await, 2);
    assert!(world.library_is_read().await);
}

#[tokio::test]
async fn the_library_is_added_a_page_at_a_time_newest_first() {
    let world = World::new().await;
    let oldest = world.library_photo("Hund").await;
    let many = "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
                  kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
                  taken_source) \
                SELECT household_id, \
                  ('ffffffff-0000-7000-8000-' || lpad(n::text, 12, '0'))::uuid, \
                  gen_random_uuid(), 1, 'managed', 'photo', 'image/jpeg', 4, 'a.jpg', '', 'ready', \
                  now(), now(), 'mtime' \
                FROM m_photos.assets, generate_series(1, 2499) n WHERE id = $1";
    world.run(many, oldest).await;

    for _ in 0..2 {
        world.kick().await;
        assert_eq!(world.rows().await, 1000, "no more while so many wait");
    }
    assert_eq!(world.row(oldest).await, None);
    let first = "SELECT split_part(asset_id::text, '-', 5)::bigint FROM m_photos.ml_asset_state \
                 ORDER BY from_library, next_attempt_at, asset_id LIMIT 1";
    assert_eq!(world.count(first).await, 2499);

    let read = "UPDATE m_photos.ml_asset_state SET needed = false WHERE $1 IS NOT NULL";
    for rows in [2000, 2500] {
        world.run(read, oldest).await;
        world.kick().await;
        assert_eq!(world.rows().await, rows);
        assert!(!world.library_is_read().await);
    }
}

#[tokio::test]
async fn reading_goes_on_after_a_restart() {
    let mut world = World::new().await;
    for _ in 0..6 {
        world.library_photo("Hund").await;
    }
    world.kick().await;
    world.process_for(Duration::ZERO).await;
    // The server stops in the middle of the next batch.
    let claimed = "UPDATE m_photos.ml_asset_state SET claim_token = $1, \
                     claimed_until = now() - interval '1 second' WHERE needed";
    world.run(claimed, Uuid::now_v7()).await;
    world.reading = Reading::new(world.reading.store.clone());
    world.reading.configure(&world.configuration).unwrap();

    assert!(world.kick().await);
    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.worker.batches(), [4, 2]);
    assert_eq!(world.vectors().await, 6);
}

#[tokio::test]
async fn photo_trashed_while_due_is_processed_after_restore() {
    let world = World::new().await;
    let photo = world.library_photo("Hund").await;
    world.kick().await;
    let trash = "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1";
    world.run(trash, photo).await;
    world.process().await;
    assert!(!world.kick().await, "nothing to read in the trash");
    assert!(world.library_is_read().await);

    let restore = "UPDATE m_photos.assets SET trashed_at = NULL WHERE id = $1";
    world.run(restore, photo).await;
    assert!(world.kick().await);
    world.process().await;

    assert_eq!(world.vector(photo).await, Some(dog()));
    assert_eq!(world.row(photo).await, Some((false, 0, None)));
}

#[tokio::test]
async fn a_preview_that_storage_lost_counts_as_a_failure() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    let lost = "UPDATE m_photos.derivatives SET blob_hash = repeat('0', 64) WHERE asset_id = $1";
    world.run(lost, photo).await;
    world.kick().await;

    world.process().await;

    let failed = Some((true, 1, Some("preview-unreadable".to_owned())));
    assert_eq!(world.row(photo).await, failed);
    assert!(!world.kick().await, "it is not asked for every minute");
}

#[tokio::test]
async fn unreadable_photo_does_not_keep_the_first_reading_open() {
    let world = World::new().await;
    let broken = world.library_photo_of(b"no picture".to_vec()).await;
    world.library_photo("Hund").await;
    world.kick().await;
    world.process().await;

    world.kick().await;

    assert!(world.row(broken).await.unwrap().0, "it is tried again");
    assert!(world.library_is_read().await);
}

#[tokio::test]
async fn later_photos_do_not_reopen_the_first_reading() {
    let world = World::new().await;
    world.kick().await;
    assert!(world.library_is_read().await, "there was no photo");

    let photo = world.photo("Hund").await;
    assert!(world.kick().await);

    assert!(world.library_is_read().await);
    assert!(world.row(photo).await.unwrap().0);
}

#[tokio::test]
async fn a_photo_the_first_pass_missed_is_added() {
    let world = World::new().await;
    let photo = world.library_photo("Hund").await;
    let on = "INSERT INTO m_photos.ml_household_state (household_id, is_on, library_after) \
              VALUES (core.current_household(), true, $1)";
    world.run(on, photo).await;

    world.kick().await;
    assert!(!world.library_is_read().await);
    assert!(world.kick().await);

    assert!(world.row(photo).await.unwrap().0);
}

#[tokio::test]
async fn without_a_worker_the_library_waits() {
    let world = World::with(json!({}), false).await;
    world.library_photo("Hund").await;

    assert!(!world.kick().await);

    assert_eq!(world.rows().await, 0);
    assert!(!world.library_is_read().await);
}

/// A photo whose preview has been waiting for `minutes`.
async fn waits_for_its_preview(world: &World, minutes: f64) -> Uuid {
    let db = world.test_db.db();
    let (asset, _) = insert_asset(db, world.home, None, "image/jpeg", "b.jpg", 4).await;
    let mut tx = begin(db, world.home).await;
    sqlx::query(
        "UPDATE m_photos.assets SET updated_at = now() - interval '1 minute' * $2 WHERE id = $1",
    )
    .bind(asset)
    .bind(minutes)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    asset
}

/// Lets the last preview of the household be three minutes old.
const NO_NEW_PREVIEW: &str = "UPDATE m_photos.derivatives \
                              SET created_at = now() - interval '3 minutes' WHERE $1 IS NOT NULL";

#[tokio::test]
async fn no_batch_while_previews_are_made() {
    let world = World::new().await;
    let photo = world.library_photo("Hund").await;
    let uploaded = waits_for_its_preview(&world, 0.0).await;
    world.run(NO_NEW_PREVIEW, photo).await;
    world.kick().await;

    assert_eq!(world.process().await, JobOutcome::Done);
    assert_eq!(world.worker.batches(), Vec::<usize>::new());
    assert!(world.kick().await, "it is asked for again");

    let made = "UPDATE m_photos.assets SET state = 'ready' WHERE id = $1";
    world.run(made, uploaded).await;
    world.process().await;
    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn a_long_backup_goes_first_though_its_photos_waited_for_an_hour() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    waits_for_its_preview(&world, 60.0).await;
    world.kick().await;

    world.process().await;

    assert_eq!(
        world.vector(photo).await,
        None,
        "a preview was made just now"
    );
}

#[tokio::test]
async fn a_stuck_preview_does_not_stop_the_reading() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    waits_for_its_preview(&world, 11.0).await;
    world.run(NO_NEW_PREVIEW, photo).await;
    world.kick().await;

    world.process().await;

    assert_eq!(world.vector(photo).await, Some(dog()));
}

/// A mounted folder is read for days, and new uploads would not be found in all that time.
#[tokio::test]
async fn mounted_photos_do_not_stop_the_reading() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.run(NO_NEW_PREVIEW, photo).await;
    let made = world.photo("Hund").await;
    let waits = waits_for_its_preview(&world, 0.0).await;
    waits_for_its_preview(&world, 11.0).await;
    let mounted = "UPDATE m_photos.assets SET origin = 'external' WHERE id = $1";
    world.run(mounted, made).await;
    world.run(mounted, waits).await;
    world.kick().await;

    world.process().await;

    assert_eq!(world.vector(photo).await, Some(dog()));
}

/// Thousands of photos of a mounted folder get their previews at once.
#[tokio::test]
async fn a_mounted_photo_waits_behind_fresh_uploads() {
    let world = World::new().await;
    let mounted = world.library_photo("Hund").await;
    world.ready_from(mounted, AssetKind::Photo, true).await;
    world.photo("Hund").await;

    // The order of the work begins with `from_library`.
    let behind = "SELECT count(*) FROM m_photos.ml_asset_state WHERE from_library";
    assert_eq!((world.rows().await, world.count(behind).await), (2, 1));
    let mounted = world.row(mounted).await;
    assert!(mounted.is_some(), "it is read too");
}

#[tokio::test]
async fn a_photo_in_the_trash_does_not_stop_the_reading() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    let gone = waits_for_its_preview(&world, 0.0).await;
    let trash = "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1";
    world.run(trash, gone).await;
    world.kick().await;

    world.process().await;

    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn nothing_is_asked_after_the_search_was_switched_off() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    let off = "UPDATE m_photos.ml_household_state SET is_on = $1 IS NULL";
    world.run(off, photo).await;

    assert_eq!(world.process().await, JobOutcome::Done);

    assert_eq!(world.worker.batches(), Vec::<usize>::new());
}

#[tokio::test]
async fn new_photos_are_read_before_the_library() {
    let world = World::new().await;
    for _ in 0..5 {
        world.library_photo("Hund").await;
    }
    world.kick().await;
    let new = world.photo("Strand").await;

    world.process_for(Duration::ZERO).await;

    assert_eq!(world.worker.batches(), [4]);
    assert!(world.vector(new).await.is_some());
}

#[tokio::test]
async fn library_batches_rest_as_long_as_they_took() {
    let world = World::new().await;
    for _ in 0..5 {
        world.library_photo("Hund").await;
    }
    world.kick().await;
    let started = tokio::time::Instant::now();
    let slow = Duration::from_millis(400);

    let outcome = world.during(tokio::time::sleep(slow)).await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.worker.batches(), [4, 1]);
    assert!(started.elapsed() >= 2 * slow);
}

#[tokio::test]
async fn the_next_job_waits_for_the_rest_that_does_not_fit_in_this_one() {
    let world = World::new().await;
    for _ in 0..5 {
        world.library_photo("Hund").await;
    }
    world.kick().await;
    world.jobs.0.lock().unwrap().clear();
    let before = OffsetDateTime::now_utc();

    world.process_for(Duration::ZERO).await;

    let jobs = std::mem::take(&mut *world.jobs.0.lock().unwrap());
    assert!(jobs[0].run_at.unwrap() > before);

    for _ in 0..5 {
        world.photo("Hund").await;
    }
    world.process_for(Duration::ZERO).await;
    let jobs = std::mem::take(&mut *world.jobs.0.lock().unwrap());
    assert_eq!(jobs[0].run_at, None, "new photos need no rest");
}

#[tokio::test]
async fn switching_off_removes_vectors_state_and_the_vectors_of_the_documents() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.library_photo("Strand").await;
    world.kick().await;
    world.process().await;
    let waiting = world.photo("Hund").await;
    let revisions = world.documents();
    assert_eq!(revisions.len(), 2);

    world.switch(false);
    let start = world.kick_to_forget().await.unwrap();
    assert!(!world.queued());
    // A document that was built just before still reaches the queue, and is replaced.
    assert!(start > OffsetDateTime::now_utc() + Duration::from_secs(20));
    world.forget().await;

    assert_eq!(world.left().await, 0);
    let documents = world.documents();
    let without = revisions
        .into_iter()
        .map(|(id, revision, _)| (id, revision, None));
    assert_eq!(documents, without.collect::<Vec<_>>());
    assert!(documents.iter().any(|(id, ..)| *id == photo));
    assert_eq!(world.row(waiting).await, None);
    assert_eq!(world.kick_to_forget().await, None, "nothing is left");
}

#[tokio::test]
async fn more_vectors_than_one_step_deletes_are_all_deleted() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    let copies = "INSERT INTO m_photos.ml_asset_embeddings \
                    (household_id, asset_id, model_key, asset_revision, embedding) \
                  SELECT core.current_household(), $1, 'older@' || n, 1, '{1}' \
                  FROM generate_series(1, 450) n";
    world.run(copies, photo).await;
    world.kick().await;

    world.switch(false);
    world.kick().await;
    world.forget().await;

    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn other_household_keeps_its_vectors() {
    let mut world = World::new().await;
    world.photo("Hund").await;
    world.kick().await;
    world.process().await;
    let home = world.home;
    world.home = household(world.test_db.db(), "Others").await;
    let theirs = world.photo("Hund").await;
    world.kick().await;
    world.process().await;
    let others = std::mem::replace(&mut world.home, home);

    world.switch(false);
    world.kick().await;
    world.forget().await;

    assert_eq!(world.left().await, 0);
    world.home = others;
    assert_eq!(world.vector(theirs).await, Some(dog()));
    assert_eq!(world.left().await, 3);
}

#[tokio::test]
async fn switching_off_works_without_a_worker() {
    let world = World::with(json!({}), false).await;
    let photo = world.photo("Hund").await;
    world.run(VECTOR, photo).await;
    world.kick().await;

    world.switch(false);
    assert!(world.kick_to_forget().await.is_some());
    world.forget().await;

    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn switched_off_before_the_first_kick_leaves_no_row() {
    let world = World::new().await;
    world.photo("Hund").await;

    world.switch(false);
    assert!(world.kick_to_forget().await.is_some());
    world.forget().await;

    assert_eq!(world.left().await, 0);
}

#[tokio::test]
async fn switching_on_again_reads_the_library_again() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    world.process().await;
    world.kick().await;
    assert!(world.library_is_read().await);
    world.switch(false);
    world.kick().await;

    // On again before the deletion ran: that ends first.
    world.switch(true);
    assert!(world.kick_to_forget().await.is_some());
    assert!(!world.queued());
    world.forget().await;
    assert_eq!(world.left().await, 0);

    assert!(world.kick().await);
    assert!(!world.library_is_read().await);
    world.process().await;
    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn a_late_deletion_leaves_what_was_read_since() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;
    world.process().await;

    world.forget().await;

    assert_eq!(world.vector(photo).await, Some(dog()));
}

#[tokio::test]
async fn results_from_before_the_deletion_are_discarded_though_it_is_on_again() {
    let world = World::new().await;
    let photo = world.photo("Hund").await;
    world.kick().await;

    let outcome = world
        .during(async {
            world.switch(false);
            world.kick().await;
            world.forget().await;
            world.switch(true);
            world.kick().await;
        })
        .await;

    assert_eq!(outcome, JobOutcome::Done);
    assert_eq!(world.worker.batches(), [1, 1], "it was read again");
    assert_eq!(world.vector(photo).await, Some(dog()));
}

async fn worker_state(world: &World) -> PhotosWorkerState {
    let status = world.reading.status(&world.scope(), true).await.unwrap();
    status.worker.unwrap().state
}

#[tokio::test]
async fn a_worker_that_answers_again_is_not_silent_any_more() {
    let mut world = World::new().await;
    world.kick().await;
    let silent = "SELECT count(worker_silent_since) FROM m_photos.ml_household_state";
    assert_eq!(world.count(silent).await, 0);

    let there = world.reading.clone();
    let gone = json!({"ml_url": "http://127.0.0.1:1", "ml_token": TOKEN});
    world.reading = Reading::new(there.store.clone());
    let gone = PhotosConfig::parse(&gone).unwrap();
    world.reading.configure(&gone).unwrap();
    world.kick().await;
    assert_eq!(world.count(silent).await, 1);
    let since = "SELECT count(*) FROM m_photos.ml_household_state \
                 WHERE worker_silent_since < now() - interval '9 minutes'";
    let earlier = "UPDATE m_photos.ml_household_state \
                   SET worker_silent_since = now() - interval '9 minutes 30 seconds' \
                   WHERE $1 IS NOT NULL";
    world.run(earlier, Uuid::nil()).await;
    world.kick().await;
    assert_eq!(world.count(since).await, 1, "the first time counts");
    assert_eq!(worker_state(&world).await, PhotosWorkerState::Degraded);

    world.reading = there;
    world.kick().await;
    assert_eq!(world.count(silent).await, 0);
    assert_eq!(worker_state(&world).await, PhotosWorkerState::Ready);
}
