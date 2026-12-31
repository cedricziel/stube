//! Part of the Workflows rule API tests.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers REST and MCP replay, grant loss and deletion"
)]
async fn rule_create_replays_once() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let owner = raw_principal(w.account, w.f.home, &[]);
    let table = PantryStock::new(&w.f, owner.clone()).await;
    let row = table.insert_row().await;
    let member_principal = member_principal(member, w.f.home);
    let revision = table.collection_revision().await;
    table.set_reader(&member_principal, revision, true).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let input = new_rule_input(&table, row.id, &w.list, "Secret oats");

    // REST replays one rule and the same answer.
    let post_rest = || {
        w.f.rest_with_idempotency(&member_user, "POST", ROOT, Some(input.clone()), "rest-rule")
    };
    let first = post_rest();
    assert_status(&first, 201);
    let rest_replay = post_rest();
    assert_eq!(rest_replay.status, first.status, "{}", rest_replay.text);
    assert!(rest_replay.idempotency_replayed(), "{}", rest_replay.text);
    assert_eq!(rest_replay.body, first.body);
    let rest_id = local_id(&first.body["id"]);
    assert_eq!(w.rule_count(w.f.home).await, 1);

    // MCP replays one rule and the same answer.
    let post_mcp = || {
        w.f.mcp_call(
            &member_agent,
            "workflows_create",
            &json!({ "idempotency_key": "mcp-rule", "collection_id": input["collection_id"],
                     "row_id": input["row_id"], "stock_field_id": input["stock_field_id"],
                     "minimum_field_id": input["minimum_field_id"], "list_id": input["list_id"],
                     "label": input["label"] }),
        )
    };
    let first_mcp = post_mcp();
    assert!(is_success(&first_mcp), "{}", first_mcp.text);
    let mcp_replay = post_mcp();
    assert!(is_success(&mcp_replay), "{}", mcp_replay.text);
    assert_eq!(mcp_replay.structured(), first_mcp.structured());
    let mcp_id = local_id(&first_mcp.structured()["id"]);
    assert_ne!(mcp_id, rest_id);
    assert_eq!(w.rule_count(w.f.home).await, 2);

    // The stored replay answer carries only the rule ID, never the label or source IDs.
    let secrets = [
        "Secret oats",
        input["collection_id"].as_str().unwrap(),
        input["row_id"].as_str().unwrap(),
        input["stock_field_id"].as_str().unwrap(),
        input["minimum_field_id"].as_str().unwrap(),
        input["list_id"].as_str().unwrap(),
    ];
    let admin = w.f.admin_pool().await;
    let stored: Vec<(bool, Option<Vec<u8>>)> =
        sqlx::query_as("SELECT sealed, body FROM core.idempotency_keys ORDER BY sealed")
            .fetch_all(&admin)
            .await
            .unwrap();
    admin.close().await;
    assert_eq!(stored.len(), 2);
    for (sealed, body) in &stored {
        let body = body.as_deref().expect("completed replay answer");
        assert!(body.len() < 200, "stored answer is too large: {sealed}");
        for secret in secrets {
            assert!(
                !body
                    .windows(secret.len())
                    .any(|window| window == secret.as_bytes()),
                "stored answer leaks {secret}"
            );
        }
    }
    let plain = stored
        .iter()
        .find_map(|(sealed, body)| (!sealed).then_some(body.as_deref().unwrap()))
        .expect("REST answer is readable");
    let kept: Value = serde_json::from_slice(plain).unwrap();
    assert_eq!(kept, json!({"id": first.body["id"]}));

    // Replays after the source grant ended reveal neither the label nor the identifiers.
    let revoke = table.collection_revision().await;
    table.set_reader(&member_principal, revoke, false).await;
    let rest_hidden = post_rest();
    assert_eq!(rest_hidden.status, first.status, "{}", rest_hidden.text);
    assert!(rest_hidden.idempotency_replayed(), "{}", rest_hidden.text);
    assert_eq!(rest_hidden.body["id"], first.body["id"]);
    assert_eq!(rest_hidden.body["revision"], 1);
    assert_eq!(rest_hidden.body["enabled"], false);
    assert_eq!(rest_hidden.body["available"], false);
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(
            rest_hidden.body.get(key).is_none(),
            "{key} leaked: {}",
            rest_hidden.text
        );
    }
    for secret in [
        "Secret oats",
        input["collection_id"].as_str().unwrap(),
        input["row_id"].as_str().unwrap(),
        input["stock_field_id"].as_str().unwrap(),
        input["minimum_field_id"].as_str().unwrap(),
        input["list_id"].as_str().unwrap(),
    ] {
        assert!(
            !rest_hidden.text.contains(secret),
            "secret leaked: {}",
            rest_hidden.text
        );
    }
    let mcp_hidden = post_mcp();
    assert!(is_success(&mcp_hidden), "{}", mcp_hidden.text);
    assert_eq!(mcp_hidden.structured()["id"], first_mcp.structured()["id"]);
    assert_eq!(mcp_hidden.structured()["available"], false);
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(
            mcp_hidden.structured().get(key).is_none(),
            "{key} leaked: {}",
            mcp_hidden.text
        );
    }
    for secret in [
        "Secret oats",
        input["collection_id"].as_str().unwrap(),
        input["row_id"].as_str().unwrap(),
        input["stock_field_id"].as_str().unwrap(),
        input["minimum_field_id"].as_str().unwrap(),
        input["list_id"].as_str().unwrap(),
    ] {
        assert!(
            !mcp_hidden.text.contains(secret),
            "secret leaked: {}",
            mcp_hidden.text
        );
    }
    assert_eq!(w.rule_count(w.f.home).await, 2);

    // A replay after the rule is gone is 404.
    setup::delete_rule(&w.f, rest_id).await;
    let gone = post_rest();
    assert_problem(&gone, 404, "urn:stube:problem:not-found");
    setup::delete_rule(&w.f, mcp_id).await;
    let gone_mcp = post_mcp();
    assert_tool_problem(&gone_mcp, 404, "urn:stube:problem:not-found");
}
