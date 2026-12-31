//! Running jobs (task 4.2): heartbeats keep a long job leased, every write after the
//! claim is fenced on the claim token, and `complete_in` commits with the handler.

#![expect(clippy::unwrap_used, reason = "helpers fail the test by panicking")]

pub mod common;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use common::{Done, Fixture, FnHandler};
use stube_db::ModuleTxSource;
use stube_jobs::runner::{
    Running, finish, finish_to, heartbeat, lock_retry_dedup, run_claimed, run_queue,
};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, JobKind, JobOutcome, Jobs};
use stube_sdk::scope::{TxScope, TxSource};
use tokio::sync::{Barrier, Notify, oneshot, watch};

fn registry(kinds: Vec<JobKind>) -> KindRegistry {
    let mut registry = KindRegistry::default();
    registry.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
    for kind in kinds {
        registry.register("files", kind);
    }
    registry
}

/// A handler that enqueues `files.thumbnail` in its household and completes in the same
/// transaction, after `gate` (if any) is notified; it rolls back when `complete_in` fails.
fn chaining(db: Arc<OnceLock<stube_db::Db>>, gate: Option<Arc<Notify>>) -> JobKind {
    JobKind::new(
        "files.chain",
        Arc::new(FnHandler(
            move |ctx: stube_sdk::jobs::JobCtx, _payload: String| {
                let db = db.get().unwrap().clone();
                let gate = gate.clone();
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async move {
                    if let Some(gate) = gate {
                        gate.notified().await;
                    }
                    let source = ModuleTxSource::new(db.clone(), "files").unwrap();
                    let mut tx = source.begin(&ctx.scope().unwrap()).await.unwrap();
                    let mut kinds = KindRegistry::default();
                    kinds.register("files", JobKind::new("files.thumbnail", Arc::new(Done)));
                    ModuleJobs::new("files", Arc::new(kinds))
                        .enqueue(&mut tx, EnqueueRequest::new("files.thumbnail", "{}"))
                        .await
                        .unwrap();
                    match ctx.complete_in(&mut tx).await {
                        Ok(()) => tx.commit().await.unwrap(),
                        Err(error) => {
                            assert_eq!(error, JobError::LeaseLost);
                            tx.rollback().await.unwrap();
                        }
                    }
                    // Recorded after `complete_in`; a fenced no-op either way.
                    JobOutcome::Retry {
                        after: None,
                        code: stube_sdk::jobs::ErrorCode::new("ignored").unwrap(),
                    }
                });
                fut
            },
        )),
    )
}

#[tokio::test]
async fn heartbeat_keeps_long_job_leased() {
    let slow = JobKind::new(
        "files.slow",
        Arc::new(FnHandler(|_ctx, _payload| {
            let fut: stube_sdk::BoxFuture<'static, JobOutcome> = Box::pin(async {
                tokio::time::sleep(Duration::from_secs(3)).await;
                JobOutcome::Done
            });
            fut
        })),
    )
    .lease(Duration::from_secs(1));
    let fx = Fixture::from_registry(5, registry(vec![slow])).await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.slow").await;
    let (stop, stopped) = watch::channel(false);
    let worker = tokio::spawn(run_queue(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        "default".into(),
        2,
        Arc::new(Running::default()),
        stopped,
    ));

    tokio::time::sleep(Duration::from_millis(2500)).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    let leased: bool = sqlx::query_scalar(
        "SELECT state = 'running' AND lease_expires_at > now() FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(leased, "a 1 s lease lapsed while the job ran for 2.5 s");

    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while fx.job(id).await.0 != "succeeded" {
        assert!(
            tokio::time::Instant::now() < deadline,
            "{:?}",
            fx.job(id).await
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    stop.send(true).unwrap();
    worker.await.unwrap();
    assert_eq!(fx.job(id).await.1, 1, "attempts");
}

#[tokio::test]
async fn stale_attempt_cannot_complete_job_reclaimed_by_same_process() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let first = fx.claim("default", 1).await.remove(0);
    // The lease lapsed and the job went back to pending; this process claims it again.
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET state = 'pending' WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let second = fx.claim("default", 1).await.remove(0);
    assert_ne!(first.claim_token, second.claim_token);

    let mut tx = fx.db().instance_tx().await.unwrap();
    assert_eq!(
        heartbeat(tx.conn(), id, first.claim_token, Duration::from_secs(60))
            .await
            .unwrap(),
        None
    );
    assert!(!finish(tx.conn(), &first, &JobOutcome::Done).await.unwrap());
    tx.commit().await.unwrap();
    assert_eq!(
        fx.job(id).await,
        ("running".into(), 2, Some(second.claim_token))
    );

    let mut tx = fx.db().instance_tx().await.unwrap();
    assert!(finish(tx.conn(), &second, &JobOutcome::Done).await.unwrap());
    tx.commit().await.unwrap();
    assert_eq!(fx.job(id).await.0, "succeeded");
}

#[tokio::test]
async fn complete_in_commits_result_and_success_atomically() {
    let db = Arc::new(OnceLock::new());
    let fx = Fixture::from_registry(5, registry(vec![chaining(Arc::clone(&db), None)])).await;
    db.set(fx.db().clone()).unwrap();
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.chain").await;
    let job = fx.claim("default", 1).await.remove(0);

    let running = Arc::new(Running::default());

    let cancelled = running.begin(job.claim_token);

    run_claimed(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        job,
        cancelled,
        running,
    )
    .await;

    // Success and the handler's write committed together; the later Retry outcome was
    // fenced out because the job was no longer running.
    assert_eq!(fx.job(id).await.0, "succeeded");
    let jobs = fx.jobs_in_db().await;
    assert_eq!(jobs.len(), 2, "{jobs:?}");
    assert!(
        jobs.iter()
            .any(|(other, state)| *other != id.uuid() && state == "scheduled")
    );
}

#[tokio::test]
async fn complete_in_after_lost_lease_rolls_back_handler_tx() {
    let gate = Arc::new(Notify::new());
    let db = Arc::new(OnceLock::new());
    let fx = Fixture::from_registry(
        5,
        registry(vec![chaining(Arc::clone(&db), Some(Arc::clone(&gate)))]),
    )
    .await;
    db.set(fx.db().clone()).unwrap();
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.chain").await;
    let job = fx.claim("default", 1).await.remove(0);
    let running = Arc::new(Running::default());
    let cancelled = running.begin(job.claim_token);
    let run = tokio::spawn(run_claimed(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        job,
        cancelled,
        running,
    ));

    // Another claim takes the job over before the handler finishes.
    let mut tx = fx.db().instance_tx().await.unwrap();
    let taken: uuid::Uuid = sqlx::query_scalar(
        "UPDATE core.jobs SET claim_token = gen_random_uuid() WHERE id = $1 \
         RETURNING claim_token",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    gate.notify_one();
    run.await.unwrap();

    assert_eq!(fx.job(id).await, ("running".into(), 1, Some(taken)));
    assert_eq!(
        fx.jobs_in_db().await.len(),
        1,
        "the handler's write was kept"
    );
}

#[tokio::test]
async fn complete_in_after_cancellation_rolls_back_handler_tx() {
    let db = Arc::new(OnceLock::new());
    let fx = Fixture::from_registry(5, registry(vec![chaining(Arc::clone(&db), None)])).await;
    db.set(fx.db().clone()).unwrap();
    let household = fx.household("A").await;
    let id = fx.pending("files", household, "files.chain").await;
    let job = fx.claim("default", 1).await.remove(0);

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET cancel_requested = true WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let running = Arc::new(Running::default());
    let cancelled = running.begin(job.claim_token);
    run_claimed(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        job,
        cancelled,
        running,
    )
    .await;

    assert_eq!(fx.job(id).await.0, "cancelled");
    assert_eq!(
        fx.jobs_in_db().await.len(),
        1,
        "handler writes must roll back"
    );
}

/// The updates of `core.jobs` this connection counts, and how many of them were HOT.
async fn job_updates(conn: &mut sqlx::PgConnection) -> (i64, i64) {
    sqlx::query_as(
        "SELECT n_tup_upd, n_tup_hot_upd FROM pg_stat_xact_user_tables \
         WHERE schemaname = 'core' AND relname = 'jobs'",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn heartbeat_update_is_hot() {
    let fx = Fixture::new().await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let job = fx.claim("default", 1).await.remove(0);

    let mut tx = fx.db().instance_tx().await.unwrap();
    // The view also counts what this pooled connection did earlier and has not yet
    // reported to the server, such as the claim.
    let (updates_before, hot_before) = job_updates(tx.conn()).await;
    for _ in 0..5 {
        heartbeat(tx.conn(), id, job.claim_token, Duration::from_secs(60))
            .await
            .unwrap()
            .unwrap();
    }
    let (updates, hot) = job_updates(tx.conn()).await;
    tx.commit().await.unwrap();

    assert_eq!(updates - updates_before, 5);
    assert_eq!(
        hot - hot_before,
        5,
        "heartbeats must not touch indexed columns"
    );
}

#[tokio::test]
async fn retry_superseded_by_reenqueued_dedup_key_is_cancelled() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let a = fx.household("A").await;
    let keyed = || EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1");
    let mut tx = fx.tx("files", a).await;
    let first = fx.jobs("files").enqueue(&mut tx, keyed()).await.unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    let job = fx.claim("default", 1).await.remove(0);
    // Edited while running: a second job with the same key is queued.
    let mut tx = fx.tx("files", a).await;
    let second = fx.jobs("files").enqueue(&mut tx, keyed()).await.unwrap();
    tx.commit().await.unwrap();

    let retry = JobOutcome::Retry {
        after: None,
        code: stube_sdk::jobs::ErrorCode::new("exif-unreadable").unwrap(),
    };
    let mut tx = fx.db().instance_tx().await.unwrap();
    assert!(finish(tx.conn(), &job, &retry).await.unwrap());
    tx.commit().await.unwrap();

    assert_eq!(fx.job(first).await.0, "cancelled");
    assert_eq!(fx.job(second).await.0, "scheduled");
}

#[tokio::test]
async fn keyed_enqueue_waits_for_retry_dedup_lock() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let household = fx.household("A").await;
    let mut retry = fx.db().instance_tx().await.unwrap();
    let retry_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(retry.conn())
        .await
        .unwrap();
    lock_retry_dedup(
        retry.conn(),
        Some(household),
        "files.thumbnail",
        "photo:serialized-enqueue",
    )
    .await
    .unwrap();

    let db = fx.db().clone();
    let kinds = Arc::clone(&fx.registry);
    let (pid_tx, pid_rx) = oneshot::channel();
    let enqueue = tokio::spawn(async move {
        let source = ModuleTxSource::new(db, "files").unwrap();
        let mut tx = source
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap();
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        pid_tx.send(pid).unwrap();
        let id = ModuleJobs::new("files", kinds)
            .enqueue(
                &mut tx,
                EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:serialized-enqueue"),
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    });
    let enqueue_pid = pid_rx.await.unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let blocked = loop {
        let blockers: Vec<i32> = sqlx::query_scalar("SELECT pg_blocking_pids($1)")
            .bind(enqueue_pid)
            .fetch_one(retry.conn())
            .await
            .unwrap();
        if blockers.contains(&retry_pid) {
            break true;
        }
        if tokio::time::Instant::now() >= deadline {
            break false;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    if !blocked {
        retry.rollback().await.unwrap();
        let _ = enqueue.await.unwrap();
        panic!("keyed enqueue did not wait for the retry dedup lock");
    }
    retry.commit().await.unwrap();
    let id = enqueue.await.unwrap();
    assert_eq!(fx.job(id).await.0, "scheduled");
}

#[tokio::test]
async fn newer_running_retry_keeps_newer_work_when_older_duplicate_is_scheduled() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let a = fx.household("A").await;
    let older = fx.pending("files", a, "files.thumbnail").await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', dedup_key = 'photo:1', \
             finished_at = now(), error_code = 'failed' WHERE id = $1",
    )
    .bind(older)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut tx = fx.tx("files", a).await;
    let newer = fx
        .jobs("files")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    let job = fx.claim("default", 1).await.remove(0);
    assert_eq!(job.id, newer);
    assert!(newer > older);

    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', attempt = 0, error_code = NULL, \
             finished_at = NULL WHERE id = $1",
    )
    .bind(older)
    .execute(tx.conn())
    .await
    .unwrap();
    let retry = JobOutcome::Retry {
        after: None,
        code: stube_sdk::jobs::ErrorCode::new("exif-unreadable").unwrap(),
    };
    let result = finish_to(tx.conn(), &job, &retry).await.unwrap();
    tx.commit().await.unwrap();

    assert_eq!(result.as_deref(), Some("scheduled"));
    let mut tx = fx.db().instance_tx().await.unwrap();
    let rows: Vec<(JobId, String, Option<String>)> = sqlx::query_as(
        "SELECT id, state::text, error_code FROM core.jobs WHERE id = ANY($1) ORDER BY id",
    )
    .bind(vec![older, newer])
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        rows,
        [
            (older, "cancelled".to_owned(), Some("superseded".to_owned())),
            (
                newer,
                "scheduled".to_owned(),
                Some("exif-unreadable".to_owned())
            )
        ]
    );
}

#[tokio::test]
async fn newer_retry_requests_cancellation_of_older_running_duplicate() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let household = fx.household("A").await;
    let mut tx = fx.tx("files", household).await;
    let older = fx
        .jobs("files")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    let older_job = fx.claim("default", 1).await.remove(0);

    let mut tx = fx.tx("files", household).await;
    let newer = fx
        .jobs("files")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    fx.promote().await;
    let newer_job = fx.claim("default", 1).await.remove(0);
    assert_eq!(newer_job.id, newer);
    assert!(newer > older);

    let retry = JobOutcome::Retry {
        after: None,
        code: stube_sdk::jobs::ErrorCode::new("exif-unreadable").unwrap(),
    };
    let mut tx = fx.db().instance_tx().await.unwrap();
    assert_eq!(
        finish_to(tx.conn(), &newer_job, &retry)
            .await
            .unwrap()
            .as_deref(),
        Some("scheduled")
    );
    tx.commit().await.unwrap();

    let mut tx = fx.db().instance_tx().await.unwrap();
    let older_cancel_requested: bool =
        sqlx::query_scalar("SELECT cancel_requested FROM core.jobs WHERE id = $1")
            .bind(older)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert!(older_cancel_requested);

    let mut tx = fx.db().instance_tx().await.unwrap();
    assert_eq!(
        finish_to(tx.conn(), &older_job, &retry)
            .await
            .unwrap()
            .as_deref(),
        Some("cancelled")
    );
    tx.commit().await.unwrap();
    assert_eq!(fx.job(older).await.0, "cancelled");
    assert_eq!(fx.job(newer).await.0, "scheduled");
}

#[tokio::test]
async fn concurrent_same_key_retry_finalizers_do_not_deadlock() {
    let fx = Fixture::from_registry(6, registry(vec![])).await;
    let household = fx.household("A").await;
    let mut jobs = Vec::new();
    for _ in 0..4 {
        let mut tx = fx.tx("files", household).await;
        fx.jobs("files")
            .enqueue(
                &mut tx,
                EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1"),
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        fx.promote().await;
        jobs.push(fx.claim("default", 1).await.remove(0));
    }

    let ids = jobs.iter().map(|job| job.id).collect::<Vec<_>>();
    let barrier = Arc::new(Barrier::new(jobs.len()));
    let tasks = jobs
        .into_iter()
        .map(|job| {
            let db = fx.db().clone();
            let barrier = Arc::clone(&barrier);
            tokio::spawn(async move {
                let retry = JobOutcome::Retry {
                    after: None,
                    code: stube_sdk::jobs::ErrorCode::new("overlapping-retry").unwrap(),
                };
                let mut tx = db.instance_tx().await.unwrap();
                barrier.wait().await;
                let state = finish_to(tx.conn(), &job, &retry).await.unwrap();
                tx.commit().await.unwrap();
                state
            })
        })
        .collect::<Vec<_>>();

    for task in tasks {
        assert!(task.await.unwrap().is_some());
    }
    let mut tx = fx.db().instance_tx().await.unwrap();
    let scheduled: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE id = ANY($1) AND state = 'scheduled'",
    )
    .bind(ids)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(scheduled, 1);
}

#[tokio::test]
async fn rest_retry_and_runner_finalization_do_not_conflict_on_dedup_key() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let household = fx.household("A").await;
    let older = fx.pending("files", household, "files.thumbnail").await;
    let mut tx = fx.tx("files", household).await;
    sqlx::query("UPDATE core.jobs SET dedup_key = 'photo:1' WHERE id = $1")
        .bind(older)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let older_job = fx.claim("default", 1).await.remove(0);

    let mut tx = fx.tx("files", household).await;
    let newer = fx
        .jobs("files")
        .enqueue(
            &mut tx,
            EnqueueRequest::new("files.thumbnail", "{}").dedup_key("photo:1"),
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', error_code = 'failed', finished_at = now() \
         WHERE id = $1",
    )
    .bind(newer)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut rest = fx.db().instance_tx().await.unwrap();
    let rest_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(rest.conn())
        .await
        .unwrap();
    lock_retry_dedup(rest.conn(), Some(household), "files.thumbnail", "photo:1")
        .await
        .unwrap();
    let state: String =
        sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1 FOR UPDATE")
            .bind(newer)
            .fetch_one(rest.conn())
            .await
            .unwrap();
    assert_eq!(state, "dead");
    let newer_active: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.jobs WHERE household_id = $1 \
         AND kind = 'files.thumbnail' AND dedup_key = 'photo:1' AND id > $2 \
         AND state IN ('scheduled', 'pending', 'running'))",
    )
    .bind(household)
    .bind(newer)
    .fetch_one(rest.conn())
    .await
    .unwrap();
    assert!(!newer_active);
    sqlx::query(
        "UPDATE core.jobs SET state = 'scheduled', error_code = NULL, \
         cancel_requested = false, claim_token = NULL, lease_expires_at = NULL, \
         run_at = now(), finished_at = NULL, updated_at = now() WHERE id = $1",
    )
    .bind(newer)
    .execute(rest.conn())
    .await
    .unwrap();

    let db = fx.db().clone();
    let (pid_tx, pid_rx) = oneshot::channel();
    let runner = tokio::spawn(async move {
        let retry = JobOutcome::Retry {
            after: None,
            code: stube_sdk::jobs::ErrorCode::new("rest-race").unwrap(),
        };
        let mut tx = db.instance_tx().await.unwrap();
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        pid_tx.send(pid).unwrap();
        let result = finish_to(tx.conn(), &older_job, &retry).await;
        if result.is_ok() {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        result
    });
    let runner_pid = pid_rx.await.unwrap();
    wait_until_blocked_by(&mut rest, runner_pid, rest_pid).await;
    rest.commit().await.unwrap();

    assert_eq!(runner.await.unwrap().unwrap().as_deref(), Some("cancelled"));
    assert_eq!(fx.job(older).await.0, "cancelled");
    assert_eq!(fx.job(newer).await.0, "scheduled");
}

async fn wait_until_blocked_by(tx: &mut stube_db::InstanceTx, pid: i32, blocker: i32) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let blockers: Vec<i32> = sqlx::query_scalar("SELECT pg_blocking_pids($1)")
            .bind(pid)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        if blockers.contains(&blocker) {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "runner did not block on the uncommitted REST retry"
        );
        tokio::task::yield_now().await;
    }
}

#[tokio::test]
async fn huge_retry_delay_is_capped() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let a = fx.household("A").await;
    let id = fx.pending("files", a, "files.thumbnail").await;
    let job = fx.claim("default", 1).await.remove(0);
    let retry = JobOutcome::Retry {
        after: Some(Duration::MAX),
        code: stube_sdk::jobs::ErrorCode::new("later").unwrap(),
    };

    let mut tx = fx.db().instance_tx().await.unwrap();
    assert!(finish(tx.conn(), &job, &retry).await.unwrap());
    let in_a_day: bool = sqlx::query_scalar(
        "SELECT run_at <= now() + interval '1 day' FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert!(in_a_day);
    assert_eq!(fx.job(id).await.0, "scheduled");
}

#[tokio::test]
async fn claim_loop_ends_when_stop_sender_is_dropped() {
    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let (stop, stopped) = watch::channel(false);
    let worker = tokio::spawn(run_queue(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        "default".into(),
        1,
        Arc::new(Running::default()),
        stopped,
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;

    drop(stop);

    tokio::time::timeout(Duration::from_secs(3), worker)
        .await
        .unwrap()
        .unwrap();
}

/// A kind whose handler notifies the returned receiver when it starts.
fn announcing() -> (JobKind, tokio::sync::mpsc::UnboundedReceiver<JobId>) {
    let (started, starts) = tokio::sync::mpsc::unbounded_channel();
    let kind = JobKind::new(
        "files.announce",
        Arc::new(FnHandler(
            move |ctx: stube_sdk::jobs::JobCtx, _payload: String| {
                started.send(ctx.job_id()).unwrap();
                let fut: stube_sdk::BoxFuture<'static, JobOutcome> =
                    Box::pin(async { JobOutcome::Done });
                fut
            },
        )),
    );
    (kind, starts)
}

async fn announce(fx: &Fixture, tx: &mut stube_sdk::scope::HouseholdTx) -> JobId {
    fx.jobs("files")
        .enqueue(
            tx,
            EnqueueRequest::new("files.announce", "{}").dedup_key("library"),
        )
        .await
        .unwrap()
}

/// Claims the only pending job and runs it as a worker does, until it ended or waits for
/// the transaction `holder`.
async fn run_behind(
    fx: &Fixture,
    holder: &mut stube_sdk::scope::HouseholdTx,
    running: &Arc<Running>,
) -> (stube_jobs::queue::Claimed, tokio::task::JoinHandle<()>) {
    fx.promote().await;
    let job = fx.claim("default", 1).await.remove(0);
    let worker = tokio::spawn(run_claimed(
        fx.db().clone(),
        Arc::clone(&fx.registry),
        stube_jobs::metrics::JobMetrics::default(),
        job.clone(),
        running.begin(job.claim_token),
        Arc::clone(running),
    ));
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks \
                 WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
            )
            .fetch_one(holder.conn())
            .await
            .unwrap();
            if waiting || worker.is_finished() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    (job, worker)
}

#[tokio::test]
async fn a_job_asked_for_again_starts_after_that_transaction_ends() {
    let (kind, mut starts) = announcing();
    let fx = Fixture::from_registry(8, registry(vec![kind])).await;
    let household = fx.household("A").await;
    let mut tx = fx.tx("files", household).await;
    let first = announce(&fx, &mut tx).await;
    tx.commit().await.unwrap();

    let mut asking = fx.tx("files", household).await;
    assert_eq!(announce(&fx, &mut asking).await, first);
    let (_, worker) = run_behind(&fx, &mut asking, &Arc::default()).await;
    assert!(starts.try_recv().is_err(), "the asking transaction is open");

    asking.commit().await.unwrap();
    assert_eq!(starts.recv().await, Some(first));
    worker.await.unwrap();
    assert_eq!(fx.job(first).await.0, "succeeded");
}

#[tokio::test]
async fn a_request_behind_a_claimed_job_that_still_waits_adds_a_new_job() {
    let (kind, mut starts) = announcing();
    let fx = Fixture::from_registry(8, registry(vec![kind])).await;
    let household = fx.household("A").await;
    let mut tx = fx.tx("files", household).await;
    let first = announce(&fx, &mut tx).await;
    tx.commit().await.unwrap();
    let mut asking = fx.tx("files", household).await;
    announce(&fx, &mut asking).await;
    let (_, worker) = run_behind(&fx, &mut asking, &Arc::default()).await;

    let again = announce(&fx, &mut asking).await;
    assert_ne!(again, first, "the claimed job may be past this change");
    asking.commit().await.unwrap();

    worker.await.unwrap();
    assert_eq!(starts.recv().await, Some(first));
    assert_eq!(fx.job(again).await.0, "scheduled");
}

#[tokio::test]
async fn a_job_that_waits_for_its_enqueuer_can_be_cancelled() {
    let (kind, mut starts) = announcing();
    let fx = Fixture::from_registry(8, registry(vec![kind])).await;
    let household = fx.household("A").await;
    let mut tx = fx.tx("files", household).await;
    let first = announce(&fx, &mut tx).await;
    tx.commit().await.unwrap();
    let mut asking = fx.tx("files", household).await;
    announce(&fx, &mut asking).await;
    let running = Arc::new(Running::default());
    let (job, worker) = run_behind(&fx, &mut asking, &running).await;

    // As a cancel request does: the row is not locked, and a heartbeat passes it on.
    let mut cancel = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET cancel_requested = true WHERE id = $1")
        .bind(first)
        .execute(cancel.conn())
        .await
        .unwrap();
    cancel.commit().await.unwrap();
    running.cancel(job.claim_token);
    tokio::time::timeout(Duration::from_secs(30), worker)
        .await
        .expect("ends while the asking transaction is open")
        .unwrap();
    asking.rollback().await.unwrap();

    assert!(starts.try_recv().is_err(), "the handler never ran");
    assert_eq!(fx.job(first).await.0, "cancelled");
}

async fn set_lineage(fx: &Fixture, id: JobId, key: &str, parent: Option<uuid::Uuid>) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET dedup_key = $2, automation_parent = $3 WHERE id = $1")
        .bind(id.uuid())
        .bind(key)
        .bind(parent)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn running_keyed(
    fx: &Fixture,
    household: stube_sdk::HouseholdId,
    key: &str,
    parent: Option<uuid::Uuid>,
) -> stube_jobs::queue::Claimed {
    let id = fx.pending("files", household, "files.thumbnail").await;
    set_lineage(fx, id, key, parent).await;
    let job = fx.claim("default", 1).await.remove(0);
    assert_eq!(job.id, id);
    job
}

async fn retry_state(fx: &Fixture, id: JobId) -> (String, Option<String>, bool) {
    let mut tx = fx.db().instance_tx().await.unwrap();
    let row: (String, Option<String>, bool) = sqlx::query_as(
        "SELECT state::text, error_code, cancel_requested FROM core.jobs WHERE id = $1",
    )
    .bind(id.uuid())
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

#[tokio::test]
async fn retry_supersedes_only_same_lineage() {
    let (p, q) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    let retry = JobOutcome::Retry {
        after: None,
        code: stube_sdk::jobs::ErrorCode::new("lineage").unwrap(),
    };

    let fx = Fixture::from_registry(5, registry(vec![])).await;
    let a = fx.household("A").await;
    let plain = running_keyed(&fx, a, "photo:supersede", None).await;
    let other = running_keyed(&fx, a, "photo:supersede", Some(q)).await;
    let same = running_keyed(&fx, a, "photo:supersede", Some(p)).await;
    let newer = running_keyed(&fx, a, "photo:supersede", Some(p)).await;
    let mut tx = fx.db().instance_tx().await.unwrap();
    let outcome = finish_to(tx.conn(), &newer, &retry).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(outcome.as_deref(), Some("scheduled"));
    assert!(retry_state(&fx, same.id).await.2);
    for id in [plain.id, other.id] {
        let state = retry_state(&fx, id).await;
        assert_eq!(state, ("running".to_owned(), None, false));
    }
    drop(fx);

    // An older retry is not cancelled by newer ordinary or other-root work.
    for (key, newer_parent) in [("photo:older", None), ("photo:other", Some(q))] {
        let fx = Fixture::from_registry(5, registry(vec![])).await;
        let a = fx.household("A").await;
        let older = running_keyed(&fx, a, key, Some(p)).await;
        let newer = fx.pending("files", a, "files.thumbnail").await;
        set_lineage(&fx, newer, key, newer_parent).await;
        let mut tx = fx.db().instance_tx().await.unwrap();
        let outcome = finish_to(tx.conn(), &older, &retry).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(outcome.as_deref(), Some("scheduled"));
        let expected = ("scheduled".to_owned(), Some("lineage".to_owned()), false);
        assert_eq!(retry_state(&fx, older.id).await, expected);
    }
}
