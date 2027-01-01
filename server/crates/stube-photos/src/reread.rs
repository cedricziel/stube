//! `photos.reread`: reads the camera data of HEIC and AVIF photos again, once, when their date
//! came from the file name or the file's time.
//!
//! Files without the optional `Exif` marker were taken for files without camera data, so their
//! photos sit at the wrong date. The job runs every hour per household, [`PAGE`] photos at a
//! time, each in a transaction of its own, and the next page [`PAUSE`] later. A photo that was
//! read carries the version it was read with, so a restart continues and none is read twice. One
//! that cannot be read now is passed over and tried by the next hourly run, after a day once a
//! day. Only what the photo
//! lacks is filled in; nothing is written to the file and no picture is made again.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::blobs::ByteRange;
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx};
use time::{OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::derive::cancellation_requested;
use crate::extract::{
    HEADER_BYTES, HEADER_LIMIT, collect, load_overrides, permanent, read_exif, retry,
};
use crate::meta::TakenSource;
use crate::meta::precedence::{Resolved, Sources, resolve};

const KIND: &str = "photos.reread";

/// The version of the rules camera data is read with, stored as `assets.exif_version`.
pub(crate) const VERSION: i16 = 1;

/// The most photos one job reads.
const PAGE: usize = 20;

/// How long the next page waits, so that other work gets its turn.
const PAUSE: Duration = Duration::from_secs(2);

/// A photo to read: not in the trash, and not waiting for its first reading.
macro_rules! due {
    () => {
        "exif_version = 0 AND kind = 'photo' AND taken_source IN ('file-name', 'file-time') \
         AND (media_type IN ('image/heic', 'image/heif', 'image/avif') \
           OR (media_type = 'application/octet-stream' AND file_name ~* '\\.(hei[cf]|avif)$')) \
         AND state <> 'pending' AND trashed_at IS NULL"
    };
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Payload {
    /// The last photo of the page before; the first page of a run has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Uuid>,
}

impl JobPayload for Payload {
    const KIND: &'static str = KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(
            KIND,
            Arc::new(Reread {
                context,
                page: PAGE,
            }),
        )
        .queue("photos")
        .priority(-1)
        .lease(Duration::from_secs(300))
        .max_attempts(3),
    );
    contributions.add(RecurringJob::new(KIND, KIND, "23 * * * *").per_household());
}

struct Reread {
    context: Arc<OnceLock<ModuleCtx>>,
    page: usize,
}

impl JobHandler for Reread {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let (context, page) = (self.context.clone(), self.page);
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<Payload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            match read_page(ctx, &job, payload.after, page).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

#[derive(Debug, sqlx::FromRow)]
struct Photo {
    id: Uuid,
    file_id: Uuid,
    file_name: String,
    content_version: i64,
    revision: i64,
    size: i64,
}

/// What came of one photo.
#[derive(Debug)]
enum Reading {
    /// It has no camera data.
    Nothing,
    /// It cannot be read now, or its file was just replaced.
    Later,
    Found(Box<Resolved>),
}

/// Reads the photos after `after`, up to `page`; with a full page, queues the next.
async fn read_page(
    ctx: &ModuleCtx,
    job: &JobCtx,
    after: Option<Uuid>,
    page: usize,
) -> Result<(), JobOutcome> {
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let enabled = ctx
        .household_modules()
        .is_enabled(scope.household(), crate::MODULE_ID)
        .await
        .map_err(|_| retry("module-state"))?;
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let photos = if enabled {
        due(&mut tx, after, page)
            .await
            .map_err(|_| retry("database"))?
    } else {
        Vec::new()
    };
    tx.commit().await.map_err(|_| retry("database"))?;
    for photo in &photos {
        if cancellation_requested(job) {
            return Err(retry("cancelled"));
        }
        let reading = read(ctx, &scope, photo).await?;
        keep(ctx, &scope, photo, reading).await?;
    }
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    if let Some(last) = photos.last().filter(|_| photos.len() == page) {
        let next = EnqueueRequest::typed(&Payload {
            after: Some(last.id),
        })
        .map_err(|_| permanent("payload"))?
        // One chain is enough when the hourly run starts another.
        .dedup_key(KIND)
        .run_at(OffsetDateTime::now_utc() + PAUSE);
        ctx.jobs()
            .map_err(|_| retry("jobs-unavailable"))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|_| retry("reread-enqueue"))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))
}

async fn due(
    tx: &mut HouseholdTx,
    after: Option<Uuid>,
    page: usize,
) -> Result<Vec<Photo>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT id, file_id, file_name, content_version, revision, size FROM m_photos.assets \
         WHERE household_id = $1 AND ($2::uuid IS NULL OR id > $2) AND ",
        due!(),
        // After a day only the run in the hour it first failed in tries it.
        " AND (exif_failed_at IS NULL OR exif_failed_at > now() - interval '1 day' \
           OR date_part('hour', exif_failed_at AT TIME ZONE 'UTC') \
              = date_part('hour', now() AT TIME ZONE 'UTC')) \
          ORDER BY id LIMIT $3"
    ))
    .bind(tx.household())
    .bind(after)
    .bind(i64::try_from(page).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
}

/// The camera data of `photo`'s file, resolved with what the member set by hand.
async fn read(ctx: &ModuleCtx, scope: &TxScope, photo: &Photo) -> Result<Reading, JobOutcome> {
    let Ok(file) = GlobalId::from_parts("files", "file", photo.file_id) else {
        return Ok(Reading::Nothing);
    };
    let range = ByteRange::Bounded {
        first: 0,
        last: HEADER_BYTES.saturating_sub(1),
    };
    let content = ctx.content().map_err(|_| retry("content-unavailable"))?;
    // Also "not found": that is the answer while the household has Files turned off.
    let Ok(read) = content.read(scope, &file, range).await else {
        return Ok(Reading::Later);
    };
    // Another size: the file was replaced, and its event, which extracts again, is on its way.
    if u64::try_from(photo.size).ok() != Some(read.meta.size) {
        return Ok(Reading::Later);
    }
    let (size, etag) = (read.meta.size, read.meta.etag.clone());
    let modified_at = read.meta.modified_at;
    let Ok(head) = collect(read.body, HEADER_LIMIT).await else {
        return Ok(Reading::Later);
    };
    let exif = match read_exif(content, scope, &file, &etag, size, &head).await {
        Ok(Some(exif)) => exif,
        Ok(None) => return Ok(Reading::Nothing),
        Err(_) => return Ok(Reading::Later),
    };
    let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
    let overrides = load_overrides(&mut tx, photo.id)
        .await
        .map_err(|_| retry("database"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    Ok(Reading::Found(Box::new(resolve(&Sources {
        overrides: overrides.as_ref(),
        sidecar: None,
        embedded: None,
        exif: Some(&exif),
        video: None,
        file_name: &photo.file_name,
        file_time: modified_at.to_offset(UtcOffset::UTC),
    }))))
}

/// Marks `photo` as read and fills in what was found, unless it changed since it was listed;
/// then the next run reads it. A sidecar or embedded XMP already gave what the row holds, so
/// only the date, which came from neither, is replaced.
async fn keep(
    ctx: &ModuleCtx,
    scope: &TxScope,
    photo: &Photo,
    reading: Reading,
) -> Result<(), JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
    let found = match reading {
        Reading::Found(found) => found,
        Reading::Nothing | Reading::Later => {
            let read = matches!(reading, Reading::Nothing);
            sqlx::query(
                "UPDATE m_photos.assets SET \
                   exif_version = CASE WHEN $4 THEN $5 ELSE exif_version END, \
                   exif_failed_at = CASE WHEN $4 THEN NULL ELSE now() END \
                 WHERE household_id = $1 AND id = $2 AND content_version = $3 \
                   AND ($4 OR exif_failed_at IS NULL)",
            )
            .bind(tx.household())
            .bind(photo.id)
            .bind(photo.content_version)
            .bind(read)
            .bind(VERSION)
            .execute(tx.conn())
            .await
            .map_err(|_| retry("database"))?;
            return tx.commit().await.map_err(|_| retry("database"));
        }
    };
    let Some(revision) = fill(&mut tx, photo, *found)
        .await
        .map_err(|_| retry("database"))?
    else {
        return Ok(());
    };
    let subject = GlobalId::from_parts("photos", "asset", photo.id)
        .map_err(|_| permanent("invalid-asset-id"))?;
    let change = serde_json::json!({"revision": revision, "change": "metadata"}).to_string();
    ctx.events()
        .map_err(|_| retry("events-unavailable"))?
        .publish(
            &mut tx,
            NewEvent::new("dev.stube.photos.asset.updated", subject, change)
                .subject_version(revision),
        )
        .await
        .map_err(|_| retry("event-publish"))?;
    crate::search::settle(ctx, &mut tx, &[photo.id])
        .await
        .map_err(|_| retry(crate::search::INDEX_FAILED))?;
    tx.commit().await.map_err(|_| retry("database"))
}

/// Stores `found` on `photo`; the new revision, or none when the photo changed meanwhile.
async fn fill(
    tx: &mut HouseholdTx,
    photo: &Photo,
    found: Resolved,
) -> Result<Option<i64>, sqlx::Error> {
    let real = |value: Option<f64>| value.and_then(crate::extract::to_f32);
    let place = found
        .geo
        .map_or_default(|geo| crate::place::find(geo.latitude, geo.longitude));
    sqlx::query_scalar(concat!(
        "UPDATE m_photos.assets SET exif_version = $5, exif_failed_at = NULL, \
           taken_local = CASE WHEN $6 THEN $7 ELSE taken_local END, \
           taken_at = CASE WHEN $6 THEN $8 ELSE taken_at END, \
           tz_offset_min = CASE WHEN $6 THEN $9 ELSE tz_offset_min END, \
           tz_known = CASE WHEN $6 THEN $10 ELSE tz_known END, \
           taken_source = CASE WHEN $6 THEN $11 ELSE taken_source END, \
           latitude = COALESCE(latitude, $12), \
           longitude = CASE WHEN latitude IS NULL THEN $13 ELSE longitude END, \
           altitude = CASE WHEN latitude IS NULL THEN $14 ELSE altitude END, \
           place_city = CASE WHEN latitude IS NULL THEN $15 ELSE place_city END, \
           place_region = CASE WHEN latitude IS NULL THEN $16 ELSE place_region END, \
           place_country = CASE WHEN latitude IS NULL THEN $17 ELSE place_country END, \
           place_geoname = CASE WHEN latitude IS NULL THEN $18 ELSE place_geoname END, \
           place_version = CASE WHEN latitude IS NULL THEN $19 ELSE place_version END, \
           description = COALESCE(description, $20), \
           camera_make = COALESCE(camera_make, $21), camera_model = COALESCE(camera_model, $22), \
           lens = COALESCE(lens, $23), f_number = COALESCE(f_number, $24), \
           exposure_s = COALESCE(exposure_s, $25), iso = COALESCE(iso, $26), \
           focal_mm = COALESCE(focal_mm, $27), revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $3 AND revision = $4 AND ",
        due!(),
        " RETURNING revision"
    ))
    .bind(tx.household())
    .bind(photo.id)
    .bind(photo.content_version)
    .bind(photo.revision)
    .bind(VERSION)
    .bind(found.taken.source == TakenSource::Exif)
    .bind(found.taken.local)
    .bind(found.taken.instant())
    .bind(found.taken.offset.map(UtcOffset::whole_minutes))
    .bind(found.taken.tz_known())
    .bind(found.taken.source.as_str())
    .bind(found.geo.map(|geo| geo.latitude))
    .bind(found.geo.map(|geo| geo.longitude))
    .bind(real(found.geo.and_then(|geo| geo.altitude)))
    .bind(place.city)
    .bind(place.region)
    .bind(place.country)
    .bind(place.geoname)
    .bind(crate::place::VERSION)
    .bind(found.description)
    .bind(found.make)
    .bind(found.model)
    .bind(found.lens)
    .bind(real(found.f_number))
    .bind(real(found.exposure_s))
    .bind(found.iso.and_then(|iso| i32::try_from(iso).ok()))
    .bind(real(found.focal_mm))
    .fetch_optional(tx.conn())
    .await
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    use bytes::Bytes;
    use futures_util::StreamExt as _;
    use stube_sdk::content::{Content, ContentMeta, ContentRead};
    use stube_sdk::contributions::collect;
    use stube_sdk::jobs::JobId;
    use stube_sdk::{CoreProblem, HouseholdId, Problem};
    use time::PrimitiveDateTime;
    use time::macros::datetime;

    use super::*;
    use crate::extract::tests::{
        EventRecorder, JobControl, JobsRecorder, MemoryBlobs, context_with_services,
    };
    use crate::test_support::{begin, household, migrated};

    const HEIC: &[u8] = include_bytes!("../testdata/exif-without-marker.heic");
    const AVIF: &[u8] = include_bytes!("../testdata/exif-without-marker.avif");
    /// The date [`Home::photo`] gives: that of the file.
    const FILE_DATE: PrimitiveDateTime = datetime!(2026-03-04 05:06);
    /// The date in the camera data of both samples.
    const CAMERA_DATE: PrimitiveDateTime = datetime!(2025-07-14 15:16:17);

    /// The files that can be read, and which were asked for.
    #[derive(Debug, Default)]
    struct Disk {
        files: Mutex<BTreeMap<Uuid, Vec<u8>>>,
        asked: Mutex<Vec<Uuid>>,
    }

    impl Content for Disk {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            file: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                self.asked.lock().unwrap().push(file.uuid());
                let Some(bytes) = self.files.lock().unwrap().get(&file.uuid()).cloned() else {
                    return Err(Problem::core(CoreProblem::NotReady));
                };
                let size = bytes.len() as u64;
                let range = range.resolve(size).unwrap();
                let meta = ContentMeta::new(size, None, "etag".to_owned(), FILE_DATE.assume_utc());
                let part =
                    usize::try_from(range.start).unwrap()..usize::try_from(range.end).unwrap();
                let body = Bytes::copy_from_slice(&bytes[part]);
                let body = futures_util::stream::once(async move { Ok(body) });
                Ok(ContentRead::new(meta, range, body.boxed()))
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
        events: Arc<EventRecorder>,
    }

    #[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
    struct Row {
        taken_local: PrimitiveDateTime,
        tz_offset_min: Option<i16>,
        taken_source: String,
        latitude: Option<f64>,
        place_city: Option<String>,
        description: Option<String>,
        camera_model: Option<String>,
        state: String,
        revision: i64,
        exif_version: i16,
    }

    impl Home {
        async fn new() -> Self {
            let db = migrated().await;
            let id = household(db.db(), "A").await;
            Self {
                db,
                id,
                disk: Arc::default(),
                events: Arc::default(),
            }
        }

        /// A photo from before the reader knew files without the marker; `bytes` are its file,
        /// none when the disk is away.
        async fn photo(&self, name: &str, media_type: &str, bytes: Option<&[u8]>) -> Uuid {
            let (id, file) = (Uuid::now_v7(), Uuid::now_v7());
            let mut tx = begin(self.db.db(), self.id).await;
            sqlx::query(
                "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
                 kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
                 taken_source) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
                 $3, $4, $5, 'Trips', 'ready', $6, $7, 'file-time')",
            )
            .bind(id)
            .bind(file)
            .bind(media_type)
            .bind(i64::try_from(bytes.unwrap_or(HEIC).len()).unwrap())
            .bind(name)
            .bind(FILE_DATE)
            .bind(FILE_DATE.assume_utc())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if let Some(bytes) = bytes {
                let mut files = self.disk.files.lock().unwrap();
                files.insert(file, bytes.to_vec());
            }
            id
        }

        async fn heic(&self) -> Uuid {
            self.photo("a.heic", "image/heic", Some(HEIC)).await
        }

        /// Runs `statement` for the photo `id`, its `$1`.
        async fn change(&self, id: Uuid, statement: &'static str) {
            let mut tx = begin(self.db.db(), self.id).await;
            let done = sqlx::query(statement).bind(id).execute(tx.conn()).await;
            assert_eq!(done.unwrap().rows_affected(), 1);
            tx.commit().await.unwrap();
        }

        async fn row(&self, id: Uuid) -> Row {
            let mut tx = begin(self.db.db(), self.id).await;
            let row = sqlx::query_as("SELECT * FROM m_photos.assets WHERE id = $1")
                .bind(id)
                .fetch_one(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            row
        }

        /// One job with `payload`; the jobs it queued.
        async fn run(&self, page: usize, payload: &str) -> Vec<EnqueueRequest> {
            let jobs = Arc::new(JobsRecorder::default());
            let context = Arc::new(OnceLock::new());
            let _ = context.set(context_with_services(
                self.db.db(),
                self.disk.clone(),
                Arc::new(stube_testkit::fakes::AllModulesOn),
                jobs.clone(),
                self.events.clone(),
                Arc::new(MemoryBlobs::default()),
            ));
            let job = JobCtx::new(JobId::new(), KIND, Some(self.id), 1, Arc::new(JobControl));
            let outcome = Reread { context, page }.run(job, payload.to_owned()).await;
            assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");
            std::mem::take(&mut *jobs.0.lock().unwrap())
        }

        async fn months(&self) -> Vec<(String, i64)> {
            let mut tx = begin(self.db.db(), self.id).await;
            let months = sqlx::query_as(
                "SELECT to_char(taken_local, 'YYYY-MM') AS month, count(*) \
                 FROM m_photos.assets GROUP BY month ORDER BY month",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            months
        }
    }

    #[tokio::test]
    async fn a_photo_moves_to_the_month_it_was_taken_in() {
        let home = Home::new().await;
        let ids = [
            home.heic().await,
            home.photo("b.avif", "image/avif", Some(AVIF)).await,
            home.photo("C.HEIC", "application/octet-stream", Some(HEIC))
                .await,
        ];
        home.change(
            ids[1],
            "UPDATE m_photos.assets SET taken_source = 'file-name', origin = 'external' \
             WHERE id = $1",
        )
        .await;
        assert_eq!(home.months().await, [("2026-03".to_owned(), 3)]);

        assert_eq!(home.run(10, "{}").await.len(), 0);

        assert_eq!(home.months().await, [("2025-07".to_owned(), 3)]);
        for id in ids {
            let row = home.row(id).await;
            assert_eq!(row.taken_local, CAMERA_DATE);
            assert_eq!(row.tz_offset_min, Some(120));
            assert_eq!(row.taken_source, "exif");
            assert!((row.latitude.unwrap() - 52.52).abs() < 1e-6);
            assert_eq!(row.place_city.as_deref(), Some("Berlin"));
            assert_eq!(row.camera_model.as_deref(), Some("Camera 7"));
            assert_eq!((row.state.as_str(), row.revision), ("ready", 2));
        }
        // Apps hear of it the way they hear of any change of a photo's details.
        let events = home.events.0.lock().unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0].type_, "dev.stube.photos.asset.updated");
        assert_eq!(events[0].subject.uuid(), ids[0]);
        assert_eq!(events[0].subject_version, Some(2));
    }

    #[tokio::test]
    async fn a_large_photo_with_its_camera_data_behind_the_picture_moves_too() {
        let home = Home::new().await;
        let tiff = stube_image_size::heif::exif(HEIC).unwrap();
        let item = [&[0; 4], tiff].concat();
        let large = stube_testkit::media::heic_with_exif_item_amid(&item, 5 << 20, 0);
        let id = home.photo("a.heic", "image/heic", Some(&large)).await;

        home.run(10, "{}").await;

        assert_eq!(home.row(id).await.taken_local, CAMERA_DATE);
    }

    #[tokio::test]
    async fn what_a_member_set_by_hand_stays() {
        let home = Home::new().await;
        let dated = home.heic().await;
        home.change(
            dated,
            "INSERT INTO m_photos.asset_overrides (household_id, asset_id, updated_by, taken_local) \
             VALUES (core.current_household(), $1, $1, '2020-02-02 02:02')",
        )
        .await;
        home.change(
            dated,
            "UPDATE m_photos.assets SET taken_local = '2020-02-02 02:02', \
             taken_source = 'override' WHERE id = $1",
        )
        .await;
        let described = home.heic().await;
        home.change(
            described,
            "INSERT INTO m_photos.asset_overrides \
             (household_id, asset_id, updated_by, description, latitude, longitude) \
             VALUES (core.current_household(), $1, $1, 'Ours', 41.9, 12.5)",
        )
        .await;
        home.change(
            described,
            "UPDATE m_photos.assets SET description = 'Ours', latitude = 41.9, longitude = 12.5, \
             place_city = 'Rome' WHERE id = $1",
        )
        .await;
        let nowhere = home.heic().await;
        home.change(
            nowhere,
            "INSERT INTO m_photos.asset_overrides (household_id, asset_id, updated_by, location_cleared) \
             VALUES (core.current_household(), $1, $1, true)",
        )
        .await;
        let before = home.row(dated).await;

        home.run(10, "{}").await;

        assert_eq!(home.row(dated).await, before);
        let row = home.row(described).await;
        assert_eq!(row.taken_local, CAMERA_DATE);
        assert_eq!(row.description.as_deref(), Some("Ours"));
        assert_eq!(row.latitude, Some(41.9));
        assert_eq!(row.place_city.as_deref(), Some("Rome"));
        let row = home.row(nowhere).await;
        assert_eq!(row.taken_local, CAMERA_DATE);
        assert_eq!((row.latitude, row.place_city), (None, None));
    }

    #[tokio::test]
    async fn what_a_sidecar_gave_stays() {
        let home = Home::new().await;
        let id = home.heic().await;
        home.change(
            id,
            "UPDATE m_photos.assets SET description = 'Beside it', latitude = 41.9, \
             longitude = 12.5, place_city = 'Rome', camera_model = 'Other' WHERE id = $1",
        )
        .await;

        home.run(10, "{}").await;

        let row = home.row(id).await;
        assert_eq!(row.taken_local, CAMERA_DATE);
        assert_eq!(row.description.as_deref(), Some("Beside it"));
        assert_eq!(row.latitude, Some(41.9));
        assert_eq!(row.place_city.as_deref(), Some("Rome"));
        assert_eq!(row.camera_model.as_deref(), Some("Other"));
    }

    #[tokio::test]
    async fn a_file_without_camera_data_changes_nothing_and_is_read_once() {
        let home = Home::new().await;
        let id = home.photo("a.heic", "image/heic", Some(b"broken")).await;
        let before = home.row(id).await;

        home.run(10, "{}").await;
        home.run(10, "{}").await;

        let read = Row {
            exif_version: VERSION,
            ..before
        };
        assert_eq!(home.row(id).await, read);
        assert_eq!(home.disk.asked.lock().unwrap().len(), 1);
        assert!(home.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_photo_in_the_trash_or_on_a_disk_that_is_away_does_not_hold_up_the_others() {
        let home = Home::new().await;
        let away = home.photo("away.heic", "image/heic", None).await;
        let trashed = home.heic().await;
        home.change(
            trashed,
            "UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1",
        )
        .await;
        let good = home.heic().await;
        let before = (home.row(away).await, home.row(trashed).await);

        let next = home.run(1, "{}").await;
        assert_eq!(next.len(), 1);
        home.run(1, &next[0].payload).await;

        assert_eq!(home.row(good).await.taken_local, CAMERA_DATE);
        assert_eq!((home.row(away).await, home.row(trashed).await), before);

        // The next hourly run reads them, once the disk is back and the photo restored.
        let file: Uuid = home.disk.asked.lock().unwrap()[0];
        home.disk.files.lock().unwrap().insert(file, HEIC.to_vec());
        home.change(
            trashed,
            "UPDATE m_photos.assets SET trashed_at = NULL WHERE id = $1",
        )
        .await;
        home.run(10, "{}").await;
        assert_eq!(home.row(away).await.taken_local, CAMERA_DATE);
        assert_eq!(home.row(trashed).await.taken_local, CAMERA_DATE);
    }

    #[tokio::test]
    async fn a_photo_that_cannot_be_read_for_a_day_is_tried_once_a_day() {
        let home = Home::new().await;
        let id = home.photo("away.heic", "image/heic", None).await;
        let asked = || home.disk.asked.lock().unwrap().len();

        home.run(10, "{}").await;
        home.run(10, "{}").await;
        assert_eq!(asked(), 2, "every hour on the first day");

        home.change(
            id,
            "UPDATE m_photos.assets SET exif_failed_at = now() - interval '50 hours' WHERE id = $1",
        )
        .await;
        home.run(10, "{}").await;
        assert_eq!(asked(), 2, "not in another hour of the third day");

        home.change(
            id,
            "UPDATE m_photos.assets SET exif_failed_at = now() - interval '48 hours' WHERE id = $1",
        )
        .await;
        home.run(10, "{}").await;
        assert_eq!(asked(), 3, "in the same hour");
    }

    #[tokio::test]
    async fn a_library_is_read_page_by_page_and_each_photo_once() {
        let home = Home::new().await;
        for _ in 0..5 {
            home.heic().await;
        }

        let next = home.run(2, "{}").await;
        assert_eq!(home.disk.asked.lock().unwrap().len(), 2);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].kind, KIND);
        assert_eq!(next[0].dedup_key.as_deref(), Some(KIND));
        assert!(next[0].run_at.unwrap() > OffsetDateTime::now_utc());

        // The server restarted and lost its place: a new run goes on with the rest.
        assert_eq!(home.run(10, "{}").await.len(), 0);
        home.run(10, "{}").await;
        assert_eq!(home.months().await, [("2025-07".to_owned(), 5)]);
        let mut asked = home.disk.asked.lock().unwrap().clone();
        asked.sort();
        asked.dedup();
        assert_eq!((asked.len(), home.disk.asked.lock().unwrap().len()), (5, 5));
    }

    #[tokio::test]
    async fn other_photos_are_not_read() {
        let home = Home::new().await;
        home.photo("a.jpg", "image/jpeg", Some(HEIC)).await;
        home.photo("a.bin", "application/octet-stream", Some(HEIC))
            .await;
        for statement in [
            "UPDATE m_photos.assets SET taken_source = 'exif' WHERE id = $1",
            "UPDATE m_photos.assets SET taken_source = 'sidecar' WHERE id = $1",
            "UPDATE m_photos.assets SET state = 'pending' WHERE id = $1",
            "UPDATE m_photos.assets SET exif_version = 1 WHERE id = $1",
        ] {
            let id = home.heic().await;
            home.change(id, statement).await;
        }

        home.run(10, "{}").await;

        assert!(home.disk.asked.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_photo_that_changed_while_it_was_read_is_left_to_the_next_run() {
        let home = Home::new().await;
        let id = home.heic().await;
        let mut tx = begin(home.db.db(), home.id).await;
        let mut photo = due(&mut tx, None, 1).await.unwrap().remove(0);
        photo.revision -= 1;
        let sources = Sources {
            overrides: None,
            sidecar: None,
            embedded: None,
            exif: Some(&crate::meta::exif::parse(HEIC).unwrap()),
            video: None,
            file_name: "a.heic",
            file_time: FILE_DATE.assume_utc(),
        };

        assert_eq!(
            fill(&mut tx, &photo, resolve(&sources)).await.unwrap(),
            None
        );

        tx.commit().await.unwrap();
        assert_eq!(home.row(id).await.taken_local, FILE_DATE);
        assert_eq!(home.row(id).await.exif_version, 0);
    }

    #[test]
    fn it_runs_every_hour_for_each_household_behind_new_uploads() {
        let mut registry = stube_sdk::Registry::default();
        for capability in crate::manifest::manifest().capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos::default()))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let collected = collect(&order, &crate::test_support::unchecked_validators()).unwrap();
        let contributions = &collected.contributions;

        let schedules: Vec<_> = contributions
            .get::<RecurringJob>()
            .map(|(_, job)| (job.kind.as_str(), job.cron.as_str(), job.per_household))
            .filter(|(kind, ..)| *kind == KIND)
            .collect();
        assert_eq!(schedules, [(KIND, "23 * * * *", true)]);
        let priority = |kind: &str| {
            let mut kinds = contributions.get::<JobKind>();
            kinds.find(|(_, job)| job.kind == kind).unwrap().1.priority
        };
        assert!(priority(KIND) < priority("photos.extract"));
    }
}
