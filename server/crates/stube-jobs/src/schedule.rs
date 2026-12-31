//! Recurring jobs (D5): rows of `core.job_schedules`, from module declarations
//! (`RecurringJob`, upserted at startup as instance rows) or created at runtime by a
//! household (`Jobs::upsert_schedule`).

use croner::Cron;
use croner::parser::{CronParser, Seconds, Year};
use sqlx::PgConnection;
use stube_db::{Db, DbError};
use stube_sdk::jobs::{EnqueueRequest, JobError, RecurringJob, ScheduleId, ScheduleRequest};
use stube_sdk::{CORE_ID, HouseholdId};
use time::OffsetDateTime;

use crate::enqueue::{internal, payload_or_internal};
use crate::registry::KindRegistry;

/// A parsed 5-field cron line in an IANA time zone.
#[derive(Debug, Clone)]
pub struct Spec {
    cron: Cron,
    tz: jiff::tz::TimeZone,
}

impl Spec {
    /// Parses `cron` (5 fields: minute, hour, day of month, month, day of week) in `tz`.
    ///
    /// # Errors
    ///
    /// [`JobError::Invalid`] for a bad cron line or an unknown time zone.
    pub fn parse(cron: &str, tz: &str) -> Result<Self, JobError> {
        let cron = CronParser::builder()
            .seconds(Seconds::Disallowed)
            .year(Year::Disallowed)
            .build()
            .parse(cron)
            .map_err(|error| JobError::Invalid {
                field: "cron",
                reason: error.to_string(),
            })?;
        let tz = jiff::tz::TimeZone::get(tz).map_err(|_| JobError::Invalid {
            field: "timezone",
            reason: format!("`{tz}` is not an IANA time zone"),
        })?;
        Ok(Self { cron, tz })
    }

    /// The first occurrence strictly after `after`, read in the schedule's time zone, so
    /// `0 3 * * *` in `Europe/Berlin` is 03:00 Berlin time in summer and in winter.
    #[must_use]
    pub fn next_after(&self, after: OffsetDateTime) -> Option<OffsetDateTime> {
        let nanos = i32::try_from(after.nanosecond()).ok()?;
        let start = jiff::Timestamp::new(after.unix_timestamp(), nanos).ok()?;
        let local = start.to_zoned_datetime(self.tz.clone());
        let next = self.cron.find_next_occurrence(&local, false).ok()?;
        let nanos = next.timestamp().as_nanosecond();
        OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()
    }
}

/// Writes schedule `name` of `module` for `household` (`None`: an instance schedule),
/// or replaces its definition. An unchanged cron line and time zone keep the planned
/// `next_run_at`, so re-declaring a schedule at every start never shifts or repeats an
/// occurrence.
#[expect(
    clippy::too_many_arguments,
    reason = "one argument per schedule column"
)]
pub(crate) async fn upsert(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    module: &str,
    household: Option<HouseholdId>,
    name: &str,
    kind: &str,
    payload: &str,
    spec: (&str, &str),
    per_household: bool,
) -> Result<ScheduleId, JobError> {
    let (cron, timezone) = spec;
    if !has_prefix(module, name) {
        return Err(JobError::Invalid {
            field: "name",
            reason: format!("must be `{module}.<name>`"),
        });
    }
    let info = registry
        .get(kind)
        .ok_or_else(|| JobError::UnknownKind(kind.to_owned()))?;
    if info.module != module {
        return Err(JobError::ForeignKind(kind.to_owned()));
    }
    // Only the core runs instance jobs; a module's instance schedule fans out.
    if household.is_none() && !per_household && module != CORE_ID {
        return Err(JobError::Invalid {
            field: "per_household",
            reason: "a module's recurring job must run per household".to_owned(),
        });
    }
    if serde_json::from_str::<serde_json::Value>(payload).is_err() {
        return Err(JobError::Invalid {
            field: "payload",
            reason: "not JSON".to_owned(),
        });
    }
    if let Some(household) = household {
        crate::enqueue::module_enabled(conn, registry, household, module).await?;
    }
    let next = Spec::parse(cron, timezone)?
        .next_after(OffsetDateTime::now_utc())
        .ok_or_else(|| JobError::Invalid {
            field: "cron",
            reason: "never occurs".to_owned(),
        })?;
    sqlx::query_scalar(
        "INSERT INTO core.job_schedules (id, household_id, module, name, kind, payload, cron, \
                                         timezone, per_household, next_run_at) \
         VALUES ($1, $2, $3, $4, $5, $6::jsonb, $7, $8, $9, $10) \
         ON CONFLICT (household_id, name) DO UPDATE SET \
           kind = EXCLUDED.kind, payload = EXCLUDED.payload, \
           per_household = EXCLUDED.per_household, enabled = true, \
           next_run_at = CASE \
             WHEN core.job_schedules.cron = EXCLUDED.cron \
              AND core.job_schedules.timezone = EXCLUDED.timezone \
              AND core.job_schedules.enabled \
             THEN core.job_schedules.next_run_at ELSE EXCLUDED.next_run_at END, \
           cron = EXCLUDED.cron, timezone = EXCLUDED.timezone \
         RETURNING id",
    )
    .bind(ScheduleId::new())
    .bind(household)
    .bind(module)
    .bind(name)
    .bind(kind)
    .bind(payload)
    .bind(cron)
    .bind(timezone)
    .bind(per_household)
    .bind(next)
    .fetch_one(conn)
    .await
    .map_err(payload_or_internal)
}

/// `<module>.<segment>[.<segment>…]` with segments matching `[a-z][a-z0-9_-]*`, the rule
/// startup applies to declared names.
fn has_prefix(module: &str, name: &str) -> bool {
    name.strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| {
            rest.split('.').all(|segment| {
                segment
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_lowercase)
                    && segment.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                    })
            })
        })
}

/// The household's schedule from a [`ScheduleRequest`] of `module`.
pub(crate) async fn upsert_household(
    conn: &mut PgConnection,
    registry: &KindRegistry,
    module: &str,
    household: HouseholdId,
    req: &ScheduleRequest,
) -> Result<ScheduleId, JobError> {
    upsert(
        conn,
        registry,
        module,
        Some(household),
        &req.name,
        &req.kind,
        &req.payload,
        (&req.cron, &req.timezone),
        false,
    )
    .await
}

/// Deletes schedule `name` of `module` seen through the caller's transaction.
pub(crate) async fn delete(
    conn: &mut PgConnection,
    module: &str,
    name: &str,
) -> Result<(), JobError> {
    let deleted =
        sqlx::query("DELETE FROM core.job_schedules WHERE name = $1 AND ($2 = $3 OR module = $2)")
            .bind(name)
            .bind(module)
            .bind(CORE_ID)
            .execute(conn)
            .await
            .map_err(internal)?;
    if deleted.rows_affected() == 0 {
        return Err(JobError::NotFound);
    }
    Ok(())
}

/// Upserts every module-declared `RecurringJob` as an instance schedule and deletes the
/// instance schedules no longer declared; run at startup, with every enabled module's
/// declarations, before the schedule loop. Idempotent across restarts.
///
/// # Errors
///
/// The first invalid declaration (bad cron line, unknown time zone or kind), or a
/// database failure.
pub async fn upsert_declared<'a>(
    db: &Db,
    registry: &KindRegistry,
    declared: impl IntoIterator<Item = (&'a str, &'a RecurringJob)>,
) -> Result<(), DeclaredError> {
    let mut tx = db.instance_tx().await?;
    let mut names = Vec::new();
    for (module, job) in declared {
        names.push(job.name.clone());
        upsert(
            tx.conn(),
            registry,
            module,
            None,
            &job.name,
            &job.kind,
            &job.payload,
            (&job.cron, &job.timezone),
            job.per_household,
        )
        .await
        .map_err(|error| DeclaredError::Invalid {
            name: job.name.clone(),
            error,
        })?;
    }
    sqlx::query("DELETE FROM core.job_schedules WHERE household_id IS NULL AND name <> ALL($1)")
        .bind(&names)
        .execute(tx.conn())
        .await
        .map_err(DbError::from)?;
    tx.commit().await?;
    Ok(())
}

/// A declared schedule could not be upserted.
#[derive(Debug, thiserror::Error)]
pub enum DeclaredError {
    /// The declaration is invalid.
    #[error("recurring job `{name}`: {error}")]
    Invalid {
        /// The schedule name.
        name: String,
        /// What is wrong.
        error: JobError,
    },
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

type DueRow = (
    ScheduleId,
    Option<HouseholdId>,
    String,
    String,
    String,
    String,
    String,
    bool,
    OffsetDateTime,
    OffsetDateTime,
);

/// Schedules handled per round.
pub const DUE_BATCH: i64 = 100;

/// Enqueues the due occurrence of up to [`DUE_BATCH`] schedules and plans each one's
/// next run as the first occurrence after now, so missed occurrences coalesce into one
/// run. Rows are locked with `SKIP LOCKED` and each occurrence carries the dedup key
/// `schedule:<id>:<occurrence>`, so concurrent processes enqueue it once. A
/// per-household schedule fans out over the active households that have the module
/// enabled. A household's own schedule stops once the household is being deleted.
/// Returns the number of schedules handled and of jobs newly enqueued.
///
/// # Errors
///
/// The database failed.
pub async fn run_due(db: &Db, registry: &KindRegistry) -> Result<Due, DbError> {
    let mut tx = db.instance_tx().await?;
    let due: Vec<DueRow> = sqlx::query_as(
        "SELECT s.id, s.household_id, s.module, s.kind, s.payload::text, s.cron, s.timezone, \
                s.per_household, s.next_run_at, now() \
         FROM core.job_schedules s \
         WHERE s.enabled AND s.next_run_at <= now() \
           AND (s.household_id IS NULL OR NOT EXISTS ( \
                 SELECT 1 FROM core.households h \
                 WHERE h.id = s.household_id AND h.deleted_at IS NOT NULL)) \
         ORDER BY s.next_run_at LIMIT $1 FOR UPDATE OF s SKIP LOCKED",
    )
    .bind(DUE_BATCH)
    .fetch_all(tx.conn())
    .await?;
    let mut handled = Due {
        schedules: due.len(),
        jobs: 0,
    };
    for (id, household, module, kind, payload, cron, timezone, per_household, occurrence, now) in
        due
    {
        let key = format!("schedule:{}:{}", id.uuid(), occurrence.unix_timestamp());
        let targets: Vec<Option<HouseholdId>> = if per_household {
            sqlx::query_scalar("SELECT id FROM core.households WHERE deleted_at IS NULL")
                .fetch_all(tx.conn())
                .await?
                .into_iter()
                .map(Some)
                .collect()
        } else {
            vec![household]
        };
        // No savepoints: they would pile up subtransactions in one batch. Every refusal
        // of `insert` comes before its first write; only a failed query aborts the
        // transaction, and then the round is retried at the next tick.
        let mut orphaned = false;
        for target in targets {
            let req = EnqueueRequest::new(kind.clone(), payload.clone()).dedup_key(key.clone());
            match crate::enqueue::insert(tx.conn(), registry, CORE_ID, target, Some(id), None, req)
                .await
            {
                Ok(inserted) => handled.jobs += usize::from(inserted.new),
                // Households with the module off get no job (R51).
                Err(JobError::ModuleDisabled) => {}
                Err(JobError::Internal) => {
                    return Err(DbError::Sqlx(sqlx::Error::Protocol(
                        "enqueuing a scheduled job failed; the cause is logged".to_owned(),
                    )));
                }
                Err(error) => {
                    tracing::warn!(schedule = %id, module, %error, "scheduled job not enqueued; disabling the schedule");
                    orphaned = true;
                    break;
                }
            }
        }
        // Planned from the database clock, never before the occurrence that just fired.
        let next = match Spec::parse(&cron, &timezone) {
            Ok(_) if orphaned => None,
            Ok(spec) => spec.next_after(occurrence.max(now)),
            Err(error) => {
                tracing::warn!(schedule = %id, %error, "schedule no longer parses; disabling it");
                None
            }
        };
        if next.is_none() && !orphaned {
            tracing::warn!(schedule = %id, "schedule has no next occurrence; disabling it");
        }
        sqlx::query("UPDATE core.job_schedules SET next_run_at = $2, enabled = $3 WHERE id = $1")
            .bind(id)
            .bind(next.unwrap_or(occurrence))
            .bind(next.is_some())
            .execute(tx.conn())
            .await?;
    }
    tx.commit().await?;
    Ok(handled)
}

/// What one [`run_due`] round did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Due {
    /// Due schedules handled; [`DUE_BATCH`] means more may be waiting.
    pub schedules: usize,
    /// Jobs newly enqueued (dedup no-ops not counted).
    pub jobs: usize,
}
