//! Activation races an activation, an edit and a delivery without deadlock.

use super::*;
use crate::fixture::pid;
use std::sync::{Arc, Barrier};
use stube_sdk::TxScope;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId, RecordMatch};
use stube_sdk::time::OffsetDateTime;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_activation_has_one_winner() {
    let w = World::new().await;
    let made = w.create_rest("Race rule");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let input = w.input("Race rule");
    let path = enable_path(id);
    let body = input.to_string();

    // Hold the source collection so both activations have read the off rule and wait.
    let mut guard = begin_guard(&w.f, w.f.home).await;
    let locked = sqlx::query(
        "SELECT 1 FROM core.record_collections \
         WHERE household_id = $1 AND module = 'tables' AND id = $2 FOR UPDATE",
    )
    .bind(w.f.home)
    .bind(w.table.table_id())
    .execute(guard.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(locked, 1);
    let guard_pid = pid(guard.conn()).await;
    let start = Arc::new(Barrier::new(2));
    let mut handles = Vec::new();
    for _ in 0..2 {
        let addr = w.f.addr.clone();
        let token = w.user.clone();
        let path = path.clone();
        let body = body.clone();
        let start = Arc::clone(&start);
        handles.push(tokio::task::spawn_blocking(move || {
            start.wait();
            rest_request_at(&addr, &token, "POST", &path, Some(1), None, Some(&body))
        }));
    }
    fixture::wait_until_blocked(guard.conn(), guard_pid, 2).await;
    guard.rollback().await.unwrap();
    let (first, second) = tokio::time::timeout(fixture::PATIENCE, async {
        (
            handles.remove(0).await.unwrap(),
            handles.remove(0).await.unwrap(),
        )
    })
    .await
    .unwrap();
    let mut statuses = [first.status, second.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} // {}", first.text, second.text);
    let winner = if first.status == 200 { &first } else { &second };
    assert_eq!(winner.body["enabled"], true);
    assert_eq!(winner.body["revision"], 2);
    let stored = w.stored_rule(id).await.unwrap();
    assert!(stored.enabled);
    assert_eq!(stored.revision, 2);
    assert_eq!(stored.generation, 2);
    assert_eq!(stored.approved_scopes, vec!["tasks:write"]);
    let binding = stored.binding.unwrap();
    assert_eq!(w.approval_count(binding).await, 1);
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (1, 1, 0, 0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn activation_after_an_edit_waits_for_the_rule_lock_and_conflicts() {
    let w = World::new().await;
    let made = w.create_rest("Original");
    assert_status(&made, 201);
    let id = local_id(&made.body["id"]);
    let original = w.input("Original");
    let other_table = PantryStock::new(&w.f, raw_principal(w.account, w.f.home, &[])).await;
    let other_row = other_table.insert_row().await;
    let changed = new_rule_input(&other_table, other_row.id, &w.list, "Edited");

    let mut guard = begin_guard(&w.f, w.f.home).await;
    let locked = sqlx::query(
        "SELECT 1 FROM m_workflows.rules WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(w.f.home)
    .bind(id)
    .execute(guard.conn())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(locked, 1);
    let guard_pid = pid(guard.conn()).await;

    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let edit_path = format!("{ROOT}/{id}");
    let edit_body = changed.to_string();
    let edit = tokio::task::spawn_blocking(move || {
        rest_request_at(
            &addr,
            &token,
            "PUT",
            &edit_path,
            Some(1),
            None,
            Some(&edit_body),
        )
    });
    fixture::wait_until_blocked(guard.conn(), guard_pid, 1).await;

    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let enable_path = enable_path(id);
    let enable_body = original.to_string();
    let activation = tokio::task::spawn_blocking(move || {
        rest_request_at(
            &addr,
            &token,
            "POST",
            &enable_path,
            Some(1),
            None,
            Some(&enable_body),
        )
    });
    fixture::wait_until_blocked(guard.conn(), guard_pid, 2).await;
    guard.rollback().await.unwrap();
    let (activation, edit) = tokio::time::timeout(fixture::PATIENCE, async {
        (activation.await.unwrap(), edit.await.unwrap())
    })
    .await
    .unwrap();
    assert_status(&edit, 200);
    assert_problem(&activation, 409, "urn:stube:problem:conflict");
    let stored = w.stored_rule(id).await.unwrap();
    assert!(!stored.enabled);
    assert_eq!(stored.label, "Edited");
    assert_eq!(stored.revision, 2);
    assert_eq!(stored.generation, 2);
    assert!(stored.binding.is_none());
    assert_eq!(setup::count_relations(&w.f, w.f.home).await, (0, 0, 0, 0));
}

async fn wait_blocked_by(w: &World, holder: i32) {
    fixture::wait_until("the turn-off waits for the delivery", || async {
        let admin = w.f.admin_pool().await;
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity a \
             WHERE a.datname = current_database() AND $1 = ANY(pg_blocking_pids(a.pid)))",
        )
        .bind(holder)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        waiting.then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario orders an old delivery of the rule against turning it off and on"
)]
async fn activation_against_delivery_does_not_deadlock() {
    let w = World::new().await;
    let made = w.create_rest("Delivery rule");
    assert_status(&made, 201);
    let rule = local_id(&made.body["id"]);
    let input = w.input("Delivery rule");
    assert_status(&rest_enable(&w, rule, 1, &input), 200);
    let binding = w.stored_rule(rule).await.unwrap().binding.unwrap();

    // A crossing for this rule, held by a paused delivery on its comparison row.
    let event = EventId::new();
    let next_revision = w.row.revision + 1;
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.record_crossings \
         (household_id, binding_id, generation, event_id, module, row_id, revision) \
         VALUES ($1, $2, 2, $3, 'tables', $4, $5)",
    )
    .bind(w.f.home)
    .bind(binding)
    .bind(event.uuid())
    .bind(w.row.id)
    .bind(next_revision)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;

    let scope = TxScope::for_event(w.f.home, event.to_string());
    let tx = fixture::begin_module(w.f.db(), "workflows", &scope).await;
    let mut delivery = DeliveryTx::household(tx, scope);
    sqlx::query(
        "SELECT binding_id FROM core.record_comparisons \
         WHERE household_id = $1 AND module = 'tables' AND row_id = $2 \
           AND consumer = $3 FOR SHARE",
    )
    .bind(w.f.home)
    .bind(w.row.id)
    .bind(CONSUMER)
    .fetch_all(delivery.conn())
    .await
    .unwrap();
    let approval: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM core.record_crossings \
         WHERE household_id = $1 AND binding_id = $2 AND event_id = $3 \
         RETURNING approval_id",
    )
    .bind(w.f.home)
    .bind(binding)
    .bind(event.uuid())
    .fetch_optional(delivery.conn())
    .await
    .unwrap();
    let approval = approval.unwrap();
    let row_global = gid("tables", "record", w.row.id);
    assert!(
        delivery.attach_record_matches(vec![RecordMatch::mint_with_origin(
            binding,
            2,
            row_global.clone(),
            next_revision,
            (w.f.home, event.uuid(), CONSUMER, Some(approval)),
        )])
    );
    delivery.set_automation_parent(Some(event.uuid()));
    let envelope = EventEnvelope::new(
        event,
        w.f.home,
        "records",
        "dev.stube.records.record.updated",
        row_global,
        json!({
            "collection_id": gid("tables", "collection", w.table.table_id()).to_string(),
            "revision": next_revision,
            "changed_field_ids": [gid("tables", "field", w.table.stock_id()).to_string()],
        }),
        OffsetDateTime::now_utc(),
    )
    .with_subject_version(Some(next_revision));
    let delivery_pid = pid(delivery.conn()).await;

    let addr = w.f.addr.clone();
    let token = w.user.clone();
    let path = format!("{ROOT}/{rule}/disable");
    let disable = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "POST", &path, Some(2), None, None)
    });
    wait_blocked_by(&w, delivery_pid).await;

    let subscriber = pantry_subscriber(&w);
    let answer = subscriber.handler.handle(&mut delivery, &envelope).await;
    assert!(answer.is_ok(), "{answer:?}");
    delivery.into_household().unwrap().commit().await.unwrap();
    let off = tokio::time::timeout(fixture::PATIENCE, disable)
        .await
        .unwrap()
        .unwrap();
    assert_status(&off, 200);
    assert_eq!(off.body["enabled"], false);
    assert_eq!(off.body["revision"], 3);
    assert!(w.stored_rule(rule).await.unwrap().binding.is_none());
    assert_eq!(w.approval_count(binding).await, 0);

    let runs = wait_runs(&w, rule, 1).await;
    let old_run = runs[0].0;

    // Turn the same rule back on with a new generation before the old run can act.
    let on = rest_enable(&w, rule, 3, &input);
    assert_status(&on, 200);
    assert_eq!(on.body["enabled"], true);
    assert_eq!(on.body["revision"], 4);
    let stored = w.stored_rule(rule).await.unwrap();
    assert_eq!(stored.generation, 3);
    assert!(stored.binding.is_some());
    assert_ne!(stored.binding, Some(binding));

    let worker = Worker::start(&w.f);
    let finished = w.wait_job_terminal(old_run).await;
    worker.stop().await;
    assert_eq!(finished.0, "dead", "{finished:?}");
    assert_eq!(finished.1.as_deref(), Some("cancelled"));
    assert_eq!(item_rows(&w, &w.list).await.len(), 0);
    let status = w.runs(rule).await;
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].1, "cancelled");
}
