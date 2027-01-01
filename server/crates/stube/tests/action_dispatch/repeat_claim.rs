//! An old attempt cannot finish or act after its Job was repeated (household-workflows D10).

use stube_sdk::actions::ActionError;
use stube_sdk::db::sqlx;

use super::LABEL;
use super::repeat_support::{executions_json, items, job_json, receipts, repeat};
use super::setup::Case;
use crate::fixture::{wait_until, wait_until_blocked};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_attempt_cannot_finish_or_write_after_a_repeat() {
    let case = Case::without_worker().await;
    let admin = case.f.admin_pool().await;
    // Slow kind: its 120s lease keeps the old attempt's heartbeat from aborting it while it waits.
    let job = case.enqueue(r#"{"slow":true}"#).await;
    case.release(job).await;
    case.worked(async {
        let (mut guard, guard_pid) = case.stop_before_write().await;
        wait_until_blocked(guard.conn(), guard_pid, 1).await;
        let old = job_json(&admin, job).await;
        assert_eq!(old["state"], "running", "{old}");
        assert_eq!(old["attempt"], 1, "{old}");
        let old_token = old["claim_token"].as_str().unwrap().to_owned();

        // The lease is lost and the Job goes dead while its attempt waits on the action.
        sqlx::query(
            "UPDATE core.jobs SET state = 'dead', error_code = 'lease-expired', \
                    finished_at = now(), lease_expires_at = NULL, updated_at = now() \
             WHERE id = $1",
        )
        .bind(job)
        .execute(&admin)
        .await
        .unwrap();
        repeat(&case, job).await.unwrap();

        wait_until("the repeated Job gets a new claim", || async {
            let row = job_json(&admin, job).await;
            let token = row["claim_token"].as_str();
            (row["state"] == "running" && token.is_some() && token != Some(old_token.as_str()))
                .then_some(())
        })
        .await;
        let new = job_json(&admin, job).await;
        assert_eq!(new["attempt"], 1, "{new}");
        assert_ne!(new["claim_token"].as_str(), Some(old_token.as_str()));

        // Both the old attempt and the new one wait on the same action lock.
        wait_until_blocked(guard.conn(), guard_pid, 2).await;
        guard.commit().await.unwrap();

        let first = case.answer().await;
        let second = case.answer().await;
        assert!(
            matches!(
                (&first, &second),
                (Ok(()), Err(ActionError::Unavailable)) | (Err(ActionError::Unavailable), Ok(()))
            ),
            "{first:?} {second:?}"
        );
        case.job_reaches(job, "succeeded").await;
    })
    .await;

    let finished = job_json(&admin, job).await;
    assert_eq!(finished["state"], "succeeded", "{finished}");
    assert_eq!(finished["attempt"], 1, "{finished}");
    assert_eq!(
        items(&admin, case.f.home, case.list).await,
        [(LABEL.to_owned(), false)]
    );
    assert_eq!(receipts(&admin, case.f.home).await.len(), 1);
    assert_eq!(executions_json(&admin, case.f.home).await.len(), 1);
}
