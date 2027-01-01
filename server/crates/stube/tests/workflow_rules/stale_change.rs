//! Stale revisions leave an enabled rule and its binding untouched (household-workflows 13c-change).

use super::*;

async fn assert_enabled_intact(w: &World, id: Uuid, binding: Uuid) {
    let stored = w.stored_rule(id).await.unwrap();
    assert!(stored.enabled);
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.binding, Some(binding));
    assert_eq!(
        w.binding_row(binding).await.unwrap().0,
        Some(w.table.table_id())
    );
    assert_eq!(w.approval_count(binding).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_disable_and_delete_leave_an_enabled_rule_intact() {
    let w = World::new().await;
    let created = w.create_rest("Enabled rule");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    let binding = w
        .enable_rule(w.account, id, &w.table, w.row.id, &w.list, "Enabled rule")
        .await;
    let disable_path = format!("{ROOT}/{id}/disable");
    let item_path = format!("{ROOT}/{id}");

    let stale_disable = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &disable_path,
        Some(0),
        None,
        None,
    );
    assert_problem(&stale_disable, 409, "urn:stube:problem:conflict");
    assert_enabled_intact(&w, id, binding).await;

    let stale_disable_mcp =
        w.f.mcp_call(&w.agent, "workflows_disable", &disable_args(id, 0));
    assert_tool_problem(&stale_disable_mcp, 409, "urn:stube:problem:conflict");
    assert_enabled_intact(&w, id, binding).await;

    let stale_delete = rest_request_at(
        &w.f.addr,
        &w.user,
        "DELETE",
        &item_path,
        Some(0),
        None,
        None,
    );
    assert_problem(&stale_delete, 409, "urn:stube:problem:conflict");
    assert_enabled_intact(&w, id, binding).await;

    let stale_delete_mcp = w.f.mcp_call(
        &w.agent,
        "workflows_delete",
        &delete_args(id, 0, Some("stale-delete")),
    );
    assert_tool_problem(&stale_delete_mcp, 409, "urn:stube:problem:conflict");
    assert_enabled_intact(&w, id, binding).await;
}
