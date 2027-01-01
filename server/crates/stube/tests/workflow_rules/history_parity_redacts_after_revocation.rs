//! Workflows run history agrees over REST and MCP and hides its details after access ends.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "source and list revocation share the visible, hidden and restored assertions"
)]
async fn history_parity_redacts_after_revocation() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);

    // A shared pantry table the member may read, with a real activated rule.
    let owner = raw_principal(w.account, w.f.home, &[]);
    let shared_table = PantryStock::new(&w.f, owner).await;
    let mut shared_row = shared_table.insert_row().await;
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, true).await;
    let rule = history_support::active_rule(
        &w,
        &member_user,
        &shared_table,
        &shared_row,
        "Secret source",
    );

    let worker = Worker::start(&w.f);
    assert_eq!(shared_table.patch(&mut shared_row, "5").await, 2);
    assert_eq!(shared_table.patch(&mut shared_row, "2").await, 3);
    let runs = wait_runs(&w, rule, 1).await;
    let run = runs[0].0;
    let finished = w.wait_job_terminal(run).await;
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");

    // Visible parity over detail and list.
    let visible_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_status(&visible_detail, 200);
    let visible_mcp = history_support::get_run_mcp(&w, &member_agent, run);
    assert!(is_success(&visible_mcp), "{}", visible_mcp.text);
    assert_eq!(visible_detail.body, *visible_mcp.structured());
    assert_eq!(
        visible_detail.body["id"],
        json!(gid("workflows", "run", run).to_string())
    );
    assert_eq!(visible_detail.body["rule_id"], json!(expected_global(rule)));
    assert_eq!(visible_detail.body["available"], true);
    assert_eq!(visible_detail.body["status"], "succeeded");
    assert_eq!(visible_detail.body["reason"], Value::Null);
    assert_eq!(visible_detail.body["uncertain"], false);
    assert!(visible_detail.body["created_at"].is_string());
    assert!(visible_detail.body["updated_at"].is_string());

    let visible_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_status(&visible_list, 200);
    let visible_list_mcp = history_support::list_runs_mcp(&w, &member_agent, rule, &json!({}));
    assert!(is_success(&visible_list_mcp), "{}", visible_list_mcp.text);
    assert_eq!(visible_list.body, *visible_list_mcp.structured());
    assert_eq!(visible_list.body["items"], json!([visible_detail.body]));

    let export_visible = w.export_text(member).await;
    assert!(
        export_visible.contains(&gid("workflows", "run", run).to_string()),
        "{export_visible}"
    );
    assert!(
        export_visible.contains("\"reason\": null"),
        "{export_visible}"
    );
    assert!(
        export_visible.contains("\"uncertain\": false"),
        "{export_visible}"
    );
    assert!(
        export_visible.contains("\"created_at\""),
        "{export_visible}"
    );
    assert!(
        export_visible.contains("\"updated_at\""),
        "{export_visible}"
    );

    // Source access ends: only IDs, availability and the generic stopped state remain.
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, false).await;
    let hidden_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_status(&hidden_detail, 200);
    let hidden_detail_mcp = history_support::get_run_mcp(&w, &member_agent, run);
    assert!(is_success(&hidden_detail_mcp), "{}", hidden_detail_mcp.text);
    assert_eq!(hidden_detail.body, *hidden_detail_mcp.structured());
    history_support::assert_hidden(&hidden_detail.body, run, rule);

    let hidden_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_status(&hidden_list, 200);
    let hidden_list_mcp = history_support::list_runs_mcp(&w, &member_agent, rule, &json!({}));
    assert!(is_success(&hidden_list_mcp), "{}", hidden_list_mcp.text);
    assert_eq!(hidden_list.body, *hidden_list_mcp.structured());
    assert_eq!(hidden_list.body["items"], json!([hidden_detail.body]));
    history_support::assert_hidden_run_export(&w, member, run, rule).await;

    // Restored source access shows them again.
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, true).await;
    let restored_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_eq!(restored_detail.body, visible_detail.body);
    let restored_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_eq!(restored_list.body, visible_list.body);
    let export_restored = w.export_text(member).await;
    assert!(
        export_restored.contains("\"reason\": null"),
        "{export_restored}"
    );
    assert!(
        export_restored.contains("\"uncertain\": false"),
        "{export_restored}"
    );

    // List access ends separately when the member becomes a guest.
    setup::demote_guest(&w.f, w.f.home, member).await;
    let hidden_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_status(&hidden_detail, 200);
    let hidden_detail_mcp = history_support::get_run_mcp(&w, &member_agent, run);
    assert_eq!(hidden_detail.body, *hidden_detail_mcp.structured());
    history_support::assert_hidden(&hidden_detail.body, run, rule);
    let hidden_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_status(&hidden_list, 200);
    assert_eq!(hidden_list.body["items"], json!([hidden_detail.body]));
    history_support::assert_hidden_run_export(&w, member, run, rule).await;

    // Restored list access shows them again.
    setup::restore_member(&w.f, w.f.home, member).await;
    let restored_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_eq!(restored_detail.body, visible_detail.body);
    let restored_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_eq!(restored_list.body, visible_list.body);
    let export_restored = w.export_text(member).await;
    assert!(
        export_restored.contains("\"reason\": null"),
        "{export_restored}"
    );
    assert!(
        export_restored.contains("\"uncertain\": false"),
        "{export_restored}"
    );
}
