//! An active rule cannot be edited and needs fresh approval after turning it back on.

use super::*;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers edit refusal, re-activation and a pending old run"
)]
async fn edit_of_active_rule_requires_new_approval() {
    let w = World::new().await;
    let list_edit = create_list(&w.f, &w.user, "Edit groceries").await;
    let list_pending = create_list(&w.f, &w.user, "Pending groceries").await;
    let row_edit = w.table.insert_row().await;
    let row_pending = w.table.insert_row().await;

    // Scenario 1: edit of an active rule is 409, and turning it off lets an edit apply.
    let before_input = new_rule_input(&w.table, row_edit.id, &list_edit, "Before");
    let made = w.f.rest(&w.user, "POST", ROOT, Some(before_input.clone()));
    assert_status(&made, 201);
    let edit_rule = local_id(&made.body["id"]);
    let on = rest_enable(&w, edit_rule, 1, &before_input);
    assert_status(&on, 200);
    assert_eq!(on.body["enabled"], true);
    let on_stored = w.stored_rule(edit_rule).await.unwrap();
    assert_eq!(on_stored.generation, 2);
    let old_binding = on_stored.binding.unwrap();

    let after_input = new_rule_input(&w.table, row_edit.id, &list_edit, "After");
    let refused = w.rest_edit(edit_rule, 2, &after_input);
    assert_problem(&refused, 409, "urn:stube:problem:conflict");
    assert_eq!(w.stored_rule(edit_rule).await.unwrap(), on_stored);
    let refused_mcp = w.f.mcp_call(
        &w.agent,
        "workflows_update",
        &update_input(&after_input, edit_rule, 2),
    );
    assert_tool_problem(&refused_mcp, 409, "urn:stube:problem:conflict");
    assert_eq!(w.stored_rule(edit_rule).await, Some(on_stored.clone()));

    let off = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{edit_rule}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    assert!(!w.stored_rule(edit_rule).await.unwrap().enabled);
    assert_eq!(w.approval_count(old_binding).await, 0);

    let edited = w.rest_edit(edit_rule, 3, &after_input);
    assert_status(&edited, 200);
    let edited_stored = w.stored_rule(edit_rule).await.unwrap();
    assert_eq!(edited_stored.revision, 4);
    assert_eq!(edited_stored.generation, 3);
    assert!(!edited_stored.enabled);
    assert!(edited_stored.binding.is_none());

    // A drop after turning off and editing does nothing until it is turned on again.
    let mut row_edit = row_edit;
    assert_eq!(w.table.patch(&mut row_edit, "2").await, 2);
    assert_eq!(w.crossing_count(old_binding).await, 0);
    assert_eq!(w.run_count(edit_rule).await, 0);
    assert_eq!(item_rows(&w, &list_edit).await.len(), 0);

    let re_enabled = rest_enable(&w, edit_rule, 4, &after_input);
    assert_status(&re_enabled, 200);
    assert_eq!(re_enabled.body["enabled"], true);
    assert_eq!(re_enabled.body["revision"], 5);
    let re_stored = w.stored_rule(edit_rule).await.unwrap();
    assert_eq!(re_stored.generation, 4);
    assert!(re_stored.binding.is_some());
    assert_ne!(re_stored.binding, Some(old_binding));

    // Scenario 2: a run left pending from the first activation must not act after
    // turning off and on again, even with the definition unchanged.
    let pending_input = new_rule_input(&w.table, row_pending.id, &list_pending, "Pending rule");
    let made_pending = w.f.rest(&w.user, "POST", ROOT, Some(pending_input.clone()));
    assert_status(&made_pending, 201);
    let pending_rule = local_id(&made_pending.body["id"]);
    assert_status(&rest_enable(&w, pending_rule, 1, &pending_input), 200);
    let pending_stored = w.stored_rule(pending_rule).await.unwrap();
    assert_eq!(pending_stored.generation, 2);
    let pending_binding = pending_stored.binding.unwrap();
    let mut row_pending = row_pending;
    assert_eq!(w.table.patch(&mut row_pending, "2").await, 2);
    let pending_runs = wait_runs(&w, pending_rule, 1).await;
    let old_run = pending_runs[0].0;

    let off = rest_request_at(
        &w.f.addr,
        &w.user,
        "POST",
        &format!("{ROOT}/{pending_rule}/disable"),
        Some(2),
        None,
        None,
    );
    assert_status(&off, 200);
    assert_eq!(w.approval_count(pending_binding).await, 0);
    let again = rest_enable(&w, pending_rule, 3, &pending_input);
    assert_status(&again, 200);
    let again_stored = w.stored_rule(pending_rule).await.unwrap();
    assert_eq!(again_stored.revision, 4);
    assert_eq!(again_stored.generation, 3);
    assert_eq!(again_stored.label, "Pending rule");
    assert_ne!(again_stored.binding, Some(pending_binding));
    assert!(again_stored.binding.is_some());
    assert_eq!(w.approval_count(again_stored.binding.unwrap()).await, 1);

    // Recover and drop the edited rule so the worker has a live job alongside the old one.
    assert_eq!(w.table.patch(&mut row_edit, "5").await, 3);
    assert_eq!(w.table.patch(&mut row_edit, "2").await, 4);
    let edit_runs = wait_runs(&w, edit_rule, 1).await;
    let edit_run = edit_runs[0].0;

    let worker = Worker::start(&w.f);
    let edit_finished = w.wait_job_terminal(edit_run).await;
    let old_finished = w.wait_job_terminal(old_run).await;
    worker.stop().await;
    assert_eq!(edit_finished.0, "succeeded", "{edit_finished:?}");
    assert_eq!(old_finished.0, "dead", "{old_finished:?}");
    assert_eq!(old_finished.1.as_deref(), Some("cancelled"));

    assert_eq!(
        item_rows(&w, &list_edit).await,
        vec![("After".to_owned(), false)]
    );
    assert_eq!(item_rows(&w, &list_pending).await.len(), 0);
    assert_eq!(w.run_count(pending_rule).await, 1);
    let pending_status = w.runs(pending_rule).await;
    assert_eq!(pending_status[0].1, "cancelled");
}
