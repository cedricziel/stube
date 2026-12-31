//! Household job administration over REST (jobs-and-events D6).

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Extension, Path, Query, State};
use axum::http::Method;
use axum::routing::{get, post};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::{Arc, OnceLock};
use stube_sdk::authz::ObjectRef;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, SchemaFormat, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec, StoredResponse, TxScope,
};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const LIST_OP: &str = "core.jobs.list";
const ADMIN_LIST_OP: &str = "core.jobs.admin.list";

/// A private host handle for instance-scope job administration. It is not part of
/// `ModuleCtx`, so modules cannot open unbound transactions.
#[derive(Debug, Clone, Default)]
pub struct InstanceApiHandle {
    db: Arc<OnceLock<stube_db::Db>>,
    update_record: Arc<OnceLock<std::path::PathBuf>>,
    household_kinds: Arc<OnceLock<Vec<String>>>,
}

impl InstanceApiHandle {
    /// Supplies the core database after startup has migrated it.
    pub fn set(&self, db: stube_db::Db) {
        let _ = self.db.set(db);
    }

    /// The database, for the core's jobs that need it once it is there.
    pub(crate) fn db_cell(&self) -> &Arc<OnceLock<stube_db::Db>> {
        &self.db
    }

    /// Names the job kinds that the household routes show.
    pub fn show_kinds<'a>(&self, kinds: impl IntoIterator<Item = &'a str>) {
        let _ = self
            .household_kinds
            .set(kinds.into_iter().map(str::to_owned).collect());
    }

    /// The job kinds that the household routes show; none before startup names them.
    fn household_kinds(&self) -> &[String] {
        self.household_kinds.get().map_or(&[], Vec::as_slice)
    }

    /// Names the file `stube upgrade` leaves about the last update.
    pub fn set_update_record(&self, file: std::path::PathBuf) {
        let _ = self.update_record.set(file);
    }

    pub(crate) fn update_record(&self) -> Option<&std::path::Path> {
        self.update_record.get().map(std::path::PathBuf::as_path)
    }

    pub(crate) fn db(&self) -> Result<&stube_db::Db, Problem> {
        self.db
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// Filters and paging for `GET /api/v1/jobs`.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct JobQuery {
    /// State to include.
    pub state: Option<String>,
    /// Queue to include.
    pub queue: Option<String>,
    /// Job kind to include.
    pub kind: Option<String>,
    /// Sealed cursor from the preceding page.
    pub cursor: Option<String>,
    /// Number of jobs to return, from 1 to 100.
    pub limit: Option<u32>,
}

/// A safe job summary. The payload is intentionally absent.
#[derive(Debug, Deserialize, Serialize, stube_sdk::openapi::ToSchema)]
pub struct JobItem {
    /// The job's UUID.
    pub id: String,
    /// The registered job kind.
    pub kind: String,
    /// The queue name.
    pub queue: String,
    /// The job state.
    pub state: String,
    /// The fairness priority.
    pub priority: i16,
    /// Attempts made so far.
    pub attempt: i32,
    /// Maximum attempts.
    pub max_attempts: i32,
    /// When the job is next eligible to run.
    pub run_at: String,
    /// When the job was created.
    pub created_at: String,
    /// When the job was last updated.
    pub updated_at: String,
    /// When the job finished, if it has.
    pub finished_at: Option<String>,
    /// A safe, validated error code, if present.
    pub error_code: Option<String>,
}

/// One page of household jobs.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
#[schema(as = JobPage)]
pub struct JobPage {
    /// The matching jobs.
    pub items: Vec<JobItem>,
    /// A sealed cursor for the next page.
    pub next_cursor: Option<String>,
}

/// Filters and paging for `GET /api/v1/admin/jobs`.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AdminJobQuery {
    /// Restrict results to one household.
    pub household: Option<Uuid>,
    /// State to include.
    pub state: Option<String>,
    /// Queue to include.
    pub queue: Option<String>,
    /// Job kind to include.
    pub kind: Option<String>,
    /// Sealed cursor from the preceding page.
    pub cursor: Option<String>,
    /// Number of jobs to return, from 1 to 100.
    pub limit: Option<u32>,
}

/// A safe instance-admin summary. It includes the owning household, never the payload.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct AdminJobItem {
    /// The household UUID, or null for an instance job.
    pub household_id: Option<String>,
    /// The job's UUID.
    pub id: String,
    /// The registered job kind.
    pub kind: String,
    /// The queue name.
    pub queue: String,
    /// The job state.
    pub state: String,
    /// The fairness priority.
    pub priority: i16,
    /// Attempts made so far.
    pub attempt: i32,
    /// Maximum attempts.
    pub max_attempts: i32,
    /// When the job is next eligible to run.
    pub run_at: String,
    /// When the job was created.
    pub created_at: String,
    /// When the job was last updated.
    pub updated_at: String,
    /// When the job finished, if it has.
    pub finished_at: Option<String>,
    /// A safe, validated error code, if present.
    pub error_code: Option<String>,
}

/// One page of instance jobs.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
#[schema(as = AdminJobPage)]
pub struct AdminJobPage {
    /// The matching jobs.
    pub items: Vec<AdminJobItem>,
    /// A sealed cursor for the next page.
    pub next_cursor: Option<String>,
}

struct JobRecord {
    id: Uuid,
    kind: String,
    queue: String,
    state: String,
    priority: i16,
    attempt: i32,
    max_attempts: i32,
    run_at: time::OffsetDateTime,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
    finished_at: Option<time::OffsetDateTime>,
    error_code: Option<String>,
}

struct AdminJobRecord {
    household_id: Option<Uuid>,
    id: Uuid,
    kind: String,
    queue: String,
    state: String,
    priority: i16,
    attempt: i32,
    max_attempts: i32,
    run_at: time::OffsetDateTime,
    created_at: time::OffsetDateTime,
    updated_at: time::OffsetDateTime,
    finished_at: Option<time::OffsetDateTime>,
    error_code: Option<String>,
}

impl<'r> stube_sdk::db::sqlx::FromRow<'r, stube_sdk::db::sqlx::postgres::PgRow> for AdminJobRecord {
    fn from_row(
        row: &'r stube_sdk::db::sqlx::postgres::PgRow,
    ) -> Result<Self, stube_sdk::db::sqlx::Error> {
        use stube_sdk::db::sqlx::Row as _;

        Ok(Self {
            household_id: row.try_get("household_id")?,
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            queue: row.try_get("queue")?,
            state: row.try_get("state")?,
            priority: row.try_get("priority")?,
            attempt: row.try_get("attempt")?,
            max_attempts: row.try_get("max_attempts")?,
            run_at: row.try_get("run_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            finished_at: row.try_get("finished_at")?,
            error_code: row.try_get("error_code")?,
        })
    }
}

impl TryFrom<AdminJobRecord> for AdminJobItem {
    type Error = Problem;

    fn try_from(record: AdminJobRecord) -> Result<Self, Self::Error> {
        Ok(Self {
            household_id: record.household_id.map(|id| id.to_string()),
            id: record.id.to_string(),
            kind: record.kind,
            queue: record.queue,
            state: record.state,
            priority: record.priority,
            attempt: record.attempt,
            max_attempts: record.max_attempts,
            run_at: format_time(record.run_at)?,
            created_at: format_time(record.created_at)?,
            updated_at: format_time(record.updated_at)?,
            finished_at: record.finished_at.map(format_time).transpose()?,
            error_code: record.error_code,
        })
    }
}

impl<'r> stube_sdk::db::sqlx::FromRow<'r, stube_sdk::db::sqlx::postgres::PgRow> for JobRecord {
    fn from_row(
        row: &'r stube_sdk::db::sqlx::postgres::PgRow,
    ) -> Result<Self, stube_sdk::db::sqlx::Error> {
        use stube_sdk::db::sqlx::Row as _;

        Ok(Self {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            queue: row.try_get("queue")?,
            state: row.try_get("state")?,
            priority: row.try_get("priority")?,
            attempt: row.try_get("attempt")?,
            max_attempts: row.try_get("max_attempts")?,
            run_at: row.try_get("run_at")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
            finished_at: row.try_get("finished_at")?,
            error_code: row.try_get("error_code")?,
        })
    }
}

impl TryFrom<JobRecord> for JobItem {
    type Error = Problem;

    fn try_from(record: JobRecord) -> Result<Self, Self::Error> {
        Ok(Self {
            id: record.id.to_string(),
            kind: record.kind,
            queue: record.queue,
            state: record.state,
            priority: record.priority,
            attempt: record.attempt,
            max_attempts: record.max_attempts,
            run_at: format_time(record.run_at)?,
            created_at: format_time(record.created_at)?,
            updated_at: format_time(record.updated_at)?,
            finished_at: record.finished_at.map(format_time).transpose()?,
            error_code: record.error_code,
        })
    }
}

fn format_time(at: time::OffsetDateTime) -> Result<String, Problem> {
    match at.format(&Rfc3339) {
        Ok(formatted) => Ok(formatted),
        Err(_) => at
            .to_offset(time::UtcOffset::UTC)
            .format(&time::macros::format_description!(
                "[year sign:automatic]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:9]Z"
            ))
            .map_err(|error| Problem::internal(&error)),
    }
}

const ADMIN_JOB_COLUMNS: &str = "household_id, id, kind, queue, state::text AS state, \
    priority, attempt, max_attempts, run_at, created_at, updated_at, finished_at, error_code";

async fn admin_list(
    ctx: &ModuleCtx,
    db: &stube_db::Db,
    principal: &Principal,
    query: &AdminJobQuery,
) -> Result<AdminJobPage, Problem> {
    require_instance_admin(principal)?;
    let mut tx = db
        .instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))?;
    let query_fp = stube_sdk::query_fingerprint(query)?;
    let after = match query.cursor.as_deref() {
        Some(cursor) => ctx
            .cursors()
            .open(principal, ADMIN_LIST_OP, query_fp, cursor)?
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(|| {
                Problem::validation([stube_sdk::FieldError::new(
                    "/cursor",
                    "the cursor is not valid for this request",
                )])
            })?,
        None => Uuid::nil(),
    };
    if let Some(state) = query.state.as_deref()
        && ![
            "scheduled",
            "pending",
            "running",
            "succeeded",
            "dead",
            "cancelled",
        ]
        .contains(&state)
    {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/state",
            "is not a job state",
        )]));
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/limit",
            "must be between 1 and 100",
        )]));
    }
    let mut statement =
        stube_sdk::db::sqlx::QueryBuilder::<stube_sdk::db::sqlx::Postgres>::new("SELECT ");
    statement
        .push(ADMIN_JOB_COLUMNS)
        .push(" FROM core.jobs WHERE ");
    if query.cursor.is_some() {
        statement.push("id < ").push_bind(after);
    } else {
        statement.push("true");
    }
    if let Some(household) = query.household {
        statement.push(" AND household_id = ").push_bind(household);
    }
    if let Some(state) = query.state.as_deref() {
        statement
            .push(" AND state = ")
            .push_bind(state)
            .push("::core.job_state");
    }
    if let Some(queue) = query.queue.as_deref() {
        statement.push(" AND queue = ").push_bind(queue);
    }
    if let Some(kind) = query.kind.as_deref() {
        statement.push(" AND kind = ").push_bind(kind);
    }
    let mut rows: Vec<AdminJobRecord> = statement
        .push(" ORDER BY id DESC LIMIT ")
        .push_bind(i64::from(limit) + 1)
        .build_query_as()
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let next_cursor = if rows.len() > limit as usize {
        rows.truncate(limit as usize);
        let last = rows
            .last()
            .map(|row| row.id.to_string())
            .unwrap_or_default();
        Some(
            ctx.cursors()
                .seal(principal, ADMIN_LIST_OP, query_fp, &json!(last))?,
        )
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(AdminJobItem::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit()
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(AdminJobPage { items, next_cursor })
}

pub(crate) fn require_instance_admin(principal: &Principal) -> Result<(), Problem> {
    if principal.household_id().is_none() && principal.is_instance_admin() {
        Ok(())
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

struct AdminJobTarget {
    household_id: Option<Uuid>,
    kind: String,
    dedup_key: Option<String>,
    automation_parent: Option<Uuid>,
    state: String,
}

type AdminJobIdentity = (Option<Uuid>, String, Option<String>, Option<Uuid>);

async fn lock_admin_job(
    tx: &mut stube_db::InstanceTx,
    id: Uuid,
    mutation: Mutation,
) -> Result<AdminJobTarget, Problem> {
    let initial: Option<AdminJobIdentity> = stube_sdk::db::sqlx::query_as(
        "SELECT household_id, kind, dedup_key, automation_parent \
             FROM core.jobs WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let (household_id, kind, dedup_key, automation_parent) =
        initial.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if matches!(mutation, Mutation::Retry)
        && let Some(dedup_key) = dedup_key.as_deref()
    {
        let household = household_id
            .map(stube_sdk::HouseholdId::from_uuid)
            .transpose()
            .map_err(|error| Problem::internal(&error))?;
        stube_jobs::runner::lock_retry_lineage(
            tx.conn(),
            household,
            &kind,
            dedup_key,
            automation_parent,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    }
    let state: Option<String> = stube_sdk::db::sqlx::query_scalar(
        "SELECT state::text FROM core.jobs WHERE household_id IS NOT DISTINCT FROM $1 \
         AND id = $2 FOR UPDATE",
    )
    .bind(household_id)
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(AdminJobTarget {
        household_id,
        kind,
        dedup_key,
        automation_parent,
        state: state.ok_or_else(|| Problem::core(CoreProblem::NotFound))?,
    })
}

async fn admin_retry_conflicts(
    tx: &mut stube_db::InstanceTx,
    id: Uuid,
    target: &AdminJobTarget,
) -> Result<bool, Problem> {
    let Some(dedup_key) = target.dedup_key.as_deref() else {
        return Ok(false);
    };
    stube_sdk::db::sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.jobs \
         WHERE household_id IS NOT DISTINCT FROM $1 AND kind = $2 AND dedup_key = $3 \
           AND automation_parent IS NOT DISTINCT FROM $4 \
           AND (state IN ('scheduled', 'pending') OR (id > $5 AND state = 'running'))) ",
    )
    .bind(target.household_id)
    .bind(&target.kind)
    .bind(dedup_key)
    .bind(target.automation_parent)
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn update_admin_job(
    tx: &mut stube_db::InstanceTx,
    id: Uuid,
    target: &AdminJobTarget,
    mutation: Mutation,
) -> Result<Option<AdminJobRecord>, Problem> {
    let item = match mutation {
        Mutation::Retry if target.state == "dead" || target.state == "cancelled" => {
            stube_sdk::db::sqlx::query_as(
                "UPDATE core.jobs SET state = 'scheduled', attempt = 0, error_code = NULL, \
                 cancel_requested = false, claim_token = NULL, lease_expires_at = NULL, \
                 run_at = now(), finished_at = NULL, updated_at = now() \
                 WHERE household_id IS NOT DISTINCT FROM $1 AND id = $2 \
                 RETURNING household_id, id, kind, queue, state::text AS state, priority, \
                   attempt, max_attempts, run_at, created_at, updated_at, finished_at, error_code",
            )
            .bind(target.household_id)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| retry_error(&error))?
        }
        Mutation::Cancel if target.state == "scheduled" || target.state == "pending" => {
            stube_sdk::db::sqlx::query_as(
                "UPDATE core.jobs SET state = 'cancelled', error_code = 'cancelled', \
                 finished_at = now(), updated_at = now() \
                 WHERE household_id IS NOT DISTINCT FROM $1 AND id = $2 \
                 RETURNING household_id, id, kind, queue, state::text AS state, priority, \
                   attempt, max_attempts, run_at, created_at, updated_at, finished_at, error_code",
            )
            .bind(target.household_id)
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
        }
        Mutation::Cancel if target.state == "running" => stube_sdk::db::sqlx::query_as(
            "UPDATE core.jobs SET cancel_requested = true, updated_at = now() \
             WHERE household_id IS NOT DISTINCT FROM $1 AND id = $2 \
             RETURNING household_id, id, kind, queue, state::text AS state, priority, \
               attempt, max_attempts, run_at, created_at, updated_at, finished_at, error_code",
        )
        .bind(target.household_id)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?,
        _ => return Err(Problem::core(CoreProblem::Conflict)),
    };
    Ok(item)
}

async fn admin_mutate(
    db: &stube_db::Db,
    principal: &Principal,
    id: Uuid,
    mutation: Mutation,
    completion: Option<&stube_gateway::IdempotencyCompletion>,
) -> Result<AdminJobItem, Problem> {
    require_instance_admin(principal)?;
    let mut tx = db
        .instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))?;
    let target = lock_admin_job(&mut tx, id, mutation).await?;
    refuse_purge_retry(mutation, &target.kind)?;
    if matches!(mutation, Mutation::Retry)
        && (target.state == "dead" || target.state == "cancelled")
        && admin_retry_conflicts(&mut tx, id, &target).await?
    {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let item = update_admin_job(&mut tx, id, &target, mutation)
        .await?
        .map(AdminJobItem::try_from)
        .transpose()?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if matches!(mutation, Mutation::Retry) {
        stube_sdk::db::sqlx::query("SELECT pg_notify('core_jobs', $1)")
            .bind(&item.queue)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&item).map_err(|error| Problem::internal(&error))?;
        completion
            .complete(
                tx.conn(),
                &StoredResponse {
                    status: 200,
                    headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                    body: Bytes::from(body),
                },
            )
            .await?;
    }
    tx.commit()
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(item)
}

/// The household's jobs of the kinds in `shown`, without their private payloads.
///
/// # Errors
///
/// Returns a problem when the principal lacks household access, a query parameter or
/// cursor is invalid, or the database or cursor sealer fails.
pub async fn list(
    ctx: &ModuleCtx,
    principal: &Principal,
    shown: &[String],
    query: &JobQuery,
) -> Result<JobPage, Problem> {
    let mut tx = household_tx(ctx, principal).await?;
    require_manage(ctx, principal, &mut tx, false).await?;
    let query_fp = stube_sdk::query_fingerprint(query)?;
    let after = match query.cursor.as_deref() {
        Some(cursor) => ctx
            .cursors()
            .open(principal, LIST_OP, query_fp, cursor)?
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(|| {
                Problem::validation([stube_sdk::FieldError::new(
                    "/cursor",
                    "the cursor is not valid for this request",
                )])
            })?,
        None => Uuid::nil(),
    };
    if let Some(state) = query.state.as_deref()
        && ![
            "scheduled",
            "pending",
            "running",
            "succeeded",
            "dead",
            "cancelled",
        ]
        .contains(&state)
    {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/state",
            "is not a job state",
        )]));
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(Problem::validation([stube_sdk::FieldError::new(
            "/limit",
            "must be between 1 and 100",
        )]));
    }
    let mut statement = stube_sdk::db::sqlx::QueryBuilder::<stube_sdk::db::sqlx::Postgres>::new(
        "SELECT id, kind, queue, state::text AS state, priority, attempt, max_attempts, \
         run_at, created_at, updated_at, finished_at, error_code \
         FROM core.jobs WHERE household_id = ",
    );
    statement
        .push_bind(tx.household())
        .push(" AND kind = ANY(")
        .push_bind(shown)
        .push(")");
    if query.cursor.is_some() {
        statement.push(" AND id < ").push_bind(after);
    }
    if let Some(state) = query.state.as_deref() {
        statement
            .push(" AND state = ")
            .push_bind(state)
            .push("::core.job_state");
    }
    if let Some(queue) = query.queue.as_deref() {
        statement.push(" AND queue = ").push_bind(queue);
    }
    if let Some(kind) = query.kind.as_deref() {
        statement.push(" AND kind = ").push_bind(kind);
    }
    let rows: Vec<JobRecord> = statement
        .push(" ORDER BY id DESC LIMIT ")
        .push_bind(i64::from(limit) + 1)
        .build_query_as()
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;

    let mut rows = rows;
    let next_cursor = if rows.len() > limit as usize {
        rows.truncate(limit as usize);
        let last = rows
            .last()
            .map(|row| row.id.to_string())
            .unwrap_or_default();
        Some(
            ctx.cursors()
                .seal(principal, LIST_OP, query_fp, &json!(last))?,
        )
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(JobItem::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    tx.commit().await?;
    Ok(JobPage { items, next_cursor })
}

/// One household job of a kind in `shown`, hidden when the caller cannot manage the
/// household.
///
/// # Errors
///
/// Returns `household-required` without a household and `not-found` when the caller
/// cannot manage the household, the job is outside it or its kind is not shown.
pub async fn get_job(
    ctx: &ModuleCtx,
    principal: &Principal,
    shown: &[String],
    id: Uuid,
) -> Result<JobItem, Problem> {
    let mut tx = household_tx(ctx, principal).await?;
    require_manage(ctx, principal, &mut tx, true).await?;
    let item: Option<JobRecord> = stube_sdk::db::sqlx::query_as(
        "SELECT id, kind, queue, state::text AS state, priority, attempt, max_attempts, \
           run_at, created_at, updated_at, finished_at, error_code \
         FROM core.jobs WHERE household_id = $1 AND id = $2 AND kind = ANY($3)",
    )
    .bind(tx.household())
    .bind(id)
    .bind(shown)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    item.map(JobItem::try_from)
        .transpose()?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

/// Retry a dead or cancelled job, resetting its attempt and error metadata.
///
/// # Errors
///
/// Returns `not-found` for a job outside the household or of a kind not in `shown`, and
/// `conflict` when its state or deduplication key prevents retrying.
pub async fn retry(
    ctx: &ModuleCtx,
    principal: &Principal,
    shown: &[String],
    id: Uuid,
) -> Result<JobItem, Problem> {
    mutate(ctx, principal, shown, id, Mutation::Retry, None).await
}

/// Cancel a scheduled, pending or running job.
///
/// # Errors
///
/// Returns `not-found` for a job outside the household or of a kind not in `shown`, and
/// `conflict` when its state does not allow cancellation.
pub async fn cancel(
    ctx: &ModuleCtx,
    principal: &Principal,
    shown: &[String],
    id: Uuid,
) -> Result<JobItem, Problem> {
    mutate(ctx, principal, shown, id, Mutation::Cancel, None).await
}

async fn household_tx(
    ctx: &ModuleCtx,
    principal: &Principal,
) -> Result<stube_sdk::scope::HouseholdTx, Problem> {
    let scope = TxScope::from_principal(principal)?;
    ctx.begin(&scope).await
}

async fn require_manage(
    ctx: &ModuleCtx,
    principal: &Principal,
    tx: &mut stube_sdk::scope::HouseholdTx,
    hide_denial: bool,
) -> Result<(), Problem> {
    let household = tx.household();
    let allowed = ctx
        .authz()?
        .check(
            tx,
            principal,
            "manage",
            &ObjectRef::new("core/household", household.uuid()),
        )
        .await?;
    if allowed {
        Ok(())
    } else if hide_denial {
        Err(Problem::core(CoreProblem::NotFound))
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

#[derive(Clone, Copy)]
enum Mutation {
    Retry,
    Cancel,
}

/// A purge deletes data, so it starts only from the owner's `DELETE …/data` (design
/// D14): a retry would let whoever manages jobs run it again, possibly after the module
/// was used again.
fn refuse_purge_retry(mutation: Mutation, kind: &str) -> Result<(), Problem> {
    if matches!(mutation, Mutation::Retry) && kind == crate::module_purge::PURGE_JOB {
        return Err(Problem::core(CoreProblem::Conflict)
            .with_detail("the household owner starts a module data purge again"));
    }
    Ok(())
}

async fn lock_and_load_mutation_job(
    tx: &mut stube_sdk::scope::HouseholdTx,
    shown: &[String],
    id: Uuid,
    mutation: Mutation,
) -> Result<(String, String, Option<String>, Option<Uuid>), Problem> {
    let household = tx.household();
    let initial: Option<(String, Option<String>, Option<Uuid>)> = stube_sdk::db::sqlx::query_as(
        "SELECT kind, dedup_key, automation_parent FROM core.jobs \
         WHERE household_id = $1 AND id = $2 AND kind = ANY($3)",
    )
    .bind(household)
    .bind(id)
    .bind(shown)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let (initial_kind, initial_dedup_key, initial_parent) =
        initial.ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if matches!(mutation, Mutation::Retry)
        && let Some(dedup_key) = initial_dedup_key
    {
        stube_jobs::runner::lock_retry_lineage(
            tx.conn(),
            Some(household),
            &initial_kind,
            &dedup_key,
            initial_parent,
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    }

    let job: Option<(String, String, Option<String>, Option<Uuid>)> =
        stube_sdk::db::sqlx::query_as(
            "SELECT state::text, kind, dedup_key, automation_parent FROM core.jobs \
             WHERE household_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(household)
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    job.ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

async fn retry_conflicts_with_active_duplicate(
    tx: &mut stube_sdk::scope::HouseholdTx,
    id: Uuid,
    kind: &str,
    dedup_key: &str,
    automation_parent: Option<Uuid>,
) -> Result<bool, Problem> {
    stube_sdk::db::sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.jobs \
         WHERE household_id = $1 AND kind = $2 AND dedup_key = $3 \
           AND automation_parent IS NOT DISTINCT FROM $4 \
           AND (state IN ('scheduled', 'pending') OR (id > $5 AND state = 'running'))) ",
    )
    .bind(tx.household())
    .bind(kind)
    .bind(dedup_key)
    .bind(automation_parent)
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn mutate(
    ctx: &ModuleCtx,
    principal: &Principal,
    shown: &[String],
    id: Uuid,
    mutation: Mutation,
    completion: Option<&stube_gateway::IdempotencyCompletion>,
) -> Result<JobItem, Problem> {
    let mut tx = household_tx(ctx, principal).await?;
    require_manage(ctx, principal, &mut tx, true).await?;
    let (state, kind, dedup_key, automation_parent) =
        lock_and_load_mutation_job(&mut tx, shown, id, mutation).await?;
    refuse_purge_retry(mutation, &kind)?;
    if matches!(mutation, Mutation::Retry)
        && (state == "dead" || state == "cancelled")
        && let Some(dedup_key) = dedup_key
        && retry_conflicts_with_active_duplicate(&mut tx, id, &kind, &dedup_key, automation_parent)
            .await?
    {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let result: Option<JobRecord> = match mutation {
        Mutation::Retry if state == "dead" || state == "cancelled" => {
            stube_sdk::db::sqlx::query_as(
                "UPDATE core.jobs SET state = 'scheduled', attempt = 0, \
                   error_code = NULL, cancel_requested = false, claim_token = NULL, \
                   lease_expires_at = NULL, run_at = now(), \
                   finished_at = NULL, updated_at = now() \
                 WHERE household_id = $1 AND id = $2 \
                 RETURNING id, kind, queue, state::text AS state, priority, attempt, \
                   max_attempts, run_at, created_at, updated_at, finished_at, error_code",
            )
            .bind(tx.household())
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| retry_error(&error))?
        }
        Mutation::Cancel if state == "scheduled" || state == "pending" => {
            stube_sdk::db::sqlx::query_as(
                "UPDATE core.jobs SET state = 'cancelled', error_code = 'cancelled', \
                   finished_at = now(), updated_at = now() WHERE household_id = $1 AND id = $2 \
                 RETURNING id, kind, queue, state::text AS state, priority, attempt, \
                   max_attempts, run_at, created_at, updated_at, finished_at, error_code",
            )
            .bind(tx.household())
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
        }
        Mutation::Cancel if state == "running" => stube_sdk::db::sqlx::query_as(
            "UPDATE core.jobs SET cancel_requested = true, updated_at = now() \
                 WHERE household_id = $1 AND id = $2 \
                 RETURNING id, kind, queue, state::text AS state, priority, attempt, \
                   max_attempts, run_at, created_at, updated_at, finished_at, error_code",
        )
        .bind(tx.household())
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?,
        _ => return Err(Problem::core(CoreProblem::Conflict)),
    };
    let item = result
        .map(JobItem::try_from)
        .transpose()?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if matches!(mutation, Mutation::Retry) {
        stube_sdk::db::sqlx::query("SELECT pg_notify('core_jobs', $1)")
            .bind(&item.queue)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&item).map_err(|error| Problem::internal(&error))?;
        completion
            .complete(
                tx.conn(),
                &StoredResponse {
                    status: 200,
                    headers: vec![("content-type".to_owned(), "application/json".to_owned())],
                    body: Bytes::from(body),
                },
            )
            .await?;
    }
    tx.commit().await?;
    Ok(item)
}

fn retry_error(error: &stube_sdk::db::sqlx::Error) -> Problem {
    if error
        .as_database_error()
        .and_then(|database| database.constraint())
        == Some("jobs_dedup")
    {
        Problem::core(CoreProblem::Conflict)
    } else {
        Problem::internal(error)
    }
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: HouseholdPrincipal,
    Query(query): Query<JobQuery>,
) -> Result<Json<JobPage>, Problem> {
    Ok(Json(
        list(&ctx, &principal, handle.household_kinds(), &query).await?,
    ))
}

async fn get_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
) -> Result<Json<JobItem>, Problem> {
    Ok(Json(
        get_job(&ctx, &principal, handle.household_kinds(), id).await?,
    ))
}

async fn retry_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<stube_gateway::IdempotencyCompletion>>,
) -> Result<Json<JobItem>, Problem> {
    let item = mutate(
        &ctx,
        &principal,
        handle.household_kinds(),
        id,
        Mutation::Retry,
        completion.as_ref().map(|Extension(value)| value),
    )
    .await?;
    Ok(Json(item))
}

async fn cancel_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<stube_gateway::IdempotencyCompletion>>,
) -> Result<Json<JobItem>, Problem> {
    let item = mutate(
        &ctx,
        &principal,
        handle.household_kinds(),
        id,
        Mutation::Cancel,
        completion.as_ref().map(|Extension(value)| value),
    )
    .await?;
    Ok(Json(item))
}

async fn admin_list_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
    Query(query): Query<AdminJobQuery>,
) -> Result<Json<AdminJobPage>, Problem> {
    Ok(Json(
        admin_list(&ctx, handle.db()?, &principal, &query).await?,
    ))
}

async fn admin_retry_route(
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<stube_gateway::IdempotencyCompletion>>,
) -> Result<Json<AdminJobItem>, Problem> {
    let item = admin_mutate(
        handle.db()?,
        &principal,
        id,
        Mutation::Retry,
        completion.as_ref().map(|Extension(value)| value),
    )
    .await?;
    Ok(Json(item))
}

async fn admin_cancel_route(
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<stube_gateway::IdempotencyCompletion>>,
) -> Result<Json<AdminJobItem>, Problem> {
    let item = admin_mutate(
        handle.db()?,
        &principal,
        id,
        Mutation::Cancel,
        completion.as_ref().map(|Extension(value)| value),
    )
    .await?;
    Ok(Json(item))
}

/// The household-admin job endpoints of `/api/v1`.
pub fn routes(handle: &InstanceApiHandle) -> Vec<RouteSpec> {
    let mut id = stube_sdk::openapi::openapi::path::Parameter::new("id");
    id.parameter_in = stube_sdk::openapi::openapi::path::ParameterIn::Path;
    id.description = Some("The job's UUID".to_owned());
    id.schema = Some(
        Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::Custom("uuid".to_owned())))
                .build(),
        )
        .into(),
    );
    let components = components();
    let list_op = ["state", "queue", "kind", "cursor", "limit"]
        .into_iter()
        .fold(
            OperationBuilder::new()
                .operation_id(Some("coreListJobs"))
                .tag("jobs"),
            |operation, name| operation.parameter(query_parameter(name)),
        )
        .response(
            "200",
            described(
                "A page of the household jobs that people asked for",
                "JobPage",
            ),
        )
        .response("400", problem_response("Invalid query parameters"))
        .build();
    [
        RouteSpec::new(
            1,
            Method::GET,
            "/jobs",
            get(list_route).layer(Extension(handle.clone())),
            list_op,
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_extra_scope("core:admin"))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::GET,
            "/jobs/{id}",
            get(get_route).layer(Extension(handle.clone())),
            OperationBuilder::new()
                .operation_id(Some("coreGetJob"))
                .tag("jobs")
                .parameter(id.clone())
                .response("200", described("A household job", "JobItem"))
                .response("400", problem_response("Invalid job id"))
                .response("404", problem_response("Job not found"))
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::GET).with_extra_scope("core:admin"))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::POST,
            "/jobs/{id}/retry",
            post(retry_route).layer(Extension(handle.clone())),
            OperationBuilder::new()
                .operation_id(Some("coreRetryJob"))
                .tag("jobs")
                .parameter(id.clone())
                .response("200", described("The retried job", "JobItem"))
                .response("400", problem_response("Invalid job id"))
                .response("404", problem_response("Job not found"))
                .response("409", problem_response("Job cannot be retried"))
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::POST).with_extra_scope("core:admin"))
        .with_components(components.clone()),
        RouteSpec::new(
            1,
            Method::POST,
            "/jobs/{id}/cancel",
            post(cancel_route).layer(Extension(handle.clone())),
            OperationBuilder::new()
                .operation_id(Some("coreCancelJob"))
                .tag("jobs")
                .parameter(id)
                .response(
                    "200",
                    described(
                        "The cancelled job, or a running job with cancellation requested",
                        "JobItem",
                    ),
                )
                .response("400", problem_response("Invalid job id"))
                .response("404", problem_response("Job not found"))
                .response("409", problem_response("Job cannot be cancelled"))
                .build(),
        )
        .with_meta(RouteMeta::rest(&Method::POST).with_extra_scope("core:admin"))
        .with_components(components),
    ]
    .into()
}

fn admin_routes(handle: &InstanceApiHandle) -> Vec<RouteSpec> {
    let mut id = stube_sdk::openapi::openapi::path::Parameter::new("id");
    id.parameter_in = stube_sdk::openapi::openapi::path::ParameterIn::Path;
    id.description = Some("The job's UUID".to_owned());
    id.schema = Some(
        Schema::Object(
            ObjectBuilder::new()
                .schema_type(Type::String)
                .format(Some(SchemaFormat::Custom("uuid".to_owned())))
                .build(),
        )
        .into(),
    );
    let components = admin_components();
    let list_op = ["household", "state", "queue", "kind", "cursor", "limit"]
        .into_iter()
        .fold(
            OperationBuilder::new()
                .operation_id(Some("coreAdminListJobs"))
                .tag("jobs")
                .response("200", described("A page of instance jobs", "AdminJobPage"))
                .response("400", problem_response("Invalid query parameters")),
            |operation, name| operation.parameter(query_parameter(name)),
        )
        .build();
    let list = RouteSpec::new(
        1,
        Method::GET,
        "/jobs",
        get(admin_list_route).layer(Extension(handle.clone())),
        list_op,
    )
    .with_meta(RouteMeta::rest(&Method::GET))
    .with_instance_admin()
    .with_components(components.clone());
    let retry = RouteSpec::new(
        1,
        Method::POST,
        "/jobs/{id}/retry",
        post(admin_retry_route).layer(Extension(handle.clone())),
        OperationBuilder::new()
            .operation_id(Some("coreAdminRetryJob"))
            .tag("jobs")
            .parameter(id.clone())
            .response("200", described("The retried job", "AdminJobItem"))
            .response("400", problem_response("Invalid job id"))
            .response("404", problem_response("Job not found"))
            .response("409", problem_response("Job cannot be retried"))
            .build(),
    )
    .with_meta(RouteMeta::rest(&Method::POST))
    .with_instance_admin()
    .with_components(components.clone());
    let cancel = RouteSpec::new(
        1,
        Method::POST,
        "/jobs/{id}/cancel",
        post(admin_cancel_route).layer(Extension(handle.clone())),
        OperationBuilder::new()
            .operation_id(Some("coreAdminCancelJob"))
            .tag("jobs")
            .parameter(id)
            .response(
                "200",
                described(
                    "The cancelled job, or a running job with cancellation requested",
                    "AdminJobItem",
                ),
            )
            .response("400", problem_response("Invalid job id"))
            .response("404", problem_response("Job not found"))
            .response("409", problem_response("Job cannot be cancelled"))
            .build(),
    )
    .with_meta(RouteMeta::rest(&Method::POST))
    .with_instance_admin()
    .with_components(components);
    vec![list, retry, cancel]
}

fn admin_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = components();
    components
        .schemas
        .insert("AdminJobItem".to_owned(), AdminJobItem::schema());
    components
        .schemas
        .insert("AdminJobPage".to_owned(), AdminJobPage::schema());
    components
}

pub(crate) fn query_parameter(name: &str) -> stube_sdk::openapi::openapi::path::Parameter {
    let mut parameter = stube_sdk::openapi::openapi::path::Parameter::new(name);
    parameter.parameter_in = stube_sdk::openapi::openapi::path::ParameterIn::Query;
    parameter.required = Required::False;
    parameter.description = Some(format!("Optional {name} filter or paging value"));
    let schema_type = if name == "limit" {
        Type::Integer
    } else {
        Type::String
    };
    let mut schema = ObjectBuilder::new().schema_type(schema_type);
    if name == "household" {
        schema = schema.format(Some(SchemaFormat::Custom("uuid".to_owned())));
    }
    parameter.schema = Some(Schema::Object(schema.build()).into());
    parameter
}

pub(crate) fn described(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

pub(crate) fn problem_response(description: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/problem+json".to_owned(),
        Content::new(Some(Ref::from_schema_name("Problem"))).into(),
    );
    response
}

fn components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("JobItem".to_owned(), JobItem::schema());
    components
        .schemas
        .insert("JobPage".to_owned(), JobPage::schema());
    components
}

/// Adds the household job routes to the core contribution set.
///
/// # Errors
///
/// Returns a module error if any route conflicts with an existing contribution.
pub fn contribute(
    contributions: &mut stube_sdk::Contributions,
    instance_handle: &InstanceApiHandle,
) -> Result<(), stube_sdk::ModuleError> {
    for route in routes(instance_handle)
        .into_iter()
        .chain(admin_routes(instance_handle))
    {
        contributions.add(route);
    }
    contributions.add(crate::instance_audit::route(instance_handle));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{InstanceApiHandle, routes};

    #[test]
    fn job_list_query_parameters_are_optional_in_openapi() {
        let route = routes(&InstanceApiHandle::default())
            .into_iter()
            .find(|route| route.path == "/jobs")
            .expect("job list route exists");
        let operation = serde_json::to_value(route.op).expect("job list operation serializes");
        let parameters = operation
            .get("parameters")
            .and_then(serde_json::Value::as_array)
            .expect("job list operation has parameters");

        assert_eq!(parameters.len(), 5);
        for parameter in parameters {
            assert_eq!(parameter["in"], "query");
            assert_eq!(parameter["required"], false);
        }
    }

    #[test]
    fn job_admin_documents_problem_responses_and_uuid_path_parameter() {
        let routes = routes(&InstanceApiHandle::default());
        let operation = |path: &str, method: &str| {
            let route = routes
                .iter()
                .find(|route| route.path == path && route.method.as_str() == method)
                .expect("job admin route exists");
            serde_json::to_value(&route.op).expect("job admin operation serializes")
        };
        let assert_problem_response = |operation: &serde_json::Value, status: &str| {
            assert_eq!(
                operation["responses"][status]["content"]["application/problem+json"]["schema"]["$ref"],
                "#/components/schemas/Problem",
                "{status} response is an RFC 9457 problem"
            );
        };

        let list = operation("/jobs", "GET");
        assert_problem_response(&list, "400");

        let get = operation("/jobs/{id}", "GET");
        assert_problem_response(&get, "400");
        assert_problem_response(&get, "404");
        assert_eq!(get["parameters"][0]["schema"]["format"], "uuid");

        let retry = operation("/jobs/{id}/retry", "POST");
        assert_problem_response(&retry, "400");
        assert_problem_response(&retry, "404");
        assert_problem_response(&retry, "409");

        let cancel = operation("/jobs/{id}/cancel", "POST");
        assert_problem_response(&cancel, "400");
        assert_problem_response(&cancel, "404");
        assert_problem_response(&cancel, "409");
        assert!(
            cancel["responses"]["200"]["description"]
                .as_str()
                .unwrap()
                .contains("cancellation requested")
        );
    }
}
