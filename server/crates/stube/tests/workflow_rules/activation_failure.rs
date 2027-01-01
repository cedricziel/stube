//! Every refusal to turn a rule on leaves the rule, its bindings and approvals unchanged.

use super::*;
use crate::fixture::pid;

type Snapshot = (StoredRule, (i64, i64, i64, i64));

async fn snapshot(w: &World, id: Uuid) -> Snapshot {
    (
        w.stored_rule(id).await.unwrap(),
        setup::count_relations(&w.f, w.f.home).await,
    )
}

async fn assert_same(w: &World, id: Uuid, before: &Snapshot) {
    assert_eq!(w.stored_rule(id).await.as_ref(), Some(&before.0));
    assert_eq!(
        setup::count_relations(&w.f, w.f.home).await,
        before.1,
        "binding, approval, run or job changed"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers every denied activation and a failure after bind"
)]
async fn activation_failure_leaves_rule_off() {
    let w = World::new().await;
    let other_list = create_list(&w.f, &w.user, "Another list").await;
    let second_row = w.table.insert_row().await;

    // A live rule that is already on keeps its binding and approval.
    let on_made = w.create_rest("Already on");
    assert_status(&on_made, 201);
    let on_id = local_id(&on_made.body["id"]);
    assert_status(&rest_enable(&w, on_id, 1, &w.input("Already on")), 200);
    let on_before = snapshot(&w, on_id).await;
    let on_again = rest_enable(&w, on_id, 2, &w.input("Already on"));
    assert_problem(&on_again, 409, "urn:stube:problem:conflict");
    assert_same(&w, on_id, &on_before).await;
    let on_mcp = mcp_enable_agreed(&w, &w.agent, &enable_args(&w.input("Already on"), on_id, 2));
    assert_tool_problem(&on_mcp, 409, "urn:stube:problem:conflict");
    assert_same(&w, on_id, &on_before).await;

    // Stale revision, different label, different list and different row all conflict.
    let made = w.create_rest("Reviewed label");
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);
    let input = w.input("Reviewed label");
    let before = snapshot(&w, rule).await;

    let stale = rest_enable(&w, rule, 0, &input);
    assert_problem(&stale, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;
    let stale_mcp = mcp_enable_agreed(&w, &w.agent, &enable_args(&input, rule, 0));
    assert_tool_problem(&stale_mcp, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;

    let label = rest_enable(&w, rule, 1, &w.input("Different label"));
    assert_problem(&label, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;

    let list_input = new_rule_input(&w.table, w.row.id, &other_list, "Reviewed label");
    let list = rest_enable(&w, rule, 1, &list_input);
    assert_problem(&list, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;
    let list_mcp = mcp_enable_agreed(&w, &w.agent, &enable_args(&list_input, rule, 1));
    assert_tool_problem(&list_mcp, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;

    let row_input = new_rule_input(&w.table, second_row.id, &w.list, "Reviewed label");
    let row = rest_enable(&w, rule, 1, &row_input);
    assert_problem(&row, 409, "urn:stube:problem:conflict");
    assert_same(&w, rule, &before).await;

    // A rule without a stored source is refused with 409.
    let legacy_made = w.create_rest("Legacy");
    assert_status(&legacy_made, 201);
    let legacy_id = local_id(&legacy_made.body["id"]);
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE m_workflows.rules SET collection_id = NULL, row_id = NULL, \
                stock_field_id = NULL, minimum_field_id = NULL WHERE id = $1",
    )
    .bind(legacy_id)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let legacy_before = snapshot(&w, legacy_id).await;
    let legacy = rest_enable(&w, legacy_id, 1, &w.input("Legacy"));
    assert_problem(&legacy, 409, "urn:stube:problem:conflict");
    assert_same(&w, legacy_id, &legacy_before).await;

    // Missing scopes are refused before any change.
    for scopes in [
        "core:read tables:read tasks:write",
        "core:read workflows:write tasks:write",
        "core:read workflows:write tables:read",
    ] {
        let token = w.f.token("user", scopes, "/api", w.f.home);
        let denied = rest_enable_as(&w, &token, rule, 1, &input);
        assert_problem(&denied, 403, "urn:stube:problem:forbidden");
        assert_same(&w, rule, &before).await;
    }
    let no_source_scope = w.f.token(
        "agent",
        "core:read workflows:write tasks:write",
        "/mcp",
        w.f.home,
    );
    let denied_mcp = mcp_enable_agreed(&w, &no_source_scope, &enable_args(&input, rule, 1));
    assert_tool_problem(&denied_mcp, 403, "urn:stube:problem:forbidden");
    assert_same(&w, rule, &before).await;

    // A source module turned off hides the source.
    let admin_token =
        w.f.token("user", "core:read core:write core:admin", "/api", w.f.home);
    toggle_as(&w.f, &admin_token, "tables", false).await;
    let off = rest_enable(&w, rule, 1, &input);
    assert_problem(&off, 404, "urn:stube:problem:not-found");
    assert_same(&w, rule, &before).await;
    toggle_as(&w.f, &admin_token, "tables", true).await;

    // Another member and another household get the missing-rule 404.
    let stranger = w.f.new_member().await;
    w.f.approve_account(stranger).await;
    let stranger_user = w.f.token_for(stranger, "user", SCOPES, "/api");
    let stranger_rest = rest_enable_as(&w, &stranger_user, rule, 1, &input);
    assert_problem(&stranger_rest, 404, "urn:stube:problem:not-found");
    assert_same(&w, rule, &before).await;
    let other_member_agent = w.f.token_for(stranger, "agent", SCOPES, "/mcp");
    let stranger_mcp = mcp_enable_agreed(&w, &other_member_agent, &enable_args(&input, rule, 1));
    assert_tool_problem(&stranger_mcp, 404, "urn:stube:problem:not-found");
    assert_same(&w, rule, &before).await;

    let _other_admin = enable_other(&w.f).await;
    let other_user = w.f.token("user", SCOPES, "/api", w.f.other);
    let other = rest_enable_as(&w, &other_user, rule, 1, &input);
    assert_problem(&other, 404, "urn:stube:problem:not-found");
    assert_same(&w, rule, &before).await;

    // Lost source access for the rule's owner.
    let source_member = w.f.new_member().await;
    w.f.approve_account(source_member).await;
    let source_actor = member_principal(source_member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&source_actor, rev, true).await;
    let source_user = w.f.token_for(source_member, "user", SCOPES, "/api");
    let source_input = new_rule_input(&w.table, w.row.id, &w.list, "Lost source");
    let source_made =
        w.f.rest(&source_user, "POST", ROOT, Some(source_input.clone()));
    assert_status(&source_made, 201);
    let source_rule = local_id(&source_made.body["id"]);
    let source_before = snapshot(&w, source_rule).await;
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&source_actor, rev, false).await;
    let lost_source = rest_enable_as(&w, &source_user, source_rule, 1, &source_input);
    assert_problem(&lost_source, 404, "urn:stube:problem:not-found");
    assert_same(&w, source_rule, &source_before).await;

    // Lost list access for the rule's owner (a guest no longer sees household lists).
    let list_member = w.f.new_member().await;
    w.f.approve_account(list_member).await;
    let list_actor = member_principal(list_member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&list_actor, rev, true).await;
    let list_user = w.f.token_for(list_member, "user", SCOPES, "/api");
    let lost_list_input = new_rule_input(&w.table, second_row.id, &w.list, "Lost list");
    let list_made =
        w.f.rest(&list_user, "POST", ROOT, Some(lost_list_input.clone()));
    assert_status(&list_made, 201);
    let list_rule = local_id(&list_made.body["id"]);
    let list_before = snapshot(&w, list_rule).await;
    setup::demote_guest(&w.f, w.f.home, list_member).await;
    let lost_list = rest_enable_as(&w, &list_user, list_rule, 1, &lost_list_input);
    assert_problem(&lost_list, 404, "urn:stube:problem:not-found");
    assert_same(&w, list_rule, &list_before).await;

    // A failure after bind rolls the inserted binding and approval back. Hold the
    // member row so activation waits in bind, then turn Tasks off before confirm.
    let after_made = w.create_rest("After bind");
    assert_status(&after_made, 201);
    let after_id = local_id(&after_made.body["id"]);
    let after_input = w.input("After bind");
    let after_before = snapshot(&w, after_id).await;
    let mut guard = begin_guard(&w.f, w.f.home).await;
    let locked = sqlx::query(
        "SELECT 1 FROM core.memberships WHERE household_id = $1 AND account_id = $2 FOR UPDATE",
    )
    .bind(w.f.home)
    .bind(w.account)
    .execute(guard.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(locked, 1);
    let guard_pid = pid(guard.conn()).await;
    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let path = enable_path(after_id);
    let body = after_input.to_string();
    let activation = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "POST", &path, Some(1), None, Some(&body))
    });
    fixture::wait_until_blocked(guard.conn(), guard_pid, 1).await;
    toggle_as(&w.f, &admin_token, "tasks", false).await;
    guard.rollback().await.unwrap();
    let reply = tokio::time::timeout(fixture::PATIENCE, activation)
        .await
        .unwrap()
        .unwrap();
    assert_problem(&reply, 404, "urn:stube:problem:not-found");
    assert_same(&w, after_id, &after_before).await;
    toggle_as(&w.f, &admin_token, "tasks", true).await;
}
