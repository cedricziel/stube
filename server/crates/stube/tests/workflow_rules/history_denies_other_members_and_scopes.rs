//! Workflows run history denies other members, households, missing scope and unknown IDs.

use super::*;

fn tool_names(reply: &Reply) -> Vec<String> {
    reply.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers every read denial on REST and MCP"
)]
async fn history_denies_other_members_and_scopes() {
    let w = World::new().await;
    let made = w.create_rest("Denied rule");
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);
    let run = Uuid::now_v7();
    history_support::insert_run(&w, rule, run, 1, "2027-01-01T00:00:00Z").await;

    // The owner reads list and detail over both transports.
    let owner_list = history_support::list_runs_rest(&w, &w.user, rule, "");
    assert_status(&owner_list, 200);
    assert_eq!(
        owner_list.body["items"][0]["id"],
        json!(gid("workflows", "run", run).to_string())
    );
    let owner_list_mcp = history_support::list_runs_mcp(&w, &w.agent, rule, &json!({}));
    assert!(is_success(&owner_list_mcp), "{}", owner_list_mcp.text);
    assert_eq!(owner_list_mcp.structured(), &owner_list.body);
    let owner_detail = history_support::get_run_rest(&w, &w.user, run);
    assert_status(&owner_detail, 200);
    let owner_detail_mcp = history_support::get_run_mcp(&w, &w.agent, run);
    assert!(is_success(&owner_detail_mcp), "{}", owner_detail_mcp.text);
    assert_eq!(owner_detail_mcp.structured(), &owner_detail.body);

    // Unknown IDs are the same missing 404 for the owner.
    let missing_rule = Uuid::now_v7();
    let missing_run = Uuid::now_v7();
    let missing_runs = history_support::list_runs_rest(&w, &w.user, missing_rule, "");
    assert_problem(&missing_runs, 404, "urn:stube:problem:not-found");
    let missing_runs_mcp = history_support::list_runs_mcp(&w, &w.agent, missing_rule, &json!({}));
    assert_tool_problem(&missing_runs_mcp, 404, "urn:stube:problem:not-found");
    let missing_detail = history_support::get_run_rest(&w, &w.user, missing_run);
    assert_problem(&missing_detail, 404, "urn:stube:problem:not-found");
    let missing_detail_mcp = history_support::get_run_mcp(&w, &w.agent, missing_run);
    assert_tool_problem(&missing_detail_mcp, 404, "urn:stube:problem:not-found");

    // Another member sees the same 404 as a missing rule or run.
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_problem(&member_list, 404, "urn:stube:problem:not-found");
    assert_eq!(member_list.body, missing_runs.body);
    let member_list_mcp = history_support::list_runs_mcp(&w, &member_agent, rule, &json!({}));
    assert_tool_problem(&member_list_mcp, 404, "urn:stube:problem:not-found");
    assert_eq!(
        member_list_mcp.tool_problem(),
        missing_runs_mcp.tool_problem()
    );
    let member_detail = history_support::get_run_rest(&w, &member_user, run);
    assert_problem(&member_detail, 404, "urn:stube:problem:not-found");
    assert_eq!(member_detail.body, missing_detail.body);
    let member_detail_mcp = history_support::get_run_mcp(&w, &member_agent, run);
    assert_tool_problem(&member_detail_mcp, 404, "urn:stube:problem:not-found");
    assert_eq!(
        member_detail_mcp.tool_problem(),
        missing_detail_mcp.tool_problem()
    );

    // Another household sees the same 404.
    let _other_admin = enable_other(&w.f).await;
    let other_user = w.f.token("user", SCOPES, "/api", w.f.other);
    let other_agent = w.f.token("agent", SCOPES, "/mcp", w.f.other);
    let other_list = history_support::list_runs_rest(&w, &other_user, rule, "");
    assert_problem(&other_list, 404, "urn:stube:problem:not-found");
    assert_eq!(other_list.body, missing_runs.body);
    let other_list_mcp = history_support::list_runs_mcp(&w, &other_agent, rule, &json!({}));
    assert_tool_problem(&other_list_mcp, 404, "urn:stube:problem:not-found");
    let other_detail = history_support::get_run_rest(&w, &other_user, run);
    assert_problem(&other_detail, 404, "urn:stube:problem:not-found");
    assert_eq!(other_detail.body, missing_detail.body);
    let other_detail_mcp = history_support::get_run_mcp(&w, &other_agent, run);
    assert_tool_problem(&other_detail_mcp, 404, "urn:stube:problem:not-found");

    // Without workflows:read REST answers 403 and neither tool is listed.
    let no_scope_user = w.f.token("user", "core:read", "/api", w.f.home);
    let no_scope_agent = w.f.token("agent", "core:read", "/mcp", w.f.home);
    let denied_list = history_support::list_runs_rest(&w, &no_scope_user, rule, "");
    assert_problem(&denied_list, 403, "urn:stube:problem:forbidden");
    let denied_detail = history_support::get_run_rest(&w, &no_scope_user, run);
    assert_problem(&denied_detail, 403, "urn:stube:problem:forbidden");
    let listed = w.f.mcp_list(&no_scope_agent);
    let names = tool_names(&listed);
    assert!(
        !names.contains(&"workflows_list_runs".to_owned()),
        "{names:?}"
    );
    assert!(
        !names.contains(&"workflows_get_run".to_owned()),
        "{names:?}"
    );
    let hidden_list = history_support::list_runs_mcp(&w, &no_scope_agent, rule, &json!({}));
    assert_problem(&hidden_list, 403, "urn:stube:problem:forbidden");
    let hidden_detail = history_support::get_run_mcp(&w, &no_scope_agent, run);
    assert_problem(&hidden_detail, 403, "urn:stube:problem:forbidden");

    // workflows:read alone lists and reads both.
    let read_scopes = "core:read tables:read tasks:write workflows:read";
    let reader_user = w.f.token("user", read_scopes, "/api", w.f.home);
    let reader_agent = w.f.token("agent", read_scopes, "/mcp", w.f.home);
    let read_list = history_support::list_runs_rest(&w, &reader_user, rule, "");
    assert_eq!(read_list.body, owner_list.body);
    let read_detail = history_support::get_run_rest(&w, &reader_user, run);
    assert_eq!(read_detail.body, owner_detail.body);
    let reader_list_mcp = history_support::list_runs_mcp(&w, &reader_agent, rule, &json!({}));
    assert!(is_success(&reader_list_mcp), "{}", reader_list_mcp.text);
    assert_eq!(reader_list_mcp.structured(), &owner_list.body);
    let reader_detail_mcp = history_support::get_run_mcp(&w, &reader_agent, run);
    assert!(is_success(&reader_detail_mcp), "{}", reader_detail_mcp.text);
    assert_eq!(reader_detail_mcp.structured(), &owner_detail.body);
    let listed = w.f.mcp_list(&reader_agent);
    let names = tool_names(&listed);
    assert!(
        names.contains(&"workflows_list_runs".to_owned()),
        "{names:?}"
    );
    assert!(names.contains(&"workflows_get_run".to_owned()), "{names:?}");
}
