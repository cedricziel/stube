//! `photos.waiting-check`: queues photos again that wait for their details or pictures
//! without a job, such as after an hour without storage (design SA-13).
//!
//! `photos.extract` and `photos.derive` give up after their last attempt when the file cannot
//! be read, and the photo stays `pending`. This runs every hour per household, behind the
//! other work of the queue, and reads a little of each such file before it queues anything:
//! storage that is away ends the run, and only a photo whose file can be read uses up a try.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::blobs::BLOB_CORRUPTED;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::{
    BoxFuture, ByteRange, Content, Contributions, GlobalId, ModuleCtx, Problem, TxScope,
};
use uuid::Uuid;

use crate::extract::{enqueue_extract, permanent, retry};

const CHECK_KIND: &str = "photos.waiting-check";

/// The most photos one job looks at; a longer list continues in another job.
const PAGE: i64 = 50;

/// How often a photo is queued again before it is left alone.
const TRIES: i16 = 3;

#[derive(Debug, Default, Serialize, Deserialize)]
struct CheckPayload {
    /// The last photo of the page before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<Uuid>,
}

impl JobPayload for CheckPayload {
    const KIND: &'static str = CHECK_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(
            CHECK_KIND,
            Arc::new(WaitingCheck {
                context,
                page: PAGE,
            }),
        )
        .queue("photos")
        .priority(-1)
        .lease(Duration::from_secs(120))
        .max_attempts(3),
    );
    contributions.add(RecurringJob::new(CHECK_KIND, CHECK_KIND, "11 * * * *").per_household());
}

struct WaitingCheck {
    context: Arc<OnceLock<ModuleCtx>>,
    page: i64,
}

impl JobHandler for WaitingCheck {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.context.clone();
        let page = self.page;
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<CheckPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            match check(ctx, &job, payload.after, page).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// What a small read of a photo's file says.
enum Source {
    Readable,
    /// This file is lost, whatever the others do.
    Missing,
    /// No file can be read now.
    Away,
}

async fn source(content: &dyn Content, scope: &TxScope, file: Uuid) -> Result<Source, JobOutcome> {
    let file =
        GlobalId::from_parts("files", "file", file).map_err(|_| permanent("invalid-file-id"))?;
    let first = ByteRange::Bounded { first: 0, last: 0 };
    Ok(match content.read(scope, &file, first).await {
        Ok(_) => Source::Readable,
        Err(problem) if is_lost(&problem) => Source::Missing,
        Err(_) => Source::Away,
    })
}

fn is_lost(problem: &Problem) -> bool {
    !problem.status().is_server_error() || problem.type_uri() == BLOB_CORRUPTED
}

async fn check(
    ctx: &ModuleCtx,
    job: &JobCtx,
    after: Option<Uuid>,
    page: i64,
) -> Result<(), JobOutcome> {
    let scope = job.scope().ok_or_else(|| permanent("wrong-scope"))?;
    let waiting = waiting(ctx, &scope, after, page).await?;
    let content = ctx.content().map_err(|_| retry("content-unavailable"))?;
    let mut readable = Vec::new();
    let mut away = false;
    for (asset, file) in &waiting {
        match source(content, &scope, *file).await? {
            Source::Readable => readable.push(*asset),
            Source::Missing => {}
            Source::Away => {
                away = true;
                break;
            }
        }
    }

    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    // `updated_at` moves, so the next try waits until the jobs of this one are over.
    let again: Vec<(Uuid, i64)> = sqlx::query_as(
        "UPDATE m_photos.assets SET waiting_tries = waiting_tries + 1, updated_at = now() \
         WHERE household_id = $1 AND id = ANY($2) AND state = 'pending' \
           AND trashed_at IS NULL AND waiting_tries < $3 \
         RETURNING id, content_version",
    )
    .bind(tx.household())
    .bind(&readable)
    .bind(TRIES)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database"))?;
    for (asset, version) in &again {
        enqueue_extract(ctx, &mut tx, *asset, *version)
            .await
            .map_err(|_| retry("extract-enqueue"))?;
    }
    if !away && i64::try_from(waiting.len()).is_ok_and(|found| found == page) {
        let next = CheckPayload {
            after: waiting.last().map(|(asset, _)| *asset),
        };
        let next = EnqueueRequest::typed(&next).map_err(|_| permanent("payload"))?;
        ctx.jobs()
            .map_err(|_| retry("jobs-unavailable"))?
            .enqueue(&mut tx, next)
            .await
            .map_err(|_| retry("check-enqueue"))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    if !again.is_empty() {
        tracing::info!(
            photos = again.len(),
            "photos that waited without a job are queued again"
        );
    }
    Ok(())
}

/// Up to `page` photos after `after`, by id, with their files, that have been `pending` for
/// longer than all attempts of their jobs take, and have a try left.
async fn waiting(
    ctx: &ModuleCtx,
    scope: &TxScope,
    after: Option<Uuid>,
    page: i64,
) -> Result<Vec<(Uuid, Uuid)>, JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
    sqlx::query_as(
        "SELECT id, file_id FROM m_photos.assets \
         WHERE household_id = $1 AND ($2::uuid IS NULL OR id > $2) \
           AND state = 'pending' AND origin = 'managed' AND trashed_at IS NULL \
           AND waiting_tries < $3 AND updated_at < now() - interval '1 hour' \
         ORDER BY id LIMIT $4",
    )
    .bind(tx.household())
    .bind(after)
    .bind(TRIES)
    .bind(page)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database"))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use bytes::Bytes;
    use futures_util::StreamExt as _;
    use serde_json::json;
    use stube_sdk::contributions::collect;
    use stube_sdk::jobs::JobId;
    use stube_sdk::{BlobError, ByteStream, ContentMeta, ContentRead, CoreProblem, HouseholdId};

    use super::*;
    use crate::extract::tests::{
        EventRecorder, JobControl, JobsRecorder, MemoryBlobs, context_with_services,
        derive_handler_with, extract_handler, insert_asset,
    };
    use crate::test_support::{begin, household, migrated};

    const NONE: [Uuid; 0] = [];
    const PICTURE: &[u8] = include_bytes!("../testdata/derive-worker.jpg");

    /// Every file is the same picture, unless storage is away or the file is lost.
    #[derive(Debug, Default)]
    struct Storage {
        away: AtomicBool,
        lost: Mutex<HashSet<Uuid>>,
        asked: Mutex<Vec<Uuid>>,
    }

    impl Content for Storage {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            file: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                self.asked.lock().unwrap().push(file.uuid());
                if self.away.load(Ordering::SeqCst) {
                    return Err(Problem::core(CoreProblem::NotReady));
                }
                if self.lost.lock().unwrap().contains(&file.uuid()) {
                    return Err(BlobError::Corrupted.into());
                }
                let size = PICTURE.len() as u64;
                let selected = range.resolve(size).unwrap();
                let part = usize::try_from(selected.start).unwrap()
                    ..usize::try_from(selected.end).unwrap();
                let body = Bytes::from_static(&PICTURE[part]);
                let meta = ContentMeta::new(
                    size,
                    Some("image/jpeg".to_owned()),
                    "etag-v1".to_owned(),
                    time::macros::datetime!(2026-03-04 05:06 UTC),
                );
                let stream: ByteStream =
                    futures_util::stream::once(async move { Ok(body) }).boxed();
                Ok(ContentRead::new(meta, selected, stream))
            })
        }

        fn read_for<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { unreachable!() })
        }
    }

    struct Library {
        test_db: stube_db::testing::TestDb,
        home: HouseholdId,
        storage: Arc<Storage>,
        jobs: Arc<JobsRecorder>,
        ctx: ModuleCtx,
    }

    impl Library {
        async fn new() -> Self {
            let test_db = migrated().await;
            let home = household(test_db.db(), "Home").await;
            let storage = Arc::new(Storage::default());
            let jobs = Arc::new(JobsRecorder::default());
            let ctx = context_with_services(
                test_db.db(),
                storage.clone(),
                Arc::new(stube_testkit::fakes::AllModulesOn),
                jobs.clone(),
                Arc::new(EventRecorder::default()),
                Arc::new(MemoryBlobs::default()),
            );
            Self {
                test_db,
                home,
                storage,
                jobs,
                ctx,
            }
        }

        /// A photo that came two hours ago and has no details yet, with its file.
        async fn photo(&self) -> (Uuid, Uuid) {
            let db = self.test_db.db();
            let (asset, file) =
                insert_asset(db, self.home, None, "image/jpeg", "a.jpg", PICTURE.len()).await;
            self.set(asset, "updated_at = now() - interval '2 hours'")
                .await;
            (asset, file.uuid())
        }

        async fn set(&self, asset: Uuid, change: &str) {
            let mut tx = begin(self.test_db.db(), self.home).await;
            // `change` comes from the tests alone.
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE m_photos.assets SET {change} WHERE id = $1"
            )))
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn row(&self, asset: Uuid) -> (String, i16) {
            let mut tx = begin(self.test_db.db(), self.home).await;
            sqlx::query_as("SELECT state, waiting_tries FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        async fn run(&self, handler: &dyn JobHandler, payload: String) -> JobOutcome {
            let control = Arc::new(JobControl);
            let job = JobCtx::new(JobId::new(), "photos.test", Some(self.home), 1, control);
            handler.run(job, payload).await
        }

        fn queued(&self) -> Vec<(String, String)> {
            let mut queued = self.jobs.0.lock().unwrap();
            let queued = queued.drain(..);
            queued.map(|job| (job.kind, job.payload)).collect()
        }

        /// Runs the check on pages of `page`; the photos it queued again.
        async fn check(&self, page: i64) -> Vec<Uuid> {
            let check = WaitingCheck {
                context: cell(&self.ctx),
                page,
            };
            let mut again = Vec::new();
            let mut next = Some("{}".to_owned());
            while let Some(payload) = next.take() {
                assert_eq!(self.run(&check, payload).await, JobOutcome::Done);
                for (kind, payload) in self.queued() {
                    if kind == CHECK_KIND {
                        next = Some(payload);
                    } else {
                        assert_eq!(kind, "photos.extract");
                        let job: serde_json::Value = serde_json::from_str(&payload).unwrap();
                        again.push(serde_json::from_value(job["asset"].clone()).unwrap());
                    }
                }
            }
            again.sort();
            again
        }

        /// Reads the details of `asset`; the job that makes its pictures.
        async fn read_details(&self, asset: Uuid) -> Result<String, JobOutcome> {
            let payload = json!({"asset": asset, "content_version": 1}).to_string();
            let outcome = self.run(&extract_handler(self.ctx.clone()), payload).await;
            let derive = self
                .queued()
                .into_iter()
                .find(|(kind, _)| kind == "photos.derive");
            derive.map(|(_, payload)| payload).ok_or(outcome)
        }
    }

    fn cell(ctx: &ModuleCtx) -> Arc<OnceLock<ModuleCtx>> {
        let cell = Arc::new(OnceLock::new());
        cell.set(ctx.clone()).unwrap();
        cell
    }

    fn sorted<const N: usize>(mut assets: [Uuid; N]) -> [Uuid; N] {
        assets.sort();
        assets
    }

    #[test]
    fn the_check_runs_every_hour_for_each_household() {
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

        let schedules: Vec<_> = collected
            .contributions
            .get::<RecurringJob>()
            .map(|(_, job)| (job.kind.as_str(), job.cron.as_str(), job.per_household))
            .filter(|(kind, ..)| *kind == CHECK_KIND)
            .collect();
        assert_eq!(schedules, [(CHECK_KIND, "11 * * * *", true)]);
    }

    /// Also what a server finds after the update that brought the check.
    #[tokio::test]
    async fn a_photo_given_up_without_storage_gets_its_details_when_storage_is_back() {
        let library = Library::new().await;
        let (asset, _) = library.photo().await;
        library.storage.away.store(true, Ordering::SeqCst);
        let given_up = library.read_details(asset).await.unwrap_err();
        assert!(matches!(given_up, JobOutcome::Retry { .. }), "{given_up:?}");

        library.storage.away.store(false, Ordering::SeqCst);
        assert_eq!(library.check(PAGE).await, [asset]);

        assert!(library.read_details(asset).await.is_ok());
    }

    #[tokio::test]
    async fn a_photo_with_details_whose_pictures_were_given_up_is_queued_again() {
        let library = Library::new().await;
        let (asset, _) = library.photo().await;
        assert!(library.read_details(asset).await.is_ok());
        // Its jobs may still run.
        assert_eq!(library.check(PAGE).await, NONE);

        library
            .set(asset, "updated_at = now() - interval '2 hours'")
            .await;
        assert_eq!(library.check(PAGE).await, [asset]);

        assert!(library.read_details(asset).await.is_ok());
    }

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn the_picture_appears_after_storage_was_away() {
        let library = Library::new().await;
        for details_were_read in [false, true] {
            let (asset, _) = library.photo().await;
            if details_were_read {
                library.read_details(asset).await.unwrap();
                library
                    .set(asset, "updated_at = now() - interval '2 hours'")
                    .await;
            }
            library.storage.away.store(true, Ordering::SeqCst);
            assert_eq!(library.check(PAGE).await, NONE);
            library.storage.away.store(false, Ordering::SeqCst);
            assert_eq!(library.check(PAGE).await, [asset]);

            let pictures = library.read_details(asset).await.unwrap();
            let derive = derive_handler_with(library.ctx.clone(), None);
            assert_eq!(
                library.run(derive.as_ref(), pictures).await,
                JobOutcome::Done
            );

            assert_eq!(library.row(asset).await, ("ready".to_owned(), 0));
        }
    }

    #[tokio::test]
    async fn storage_that_is_away_costs_one_read_and_no_try() {
        let library = Library::new().await;
        let (one, _) = library.photo().await;
        let (two, _) = library.photo().await;
        library.storage.away.store(true, Ordering::SeqCst);

        assert_eq!(library.check(1).await, NONE);

        assert_eq!(library.storage.asked.lock().unwrap().len(), 1);
        for asset in [one, two] {
            assert_eq!(library.row(asset).await, ("pending".to_owned(), 0));
        }
    }

    #[tokio::test]
    async fn a_lost_file_does_not_hold_up_the_other_photos() {
        let library = Library::new().await;
        let (first, _) = library.photo().await;
        let (lost, file) = library.photo().await;
        let (third, _) = library.photo().await;
        library.storage.lost.lock().unwrap().insert(file);

        assert_eq!(library.check(PAGE).await, sorted([first, third]));

        assert_eq!(library.row(lost).await, ("pending".to_owned(), 0));
        // An upload of the same content brings the file back.
        library.storage.lost.lock().unwrap().clear();
        assert_eq!(library.check(PAGE).await, [lost]);
    }

    #[tokio::test]
    async fn a_photo_that_never_ends_is_tried_three_times() {
        let library = Library::new().await;
        let (asset, _) = library.photo().await;
        let mut tries = Vec::new();
        for _ in 0..5 {
            tries.push(library.check(PAGE).await.len());
            // Not again within the hour, while its jobs may still run.
            assert_eq!(library.check(PAGE).await, NONE);
            library
                .set(asset, "updated_at = now() - interval '2 hours'")
                .await;
        }

        assert_eq!(tries, [1, 1, 1, 0, 0]);
        assert_eq!(library.row(asset).await, ("pending".to_owned(), 3));
    }

    #[tokio::test]
    async fn only_photos_that_wait_are_queued() {
        let library = Library::new().await;
        for change in [
            "state = 'failed', error_code = 'decode-failed'",
            "state = 'ready'",
            "origin = 'external'",
            "trashed_at = now()",
            "updated_at = now() - interval '50 minutes'",
        ] {
            let (asset, _) = library.photo().await;
            library.set(asset, change).await;
        }

        assert_eq!(library.check(PAGE).await, NONE);
        assert_eq!(*library.storage.asked.lock().unwrap(), NONE);
    }

    #[tokio::test]
    async fn the_check_goes_on_after_a_full_page_and_stays_in_its_household() {
        let mut library = Library::new().await;
        let home = library.home;
        library.home = household(library.test_db.db(), "Other").await;
        library.photo().await;
        library.home = home;
        let photos = [
            library.photo().await.0,
            library.photo().await.0,
            library.photo().await.0,
        ];

        assert_eq!(library.check(2).await, sorted(photos));
    }
}
