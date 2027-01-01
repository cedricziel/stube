//! Execution state and repeat for Jobs that hold a module's approved execution
//! (household-workflows D10).

use sqlx::PgConnection;
use stube_sdk::HouseholdId;
use stube_sdk::authz::MAX_BATCH;
use stube_sdk::jobs::{ExecutionState, JobError, JobId};
use uuid::Uuid;

use crate::approval::{Consent, lock_live};
use crate::enqueue::{internal, module_enabled};
use crate::registry::KindRegistry;

/// Reports the state of each Job in `jobs`, in order, from one query.
pub(crate) async fn states(
    conn: &mut PgConnection,
    module: &str,
    household: HouseholdId,
    jobs: &[JobId],
) -> Result<Vec<ExecutionState>, JobError> {
    if jobs.len() > MAX_BATCH {
        return Err(JobError::Invalid {
            field: "jobs",
            reason: format!("at most {MAX_BATCH} IDs are allowed"),
        });
    }
    let ids: Vec<Uuid> = jobs.iter().map(JobId::uuid).collect();
    let states: Vec<String> = sqlx::query_scalar(
        "SELECT CASE WHEN j.module = $3 AND e.job_id IS NOT NULL THEN \
             CASE j.state::text \
               WHEN 'scheduled' THEN 'waiting' \
               WHEN 'pending' THEN 'waiting' \
               WHEN 'running' THEN 'running' \
               ELSE 'ended' \
             END \
           ELSE 'ended' END \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS input(id, ord) \
         LEFT JOIN core.jobs j ON j.id = input.id AND j.household_id = $1 \
         LEFT JOIN core.record_executions e \
           ON e.household_id = j.household_id AND e.job_id = j.id \
         ORDER BY input.ord",
    )
    .bind(household)
    .bind(&ids)
    .bind(module)
    .fetch_all(conn)
    .await
    .map_err(internal)?;
    Ok(states
        .into_iter()
        .map(|state| match state.as_str() {
            "waiting" => ExecutionState::Waiting,
            "running" => ExecutionState::Running,
            _ => ExecutionState::Ended,
        })
        .collect())
}

type Recorded = (Uuid, Uuid, i64, String, Uuid, Option<String>);

/// Rechecks the live consent of the execution held by `job` and starts the dead or cancelled
/// Job again.
pub(crate) async fn repeat(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    module: &str,
    household: HouseholdId,
    job: JobId,
) -> Result<(), JobError> {
    let recorded: Option<Recorded> = sqlx::query_as(
        "SELECT e.binding_id, e.approval_id, e.generation, e.module, e.row_id, a.consumer \
           FROM core.jobs j \
           JOIN core.record_executions e \
             ON e.household_id = j.household_id AND e.job_id = j.id \
           LEFT JOIN core.record_approvals a \
             ON a.household_id = e.household_id AND a.binding_id = e.binding_id \
            AND a.approval_id = e.approval_id AND a.generation = e.generation \
            AND a.rule = e.rule AND a.action = e.action \
            AND split_part(a.consumer, '.', 1) = j.module \
          WHERE j.id = $1 AND j.household_id = $2 AND j.module = $3",
    )
    .bind(job)
    .bind(household)
    .bind(module)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?;
    let Some((binding, approval, generation, source_module, row, consumer)) = recorded else {
        return Err(JobError::NotFound);
    };
    let consumer = consumer.ok_or(JobError::Forbidden)?;
    let consent = Consent {
        household,
        binding,
        approval,
        generation,
        module: &source_module,
        row,
        consumer: &consumer,
    };
    lock_live(conn, &consent)
        .await
        .map_err(internal)?
        .ok_or(JobError::Forbidden)?;
    module_enabled(conn, registry, household, module).await?;
    let state: Option<String> = sqlx::query_scalar(
        "SELECT state::text FROM core.jobs \
         WHERE household_id = $1 AND id = $2 AND module = $3 FOR UPDATE",
    )
    .bind(household)
    .bind(job)
    .bind(module)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?;
    let Some(state) = state else {
        return Err(JobError::NotFound);
    };
    if state != "dead" && state != "cancelled" {
        return Err(JobError::NotEnded);
    }
    let queue: String = sqlx::query_scalar(
        "UPDATE core.jobs SET state = 'scheduled', attempt = 0, error_code = NULL, \
                cancel_requested = false, claim_token = NULL, lease_expires_at = NULL, \
                run_at = now(), finished_at = NULL, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND module = $3 \
         RETURNING queue",
    )
    .bind(household)
    .bind(job)
    .bind(module)
    .fetch_one(&mut *conn)
    .await
    .map_err(internal)?;
    sqlx::query("SELECT pg_notify('core_jobs', $1)")
        .bind(&queue)
        .execute(conn)
        .await
        .map_err(internal)?;
    Ok(())
}
