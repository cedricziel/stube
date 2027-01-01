//! Turning off a rule while a delivery and a worker run are in flight does not deadlock.

use super::*;
use crate::fixture::{pid, wait_until_blocked};
use stube_sdk::TxScope;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventId, RecordMatch};
use stube_sdk::time::OffsetDateTime;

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
    reason = "one scenario orders a delivery, a worker run and a disable with locks and barriers"
)]
async fn turn_off_during_delivery_and_worker_does_not_deadlock() {
    let w = World::new().await;
    let created = w.create_rest("Race rule");
    assert_status(&created, 201);
    let id = local_id(&created.body["id"]);
    let binding = w
        .enable_rule(w.account, id, &w.table, w.row.id, &w.list, "Race rule")
        .await;

    // A second rule on its own table and list gives an in-flight worker run. The worker
    // is held inside the Tasks action, after its rule lock was released and before its
    // source collection is touched again only by its own rule.
    let list2 = create_list(&w.f, &w.user, "Worker list").await;
    let table2 = PantryStock::new(&w.f, raw_principal(w.account, w.f.home, &[])).await;
    let row2 = table2.insert_row().await;
    let made2 = w.f.rest(
        &w.user,
        "POST",
        ROOT,
        Some(new_rule_input(&table2, row2.id, &list2, "Worker rule")),
    );
    assert_status(&made2, 201);
    let id2 = local_id(&made2.body["id"]);
    w.enable_rule(w.account, id2, &table2, row2.id, &list2, "Worker rule")
        .await;
    let mut row2 = row2;
    assert_eq!(table2.patch(&mut row2, "2").await, 2);
    let run2 = w.wait_run(id2).await;

    let mut guard_list = fixture::begin(&w.f, w.f.home).await;
    sqlx::query("SELECT 1 FROM m_tasks.lists WHERE id = $1 FOR UPDATE")
        .bind(list2.uuid())
        .execute(guard_list.conn())
        .await
        .unwrap();
    let list_pid = pid(guard_list.conn()).await;
    let worker = Worker::start(&w.f);
    wait_until_blocked(guard_list.conn(), list_pid, 1).await;

    // A synthetic crossing pauses the delivery after its comparison FOR SHARE and
    // before the handler.
    let next_revision = w.row.revision + 1;
    let event = EventId::new();
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.record_crossings \
         (household_id, binding_id, generation, event_id, module, row_id, revision) \
         VALUES ($1, $2, 1, $3, 'tables', $4, $5)",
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
            1,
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
    let path = format!("{ROOT}/{id}/disable");
    let disable = tokio::task::spawn_blocking(move || {
        rest_request_at(&addr, &token, "POST", &path, Some(1), None, None)
    });
    wait_blocked_by(&w, delivery_pid).await;

    // The handler shares the rule while the delivery holds the comparison.
    let subscriber = pantry_subscriber(&w);
    let answer = subscriber.handler.handle(&mut delivery, &envelope).await;
    assert!(answer.is_ok(), "{answer:?}");
    delivery.into_household().unwrap().commit().await.unwrap();

    let reply = tokio::time::timeout(fixture::PATIENCE, disable)
        .await
        .expect("turning off deadlocked")
        .unwrap();
    assert_status(&reply, 200);
    assert_eq!(reply.body["revision"], 2);
    assert_eq!(reply.body["enabled"], false);
    assert_eq!(reply.body["available"], true);
    assert_eq!(w.stored_rule(id).await.unwrap().binding, None);
    assert_eq!(w.binding_row(binding).await.unwrap().0, None);

    guard_list.rollback().await.unwrap();
    let finished = w.wait_job_terminal(run2).await;
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(w.item_count().await, 0);
    assert!(w.run_count(id).await >= 1, "runs stay as history");
}
