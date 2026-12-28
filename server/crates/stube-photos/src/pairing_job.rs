//! `photos.pair`: reconciles Live Photo pairs for a set of assets (design D3, "Lifecycle").
//!
//! The job writes only while `[modules.photos] live_photos_pairing` is on. Derive and
//! identify enqueue it when an asset becomes ready or its identifier is stored.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::authz::AuthzError;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::{BoxFuture, Contributions, ModuleCtx};
use uuid::Uuid;

use crate::PhotosConfig;
use crate::extract::{permanent, retry};
use crate::pairing_plan::PairError;

const PAIR_KIND: &str = "photos.pair";

/// The most seeds one job carries; a longer list is split over several jobs.
pub(crate) const MAX_PAIR_SEEDS: usize = 64;

#[derive(Debug, Serialize, Deserialize)]
struct PairPayload {
    seeds: Vec<Uuid>,
}

impl JobPayload for PairPayload {
    const KIND: &'static str = PAIR_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(PAIR_KIND, Arc::new(PairJob(context)))
            .queue("photos")
            .lease(Duration::from_secs(60))
            .max_attempts(8),
    );
}

/// Enqueues `photos.pair` for `seeds` in the caller's transaction, in jobs of at most
/// [`MAX_PAIR_SEEDS`] sorted, distinct ids. Does nothing while the gate is off or Photos is
/// disabled for the household: the jobs service refuses before any statement, so the
/// caller's transaction stays usable.
pub(crate) async fn enqueue_pair(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    seeds: &[Uuid],
) -> Result<(), ErrorCode> {
    let config: PhotosConfig = ctx.config().map_err(|_| error_code("config-unavailable"))?;
    if !config.live_photos_pairing {
        return Ok(());
    }
    let mut seeds = seeds.to_vec();
    seeds.sort_unstable();
    seeds.dedup();
    for chunk in seeds.chunks(MAX_PAIR_SEEDS) {
        let request = EnqueueRequest::typed(&PairPayload {
            seeds: chunk.to_vec(),
        })
        .map_err(|_| ErrorCode::PAYLOAD_INVALID)?;
        match ctx
            .jobs()
            .map_err(|_| error_code("jobs-unavailable"))?
            .enqueue(tx, request)
            .await
        {
            Ok(_) => {}
            Err(JobError::ModuleDisabled) => return Ok(()),
            Err(_) => return Err(error_code("pair-enqueue")),
        }
    }
    Ok(())
}

fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

pub(crate) struct PairJob(Arc<OnceLock<ModuleCtx>>);

impl PairJob {
    #[cfg(test)]
    pub(crate) fn new(context: Arc<OnceLock<ModuleCtx>>) -> Self {
        Self(context)
    }
}

impl JobHandler for PairJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<PairPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            if payload.seeds.is_empty() || payload.seeds.len() > MAX_PAIR_SEEDS {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            }
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Ok(config) = ctx.config::<PhotosConfig>() else {
                return retry("config-unavailable");
            };
            if !config.live_photos_pairing {
                return JobOutcome::Done;
            }
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            match pair(ctx, &job, &scope, &payload.seeds).await {
                Ok(()) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

/// Reconciles `seeds` in one transaction. A pair skipped because a row changed after
/// planning is not enqueued again: the concurrent change enqueues its own job.
async fn pair(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &stube_sdk::scope::TxScope,
    seeds: &[Uuid],
) -> Result<(), JobOutcome> {
    let authz = ctx.authz().map_err(|_| retry("authz-unavailable"))?;
    let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
    let outcome = crate::pairing_apply::reconcile(&mut tx, authz, seeds)
        .await
        .map_err(|error| classify_pair(&error))?;
    crate::search::after_pairing(ctx, &mut tx, &outcome)
        .await
        .map_err(|_| retry(crate::search::INDEX_FAILED))?;
    crate::curation::after_pairing(ctx, &mut tx, scope, &outcome)
        .await
        .map_err(|_| retry("curation"))?;
    if outcome.overflow && seeds.len() > 1 {
        // One crowded group, or many small ones together, must not keep the others unpaired.
        let (left, right) = seeds.split_at(seeds.len() / 2);
        for half in [left, right] {
            enqueue_pair(ctx, &mut tx, half)
                .await
                .map_err(|_| retry("pair-enqueue"))?;
        }
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    tracing::debug!(
        set = outcome.set.len(),
        cleared = outcome.cleared.len(),
        skipped = outcome.skipped.len(),
        overflow = outcome.overflow,
        "photos.pair reconciled"
    );
    Ok(())
}

/// An authorization engine failure (the database underneath it) retries; an undeclared type
/// or an invalid request is a bug that retrying cannot fix. Database errors go through
/// [`classify`].
fn classify_pair(error: &PairError) -> JobOutcome {
    match error {
        PairError::Database(error) => classify(error),
        PairError::Authz(AuthzError::Internal(_)) => retry("authz"),
        PairError::Authz(_) => permanent("authz-refused"),
    }
}

/// Deadlocks, serialization failures, lock timeouts and a race on the one-clip-per-still
/// index retry; other database errors fail the job. Every non-database error (pool timeout,
/// I/O, protocol) retries too: those are transient infrastructure errors, and a permanent
/// bug in the statements would show up as a database error.
pub(crate) fn classify(error: &sqlx::Error) -> JobOutcome {
    let Some(database) = error.as_database_error() else {
        return retry("database");
    };
    let transient = match database.code().as_deref() {
        Some("40P01" | "40001" | "55P03") => true,
        Some("23505") => database.constraint() == Some("assets_motion_of_unique"),
        _ => false,
    };
    if transient {
        retry("database-busy")
    } else {
        permanent("pairing-failed")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::borrow::Cow;
    use std::time::Instant;

    use serde_json::json;
    use sqlx::error::{DatabaseError, ErrorKind};
    use stube_sdk::authz::Authz;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::jobs::{JobId, Jobs};
    use stube_sdk::{Capability, HouseholdId, HouseholdTx, Manifest};

    use super::*;
    use crate::extract::tests::{JobControl, JobsRecorder};
    use crate::pairing_plan::tests::{Spec, clip, insert, motion_of, photo};
    use crate::test_support::{begin, household, migrated};

    pub(crate) fn context(
        db: &stube_db::Db,
        config: serde_json::Value,
        jobs: Arc<dyn Jobs>,
    ) -> Arc<OnceLock<ModuleCtx>> {
        let queue = Arc::new(crate::search::tests::Queue::default());
        context_with_search(db, config, jobs, queue)
    }

    pub(crate) fn context_with_search(
        db: &stube_db::Db,
        config: serde_json::Value,
        jobs: Arc<dyn Jobs>,
        queue: Arc<crate::search::tests::Queue>,
    ) -> Arc<OnceLock<ModuleCtx>> {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Db,
            Capability::Jobs,
            Capability::Authz,
            Capability::Search,
        ]);
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(crate::test_support::engine()),
            "photos",
        ));
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let ctx = ModuleCtxBuilder::new(&manifest, config, metrics)
            .tx_source(Arc::new(
                stube_db::ModuleTxSource::new(db.clone(), "photos").unwrap(),
            ))
            .service(Capability::Jobs, jobs)
            .service::<dyn Authz>(Capability::Authz, authz)
            .search(queue)
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap();
        let cell = Arc::new(OnceLock::new());
        cell.set(ctx).unwrap();
        cell
    }

    pub(crate) fn job(home: HouseholdId) -> JobCtx {
        JobCtx::new(JobId::new(), PAIR_KIND, Some(home), 1, Arc::new(JobControl))
    }

    async fn run(cell: &Arc<OnceLock<ModuleCtx>>, home: HouseholdId, seeds: &[Uuid]) -> JobOutcome {
        PairJob::new(cell.clone())
            .run(job(home), json!({ "seeds": seeds }).to_string())
            .await
    }

    async fn seeded(db: &stube_db::Db, home: HouseholdId) -> (Uuid, Uuid) {
        let mut tx = begin(db, home).await;
        let space = Uuid::now_v7();
        let still = insert(&mut tx, &photo("IMG_1.HEIC", space)).await;
        let video = insert(&mut tx, &clip("IMG_1.MOV", space)).await;
        tx.commit().await.unwrap();
        (still, video)
    }

    async fn stored(db: &stube_db::Db, home: HouseholdId, video: Uuid) -> Option<Uuid> {
        let mut tx = begin(db, home).await;
        motion_of(&mut tx, video).await
    }

    #[tokio::test]
    async fn pair_job_does_nothing_while_the_gate_is_off() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let cell = context(
            db,
            json!({"live_photos_pairing": false}),
            Arc::new(JobsRecorder::default()),
        );

        assert!(matches!(run(&cell, home, &[still]).await, JobOutcome::Done));

        assert_eq!(stored(db, home, video).await, None);
    }

    #[tokio::test]
    async fn pair_job_pairs_without_any_setting() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let cell = context(db, json!({}), Arc::new(JobsRecorder::default()));

        assert!(matches!(run(&cell, home, &[still]).await, JobOutcome::Done));

        assert_eq!(stored(db, home, video).await, Some(still));
    }

    #[tokio::test]
    async fn pair_job_pairs_when_the_gate_is_on() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let cell = context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(JobsRecorder::default()),
        );

        assert!(matches!(run(&cell, home, &[still]).await, JobOutcome::Done));

        assert_eq!(stored(db, home, video).await, Some(still));
    }

    #[tokio::test]
    async fn pair_job_splits_a_batch_that_overflows_and_pairs_the_rest() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        let crowd = insert(&mut tx, &clip("SAME.MOV", space)).await;
        for _ in 0..128 {
            insert(&mut tx, &photo("SAME.HEIC", space)).await;
        }
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let cell = context(db, json!({"live_photos_pairing": true}), jobs.clone());

        assert!(matches!(
            run(&cell, home, &[video, crowd]).await,
            JobOutcome::Done
        ));
        let queued: Vec<PairPayload> = jobs
            .0
            .lock()
            .unwrap()
            .drain(..)
            .filter(|request| request.kind == PAIR_KIND)
            .map(|request| serde_json::from_str(&request.payload).unwrap())
            .collect();
        assert_eq!(queued.len(), 2);
        for payload in &queued {
            assert_eq!(payload.seeds.len(), 1);
            assert!(matches!(
                run(&cell, home, &payload.seeds).await,
                JobOutcome::Done
            ));
        }

        assert_eq!(stored(db, home, video).await, Some(still));
        assert_eq!(stored(db, home, crowd).await, None);
        assert!(
            jobs.0
                .lock()
                .unwrap()
                .iter()
                .all(|request| request.kind != PAIR_KIND),
            "one overflowing seed is not queued again"
        );
    }

    async fn revision_of(db: &stube_db::Db, home: HouseholdId, id: Uuid) -> i64 {
        let mut tx = begin(db, home).await;
        sqlx::query_scalar("SELECT revision FROM m_photos.assets WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn pair_job_removes_the_clip_it_paired_from_search() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let jobs = Arc::new(JobsRecorder::default());
        let config = json!({"live_photos_pairing": true});
        let cell = context_with_search(db, config, jobs, queue.clone());

        assert!(matches!(run(&cell, home, &[still]).await, JobOutcome::Done));

        let at = revision_of(db, home, video).await;
        assert_eq!(*queue.removals.lock().unwrap(), [(video, at)]);
    }

    #[tokio::test]
    async fn pair_job_retries_and_pairs_nothing_when_the_index_refuses() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        queue.fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let jobs = Arc::new(JobsRecorder::default());
        let config = json!({"live_photos_pairing": true});
        let cell = context_with_search(db, config, jobs, queue);

        let outcome = run(&cell, home, &[still]).await;

        let JobOutcome::Retry { code, .. } = outcome else {
            panic!("expected a retry");
        };
        assert_eq!(code, ErrorCode::new("search-index-failed").unwrap());
        assert_eq!(stored(db, home, video).await, None);
    }

    #[tokio::test]
    async fn enqueue_pair_is_a_no_op_while_off_and_splits_long_seed_lists_when_on() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let seeds: Vec<Uuid> = (0..65).map(|_| Uuid::now_v7()).collect();
        let mut with_duplicates = seeds.clone();
        with_duplicates.extend_from_slice(&seeds[..3]);

        let off = Arc::new(JobsRecorder::default());
        let cell = context(db, json!({"live_photos_pairing": false}), off.clone());
        let mut tx = begin(db, home).await;
        enqueue_pair(cell.get().unwrap(), &mut tx, &with_duplicates)
            .await
            .unwrap();
        assert!(off.0.lock().unwrap().is_empty());

        let on = Arc::new(JobsRecorder::default());
        let cell = context(db, json!({"live_photos_pairing": true}), on.clone());
        enqueue_pair(cell.get().unwrap(), &mut tx, &with_duplicates)
            .await
            .unwrap();
        let sizes: Vec<usize> =
            on.0.lock()
                .unwrap()
                .iter()
                .map(|request| {
                    assert_eq!(request.kind, PAIR_KIND);
                    serde_json::from_str::<PairPayload>(&request.payload)
                        .unwrap()
                        .seeds
                        .len()
                })
                .collect();
        assert_eq!(sizes, vec![64, 1]);
    }

    #[derive(Debug)]
    struct DisabledJobs;

    impl Jobs for DisabledJobs {
        fn enqueue<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: EnqueueRequest,
        ) -> BoxFuture<'a, Result<JobId, JobError>> {
            Box::pin(async { Err(JobError::ModuleDisabled) })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: JobId,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }

        fn upsert_schedule<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: stube_sdk::jobs::ScheduleRequest,
        ) -> BoxFuture<'a, Result<stube_sdk::jobs::ScheduleId, JobError>> {
            Box::pin(async { Ok(stube_sdk::jobs::ScheduleId::new()) })
        }

        fn delete_schedule<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a str,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn enqueue_pair_is_a_no_op_while_photos_is_disabled_and_keeps_the_transaction_usable() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let cell = context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(DisabledJobs),
        );
        let mut tx = begin(db, home).await;

        enqueue_pair(cell.get().unwrap(), &mut tx, &[Uuid::now_v7()])
            .await
            .unwrap();

        let one: i32 = sqlx::query_scalar("SELECT 1")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(one, 1);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn pair_job_does_not_let_a_copied_identifier_steal_a_clip() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let space = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        let still = insert(
            &mut tx,
            &Spec {
                folder: "B",
                ..photo("IMG_1.HEIC", space)
            },
        )
        .await;
        let victim = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "B",
                ..clip("IMG_1.MOV", space)
            },
        )
        .await;
        crate::pairing_plan::tests::pair(&mut tx, still, victim).await;
        let attacker = insert(
            &mut tx,
            &Spec {
                identifier: Some("ID-9"),
                folder: "A",
                ..photo("COPY.HEIC", space)
            },
        )
        .await;
        tx.commit().await.unwrap();
        let cell = context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(JobsRecorder::default()),
        );

        assert!(matches!(
            run(&cell, home, &[attacker]).await,
            JobOutcome::Done
        ));

        assert_eq!(stored(db, home, victim).await, Some(still));
    }

    #[tokio::test]
    async fn pair_job_rejects_oversized_or_empty_payloads() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let cell = context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(JobsRecorder::default()),
        );
        let too_many: Vec<Uuid> = (0..=MAX_PAIR_SEEDS).map(|_| Uuid::now_v7()).collect();

        for seeds in [vec![], too_many] {
            let outcome = run(&cell, home, &seeds).await;
            assert!(
                matches!(
                    outcome,
                    JobOutcome::Permanent { code } if code == ErrorCode::PAYLOAD_INVALID
                ),
                "{} seeds",
                seeds.len()
            );
        }
    }

    #[derive(Debug)]
    struct Synthetic(&'static str, Option<&'static str>);

    impl std::fmt::Display for Synthetic {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("synthetic")
        }
    }

    impl std::error::Error for Synthetic {}

    impl DatabaseError for Synthetic {
        fn message(&self) -> &str {
            self.0
        }
        fn code(&self) -> Option<Cow<'_, str>> {
            Some(Cow::Borrowed(self.0))
        }
        fn constraint(&self) -> Option<&str> {
            self.1
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> ErrorKind {
            ErrorKind::Other
        }
    }

    fn is_retry(outcome: &JobOutcome) -> bool {
        matches!(outcome, JobOutcome::Retry { .. })
    }

    #[test]
    fn classify_retries_deadlock_serialization_and_lock_timeout() {
        let database =
            |code, constraint| sqlx::Error::Database(Box::new(Synthetic(code, constraint)));
        for code in ["40P01", "40001", "55P03"] {
            assert!(is_retry(&classify(&database(code, None))), "{code}");
        }
        assert!(is_retry(&classify(&database(
            "23505",
            Some("assets_motion_of_unique")
        ))));
        assert!(!is_retry(&classify(&database(
            "23505",
            Some("assets_pkey")
        ))));
        assert!(!is_retry(&classify(&database("42601", None))));
        assert!(is_retry(&classify(&sqlx::Error::PoolTimedOut)));
    }

    #[tokio::test]
    async fn a_real_deadlock_is_classified_retryable() {
        let test_db = migrated().await;
        let pool = test_db.db().pool().clone();
        let take = |first: i64, second: i64| {
            let pool = pool.clone();
            async move {
                let mut tx = pool.begin().await.unwrap();
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(first)
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                tokio::time::sleep(Duration::from_millis(300)).await;
                sqlx::query("SELECT pg_advisory_xact_lock($1)")
                    .bind(second)
                    .execute(&mut *tx)
                    .await
            }
        };

        let (a, b) = tokio::join!(take(1, 2), take(2, 1));

        let errors: Vec<sqlx::Error> = [a, b].into_iter().filter_map(Result::err).collect();
        assert_eq!(errors.len(), 1, "exactly one side is the deadlock victim");
        assert!(is_retry(&classify(&errors[0])));
    }

    #[tokio::test]
    async fn pair_job_skips_a_clip_renamed_or_changed_while_it_waits() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let (still, video) = seeded(db, home).await;

        let mut changer: HouseholdTx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'pending', file_etag = NULL, \
             file_name = 'renamed.mov' WHERE id = $1",
        )
        .bind(video)
        .execute(changer.conn())
        .await
        .unwrap();

        let reconciling = {
            let db = db.clone();
            tokio::spawn(async move {
                let mut tx = begin(&db, home).await;
                let outcome = crate::pairing_apply::reconcile(
                    &mut tx,
                    &crate::test_support::engine(),
                    &[still],
                )
                .await
                .unwrap();
                tx.commit().await.unwrap();
                outcome
            })
        };

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock' \
                   AND query LIKE 'UPDATE m_photos.assets SET motion_of%'",
            )
            .fetch_one(db.pool())
            .await
            .unwrap();
            if waiting > 0 {
                break;
            }
            assert!(Instant::now() < deadline, "the apply never blocked");
            tokio::task::yield_now().await;
        }
        changer.commit().await.unwrap();

        let outcome = reconciling.await.unwrap();

        assert_eq!(outcome.skipped, vec![(still, video)]);
        assert_eq!(outcome.set, vec![]);
        assert_eq!(stored(db, home, video).await, None);
    }
}
