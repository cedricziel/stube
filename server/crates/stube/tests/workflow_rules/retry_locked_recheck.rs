//! Retry rechecks the rule after locking the Job and its own rows.

use super::retry_support::*;
use super::*;
use crate::fixture::{begin, pid, wait_until_blocked};
use std::time::Duration;
use stube_sdk::db::sqlx;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn retry_locked_recheck_refuses_a_rule_turned_off_during_retry() {
    let w = World::new().await;
    let mut row = w.row;
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, "Locked rule");
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    let binding = w.stored_rule(rule).await.unwrap().binding.unwrap();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
                finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
                updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'failed', uncertain = true, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let before = snapshot(&w, run).await;

    // Hold the approval so the retry passes its first read and waits in repeat_execution.
    let mut guard = begin(&w.f, w.f.home).await;
    sqlx::query(
        "SELECT 1 FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 FOR UPDATE",
    )
    .bind(w.f.home)
    .bind(binding)
    .execute(guard.conn())
    .await
    .unwrap();
    let guard_pid = pid(guard.conn()).await;
    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let path = retry_path(run);
    let task = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "POST", &path, None, None, None)
    });
    wait_until_blocked(guard.conn(), guard_pid, 1).await;

    // Turn the rule off while the retry is blocked between its read and its locked recheck.
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.rules SET enabled = false, updated_at = now() \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(rule)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    guard.rollback().await.unwrap();
    let reply = tokio::time::timeout(Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_problem(&reply, 409, "urn:stube:problem:conflict");
    assert_eq!(
        snapshot(&w, run).await,
        before,
        "locked refusal changed state"
    );
    let mcp = retry_mcp(&w, &w.agent, run, None);
    assert_tool_problem(&mcp, 409, "urn:stube:problem:conflict");
    assert_eq!(snapshot(&w, run).await, before);
}
