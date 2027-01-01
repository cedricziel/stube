//! Keyed replays of edit and turn-off apply once and hide what access cannot show.

use super::*;

fn keyed(mut args: Value, key: &str) -> Value {
    args["idempotency_key"] = json!(key);
    args
}

fn assert_hidden(value: &Value, context: &str) {
    assert_eq!(value["available"], false, "{context}: {value}");
    assert_eq!(value["revision"], 2, "{context}: {value}");
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(value.get(key).is_none(), "{context} leaked {key}: {value}");
    }
}

fn create_member_rule(w: &World, token: &str, label: &str) -> Uuid {
    let made = w.f.rest(
        token,
        "POST",
        ROOT,
        Some(new_rule_input(&w.table, w.row.id, &w.list, label)),
    );
    assert_status(&made, 201);
    local_id(&made.body["id"])
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn change_replays_apply_once_and_hide_values_after_access_ends() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_actor = member_principal(member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, true).await;

    let edit_rest = create_member_rule(&w, &member_user, "Edit REST");
    let edit_mcp = create_member_rule(&w, &member_user, "Edit MCP");
    let off_rest = create_member_rule(&w, &member_user, "Off REST");
    let off_mcp = create_member_rule(&w, &member_user, "Off MCP");
    let binding_rest = w
        .enable_rule(member, off_rest, &w.table, w.row.id, &w.list, "Off REST")
        .await;
    let binding_mcp = w
        .enable_rule(member, off_mcp, &w.table, w.row.id, &w.list, "Off MCP")
        .await;

    let rest_edit_input = new_rule_input(&w.table, w.row.id, &w.list, "Edited REST");
    let rest_edit_path = format!("{ROOT}/{edit_rest}");
    let first = w.rest_idem(
        &member_user,
        "PUT",
        &rest_edit_path,
        1,
        "edit-rest",
        Some(&rest_edit_input),
    );
    assert_status(&first, 200);
    assert_eq!(first.body["revision"], 2);
    assert_eq!(first.body["label"], "Edited REST");

    let mcp_edit_input = new_rule_input(&w.table, w.row.id, &w.list, "Edited MCP");
    let mcp_edit_args = keyed(update_input(&mcp_edit_input, edit_mcp, 1), "edit-mcp");
    let first_mcp =
        w.f.mcp_call(&member_agent, "workflows_update", &mcp_edit_args);
    assert!(is_success(&first_mcp), "{}", first_mcp.text);
    assert_eq!(first_mcp.structured()["revision"], 2);
    assert_eq!(first_mcp.structured()["label"], "Edited MCP");

    let rest_disable_path = format!("{ROOT}/{off_rest}/disable");
    let first_off = w.rest_idem(
        &member_user,
        "POST",
        &rest_disable_path,
        1,
        "off-rest",
        None,
    );
    assert_status(&first_off, 200);
    assert_eq!(first_off.body["revision"], 2);
    assert_eq!(first_off.body["enabled"], false);

    let mcp_disable_args = keyed(disable_args(off_mcp, 1), "off-mcp");
    let first_off_mcp =
        w.f.mcp_call(&member_agent, "workflows_disable", &mcp_disable_args);
    assert!(is_success(&first_off_mcp), "{}", first_off_mcp.text);
    assert_eq!(first_off_mcp.structured()["revision"], 2);
    assert_eq!(first_off_mcp.structured()["enabled"], false);

    // End access to the source; replays rebuild the answer and hide its values.
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, false).await;

    let replay = w.rest_idem(
        &member_user,
        "PUT",
        &rest_edit_path,
        1,
        "edit-rest",
        Some(&rest_edit_input),
    );
    assert_status(&replay, 200);
    assert!(replay.idempotency_replayed(), "{}", replay.text);
    assert_hidden(&replay.body, "REST edit replay");
    assert_eq!(w.stored_rule(edit_rest).await.unwrap().revision, 2);

    let replay =
        w.f.mcp_call(&member_agent, "workflows_update", &mcp_edit_args);
    assert!(is_success(&replay), "{}", replay.text);
    assert_hidden(replay.structured(), "MCP edit replay");
    assert_eq!(w.stored_rule(edit_mcp).await.unwrap().revision, 2);

    let replay = w.rest_idem(
        &member_user,
        "POST",
        &rest_disable_path,
        1,
        "off-rest",
        None,
    );
    assert_status(&replay, 200);
    assert!(replay.idempotency_replayed(), "{}", replay.text);
    assert_hidden(&replay.body, "REST turn-off replay");
    assert_eq!(w.stored_rule(off_rest).await.unwrap().revision, 2);
    assert_eq!(w.binding_row(binding_rest).await.unwrap().0, None);

    let replay =
        w.f.mcp_call(&member_agent, "workflows_disable", &mcp_disable_args);
    assert!(is_success(&replay), "{}", replay.text);
    assert_hidden(replay.structured(), "MCP turn-off replay");
    assert_eq!(w.stored_rule(off_mcp).await.unwrap().revision, 2);
    assert_eq!(w.binding_row(binding_mcp).await.unwrap().0, None);
}
