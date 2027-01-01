//! Repeating an approved execution keeps its identity and refuses a live Job
//! (household-workflows D10).

use serde_json::Value;
use stube_sdk::TxScope;
use stube_sdk::jobs::{JobError, Jobs as _};

use super::LABEL;
use super::repeat_support::{
    execution_key, executions_json, items, job_json, receipts, repeat, set_state,
};
use super::setup::{Case, service};
use crate::fixture::{begin, begin_core, pid, wait_until_blocked};

fn assert_reset(row: &Value) {
    assert!(
        matches!(row["state"].as_str(), Some("scheduled" | "pending")),
        "{row}"
    );
    assert_eq!(row["attempt"], 0, "{row}");
    assert!(row["error_code"].is_null(), "{row}");
    assert_eq!(row["cancel_requested"], false, "{row}");
    assert!(row["claim_token"].is_null(), "{row}");
    assert!(row["lease_expires_at"].is_null(), "{row}");
    assert!(row["finished_at"].is_null(), "{row}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeat_keeps_the_execution_identity() {
    // The item was added and the acknowledgement lost: the Job ended dead.
    {
        let case = Case::without_worker().await;
        let admin = case.f.admin_pool().await;
        let job = case.enqueue(r#"{"lost-ack":true}"#).await;
        let key = execution_key(&admin, job).await;
        case.release(job).await;
        case.worked(async {
            assert_eq!(case.answer().await, Ok(()));
            case.job_reaches(job, "dead").await;
        })
        .await;
        let ended = job_json(&admin, job).await;
        assert_eq!(ended["state"], "dead", "{ended}");
        assert_eq!(ended["attempt"], 1, "{ended}");
        assert_eq!(ended["error_code"], "unavailable", "{ended}");
        assert_eq!(items(&admin, case.f.home, case.list).await.len(), 1);
        assert_eq!(receipts(&admin, case.f.home).await, vec![key.clone()]);

        repeat(&case, job).await.unwrap();
        assert_reset(&job_json(&admin, job).await);
        case.worked(async {
            assert_eq!(case.answer().await, Ok(()), "the receipt answers");
            case.job_reaches(job, "succeeded").await;
        })
        .await;
        let finished = job_json(&admin, job).await;
        assert_eq!(finished["state"], "succeeded", "{finished}");
        assert_eq!(finished["attempt"], 1, "{finished}");
        assert_eq!(execution_key(&admin, job).await, key);
        assert_eq!(
            items(&admin, case.f.home, case.list).await,
            [(LABEL.to_owned(), false)]
        );
        assert_eq!(receipts(&admin, case.f.home).await, [key]);
        assert_eq!(executions_json(&admin, case.f.home).await.len(), 1);
    }

    // The item was never added: the Job failed its only attempt.
    {
        let case = Case::without_worker().await;
        let admin = case.f.admin_pool().await;
        let job = case.enqueue(r#"{"fail-once":true}"#).await;
        let key = execution_key(&admin, job).await;
        case.release(job).await;
        case.worked(async {
            case.job_reaches(job, "dead").await;
        })
        .await;
        assert_eq!(items(&admin, case.f.home, case.list).await, Vec::new());
        assert_eq!(receipts(&admin, case.f.home).await, Vec::<String>::new());

        repeat(&case, job).await.unwrap();
        assert_reset(&job_json(&admin, job).await);
        case.worked(async {
            assert_eq!(case.answer().await, Ok(()));
            case.job_reaches(job, "succeeded").await;
        })
        .await;
        assert_eq!(
            items(&admin, case.f.home, case.list).await,
            [(LABEL.to_owned(), false)]
        );
        assert_eq!(receipts(&admin, case.f.home).await, vec![key.clone()]);
        assert_eq!(execution_key(&admin, job).await, key);
        assert_eq!(executions_json(&admin, case.f.home).await.len(), 1);
    }

    // A cancelled Job repeats too.
    {
        let case = Case::without_worker().await;
        let admin = case.f.admin_pool().await;
        let job = case.enqueue("{}").await;
        let key = execution_key(&admin, job).await;
        let mut tx = begin(&case.f, case.f.home).await;
        service().cancel(&mut tx, job).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(job_json(&admin, job).await["state"], "cancelled");

        repeat(&case, job).await.unwrap();
        assert_reset(&job_json(&admin, job).await);
        case.worked(async {
            assert_eq!(case.answer().await, Ok(()));
            case.job_reaches(job, "succeeded").await;
        })
        .await;
        assert_eq!(
            items(&admin, case.f.home, case.list).await,
            [(LABEL.to_owned(), false)]
        );
        assert_eq!(receipts(&admin, case.f.home).await, vec![key.clone()]);
        assert_eq!(execution_key(&admin, job).await, key);
        assert_eq!(executions_json(&admin, case.f.home).await.len(), 1);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeat_refuses_a_live_job() {
    let case = Case::without_worker().await;
    let admin = case.f.admin_pool().await;
    let waiting = case.enqueue("{}").await;
    let running = case.enqueue_next_crossing().await;
    let succeeded = case.enqueue_next_crossing().await;
    set_state(&admin, running, "running").await;

    case.release(succeeded).await;
    case.worked(async {
        assert_eq!(case.answer().await, Ok(()));
        case.job_reaches(succeeded, "succeeded").await;
    })
    .await;
    assert_eq!(job_json(&admin, succeeded).await["state"], "succeeded");

    for (job, name) in [
        (waiting, "scheduled"),
        (running, "running"),
        (succeeded, "succeeded"),
    ] {
        let before_job = job_json(&admin, job).await;
        let before_executions = executions_json(&admin, case.f.home).await;
        assert_eq!(repeat(&case, job).await, Err(JobError::NotEnded), "{name}");
        assert_eq!(job_json(&admin, job).await, before_job, "{name}");
        assert_eq!(
            executions_json(&admin, case.f.home).await,
            before_executions,
            "{name}"
        );
    }

    // A conflict never prints private values.
    let conflict = JobError::NotEnded.into_problem();
    assert_eq!(conflict.status().as_u16(), 409);

    let cancelled = case.enqueue_next_crossing().await;
    let mut tx = begin(&case.f, case.f.home).await;
    service().cancel(&mut tx, cancelled).await.unwrap();
    tx.commit().await.unwrap();
    let ended = job_json(&admin, cancelled).await;

    // There is no worker here: the first repeat starts the job without claiming it.
    tx = begin(&case.f, case.f.home).await;
    service()
        .repeat_execution(&mut tx, cancelled)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        job_json(&admin, cancelled).await,
        ended,
        "rollback kept it ended"
    );

    let mut first = begin(&case.f, case.f.home).await;
    service()
        .repeat_execution(&mut first, cancelled)
        .await
        .unwrap();
    let first_pid = pid(first.conn()).await;
    let (db, home) = (case.f.db().clone(), case.f.home);
    let scope = TxScope::for_job(home, "test");
    let second = tokio::spawn(async move {
        let mut tx = begin_core(&db, &scope).await;
        let result = service().repeat_execution(&mut tx, cancelled).await;
        tx.rollback().await.unwrap();
        result
    });
    wait_until_blocked(first.conn(), first_pid, 1).await;
    first.commit().await.unwrap();
    assert_eq!(second.await.unwrap(), Err(JobError::NotEnded));
    let started = job_json(&admin, cancelled).await;
    assert_reset(&started);
}
