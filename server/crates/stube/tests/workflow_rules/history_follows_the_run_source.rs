//! Runs are shown or hidden by access to the source they came from, not the rule's current one.

use super::*;
use stube_sdk::AccountId;

fn item_for(page: &Value, run: Uuid) -> &Value {
    let id = json!(gid("workflows", "run", run).to_string());
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == id)
        .unwrap()
}

async fn check_visibility(
    w: &World,
    member: AccountId,
    member_user: &str,
    member_agent: &str,
    rule: Uuid,
    visible: Uuid,
    hidden: Uuid,
) {
    let list = history_support::list_runs_rest(w, member_user, rule, "");
    assert_status(&list, 200);
    let list_mcp = history_support::list_runs_mcp(w, member_agent, rule, &json!({}));
    assert!(is_success(&list_mcp), "{}", list_mcp.text);
    assert_eq!(list.body, *list_mcp.structured());
    let shown = item_for(&list.body, visible);
    assert_eq!(shown["available"], true, "{shown}");
    assert_eq!(shown["status"], "succeeded", "{shown}");
    let hidden_item = item_for(&list.body, hidden);
    history_support::assert_hidden(hidden_item, hidden, rule);

    let shown_detail = history_support::get_run_rest(w, member_user, visible);
    assert_status(&shown_detail, 200);
    let shown_mcp = history_support::get_run_mcp(w, member_agent, visible);
    assert!(is_success(&shown_mcp), "{}", shown_mcp.text);
    assert_eq!(shown_detail.body, *shown_mcp.structured());
    assert_eq!(
        shown_detail.body["available"], true,
        "{}",
        shown_detail.text
    );
    assert_eq!(shown_detail.body["status"], "succeeded");

    let hidden_detail = history_support::get_run_rest(w, member_user, hidden);
    assert_status(&hidden_detail, 200);
    let hidden_mcp = history_support::get_run_mcp(w, member_agent, hidden);
    assert!(is_success(&hidden_mcp), "{}", hidden_mcp.text);
    assert_eq!(hidden_detail.body, *hidden_mcp.structured());
    history_support::assert_hidden(&hidden_detail.body, hidden, rule);

    let files = setup::export_files(&w.f, member).await;
    let exported_shown = history_support::exported_run(&files, visible);
    assert_eq!(exported_shown["available"], true, "{exported_shown}");
    assert_eq!(exported_shown["status"], "succeeded", "{exported_shown}");
    let exported_hidden = history_support::exported_run(&files, hidden);
    history_support::assert_hidden(&exported_hidden, hidden, rule);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn history_follows_the_run_source() {
    let w = World::new().await;
    let member = w.f.new_member().await;
    w.f.approve_account(member).await;
    let member_user = w.f.token_for(member, "user", SCOPES, "/api");
    let member_agent = w.f.token_for(member, "agent", SCOPES, "/mcp");
    let member_principal = member_principal(member, w.f.home);

    let owner = raw_principal(w.account, w.f.home, &[]);
    let table_a = PantryStock::new(&w.f, owner.clone()).await;
    let mut row_a = table_a.insert_row().await;
    let table_b = PantryStock::new(&w.f, owner).await;
    let mut row_b = table_b.insert_row().await;
    let rev = table_a.collection_revision().await;
    table_a.set_reader(&member_principal, rev, true).await;
    let rev = table_b.collection_revision().await;
    table_b.set_reader(&member_principal, rev, true).await;

    let rule = history_support::active_rule(&w, &member_user, &table_a, &row_a, "From A");
    let worker = Worker::start(&w.f);
    assert_eq!(table_a.patch(&mut row_a, "5").await, 2);
    assert_eq!(table_a.patch(&mut row_a, "2").await, 3);
    let run_a = wait_runs(&w, rule, 1).await[0].0;
    let finished = w.wait_job_terminal(run_a).await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");

    // Lose A, turn off, edit to B and turn on again.
    let rev = table_a.collection_revision().await;
    table_a.set_reader(&member_principal, rev, false).await;
    let off = rest_request_at(
        &w.f.addr,
        &member_user,
        "POST",
        &format!("{ROOT}/{rule}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    let input_b = new_rule_input(&table_b, row_b.id, &w.list, "From B");
    let edit = rest_request_at(
        &w.f.addr,
        &member_user,
        "PUT",
        &format!("{ROOT}/{rule}"),
        Some(3),
        None,
        Some(&input_b.to_string()),
    );
    assert_status(&edit, 200);
    let on = rest_request_at(
        &w.f.addr,
        &member_user,
        "POST",
        &format!("{ROOT}/{rule}/enable"),
        Some(4),
        None,
        Some(&input_b.to_string()),
    );
    assert_status(&on, 200);

    assert_eq!(table_b.patch(&mut row_b, "5").await, 2);
    assert_eq!(table_b.patch(&mut row_b, "2").await, 3);
    let runs = wait_runs(&w, rule, 2).await;
    let run_b = runs
        .into_iter()
        .map(|(id, _, _)| id)
        .find(|id| *id != run_a)
        .unwrap();
    let finished = w.wait_job_terminal(run_b).await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");

    // A is lost and B is readable: A's old run stays hidden, B's run is visible.
    check_visibility(&w, member, &member_user, &member_agent, rule, run_b, run_a).await;

    // Restore A and lose B: the older A run is visible and the B run is hidden.
    let rev = table_a.collection_revision().await;
    table_a.set_reader(&member_principal, rev, true).await;
    let rev = table_b.collection_revision().await;
    table_b.set_reader(&member_principal, rev, false).await;
    check_visibility(&w, member, &member_user, &member_agent, rule, run_a, run_b).await;

    // A run without stored source IDs stays hidden even while A is readable.
    let unsourced = Uuid::now_v7();
    history_support::insert_unsourced_run(&w, rule, unsourced, 99, "2027-01-03T00:00:00Z").await;
    let detail = history_support::get_run_rest(&w, &member_user, unsourced);
    assert_status(&detail, 200);
    let detail_mcp = history_support::get_run_mcp(&w, &member_agent, unsourced);
    assert!(is_success(&detail_mcp), "{}", detail_mcp.text);
    assert_eq!(detail.body, *detail_mcp.structured());
    history_support::assert_hidden(&detail.body, unsourced, rule);
    let list = history_support::list_runs_rest(&w, &member_user, rule, "");
    assert_status(&list, 200);
    let item = item_for(&list.body, unsourced);
    history_support::assert_hidden(item, unsourced, rule);
    let files = setup::export_files(&w.f, member).await;
    let exported = history_support::exported_run(&files, unsourced);
    history_support::assert_hidden(&exported, unsourced, rule);
    worker.stop().await;
}
