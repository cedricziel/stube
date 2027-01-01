//! Run history and guarded retry for one own workflow rule.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::db::sqlx::{self, AssertSqlSafe};
use stube_sdk::exports::ExportSink;
use stube_sdk::jobs::{ExecutionState, JobError, JobId};
use stube_sdk::mcp::{ToolCallCtx, ToolReplay};
use stube_sdk::time::{OffsetDateTime, format_description::well_known::Rfc3339};
use stube_sdk::{
    AccountId, CoreProblem, FieldError, GlobalId, HouseholdId, HouseholdTx, IdempotencyCompletion,
    ModuleCtx, Page, PageRequest, Principal, Problem, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::MODULE;
use crate::rules::{self, Viewer, complete_id, stored_id};

mod contribute;
pub(super) use contribute::contribute;

pub(super) const RUNS_PATH: &str = "/rules/{id}/runs";
pub(super) const RUN_PATH: &str = "/runs/{id}";
pub(super) const RETRY_PATH: &str = "/runs/{id}/retry";
const LIST_OP: &str = "workflows_list_runs";
const PAGE_MAX: u32 = 100;
const EXPORT_BATCH: i64 = 100;
const RUN_COLUMNS: &str = "id, rule_id, generation, status, uncertain, retries, refused, job_id, \
                           created_at, updated_at, collection_id, list_id";

#[derive(Debug, Clone, sqlx::FromRow)]
struct RunRow {
    id: Uuid,
    rule_id: Uuid,
    generation: i64,
    status: String,
    uncertain: bool,
    retries: i32,
    refused: bool,
    job_id: Option<Uuid>,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
    collection_id: Option<String>,
    list_id: Option<String>,
}

impl RunRow {
    fn targets(&self) -> Option<rules::Targets> {
        let collection = self.collection_id.as_deref()?;
        let list = self.list_id.as_deref()?;
        rules::stored_targets(Some(collection), Some(list))
    }
}

#[derive(Debug, Clone, Copy)]
struct Shown {
    status: &'static str,
    reason: Option<&'static str>,
    uncertain: bool,
}

impl Shown {
    fn normal(row: &RunRow) -> Self {
        let status = status_name(&row.status);
        let uncertain = status == "running" || (status != "succeeded" && row.uncertain);
        Self {
            status,
            reason: reason_for(status, uncertain, row.refused),
            uncertain,
        }
    }

    fn interrupted(row: &RunRow) -> Self {
        Self {
            status: "failed",
            reason: Some("interrupted"),
            uncertain: row.status == "running" || row.uncertain,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct VisibleRun {
    id: GlobalId,
    rule_id: GlobalId,
    available: bool,
    status: &'static str,
    reason: Option<&'static str>,
    uncertain: bool,
    can_retry: bool,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
pub(super) struct HiddenRun {
    id: GlobalId,
    rule_id: GlobalId,
    available: bool,
    status: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub(super) enum RunView {
    Visible(VisibleRun),
    Hidden(HiddenRun),
}

struct ResolvedRow {
    row: RunRow,
    state: Shown,
    available: bool,
    can_retry: bool,
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn conflict() -> Problem {
    Problem::core(CoreProblem::Conflict)
}

fn cursor_error() -> Problem {
    Problem::validation([FieldError::new(
        "/cursor",
        "the cursor is not valid for this rule's runs",
    )])
}

fn format_time(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))
}

fn status_name(status: &str) -> &'static str {
    match status {
        "pending" => "pending",
        "running" => "running",
        "succeeded" => "succeeded",
        "cancelled" => "cancelled",
        "stopped" => "stopped",
        _ => "failed",
    }
}

fn reason_for(status: &str, uncertain: bool, refused: bool) -> Option<&'static str> {
    match (status, uncertain, refused) {
        ("cancelled", _, _) => Some("rule_changed"),
        ("stopped", _, _) => Some("access_ended"),
        ("failed", true, false) => Some("temporary_failure"),
        ("failed", _, true) | ("failed", false, _) => Some("not_accepted"),
        _ => None,
    }
}

fn retryable_reason(reason: Option<&str>) -> bool {
    matches!(reason, Some("temporary_failure" | "interrupted"))
}

impl RunView {
    fn from_row(
        row: &RunRow,
        available: bool,
        state: Shown,
        can_retry: bool,
    ) -> Result<Self, Problem> {
        let id = GlobalId::from_parts(MODULE, "run", row.id)
            .map_err(|error| Problem::internal(&error))?;
        let rule_id = GlobalId::from_parts(MODULE, "rule", row.rule_id)
            .map_err(|error| Problem::internal(&error))?;
        if !available {
            return Ok(Self::Hidden(HiddenRun {
                id,
                rule_id,
                available: false,
                status: "stopped",
            }));
        }
        Ok(Self::Visible(VisibleRun {
            id,
            rule_id,
            available: true,
            status: state.status,
            reason: state.reason,
            uncertain: state.uncertain,
            can_retry,
            created_at: format_time(row.created_at)?,
            updated_at: format_time(row.updated_at)?,
        }))
    }

    fn from_resolved(resolved: &ResolvedRow) -> Result<Self, Problem> {
        Self::from_row(
            &resolved.row,
            resolved.available,
            resolved.state,
            resolved.can_retry,
        )
    }

    fn uuid(&self) -> Uuid {
        match self {
            Self::Visible(run) => run.id.uuid(),
            Self::Hidden(run) => run.id.uuid(),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Keyset {
    created_at: String,
    id: String,
}

impl Keyset {
    fn from_row(row: &RunRow) -> Result<Self, Problem> {
        Ok(Self {
            created_at: row
                .created_at
                .format(&Rfc3339)
                .map_err(|error| Problem::internal(&error))?,
            id: row.id.to_string(),
        })
    }

    fn parts(&self) -> Result<(OffsetDateTime, Uuid), Problem> {
        let created_at =
            OffsetDateTime::parse(&self.created_at, &Rfc3339).map_err(|_| cursor_error())?;
        let id = Uuid::parse_str(&self.id).map_err(|_| cursor_error())?;
        Ok((created_at, id))
    }
}

async fn load_run(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    run_id: Uuid,
) -> Result<Option<RunRow>, Problem> {
    let query = format!("SELECT {RUN_COLUMNS} FROM runs WHERE household_id = $1 AND id = $2");
    sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
        .bind(household)
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))
}

async fn page_rows(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    rule_id: Uuid,
    after: Option<(OffsetDateTime, Uuid)>,
    limit: i64,
) -> Result<Vec<RunRow>, Problem> {
    match after {
        None => {
            let query = format!(
                "SELECT {RUN_COLUMNS} FROM runs \
                 WHERE household_id = $1 AND rule_id = $2 \
                 ORDER BY created_at DESC, id DESC LIMIT $3"
            );
            sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
                .bind(household)
                .bind(rule_id)
                .bind(limit)
                .fetch_all(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))
        }
        Some((created_at, id)) => {
            let query = format!(
                "SELECT {RUN_COLUMNS} FROM runs \
                 WHERE household_id = $1 AND rule_id = $2 \
                   AND (created_at, id) < ($3::timestamptz, $4::uuid) \
                 ORDER BY created_at DESC, id DESC LIMIT $5"
            );
            sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
                .bind(household)
                .bind(rule_id)
                .bind(created_at)
                .bind(id)
                .bind(limit)
                .fetch_all(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))
        }
    }
}

async fn rows_available(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    viewer: Viewer<'_>,
    enabled: &BTreeSet<String>,
    rows: &[RunRow],
) -> Result<Vec<bool>, Problem> {
    let targets: Vec<Option<rules::Targets>> = rows.iter().map(RunRow::targets).collect();
    rules::targets_available(ctx, tx, viewer, enabled, &targets).await
}

async fn note_interrupted_runs(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    household: HouseholdId,
    rows: &mut [RunRow],
    available: &[bool],
) -> Result<Vec<bool>, Problem> {
    let mut interrupted = vec![false; rows.len()];
    let job_rows: Vec<usize> = (0..rows.len())
        .filter(|&index| {
            available[index]
                && matches!(rows[index].status.as_str(), "pending" | "running")
                && rows[index].job_id.is_some()
        })
        .collect();
    if job_rows.is_empty() {
        return Ok(interrupted);
    }
    let jobs = job_rows
        .iter()
        .map(|&index| {
            let id = rows[index]
                .job_id
                .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
            JobId::from_uuid(id).map_err(|error| Problem::internal(&error))
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    let service = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    let states = service
        .execution_states(tx, &jobs)
        .await
        .map_err(JobError::into_problem)?;
    let ended: Vec<usize> = job_rows
        .into_iter()
        .zip(states)
        .filter_map(|(index, state)| (state == ExecutionState::Ended).then_some(index))
        .collect();
    if ended.is_empty() {
        return Ok(interrupted);
    }
    let ids: Vec<Uuid> = ended.iter().map(|&index| rows[index].id).collect();
    let query = format!("SELECT {RUN_COLUMNS} FROM runs WHERE household_id = $1 AND id = ANY($2)");
    let refreshed: Vec<RunRow> = sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
        .bind(household)
        .bind(&ids)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut by_id: BTreeMap<Uuid, RunRow> =
        refreshed.into_iter().map(|row| (row.id, row)).collect();
    for &index in &ended {
        let retries = rows[index].retries;
        if let Some(row) = by_id.remove(&rows[index].id) {
            rows[index] = row;
        }
        if rows[index].retries == retries
            && matches!(rows[index].status.as_str(), "pending" | "running")
        {
            interrupted[index] = true;
        }
    }
    Ok(interrupted)
}

async fn resolve_rows(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    household: HouseholdId,
    rule_id: Uuid,
    mut rows: Vec<RunRow>,
    available: Vec<bool>,
) -> Result<Vec<ResolvedRow>, Problem> {
    let interrupted = note_interrupted_runs(ctx, tx, household, &mut rows, &available).await?;
    let states: Vec<Shown> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            if interrupted[index] {
                Shown::interrupted(row)
            } else {
                Shown::normal(row)
            }
        })
        .collect();
    let mut can_retry = vec![false; rows.len()];
    let candidates: Vec<usize> = (0..rows.len())
        .filter(|&index| {
            available[index]
                && rows[index].job_id.is_some()
                && retryable_reason(states[index].reason)
        })
        .collect();
    if !candidates.is_empty() {
        let rule: Option<(bool, i64)> = sqlx::query_as(
            "SELECT enabled, generation FROM rules WHERE household_id = $1 AND id = $2",
        )
        .bind(household)
        .bind(rule_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        if let Some((enabled, generation)) = rule {
            for &index in &candidates {
                can_retry[index] = enabled && generation == rows[index].generation;
            }
        }
    }
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(index, row)| ResolvedRow {
            row,
            state: states[index],
            available: available[index],
            can_retry: can_retry[index],
        })
        .collect())
}

pub(super) async fn list(
    ctx: &ModuleCtx,
    actor: &Principal,
    rule_id: Uuid,
    request: PageRequest,
) -> Result<Page<RunView>, Problem> {
    let Some(account) = actor.account_id() else {
        return Err(missing());
    };
    let fingerprint = query_fingerprint(&json!({"rule_id": rule_id}))?;
    let after: Option<(OffsetDateTime, Uuid)> = match &request.cursor {
        None => None,
        Some(cursor) => {
            let keyset: Keyset =
                serde_json::from_value(ctx.cursors().open(actor, LIST_OP, fingerprint, cursor)?)
                    .map_err(|_| cursor_error())?;
            Some(keyset.parts()?)
        }
    };
    let limit = request
        .limit
        .unwrap_or(stube_sdk::page::DEFAULT_LIMIT)
        .clamp(1, PAGE_MAX);
    let limit_usize = usize::try_from(limit).unwrap_or(PAGE_MAX as usize);
    let scope = TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    rules::owned_rule(ctx, &mut tx, actor, &account, rule_id, false).await?;
    let mut rows = page_rows(
        &mut tx,
        scope.household(),
        rule_id,
        after,
        i64::from(limit) + 1,
    )
    .await?;
    let more = rows.len() > limit_usize;
    rows.truncate(limit_usize);
    let next = if more {
        rows.last().map(Keyset::from_row).transpose()?
    } else {
        None
    };
    let available = rows_available(ctx, &mut tx, Viewer::Actor(actor), &enabled, &rows).await?;
    let resolved = resolve_rows(ctx, &mut tx, scope.household(), rule_id, rows, available).await?;
    tx.commit().await?;
    let items = resolved
        .iter()
        .map(RunView::from_resolved)
        .collect::<Result<Vec<_>, Problem>>()?;
    let next_cursor = next
        .map(|keyset| {
            let value = serde_json::to_value(keyset).map_err(|error| Problem::internal(&error))?;
            ctx.cursors().seal(actor, LIST_OP, fingerprint, &value)
        })
        .transpose()?;
    Ok(Page { items, next_cursor })
}

pub(super) async fn read(
    ctx: &ModuleCtx,
    actor: &Principal,
    run_id: Uuid,
) -> Result<RunView, Problem> {
    let Some(account) = actor.account_id() else {
        return Err(missing());
    };
    let scope = TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let Some(row) = load_run(&mut tx, scope.household(), run_id).await? else {
        return Err(missing());
    };
    rules::owned_rule(ctx, &mut tx, actor, &account, row.rule_id, false).await?;
    let available = rows_available(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        std::slice::from_ref(&row),
    )
    .await?;
    let rule_id = row.rule_id;
    let resolved = resolve_rows(
        ctx,
        &mut tx,
        scope.household(),
        rule_id,
        vec![row],
        available,
    )
    .await?;
    tx.commit().await?;
    let Some(resolved) = resolved.first() else {
        return Err(missing());
    };
    RunView::from_resolved(resolved)
}

fn retryable_run(row: &RunRow, job_ended: bool) -> bool {
    if row.refused {
        return false;
    }
    match row.status.as_str() {
        "failed" => row.uncertain,
        "pending" | "running" => job_ended,
        _ => false,
    }
}

async fn lock_retry_target(
    tx: &mut HouseholdTx,
    household: HouseholdId,
    rule_id: Uuid,
    run_id: Uuid,
    job_uuid: Uuid,
) -> Result<RunRow, Problem> {
    let locked_rule: Option<(bool, i64)> = sqlx::query_as(
        "SELECT enabled, generation FROM m_workflows.rules \
         WHERE household_id = $1 AND id = $2 FOR SHARE",
    )
    .bind(household)
    .bind(rule_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((rule_enabled, rule_generation)) = locked_rule else {
        return Err(missing());
    };
    let query =
        format!("SELECT {RUN_COLUMNS} FROM runs WHERE household_id = $1 AND id = $2 FOR UPDATE");
    let locked = sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
        .bind(household)
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let Some(locked) = locked else {
        return Err(missing());
    };
    if !rule_enabled
        || rule_generation != locked.generation
        || locked.job_id != Some(job_uuid)
        || locked.refused
        || !retryable_run(&locked, true)
    {
        return Err(conflict());
    }
    Ok(locked)
}

pub(super) async fn retry(
    ctx: &ModuleCtx,
    actor: &Principal,
    run_id: Uuid,
    completion: Option<&IdempotencyCompletion>,
) -> Result<RunView, Problem> {
    let Some(account) = actor.account_id() else {
        return Err(missing());
    };
    let scope = TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let Some(row) = load_run(&mut tx, scope.household(), run_id).await? else {
        return Err(missing());
    };
    let rule = rules::owned_rule(ctx, &mut tx, actor, &account, row.rule_id, false).await?;
    let target_available = rules::targets_available(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        &[row.targets()],
    )
    .await?;
    if !target_available[0] {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    if !rule.enabled || rule.generation != row.generation {
        return Err(conflict());
    }
    let Some(job_uuid) = row.job_id else {
        return Err(conflict());
    };
    let job = JobId::from_uuid(job_uuid).map_err(|error| Problem::internal(&error))?;
    let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    let job_ended = if matches!(row.status.as_str(), "pending" | "running") {
        let states = jobs
            .execution_states(&mut tx, std::slice::from_ref(&job))
            .await
            .map_err(JobError::into_problem)?;
        states[0] == ExecutionState::Ended
    } else {
        false
    };
    if !retryable_run(&row, job_ended) {
        return Err(conflict());
    }
    match jobs.repeat_execution(&mut tx, job).await {
        Ok(()) => {}
        Err(JobError::NotFound) => return Err(conflict()),
        Err(error) => return Err(error.into_problem()),
    }

    let locked =
        lock_retry_target(&mut tx, scope.household(), row.rule_id, run_id, job_uuid).await?;

    let was_running = locked.status == "running";
    let query = format!(
        "UPDATE runs SET status = 'pending', retries = retries + 1, \
                uncertain = uncertain OR $3, updated_at = now() \
         WHERE household_id = $1 AND id = $2 RETURNING {RUN_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
        .bind(scope.household())
        .bind(run_id)
        .bind(was_running)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let state = Shown::normal(&updated);
    let view = RunView::from_row(&updated, true, state, false)?;
    let id =
        GlobalId::from_parts(MODULE, "run", run_id).map_err(|error| Problem::internal(&error))?;
    complete_id(completion, tx.conn(), id, 200).await?;
    tx.commit().await?;
    Ok(view)
}

pub(super) async fn replay(
    ctx: &ModuleCtx,
    actor: &Principal,
    saved: &Value,
) -> Result<RunView, Problem> {
    read(ctx, actor, stored_id(saved, "run")?).await
}

pub(super) async fn export_rule_runs(
    ctx: &ModuleCtx,
    scope: &TxScope,
    out: &mut dyn ExportSink,
    enabled: &BTreeSet<String>,
    account: AccountId,
    rule_id: Uuid,
) -> Result<(), Problem> {
    let mut after: Option<(OffsetDateTime, Uuid)> = None;
    loop {
        let mut tx = ctx.begin(scope).await?;
        let rows = page_rows(&mut tx, scope.household(), rule_id, after, EXPORT_BATCH).await?;
        if rows.is_empty() {
            tx.commit().await?;
            break;
        }
        let available =
            rows_available(ctx, &mut tx, Viewer::Account(account), enabled, &rows).await?;
        let resolved =
            resolve_rows(ctx, &mut tx, scope.household(), rule_id, rows, available).await?;
        tx.commit().await?;
        let count = resolved.len();
        after = resolved
            .last()
            .map(|resolved| (resolved.row.created_at, resolved.row.id));
        for resolved in &resolved {
            let view = RunView::from_resolved(resolved)?;
            let bytes =
                serde_json::to_vec_pretty(&view).map_err(|error| Problem::internal(&error))?;
            out.file(&format!("workflows/runs/{}.json", view.uuid()))
                .await?
                .write_all(&bytes)?;
        }
        if count < usize::try_from(EXPORT_BATCH).unwrap_or(usize::MAX) {
            break;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListRunsInput {
    rule_id: Uuid,
    limit: Option<u32>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GetRunInput {
    id: Uuid,
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    match action {
        "list_runs" => {
            let input: ListRunsInput =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let request = PageRequest {
                cursor: input.cursor,
                limit: input.limit,
            };
            let page = list(ctx, call.principal(), input.rule_id, request).await?;
            serde_json::to_value(page).map_err(|error| Problem::internal(&error))
        }
        "get_run" => {
            let GetRunInput { id } =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let view = read(ctx, call.principal(), id).await?;
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "retry_run" => {
            let GetRunInput { id } =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let view = match call.replay() {
                Some(ToolReplay::Stored(value)) => replay(ctx, call.principal(), value).await?,
                Some(ToolReplay::Execute(ticket)) => {
                    retry(ctx, call.principal(), id, Some(ticket)).await?
                }
                None => retry(ctx, call.principal(), id, None).await?,
            };
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        _ => Err(missing()),
    }
}

#[cfg(test)]
mod tests;
