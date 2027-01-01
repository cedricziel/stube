//! Deleting a rule removes its runs, tuples and active binding (household-workflows 13c-change).

use super::*;

async fn assert_gone(w: &World, rule_id: Uuid, binding: Uuid, label: &str) {
    assert!(w.stored_rule(rule_id).await.is_none());
    assert_eq!(w.run_count(rule_id).await, 0);
    assert_eq!(w.tuple_count(rule_id).await, 0);
    let row = w.binding_row(binding).await;
    assert!(
        row.as_ref()
            .is_none_or(|(collection, _, _)| collection.is_none()),
        "binding for {label} stayed enabled: {row:?}"
    );
    assert_eq!(w.approval_count(binding).await, 0);
    assert_eq!(w.crossing_count(binding).await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deleted_rule_leaves_nothing() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_actor = member_principal(member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, true).await;

    let row_b = w.table.insert_row().await;
    let input_a = new_rule_input(&w.table, w.row.id, &w.list, "Delete REST");
    let input_b = new_rule_input(&w.table, row_b.id, &w.list, "Delete MCP");
    let made_a = w.f.rest(&member_user, "POST", ROOT, Some(input_a));
    assert_status(&made_a, 201);
    let id_a = local_id(&made_a.body["id"]);
    let made_b = w.f.rest(&member_user, "POST", ROOT, Some(input_b));
    assert_status(&made_b, 201);
    let id_b = local_id(&made_b.body["id"]);
    let binding_a = w
        .enable_rule(member, id_a, &w.table, w.row.id, &w.list, "Delete REST")
        .await;
    let binding_b = w
        .enable_rule(member, id_b, &w.table, row_b.id, &w.list, "Delete MCP")
        .await;

    // Give each rule a pending run and crossing worth removing.
    let mut row_a = w.row;
    let mut row_b = row_b;
    w.table.patch(&mut row_a, "2").await;
    w.table.patch(&mut row_b, "2").await;
    let _run_a = w.wait_run(id_a).await;
    let _run_b = w.wait_run(id_b).await;
    assert_eq!(w.run_count(id_a).await, 1);
    assert_eq!(w.run_count(id_b).await, 1);

    // Both rules are deleted after source and list access ended.
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, false).await;

    let path_a = format!("{ROOT}/{id_a}");
    let deleted = w.rest_idem(&member_user, "DELETE", &path_a, 1, "delete-rest", None);
    assert_status(&deleted, 204);
    assert!(deleted.text.is_empty(), "{}", deleted.text);
    assert_gone(&w, id_a, binding_a, "REST rule").await;

    let replay = w.rest_idem(&member_user, "DELETE", &path_a, 1, "delete-rest", None);
    assert_status(&replay, 204);
    assert!(replay.idempotency_replayed(), "{}", replay.text);
    assert!(replay.text.is_empty(), "{}", replay.text);

    // Another member using the same key is not answered from the stored reply.
    let stranger = w.rest_idem(&w.user, "DELETE", &path_a, 1, "delete-rest", None);
    assert_problem(&stranger, 404, "urn:stube:problem:not-found");
    assert!(!stranger.idempotency_replayed(), "{}", stranger.text);

    let args_b = delete_args(id_b, 1, Some("delete-mcp"));
    let deleted_mcp = w.f.mcp_call(&member_agent, "workflows_delete", &args_b);
    assert!(is_success(&deleted_mcp), "{}", deleted_mcp.text);
    assert_eq!(deleted_mcp.structured()["deleted"], true);
    for secret in [
        "Delete MCP",
        w.list.to_string().as_str(),
        id_b.to_string().as_str(),
    ] {
        assert!(
            !deleted_mcp.text.contains(secret),
            "secret leaked in {}",
            deleted_mcp.text
        );
    }
    assert_gone(&w, id_b, binding_b, "MCP rule").await;

    let replay_mcp = mcp_request_at(&w.f.addr, &member_agent, "workflows_delete", &args_b);
    assert!(is_success(&replay_mcp), "{}", replay_mcp.text);
    assert_eq!(replay_mcp.structured(), deleted_mcp.structured());
    let stranger_mcp = mcp_request_at(&w.f.addr, &w.agent, "workflows_delete", &args_b);
    assert_tool_problem(&stranger_mcp, 404, "urn:stube:problem:not-found");

    // The REST idempotency record kept only the rule ID.
    let admin = w.f.admin_pool().await;
    let stored: Vec<(bool, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT sealed, body FROM core.idempotency_keys ORDER BY sealed")
            .fetch_all(&admin)
            .await
            .unwrap();
    admin.close().await;
    let kept = stored
        .iter()
        .filter_map(|(sealed, body)| (!sealed).then_some(body.as_deref().unwrap()))
        .find_map(|body| {
            let value: Value = serde_json::from_slice(body).ok()?;
            value.get("id")?;
            Some(value)
        })
        .expect("REST delete answer is readable");
    assert_eq!(kept, json!({"id": made_a.body["id"]}));
    for (_, body) in &stored {
        let body = body.as_deref().unwrap();
        assert!(!body.windows(10).any(|window| window == b"Delete RES"));
    }

    assert_eq!(w.rule_count(w.f.home).await, 0);
    assert_eq!(w.enabled_binding_count().await, 0);
    assert_eq!(w.item_count().await, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn foreign_delete_is_404_and_leaves_the_rule() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let made = w.create_rest("Foreign target");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let path = format!("{ROOT}/{id}");

    let foreign_rest = rest_request_at(
        &w.f.addr,
        &member_user,
        "DELETE",
        &path,
        Some(1),
        None,
        None,
    );
    assert_problem(&foreign_rest, 404, "urn:stube:problem:not-found");
    let still_there = w.stored_rule(id).await.unwrap();
    assert_eq!(still_there.revision, 1);
    assert_eq!(still_there.label, "Foreign target");

    let foreign_mcp = mcp_request_at(
        &w.f.addr,
        &member_agent,
        "workflows_delete",
        &delete_args(id, 1, Some("foreign-delete")),
    );
    assert_tool_problem(&foreign_mcp, 404, "urn:stube:problem:not-found");
    let still_there = w.stored_rule(id).await.unwrap();
    assert_eq!(still_there.revision, 1);
    assert_eq!(still_there.label, "Foreign target");

    let owner = rest_request_at(&w.f.addr, &w.user, "DELETE", &path, Some(1), None, None);
    assert_status(&owner, 204);
    assert!(w.stored_rule(id).await.is_none());
}
