//! Every safe run outcome is visible with its plain reason and uncertainty flag.

use super::*;

fn visible(
    view: &Value,
    run: Uuid,
    rule: Uuid,
    status: &str,
    reason: Option<&str>,
    uncertain: bool,
) {
    assert_eq!(view["id"], json!(gid("workflows", "run", run).to_string()));
    assert_eq!(view["rule_id"], json!(expected_global(rule)));
    assert_eq!(view["available"], true);
    assert_eq!(view["status"], status, "{view}");
    assert_eq!(
        view["reason"],
        reason.map_or(Value::Null, |reason| json!(reason)),
        "{view}"
    );
    assert_eq!(view["uncertain"], uncertain, "{view}");
    assert!(view["created_at"].is_string(), "{view}");
    assert!(view["updated_at"].is_string(), "{view}");
    if status == "succeeded" {
        assert_eq!(
            view["uncertain"], false,
            "a succeeded run is never uncertain"
        );
    }
}

fn check_outcome(
    w: &World,
    callers: (&str, &str),
    rule: Uuid,
    run: Uuid,
    expected: (&str, Option<&str>, bool),
) {
    let (user, agent) = callers;
    let (status, reason, uncertain) = expected;
    let rest = history_support::get_run_rest(w, user, run);
    assert_status(&rest, 200);
    let mcp = history_support::get_run_mcp(w, agent, run);
    assert!(is_success(&mcp), "{}", mcp.text);
    assert_eq!(rest.body, *mcp.structured(), "{}", mcp.text);
    visible(&rest.body, run, rule, status, reason, uncertain);
    let list = history_support::list_runs_rest(w, user, rule, "");
    assert_status(&list, 200);
    assert_eq!(list.body["items"], json!([rest.body]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one household drives all five real outcomes through activation, delivery and a worker"
)]
async fn history_shows_each_outcome() {
    let w = World::new().await;

    // Succeeded and pending: two ordinary activated rules.
    let mut success_row = w.row;
    let rule_success =
        history_support::active_rule(&w, &w.user, &w.table, &success_row, "Succeeded item");
    let mut pending_row = w.table.insert_row().await;
    let rule_pending =
        history_support::active_rule(&w, &w.user, &w.table, &pending_row, "Pending item");

    // Cancelled by turning off the rule before the worker claims its job.
    let mut cancelled_row = w.table.insert_row().await;
    let rule_cancelled =
        history_support::active_rule(&w, &w.user, &w.table, &cancelled_row, "Cancelled item");

    // Stopped at execution by lost source authority, later restored to read it.
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);
    let owner = raw_principal(w.account, w.f.home, &[]);
    let shared_table = PantryStock::new(&w.f, owner).await;
    let mut shared_row = shared_table.insert_row().await;
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, true).await;
    let rule_stopped =
        history_support::active_rule(&w, &member_user, &shared_table, &shared_row, "Stopped item");

    // Failed after the last attempt: a real Tasks insert fault forces five unavailable attempts.
    let mut failed_row = w.table.insert_row().await;
    let failed_label = "Temporary failure";
    let rule_failed =
        history_support::active_rule(&w, &w.user, &w.table, &failed_row, failed_label);

    // All runs are created while no worker is running.
    assert_eq!(w.table.patch(&mut success_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut success_row, "2").await, 3);
    let run_success = wait_runs(&w, rule_success, 1).await[0].0;

    assert_eq!(w.table.patch(&mut pending_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut pending_row, "2").await, 3);
    let run_pending = wait_runs(&w, rule_pending, 1).await[0].0;

    assert_eq!(w.table.patch(&mut cancelled_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut cancelled_row, "2").await, 3);
    let run_cancelled = wait_runs(&w, rule_cancelled, 1).await[0].0;
    let disabled = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{rule_cancelled}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&disabled, 200);

    assert_eq!(shared_table.patch(&mut shared_row, "5").await, 2);
    assert_eq!(shared_table.patch(&mut shared_row, "2").await, 3);
    let run_stopped = wait_runs(&w, rule_stopped, 1).await[0].0;
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, false).await;

    assert_eq!(w.table.patch(&mut failed_row, "5").await, 2);
    assert_eq!(w.table.patch(&mut failed_row, "2").await, 3);
    let run_failed = wait_runs(&w, rule_failed, 1).await[0].0;
    history_support::fail_item_inserts_for(&w, failed_label).await;

    // A pending run is visible before any worker claims it.
    let pending_rest = history_support::get_run_rest(&w, &w.user, run_pending);
    assert_status(&pending_rest, 200);
    let pending_mcp = history_support::get_run_mcp(&w, &w.agent, run_pending);
    assert!(is_success(&pending_mcp), "{}", pending_mcp.text);
    assert_eq!(pending_rest.body, *pending_mcp.structured());
    visible(
        &pending_rest.body,
        run_pending,
        rule_pending,
        "pending",
        None,
        false,
    );
    let pending_list = history_support::list_runs_rest(&w, &w.user, rule_pending, "");
    assert_status(&pending_list, 200);
    assert_eq!(pending_list.body["items"], json!([pending_rest.body]));

    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(run_success).await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    let finished = w.wait_job_terminal(run_pending).await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    let finished = w.wait_job_terminal(run_cancelled).await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("cancelled"));
    let finished = w.wait_job_terminal(run_stopped).await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("stopped"));
    let finished = history_support::drive_retries(&w, run_failed).await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("unavailable"));
    worker.stop().await;
    history_support::clear_item_fault(&w).await;

    // Restore source access so the stopped run is readable with its safe reason.
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, true).await;

    check_outcome(
        &w,
        (&w.user, &w.agent),
        rule_success,
        run_success,
        ("succeeded", None, false),
    );
    check_outcome(
        &w,
        (&w.user, &w.agent),
        rule_pending,
        run_pending,
        ("succeeded", None, false),
    );
    check_outcome(
        &w,
        (&w.user, &w.agent),
        rule_cancelled,
        run_cancelled,
        ("cancelled", Some("rule_changed"), false),
    );
    check_outcome(
        &w,
        (&member_user, &member_agent),
        rule_stopped,
        run_stopped,
        ("stopped", Some("access_ended"), false),
    );
    check_outcome(
        &w,
        (&w.user, &w.agent),
        rule_failed,
        run_failed,
        ("failed", Some("temporary_failure"), true),
    );

    // The failure answer names no raw error, row ID, revision or label.
    let failed = history_support::get_run_rest(&w, &w.user, run_failed);
    let text = failed.text.clone();
    for secret in [
        failed_label,
        &failed_row.id.to_string(),
        "unavailable",
        "tasks.add-shopping-item",
    ] {
        assert!(!text.contains(secret), "{secret} leaked in {text}");
    }

    // A run of an earlier generation stays in the history after turning off, editing
    // and turning on again.
    let off = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{rule_success}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    let edited_input = new_rule_input(&w.table, success_row.id, &w.list, "Succeeded item edited");
    let edit = rest_request_at(
        &w.f.addr,
        &w.user,
        "PUT",
        &format!("{ROOT}/{rule_success}"),
        Some(3),
        None,
        Some(&edited_input.to_string()),
    );
    assert_status(&edit, 200);
    let on = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{rule_success}/enable"),
        Some(4),
        None,
        Some(&edited_input.to_string()),
    );
    assert_status(&on, 200);
    assert_eq!(on.body["revision"], 5);
    let list = history_support::list_runs_rest(&w, &w.user, rule_success, "");
    assert_status(&list, 200);
    assert_eq!(list.body["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        list.body["items"][0]["id"],
        json!(gid("workflows", "run", run_success).to_string())
    );
    assert_eq!(list.body["items"][0]["status"], "succeeded");
}
