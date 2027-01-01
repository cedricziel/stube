//! Turning a rule on asks the member first (household-workflows 13d).

use super::*;

async fn assert_off(w: &World, id: Uuid) {
    let stored = w.stored_rule(id).await.unwrap();
    assert!(!stored.enabled);
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.generation, 1);
    assert!(stored.binding.is_none());
    assert_eq!(stored.approved_scopes.len(), 0);
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (0, 0, 0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rule_activation_requires_confirmation() {
    let w = World::new().await;
    let created = w.create_rest("Oat milk");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    let args = enable_args(&w.input("Oat milk"), id, 1);

    // The agent already holds a standing write approval, and it names the new tool.
    let admin = w.f.admin_pool().await;
    let (unattended, tools): (bool, Vec<String>) = sqlx::query_as(
        "SELECT unattended_writes, tool_snapshot FROM core.mcp_approvals \
         WHERE household_id = $1 AND account_id = $2",
    )
    .bind(w.f.home)
    .bind(w.account)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert!(unattended);
    assert!(tools.iter().any(|tool| tool == "workflows_enable"));

    // Without an answer the call asks and changes nothing.
    let asked = ask_enable(&w, &w.agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let message = asked.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    assert!(message.contains("Groceries"), "{message}");
    assert!(
        message.contains("Others see when stock is low. Adds: Oat milk"),
        "{message}"
    );
    assert!(
        message.contains("Turn on rule for a shared list"),
        "{message}"
    );
    assert_off(&w, id).await;

    // A refusal leaves the rule off.
    let declined = answer_enable(&w, &w.agent, &args, &asked, false);
    assert_tool_problem(
        &declined,
        409,
        "urn:stube:problem:mcp:confirmation-declined",
    );
    assert_off(&w, id).await;

    // A client that cannot ask is refused, even with unattended writes approved.
    let refused = w.f.mcp_call(&w.agent, "workflows_enable", &args);
    assert_tool_problem(&refused, 403, "urn:stube:problem:mcp:confirmation-required");
    assert_off(&w, id).await;

    // Consent turns it on with one new binding and approval.
    let accepted = mcp_enable_agreed(&w, &w.agent, &args);
    assert!(is_success(&accepted), "{}", accepted.text);
    assert_eq!(accepted.structured()["id"], created.body["id"]);
    assert_eq!(accepted.structured()["revision"], 2);
    assert_eq!(accepted.structured()["enabled"], true);
    assert_eq!(accepted.structured()["available"], true);
    assert_eq!(accepted.structured()["label"], "Oat milk");
    let stored = w.stored_rule(id).await.unwrap();
    assert!(stored.enabled);
    assert_eq!(stored.revision, 2);
    assert_eq!(stored.generation, 2);
    let binding = stored.binding.unwrap();
    assert_eq!(stored.approved_scopes, vec!["tasks:write"]);
    assert_eq!(
        w.binding_row(binding).await,
        Some((Some(w.table.table_id()), 2, "workflows.pantry".into()))
    );
    assert_eq!(w.approval_count(binding).await, 1);

    // REST turns on an identical rule and returns the same view.
    let second = w.create_rest("Oat milk");
    assert_status(&second, 201);
    let second_id = local_id(&second.body["id"]);
    let rest = rest_enable(&w, second_id, 1, &w.input("Oat milk"));
    assert_status(&rest, 200);
    assert_eq!(rest.body["enabled"], true);
    assert_eq!(rest.body["revision"], 2);
    assert_eq!(
        without_id(rest.body.clone()),
        without_id(accepted.structured().clone())
    );
    let stored_rest = w.stored_rule(second_id).await.unwrap();
    assert!(stored_rest.enabled);
    assert_eq!(stored_rest.revision, 2);
    assert_eq!(stored_rest.generation, 2);
    assert_eq!(stored_rest.approved_scopes, vec!["tasks:write"]);
    assert_ne!(stored_rest.binding, None);
    assert_ne!(stored_rest.binding, stored.binding);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_used_confirmation_stays_off() {
    let w = World::new().await;
    let made = w.create_rest("Milk");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let args = enable_args(&w.input("Milk"), id, 1);
    let asked = ask_enable(&w, &w.agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let on = answer_enable(&w, &w.agent, &args, &asked, true);
    assert!(is_success(&on), "{}", on.text);
    assert!(w.stored_rule(id).await.unwrap().enabled);

    let off = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{id}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    assert!(!w.stored_rule(id).await.unwrap().enabled);
    let off_before = w.stored_rule(id).await.unwrap();
    let counts = setup::count_relations(&w.f, w.f.home).await;

    // Reuse the old request state and answer without an idempotency key.
    let again = answer_enable(&w, &w.agent, &args, &asked, true);
    assert_eq!(
        again.body["result"]["resultType"], "input_required",
        "{}",
        again.text
    );
    assert!(again.structured().is_null(), "{}", again.text);
    let text = again.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap();
    assert!(
        text.contains("Others see when stock is low. Adds: Milk"),
        "{text}"
    );
    assert_eq!(w.stored_rule(id).await.unwrap(), off_before);
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, counts);
}
