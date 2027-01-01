//! Consent ends and Job state reporting for repeat execution (household-workflows D10).

use stube_identity::accounts::Accounts;
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::db::sqlx::{self, PgPool};
use stube_sdk::jobs::{ExecutionState, JobError, JobId, Jobs as _};
use stube_sdk::records::Records as _;
use stube_sdk::{HouseholdId, TxScope};

use super::repeat_support::{CONSUMER, executions_json, job_json, repeat, set_state, states};
use super::setup::{Case, service};
use crate::fixture::{begin, begin_core, choose, pid, wait_until_blocked};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(
    clippy::too_many_lines,
    reason = "one scenario covers every way consent ends plus the approval lock race"
)]
async fn repeat_refuses_ended_consent() {
    let scenarios = [
        "binding",
        "generation",
        "member",
        "grant",
        "module",
        "rule",
        "action",
        "consumer",
    ];
    for how in scenarios {
        let case = Case::without_worker().await;
        let admin = case.f.admin_pool().await;
        let job = case.enqueue("{}").await;
        let mut tx = begin(&case.f, case.f.home).await;
        service().cancel(&mut tx, job).await.unwrap();
        tx.commit().await.unwrap();
        let before_job = job_json(&admin, job).await;
        let before_executions = executions_json(&admin, case.f.home).await;

        let account = case.member.account_id().unwrap();
        match how {
            "binding" => {
                case.records
                    .disable_comparison(&case.member, case.binding, 1, CONSUMER)
                    .await
                    .unwrap();
            }
            "generation" => {
                case.records
                    .bind_comparison(&case.member, &case.source, case.binding, 2, CONSUMER)
                    .await
                    .unwrap();
            }
            "member" => {
                Accounts::new(case.f.db().clone())
                    .remove_member(case.f.home, case.owner.account_id().unwrap(), account)
                    .await
                    .unwrap();
            }
            "grant" => {
                case.records
                    .grant(
                        &case.owner,
                        None,
                        case.source.collection.uuid(),
                        case.table_revision,
                        account,
                        None,
                    )
                    .await
                    .unwrap();
            }
            "module" => choose(&case.f, case.f.home, "pantry", false).await,
            "rule" => {
                sqlx::query(
                    "UPDATE core.record_approvals SET rule = rule || '-changed' \
                     WHERE household_id = $1 AND binding_id = $2",
                )
                .bind(case.f.home)
                .bind(case.binding)
                .execute(&admin)
                .await
                .unwrap();
            }
            "action" => {
                sqlx::query(
                    "UPDATE core.record_approvals SET action = action || '-changed' \
                     WHERE household_id = $1 AND binding_id = $2",
                )
                .bind(case.f.home)
                .bind(case.binding)
                .execute(&admin)
                .await
                .unwrap();
            }
            "consumer" => {
                sqlx::query(
                    "UPDATE core.record_approvals SET consumer = 'other.stock' \
                     WHERE household_id = $1 AND binding_id = $2",
                )
                .bind(case.f.home)
                .bind(case.binding)
                .execute(&admin)
                .await
                .unwrap();
            }
            other => panic!("unknown consent end {other}"),
        }

        let expected = if how == "module" {
            Err(JobError::ModuleDisabled)
        } else {
            Err(JobError::Forbidden)
        };
        assert_eq!(repeat(&case, job).await, expected, "{how}");
        assert_eq!(
            job_json(&admin, job).await,
            before_job,
            "{how} changed the job"
        );
        assert_eq!(
            executions_json(&admin, case.f.home).await,
            before_executions,
            "{how} changed executions"
        );
    }

    // Revocation while repeat waits for the approval lock is seen, not raced past.
    let case = Case::without_worker().await;
    let admin = case.f.admin_pool().await;
    let job = case.enqueue("{}").await;
    let mut tx = begin(&case.f, case.f.home).await;
    service().cancel(&mut tx, job).await.unwrap();
    tx.commit().await.unwrap();
    let before_job = job_json(&admin, job).await;
    let before_executions = executions_json(&admin, case.f.home).await;

    let mut blocker = begin(&case.f, case.f.home).await;
    sqlx::query(
        "SELECT 1 FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 FOR UPDATE",
    )
    .bind(case.f.home)
    .bind(case.binding)
    .execute(blocker.conn())
    .await
    .unwrap();
    let blocker_pid = pid(blocker.conn()).await;
    let (db, home, binding) = (case.f.db().clone(), case.f.home, case.binding);
    let scope = TxScope::for_job(home, "test");
    let pending = tokio::spawn(async move {
        let mut tx = begin_core(&db, &scope).await;
        let result = service().repeat_execution(&mut tx, job).await;
        if result.is_ok() {
            tx.commit().await.unwrap();
        } else {
            tx.rollback().await.unwrap();
        }
        result
    });
    wait_until_blocked(blocker.conn(), blocker_pid, 1).await;
    sqlx::query("DELETE FROM core.record_approvals WHERE household_id = $1 AND binding_id = $2")
        .bind(home)
        .bind(binding)
        .execute(blocker.conn())
        .await
        .unwrap();
    blocker.commit().await.unwrap();
    assert_eq!(pending.await.unwrap(), Err(JobError::Forbidden));
    assert_eq!(job_json(&admin, job).await, before_job);
    assert_eq!(
        executions_json(&admin, case.f.home).await,
        before_executions
    );
}

async fn insert_execution_job(
    admin: &PgPool,
    source_job: JobId,
    source_household: HouseholdId,
    household: HouseholdId,
    module: &str,
    fresh_rule: bool,
) -> JobId {
    let job = JobId::new();
    sqlx::query(
        "INSERT INTO core.jobs \
           (id, household_id, queue, kind, module, payload, state, max_attempts, run_at) \
         VALUES ($1, $2, 'pantry', 'pantry.purchase', $3, '{}', 'pending', 10, now())",
    )
    .bind(job)
    .bind(household)
    .bind(module)
    .execute(admin)
    .await
    .unwrap();
    let rule = if fresh_rule {
        "e.rule || '-foreign'"
    } else {
        "e.rule"
    };
    let sql = format!(
        "INSERT INTO core.record_executions \
           (household_id, execution_key, binding_id, rule, generation, module, row_id, \
            revision, action, event_id, approval_id, job_id) \
         SELECT $1, gen_random_uuid(), e.binding_id, {rule}, e.generation, e.module, \
                e.row_id, e.revision, e.action, e.event_id, e.approval_id, $2 \
           FROM core.record_executions e \
          WHERE e.household_id = $3 AND e.job_id = $4"
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(household)
        .bind(job)
        .bind(source_household)
        .bind(source_job)
        .execute(admin)
        .await
        .unwrap();
    job
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ended_job_is_reported() {
    let case = Case::without_worker().await;
    let admin = case.f.admin_pool().await;
    let job = case.enqueue("{}").await;
    let single = [job];

    assert_eq!(states(&case, &single).await, [ExecutionState::Waiting]);
    set_state(&admin, job, "pending").await;
    assert_eq!(states(&case, &single).await, [ExecutionState::Waiting]);
    set_state(&admin, job, "running").await;
    assert_eq!(states(&case, &single).await, [ExecutionState::Running]);
    for state in ["succeeded", "dead", "cancelled"] {
        set_state(&admin, job, state).await;
        assert_eq!(
            states(&case, &single).await,
            [ExecutionState::Ended],
            "{state}"
        );
    }

    let foreign_module =
        insert_execution_job(&admin, job, case.f.home, case.f.home, "tables", true).await;
    let other_household =
        insert_execution_job(&admin, job, case.f.home, case.f.other, "pantry", false).await;
    let ordinary = case.enqueue_ordinary(case.f.home).await;
    let group = [foreign_module, other_household, ordinary];
    assert_eq!(
        states(&case, &group).await,
        [
            ExecutionState::Ended,
            ExecutionState::Ended,
            ExecutionState::Ended
        ]
    );
    for wrong in group {
        assert_eq!(repeat(&case, wrong).await, Err(JobError::NotFound));
    }

    sqlx::query("DELETE FROM core.jobs WHERE id = $1")
        .bind(job)
        .execute(&admin)
        .await
        .unwrap();
    assert_eq!(states(&case, &single).await, [ExecutionState::Ended]);
    assert_eq!(repeat(&case, job).await, Err(JobError::NotFound));

    let too_many = vec![JobId::new(); MAX_BATCH + 1];
    let mut tx = begin(&case.f, case.f.home).await;
    let result = service().execution_states(&mut tx, &too_many).await;
    assert!(matches!(
        result,
        Err(JobError::Invalid { field: "jobs", .. })
    ));
    tx.rollback().await.unwrap();
}
