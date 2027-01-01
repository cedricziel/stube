//! Part of the Workflows rule API tests.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "source and list access share the same read, list and export assertions"
)]
async fn rule_hides_its_definition_after_access_ends() {
    let w = World::new().await;
    let admin_token =
        w.f.token("user", "core:read core:write core:admin", "/api", w.f.home);
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);

    // Source access: shared table with a reader grant on the member.
    let owner = raw_principal(w.account, w.f.home, &[]);
    let shared_table = PantryStock::new(&w.f, owner.clone()).await;
    let shared_row = shared_table.insert_row().await;
    let rev = shared_table.collection_revision().await;
    shared_table.set_reader(&member_principal, rev, true).await;
    let source_input = new_rule_input(&shared_table, shared_row.id, &w.list, "Secret source");
    let created = w.f.rest(&member_user, "POST", ROOT, Some(source_input));
    assert_status(&created, 201);
    let source_rule = local_id(&created.body["id"]);

    let expect_full = |reply: &Reply| {
        assert_eq!(reply.status, 200, "{}", reply.text);
        assert_eq!(reply.body["available"], true);
        assert_eq!(reply.body["label"], "Secret source");
        assert!(reply.body["collection_id"].is_string());
        assert!(reply.body["list_id"].is_string());
    };
    expect_full(&w.f.rest(&member_user, "GET", &format!("{ROOT}/{source_rule}"), None));
    let listed = w.f.rest(&member_user, "GET", ROOT, None);
    assert_eq!(listed.body["items"][0]["label"], "Secret source");
    let mcp_read =
        w.f.mcp_call(&member_agent, "workflows_get", &json!({"id": source_rule}));
    assert_eq!(mcp_read.structured()["label"], "Secret source");
    let export = w.export_text(member).await;
    assert!(export.contains("Secret source") && export.contains(&w.list.to_string()));
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret source"
    );

    let revoke_rev = shared_table.collection_revision().await;
    shared_table
        .set_reader(&member_principal, revoke_rev, false)
        .await;
    let hidden =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{source_rule}"), None);
    assert_eq!(hidden.status, 200, "{}", hidden.text);
    assert_eq!(hidden.body["available"], false);
    assert_eq!(hidden.body["id"], created.body["id"]);
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(hidden.body.get(key).is_none(), "{key}: {}", hidden.text);
    }
    let list_hidden = w.f.rest(&member_user, "GET", ROOT, None);
    assert_eq!(list_hidden.body["items"][0]["available"], false);
    assert!(list_hidden.body["items"][0].get("label").is_none());
    let mcp_hidden =
        w.f.mcp_call(&member_agent, "workflows_get", &json!({"id": source_rule}));
    assert_eq!(mcp_hidden.structured()["available"], false);
    assert!(mcp_hidden.structured().get("label").is_none());
    let export_hidden = w.export_text(member).await;
    assert!(!export_hidden.contains("Secret source"));
    assert!(!export_hidden.contains(&w.list.to_string()));
    assert!(
        export_hidden.contains("\"available\": false"),
        "{export_hidden}"
    );
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Workflow rule"
    );

    // Restored access shows it again.
    let restore_rev = shared_table.collection_revision().await;
    shared_table
        .set_reader(&member_principal, restore_rev, true)
        .await;
    expect_full(&w.f.rest(&member_user, "GET", &format!("{ROOT}/{source_rule}"), None));
    assert!(w.export_text(member).await.contains("Secret source"));
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret source"
    );

    // Turning the source module off also counts as unavailable, and back on shows it.
    toggle_as(&w.f, &admin_token, "tables", false).await;
    let off =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{source_rule}"), None);
    assert_eq!(off.body["available"], false, "{}", off.text);
    assert!(off.body.get("label").is_none());
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Workflow rule"
    );
    toggle_as(&w.f, &admin_token, "tables", true).await;
    expect_full(&w.f.rest(&member_user, "GET", &format!("{ROOT}/{source_rule}"), None));
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret source"
    );

    // List access: the member owns the source table and uses a shared household list.
    let member_table = PantryStock::new(&w.f, member_principal.clone()).await;
    let member_row = member_table.insert_row().await;
    let list_input = new_rule_input(&member_table, member_row.id, &w.list, "Secret list");
    let created = w.f.rest(&member_user, "POST", ROOT, Some(list_input));
    assert_status(&created, 201);
    let list_rule = local_id(&created.body["id"]);
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret list"
    );

    setup::demote_guest(&w.f, w.f.home, member).await;
    let hidden =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{list_rule}"), None);
    assert_eq!(hidden.status, 200, "{}", hidden.text);
    assert_eq!(hidden.body["available"], false);
    assert!(hidden.body.get("label").is_none());
    assert!(hidden.body.get("list_id").is_none());
    let mcp_hidden =
        w.f.mcp_call(&member_agent, "workflows_get", &json!({"id": list_rule}));
    assert_eq!(mcp_hidden.structured()["available"], false);
    let export_hidden = w.export_text(member).await;
    assert!(!export_hidden.contains("Secret list"));
    assert!(!export_hidden.contains(&w.list.to_string()));
    assert!(!export_hidden.contains(&setup::source_gid(
        "tables",
        "collection",
        member_table.table_id()
    )));
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Workflow rule"
    );

    setup::restore_member(&w.f, w.f.home, member).await;
    let restored =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{list_rule}"), None);
    assert_eq!(restored.body["available"], true);
    assert_eq!(restored.body["label"], "Secret list");
    assert!(w.export_text(member).await.contains("Secret list"));
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret list"
    );

    // Turning the list's module off also hides it.
    toggle_as(&w.f, &admin_token, "tasks", false).await;
    let off =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{list_rule}"), None);
    assert_eq!(off.body["available"], false);
    assert!(off.body.get("label").is_none());
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Workflow rule"
    );
    toggle_as(&w.f, &admin_token, "tasks", true).await;
    let restored =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{list_rule}"), None);
    assert_eq!(restored.body["available"], true);
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &created.body["id"]),
        "Secret list"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rule_without_source_hides_with_its_list() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let rule = Uuid::now_v7();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "INSERT INTO m_workflows.rules \
         (household_id, id, owner_account_id, binding_id, generation, label, list_id, \
          approved_scopes, enabled, revision) \
         VALUES ($1, $2, $3, NULL, 1, 'Legacy secret', $4, ARRAY[]::text[], false, 1)",
    )
    .bind(w.f.home)
    .bind(rule)
    .bind(member)
    .bind(w.list.to_string())
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.authz_tuples \
         (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
         VALUES ($1, $2, 'workflows/rule', $3, 'owner', 'core/account', $4, now())",
    )
    .bind(Uuid::now_v7())
    .bind(w.f.home)
    .bind(rule)
    .bind(member)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    let id = json!(expected_global(rule));

    let read =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{rule}"), None);
    assert_status(&read, 200);
    assert_eq!(read.body["available"], true);
    assert_eq!(read.body["label"], "Legacy secret");
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &id),
        "Legacy secret"
    );

    setup::demote_guest(&w.f, w.f.home, member).await;
    let hidden =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{rule}"), None);
    assert_eq!(hidden.status, 200, "{}", hidden.text);
    assert_eq!(hidden.body["available"], false);
    assert!(hidden.body.get("label").is_none());
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &id),
        "Workflow rule"
    );

    setup::restore_member(&w.f, w.f.home, member).await;
    let restored =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{rule}"), None);
    assert_eq!(restored.body["available"], true);
    assert_eq!(restored.body["label"], "Legacy secret");
    assert_eq!(
        resolve_title(&w, &member_user, &member_agent, &id),
        "Legacy secret"
    );
}
