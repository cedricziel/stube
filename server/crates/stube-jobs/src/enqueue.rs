//! Enqueue (D3): a job is written in the caller's transaction, so it exists only if that
//! transaction commits. Every job starts `scheduled`; promotion gives it its fair
//! `vstart` and makes it `pending` (D4).

use std::sync::Arc;

use sqlx::PgConnection;
use stube_db::InstanceTx;
use stube_sdk::events::{DeliveryTx, RecordMatch};
use stube_sdk::jobs::{
    EnqueueRequest, ExecutionState, JobError, JobId, Jobs, ScheduleId, ScheduleRequest,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::scope::module_lock_name;
use stube_sdk::{BoxFuture, CORE_ID, HouseholdId};
use uuid::Uuid;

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
        let automation_parent = crate::automation::parent(tx);
        Box::pin(async move {
            insert(
                tx.conn(),
                &self.registry,
                self.module,
                Some(household),
                None,
                automation_parent,
                req,
            )
            .await
            .map(|inserted| inserted.id)
        })
    }

    fn cancel<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        id: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(cancel(tx.conn(), self.module, id))
    }

    fn upsert_schedule<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        req: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async move {
            let household = tx.household();
            crate::schedule::upsert_household(
                tx.conn(),
                &self.registry,
                self.module,
                household,
                &req,
            )
            .await
        })
    }

    fn delete_schedule<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        name: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(crate::schedule::delete(tx.conn(), self.module, name))
    }

    fn enqueue_matched<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        matched: &'a RecordMatch,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(crate::matched::enqueue(
            delivery,
            &self.registry,
            self.module,
            matched,
            req,
        ))
    }

    fn execution_states<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        jobs: &'a [JobId],
    ) -> BoxFuture<'a, Result<Vec<ExecutionState>, JobError>> {
        let household = tx.household();
        Box::pin(
            async move { crate::execution::states(tx.conn(), self.module, household, jobs).await },
        )
    }

    fn repeat_execution<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        job: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        let household = tx.household();
        Box::pin(async move {
            crate::execution::repeat(tx.conn(), &self.registry, self.module, household, job).await
        })
    }
}

/// Cancels job `id` of `module` (any module's for the core), seen through the caller's
/// transaction: a scheduled or pending job ends `cancelled` at once and never runs; a
/// running one gets `cancel_requested`, which its next heartbeat turns into `cancelled()`
/// (D5). Cancelling a finished job changes nothing.
pub(crate) async fn cancel(
    conn: &mut PgConnection,
    module: &str,
    id: JobId,
) -> Result<(), JobError> {
    let found: Option<String> = sqlx::query_scalar(
        "UPDATE core.jobs SET \
           state = CASE WHEN state IN ('scheduled', 'pending') THEN 'cancelled' ELSE state END, \
           error_code = CASE WHEN state IN ('scheduled', 'pending') THEN 'cancelled' \
                             ELSE error_code END, \
           finished_at = CASE WHEN state IN ('scheduled', 'pending') THEN now() \
                              ELSE finished_at END, \
           cancel_requested = cancel_requested OR state = 'running', \
           updated_at = now() \
         WHERE id = $1 AND ($2 = $3 OR module = $2) \
         RETURNING state::text",
    )
    .bind(id)
    .bind(module)
    .bind(CORE_ID)
    .fetch_optional(conn)
    .await
    .map_err(internal)?;
    found.map(|_| ()).ok_or(JobError::NotFound)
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
    insert(tx.conn(), registry, CORE_ID, None, None, None, req)
        .await
        .map(|inserted| inserted.id)
}

/// Enqueues an instance job on a connection already bound to instance scope, such as an
/// instance-scope event delivery; core only.
///
/// # Errors
///
/// As [`Jobs::enqueue`].
pub async fn enqueue_instance_in(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    req: EnqueueRequest,
) -> Result<JobId, JobError> {
    insert(conn, registry, CORE_ID, None, None, None, req)
        .await
        .map(|inserted| inserted.id)
}

/// The job an enqueue wrote, or the scheduled or pending duplicate it returned.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Inserted {
    pub(crate) id: JobId,
    /// `false` for a dedup no-op.
    pub(crate) new: bool,
}

/// Writes one job for `caller` (a module id, or the core) in `household`.
pub(crate) async fn insert(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    caller: &'static str,
    household: Option<HouseholdId>,
    schedule: Option<ScheduleId>,
    automation_parent: Option<Uuid>,
    req: EnqueueRequest,
) -> Result<Inserted, JobError> {
    let info = registry
        .get(&req.kind)
        .ok_or_else(|| JobError::UnknownKind(req.kind.clone()))?;
    // Modules enqueue their own kinds; instance jobs are core-only.
    let allowed = if household.is_none() {
        info.module == CORE_ID
    } else {
        caller == CORE_ID || info.module == caller
    };
    if !allowed {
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
        module_enabled(conn, registry, household, info.module).await?;
    }
    if let Some(dedup_key) = req.dedup_key.as_deref() {
        crate::runner::lock_retry_lineage(
            conn,
            household,
            &info.kind.kind,
            dedup_key,
            automation_parent,
        )
        .await
        .map_err(internal)?;
    }

    // A duplicate of a scheduled or pending job is a no-op that returns that job: it
    // changes nothing, so it cannot move the household in the fair order (D3, D4). The
    // duplicate can leave `scheduled`/`pending` between the insert and the lookup (a
    // claim, a cancel); the next insert then succeeds, so this loop ends.
    let id = loop {
        let inserted: Option<JobId> = sqlx::query_scalar(
            "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, priority, \
                                    state, max_attempts, run_at, dedup_key, schedule_id, \
                                    automation_parent) \
             VALUES ($1, $2, $3, $4, $5, $6::jsonb, $7, 'scheduled', $8, coalesce($9, now()), \
                     $10, $11, $12) \
             ON CONFLICT (household_id, kind, dedup_key, automation_parent) \
               WHERE dedup_key IS NOT NULL AND state IN ('scheduled', 'pending') DO NOTHING \
             RETURNING id",
        )
        .bind(JobId::new())
        .bind(household)
        .bind(&info.kind.queue)
        .bind(&info.kind.kind)
        .bind(info.module)
        .bind(&req.payload)
        .bind(i16::from(info.kind.priority))
        .bind(max_attempts)
        .bind(req.run_at)
        .bind(&req.dedup_key)
        .bind(schedule)
        .bind(automation_parent)
        .fetch_optional(&mut *conn)
        .await
        .map_err(payload_or_internal)?;
        if let Some(id) = inserted {
            break id;
        }
        let existing: Option<JobId> = sqlx::query_scalar(
            "SELECT id FROM core.jobs \
             WHERE household_id IS NOT DISTINCT FROM $1 AND kind = $2 AND dedup_key = $3 \
               AND automation_parent IS NOT DISTINCT FROM $4 \
               AND state IN ('scheduled', 'pending')",
        )
        .bind(household)
        .bind(&info.kind.kind)
        .bind(&req.dedup_key)
        .bind(automation_parent)
        .fetch_optional(&mut *conn)
        .await
        .map_err(internal)?;
        if let Some(id) = existing {
            return Ok(Inserted { id, new: false });
        }
    };
    // Delivered only on commit; wakes the promoters and claim loops.
    sqlx::query("SELECT pg_notify('core_jobs', $1)")
        .bind(&info.kind.queue)
        .execute(&mut *conn)
        .await
        .map_err(internal)?;
    Ok(Inserted { id, new: true })
}

/// Holds back a toggle or purge of `module` in `household` (`HouseholdModulesStore::lock`)
/// until the transaction ends.
///
/// # Errors
///
/// The database failed.
pub async fn lock_shared(
    conn: &mut PgConnection,
    household: HouseholdId,
    module: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock_shared(hashtextextended($1, 0))")
        .bind(module_lock_name(household, module))
        .execute(conn)
        .await
        .map(|_| ())
}

/// Fails with [`JobError::ModuleDisabled`] unless `module` is enabled in `household`.
/// Takes [`lock_shared`] for an enabled module, so no job or schedule slips in behind a
/// purge. A module that is off is refused without the lock: a purge holds it for as long
/// as it deletes, and a scheduler round must not wait for one.
pub(crate) async fn module_enabled(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    household: HouseholdId,
    module: &str,
) -> Result<(), JobError> {
    require_on(&mut *conn, registry, household, module).await?;
    lock_shared(&mut *conn, household, module)
        .await
        .map_err(internal)?;
    // Again under the lock: the module may have been turned off while it was waited for.
    require_on(conn, registry, household, module).await
}

async fn require_on(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    household: HouseholdId,
    module: &str,
) -> Result<(), JobError> {
    let choice: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM core.household_modules \
         WHERE household_id = $1 AND module_id = $2",
    )
    .bind(household)
    .bind(module)
    .fetch_optional(conn)
    .await
    .map_err(internal)?;
    if choice.unwrap_or_else(|| registry.default_enabled(module)) {
        Ok(())
    } else {
        Err(JobError::ModuleDisabled)
    }
}

/// JSON that `jsonb` refuses (a `\u0000` escape, SQLSTATE 22P05) is an invalid payload,
/// not a database failure.
pub(crate) fn payload_or_internal(error: sqlx::Error) -> JobError {
    let code = error
        .as_database_error()
        .and_then(sqlx::error::DatabaseError::code);
    if code.as_deref() == Some("22P05") {
        return JobError::Invalid {
            field: "payload",
            reason: "not storable as jsonb".to_owned(),
        };
    }
    internal(error)
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
pub(crate) fn internal(error: sqlx::Error) -> JobError {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "job query failed");
    JobError::Internal
}
