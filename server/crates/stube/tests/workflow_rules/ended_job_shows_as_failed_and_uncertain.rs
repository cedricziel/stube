//! A run whose Job ended without an outcome shows as failed and can be retried.

use super::retry_support::*;
use super::*;
use crate::fixture::{begin, pid, wait_until_blocked};
use stube_sdk::db::sqlx;

async fn cancel_job(w: &World, job: Uuid) {
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'cancelled', error_code = 'cancelled', \
                finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
                updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

async fn set_run_running(w: &World, run: Uuid) {
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'running', uncertain = false, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario checks an ended Job on a running and on a never-started run"
)]
async fn ended_job_shows_as_failed_and_uncertain() {
    let w = World::new().await;
    let mut running_row = w.row;
    let running_label = "Ended while running";
    let running_rule =
        history_support::active_rule(&w, &w.user, &w.table, &running_row, running_label);
    let mut pending_row = w.table.insert_row().await;
    let pending_label = "Cancelled before start";
    let pending_rule =
        history_support::active_rule(&w, &w.user, &w.table, &pending_row, pending_label);
    assert_eq!(w.table.patch(&mut running_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut running_row, "2").await, 3);
    assert_eq!(w.table.patch(&mut pending_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut pending_row, "2").await, 3);
    let running_run = wait_runs(&w, running_rule, 1).await[0].0;
    let pending_run = wait_runs(&w, pending_rule, 1).await[0].0;
    let running_job = job_id_for_run(&w, running_run).await.unwrap();
    let pending_job = job_id_for_run(&w, pending_run).await.unwrap();
    assert_eq!(run_job_id(&w, running_run).await, Some(running_job));
    assert_eq!(run_job_id(&w, pending_run).await, Some(pending_job));

    set_run_running(&w, running_run).await;
    cancel_job(&w, running_job).await;
    cancel_job(&w, pending_job).await;

    let files = setup::export_files(&w.f, w.account).await;
    for (run, rule, uncertain) in [
        (running_run, running_rule, true),
        (pending_run, pending_rule, false),
    ] {
        let detail_rest = history_support::get_run_rest(&w, &w.user, run);
        assert_status(&detail_rest, 200);
        let detail_mcp = history_support::get_run_mcp(&w, &w.agent, run);
        assert!(is_success(&detail_mcp), "{}", detail_mcp.text);
        assert_eq!(detail_rest.body, *detail_mcp.structured());
        visible(
            &detail_rest.body,
            run,
            rule,
            "failed",
            Some("interrupted"),
            uncertain,
            true,
        );
        let list = history_support::list_runs_rest(&w, &w.user, rule, "");
        assert_status(&list, 200);
        assert_eq!(list.body["items"], json!([detail_rest.body.clone()]));
        let list_mcp = history_support::list_runs_mcp(&w, &w.agent, rule, &json!({}));
        assert!(is_success(&list_mcp), "{}", list_mcp.text);
        assert_eq!(list_mcp.structured(), &list.body);
        let exported = history_support::exported_run(&files, run);
        visible(
            &exported,
            run,
            rule,
            "failed",
            Some("interrupted"),
            uncertain,
            true,
        );
    }

    // Both runs can be retried and succeed; the never-started run stays certain.
    let retried_rest = retry_rest(&w, &w.user, running_run, None);
    assert_status(&retried_rest, 200);
    visible(
        &retried_rest.body,
        running_run,
        running_rule,
        "pending",
        None,
        true,
        false,
    );
    let retried_mcp = retry_mcp(&w, &w.agent, pending_run, None);
    assert!(is_success(&retried_mcp), "{}", retried_mcp.text);
    visible(
        retried_mcp.structured(),
        pending_run,
        pending_rule,
        "pending",
        None,
        false,
        false,
    );
    assert_eq!(run_retries(&w, running_run).await, 1);
    assert_eq!(run_retries(&w, pending_run).await, 1);
    assert_eq!(run_job_id(&w, running_run).await, Some(running_job));
    assert_eq!(run_job_id(&w, pending_run).await, Some(pending_job));

    let worker = Worker::start(&w.f);
    let finished_running = w.wait_job_terminal(running_run).await;
    let finished_pending = w.wait_job_terminal(pending_run).await;
    worker.stop().await;
    assert_eq!(finished_running.0, "succeeded", "{finished_running:?}");
    assert_eq!(finished_pending.0, "succeeded", "{finished_pending:?}");
    assert_eq!(
        item_labels(&w).await,
        vec![pending_label.to_owned(), running_label.to_owned()]
    );
    assert_eq!(receipt_keys(&w).await.len(), 2);
    for (run, rule) in [(running_run, running_rule), (pending_run, pending_rule)] {
        let detail_rest = history_support::get_run_rest(&w, &w.user, run);
        assert_status(&detail_rest, 200);
        let detail_mcp = history_support::get_run_mcp(&w, &w.agent, run);
        assert!(is_success(&detail_mcp), "{}", detail_mcp.text);
        assert_eq!(detail_rest.body, *detail_mcp.structured());
        visible(
            &detail_rest.body,
            run,
            rule,
            "succeeded",
            None,
            false,
            false,
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_job_shows_the_outcome_saved_between_reads() {
    let w = World::new().await;
    let mut row = w.table.insert_row().await;
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, "Between reads");
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    set_run_running(&w, run).await;
    cancel_job(&w, job).await;

    let mut guard = begin(&w.f, w.f.home).await;
    sqlx::query("LOCK TABLE core.record_executions IN ACCESS EXCLUSIVE MODE")
        .execute(guard.conn())
        .await
        .unwrap();
    let guard_pid = pid(guard.conn()).await;
    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let path = history_support::run_path(run);
    let task = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "GET", &path, None, None, None)
    });
    wait_until_blocked(guard.conn(), guard_pid, 1).await;
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'succeeded', uncertain = false, \
                updated_at = now() WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    guard.rollback().await.unwrap();
    let reply = tokio::time::timeout(std::time::Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_status(&reply, 200);
    visible(&reply.body, run, rule, "succeeded", None, false, false);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn read_beside_a_retry_shows_the_restarted_run() {
    let w = World::new().await;
    let mut row = w.table.insert_row().await;
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, "Beside retry");
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    set_run_running(&w, run).await;
    cancel_job(&w, job).await;

    let mut guard = begin(&w.f, w.f.home).await;
    sqlx::query("LOCK TABLE core.record_executions IN ACCESS EXCLUSIVE MODE")
        .execute(guard.conn())
        .await
        .unwrap();
    let guard_pid = pid(guard.conn()).await;
    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let path = history_support::run_path(run);
    let task = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "GET", &path, None, None, None)
    });
    wait_until_blocked(guard.conn(), guard_pid, 1).await;
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.runs SET status = 'pending', retries = retries + 1, \
                uncertain = uncertain OR status = 'running', updated_at = now() \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let before = snapshot(&w, run).await;
    guard.rollback().await.unwrap();
    let reply = tokio::time::timeout(std::time::Duration::from_secs(20), task)
        .await
        .unwrap()
        .unwrap();
    assert_status(&reply, 200);
    visible(&reply.body, run, rule, "pending", None, true, false);
    assert_eq!(run_retries(&w, run).await, 1);
    assert_eq!(snapshot(&w, run).await, before, "the read changed state");
}
