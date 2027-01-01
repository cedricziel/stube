//! A run whose action refused its input shows `not_accepted` and cannot be retried.

use super::retry_support::*;
use super::*;
use stube_sdk::db::sqlx;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_run_shows_not_accepted_and_cannot_be_retried() {
    let w = World::new().await;
    let mut row = w.row;
    let label = "Refused item";
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, label);
    let binding = w.stored_rule(rule).await.unwrap().binding.unwrap();
    history_support::fail_item_inserts_for(&w, label).await;
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();

    let worker = Worker::start(&w.f);
    let finished = history_support::drive_retries(&w, run).await;
    worker.stop().await;
    history_support::clear_item_fault(&w).await;
    assert_eq!(finished, ("dead".into(), Some("unavailable".into())));

    // The approval input no longer matches the action's input schema.
    let admin = w.f.admin_pool().await;
    let changed = sqlx::query(
        "UPDATE core.record_approvals SET input = '{}'::jsonb \
         WHERE household_id = $1 AND binding_id = $2",
    )
    .bind(w.f.home)
    .bind(binding)
    .execute(&admin)
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    admin.close().await;

    let retried = retry_rest(&w, &w.user, run, None);
    assert_status(&retried, 200);
    visible(&retried.body, run, rule, "pending", None, true, false);
    assert_eq!(run_job_id(&w, run).await, Some(job));

    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(run).await;
    worker.stop().await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("invalid-input"), "{finished:?}");

    let detail = history_support::get_run_rest(&w, &w.user, run);
    assert_status(&detail, 200);
    let detail_mcp = history_support::get_run_mcp(&w, &w.agent, run);
    assert!(is_success(&detail_mcp), "{}", detail_mcp.text);
    assert_eq!(detail.body, *detail_mcp.structured());
    visible(
        &detail.body,
        run,
        rule,
        "failed",
        Some("not_accepted"),
        true,
        false,
    );
    assert_eq!(item_labels(&w).await, Vec::<String>::new());
    assert_eq!(receipt_keys(&w).await, Vec::<String>::new());

    let before = snapshot(&w, run).await;
    let again = retry_rest(&w, &w.user, run, None);
    assert_problem(&again, 409, "urn:stube:problem:conflict");
    let again_mcp = retry_mcp(&w, &w.agent, run, None);
    assert_tool_problem(&again_mcp, 409, "urn:stube:problem:conflict");
    assert_eq!(snapshot(&w, run).await, before);
}
