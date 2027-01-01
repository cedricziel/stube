//! Editing a rule checks its revision, state and new targets (household-workflows 13c-change).

use super::*;
use crate::fixture::{pid, wait_until_blocked};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edits_fail_stale_and_only_one_of_two_concurrent_edits_wins() {
    let w = World::new().await;
    let created = w.create_rest("Oat milk");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    let path = format!("{ROOT}/{id}");

    let stale = w.rest_edit(id, 0, &w.input("Stale"));
    assert_problem(&stale, 409, "urn:stube:problem:conflict");
    let unchanged = w.stored_rule(id).await.unwrap();
    assert_eq!(unchanged.revision, 1);
    assert_eq!(unchanged.generation, 1);
    assert_eq!(unchanged.label, "Oat milk");

    // A changed definition raises the generation and the revision.
    let changed = w.rest_edit(id, 1, &w.input("Oat"));
    assert_status(&changed, 200);
    assert_eq!(changed.body["revision"], 2);
    assert_eq!(changed.body["label"], "Oat");
    assert_eq!(changed.body["enabled"], false);
    let stored = w.stored_rule(id).await.unwrap();
    assert_eq!((stored.revision, stored.generation), (2, 2));
    assert_eq!(stored.label, "Oat");

    // An equal definition raises only the revision.
    let equal = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&w.input("Oat"), id, 2),
    );
    assert!(is_success(&equal), "{}", equal.text);
    assert_eq!(equal.structured()["revision"], 3);
    assert_eq!(equal.structured()["label"], "Oat");
    let stored = w.stored_rule(id).await.unwrap();
    assert_eq!((stored.revision, stored.generation), (3, 2));

    let stale_mcp = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&w.input("Too late"), id, 2),
    );
    assert_tool_problem(&stale_mcp, 409, "urn:stube:problem:conflict");
    assert_eq!(w.stored_rule(id).await.unwrap().revision, 3);

    // Two edits on different collections race on one revision. The rule row is held
    // until both reach its lock, so only the rule lock decides the winner.
    let race_table = PantryStock::new(&w.f, raw_principal(w.account, w.f.home, &[])).await;
    let race_row = race_table.insert_row().await;
    let mut guard = begin_guard(&w.f, w.f.home).await;
    let locked = sqlx::query(
        "SELECT 1 FROM m_workflows.rules WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(w.f.home)
    .bind(id)
    .execute(guard.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(locked, 1);
    let guard_pid = pid(guard.conn()).await;
    let rest_input = new_rule_input(&race_table, race_row.id, &w.list, "Race REST");
    let race_rest = {
        let addr = w.f.addr.clone();
        let token = w.user.clone();
        let path = path.clone();
        let body = rest_input.to_string();
        tokio::task::spawn_blocking(move || {
            rest_request_at(&addr, &token, "PUT", &path, Some(3), None, Some(&body))
        })
    };
    let race_mcp = {
        let addr = w.f.addr.clone();
        let token = w.agent.clone();
        let args = update_input(&w.input("Race MCP"), id, 3);
        tokio::task::spawn_blocking(move || {
            mcp_request_at(&addr, &token, "workflows_update", &args)
        })
    };
    wait_until_blocked(guard.conn(), guard_pid, 2).await;
    guard.rollback().await.unwrap();
    let (rest, mcp) = tokio::join!(race_rest, race_mcp);
    let rest = rest.unwrap();
    let mcp = mcp.unwrap();
    let rest_won = rest.status == 200;
    let mcp_won = is_success(&mcp);
    assert_ne!(rest_won, mcp_won, "rest: {} mcp: {}", rest.text, mcp.text);
    if rest_won {
        assert_tool_problem(&mcp, 409, "urn:stube:problem:conflict");
    } else {
        assert_problem(&rest, 409, "urn:stube:problem:conflict");
    }
    let stored = w.stored_rule(id).await.unwrap();
    assert_eq!(stored.revision, 4);
    assert_eq!(stored.generation, 3);
    assert_eq!(
        stored.label,
        if rest_won { "Race REST" } else { "Race MCP" }
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn edits_refuse_active_rules_hidden_targets_and_other_owners() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);

    // A rule that is on cannot be edited.
    let active = w.create_rest("Active rule");
    assert_status(&active, 201);
    let active_id = local_id(&active.body["id"]);
    let binding = w
        .enable_rule(
            w.account,
            active_id,
            &w.table,
            w.row.id,
            &w.list,
            "Active rule",
        )
        .await;
    let refused = w.rest_edit(active_id, 1, &w.input("Changed"));
    assert_problem(&refused, 409, "urn:stube:problem:conflict");
    let refused_mcp = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&w.input("Changed"), active_id, 1),
    );
    assert_tool_problem(&refused_mcp, 409, "urn:stube:problem:conflict");
    let stored = w.stored_rule(active_id).await.unwrap();
    assert!(stored.enabled);
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.generation, 1);
    assert_eq!(stored.label, "Active rule");
    assert_eq!(stored.binding, Some(binding));
    assert_eq!(w.approval_count(binding).await, 1);

    // A hidden new source or list is 404 and leaves the rule unchanged.
    let rule = w.create_rest("Hidden target");
    assert_status(&rule, 201);
    let id = local_id(&rule.body["id"]);
    let hidden_table = PantryStock::new(&w.f, member_principal.clone()).await;
    let hidden_row = hidden_table.insert_row().await;
    let hidden_source = new_rule_input(&hidden_table, hidden_row.id, &w.list, "Hidden source");
    let refused = w.rest_edit(id, 1, &hidden_source);
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&hidden_source, id, 1),
    );
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");

    let _other_admin = enable_other(&w.f).await;
    let other_user = w.f.token("user", SCOPES, "/api", w.f.other);
    let other_list = create_list(&w.f, &other_user, "Other groceries").await;
    let hidden_list = new_rule_input(&w.table, w.row.id, &other_list, "Hidden list");
    let refused = w.rest_edit(id, 1, &hidden_list);
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&hidden_list, id, 1),
    );
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");

    // Another member with access to the new targets still gets the missing-rule 404.
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_principal, rev, true).await;
    let stolen = w.input("Stolen");
    let refused = rest_request_at(
        &w.f.addr,
        &member_user,
        "PUT",
        &format!("{ROOT}/{id}"),
        Some(1),
        None,
        Some(&stolen.to_string()),
    );
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused = mcp_request_at(
        &w.f.addr,
        &member_agent,
        "workflows_update",
        &update_input(&stolen, id, 1),
    );
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");

    let stored = w.stored_rule(id).await.unwrap();
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.generation, 1);
    assert_eq!(stored.label, "Hidden target");
    assert!(!stored.enabled);
    assert!(stored.binding.is_none());
}
