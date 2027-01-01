//! A claimed job runs its approved action under the member's live approval
//! (household-workflows 12c3), through the server's own worker.
#![cfg(all(feature = "tables", feature = "tasks"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/fixture.rs"]
mod fixture;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "action_dispatch/races.rs"]
mod races;
#[path = "action_dispatch/repeat.rs"]
mod repeat;
#[path = "action_dispatch/repeat_claim.rs"]
mod repeat_claim;
#[path = "action_dispatch/repeat_consent.rs"]
mod repeat_consent;
#[path = "action_dispatch/repeat_prune.rs"]
mod repeat_prune;
#[path = "action_dispatch/repeat_support.rs"]
mod repeat_support;
#[path = "action_dispatch/setup.rs"]
mod setup;

use std::time::Duration;

use fixture::{begin, choose, pid, wait_until_blocked};
use setup::{ACTION, Case, LABEL, STRICT};
use stube_db::households::Households;
use stube_identity::accounts::{AccountStatus, Accounts};
use stube_sdk::actions::ActionError;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::JobId;

fn accounts(case: &Case) -> Accounts {
    Accounts::new(case.f.db().clone())
}

/// Runs `sql` on `job` as the worker that reaps or claims it would.
async fn change_job(case: &Case, job: JobId, sql: &'static str) {
    let mut tx = case.f.db().instance_tx().await.unwrap();
    let changed = sqlx::query(sql).bind(job).execute(tx.conn()).await;
    assert_eq!(changed.unwrap().rows_affected(), 1);
    tx.commit().await.unwrap();
}

async fn request_cancel(case: &Case, job: JobId) {
    let sql = "UPDATE core.jobs SET cancel_requested = true WHERE id = $1";
    change_job(case, job, sql).await;
}

async fn suspend(case: &Case) {
    let mut tx = case.f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.household_settings (household_id, suspended_at) \
         VALUES ($1, now()) \
         ON CONFLICT (household_id) DO UPDATE SET suspended_at = now()",
    )
    .bind(case.f.home)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn repeated_dispatch_writes_once_under_the_execution_key() {
    let case = Case::new().await;
    let job = case.enqueue(r#"{"twice":true}"#).await;
    case.release(job).await;
    assert_eq!(case.answer().await, Ok(()));
    assert_eq!(case.answer().await, Ok(()));
    let once = (vec![LABEL.to_owned()], vec![case.key().await]);
    assert_eq!(case.written().await, once);
    case.job_reaches(job, "succeeded").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standalone_worker_runs_the_approved_action() {
    let case = Case::without_worker().await;
    let job = case.enqueue("{}").await;
    case.release(job).await;
    let finished = async {
        assert_eq!(case.answer().await, Ok(()));
        case.job_reaches(job, "succeeded").await;
    };
    Box::pin(case.worked(finished)).await;
    let once = (vec![LABEL.to_owned()], vec![case.key().await]);
    assert_eq!(case.written().await, once);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn action_gets_no_scope_beyond_the_approval() {
    let case = Case::approving(ACTION, &["tasks:read"]).await;
    let job = case.enqueue("{}").await;
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Forbidden));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancelled_action_rolls_back() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let (mut guard, pid) = case.stop_before_write().await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 1).await;
    let cancel = tokio::time::timeout(Duration::from_secs(2), request_cancel(&case, job)).await;
    assert!(
        cancel.is_ok(),
        "a running action kept its job from being cancelled"
    );
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
    case.job_reaches(job, "cancelled").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_connection_rolls_back_and_the_retry_keeps_the_key() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let key = case.key().await;
    let (mut guard, pid) = case.stop_before_write().await;
    case.release(job).await;
    let action = wait_until_blocked(guard.conn(), pid, 1).await[0];
    let admin = case.f.admin_pool().await;
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(action)
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Unavailable));
    case.nothing_written().await;
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Ok(()));
    assert_eq!(case.written().await, (vec![LABEL.to_owned()], vec![key]));
    case.job_reaches(job, "succeeded").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn waiting_action_keeps_its_lease() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let (mut guard, pid) = case.stop_before_write().await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 1).await;
    // Three leases.
    tokio::time::sleep(Duration::from_secs(3)).await;
    let mut tx = case.f.db().instance_tx().await.unwrap();
    let leased: bool = sqlx::query_scalar(
        "SELECT state = 'running' AND lease_expires_at > now() FROM core.jobs WHERE id = $1",
    )
    .bind(job)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert!(leased, "the action kept its own heartbeat waiting");
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Ok(()));
    case.job_reaches(job, "succeeded").await;
    assert_eq!(case.job(job).await.1, 1, "the job ran again");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn job_without_its_own_execution_is_denied() {
    let case = Case::new().await;
    let approved = case.enqueue("{}").await;
    for household in [case.f.home, case.f.other] {
        let job = case.enqueue_ordinary(household).await;
        case.release(job).await;
        assert_eq!(case.answer().await, Err(ActionError::Forbidden));
    }

    // Even an execution that names this approval gives another household nothing.
    let job = case.enqueue_ordinary(case.f.other).await;
    let admin = case.f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.record_executions \
           (household_id, execution_key, binding_id, rule, generation, module, row_id, \
            revision, action, event_id, approval_id, job_id) \
         SELECT $1, execution_key, binding_id, rule, generation, module, row_id, \
                revision, action, event_id, approval_id, $2 \
           FROM core.record_executions WHERE job_id = $3",
    )
    .bind(case.f.other)
    .bind(job)
    .bind(approved)
    .execute(&admin)
    .await
    .unwrap();
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unknown_action_is_denied() {
    let case = Case::approving("tasks.unknown", &["tasks:write"]).await;
    let job = case.enqueue("{}").await;
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Forbidden));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabled_source_or_target_module_stops_the_action() {
    for module in ["tables", "tasks"] {
        let case = Case::new().await;
        let job = case.enqueue("{}").await;
        choose(&case.f, case.f.home, module, false).await;
        case.release(job).await;
        assert_eq!(case.answer().await, Err(ActionError::Stopped), "{module}");
        case.nothing_written().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn input_outside_the_schema_never_reaches_the_handler() {
    let case = Case::approving(STRICT, &["tasks:write"]).await;
    let job = case.enqueue("{}").await;
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::InvalidInput));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabled_account_stops_the_action() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let member = case.member.account_id().unwrap();
    accounts(&case)
        .set_status(member, AccountStatus::Disabled)
        .await
        .unwrap();
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn household_deleted_after_the_claim_stops_the_action() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    // Stops the host at its first read: a deleted household's jobs are never claimed.
    let mut guard = case.f.admin_pool().await.begin().await.unwrap();
    sqlx::query("LOCK TABLE core.record_executions IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *guard)
        .await
        .unwrap();
    let pid = pid(&mut guard).await;
    case.release(job).await;
    wait_until_blocked(&mut guard, pid, 1).await;
    Households::new(case.f.db().clone())
        .soft_delete(case.f.home)
        .await
        .unwrap();
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn household_suspended_after_the_claim_stops_the_action() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    let mut guard = case.f.admin_pool().await.begin().await.unwrap();
    sqlx::query("LOCK TABLE core.record_executions IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *guard)
        .await
        .unwrap();
    let pid = pid(&mut guard).await;
    case.release(job).await;
    wait_until_blocked(&mut guard, pid, 1).await;
    suspend(&case).await;
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.nothing_written().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lifted_suspension_never_revives_a_stopped_job() {
    let case = Case::new().await;
    let job = case.enqueue("{}").await;
    suspend(&case).await;
    case.release(job).await;
    assert_eq!(case.answer().await, Err(ActionError::Stopped));
    case.job_reaches(job, "dead").await;

    let mut tx = case.f.db().instance_tx().await.unwrap();
    sqlx::query("UPDATE core.household_settings SET suspended_at = NULL WHERE household_id = $1")
        .bind(case.f.home)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(case.job(job).await.0, "dead");
    case.nothing_written().await;
    let mut tx = begin(&case.f, case.f.home).await;
    let approvals: i64 =
        sqlx::query_scalar("SELECT count(*) FROM core.record_approvals WHERE household_id = $1")
            .bind(case.f.home)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(approvals, 1);

    let next = case.enqueue_next_crossing().await;
    case.release(next).await;
    assert_eq!(case.answer().await, Ok(()));
    let (items, receipts) = case.written().await;
    assert_eq!(items, vec![LABEL.to_owned()]);
    assert_eq!(receipts.len(), 1);
    case.job_reaches(next, "succeeded").await;
    assert_eq!(case.job(job).await.0, "dead");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replaced_claim_is_unavailable_and_the_new_one_writes_once() {
    let case = Case::new().await;
    let job = case.enqueue(r#"{"slow":true}"#).await;
    let key = case.key().await;
    let (mut guard, pid) = case.stop_before_write().await;
    case.release(job).await;
    wait_until_blocked(guard.conn(), pid, 1).await;
    let replace = "UPDATE core.jobs SET claim_token = gen_random_uuid() WHERE id = $1";
    change_job(&case, job, replace).await;
    guard.commit().await.unwrap();
    assert_eq!(case.answer().await, Err(ActionError::Unavailable));
    case.nothing_written().await;

    let requeue = "UPDATE core.jobs SET state = 'pending', claim_token = NULL, \
                          lease_expires_at = NULL WHERE id = $1";
    change_job(&case, job, requeue).await;
    assert_eq!(case.answer().await, Ok(()));
    assert_eq!(case.written().await, (vec![LABEL.to_owned()], vec![key]));
    case.job_reaches(job, "succeeded").await;
}
