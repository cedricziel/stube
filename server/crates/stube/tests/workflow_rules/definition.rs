//! Part of the Workflows rule API tests.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers parity, denial, hidden sources and invalid fields"
)]
async fn rule_definition_parity_and_denial() {
    let w = World::new().await;
    // Another household with its own shared list for the hidden-list check.
    let _other_admin = enable_other(&w.f).await;
    let other_user = w.f.token("user", SCOPES, "/api", w.f.other);
    let other_list = create_list(&w.f, &other_user, "Other groceries").await;

    let created = w.create_rest(" Oat milk ");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    assert_eq!(created.body["id"], json!(expected_global(id)));
    assert_eq!(created.body["revision"], 1);
    assert_eq!(created.body["enabled"], false);
    assert_eq!(created.body["available"], true);
    assert_eq!(created.body["label"], "Oat milk");
    let source = w.table.source(w.row.id);
    assert_eq!(created.body["collection_id"], source.collection.to_string());
    assert_eq!(created.body["row_id"], source.row.to_string());
    assert_eq!(created.body["stock_field_id"], source.stock.to_string());
    assert_eq!(created.body["minimum_field_id"], source.minimum.to_string());
    assert_eq!(created.body["list_id"], w.list.to_string());

    let read = w.read_rest(id);
    assert_status(&read, 200);
    assert_eq!(read.body, created.body);
    let read_mcp = w.read_mcp(id);
    assert!(is_success(&read_mcp), "{}", read_mcp.text);
    assert_eq!(read_mcp.structured(), &created.body);

    let via_mcp =
        w.f.mcp_call(&w.agent, "workflows_create", &w.input("Oat milk"));
    assert!(is_success(&via_mcp), "{}", via_mcp.text);
    let other_id = local_id(&via_mcp.structured()["id"]);
    assert_ne!(other_id, id);
    let other_read = w.read_rest(other_id);
    assert_status(&other_read, 200);
    assert_eq!(other_read.body, *via_mcp.structured());
    assert_eq!(
        without_id(created.body.clone()),
        without_id(other_read.body.clone())
    );

    // A rename keeps the stable field ID and changes nothing on the rule.
    let revision = w.table.collection_revision().await;
    let renamed = fixture::record_store(&w.f)
        .alter(
            &raw_principal(w.account, w.f.home, &[]),
            None,
            w.table.table_id(),
            revision,
            SchemaChange::RenameField {
                id: w.table.stock_id(),
                name: "On hand".into(),
            },
        )
        .await
        .unwrap();
    assert_eq!(renamed.fields[0].name, "On hand");
    let after_rename = w.read_rest(id);
    assert_status(&after_rename, 200);
    assert_eq!(after_rename.body, created.body);
    let after_rename_mcp = w.read_mcp(id);
    assert_eq!(after_rename_mcp.structured(), &created.body);

    // Stored off, without binding, approval, run or job.
    let admin = w.f.admin_pool().await;
    let stored: (bool, bool, i64, Vec<String>, i64) = sqlx::query_as(
        "SELECT enabled, binding_id IS NULL, generation, approved_scopes, revision \
         FROM m_workflows.rules WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(id)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert_eq!(stored, (false, true, 1, Vec::new(), 1));
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (0, 0, 0, 0));

    // Another member and another household see the same 404 as a missing rule.
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let missing = Uuid::now_v7();
    let member_rest = w.f.rest(&member_user, "GET", &format!("{ROOT}/{id}"), None);
    assert_problem(&member_rest, 404, "urn:stube:problem:not-found");
    let missing_rest =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{missing}"), None);
    assert_eq!(member_rest.body, missing_rest.body);
    let member_mcp =
        w.f.mcp_call(&member_agent, "workflows_get", &json!({"id": id}));
    assert_tool_problem(&member_mcp, 404, "urn:stube:problem:not-found");
    let missing_mcp =
        w.f.mcp_call(&member_agent, "workflows_get", &json!({"id": missing}));
    assert_eq!(member_mcp.tool_problem(), missing_mcp.tool_problem());

    let other_user_token = w.f.token("user", SCOPES, "/api", w.f.other);
    let other_agent_token = w.f.token("agent", SCOPES, "/mcp", w.f.other);
    let other_rest =
        w.f.rest(&other_user_token, "GET", &format!("{ROOT}/{id}"), None);
    assert_problem(&other_rest, 404, "urn:stube:problem:not-found");
    let other_mcp =
        w.f.mcp_call(&other_agent_token, "workflows_get", &json!({"id": id}));
    assert_tool_problem(&other_mcp, 404, "urn:stube:problem:not-found");

    // Missing scopes yield 403 and hide the tool.
    let read_only_scopes = "core:read tables:read tasks:write workflows:read";
    let read_only = w.f.token("user", read_only_scopes, "/api", w.f.home);
    let read_agent = w.f.token("agent", read_only_scopes, "/mcp", w.f.home);
    let denied_create = w.f.rest(&read_only, "POST", ROOT, Some(w.input("Denied")));
    assert_problem(&denied_create, 403, "urn:stube:problem:forbidden");
    let listed = w.f.mcp_list(&read_agent);
    let names: Vec<&str> = listed.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(!names.contains(&"workflows_create"), "{names:?}");
    assert!(names.contains(&"workflows_list"), "{names:?}");
    assert!(names.contains(&"workflows_get"), "{names:?}");
    let no_workflows = w.f.token("user", "core:read", "/api", w.f.home);
    let denied_list = w.f.rest(&no_workflows, "GET", ROOT, None);
    assert_problem(&denied_list, 403, "urn:stube:problem:forbidden");
    let no_workflows_agent = w.f.token("agent", "core:read", "/mcp", w.f.home);
    let listed = w.f.mcp_list(&no_workflows_agent);
    let names: Vec<&str> = listed.body["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(
        !names.iter().any(|name| name.starts_with("workflows_")),
        "{names:?}"
    );
    let hidden_call =
        w.f.mcp_call(&no_workflows_agent, "workflows_list", &json!({}));
    assert_problem(&hidden_call, 403, "urn:stube:problem:forbidden");

    // Hidden table, hidden list, text field and equal fields are refused with nothing stored.
    let before = w.rule_count(w.f.home).await;
    let member_principal = member_principal(member, w.f.home);
    let hidden_table = PantryStock::new(&w.f, member_principal).await;
    let hidden_row = hidden_table.insert_row().await;
    let hidden_table_input = new_rule_input(&hidden_table, hidden_row.id, &w.list, "Hidden table");
    let refused =
        w.f.rest(&w.user, "POST", ROOT, Some(hidden_table_input.clone()));
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused =
        w.f.mcp_call(&w.agent, "workflows_create", &hidden_table_input);
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");
    assert_eq!(w.rule_count(w.f.home).await, before);

    let hidden_list_input = new_rule_input(&w.table, w.row.id, &other_list, "Hidden list");
    let refused =
        w.f.rest(&w.user, "POST", ROOT, Some(hidden_list_input.clone()));
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused =
        w.f.mcp_call(&w.agent, "workflows_create", &hidden_list_input);
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");
    assert_eq!(w.rule_count(w.f.home).await, before);

    let member_lists = w.f.rest(&member_user, "GET", "/api/tasks/v1/lists", None);
    assert_status(&member_lists, 200);
    let private_id = member_lists.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "private")
        .expect("member has a private list")["id"]
        .as_str()
        .unwrap()
        .parse::<Uuid>()
        .unwrap();
    let private_list = gid("tasks", "list", private_id);
    let private_input = new_rule_input(&w.table, w.row.id, &private_list, "Private list");
    let refused = w.f.rest(&w.user, "POST", ROOT, Some(private_input.clone()));
    assert_problem(&refused, 404, "urn:stube:problem:not-found");
    let refused = w.f.mcp_call(&w.agent, "workflows_create", &private_input);
    assert_tool_problem(&refused, 404, "urn:stube:problem:not-found");
    assert_eq!(w.rule_count(w.f.home).await, before);

    let text_owner = raw_principal(w.account, w.f.home, &[]);
    let (table_id, row_id, stock, minimum, note) =
        make_table_with_text_field(&w.f, &text_owner).await;
    let text_input = json!({
        "collection_id": setup::source_gid("tables", "collection", table_id),
        "row_id": setup::source_gid("tables", "record", row_id),
        "stock_field_id": setup::source_gid("tables", "field", stock),
        "minimum_field_id": setup::source_gid("tables", "field", note),
        "list_id": w.list.to_string(),
        "label": "Text field",
    });
    let refused = w.f.rest(&w.user, "POST", ROOT, Some(text_input));
    assert_problem(&refused, 400, "urn:stube:problem:validation");
    assert_eq!(w.rule_count(w.f.home).await, before);

    let equal_input = json!({
        "collection_id": setup::source_gid("tables", "collection", table_id),
        "row_id": setup::source_gid("tables", "record", row_id),
        "stock_field_id": setup::source_gid("tables", "field", minimum),
        "minimum_field_id": setup::source_gid("tables", "field", minimum),
        "list_id": w.list.to_string(),
        "label": "Equal fields",
    });
    let refused = w.f.rest(&w.user, "POST", ROOT, Some(equal_input));
    assert_problem(&refused, 400, "urn:stube:problem:validation");
    assert_eq!(w.rule_count(w.f.home).await, before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rule_without_owner_tuple_is_missing_and_not_listed() {
    let w = World::new().await;
    let created = w.create_rest("No owner tuple");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    let admin = w.f.admin_pool().await;
    let deleted = sqlx::query(
        "DELETE FROM core.authz_tuples \
         WHERE household_id = $1 AND object_type = 'workflows/rule' \
           AND object_id = $2 AND relation = 'owner'",
    )
    .bind(w.f.home)
    .bind(id)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert_eq!(deleted.rows_affected(), 1);

    let read = w.read_rest(id);
    assert_problem(&read, 404, "urn:stube:problem:not-found");
    let read_mcp = w.read_mcp(id);
    assert_tool_problem(&read_mcp, 404, "urn:stube:problem:not-found");
    let listed = w.f.rest(&w.user, "GET", ROOT, None);
    assert_status(&listed, 200);
    assert_eq!(listed.body["items"], json!([]));
    let listed_mcp = w.f.mcp_call(&w.agent, "workflows_list", &json!({}));
    assert!(is_success(&listed_mcp), "{}", listed_mcp.text);
    assert_eq!(listed_mcp.structured()["items"], json!([]));
}
