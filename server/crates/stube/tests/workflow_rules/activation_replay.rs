//! Activation replays apply once and never reveal or revive a rule (household-workflows 13d).

use super::*;

fn assert_hidden(value: &Value, context: &str) {
    assert_eq!(value["available"], false, "{context}: {value}");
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers REST and MCP replay before and after access ends"
)]
async fn activation_replays_once_and_hides_values() {
    let w = World::new().await;
    let rest_member = w.f.new_member().await;
    let mcp_member = w.f.new_member().await;
    w.f.approve_account(rest_member).await;
    w.f.approve_account(mcp_member).await;
    let rest_actor = member_principal(rest_member, w.f.home);
    let mcp_actor = member_principal(mcp_member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&rest_actor, rev, true).await;
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&mcp_actor, rev, true).await;
    let rest_user = w.f.token_for(rest_member, "user", SCOPES, "/api");
    let mcp_agent = w.f.token_for(mcp_member, "agent", SCOPES, "/mcp");

    // REST: one activation, one answer and one set of relations.
    let rest_row = w.table.insert_row().await;
    let rest_input = new_rule_input(&w.table, rest_row.id, &w.list, "Secret REST");
    let made = w.f.rest(&rest_user, "POST", ROOT, Some(rest_input.clone()));
    assert_status(&made, 201);
    let rest_rule = local_id(&made.body["id"]);
    let first = rest_enable_idem(&w, &rest_user, rest_rule, 1, "activate-rest", &rest_input);
    assert_status(&first, 200);
    assert_eq!(first.body["enabled"], true);
    assert_eq!(first.body["revision"], 2);
    assert_eq!(first.body["label"], "Secret REST");
    let rest_on = w.stored_rule(rest_rule).await.unwrap();
    let rest_binding = rest_on.binding.unwrap();
    assert_eq!(w.approval_count(rest_binding).await, 1);
    let counts = setup::count_relations(&w.f, w.f.home).await;
    assert_eq!(counts, (1, 1, 0, 0));

    let replay = rest_enable_idem(&w, &rest_user, rest_rule, 1, "activate-rest", &rest_input);
    assert_status(&replay, 200);
    assert!(replay.idempotency_replayed(), "{}", replay.text);
    assert_eq!(replay.body, first.body);
    assert_eq!(w.stored_rule(rest_rule).await, Some(rest_on.clone()));
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, counts);

    // After access ends, the replay returns no label or identifiers.
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&rest_actor, rev, false).await;
    let hidden = rest_enable_idem(&w, &rest_user, rest_rule, 1, "activate-rest", &rest_input);
    assert_status(&hidden, 200);
    assert!(hidden.idempotency_replayed(), "{}", hidden.text);
    assert_eq!(hidden.body["id"], made.body["id"]);
    assert_eq!(hidden.body["enabled"], true);
    assert_eq!(hidden.body["revision"], 2);
    assert_hidden(&hidden.body, "REST replay");
    let source = w.table.source(rest_row.id);
    for secret in [
        "Secret REST",
        source.collection.to_string().as_str(),
        source.row.to_string().as_str(),
        source.stock.to_string().as_str(),
        source.minimum.to_string().as_str(),
        w.list.to_string().as_str(),
    ] {
        assert!(!hidden.text.contains(secret), "REST replay leaked {secret}");
    }
    assert_eq!(w.stored_rule(rest_rule).await, Some(rest_on));

    // Turning off again and replaying the old key does not turn it back on.
    let off = rest_request_at(
        &w.f.addr,
        &rest_user,
        "POST",
        &format!("{ROOT}/{rest_rule}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    assert_eq!(off.body["enabled"], false);
    assert_eq!(off.body["revision"], 3);
    assert_eq!(w.approval_count(rest_binding).await, 0);
    let off_stored = w.stored_rule(rest_rule).await.unwrap();
    let off_counts = setup::count_relations(&w.f, w.f.home).await;
    let replay_off = rest_enable_idem(&w, &rest_user, rest_rule, 1, "activate-rest", &rest_input);
    assert_status(&replay_off, 200);
    assert!(replay_off.idempotency_replayed(), "{}", replay_off.text);
    assert_eq!(replay_off.body["enabled"], false);
    assert_eq!(replay_off.body["revision"], 3);
    assert_hidden(&replay_off.body, "REST replay after off");
    assert_eq!(w.stored_rule(rest_rule).await, Some(off_stored));
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, off_counts);

    // MCP does the same with one confirmation, replay and hidden values.
    let mcp_row = w.table.insert_row().await;
    let mcp_input = new_rule_input(&w.table, mcp_row.id, &w.list, "Secret MCP");
    let made_mcp = w.f.mcp_call(&mcp_agent, "workflows_create", &mcp_input);
    assert!(is_success(&made_mcp), "{}", made_mcp.text);
    let mcp_rule = local_id(&made_mcp.structured()["id"]);
    let mut mcp_args = enable_args(&mcp_input, mcp_rule, 1);
    mcp_args["idempotency_key"] = json!("activate-mcp");
    let accepted = mcp_enable_agreed(&w, &mcp_agent, &mcp_args);
    assert!(is_success(&accepted), "{}", accepted.text);
    assert_eq!(accepted.structured()["enabled"], true);
    assert_eq!(accepted.structured()["revision"], 2);
    assert_eq!(accepted.structured()["label"], "Secret MCP");
    let mcp_on = w.stored_rule(mcp_rule).await.unwrap();
    let mcp_binding = mcp_on.binding.unwrap();
    assert_eq!(w.approval_count(mcp_binding).await, 1);
    let counts_mcp = setup::count_relations(&w.f, w.f.home).await;

    let replay = mcp_enable_replay(&w, &mcp_agent, &mcp_args);
    assert!(is_success(&replay), "{}", replay.text);
    assert_eq!(replay.structured(), accepted.structured());
    assert_eq!(w.stored_rule(mcp_rule).await, Some(mcp_on.clone()));
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, counts_mcp);

    let rev = w.table.collection_revision().await;
    w.table.set_reader(&mcp_actor, rev, false).await;
    let hidden = mcp_enable_replay(&w, &mcp_agent, &mcp_args);
    assert!(is_success(&hidden), "{}", hidden.text);
    assert_eq!(hidden.structured()["id"], made_mcp.structured()["id"]);
    assert_eq!(hidden.structured()["enabled"], true);
    assert_eq!(hidden.structured()["revision"], 2);
    assert_hidden(hidden.structured(), "MCP replay");
    let source = w.table.source(mcp_row.id);
    for secret in [
        "Secret MCP",
        source.collection.to_string().as_str(),
        source.row.to_string().as_str(),
        source.stock.to_string().as_str(),
        source.minimum.to_string().as_str(),
        w.list.to_string().as_str(),
    ] {
        assert!(!hidden.text.contains(secret), "MCP replay leaked {secret}");
    }
    assert_eq!(w.stored_rule(mcp_rule).await, Some(mcp_on));

    let off =
        w.f.mcp_call(&mcp_agent, "workflows_disable", &disable_args(mcp_rule, 2));
    assert!(is_success(&off), "{}", off.text);
    assert_eq!(off.structured()["enabled"], false);
    assert_eq!(off.structured()["revision"], 3);
    assert_eq!(w.approval_count(mcp_binding).await, 0);
    let off_stored = w.stored_rule(mcp_rule).await.unwrap();
    let off_counts = setup::count_relations(&w.f, w.f.home).await;
    let replay_off = mcp_enable_replay(&w, &mcp_agent, &mcp_args);
    assert!(is_success(&replay_off), "{}", replay_off.text);
    assert_eq!(replay_off.structured()["enabled"], false);
    assert_eq!(replay_off.structured()["revision"], 3);
    assert_hidden(replay_off.structured(), "MCP replay after off");
    assert_eq!(w.stored_rule(mcp_rule).await, Some(off_stored));
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, off_counts);
}
