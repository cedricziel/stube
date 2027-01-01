//! An attempt from before a retry cannot write its outcome onto the run.

use super::retry_support::*;
use super::*;
use crate::fixture::{begin, pid, wait_until_blocked};
use std::sync::Arc;
use std::time::Duration;
use stube_sdk::actions::{ActionDispatcher, ActionError};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{JobControl, JobCtx, JobError, JobId, JobKind, JobOutcome};
use stube_sdk::{BoxFuture, HouseholdTx};
use tokio::sync::Notify;

struct IdleControl;

impl JobControl for IdleControl {
    fn cancelled(&self) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }

    fn complete_in<'a>(&'a self, _: &'a mut HouseholdTx) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

struct HoldAction {
    entered: Arc<Notify>,
    release: Arc<Notify>,
}

impl ActionDispatcher for HoldAction {
    fn dispatch(&self) -> BoxFuture<'_, Result<(), ActionError>> {
        Box::pin(async move {
            self.entered.notify_one();
            self.release.notified().await;
            Err(ActionError::Stopped)
        })
    }
}

fn purchase_handler(w: &World) -> Arc<dyn stube_sdk::jobs::JobHandler> {
    let contributions =
        stube::server::contributions_for(vec![Box::new(w.workflows_instance.clone())]).unwrap();
    contributions
        .get::<JobKind>()
        .find(|(owner, kind)| *owner == "workflows" && kind.kind == "workflows.purchase")
        .unwrap()
        .1
        .handler
        .clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn stale_attempt_cannot_end_a_retried_run() {
    let w = World::new().await;
    let mut row = w.row;
    let label = "Stale attempt item";
    let rule = history_support::active_rule(&w, &w.user, &w.table, &row, label);
    assert_eq!(w.table.patch(&mut row, "5").await, 2);
    assert_eq!(w.table.patch(&mut row, "2").await, 3);
    let run = wait_runs(&w, rule, 1).await[0].0;
    let job = job_id_for_run(&w, run).await.unwrap();
    let key = execution_key(&w, job).await;
    assert_eq!(run_job_id(&w, run).await, Some(job));

    // The old Job ended without an outcome while its handler is still about to answer.
    let admin = w.f.admin_pool().await;
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', error_code = 'unavailable', attempt = 5, \
                finished_at = now(), claim_token = NULL, lease_expires_at = NULL, \
                updated_at = now() WHERE id = $1",
    )
    .bind(job)
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;

    // Run the old attempt directly, with a dispatcher that pauses it in the action so no
    // worker heartbeat can abort it while the run is retried.
    let entered = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let job_id = JobId::from_uuid(job).unwrap();
    let dispatcher = Arc::new(HoldAction {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    });
    let ctx = JobCtx::new(
        job_id,
        "workflows.purchase",
        Some(w.f.home),
        1,
        Arc::new(IdleControl),
    )
    .with_automation_parent(Some(Uuid::now_v7()))
    .with_action_dispatcher(dispatcher);
    let handler = purchase_handler(&w);
    let payload = json!({"run_id": run.to_string()}).to_string();
    let old_attempt = tokio::spawn(async move { handler.run(ctx, payload).await });
    tokio::time::timeout(Duration::from_secs(20), entered.notified())
        .await
        .unwrap();

    let retried = retry_rest(&w, &w.user, run, None);
    assert_status(&retried, 200);
    visible(&retried.body, run, rule, "pending", None, true, false);
    assert_eq!(run_retries(&w, run).await, 1);

    release.notify_one();
    let old_outcome = tokio::time::timeout(Duration::from_secs(20), old_attempt)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(old_outcome, JobOutcome::Permanent { .. }),
        "{old_outcome:?}"
    );
    let after_old = run_json(&w, run).await;
    assert_eq!(after_old["status"], "pending", "{after_old}");
    assert_eq!(after_old["uncertain"], true, "{after_old}");
    assert_eq!(after_old["retries"], 1, "{after_old}");
    assert_eq!(run_job_id(&w, run).await, Some(job));

    // The new attempt opens the run, keeps its uncertainty mark, and waits in the action.
    let mut guard_action = begin(&w.f, w.f.home).await;
    sqlx::query(
        "SELECT pg_advisory_xact_lock( \
           hashtextextended('tasks/action/' || $1::text || ':' || $2, 0))",
    )
    .bind(w.f.home)
    .bind(&key)
    .execute(guard_action.conn())
    .await
    .unwrap();
    let action_pid = pid(guard_action.conn()).await;
    let worker = Worker::start(&w.f);
    wait_until_blocked(guard_action.conn(), action_pid, 1).await;
    let admin = w.f.admin_pool().await;
    let (status, uncertain, attempts): (String, bool, i32) = sqlx::query_as(
        "SELECT status, uncertain, retries FROM m_workflows.runs \
         WHERE household_id = $1 AND id = $2",
    )
    .bind(w.f.home)
    .bind(run)
    .fetch_one(&admin)
    .await
    .unwrap();
    admin.close().await;
    assert_eq!((status.as_str(), uncertain, attempts), ("running", true, 1));

    guard_action.rollback().await.unwrap();
    let finished = tokio::time::timeout(Duration::from_secs(20), w.wait_job_terminal(run))
        .await
        .unwrap();
    worker.stop().await;
    assert_eq!(finished.0, "succeeded", "{finished:?}");
    assert_eq!(run_job_id(&w, run).await, Some(job));
    assert_eq!(execution_key(&w, job).await, key);
    assert_eq!(run_retries(&w, run).await, 1);
    assert_eq!(item_labels(&w).await, vec![label.to_owned()]);
    assert_eq!(receipt_keys(&w).await, vec![key]);
    let detail = history_support::get_run_rest(&w, &w.user, run);
    assert_status(&detail, 200);
    visible(&detail.body, run, rule, "succeeded", None, false, false);
}
