//! An approved pantry crossing adds one shopping item through the real Workflows job
//! (household-workflows group 12d).
#![cfg(all(feature = "tables", feature = "tasks", feature = "workflows"))]
#![expect(clippy::unwrap_used, reason = "fixture failures abort the test")]

#[path = "common/fixture.rs"]
mod fixture;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "workflow_purchase/setup.rs"]
mod setup;

use std::time::Duration;

use parity::Fixture;
use serde_json::{Value, json};
use setup::{
    Item, Job, LABEL, PATIENCE, PURCHASE, QUEUE, Receipt, ReceiptRow, RunState, World, begin_core,
    pid, principal, wait_until, wait_until_blocked,
};
use stube_identity::accounts::Accounts;
use stube_sdk::db::sqlx::{self, PgPool};
use stube_sdk::events::EventId;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::{GlobalId, HouseholdId, Module, Principal, TxScope};
use stube_workflows::Workflows;
use tokio::sync::oneshot;
use uuid::Uuid;

struct Call {
    principal: Principal,
    scope: TxScope,
}

impl ToolCallCtx for Call {
    fn principal(&self) -> &Principal {
        &self.principal
    }

    fn scope(&self) -> &TxScope {
        &self.scope
    }

    fn progress(&self, _: f64, _: Option<f64>, _: Option<&str>) {}

    fn is_cancelled(&self) -> bool {
        false
    }
}

async fn one_receipt(world: &World) -> Receipt {
    let receipts = world.pantry.receipts().await;
    assert_eq!(receipts.len(), 1, "expected one crossing");
    receipts[0]
}

async fn crossed() -> (World, Uuid, Uuid) {
    let mut world = World::new().await;
    world.pantry.patch_stock("2").await;
    let receipt = one_receipt(&world).await;
    world.deliver(&world.pantry, &receipt).await.unwrap();
    let run = world.runs(world.home).await[0].0;
    let job = world.job_for_run(world.home, run).await;
    (world, run, job)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reordered_duplicate_delivery_one_run() {
    let mut world = World::new().await;
    for value in ["2", "1", "3", "2"] {
        world.pantry.patch_stock(value).await;
    }
    let receipts = world.pantry.receipts().await;
    let revisions: Vec<i64> = receipts.iter().map(|receipt| receipt.revision).collect();
    assert_eq!(revisions, [2, 5]);
    let rev2 = *receipts
        .iter()
        .find(|receipt| receipt.revision == 2)
        .unwrap();
    let rev5 = *receipts
        .iter()
        .find(|receipt| receipt.revision == 5)
        .unwrap();
    for receipt in [rev5, rev2, rev5, rev2] {
        world.deliver(&world.pantry, &receipt).await.unwrap();
    }
    world
        .deliver_with_event(&world.pantry, &rev5, EventId::new())
        .await
        .unwrap();

    let runs = world.runs(world.home).await;
    assert_eq!(runs.len(), 2, "expected one run per committed crossing");
    let mut jobs = Vec::new();
    for (run, _) in &runs {
        jobs.push(world.job_for_run(world.home, *run).await);
    }
    jobs.sort_unstable();
    jobs.dedup();
    assert_eq!(jobs.len(), 2, "expected one job per run");
    for job in &jobs {
        let row = world.job(*job).await;
        assert!(row.dedup_key.is_none());
        assert_opaque(&row, LABEL, world.pantry.list, &["3", "2", "1"]);
    }

    let worker = Worker::start(&world.f);
    for job in &jobs {
        let finished = world.wait_job_terminal(*job).await;
        assert_eq!(finished.state, "succeeded", "{finished:?}");
    }
    worker.stop().await;

    let items = world.items(world.home, world.pantry.list).await;
    assert_eq!(items.len(), 2);
    for item in &items {
        assert_eq!(item.label, LABEL);
        assert!(!item.checked, "the added item is unchecked");
    }
    assert_eq!(world.action_receipts(world.home).await.len(), 2);
    for (run, _) in runs {
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "succeeded");
        assert!(!state.uncertain);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disable_or_edit_cancels_pending() {
    // (a) The rule is turned off before the worker claims its job.
    {
        let (world, run, job) = crossed().await;
        world.pantry.update_rule(1, false).await;
        let worker = Worker::start(&world.f);
        let finished = world.wait_job_terminal(job).await;
        worker.stop().await;
        assert_eq!(finished.state, "dead");
        assert_eq!(finished.error_code.as_deref(), Some("cancelled"));
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "cancelled");
        assert!(!state.uncertain);
        assert!(world.items(world.home, world.pantry.list).await.is_empty());
        assert_opaque(&finished, LABEL, world.pantry.list, &["3", "2"]);
    }
    // (b) The rule moves to a new generation before the worker claims it.
    {
        let (world, run, job) = crossed().await;
        world.pantry.update_rule(2, true).await;
        let worker = Worker::start(&world.f);
        let finished = world.wait_job_terminal(job).await;
        worker.stop().await;
        assert_eq!(finished.state, "dead");
        assert_eq!(finished.error_code.as_deref(), Some("cancelled"));
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "cancelled");
        assert!(!state.uncertain);
        assert!(world.items(world.home, world.pantry.list).await.is_empty());
    }
    // (c) The host binding is disabled while the rule row stays unchanged.
    {
        let (world, run, job) = crossed().await;
        world.pantry.disable_binding().await;
        let worker = Worker::start(&world.f);
        let finished = world.wait_job_terminal(job).await;
        worker.stop().await;
        assert_eq!(finished.state, "dead");
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "stopped");
        assert!(!state.uncertain);
        assert!(world.items(world.home, world.pantry.list).await.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lost_ack_after_purchase_never_readds() {
    let (world, run, job) = crossed().await;
    let key = world.execution_key(job).await;
    let worker = world.commit_then_lose_ack(job, run).await;

    let items = world.items(world.home, world.pantry.list).await;
    assert_eq!(items.len(), 1);
    assert_eq!(world.action_receipts(world.home).await.len(), 1);
    let state = world.run_state(world.home, run).await.unwrap();
    assert_eq!(state.status, "running");

    // The service says the item may already be on the list while the run is running,
    // before the next attempt reads the receipt.
    let member = world.pantry.member.clone();
    sqlx::query(
        "INSERT INTO core.authz_tuples \
         (id, household_id, object_type, object_id, relation, subject_type, subject_id, created_at) \
         VALUES ($1, $2, 'workflows/rule', $3, 'owner', 'core/account', $4, now())",
    )
    .bind(Uuid::now_v7())
    .bind(world.home)
    .bind(world.pantry.rule_id)
    .bind(member.account_id().unwrap())
    .execute(&world.admin)
    .await
    .unwrap();
    let call = Call {
        scope: TxScope::from_principal(&member).unwrap(),
        principal: member,
    };
    let view = world
        .workflows
        .call_tool(&call, "get_run", json!({"id": run.to_string()}))
        .await
        .unwrap();
    assert_eq!(view["status"], "running", "{view}");
    assert_eq!(view["uncertain"], true, "{view}");
    let page = world
        .workflows
        .call_tool(
            &call,
            "list_runs",
            json!({"rule_id": world.pantry.rule_id.to_string()}),
        )
        .await
        .unwrap();
    assert_eq!(page["items"], json!([view]), "{page}");

    world.requeue_job(job).await;
    let finished = world.wait_job_terminal(job).await;
    assert_eq!(finished.state, "succeeded");
    let items = world.items(world.home, world.pantry.list).await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, LABEL);
    let receipts = world.action_receipts(world.home).await;
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].execution_key, key);
    assert_eq!(receipts[0].item_id, items[0].id);
    assert_eq!(receipts[0].list_id, world.pantry.list);
    let state = world.run_state(world.home, run).await.unwrap();
    assert_eq!(state.status, "succeeded");
    assert!(!state.uncertain);

    // Removing the item from the list does not let the same run queue it again.
    let deleted = world.f.rest(
        &world.token,
        "DELETE",
        &format!("/api/tasks/v1/shopping/{}?revision=0", items[0].id),
        None,
    );
    assert_eq!(deleted.status, 200, "{}", deleted.text);
    assert!(world.items(world.home, world.pantry.list).await.is_empty());

    let before = world.job(job).await.attempt;
    world.requeue_job(job).await;
    let again = wait_until("the requeued job is claimed", || async {
        let row = world.job(job).await;
        (row.attempt > before && row.state == "succeeded").then_some(row)
    })
    .await;
    assert_eq!(again.state, "succeeded");
    assert!(world.items(world.home, world.pantry.list).await.is_empty());
    assert_eq!(world.action_receipts(world.home).await.len(), 1);
    let state = world.run_state(world.home, run).await.unwrap();
    assert_eq!(state.status, "succeeded");
    worker.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refusal_is_final_when_saving_it_fails() {
    let (world, _run, job) = crossed().await;
    world.set_suspended(true).await;
    let trigger = "CREATE FUNCTION m_workflows.test_fail_stopped() RETURNS trigger \
         LANGUAGE plpgsql AS $$ BEGIN \
           RAISE EXCEPTION 'test outcome update failure'; \
         END $$; \
         CREATE TRIGGER test_fail_stopped BEFORE UPDATE ON m_workflows.runs \
         FOR EACH ROW WHEN (NEW.status = 'stopped') \
         EXECUTE FUNCTION m_workflows.test_fail_stopped();";
    sqlx::raw_sql(sqlx::AssertSqlSafe(trigger))
        .execute(&world.admin)
        .await
        .unwrap();
    let worker = Worker::start(&world.f);
    wait_until("the first attempt answers", || async {
        let row = world.job(job).await;
        (row.attempt >= 1
            && matches!(
                row.state.as_str(),
                "scheduled" | "dead" | "succeeded" | "cancelled"
            ))
        .then_some(())
    })
    .await;
    world.set_suspended(false).await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(
        "DROP TRIGGER test_fail_stopped ON m_workflows.runs; \
         DROP FUNCTION m_workflows.test_fail_stopped();",
    ))
    .execute(&world.admin)
    .await
    .unwrap();
    let finished = world.drive_retries(job).await;
    worker.stop().await;
    assert_eq!(finished.state, "dead", "{finished:?}");
    assert!(world.items(world.home, world.pantry.list).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_a_run_waits_for_a_rule_change_before_locking_the_run() {
    let (world, run, job) = crossed().await;
    let scope = TxScope::for_job(world.home, "workflows.test");
    let mut guard = fixture::begin_module(&world.db, "workflows", &scope).await;
    sqlx::query("SELECT 1 FROM m_workflows.rules WHERE household_id = $1 AND id = $2 FOR UPDATE")
        .bind(world.home)
        .bind(world.pantry.rule_id)
        .execute(guard.conn())
        .await
        .unwrap();
    let guard_pid = pid(guard.conn()).await;
    let worker = Worker::start(&world.f);
    wait_until_blocked(guard.conn(), guard_pid, 1).await;
    sqlx::query("SET LOCAL lock_timeout = '500ms'")
        .execute(guard.conn())
        .await
        .unwrap();
    let locked = sqlx::query(
        "SELECT 1 FROM m_workflows.runs WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(world.home)
    .bind(run)
    .execute(guard.conn())
    .await;
    assert!(
        locked.is_ok(),
        "the rule holder could not lock the run: {locked:?}"
    );
    guard.commit().await.unwrap();
    let finished = world.wait_job_terminal(job).await;
    worker.stop().await;
    assert_eq!(finished.state, "succeeded", "{finished:?}");
    assert_eq!(world.items(world.home, world.pantry.list).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approved_rule_adds_the_item_without_help() {
    let mut world = World::live().await;
    world.pantry.patch_stock("2").await;
    let items = wait_until("the approved rule adds the item", || async {
        let items = world.items(world.home, world.pantry.list).await;
        let runs = world.runs(world.home).await;
        let (run, _) = runs.first()?;
        let state = world.run_state(world.home, *run).await?;
        (!items.is_empty() && state.status == "succeeded").then_some(items)
    })
    .await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, LABEL);
    assert!(!items[0].checked);
    let runs = world.runs(world.home).await;
    assert_eq!(runs.len(), 1);
    let state = world.run_state(world.home, runs[0].0).await.unwrap();
    assert_eq!(state.status, "succeeded");
    assert!(!state.uncertain);
    assert_eq!(world.action_receipts(world.home).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replaced_attempt_never_reopens_a_finished_run() {
    let (world, run, job) = crossed().await;
    world.set_suspended(true).await;
    let trigger = "CREATE SEQUENCE m_workflows.test_update_seq; \
         GRANT USAGE, SELECT ON SEQUENCE m_workflows.test_update_seq TO PUBLIC; \
         CREATE FUNCTION m_workflows.test_hold_second_update() RETURNS trigger \
         LANGUAGE plpgsql AS $$ BEGIN \
           IF nextval('m_workflows.test_update_seq') = 2 THEN \
             PERFORM pg_advisory_xact_lock(hashtextextended('test/hold-second', 0)); \
           END IF; \
           RETURN NULL; \
         END $$; \
         CREATE TRIGGER test_hold_second_update BEFORE UPDATE ON m_workflows.runs \
         FOR EACH STATEMENT EXECUTE FUNCTION m_workflows.test_hold_second_update();";
    sqlx::raw_sql(sqlx::AssertSqlSafe(trigger))
        .execute(&world.admin)
        .await
        .unwrap();
    let mut hold_guard = begin_core(&world.f, world.home).await;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('test/hold-second', 0))")
        .execute(hold_guard.conn())
        .await
        .unwrap();
    let hold_pid = pid(hold_guard.conn()).await;
    let worker = Worker::start(&world.f);

    // Attempt A opens the run (update 1), gets a final refusal because the household
    // is suspended, and blocks entering its stopped outcome update (update 2).
    wait_until_blocked(hold_guard.conn(), hold_pid, 1).await;
    world.requeue_job(job).await;
    world.set_suspended(false).await;

    // Attempt B claims the job, adds the item, and records succeeded.
    let finished = world.wait_job_terminal(job).await;
    assert_eq!(finished.state, "succeeded", "{finished:?}");

    // Attempt A continues after A answers last.
    hold_guard.rollback().await.unwrap();
    wait_until("attempt A's lock wait ends", || async {
        let blocked: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_locks l \
             WHERE NOT l.granted AND $1 = ANY(pg_blocking_pids(l.pid))",
        )
        .bind(hold_pid)
        .fetch_one(&world.admin)
        .await
        .unwrap();
        (blocked == 0).then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let state = world.run_state(world.home, run).await.unwrap();
    assert_eq!(state.status, "succeeded");
    assert!(!state.uncertain);
    let items = world.items(world.home, world.pantry.list).await;
    assert_eq!(items.len(), 1);
    assert_eq!(world.action_receipts(world.home).await.len(), 1);
    worker.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stopped_retry_says_the_item_may_exist() {
    // A run stopped on its first attempt did not add anything.
    {
        let (mut world, run, job) = crossed().await;
        world.pantry.set_reader_grant(false).await;
        let worker = Worker::start(&world.f);
        let finished = world.wait_job_terminal(job).await;
        worker.stop().await;
        assert_eq!(finished.state, "dead");
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "stopped");
        assert!(!state.uncertain);
        assert!(world.items(world.home, world.pantry.list).await.is_empty());
    }
    // The item committed, the acknowledgement was lost, access was revoked, and only
    // then did the job run again.
    {
        let (mut world, run, job) = crossed().await;
        let worker = world.commit_then_lose_ack(job, run).await;
        assert_eq!(world.items(world.home, world.pantry.list).await.len(), 1);
        world.pantry.set_reader_grant(false).await;
        let trigger = "CREATE FUNCTION m_workflows.test_hold_stopped() RETURNS trigger \
             LANGUAGE plpgsql AS $$ BEGIN \
               PERFORM pg_advisory_xact_lock(hashtextextended('test/hold-stopped', 0)); \
               RETURN NEW; \
             END $$; \
             CREATE TRIGGER test_hold_stopped BEFORE UPDATE ON m_workflows.runs \
             FOR EACH ROW WHEN (NEW.status = 'stopped') \
             EXECUTE FUNCTION m_workflows.test_hold_stopped();";
        sqlx::raw_sql(sqlx::AssertSqlSafe(trigger))
            .execute(&world.admin)
            .await
            .unwrap();
        let mut hold_guard = begin_core(&world.f, world.home).await;
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('test/hold-stopped', 0))")
            .execute(hold_guard.conn())
            .await
            .unwrap();
        let hold_pid = pid(hold_guard.conn()).await;
        world.requeue_job(job).await;
        wait_until_blocked(hold_guard.conn(), hold_pid, 1).await;
        let during = world.run_state(world.home, run).await.unwrap();
        assert_eq!(during.status, "running");
        assert!(
            during.uncertain,
            "the run is uncertain while the second attempt is in progress"
        );
        hold_guard.rollback().await.unwrap();
        let finished = world.wait_job_terminal(job).await;
        assert_eq!(finished.state, "dead");
        assert_eq!(finished.error_code.as_deref(), Some("stopped"));
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "stopped");
        assert!(state.uncertain, "the item may already be on the list");
        let items = world.items(world.home, world.pantry.list).await;
        assert_eq!(items.len(), 1);
        assert_eq!(world.action_receipts(world.home).await.len(), 1);
        worker.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revocation_before_claim_stops_and_stays_stopped() {
    for how in ["grant", "member", "list", "tasks", "tables"] {
        let (mut world, run, job) = crossed().await;
        match how {
            "grant" => world.pantry.set_reader_grant(false).await,
            "member" => {
                Accounts::new(world.f.db().clone())
                    .remove_member(
                        world.home,
                        world.pantry.owner.account_id().unwrap(),
                        world.pantry.member.account_id().unwrap(),
                    )
                    .await
                    .unwrap();
            }
            "list" => {
                let deleted = world.f.rest(
                    &world.token,
                    "DELETE",
                    &format!("/api/tasks/v1/lists/{}?revision=0", world.pantry.list),
                    None,
                );
                assert_eq!(deleted.status, 200, "{}", deleted.text);
            }
            "tasks" => world.choose_module("tasks", false).await,
            "tables" => world.choose_module("tables", false).await,
            other => panic!("unknown revocation {other}"),
        }
        let worker = Worker::start(&world.f);
        let finished = world.wait_job_terminal(job).await;
        assert_eq!(finished.state, "dead", "{how}");
        let state = world.run_state(world.home, run).await.unwrap();
        assert_eq!(state.status, "stopped", "{how}");
        assert!(!state.uncertain, "{how}");
        assert!(
            world.items(world.home, world.pantry.list).await.is_empty(),
            "{how}"
        );
        if how == "grant" {
            world.pantry.set_reader_grant(true).await;
            world.requeue_job(job).await;
            let again = world.wait_job_terminal(job).await;
            assert_eq!(again.state, "dead", "a stopped run stays stopped");
            let state = world.run_state(world.home, run).await.unwrap();
            assert_eq!(state.status, "stopped");
            assert!(world.items(world.home, world.pantry.list).await.is_empty());
        }
        worker.stop().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn transient_failure_retries_with_the_same_key_then_gives_up() {
    let (mut world, run, job) = crossed().await;
    let key = world.execution_key(job).await;
    install_item_faults(&world.admin, 2).await;
    let worker = Worker::start(&world.f);
    let finished = world.drive_retries(job).await;
    assert_eq!(finished.state, "succeeded", "{finished:?}");
    assert_eq!(finished.attempt, 3);
    assert_eq!(finished.max_attempts, 5);
    let state = world.run_state(world.home, run).await.unwrap();
    assert_eq!(state.status, "succeeded");
    assert!(!state.uncertain);
    let items = world.items(world.home, world.pantry.list).await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, LABEL);
    let receipts = world.action_receipts(world.home).await;
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].execution_key, key);
    assert_eq!(receipts[0].item_id, items[0].id);
    assert_eq!(world.execution_key(job).await, key);
    assert_eq!(world.execution_count(world.home).await, 1);
    assert_opaque(&finished, LABEL, world.pantry.list, &["3", "2", "1"]);

    // A fault that never recovers is bounded to the five attempts.
    world.pantry.patch_stock("3").await;
    world.pantry.patch_stock("2").await;
    let receipts = world.pantry.receipts().await;
    let next = *receipts
        .iter()
        .max_by_key(|receipt| receipt.revision)
        .unwrap();
    world.deliver(&world.pantry, &next).await.unwrap();
    let run2 = world
        .runs(world.home)
        .await
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| *id != run)
        .unwrap();
    let job2 = world.job_for_run(world.home, run2).await;
    let key2 = world.execution_key(job2).await;
    install_item_faults(&world.admin, 999_999).await;
    let finished2 = world.drive_retries(job2).await;
    assert_eq!(finished2.state, "dead");
    assert_eq!(finished2.attempt, 5);
    assert_eq!(finished2.max_attempts, 5);
    assert_eq!(finished2.error_code.as_deref(), Some("unavailable"));
    assert_eq!(item_fault_calls(&world.admin).await, 5);
    assert_eq!(world.execution_key(job2).await, key2);
    assert_ne!(key2, key);
    let state2 = world.run_state(world.home, run2).await.unwrap();
    assert_eq!(state2.status, "failed");
    assert!(state2.uncertain);
    assert_eq!(world.items(world.home, world.pantry.list).await.len(), 1);
    assert_eq!(world.action_receipts(world.home).await.len(), 1);
    assert_opaque(&finished2, LABEL, world.pantry.list, &["3", "2", "1"]);
    worker.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario proves isolation in both directions"
)]
async fn household_isolation() {
    let mut world = World::new().await;
    world.pantry.patch_stock("2").await;
    let home_receipt = one_receipt(&world).await;
    world.deliver(&world.pantry, &home_receipt).await.unwrap();
    let home_run = world.runs(world.home).await[0].0;
    let home_job = world.job_for_run(world.home, home_run).await;

    let other_owner_account = world.f.stranger().await;
    let other_member_account = world.f.stranger().await;
    sqlx::query(
        "UPDATE core.memberships SET role = 'owner' WHERE household_id = $1 AND account_id = $2",
    )
    .bind(world.other)
    .bind(other_owner_account)
    .execute(&world.admin)
    .await
    .unwrap();
    let other_owner = principal(other_owner_account, world.other, &[]);
    let other_member = principal(other_member_account, world.other, &["tasks:write"]);
    let other_list = Uuid::now_v7();
    let mut tx = begin_core(&world.f, world.other).await;
    sqlx::query("INSERT INTO m_tasks.lists (household_id, id, name) VALUES ($1, $2, 'Other')")
        .bind(world.other)
        .bind(other_list)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let other_list_global = GlobalId::from_parts("tasks", "list", other_list).unwrap();
    let mut other_pantry = world
        .seed_pantry_for(
            world.other,
            &other_owner,
            &other_member,
            other_list,
            other_list_global,
            world.pantry.rule_id,
            world.pantry.binding,
            1,
            "Other pantry rice",
        )
        .await;
    other_pantry.patch_stock("2").await;
    let other_receipt = other_pantry.receipts().await.remove(0);
    world.deliver(&other_pantry, &other_receipt).await.unwrap();
    let other_run = world.runs(world.other).await[0].0;
    let other_job = world.job_for_run(world.other, other_run).await;
    assert_ne!(home_run, other_run);

    let foreign_in_other = world.insert_foreign_job(world.other, home_run).await;
    let foreign_in_home = world.insert_foreign_job(world.home, other_run).await;

    let worker = Worker::start(&world.f);
    assert_eq!(world.wait_job_terminal(home_job).await.state, "succeeded");
    assert_eq!(world.wait_job_terminal(other_job).await.state, "succeeded");
    let dead_other = world.wait_job_terminal(foreign_in_other).await;
    let dead_home = world.wait_job_terminal(foreign_in_home).await;
    assert_eq!(dead_other.state, "dead");
    assert_eq!(dead_home.state, "dead");
    worker.stop().await;

    let home_items = world.items(world.home, world.pantry.list).await;
    assert_eq!(home_items.len(), 1);
    assert_eq!(home_items[0].label, LABEL);
    let other_items = world.items(world.other, other_list).await;
    assert_eq!(other_items.len(), 1);
    assert_eq!(other_items[0].label, "Other pantry rice");
    assert_eq!(
        world.action_receipts(world.home).await[0].list_id,
        world.pantry.list
    );
    assert_eq!(
        world.action_receipts(world.other).await[0].list_id,
        other_list
    );
    assert_eq!(world.execution_count(world.home).await, 1);
    assert_eq!(world.execution_count(world.other).await, 1);
    assert_eq!(world.runs(world.home).await.len(), 1);
    assert_eq!(world.runs(world.other).await.len(), 1);
    assert_eq!(world.runs(world.home).await[0].0, home_run);
    assert_eq!(world.runs(world.other).await[0].0, other_run);
    assert_eq!(
        world.run_state(world.home, home_run).await.unwrap().status,
        "succeeded"
    );
    assert_eq!(
        world
            .run_state(world.other, other_run)
            .await
            .unwrap()
            .status,
        "succeeded"
    );
    assert_eq!(
        world
            .run_state(world.other, home_run)
            .await
            .map(|state| state.status),
        None,
        "another household's run is invisible"
    );
    assert_eq!(
        world
            .run_state(world.home, other_run)
            .await
            .map(|state| state.status),
        None,
        "another household's run is invisible"
    );
    assert_opaque(&dead_other, LABEL, world.pantry.list, &["3", "2"]);
    assert_opaque(&dead_home, "Other pantry rice", other_list, &["3", "2"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn job_payload_and_error_code_carry_no_private_values() {
    let mut world = World::with_values("9372", "9371", "Secret pantry label 42").await;
    world.pantry.patch_stock("9370").await;
    let receipt = one_receipt(&world).await;
    world.deliver(&world.pantry, &receipt).await.unwrap();
    let run = world.runs(world.home).await[0].0;
    let job = world.job_for_run(world.home, run).await;
    let created = world.job(job).await;
    assert_opaque(
        &created,
        "Secret pantry label 42",
        world.pantry.list,
        &["9372", "9371", "9370"],
    );
    world.pantry.update_rule(1, false).await;
    let worker = Worker::start(&world.f);
    let finished = world.wait_job_terminal(job).await;
    worker.stop().await;
    assert_eq!(finished.state, "dead");
    assert_opaque(
        &finished,
        "Secret pantry label 42",
        world.pantry.list,
        &["9372", "9371", "9370"],
    );
    assert!(world.items(world.home, world.pantry.list).await.is_empty());
}

impl World {
    pub(crate) async fn runs(&self, household: HouseholdId) -> Vec<(Uuid, i64)> {
        let scope = TxScope::for_job(household, "workflows.test");
        let mut tx = fixture::begin_module(&self.db, "workflows", &scope).await;
        let rows: Vec<(Uuid, i64)> = sqlx::query_as(
            "SELECT id, revision FROM m_workflows.runs WHERE household_id = $1 ORDER BY id",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        rows
    }

    pub(crate) async fn run_state(&self, household: HouseholdId, run_id: Uuid) -> Option<RunState> {
        let scope = TxScope::for_job(household, "workflows.test");
        let mut tx = fixture::begin_module(&self.db, "workflows", &scope).await;
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT status, uncertain FROM m_workflows.runs WHERE household_id = $1 AND id = $2",
        )
        .bind(household)
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        row.map(|(status, uncertain)| RunState { status, uncertain })
    }

    pub(crate) async fn job_for_run(&self, household: HouseholdId, run_id: Uuid) -> Uuid {
        sqlx::query_scalar(
            "SELECT id FROM core.jobs WHERE household_id = $1 AND kind = $2 \
             AND payload->>'run_id' = $3 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(household)
        .bind(PURCHASE)
        .bind(run_id.to_string())
        .fetch_one(&self.admin)
        .await
        .unwrap()
    }

    pub(crate) async fn job(&self, id: Uuid) -> Job {
        let row: (String, Option<String>, i32, i32, String, Option<String>) = sqlx::query_as(
            "SELECT state::text, error_code, attempt, max_attempts, payload::text, \
                    dedup_key FROM core.jobs WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.admin)
        .await
        .unwrap();
        Job {
            state: row.0,
            error_code: row.1,
            attempt: row.2,
            max_attempts: row.3,
            payload: row.4,
            dedup_key: row.5,
        }
    }

    pub(crate) async fn wait_job_terminal(&self, id: Uuid) -> Job {
        wait_until("job reaches a final state", || async {
            let job = self.job(id).await;
            matches!(job.state.as_str(), "succeeded" | "dead" | "cancelled").then_some(job)
        })
        .await
    }

    /// Retries a scheduled job without waiting for its exponential backoff.
    pub(crate) async fn drive_retries(&self, id: Uuid) -> Job {
        let deadline = tokio::time::Instant::now() + PATIENCE;
        loop {
            let job = self.job(id).await;
            if matches!(job.state.as_str(), "succeeded" | "dead" | "cancelled") {
                return job;
            }
            if job.state == "scheduled" {
                sqlx::query(
                    "UPDATE core.jobs SET run_at = now(), updated_at = now() \
                     WHERE id = $1 AND state = 'scheduled'",
                )
                .bind(id)
                .execute(&self.admin)
                .await
                .unwrap();
                sqlx::query("SELECT pg_notify('core_jobs', $1)")
                    .bind(QUEUE)
                    .execute(&self.admin)
                    .await
                    .unwrap();
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "job did not finish: {job:?}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub(crate) async fn choose_module(&self, module: &str, enabled: bool) {
        fixture::choose(&self.f, self.pantry.household, module, enabled).await;
    }

    pub(crate) async fn set_suspended(&self, suspended: bool) {
        if suspended {
            sqlx::query(
                "INSERT INTO core.household_settings (household_id, suspended_at) \
                 VALUES ($1, now()) \
                 ON CONFLICT (household_id) DO UPDATE SET suspended_at = now()",
            )
            .bind(self.home)
            .execute(&self.admin)
            .await
            .unwrap();
        } else {
            sqlx::query(
                "UPDATE core.household_settings SET suspended_at = NULL \
                 WHERE household_id = $1",
            )
            .bind(self.home)
            .execute(&self.admin)
            .await
            .unwrap();
        }
    }

    pub(crate) async fn park_job(&self, id: Uuid) {
        let changed = sqlx::query(
            "UPDATE core.jobs SET state = 'scheduled', run_at = now() + interval '1 hour', \
                    claim_token = NULL, lease_expires_at = NULL, updated_at = now() \
             WHERE id = $1",
        )
        .bind(id)
        .execute(&self.admin)
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(changed, 1);
    }

    pub(crate) async fn requeue_job(&self, id: Uuid) {
        let changed = sqlx::query(
            "UPDATE core.jobs SET state = 'pending', run_at = now(), claim_token = NULL, \
                    lease_expires_at = NULL, finished_at = NULL, error_code = NULL, \
                    updated_at = now() WHERE id = $1",
        )
        .bind(id)
        .execute(&self.admin)
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(changed, 1);
        sqlx::query("SELECT pg_notify('core_jobs', $1)")
            .bind(QUEUE)
            .execute(&self.admin)
            .await
            .unwrap();
    }

    pub(crate) async fn execution_key(&self, job: Uuid) -> String {
        sqlx::query_scalar(
            "SELECT execution_key::text FROM core.record_executions WHERE job_id = $1",
        )
        .bind(job)
        .fetch_one(&self.admin)
        .await
        .unwrap()
    }

    pub(crate) async fn execution_count(&self, household: HouseholdId) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM core.record_executions WHERE household_id = $1")
            .bind(household)
            .fetch_one(&self.admin)
            .await
            .unwrap()
    }

    pub(crate) async fn items(&self, household: HouseholdId, list: Uuid) -> Vec<Item> {
        let scope = TxScope::for_job(household, "test");
        let mut tx = fixture::begin_core(&self.db, &scope).await;
        let rows: Vec<(Uuid, String, bool)> = sqlx::query_as(
            "SELECT id, label, checked FROM m_tasks.shopping_items \
             WHERE household_id = $1 AND list_id = $2 AND deleted_at IS NULL ORDER BY id",
        )
        .bind(household)
        .bind(list)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        rows.into_iter()
            .map(|(id, label, checked)| Item { id, label, checked })
            .collect()
    }

    pub(crate) async fn action_receipts(&self, household: HouseholdId) -> Vec<ReceiptRow> {
        let scope = TxScope::for_job(household, "test");
        let mut tx = fixture::begin_core(&self.db, &scope).await;
        let rows: Vec<(String, Uuid, Uuid)> = sqlx::query_as(
            "SELECT execution_key, item_id, list_id FROM m_tasks.action_receipts \
             WHERE household_id = $1 ORDER BY execution_key",
        )
        .bind(household)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.rollback().await.unwrap();
        rows.into_iter()
            .map(|(execution_key, item_id, list_id)| ReceiptRow {
                execution_key,
                item_id,
                list_id,
            })
            .collect()
    }

    pub(crate) async fn insert_foreign_job(&self, household: HouseholdId, run_id: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        let payload = json!({"run_id": run_id.to_string()});
        sqlx::query(
            "INSERT INTO core.jobs \
               (id, household_id, queue, kind, module, payload, state, run_at, max_attempts) \
             VALUES ($1, $2, 'default', $3, 'workflows', $4, 'pending', now(), 5)",
        )
        .bind(id)
        .bind(household)
        .bind(PURCHASE)
        .bind(payload)
        .execute(&self.admin)
        .await
        .unwrap();
        id
    }

    /// Commits the shopping item, then loses the worker's acknowledgement while the
    /// handler is recording its answer. The job is parked and the run stays `running`.
    pub(crate) async fn commit_then_lose_ack(&self, job: Uuid, run_id: Uuid) -> Worker {
        let key = self.execution_key(job).await;
        let scope = TxScope::for_job(self.home, "test");
        let mut target_guard = fixture::begin_core(&self.db, &scope).await;
        sqlx::query(
            "SELECT pg_advisory_xact_lock( \
               hashtextextended('tasks/action/' || $1::text || ':' || $2, 0))",
        )
        .bind(self.home)
        .bind(&key)
        .execute(target_guard.conn())
        .await
        .unwrap();
        let target_pid = pid(target_guard.conn()).await;
        let worker = Worker::start(&self.f);
        wait_until_blocked(target_guard.conn(), target_pid, 1).await;
        wait_until("the run is running before the action commits", || async {
            self.run_state(self.home, run_id)
                .await
                .is_some_and(|state| state.status == "running")
                .then_some(())
        })
        .await;

        let scope = TxScope::for_job(self.home, "workflows.test");
        let mut run_guard = fixture::begin_module(&self.db, "workflows", &scope).await;
        let locked = sqlx::query(
            "SELECT 1 FROM m_workflows.runs WHERE household_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(self.home)
        .bind(run_id)
        .execute(run_guard.conn())
        .await
        .unwrap()
        .rows_affected();
        assert_eq!(locked, 1);
        let run_guard_pid = pid(run_guard.conn()).await;
        target_guard.commit().await.unwrap();
        let blocked = wait_until_blocked(run_guard.conn(), run_guard_pid, 1).await;
        assert_eq!(blocked.len(), 1);

        self.park_job(job).await;
        sqlx::query("SELECT pg_terminate_backend($1)")
            .bind(blocked[0])
            .execute(&self.admin)
            .await
            .unwrap();
        wait_until("the blocked handler connection ends", || async {
            let alive: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE pid = $1)")
                    .bind(blocked[0])
                    .fetch_one(&self.admin)
                    .await
                    .unwrap();
            (!alive).then_some(())
        })
        .await;
        run_guard.rollback().await.unwrap();
        worker
    }
}

pub(crate) async fn install_item_faults(admin: &PgPool, failures: i64) {
    let sql = format!(
        "DROP TRIGGER IF EXISTS test_fail_item ON m_tasks.shopping_items; \
         DROP FUNCTION IF EXISTS m_tasks.test_fail_item(); \
         DROP SEQUENCE IF EXISTS m_tasks.test_fail_seq; \
         CREATE SEQUENCE m_tasks.test_fail_seq; \
         GRANT USAGE, SELECT ON SEQUENCE m_tasks.test_fail_seq TO PUBLIC; \
         CREATE FUNCTION m_tasks.test_fail_item() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
           IF nextval('m_tasks.test_fail_seq') <= {failures} THEN \
             RAISE EXCEPTION 'test item insert failure'; \
           END IF; \
           RETURN NEW; \
         END $$; \
         CREATE TRIGGER test_fail_item BEFORE INSERT ON m_tasks.shopping_items \
         FOR EACH ROW EXECUTE FUNCTION m_tasks.test_fail_item();"
    );
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(admin)
        .await
        .unwrap();
}

pub(crate) async fn item_fault_calls(admin: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT last_value FROM m_tasks.test_fail_seq")
        .fetch_one(admin)
        .await
        .unwrap()
}

pub(crate) fn assert_opaque(job: &Job, label: &str, list: Uuid, cells: &[&str]) {
    let payload: Value = serde_json::from_str(&job.payload).unwrap();
    let object = payload.as_object().unwrap();
    assert_eq!(object.len(), 1, "unexpected payload fields: {payload}");
    let run_id = object.get("run_id").and_then(Value::as_str).unwrap();
    run_id.parse::<Uuid>().unwrap();
    let list = list.to_string();
    let code = job.error_code.as_deref().unwrap_or_default();
    for secret in [label, list.as_str()] {
        assert!(
            !job.payload.contains(secret),
            "job payload leaked {secret}: {}",
            job.payload
        );
        assert!(
            !code.contains(secret),
            "job error code leaked {secret}: {code}"
        );
    }
    for cell in cells {
        assert!(!code.contains(cell), "job error code leaked {cell}: {code}");
        assert_ne!(run_id, *cell);
    }
}

pub(crate) struct Worker {
    stop: Option<oneshot::Sender<()>>,
    task: tokio::task::JoinHandle<Result<(), stube::worker::WorkerError>>,
}

impl Worker {
    pub(crate) fn start(f: &Fixture) -> Self {
        let modules: Vec<Box<dyn Module>> = vec![
            Box::new(stube_tables::Tables::default()),
            Box::new(stube_tasks::Tasks::default()),
            Box::new(Workflows::default()),
        ];
        let env = f.env();
        let sources = inprocess::sources(&env, f.dir());
        let loaded = stube::server::load(&sources, modules).unwrap();
        let worker = stube::worker::Worker {
            queues: vec![QUEUE.into()],
            concurrency: None,
        };
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(async move {
            stube::worker::serve(loaded, &worker, async move {
                let _ = stopped.await;
            })
            .await
        });
        Self {
            stop: Some(stop),
            task,
        }
    }

    pub(crate) async fn stop(mut self) {
        let _ = self.stop.take().unwrap().send(());
        let ended = tokio::time::timeout(PATIENCE, self.task).await;
        assert!(ended.is_ok(), "worker did not stop");
        ended.unwrap().unwrap().unwrap();
    }
}
