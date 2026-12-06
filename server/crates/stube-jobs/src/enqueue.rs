//! Enqueue (D3): a job is written in the caller's transaction, so it exists only if that
//! transaction commits. Every job starts `scheduled`; promotion gives it its fair
//! `vstart` and makes it `pending` (D4).

use std::sync::Arc;

use sqlx::PgConnection;
use stube_db::InstanceTx;
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BoxFuture, CORE_ID, HouseholdId};

use crate::registry::KindRegistry;

/// The [`Jobs`] service of one module: it enqueues that module's kinds only.
#[derive(Debug, Clone)]
pub struct ModuleJobs {
    module: &'static str,
    registry: Arc<KindRegistry>,
}

impl ModuleJobs {
    /// The service for `module`.
    #[must_use]
    pub const fn new(module: &'static str, registry: Arc<KindRegistry>) -> Self {
        Self { module, registry }
    }
}

impl Jobs for ModuleJobs {
    fn enqueue<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        let household = tx.household();
        Box::pin(insert(
            tx.conn(),
            &self.registry,
            self.module,
            Some(household),
            req,
        ))
    }

    fn cancel<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _id: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Err(unsupported("cancel")) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _req: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Err(unsupported("upsert_schedule")) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _tx: &'a mut HouseholdTx,
        _name: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Err(unsupported("delete_schedule")) })
    }
}

/// Operations of later task groups (cancellation, schedules).
fn unsupported(operation: &'static str) -> JobError {
    tracing::error!(operation, "job operation not implemented yet");
    JobError::Internal
}

/// Enqueues an instance job (`household_id` NULL); core only.
///
/// # Errors
///
/// As [`Jobs::enqueue`].
pub async fn enqueue_instance(
    tx: &mut InstanceTx,
    registry: &KindRegistry,
    req: EnqueueRequest,
) -> Result<JobId, JobError> {
    insert(tx.conn(), registry, CORE_ID, None, req).await
}

/// Writes one job for `caller` (a module id, or the core) in `household`.
pub(crate) async fn insert(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    caller: &'static str,
    household: Option<HouseholdId>,
    req: EnqueueRequest,
) -> Result<JobId, JobError> {
    let info = registry
        .get(&req.kind)
        .ok_or_else(|| JobError::UnknownKind(req.kind.clone()))?;
    if caller != CORE_ID && info.module != caller {
        return Err(JobError::ForeignKind(req.kind));
    }
    if serde_json::from_str::<serde_json::Value>(&req.payload).is_err() {
        return Err(JobError::Invalid {
            field: "payload",
            reason: "not JSON".to_owned(),
        });
    }
    let max_attempts = req.max_attempts.unwrap_or(info.kind.max_attempts);
    let max_attempts = i32::try_from(max_attempts)
        .ok()
        .filter(|max| *max > 0)
        .ok_or_else(|| JobError::Invalid {
            field: "max_attempts",
            reason: "must be between 1 and 2^31 - 1".to_owned(),
        })?;
    if let Some(household) = household {
        let choice: Option<bool> = sqlx::query_scalar(
            "SELECT enabled FROM core.household_modules \
             WHERE household_id = $1 AND module_id = $2",
        )
        .bind(household)
        .bind(info.module)
        .fetch_optional(&mut *conn)
        .await
        .map_err(internal)?;
        if !choice.unwrap_or_else(|| registry.default_enabled(info.module)) {
            return Err(JobError::ModuleDisabled);
        }
    }

    let id = JobId::new();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, priority, \
                                state, max_attempts, run_at, dedup_key) \
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, $7, 'scheduled', $8, coalesce($9, now()), $10)",
    )
    .bind(id)
    .bind(household)
    .bind(&info.kind.queue)
    .bind(&info.kind.kind)
    .bind(info.module)
    .bind(&req.payload)
    .bind(i16::from(info.kind.priority))
    .bind(max_attempts)
    .bind(req.run_at)
    .bind(&req.dedup_key)
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    // Delivered only on commit; wakes the promoters and claim loops.
    sqlx::query("SELECT pg_notify('core_jobs', $1)")
        .bind(&info.kind.queue)
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    Ok(id)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
pub(crate) fn internal(error: sqlx::Error) -> JobError {
    tracing::error!(%error, "job query failed");
    JobError::Internal
}
