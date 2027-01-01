//! Create, read and list owner-only rules without activating them.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, FieldError, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx, Page,
    PageRequest, Principal, Problem, StoredResponse,
    authz::{AuthzError, MAX_BATCH, ObjectRef, SubjectRef, TupleKey, TupleWrite},
    db::sqlx::{self, AssertSqlSafe},
    exports::ExportSink,
    mcp::{ToolCallCtx, ToolReplay},
    query_fingerprint,
    records::{ComparisonApproval, ComparisonCheck, ComparisonSource},
    time::OffsetDateTime,
};
use uuid::Uuid;

use crate::{ACTION, MODULE};

mod contribute;
pub(super) use contribute::contribute;

pub(super) const PATH: &str = "/rules";
pub(super) const ITEM: &str = "/rules/{id}";
pub(super) const DISABLE: &str = "/rules/{id}/disable";
pub(super) const ENABLE: &str = "/rules/{id}/enable";
const LIST_OP: &str = "workflows_list";
const DRAFT_LABEL_MAX: usize = 200;
const PAGE_MAX: u32 = 100;
pub(super) const RULE_COLUMNS: &str = "id, binding_id, generation, label, \
                                       collection_id, row_id, stock_field_id, minimum_field_id, \
                                       list_id, enabled, revision, updated_at";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewRule {
    collection_id: GlobalId,
    row_id: GlobalId,
    stock_field_id: GlobalId,
    minimum_field_id: GlobalId,
    list_id: GlobalId,
    label: String,
}

impl fmt::Debug for NewRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("NewRule(..)")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateRule {
    id: Uuid,
    revision: i64,
    collection_id: GlobalId,
    row_id: GlobalId,
    stock_field_id: GlobalId,
    minimum_field_id: GlobalId,
    list_id: GlobalId,
    label: String,
}

impl fmt::Debug for UpdateRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("UpdateRule(..)")
    }
}

impl UpdateRule {
    fn into_rule(self) -> NewRule {
        NewRule {
            collection_id: self.collection_id,
            row_id: self.row_id,
            stock_field_id: self.stock_field_id,
            minimum_field_id: self.minimum_field_id,
            list_id: self.list_id,
            label: self.label,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Uuid,
    revision: i64,
}

impl fmt::Debug for Change {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Change(..)")
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Get {
    id: Uuid,
}

#[derive(Serialize)]
struct RuleView {
    id: GlobalId,
    revision: i64,
    enabled: bool,
    available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    collection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stock_field_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    minimum_field_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    list_id: Option<String>,
}

impl fmt::Debug for RuleView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuleView")
            .field("id", &self.id)
            .field("revision", &self.revision)
            .field("enabled", &self.enabled)
            .field("available", &self.available)
            .finish_non_exhaustive()
    }
}

impl RuleView {
    fn from_row(row: RuleRow, available: bool) -> Result<Self, Problem> {
        let id = GlobalId::from_parts(MODULE, "rule", row.id)
            .map_err(|error| Problem::internal(&error))?;
        let (label, collection_id, row_id, stock_field_id, minimum_field_id, list_id) = if available
        {
            (
                Some(row.label),
                row.collection_id,
                row.row_id,
                row.stock_field_id,
                row.minimum_field_id,
                Some(row.list_id),
            )
        } else {
            (None, None, None, None, None, None)
        };
        Ok(Self {
            id,
            revision: row.revision,
            enabled: row.enabled,
            available,
            label,
            collection_id,
            row_id,
            stock_field_id,
            minimum_field_id,
            list_id,
        })
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct RuleRow {
    pub(super) id: Uuid,
    pub(super) binding_id: Option<Uuid>,
    pub(super) generation: i64,
    pub(super) label: String,
    collection_id: Option<String>,
    row_id: Option<String>,
    stock_field_id: Option<String>,
    minimum_field_id: Option<String>,
    list_id: String,
    pub(super) enabled: bool,
    pub(super) revision: i64,
    pub(super) updated_at: OffsetDateTime,
}

impl fmt::Debug for RuleRow {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuleRow")
            .field("id", &self.id)
            .field("enabled", &self.enabled)
            .field("revision", &self.revision)
            .finish_non_exhaustive()
    }
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn clean_label(label: &str) -> Result<String, Problem> {
    let label = label.trim();
    if !(1..=DRAFT_LABEL_MAX).contains(&label.chars().count())
        || label.chars().any(char::is_control)
    {
        return Err(Problem::validation([FieldError::new(
            "/label",
            "Use 1 to 200 characters without control characters.",
        )]));
    }
    Ok(label.to_owned())
}

/// The action input shared by creation and the later activation.
pub(crate) fn action_input(list_id: &GlobalId, label: &str) -> Value {
    json!({"list_id": list_id.to_string(), "label": label})
}

fn approved_scopes() -> Vec<String> {
    let owner = ACTION.split_once('.').map_or(ACTION, |(owner, _)| owner);
    vec![format!("{owner}:write")]
}

fn activation_matches(row: &RuleRow, label: &str, input: &NewRule) -> bool {
    let collection = input.collection_id.to_string();
    let row_id = input.row_id.to_string();
    let stock = input.stock_field_id.to_string();
    let minimum = input.minimum_field_id.to_string();
    let list = input.list_id.to_string();
    row.label == label
        && row.collection_id.as_deref() == Some(collection.as_str())
        && row.row_id.as_deref() == Some(row_id.as_str())
        && row.stock_field_id.as_deref() == Some(stock.as_str())
        && row.minimum_field_id.as_deref() == Some(minimum.as_str())
        && row.list_id == list
}

fn check_activation(
    row: &RuleRow,
    revision: i64,
    label: &str,
    input: &NewRule,
) -> Result<(), Problem> {
    if row.enabled || row.revision != revision || !activation_matches(row, label, input) {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    Ok(())
}

fn selected_source(input: &NewRule) -> ComparisonSource {
    ComparisonSource {
        collection: input.collection_id.clone(),
        row: input.row_id.clone(),
        stock: input.stock_field_id.clone(),
        minimum: input.minimum_field_id.clone(),
    }
}

async fn create_rule(
    ctx: &ModuleCtx,
    actor: &Principal,
    input: NewRule,
    completion: Option<&IdempotencyCompletion>,
) -> Result<RuleView, Problem> {
    let label = clean_label(&input.label)?;
    let source = selected_source(&input);
    let check = ComparisonCheck {
        source,
        action: ACTION.to_owned(),
        target: input.list_id.clone(),
        input: action_input(&input.list_id, &label),
    };
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let approvals = ctx
        .comparison_approvals()
        .map_err(|error| Problem::internal(&error))?;
    let mut tx = ctx.begin(&scope).await?;
    approvals.check(actor, &mut tx, &check).await?;
    let account = actor
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO rules \
         (household_id, id, owner_account_id, binding_id, generation, label, \
          collection_id, row_id, stock_field_id, minimum_field_id, list_id, \
          approved_scopes, enabled, revision) \
         VALUES ($1, $2, $3, NULL, 1, $4, $5, $6, $7, $8, $9, ARRAY[]::text[], false, 1)",
    )
    .bind(tx.household())
    .bind(id)
    .bind(account.uuid())
    .bind(&label)
    .bind(input.collection_id.to_string())
    .bind(input.row_id.to_string())
    .bind(input.stock_field_id.to_string())
    .bind(input.minimum_field_id.to_string())
    .bind(input.list_id.to_string())
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let owner = TupleKey::new(
        ObjectRef::new("workflows/rule", id),
        "owner",
        SubjectRef::new("core/account", account.uuid()),
    );
    ctx.authz()?
        .write(&mut tx, actor, &[TupleWrite::permanent(owner)], &[])
        .await?;
    let view = RuleView::from_row(
        RuleRow {
            id,
            binding_id: None,
            generation: 1,
            label,
            collection_id: Some(input.collection_id.to_string()),
            row_id: Some(input.row_id.to_string()),
            stock_field_id: Some(input.stock_field_id.to_string()),
            minimum_field_id: Some(input.minimum_field_id.to_string()),
            list_id: input.list_id.to_string(),
            enabled: false,
            revision: 1,
            updated_at: OffsetDateTime::now_utc(),
        },
        true,
    )?;
    if let Some(ticket) = completion {
        // A replay only needs the rule ID; never keep the label or source IDs.
        let saved = StoredResponse {
            status: 201,
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&json!({"id": view.id}))
                .map_err(|error| Problem::internal(&error))?
                .into(),
        };
        ticket.complete(tx.conn(), &saved).await?;
    }
    tx.commit().await?;
    Ok(view)
}

async fn complete_rule_id(
    ticket: Option<&IdempotencyCompletion>,
    conn: &mut sqlx::PgConnection,
    id: GlobalId,
    status: u16,
) -> Result<(), Problem> {
    let Some(ticket) = ticket else {
        return Ok(());
    };
    let headers = if status == 204 {
        Vec::new()
    } else {
        vec![("content-type".into(), "application/json".into())]
    };
    let saved = StoredResponse {
        status,
        headers,
        body: serde_json::to_vec(&json!({"id": id}))
            .map_err(|error| Problem::internal(&error))?
            .into(),
    };
    ticket.complete(conn, &saved).await
}

fn rule_id(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts(MODULE, "rule", id).map_err(|error| Problem::internal(&error))
}

async fn update_rule(
    ctx: &ModuleCtx,
    actor: &Principal,
    id: Uuid,
    revision: i64,
    input: NewRule,
    completion: Option<&IdempotencyCompletion>,
) -> Result<RuleView, Problem> {
    let account = actor.account_id().ok_or_else(missing)?;
    let label = clean_label(&input.label)?;
    let source = selected_source(&input);
    let check = ComparisonCheck {
        source,
        action: ACTION.to_owned(),
        target: input.list_id.clone(),
        input: action_input(&input.list_id, &label),
    };
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let approvals = ctx
        .comparison_approvals()
        .map_err(|error| Problem::internal(&error))?;
    approvals.check(actor, &mut tx, &check).await?;
    let row = lock_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    if row.enabled || row.revision != revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let collection = input.collection_id.to_string();
    let row_ref = input.row_id.to_string();
    let stock = input.stock_field_id.to_string();
    let minimum = input.minimum_field_id.to_string();
    let list = input.list_id.to_string();
    let changed = row.label != label
        || row.collection_id.as_deref() != Some(collection.as_str())
        || row.row_id.as_deref() != Some(row_ref.as_str())
        || row.stock_field_id.as_deref() != Some(stock.as_str())
        || row.minimum_field_id.as_deref() != Some(minimum.as_str())
        || row.list_id != list;
    let generation = if changed {
        row.generation + 1
    } else {
        row.generation
    };
    let query = format!(
        "UPDATE rules SET label = $2, collection_id = $3, row_id = $4, \
                stock_field_id = $5, minimum_field_id = $6, list_id = $7, \
                generation = $8, revision = revision + 1, updated_at = now() \
         WHERE id = $1 RETURNING {RULE_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
        .bind(id)
        .bind(&label)
        .bind(&collection)
        .bind(&row_ref)
        .bind(&stock)
        .bind(&minimum)
        .bind(&list)
        .bind(generation)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let allowed = availability(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        std::slice::from_ref(&updated),
    )
    .await?;
    let view = RuleView::from_row(updated, allowed[0])?;
    complete_rule_id(completion, tx.conn(), view.id.clone(), 200).await?;
    tx.commit().await?;
    Ok(view)
}

pub(super) async fn owned_rule(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    actor: &Principal,
    account: &stube_sdk::AccountId,
    id: Uuid,
    lock: bool,
) -> Result<RuleRow, Problem> {
    let suffix = if lock { " FOR UPDATE" } else { "" };
    let query = format!(
        "SELECT {RULE_COLUMNS} FROM rules \
         WHERE id = $1 AND owner_account_id = $2{suffix}"
    );
    let row = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        return Err(missing());
    };
    let object = ObjectRef::new("workflows/rule", row.id);
    let managed = check_manage(ctx, tx, actor, &[object]).await?;
    if managed != [true] {
        return Err(missing());
    }
    Ok(row)
}

async fn lock_owned_rule(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    actor: &Principal,
    account: &stube_sdk::AccountId,
    id: Uuid,
) -> Result<RuleRow, Problem> {
    owned_rule(ctx, tx, actor, account, id, true).await
}

async fn initial_owned_rule(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    actor: &Principal,
    account: &stube_sdk::AccountId,
    id: Uuid,
) -> Result<RuleRow, Problem> {
    owned_rule(ctx, tx, actor, account, id, false).await
}

async fn disable_binding(
    ctx: &ModuleCtx,
    actor: &Principal,
    tx: &mut HouseholdTx,
    binding: Uuid,
    generation: i64,
) -> Result<(), Problem> {
    let approvals = ctx
        .comparison_approvals()
        .map_err(|error| Problem::internal(&error))?;
    match approvals
        .disable(actor, tx, binding, generation, crate::PANTRY)
        .await
    {
        Ok(()) => Ok(()),
        Err(problem) if problem.type_uri() == CoreProblem::PreconditionFailed.type_uri() => {
            Err(Problem::core(CoreProblem::Conflict))
        }
        Err(problem) => Err(problem),
    }
}

async fn disable_rule(
    ctx: &ModuleCtx,
    actor: &Principal,
    id: Uuid,
    revision: i64,
    completion: Option<&IdempotencyCompletion>,
) -> Result<RuleView, Problem> {
    let account = actor.account_id().ok_or_else(missing)?;
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let initial = initial_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    if let Some(binding) = initial.binding_id {
        disable_binding(ctx, actor, &mut tx, binding, initial.generation).await?;
    }
    let row = lock_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    if row.revision != revision
        || row.binding_id != initial.binding_id
        || row.generation != initial.generation
    {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    let updated = if row.enabled {
        let query = format!(
            "UPDATE rules SET enabled = false, binding_id = NULL, approved_scopes = ARRAY[]::text[], \
                    revision = revision + 1, updated_at = now() \
             WHERE id = $1 RETURNING {RULE_COLUMNS}"
        );
        sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
    } else {
        row
    };
    let allowed = availability(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        std::slice::from_ref(&updated),
    )
    .await?;
    let view = RuleView::from_row(updated, allowed[0])?;
    complete_rule_id(completion, tx.conn(), view.id.clone(), 200).await?;
    tx.commit().await?;
    Ok(view)
}

async fn enable_rule(
    ctx: &ModuleCtx,
    actor: &Principal,
    id: Uuid,
    revision: i64,
    input: NewRule,
    completion: Option<&IdempotencyCompletion>,
) -> Result<RuleView, Problem> {
    let account = actor.account_id().ok_or_else(missing)?;
    let label = clean_label(&input.label)?;
    let source = selected_source(&input);
    let action_input = action_input(&input.list_id, &label);
    let check = ComparisonCheck {
        source: source.clone(),
        action: ACTION.to_owned(),
        target: input.list_id.clone(),
        input: action_input.clone(),
    };
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let initial = initial_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    check_activation(&initial, revision, &label, &input)?;
    let approvals = ctx
        .comparison_approvals()
        .map_err(|error| Problem::internal(&error))?;
    approvals.check(actor, &mut tx, &check).await?;
    let binding = Uuid::now_v7();
    let generation = initial.generation + 1;
    approvals
        .bind(actor, &mut tx, &source, binding, generation, crate::PANTRY)
        .await?;
    let approval = ComparisonApproval {
        rule: rule_id(id)?,
        generation,
        binding,
        consumer: crate::PANTRY.to_owned(),
        source,
        action: ACTION.to_owned(),
        target: input.list_id.clone(),
        input: action_input,
    };
    approvals.confirm(actor, &mut tx, approval).await?;
    let row = lock_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    check_activation(&row, revision, &label, &input)?;
    let query = format!(
        "UPDATE rules SET enabled = true, binding_id = $2, generation = $3, \
                approved_scopes = $4, revision = revision + 1, updated_at = now() \
         WHERE id = $1 RETURNING {RULE_COLUMNS}"
    );
    let updated = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
        .bind(id)
        .bind(binding)
        .bind(generation)
        .bind(approved_scopes())
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let allowed = availability(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        std::slice::from_ref(&updated),
    )
    .await?;
    let view = RuleView::from_row(updated, allowed[0])?;
    complete_rule_id(completion, tx.conn(), view.id.clone(), 200).await?;
    tx.commit().await?;
    Ok(view)
}

async fn delete_rule(
    ctx: &ModuleCtx,
    actor: &Principal,
    id: Uuid,
    revision: i64,
    completion: Option<&IdempotencyCompletion>,
) -> Result<(), Problem> {
    let account = actor.account_id().ok_or_else(missing)?;
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let mut tx = ctx.begin(&scope).await?;
    let initial = initial_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    if let Some(binding) = initial.binding_id {
        disable_binding(ctx, actor, &mut tx, binding, initial.generation).await?;
    }
    let row = lock_owned_rule(ctx, &mut tx, actor, &account, id).await?;
    if row.revision != revision
        || row.binding_id != initial.binding_id
        || row.generation != initial.generation
    {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    sqlx::query("DELETE FROM rules WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    ctx.authz()?
        .remove_object(&mut tx, actor, &ObjectRef::new("workflows/rule", id))
        .await?;
    complete_rule_id(completion, tx.conn(), rule_id(id)?, 204).await?;
    tx.commit().await?;
    Ok(())
}

async fn check_manage(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    actor: &Principal,
    objects: &[ObjectRef],
) -> Result<Vec<bool>, Problem> {
    if objects.is_empty() {
        return Ok(Vec::new());
    }
    Ok(ctx
        .authz()?
        .check_batch(tx, actor, "manage", objects)
        .await?)
}

async fn read(ctx: &ModuleCtx, actor: &Principal, id: Uuid) -> Result<RuleView, Problem> {
    let Some(account) = actor.account_id() else {
        return Err(missing());
    };
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let query = format!("SELECT {RULE_COLUMNS} FROM rules WHERE id = $1 AND owner_account_id = $2");
    let row = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
        .bind(id)
        .bind(account.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let Some(row) = row else {
        return Err(missing());
    };
    let object = ObjectRef::new("workflows/rule", row.id);
    let allowed = check_manage(ctx, &mut tx, actor, &[object]).await?;
    if allowed != [true] {
        return Err(missing());
    }
    let available = availability(
        ctx,
        &mut tx,
        Viewer::Actor(actor),
        &enabled,
        std::slice::from_ref(&row),
    )
    .await?;
    tx.commit().await?;
    RuleView::from_row(row, available[0])
}

async fn list(
    ctx: &ModuleCtx,
    actor: &Principal,
    request: PageRequest,
) -> Result<Page<RuleView>, Problem> {
    let Some(account) = actor.account_id() else {
        return Ok(Page {
            items: Vec::new(),
            next_cursor: None,
        });
    };
    let fingerprint = query_fingerprint(&json!({}))?;
    let after: Option<Uuid> = match &request.cursor {
        None => None,
        Some(cursor) => Some(
            serde_json::from_value(ctx.cursors().open(actor, LIST_OP, fingerprint, cursor)?)
                .map_err(|_| Problem::core(CoreProblem::Validation))?,
        ),
    };
    let limit = request
        .limit
        .unwrap_or(stube_sdk::page::DEFAULT_LIMIT)
        .clamp(1, PAGE_MAX);
    let limit_usize = usize::try_from(limit).unwrap_or(PAGE_MAX as usize);
    let scope = stube_sdk::TxScope::from_principal(actor)?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut tx = ctx.begin(&scope).await?;
    let query = format!(
        "SELECT {RULE_COLUMNS} FROM rules \
         WHERE owner_account_id = $1 AND ($2::uuid IS NULL OR id > $2) \
         ORDER BY id LIMIT $3"
    );
    let rows: Vec<RuleRow> = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
        .bind(account.uuid())
        .bind(after)
        .bind(i64::from(limit) + 1)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let more = rows.len() > limit_usize;
    let returned = if more { limit_usize } else { rows.len() };
    let last_id = rows.get(returned.saturating_sub(1)).map(|row| row.id);
    let mut rows = rows;
    rows.truncate(returned);
    let objects: Vec<ObjectRef> = rows
        .iter()
        .map(|row| ObjectRef::new("workflows/rule", row.id))
        .collect();
    let managed = check_manage(ctx, &mut tx, actor, &objects).await?;
    let kept: Vec<RuleRow> = rows
        .into_iter()
        .zip(managed)
        .filter_map(|(row, owned)| owned.then_some(row))
        .collect();
    let available = availability(ctx, &mut tx, Viewer::Actor(actor), &enabled, &kept).await?;
    tx.commit().await?;
    let items = kept
        .into_iter()
        .zip(available)
        .map(|(row, available)| RuleView::from_row(row, available))
        .collect::<Result<Vec<_>, Problem>>()?;
    let next_cursor = match last_id {
        Some(id) if more => Some(
            ctx.cursors()
                .seal(actor, LIST_OP, fingerprint, &json!(id))?,
        ),
        _ => None,
    };
    Ok(Page { items, next_cursor })
}

pub(super) fn enable_target(args: &Value) -> Option<String> {
    let UpdateRule { label, .. } = serde_json::from_value(args.clone()).ok()?;
    let label = clean_label(&label).ok()?;
    Some(format!("Others see when stock is low. Adds: {label}"))
}

fn stored_id(value: &Value) -> Result<Uuid, Problem> {
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .and_then(|text| text.parse::<GlobalId>().ok())
        .filter(|id| id.module() == MODULE && id.type_name() == "rule")
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    Ok(id.uuid())
}

async fn replay(ctx: &ModuleCtx, actor: &Principal, saved: &Value) -> Result<RuleView, Problem> {
    read(ctx, actor, stored_id(saved)?).await
}

#[derive(Clone, Copy)]
pub(super) enum Viewer<'a> {
    Actor(&'a Principal),
    Account(stube_sdk::AccountId),
}

async fn check_view(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    viewer: Viewer<'_>,
    objects: &[ObjectRef],
) -> Result<Option<Vec<bool>>, Problem> {
    let authz = ctx.authz()?;
    match viewer {
        Viewer::Actor(actor) => match authz.check_batch(tx, actor, "view", objects).await {
            Ok(flags) => Ok(Some(flags)),
            Err(AuthzError::Undeclared { .. }) => Ok(None),
            Err(error) => Err(error.into()),
        },
        Viewer::Account(account) => {
            match authz.check_batch_as(tx, account, "view", objects).await {
                Ok(flags) => Ok(Some(flags)),
                Err(AuthzError::Undeclared { .. }) => Ok(None),
                Err(error) => Err(error.into()),
            }
        }
    }
}

pub(super) struct Targets {
    collection: Option<GlobalId>,
    list: GlobalId,
}

pub(super) fn stored_targets(collection: Option<&str>, list: Option<&str>) -> Option<Targets> {
    let list = list?.parse::<GlobalId>().ok()?;
    let collection = match collection {
        Some(text) => Some(text.parse::<GlobalId>().ok()?),
        None => None,
    };
    Some(Targets { collection, list })
}

impl RuleRow {
    fn targets(&self) -> Option<Targets> {
        stored_targets(self.collection_id.as_deref(), Some(self.list_id.as_str()))
    }
}

pub(super) async fn availability(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    viewer: Viewer<'_>,
    enabled: &BTreeSet<String>,
    rows: &[RuleRow],
) -> Result<Vec<bool>, Problem> {
    let targets: Vec<Option<Targets>> = rows.iter().map(RuleRow::targets).collect();
    targets_available(ctx, tx, viewer, enabled, &targets).await
}

pub(super) async fn targets_available(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    viewer: Viewer<'_>,
    enabled: &BTreeSet<String>,
    targets: &[Option<Targets>],
) -> Result<Vec<bool>, Problem> {
    let mut available = vec![false; targets.len()];
    let mut unique: BTreeMap<ObjectRef, usize> = BTreeMap::new();
    let mut objects: Vec<ObjectRef> = Vec::new();
    let mut needed: Vec<Vec<usize>> = vec![Vec::new(); targets.len()];
    for (index, target) in targets.iter().enumerate() {
        let Some(target) = target else {
            continue;
        };
        if !enabled.contains(target.list.module()) {
            continue;
        }
        if let Some(collection) = &target.collection
            && !enabled.contains(collection.module())
        {
            continue;
        }
        let mut refs = Vec::new();
        if let Some(collection) = &target.collection {
            refs.push(ObjectRef::from(collection));
        }
        refs.push(ObjectRef::from(&target.list));
        let mut slots = Vec::new();
        for object in refs {
            let slot = if let Some(&slot) = unique.get(&object) {
                slot
            } else {
                let slot = objects.len();
                objects.push(object.clone());
                unique.insert(object, slot);
                slot
            };
            slots.push(slot);
        }
        needed[index] = slots;
    }
    if objects.is_empty() {
        return Ok(available);
    }
    if let Some(flags) = check_view(ctx, tx, viewer, &objects).await? {
        for (index, slots) in needed.into_iter().enumerate() {
            if !slots.is_empty() {
                available[index] = slots.iter().all(|&slot| flags[slot]);
            }
        }
    }
    Ok(available)
}

pub(super) async fn export_account(
    ctx: &ModuleCtx,
    scope: &stube_sdk::TxScope,
    account: stube_sdk::AccountId,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    // Each sourced rule checks its collection and list in one batch.
    let limit = i64::try_from(MAX_BATCH / 2).map_err(|error| Problem::internal(&error))?;
    let enabled = ctx
        .household_modules()
        .enabled_set(scope.household())
        .await?;
    let mut after: Option<Uuid> = None;
    loop {
        let mut tx = ctx.begin(scope).await?;
        let query = format!(
            "SELECT {RULE_COLUMNS} FROM rules \
             WHERE owner_account_id = $1 AND ($2::uuid IS NULL OR id > $2) \
             ORDER BY id LIMIT $3"
        );
        let rows: Vec<RuleRow> = sqlx::query_as::<_, RuleRow>(AssertSqlSafe(query))
            .bind(account.uuid())
            .bind(after)
            .bind(limit)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        let Some(last_id) = rows.last().map(|row| row.id) else {
            tx.commit().await?;
            break;
        };
        let objects: Vec<ObjectRef> = rows
            .iter()
            .map(|row| ObjectRef::new("workflows/rule", row.id))
            .collect();
        let owned = ctx
            .authz()?
            .check_batch_as(&mut tx, account, "manage", &objects)
            .await?;
        let owned_rows: Vec<RuleRow> = rows
            .into_iter()
            .zip(owned)
            .filter_map(|(row, owned)| owned.then_some(row))
            .collect();
        let available = availability(
            ctx,
            &mut tx,
            Viewer::Account(account),
            &enabled,
            &owned_rows,
        )
        .await?;
        tx.commit().await?;
        after = Some(last_id);
        for (row, available) in owned_rows.into_iter().zip(available) {
            let rule_id = row.id;
            let view = RuleView::from_row(row, available)?;
            let bytes =
                serde_json::to_vec_pretty(&view).map_err(|error| Problem::internal(&error))?;
            out.file(&format!("workflows/rules/{}.json", view.id.uuid()))
                .await?
                .write_all(&bytes)?;
            crate::runs::export_rule_runs(ctx, scope, out, &enabled, account, rule_id).await?;
        }
    }
    Ok(())
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: Value,
) -> Result<Value, Problem> {
    match action {
        "list" => {
            let request: PageRequest =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let page = list(ctx, call.principal(), request).await?;
            serde_json::to_value(page).map_err(|error| Problem::internal(&error))
        }
        "get" => {
            let Get { id } =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let view = read(ctx, call.principal(), id).await?;
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "create" => {
            let input: NewRule =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let view = match call.replay() {
                Some(ToolReplay::Stored(value)) => replay(ctx, call.principal(), value).await?,
                Some(ToolReplay::Execute(ticket)) => {
                    create_rule(ctx, call.principal(), input, Some(ticket)).await?
                }
                None => create_rule(ctx, call.principal(), input, None).await?,
            };
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "update" => {
            let input: UpdateRule =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let id = input.id;
            let revision = input.revision;
            let fields = input.into_rule();
            let view = match call.replay() {
                Some(ToolReplay::Stored(value)) => replay(ctx, call.principal(), value).await?,
                Some(ToolReplay::Execute(ticket)) => {
                    update_rule(ctx, call.principal(), id, revision, fields, Some(ticket)).await?
                }
                None => update_rule(ctx, call.principal(), id, revision, fields, None).await?,
            };
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "enable" => {
            let input: UpdateRule =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let id = input.id;
            let revision = input.revision;
            let fields = input.into_rule();
            let view = match call.replay() {
                Some(ToolReplay::Stored(value)) => replay(ctx, call.principal(), value).await?,
                Some(ToolReplay::Execute(ticket)) => {
                    enable_rule(ctx, call.principal(), id, revision, fields, Some(ticket)).await?
                }
                None => enable_rule(ctx, call.principal(), id, revision, fields, None).await?,
            };
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "disable" => {
            let input: Change =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            let view = match call.replay() {
                Some(ToolReplay::Stored(value)) => replay(ctx, call.principal(), value).await?,
                Some(ToolReplay::Execute(ticket)) => {
                    disable_rule(
                        ctx,
                        call.principal(),
                        input.id,
                        input.revision,
                        Some(ticket),
                    )
                    .await?
                }
                None => disable_rule(ctx, call.principal(), input.id, input.revision, None).await?,
            };
            serde_json::to_value(view).map_err(|error| Problem::internal(&error))
        }
        "delete" => {
            let input: Change =
                serde_json::from_value(args).map_err(|_| Problem::core(CoreProblem::Validation))?;
            match call.replay() {
                Some(ToolReplay::Stored(_)) => {}
                Some(ToolReplay::Execute(ticket)) => {
                    delete_rule(
                        ctx,
                        call.principal(),
                        input.id,
                        input.revision,
                        Some(ticket),
                    )
                    .await?;
                }
                None => {
                    delete_rule(ctx, call.principal(), input.id, input.revision, None).await?;
                }
            }
            Ok(json!({"deleted": true}))
        }
        _ => Err(missing()),
    }
}

#[cfg(test)]
mod tests;
