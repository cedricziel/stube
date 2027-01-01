//! Workflows data removal on leave, account deletion and household purge (13c-change).

use super::*;
use stube_identity::accounts::Accounts;

async fn held_tuple_count(w: &World, rule_id: Uuid) -> i64 {
    let admin = w.f.admin_pool().await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.authz_held_tuples \
         WHERE household_id = $1 AND object_type = 'workflows/rule' AND object_id = $2",
    )
    .bind(w.f.home)
    .bind(rule_id)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    count
}

async fn consumer_bindings(w: &World) -> i64 {
    let admin = w.f.admin_pool().await;
    let count = sqlx::query_scalar(
        "SELECT count(*) FROM core.record_comparisons \
         WHERE household_id = $1 AND split_part(consumer, '.', 1) = 'workflows'",
    )
    .bind(w.f.home)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    count
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers leaving, account deletion and module data purge"
)]
async fn purge_removes_rules_and_bindings_for_the_household_and_deleted_accounts() {
    let w = World::new().await;
    let gone = w.f.new_member().await;
    let leaver = w.f.new_member().await;
    w.f.approve_account(gone).await;
    w.f.approve_account(leaver).await;
    let gone_actor = member_principal(gone, w.f.home);
    let leaver_actor = member_principal(leaver, w.f.home);
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&gone_actor, rev, true).await;
    let rev = w.table.collection_revision().await;
    w.table.set_reader(&leaver_actor, rev, true).await;

    let gone_row = w.table.insert_row().await;
    let leaver_row = w.table.insert_row().await;
    let gone_user = w.f.token_for(gone, "user", SCOPES, "/api");
    let leaver_user = w.f.token_for(leaver, "user", SCOPES, "/api");
    let made_gone = w.f.rest(
        &gone_user,
        "POST",
        ROOT,
        Some(new_rule_input(&w.table, gone_row.id, &w.list, "Gone rule")),
    );
    assert_status(&made_gone, 201);
    let gone_rule = local_id(&made_gone.body["id"]);
    let gone_binding = w
        .enable_rule(gone, gone_rule, &w.table, gone_row.id, &w.list, "Gone rule")
        .await;
    let made_leaver = w.f.rest(
        &leaver_user,
        "POST",
        ROOT,
        Some(new_rule_input(
            &w.table,
            leaver_row.id,
            &w.list,
            "Leaver rule",
        )),
    );
    assert_status(&made_leaver, 201);
    let leaver_rule = local_id(&made_leaver.body["id"]);
    let leaver_binding = w
        .enable_rule(
            leaver,
            leaver_rule,
            &w.table,
            leaver_row.id,
            &w.list,
            "Leaver rule",
        )
        .await;

    // A stock drop gives the gone rule a pending run before deletion.
    let mut gone_stock = gone_row;
    w.table.patch(&mut gone_stock, "2").await;
    let _pending = w.wait_run(gone_rule).await;

    // A member who leaves keeps the rule, hidden; the core holds the owner tuple and
    // drops the approval. Coming back restores ownership without an old approval.
    w.f.leave_home(leaver).await;
    assert!(w.stored_rule(leaver_rule).await.is_some());
    assert_eq!(w.tuple_count(leaver_rule).await, 0);
    assert_eq!(held_tuple_count(&w, leaver_rule).await, 1);
    assert_eq!(w.approval_count(leaver_binding).await, 0);
    assert_eq!(
        w.binding_row(leaver_binding).await.unwrap().0,
        Some(w.table.table_id())
    );
    let hidden = w.read_rest(leaver_rule);
    assert_problem(&hidden, 404, "urn:stube:problem:not-found");

    let admin = w.f.admin_pool().await;
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'member', now())",
    )
    .bind(w.f.home)
    .bind(leaver)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert_eq!(w.tuple_count(leaver_rule).await, 1);

    // Deleting the account removes its rules, runs, tuples and binding.
    Accounts::new(w.f.db().clone()).delete(gone).await.unwrap();
    fixture::wait_until("the deleted account's rules are purged", || async {
        (w.stored_rule(gone_rule).await.is_none() && w.binding_row(gone_binding).await.is_none())
            .then_some(())
    })
    .await;
    assert_eq!(w.run_count(gone_rule).await, 0);
    assert_eq!(w.tuple_count(gone_rule).await, 0);
    assert_eq!(held_tuple_count(&w, gone_rule).await, 0);
    assert_eq!(w.approval_count(gone_binding).await, 0);
    assert!(w.stored_rule(leaver_rule).await.is_some());

    // A household data purge removes the remaining rules and all Workflows bindings.
    let kept = w.create_rest("Kept rule");
    assert_status(&kept, 201);
    let kept_rule = local_id(&kept.body["id"]);
    let kept_binding = w
        .enable_rule(
            w.account,
            kept_rule,
            &w.table,
            w.row.id,
            &w.list,
            "Kept rule",
        )
        .await;
    let scope = stube_sdk::TxScope::for_job(w.f.home, "workflows.test");
    let mut tx = fixture::begin_module(w.f.db(), "workflows", &scope).await;
    stube::module_purge::purge_data(&mut tx, "workflows", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(w.rule_count(w.f.home).await, 0);
    assert_eq!(w.enabled_binding_count().await, 0);
    assert_eq!(consumer_bindings(&w).await, 0);
    assert_eq!(w.approval_count(kept_binding).await, 0);
}
