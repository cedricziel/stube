//! Concurrent REST and MCP retries start one Job once and parity agrees.

use super::retry_support::*;
use super::*;
use crate::fixture::{begin, pid, wait_until_blocked};
use crate::parity::Reply;
use std::time::Duration;

async fn mark_job_dead_and_run_failed(w: &World, run: Uuid, job: Uuid) {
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
}

async fn concurrent_retry(w: &World, rule: Uuid, run: Uuid) -> (Reply, Reply, String, String) {
    let binding = w.stored_rule(rule).await.unwrap().binding.unwrap();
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
    let user = w.user.clone();
    let agent = w.agent.clone();
    let rest_key = format!("rest-retry-{run}");
    let mcp_key = format!("mcp-retry-{run}");
    let rest_path = retry_path(run);
    let rest_key_for_call = rest_key.clone();
    let rest_addr = addr.clone();
    let rest_task = tokio::task::spawn_blocking(move || {
        rest_request_at(
            &rest_addr,
            &user,
            "POST",
            &rest_path,
            None,
            Some(&rest_key_for_call),
            None,
        )
    });
    let mcp_key_for_call = mcp_key.clone();
    let mcp_task = tokio::task::spawn_blocking(move || {
        let args = json!({"id": run.to_string(), "idempotency_key": mcp_key_for_call});
        mcp_request_at(&addr, &agent, "workflows_retry_run", &args)
    });
    wait_until_blocked(guard.conn(), guard_pid, 2).await;
    guard.rollback().await.unwrap();
    let rest = tokio::time::timeout(Duration::from_secs(20), rest_task)
        .await
        .unwrap()
        .unwrap();
    let mcp = tokio::time::timeout(Duration::from_secs(20), mcp_task)
        .await
        .unwrap()
        .unwrap();
    (rest, mcp, rest_key, mcp_key)
}

#[expect(
    clippy::too_many_arguments,
    reason = "the helper names the run, its Job and the expected item and receipt totals"
)]
async fn finish_retry(
    w: &World,
    rule: Uuid,
    run: Uuid,
    job: Uuid,
    key: &str,
    label: &str,
    expected_items: usize,
    expected_receipts: usize,
) {
    let (rest, mcp, rest_key, mcp_key) = concurrent_retry(w, rule, run).await;
    let winner_rest = rest.status == 200;
    let mcp_ok = is_success(&mcp);
    assert!(
        winner_rest ^ mcp_ok,
        "exactly one retry wins: {} // {}",
        rest.text,
        mcp.text
    );
    if !winner_rest {
        assert_problem(&rest, 409, "urn:stube:problem:conflict");
    }
    if !mcp_ok {
        assert_eq!(
            mcp.tool_problem()["type"].as_str(),
            Some("urn:stube:problem:conflict"),
            "{}",
            mcp.text
        );
        assert_eq!(
            mcp.tool_problem()["status"].as_u64(),
            Some(409),
            "{}",
            mcp.text
        );
    }
    let winner = if winner_rest { &rest } else { &mcp };
    let view = if winner_rest {
        winner.body.clone()
    } else {
        winner.structured().clone()
    };
    visible(&view, run, rule, "pending", None, true, false);
    let detail_rest = history_support::get_run_rest(w, &w.user, run);
    assert_status(&detail_rest, 200);
    let detail_mcp = history_support::get_run_mcp(w, &w.agent, run);
    assert!(is_success(&detail_mcp), "{}", detail_mcp.text);
    assert_eq!(detail_rest.body, *detail_mcp.structured());
    assert_eq!(view, detail_rest.body);

    assert_eq!(run_retries(w, run).await, 1);
    assert_eq!(run_job_id(w, run).await, Some(job));
    assert_eq!(execution_key(w, job).await, key);

    hold_job(w, job).await;
    let before_replay = snapshot(w, run).await;
    let replay = if winner_rest {
        retry_rest(w, &w.user, run, Some(&rest_key))
    } else {
        retry_mcp(w, &w.agent, run, Some(&mcp_key))
    };
    if winner_rest {
        assert_status(&replay, 200);
        assert!(replay.idempotency_replayed(), "{}", replay.text);
        assert_eq!(replay.body, view);
    } else {
        assert!(is_success(&replay), "{}", replay.text);
        assert_eq!(replay.structured(), &view);
    }
    assert_eq!(
        snapshot(w, run).await,
        before_replay,
        "a replay starts nothing"
    );
    assert_eq!(run_retries(w, run).await, 1);
    assert_eq!(run_job_id(w, run).await, Some(job));

    release_job(w, job).await;
    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(run).await;
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(run_job_id(w, run).await, Some(job));
    assert_eq!(execution_key(w, job).await, key);
    assert_eq!(run_retries(w, run).await, 1);
    let labels = item_labels(w).await;
    assert_eq!(labels.len(), expected_items, "{labels:?}");
    assert_eq!(
        labels.iter().filter(|entry| *entry == label).count(),
        1,
        "{labels:?}"
    );
    let keys = receipt_keys(w).await;
    assert_eq!(keys.len(), expected_receipts, "{keys:?}");
    assert_eq!(keys.iter().filter(|entry| *entry == key).count(), 1);
    let detail_rest = history_support::get_run_rest(w, &w.user, run);
    assert_status(&detail_rest, 200);
    let detail_mcp = history_support::get_run_mcp(w, &w.agent, run);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_retry_parity_one_effect() {
    let w = World::new().await;

    // A run that failed for a temporary reason after its item was added and the
    // acknowledgement was lost.
    let mut first_row = w.row;
    let first_label = "Already added";
    let first_rule = history_support::active_rule(&w, &w.user, &w.table, &first_row, first_label);
    assert_eq!(w.table.patch(&mut first_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut first_row, "2").await, 3);
    let first_run = wait_runs(&w, first_rule, 1).await[0].0;
    let first_job = job_id_for_run(&w, first_run).await.unwrap();
    let first_key = execution_key(&w, first_job).await;
    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(first_run).await;
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(item_labels(&w).await, vec![first_label.to_owned()]);
    assert_eq!(receipt_keys(&w).await.len(), 1);
    mark_job_dead_and_run_failed(&w, first_run, first_job).await;
    assert_eq!(run_job_id(&w, first_run).await, Some(first_job));
    finish_retry(
        &w,
        first_rule,
        first_run,
        first_job,
        &first_key,
        first_label,
        1,
        1,
    )
    .await;

    // A run that failed for a temporary reason before any item was added.
    let mut second_row = w.table.insert_row().await;
    let second_label = "Never added";
    let second_rule =
        history_support::active_rule(&w, &w.user, &w.table, &second_row, second_label);
    history_support::fail_item_inserts_for(&w, second_label).await;
    assert_eq!(w.table.patch(&mut second_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut second_row, "2").await, 3);
    let second_run = wait_runs(&w, second_rule, 1).await[0].0;
    let second_job = job_id_for_run(&w, second_run).await.unwrap();
    let second_key = execution_key(&w, second_job).await;
    let worker = Worker::start(&w.f);
    let finished = history_support::drive_retries(&w, second_run).await;
    worker.stop().await;
    history_support::clear_item_fault(&w).await;
    assert_eq!(finished, ("dead".into(), Some("unavailable".into())));
    let state = w.runs(second_rule).await;
    assert_eq!(state[0], (second_run, "failed".into(), true));
    assert_eq!(run_job_id(&w, second_run).await, Some(second_job));
    assert_eq!(item_labels(&w).await, vec![first_label.to_owned()]);
    assert_eq!(receipt_keys(&w).await.len(), 1);
    finish_retry(
        &w,
        second_rule,
        second_run,
        second_job,
        &second_key,
        second_label,
        2,
        2,
    )
    .await;
}
