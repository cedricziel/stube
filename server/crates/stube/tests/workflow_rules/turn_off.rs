//! Turning off a rule works after access ends and stops pending work (household-workflows 13c-change).

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers REST, MCP, lost access, pending work and a no-op repeat"
)]
async fn rule_turns_off_without_source_access() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_actor = member_principal(member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, true).await;

    let row_b = w.table.insert_row().await;
    let input_a = new_rule_input(&w.table, w.row.id, &w.list, "Turn off REST");
    let input_b = new_rule_input(&w.table, row_b.id, &w.list, "Turn off MCP");
    let made_a = w.f.rest(&member_user, "POST", ROOT, Some(input_a.clone()));
    assert_status(&made_a, 201);
    let id_a = local_id(&made_a.body["id"]);
    let made_b = w.f.rest(&member_user, "POST", ROOT, Some(input_b.clone()));
    assert_status(&made_b, 201);
    let id_b = local_id(&made_b.body["id"]);
    let binding_a = w
        .enable_rule(member, id_a, &w.table, w.row.id, &w.list, "Turn off REST")
        .await;
    let binding_b = w
        .enable_rule(member, id_b, &w.table, row_b.id, &w.list, "Turn off MCP")
        .await;

    // A stock drop before access ends leaves one pending run and job.
    let mut row_a = w.row;
    assert_eq!(w.table.patch(&mut row_a, "2").await, 2);
    let pending_run = w.wait_run(id_a).await;
    assert_eq!(w.run_count(id_a).await, 1);

    // End both source access (reader grant) and list access (guest cannot view it).
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&member_actor, rev, false).await;
    setup::demote_guest(&w.f, w.f.home, member).await;
    let hidden =
        w.f.rest(&member_user, "GET", &format!("{ROOT}/{id_a}"), None);
    assert_status(&hidden, 200);
    assert_eq!(hidden.body["available"], false);
    assert!(hidden.body.get("label").is_none());
    assert!(hidden.body.get("list_id").is_none());

    // Another member gets the 404 of a missing rule and leaves the rule on.
    let denied_rest = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{id_b}/disable"),
        Some(1),
        None,
        None,
    );
    assert_problem(&denied_rest, 404, "urn:stube:problem:not-found");
    let denied_mcp =
        w.f.mcp_call(&w.agent, "workflows_disable", &disable_args(id_a, 1));
    assert_tool_problem(&denied_mcp, 404, "urn:stube:problem:not-found");
    let still_on = w.stored_rule(id_b).await.unwrap();
    assert!(still_on.enabled);
    assert_eq!(still_on.revision, 1);
    assert_eq!(still_on.binding, Some(binding_b));

    // REST turns the first rule off; the answer omits the label and IDs.
    let off_a = rest_request_at(
        &w.f.addr,
        &member_user,
        "POST",
        &format!("{ROOT}/{id_a}/disable"),
        Some(1),
        None,
        None,
    );
    assert_status(&off_a, 200);
    assert_eq!(off_a.body["id"], made_a.body["id"]);
    assert_eq!(off_a.body["revision"], 2);
    assert_eq!(off_a.body["enabled"], false);
    assert_eq!(off_a.body["available"], false);
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(off_a.body.get(key).is_none(), "{key}: {}", off_a.text);
    }
    let stored_a = w.stored_rule(id_a).await.unwrap();
    assert!(!stored_a.enabled);
    assert_eq!(stored_a.revision, 2);
    assert!(stored_a.binding.is_none());
    assert_eq!(w.binding_row(binding_a).await.unwrap().0, None);
    assert_eq!(w.approval_count(binding_a).await, 0);

    // MCP turns the second rule off with the same hiding rule.
    let off_b =
        w.f.mcp_call(&member_agent, "workflows_disable", &disable_args(id_b, 1));
    assert!(is_success(&off_b), "{}", off_b.text);
    assert_eq!(off_b.structured()["id"], made_b.body["id"]);
    assert_eq!(off_b.structured()["revision"], 2);
    assert_eq!(off_b.structured()["enabled"], false);
    assert_eq!(off_b.structured()["available"], false);
    for key in [
        "label",
        "collection_id",
        "row_id",
        "stock_field_id",
        "minimum_field_id",
        "list_id",
    ] {
        assert!(
            off_b.structured().get(key).is_none(),
            "{key}: {}",
            off_b.text
        );
    }
    let stored_b = w.stored_rule(id_b).await.unwrap();
    assert!(!stored_b.enabled);
    assert_eq!(stored_b.revision, 2);
    assert!(stored_b.binding.is_none());
    assert_eq!(w.binding_row(binding_b).await.unwrap().0, None);
    assert_eq!(w.approval_count(binding_b).await, 0);

    // Turning off a rule that is already off with its current revision is a no-op.
    let again = rest_request_at(
        &w.f.addr,
        &member_user,
        "POST",
        &format!("{ROOT}/{id_a}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&again, 200);
    assert_eq!(again.body["revision"], 2);
    assert_eq!(again.body["enabled"], false);
    assert_eq!(w.stored_rule(id_a).await.unwrap().revision, 2);

    // A later stock drop creates no crossing and no run for the off rule.
    let mut row_b = row_b;
    w.table.patch(&mut row_b, "2").await;
    assert_eq!(w.crossing_count(binding_b).await, 0);
    assert_eq!(w.run_count(id_b).await, 0);

    // The worker refuses the pending run and keeps it as history; nothing was bought.
    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(pending_run).await;
    worker.stop().await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("cancelled"));
    let runs = w.runs(id_a).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, "cancelled");
    assert!(!runs[0].2);
    assert_eq!(w.item_count().await, 0);
}
