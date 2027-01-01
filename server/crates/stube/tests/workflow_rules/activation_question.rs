//! The activation question speaks from the call's arguments, not the stored rule.

use super::*;

fn message(reply: &Reply) -> &str {
    reply.body["result"]["inputRequests"]["confirm"]["params"]["message"]
        .as_str()
        .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_question_names_the_table() {
    let w = World::new().await;
    let made = w.create_rest("Milk");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let args = enable_args(&w.input("Milk"), id, 1);

    let asked = ask_enable(&w, &w.agent, &args);
    let text = message(&asked);
    let table = format!(
        "collection \"Pantry\" (stube:tables:collection:{})",
        w.table.table_id()
    );
    assert!(text.contains(&table), "{text}");
    assert!(
        text.contains(&format!("list \"Groceries\" ({})", w.list)),
        "{text}"
    );

    // A member who cannot view the table in the arguments sees only its ID.
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let own = PantryStock::new(&w.f, raw_principal(member, w.f.home, &[])).await;
    let own_row = own.insert_row().await;
    let input = new_rule_input(&own, own_row.id, &w.list, "Milk");
    let created = w.f.rest(&member_user, "POST", ROOT, Some(input));
    assert_status(&created, 201);
    let member_rule = local_id(&created.body["id"]);
    let hidden = ask_enable(
        &w,
        &member_agent,
        &enable_args(&w.input("Milk"), member_rule, 1),
    );
    assert_eq!(
        hidden.body["result"]["resultType"], "input_required",
        "{}",
        hidden.text
    );
    let hidden_text = message(&hidden);
    assert!(hidden_text.contains("Groceries"), "{hidden_text}");
    assert!(
        !hidden_text.contains("Pantry"),
        "a table the member cannot view was named: {hidden_text}"
    );

    // An agent without tables:read learns no table name either, even with tables:write.
    let readless = w.f.token(
        "agent",
        "core:read core:write tables:write tasks:read tasks:write workflows:read workflows:write",
        "/mcp",
        w.f.home,
    );
    let unreadable = ask_enable(&w, &readless, &args);
    assert_eq!(
        unreadable.body["result"]["resultType"], "input_required",
        "{}",
        unreadable.text
    );
    let unreadable_text = message(&unreadable);
    assert!(unreadable_text.contains("Groceries"), "{unreadable_text}");
    assert!(
        !unreadable_text.contains("Pantry"),
        "an agent without tables:read was told the table name: {unreadable_text}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_question_uses_argument_label_for_future_revision() {
    let w = World::new().await;
    let made = w.create_rest("Milk");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let shown_input = w.input("X");
    let args = enable_args(&shown_input, id, 2);

    let asked = ask_enable(&w, &w.agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let text = message(&asked);
    assert!(
        text.contains("Others see when stock is low. Adds: X"),
        "{text}"
    );
    assert!(!text.contains("Milk"), "stored label leaked: {text}");
    assert!(text.contains("Turn on rule for a shared list"), "{text}");

    // The rule catches up to the reviewed definition while the question is open.
    let edited = w.rest_edit(id, 1, &shown_input);
    assert_status(&edited, 200);
    assert_eq!(edited.body["revision"], 2);
    assert_eq!(edited.body["label"], "X");

    let accepted = answer_enable(&w, &w.agent, &args, &asked, true);
    assert!(is_success(&accepted), "{}", accepted.text);
    assert_eq!(accepted.structured()["enabled"], true);
    assert_eq!(accepted.structured()["label"], "X");
    assert_eq!(accepted.structured()["revision"], 3);
    let stored = w.stored_rule(id).await.unwrap();
    assert!(stored.enabled);
    assert_eq!(stored.label, "X");
    assert_eq!(stored.revision, 3);
    assert_eq!(stored.generation, 3);
    assert_eq!(w.approval_count(stored.binding.unwrap()).await, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_answer_after_edit_to_different_definition_conflicts() {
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
    assert!(
        message(&asked).contains("Others see when stock is low. Adds: Milk"),
        "{}",
        asked.text
    );

    let edited = w.rest_edit(id, 1, &w.input("Other"));
    assert_status(&edited, 200);
    let reply = answer_enable(&w, &w.agent, &args, &asked, true);
    assert_tool_problem(&reply, 409, "urn:stube:problem:conflict");
    let stored = w.stored_rule(id).await.unwrap();
    assert!(!stored.enabled);
    assert_eq!(stored.label, "Other");
    assert_eq!(stored.revision, 2);
    assert_eq!(stored.generation, 2);
    assert!(stored.binding.is_none());
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (0, 0, 0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_question_after_access_ends_shows_only_arguments() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let actor = member_principal(member, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&actor, rev, true).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");

    let stored_list = create_list(&w.f, &w.user, "Stored groceries").await;
    let stored_input = new_rule_input(&w.table, w.row.id, &stored_list, "Stored secret");
    let made =
        w.f.rest(&member_user, "POST", ROOT, Some(stored_input.clone()));
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&actor, rev, false).await;

    let other_table = PantryStock::new(&w.f, raw_principal(w.account, w.f.home, &[])).await;
    let other_row = other_table.insert_row().await;
    let argument_list = create_list(&w.f, &w.user, "Argument list").await;
    let argument_input =
        new_rule_input(&other_table, other_row.id, &argument_list, "Argument label");
    let args = enable_args(&argument_input, id, 1);
    let asked = ask_enable(&w, &member_agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let text = message(&asked);
    assert!(
        text.contains("Others see when stock is low. Adds: Argument label"),
        "{text}"
    );
    assert!(text.contains("Argument list"), "{text}");
    assert!(
        !text.contains("Stored secret"),
        "stored label leaked: {text}"
    );
    assert!(
        !text.contains("Stored groceries"),
        "stored list name leaked: {text}"
    );
    let stored_source = w.table.source(w.row.id);
    for secret in [
        stored_source.collection.to_string(),
        stored_source.row.to_string(),
        stored_source.stock.to_string(),
        stored_source.minimum.to_string(),
        stored_list.to_string(),
    ] {
        assert!(!text.contains(&secret), "stored ID leaked: {secret}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_question_keeps_a_full_long_label() {
    let w = World::new().await;
    let label = "a".repeat(200);
    let made = w.create_rest(&label);
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let args = enable_args(&w.input(&label), id, 1);
    let asked = ask_enable(&w, &w.agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let text = message(&asked);
    let expected = format!("Others see when stock is low. Adds: {label}");
    assert!(text.contains(&expected), "{text}");
    assert!(!text.contains('…'), "{text}");
    assert!(text.contains("Turn on rule for a shared list"), "{text}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_invalid_label_never_turns_on() {
    let w = World::new().await;
    let made = w.create_rest("Stored label");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let mut args = enable_args(&w.input("Stored label"), id, 1);
    args["label"] = json!("bad\nlabel");
    let asked = ask_enable(&w, &w.agent, &args);
    assert_eq!(
        asked.body["result"]["resultType"], "input_required",
        "{}",
        asked.text
    );
    let text = message(&asked);
    assert!(
        !text.contains("Stored label"),
        "stored label leaked: {text}"
    );
    assert!(!text.contains("bad\nlabel"), "{text}");
    let reply = answer_enable(&w, &w.agent, &args, &asked, true);
    assert_tool_problem(&reply, 400, "urn:stube:problem:validation");
    let stored = w.stored_rule(id).await.unwrap();
    assert!(!stored.enabled);
    assert_eq!(stored.revision, 1);
    assert_eq!(stored.generation, 1);
    assert!(stored.binding.is_none());
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (0, 0, 0, 0));
}
