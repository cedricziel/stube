//! Read-only run history for one own workflow rule.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::db::sqlx::{self, AssertSqlSafe};
use stube_sdk::exports::ExportSink;
use stube_sdk::mcp::ToolCallCtx;
use stube_sdk::time::{OffsetDateTime, format_description::well_known::Rfc3339};
use stube_sdk::{
    AccountId, CoreProblem, FieldError, GlobalId, HouseholdId, HouseholdTx, ModuleCtx, Page,
    PageRequest, Principal, Problem, TxScope, query_fingerprint,
};
use uuid::Uuid;

use crate::MODULE;
use crate::rules::{self, Viewer};

mod contribute;
pub(super) use contribute::contribute;

pub(super) const RUNS_PATH: &str = "/rules/{id}/runs";
pub(super) const RUN_PATH: &str = "/runs/{id}";
const LIST_OP: &str = "workflows_list_runs";
const PAGE_MAX: u32 = 100;
const EXPORT_BATCH: i64 = 100;
const RUN_COLUMNS: &str =
    "id, rule_id, status, uncertain, created_at, updated_at, collection_id, list_id";

#[derive(Debug, Clone, sqlx::FromRow)]
struct RunRow {
    id: Uuid,
    rule_id: Uuid,
    status: String,
    uncertain: bool,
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

#[derive(Debug, Serialize)]
pub(super) struct VisibleRun {
    id: GlobalId,
    rule_id: GlobalId,
    available: bool,
    status: &'static str,
    reason: Option<&'static str>,
    uncertain: bool,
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

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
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

fn reason_for(status: &str, uncertain: bool) -> Option<&'static str> {
    match (status, uncertain) {
        ("cancelled", _) => Some("rule_changed"),
        ("stopped", _) => Some("access_ended"),
        ("failed", true) => Some("temporary_failure"),
        ("failed", false) => Some("not_accepted"),
        _ => None,
    }
}

impl RunView {
    fn from_row(row: &RunRow, available: bool) -> Result<Self, Problem> {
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
        let status = status_name(&row.status);
        let uncertain = status == "running" || (status != "succeeded" && row.uncertain);
        Ok(Self::Visible(VisibleRun {
            id,
            rule_id,
            available: true,
            status,
            reason: reason_for(status, uncertain),
            uncertain,
            created_at: format_time(row.created_at)?,
            updated_at: format_time(row.updated_at)?,
        }))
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
    let available = rows_available(ctx, &mut tx, Viewer::Actor(actor), &enabled, &rows).await?;
    let next = if more {
        rows.last().map(Keyset::from_row).transpose()?
    } else {
        None
    };
    let items = rows
        .into_iter()
        .zip(available)
        .map(|(row, available)| RunView::from_row(&row, available))
        .collect::<Result<Vec<_>, Problem>>()?;
    tx.commit().await?;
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
    let query = format!("SELECT {RUN_COLUMNS} FROM runs WHERE household_id = $1 AND id = $2");
    let row = sqlx::query_as::<_, RunRow>(AssertSqlSafe(query))
        .bind(scope.household())
        .bind(run_id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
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
    let available = available[0];
    tx.commit().await?;
    RunView::from_row(&row, available)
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
        tx.commit().await?;
        let count = rows.len();
        after = rows.last().map(|row| (row.created_at, row.id));
        for (row, available) in rows.iter().zip(available) {
            let view = RunView::from_row(row, available)?;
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
        _ => Err(missing()),
    }
}

#[cfg(test)]
mod tests;
