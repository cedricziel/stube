use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use stube_sdk::blobs::{ByteRange, ByteStream};
use stube_sdk::content::{Content, ContentMeta, ContentRead};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobCtx, JobId, JobOutcome};
use stube_sdk::scope::TxScope;
use stube_sdk::scratch::Scratch;
use stube_sdk::{BoxFuture, Capability, CoreProblem, GlobalId, HouseholdId, ModuleCtx, Problem};
use uuid::Uuid;

use super::{
    ATTEMPTS, MOUNTED_JOB, MountedPayload, ROOM, Run, SHARE, Share, progress, waits_for_room,
};
use crate::extract::tests::{
    JobControl, JobsRecorder, MemoryBlobs, TestScratch, context_builder, exif_jpeg, insert_asset,
    test_film_bytes, test_png_bytes,
};
use crate::test_support::{begin, household, migrated, pairing_off};

/// Files as the jobs of Photos see it: a file, or none when its disk is away.
#[derive(Debug, Default)]
struct Disk(Mutex<HashMap<Uuid, Vec<u8>>>);

impl Content for Disk {
    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        file: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async move {
            let files = self.0.lock().unwrap();
            let bytes = files
                .get(&file.uuid())
                .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
            let size = u64::try_from(bytes.len()).unwrap();
            let part = range.resolve(size).unwrap();
            let (start, end) = (part.start, part.end);
            let body = Bytes::copy_from_slice(
                &bytes[usize::try_from(start).unwrap()..usize::try_from(end).unwrap()],
            );
            let stream: ByteStream = futures_util::stream::once(async move { Ok(body) }).boxed();
            let meta = ContentMeta::new(
                size,
                Some("image/jpeg".to_owned()),
                "etag-v1".to_owned(),
                time::macros::datetime!(2026-03-04 05:06 UTC),
            );
            Ok(ContentRead::new(meta, start..end, stream))
        })
    }

    fn read_for<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
}

struct Home {
    db: stube_db::testing::TestDb,
    id: HouseholdId,
    disk: Arc<Disk>,
    jobs: Arc<JobsRecorder>,
    blobs: Arc<MemoryBlobs>,
    scratch: Arc<TestScratch>,
    ctx: ModuleCtx,
}

/// `(state, camera, attempts)` of a photo.
type Photo = (String, Option<String>, i16);

fn waiting() -> Photo {
    ("pending".to_owned(), None, 0)
}

impl Home {
    async fn new() -> Self {
        Self::with_config(pairing_off()).await
    }

    /// With stand-ins for the decoders, whose preview is the photo itself.
    async fn with_decoders() -> Self {
        let runner = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../stube/tests/data/photos-reading/runner.sh"
        );
        let mut config = pairing_off();
        config["vips_path"] = "/usr/bin/true".into();
        config["sandbox_runner_path"] = runner.into();
        Self::with_config(config).await
    }

    async fn with_config(config: serde_json::Value) -> Self {
        let db = migrated().await;
        let id = household(db.db(), "Mounted photos").await;
        let (disk, jobs) = (Arc::new(Disk::default()), Arc::new(JobsRecorder::default()));
        let blobs = Arc::new(MemoryBlobs::default());
        let scratch = Arc::new(TestScratch::new());
        let service: Arc<dyn Scratch> = scratch.clone();
        let ctx = context_builder(
            config,
            db.db(),
            disk.clone(),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            jobs.clone(),
            Arc::default(),
            blobs.clone(),
        )
        .service(Capability::Scratch, service)
        .build()
        .unwrap();
        Self {
            db,
            id,
            disk,
            jobs,
            blobs,
            scratch,
            ctx,
        }
    }

    /// A photo as the scan of a mounted folder leaves it, taken in `year` as far as the disk
    /// knows; the disk is away.
    async fn away(&self, folder: &str, year: i32) -> (Uuid, Uuid) {
        self.add("image/jpeg", "a.jpg", folder, year).await
    }

    async fn add(&self, media_type: &str, name: &str, folder: &str, year: i32) -> (Uuid, Uuid) {
        self.add_of(exif_jpeg().len(), media_type, name, folder, year)
            .await
    }

    async fn add_of(
        &self,
        size: usize,
        media_type: &str,
        name: &str,
        folder: &str,
        year: i32,
    ) -> (Uuid, Uuid) {
        let (asset, file) = insert_asset(self.db.db(), self.id, None, media_type, name, size).await;
        let mut tx = begin(self.db.db(), self.id).await;
        sqlx::query(
            "UPDATE m_photos.assets SET origin = 'external', folder_path = $2, \
               taken_local = make_timestamp($3, 1, 1, 0, 0, 0) WHERE id = $1",
        )
        .bind(asset)
        .bind(folder)
        .bind(year)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (asset, file.uuid())
    }

    /// The same with its disk there.
    async fn photo(&self, folder: &str, year: i32) -> Uuid {
        let (asset, file) = self.away(folder, year).await;
        self.comes_back(file);
        asset
    }

    fn comes_back(&self, file: Uuid) {
        self.disk.0.lock().unwrap().insert(file, exif_jpeg());
    }

    async fn run(&self, share: Share) {
        let control = Arc::new(JobControl);
        let job = JobCtx::new(JobId::new(), MOUNTED_JOB, Some(self.id), 1, control);
        let run = Run {
            ctx: &self.ctx,
            job: &job,
            scope: job.scope().unwrap(),
            hook: None,
        };
        let outcome = run.share(MountedPayload::default(), share).await;
        assert_eq!(outcome, JobOutcome::Done);
    }

    async fn state(&self, asset: Uuid) -> Photo {
        let mut tx = begin(self.db.db(), self.id).await;
        sqlx::query_as(
            "SELECT state, camera_model, read_attempts FROM m_photos.assets WHERE id = $1",
        )
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    /// Whether the run read `asset`. Its previews need decoders that a developer's machine
    /// may lack, so only what the file says of itself is looked at.
    async fn was_read(&self, asset: Uuid) -> bool {
        self.state(asset).await.1.as_deref() == Some("Pixel 8")
    }

    async fn progress(&self) -> (i64, i64) {
        progress(&mut begin(self.db.db(), self.id).await)
            .await
            .unwrap()
    }

    fn queued(&self) -> Vec<(String, String)> {
        let jobs = self.jobs.0.lock().unwrap();
        jobs.iter()
            .map(|job| (job.kind.clone(), job.payload.clone()))
            .collect()
    }
}

#[tokio::test]
async fn a_disk_that_was_away_leaves_no_photo_failed() {
    let home = Home::new().await;
    let mut away = Vec::new();
    for folder in ["2023", "2024", "2025"] {
        for _ in 0..2 {
            away.push(home.away(folder, 2025).await);
        }
    }
    let here = home.photo("2020", 2020).await;

    for _ in 0..=ATTEMPTS {
        home.run(SHARE).await;
    }

    assert!(home.was_read(here).await);
    for (asset, file) in &away {
        assert_eq!(home.state(*asset).await, waiting());
        home.comes_back(*file);
    }
    home.run(SHARE).await;
    for (asset, _) in away {
        assert!(home.was_read(asset).await);
    }
}

#[tokio::test]
async fn a_nearly_full_disk_makes_the_reading_wait() {
    let home = Home::new().await;
    let photo = home.photo("2025", 2025).await;
    *home.blobs.1.lock().unwrap() = Some(ROOM - 1);

    for _ in 0..=ATTEMPTS {
        home.run(SHARE).await;
    }
    assert_eq!(home.state(photo).await, waiting());
    assert!(home.queued().is_empty(), "the schedule asks again");
    assert_eq!(home.progress().await, (1, 1));
    assert!(waits_for_room(home.id));

    *home.blobs.1.lock().unwrap() = Some(ROOM);
    home.run(SHARE).await;
    assert!(!waits_for_room(home.id));
    assert!(home.was_read(photo).await);
}

#[tokio::test]
async fn a_storage_that_refuses_previews_ends_the_run() {
    let home = Home::with_decoders().await;
    let mut photos = Vec::new();
    for year in [2023, 2024, 2025] {
        photos.push(home.photo("trip", year).await);
    }
    *home.blobs.2.lock().unwrap() = true;

    home.run(SHARE).await;

    let mut read = 0;
    for photo in &photos {
        let (state, _, attempts) = home.state(*photo).await;
        assert_eq!((state.as_str(), attempts), ("pending", 0));
        read += usize::from(home.was_read(*photo).await);
    }
    assert_eq!(read, 1);
    assert!(home.queued().is_empty(), "the schedule asks again");

    *home.blobs.2.lock().unwrap() = false;
    home.run(SHARE).await;
    for photo in photos {
        let ready = ("ready".to_owned(), Some("Pixel 8".to_owned()), 0);
        assert_eq!(home.state(photo).await, ready);
    }
}

#[tokio::test]
async fn a_run_ends_after_its_share_and_queues_itself() {
    let home = Home::new().await;
    let old = home.photo("2019", 2019).await;
    let new = home.photo("2025", 2025).await;

    home.run(Share {
        files: 1,
        time: Duration::from_secs(60),
    })
    .await;

    assert!(home.was_read(new).await, "the timeline shows it first");
    assert_eq!(home.state(old).await, waiting());
    let queued = home.queued();
    let [(kind, payload)] = queued.as_slice() else {
        panic!("one further run: {queued:?}");
    };
    assert_eq!(kind, MOUNTED_JOB);
    assert!(payload.contains("since\":\""), "{payload}");
}

#[tokio::test]
async fn a_photo_that_is_never_what_the_scan_saw_fails_at_last() {
    let home = Home::new().await;
    let photo = home.photo("2025", 2025).await;
    let mut tx = begin(home.db.db(), home.id).await;
    sqlx::query("UPDATE m_photos.assets SET file_etag = 'other' WHERE id = $1")
        .bind(photo)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    for attempt in 1..ATTEMPTS {
        home.run(SHARE).await;
        let expected = ("pending".to_owned(), None, attempt);
        assert_eq!(home.state(photo).await, expected);
    }
    home.run(SHARE).await;

    assert_eq!(home.state(photo).await, ("failed".to_owned(), None, 0));
}

#[tokio::test]
async fn a_mounted_photo_wakes_the_run_and_gets_no_job_of_its_own() {
    let home = Home::new().await;
    let photo = home.photo("2025", 2025).await;
    let mut tx = begin(home.db.db(), home.id).await;

    crate::extract::enqueue_extract(&home.ctx, &mut tx, photo, 1)
        .await
        .unwrap();

    let kinds: Vec<_> = home.queued().into_iter().map(|(kind, _)| kind).collect();
    assert_eq!(kinds, [MOUNTED_JOB]);
}

#[tokio::test]
async fn a_film_waits_for_scratch_space() {
    let home = Home::with_decoders().await;
    let (film, on_disk) = home
        .add_of(1 << 20, "video/mp4", "a.mp4", "2025", 2025)
        .await;
    home.comes_back(on_disk);
    let photo = home.photo("2019", 2019).await;
    // Room for the copy of the photo, but not for the film.
    *home.scratch.1.lock().unwrap() = (1 << 30) - (1 << 19);

    for _ in 0..=ATTEMPTS {
        home.run(SHARE).await;
    }
    assert_eq!(home.state(photo).await.0, "ready");
    assert_eq!(home.state(film).await, waiting());
    assert!(home.queued().is_empty(), "the schedule asks again");
    assert_eq!(home.progress().await, (2, 1));

    *home.scratch.1.lock().unwrap() = 0;
    home.run(SHARE).await;
    assert!(home.was_read(film).await);
}

#[tokio::test]
async fn films_are_read_after_the_photos() {
    let home = Home::new().await;
    let (film, on_disk) = home.add("video/mp4", "a.mp4", "2025", 2025).await;
    home.comes_back(on_disk);
    let photo = home.photo("2019", 2019).await;
    let one = Share {
        files: 1,
        time: Duration::from_secs(60),
    };

    home.run(one).await;
    assert!(home.was_read(photo).await);
    assert_eq!(home.state(film).await, waiting());

    home.run(one).await;
    assert!(home.was_read(film).await);
}

/// The whole run with the real decoders; `extract::tests` says how to run it.
#[tokio::test]
#[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
async fn derive_worker_makes_the_previews_of_a_mounted_photo() {
    let home = Home::new().await;
    let png = test_png_bytes();
    let (photo, file) = home
        .add_of(png.len(), "image/png", "a.png", "2025", 2025)
        .await;
    home.disk.0.lock().unwrap().insert(file, png.clone());

    home.run(SHARE).await;

    assert_eq!(home.state(photo).await, ("ready".to_owned(), None, 0));
    let mut tx = begin(home.db.db(), home.id).await;
    let (previews, content): (i64, Vec<u8>) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM m_photos.derivatives WHERE asset_id = $1), content_blake3 \
         FROM m_photos.assets WHERE id = $1",
    )
    .bind(photo)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert!(previews > 0);
    assert_eq!(content, blake3::hash(&png).as_bytes());
}

#[tokio::test]
#[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
async fn derive_worker_makes_the_previews_of_a_mounted_film() {
    let home = Home::new().await;
    let bytes = test_film_bytes().await;
    let (film, on_disk) = home
        .add_of(bytes.len(), "video/mp4", "a.mp4", "2025", 2025)
        .await;
    home.disk.0.lock().unwrap().insert(on_disk, bytes);

    home.run(SHARE).await;

    assert_eq!(home.state(film).await, ("ready".to_owned(), None, 0));
    let mut tx = begin(home.db.db(), home.id).await;
    let (previews, length): (i64, Option<i32>) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM m_photos.derivatives WHERE asset_id = $1), duration_ms \
         FROM m_photos.assets WHERE id = $1",
    )
    .bind(film)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert!(previews > 0);
    assert_eq!(length, Some(1000));
}
