//! Shared live-worker, fault and delivery helpers for the Workflow test targets.

#![expect(dead_code, reason = "shared by several integration test targets")]

use stube_sdk::db::sqlx::{self, AssertSqlSafe, PgPool};
use stube_sdk::{HouseholdId, Module};
use stube_workflows::Workflows;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::fixture::{PATIENCE, wait_until};
use crate::inprocess;
use crate::parity::Fixture;

pub(crate) const QUEUE: &str = "default";

/// One real job worker on the shared database, used to control when jobs may run.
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
    sqlx::raw_sql(AssertSqlSafe(sql))
        .execute(admin)
        .await
        .unwrap();
}

pub(crate) async fn clear_item_faults(admin: &PgPool) {
    let sql = "DROP TRIGGER IF EXISTS test_fail_item ON m_tasks.shopping_items; \
         DROP FUNCTION IF EXISTS m_tasks.test_fail_item(); \
         DROP SEQUENCE IF EXISTS m_tasks.test_fail_seq;";
    sqlx::raw_sql(AssertSqlSafe(sql))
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

/// Retries a scheduled job without waiting for its exponential backoff until it ends.
pub(crate) async fn drive_retries(admin: &PgPool, queue: &str, id: Uuid) {
    loop {
        let state: String = sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(admin)
            .await
            .unwrap();
        if matches!(state.as_str(), "succeeded" | "dead" | "cancelled") {
            return;
        }
        if state == "scheduled" {
            sqlx::query(
                "UPDATE core.jobs SET run_at = now(), updated_at = now() \
                 WHERE id = $1 AND state = 'scheduled'",
            )
            .bind(id)
            .execute(admin)
            .await
            .unwrap();
            sqlx::query("SELECT pg_notify('core_jobs', $1)")
                .bind(queue)
                .execute(admin)
                .await
                .unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

pub(crate) async fn wait_events_delivered(f: &Fixture, household: HouseholdId) {
    wait_until("workflows event delivery", || async {
        let admin = f.admin_pool().await;
        let done: bool = sqlx::query_scalar(
            "SELECT NOT EXISTS (SELECT 1 FROM core.events \
               WHERE household_id = $1 AND position IS NULL) \
             AND coalesce((SELECT scanned FROM core.event_subscriptions \
               WHERE subscriber = 'workflows.pantry'), 0) \
               >= (SELECT coalesce(max(position), 0) FROM core.events) \
             AND coalesce((SELECT l.position >= l.target FROM core.event_lanes l \
               WHERE l.subscriber = 'workflows.pantry' AND l.household_id = $1), true)",
        )
        .bind(household)
        .fetch_one(&admin)
        .await
        .unwrap();
        admin.close().await;
        done.then_some(())
    })
    .await;
}
