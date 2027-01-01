//! Workflows run history pages newest first and binds cursors to caller, operation and rule.

use super::*;

fn global_runs(ids: &[Uuid]) -> Vec<String> {
    ids.iter()
        .map(|id| gid("workflows", "run", *id).to_string())
        .collect()
}

fn page_ids(items: &Value) -> Vec<String> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario pages two rules for two members and checks both cursor bindings"
)]
async fn history_pages_only_own_runs() {
    let w = World::new().await;

    let made = w.create_rest("Own rule A");
    assert_status(&made, 201);
    let rule_a = local_id(&made.body["id"]);
    let made = w.create_rest("Own rule A2");
    assert_status(&made, 201);
    let rule_a2 = local_id(&made.body["id"]);

    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);
    let their_table = PantryStock::new(&w.f, member_principal).await;
    let their_row = their_table.insert_row().await;
    let input = new_rule_input(&their_table, their_row.id, &w.list, "Their rule B");
    let made = w.f.rest(&member_user, "POST", ROOT, Some(input));
    assert_status(&made, 201);
    let rule_b = local_id(&made.body["id"]);

    // The runs are seeded directly because this test covers paging and cursor binding,
    // not how an outcome is reached.
    let mut own_ids = Vec::new();
    for index in 0..5_i64 {
        let id = Uuid::now_v7();
        history_support::insert_run(
            &w,
            rule_a,
            id,
            index + 1,
            &format!("2027-01-01T00:0{index}:00Z"),
        )
        .await;
        own_ids.push(id);
    }
    let mut their_ids = Vec::new();
    let their_source = their_table.source(their_row.id);
    let their_collection = their_source.collection.to_string();
    let their_list = w.list.to_string();
    for index in 0..2_i64 {
        let id = Uuid::now_v7();
        history_support::insert_sourced_run(
            &w,
            rule_b,
            id,
            index + 1,
            &format!("2027-01-02T00:0{index}:00Z"),
            &their_collection,
            &their_list,
        )
        .await;
        their_ids.push(id);
    }
    own_ids.reverse();
    their_ids.reverse();
    let expected_own = global_runs(&own_ids);
    let expected_theirs = global_runs(&their_ids);

    // REST pages newest first with a cursor that continues the same rule.
    let first = history_support::list_runs_rest(&w, &w.user, rule_a, "limit=2");
    assert_status(&first, 200);
    assert_eq!(page_ids(&first.body["items"]), expected_own[..2]);
    assert!(first.body["next_cursor"].is_string(), "{}", first.text);
    let mut rest_collected = Vec::new();
    let mut cursor = first.body["next_cursor"].as_str().map(str::to_owned);
    let mut page = first.body.clone();
    loop {
        rest_collected.extend(page_ids(&page["items"]));
        let Some(next) = cursor.take() else {
            break;
        };
        let reply =
            history_support::list_runs_rest(&w, &w.user, rule_a, &format!("limit=2&cursor={next}"));
        assert_status(&reply, 200);
        page = reply.body;
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(rest_collected, expected_own);
    assert!(first.body["items"][0]["available"].is_boolean());

    // MCP pages the same items and order.
    let first_mcp = history_support::list_runs_mcp(&w, &w.agent, rule_a, &json!({"limit": 2}));
    assert!(is_success(&first_mcp), "{}", first_mcp.text);
    assert_eq!(first_mcp.structured()["items"], first.body["items"]);
    let mut mcp_collected = Vec::new();
    let mut cursor = first_mcp.structured()["next_cursor"]
        .as_str()
        .map(str::to_owned);
    let mut page = first_mcp.structured().clone();
    loop {
        mcp_collected.extend(page_ids(&page["items"]));
        let Some(next) = cursor.take() else {
            break;
        };
        let reply = history_support::list_runs_mcp(
            &w,
            &w.agent,
            rule_a,
            &json!({"limit": 2, "cursor": next}),
        );
        assert!(is_success(&reply), "{}", reply.text);
        page = reply.structured().clone();
        cursor = page["next_cursor"].as_str().map(str::to_owned);
    }
    assert_eq!(mcp_collected, expected_own);

    // Each member sees only their own rule's runs.
    let theirs = history_support::list_runs_rest(&w, &member_user, rule_b, "");
    assert_status(&theirs, 200);
    assert_eq!(page_ids(&theirs.body["items"]), expected_theirs);
    let theirs_mcp = history_support::list_runs_mcp(&w, &member_agent, rule_b, &json!({}));
    assert!(is_success(&theirs_mcp), "{}", theirs_mcp.text);
    assert_eq!(theirs_mcp.structured()["items"], theirs.body["items"]);

    let denied = history_support::list_runs_rest(&w, &member_user, rule_a, "");
    assert_problem(&denied, 404, "urn:stube:problem:not-found");
    let denied_mcp = history_support::list_runs_mcp(&w, &member_agent, rule_a, &json!({}));
    assert_tool_problem(&denied_mcp, 404, "urn:stube:problem:not-found");
    let denied = history_support::list_runs_rest(&w, &w.user, rule_b, "");
    assert_problem(&denied, 404, "urn:stube:problem:not-found");
    let denied_mcp = history_support::list_runs_mcp(&w, &w.agent, rule_b, &json!({}));
    assert_tool_problem(&denied_mcp, 404, "urn:stube:problem:not-found");

    // A cursor of one rule is refused for another rule of the same caller.
    let rule_cursor = first.body["next_cursor"].as_str().unwrap();
    let crossed = history_support::list_runs_rest(
        &w,
        &w.user,
        rule_a2,
        &format!("limit=2&cursor={rule_cursor}"),
    );
    assert_problem(&crossed, 400, "urn:stube:problem:validation");
    let crossed_mcp = history_support::list_runs_mcp(
        &w,
        &w.agent,
        rule_a2,
        &json!({"limit": 2, "cursor": rule_cursor}),
    );
    assert_tool_problem(&crossed_mcp, 400, "urn:stube:problem:validation");

    // A cursor of one caller is refused for another caller even on the same rule.
    let member_cursor =
        history_support::list_runs_rest(&w, &w.user, rule_a, "limit=2").body["next_cursor"]
            .as_str()
            .unwrap()
            .to_owned();
    let admin = w.f.admin_pool().await;
    let mut tx = admin.begin().await.unwrap();
    sqlx::query(
        "UPDATE m_workflows.rules SET owner_account_id = $3 WHERE id = $1 AND household_id = $2",
    )
    .bind(rule_a)
    .bind(w.f.home)
    .bind(member)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE core.authz_tuples SET subject_id = $4 \
         WHERE household_id = $1 AND object_type = 'workflows/rule' AND object_id = $2 \
           AND relation = 'owner' AND subject_type = 'core/account' AND subject_id = $3",
    )
    .bind(w.f.home)
    .bind(rule_a)
    .bind(w.account)
    .bind(member)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    admin.close().await;

    let crossed = history_support::list_runs_rest(
        &w,
        &member_user,
        rule_a,
        &format!("limit=2&cursor={member_cursor}"),
    );
    assert_problem(&crossed, 400, "urn:stube:problem:validation");
    let crossed_mcp = history_support::list_runs_mcp(
        &w,
        &member_agent,
        rule_a,
        &json!({"limit": 2, "cursor": member_cursor}),
    );
    assert_tool_problem(&crossed_mcp, 400, "urn:stube:problem:validation");
    let fresh = history_support::list_runs_rest(&w, &member_user, rule_a, "limit=2");
    assert_status(&fresh, 200);
    assert_eq!(page_ids(&fresh.body["items"]), expected_own[..2]);
    let old_owner = history_support::list_runs_rest(&w, &w.user, rule_a, "");
    assert_problem(&old_owner, 404, "urn:stube:problem:not-found");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_pages_same_fractional_time() {
    let w = World::new().await;
    let made = w.create_rest("Fractional time rule");
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);
    let source = w.table.source(w.row.id);
    let collection = source.collection.to_string();
    let list = w.list.to_string();
    let mut ids = Vec::new();
    for revision in 1..=3_i64 {
        let id = Uuid::now_v7();
        history_support::insert_sourced_run(
            &w,
            rule,
            id,
            revision,
            "2027-01-01T00:00:00.123456Z",
            &collection,
            &list,
        )
        .await;
        ids.push(id);
    }
    ids.sort_unstable();
    ids.reverse();
    let expected = global_runs(&ids);

    let first = history_support::list_runs_rest(&w, &w.user, rule, "limit=2");
    assert_status(&first, 200);
    assert_eq!(page_ids(&first.body["items"]), expected[..2]);
    let cursor = first.body["next_cursor"].as_str().unwrap();
    let second =
        history_support::list_runs_rest(&w, &w.user, rule, &format!("limit=2&cursor={cursor}"));
    assert_status(&second, 200);
    assert_eq!(page_ids(&second.body["items"]), expected[2..]);
    assert!(second.body["next_cursor"].is_null());

    let first_mcp = history_support::list_runs_mcp(&w, &w.agent, rule, &json!({"limit": 2}));
    assert!(is_success(&first_mcp), "{}", first_mcp.text);
    assert_eq!(first_mcp.structured()["items"], first.body["items"]);
    let cursor = first_mcp.structured()["next_cursor"].as_str().unwrap();
    let second_mcp =
        history_support::list_runs_mcp(&w, &w.agent, rule, &json!({"limit": 2, "cursor": cursor}));
    assert!(is_success(&second_mcp), "{}", second_mcp.text);
    assert_eq!(page_ids(&second_mcp.structured()["items"]), expected[2..]);
}
