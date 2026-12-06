//! Recurring jobs (D5): rows of `core.job_schedules`, from module declarations
//! (`RecurringJob`, upserted at startup as instance rows) or created at runtime by a
//! household (`Jobs::upsert_schedule`).

use std::str::FromStr;

use chrono::{DateTime, TimeZone, Utc};
use croner::Cron;
use croner::parser::{CronParser, Seconds, Year};
use sqlx::PgConnection;
use stube_db::{Db, DbError};
use stube_sdk::jobs::{JobError, RecurringJob, ScheduleId, ScheduleRequest};
use stube_sdk::{CORE_ID, HouseholdId};
use time::OffsetDateTime;

use crate::enqueue::internal;
use crate::registry::KindRegistry;

/// A parsed 5-field cron line in an IANA time zone.
#[derive(Debug, Clone)]
pub struct Spec {
    cron: Cron,
    tz: chrono_tz::Tz,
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
        let tz = chrono_tz::Tz::from_str(tz).map_err(|_| JobError::Invalid {
            field: "timezone",
            reason: format!("`{tz}` is not an IANA time zone"),
        })?;
        Ok(Self { cron, tz })
    }

    /// The first occurrence strictly after `after`, read in the schedule's time zone, so
    /// `0 3 * * *` in `Europe/Berlin` is 03:00 Berlin time in summer and in winter.
    #[must_use]
    pub fn next_after(&self, after: OffsetDateTime) -> Option<OffsetDateTime> {
        let utc = DateTime::<Utc>::from_timestamp(after.unix_timestamp(), after.nanosecond())?;
        let local = self.tz.from_utc_datetime(&utc.naive_utc());
        let next = self.cron.find_next_occurrence(&local, false).ok()?;
        let nanos = i128::from(next.timestamp()) * 1_000_000_000
            + i128::from(next.timestamp_subsec_nanos());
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
    if serde_json::from_str::<serde_json::Value>(payload).is_err() {
        return Err(JobError::Invalid {
            field: "payload",
            reason: "not JSON".to_owned(),
        });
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
    .map_err(internal)
}

fn has_prefix(module: &str, name: &str) -> bool {
    name.strip_prefix(module)
        .and_then(|rest| rest.strip_prefix('.'))
        .is_some_and(|rest| !rest.is_empty())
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

/// Upserts every module-declared `RecurringJob` as an instance schedule; run at startup
/// before the schedule loop. Idempotent across restarts.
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
    for (module, job) in declared {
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
