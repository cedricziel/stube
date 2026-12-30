//! Household launcher publications. Records remains the authority for access.
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use stube_sdk::{
    CoreProblem, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx, Principal, Problem,
    StoredResponse, TxScope,
    authz::{AuthzTypeDef, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx,
    icons,
    records::Role,
};
use uuid::Uuid;

pub(super) fn app_type() -> AuthzTypeDef {
    AuthzTypeDef::new("app")
        .relation("parent", [SubjectType::type_("tables/collection")])
        .permission("view", ["parent->view"])
        .visibility("view")
}

/// A launcher identity and the original table it opens.
#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct App {
    /// Stable until removal.
    pub id: GlobalId,
    /// Local collection ID for opening the grid.
    pub table_id: Uuid,
    /// Plain text chosen by the owner.
    pub name: String,
    /// Shared icon name.
    pub icon: String,
}

fn app((id, table_id, name, icon): (Uuid, Uuid, String, String)) -> Result<App, Problem> {
    Ok(App {
        id: GlobalId::from_parts("tables", "app", id).map_err(|e| Problem::internal(&e))?,
        table_id,
        name,
        icon,
    })
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

/// Publications backed by tables readable in this session.
///
/// # Errors
/// Returns a problem if access or storage cannot be checked.
pub async fn list(ctx: &ModuleCtx, actor: &Principal) -> Result<Vec<App>, Problem> {
    // Read candidates first. A publication created after a revocation must
    // never be paired with the caller's earlier set of readable tables.
    let mut tx = ctx.begin(&TxScope::from_principal(actor)?).await?;
    let rows = sqlx::query_as("SELECT id, collection_id, name, icon FROM apps ORDER BY id")
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    tx.commit().await?;
    let records = ctx.records().map_err(|e| Problem::internal(&e))?;
    let readable: BTreeSet<_> = records
        .list(actor)
        .await?
        .into_iter()
        .map(|t| t.id)
        .collect();
    rows.into_iter()
        .filter(|(_, table, _, _)| readable.contains(table))
        .map(app)
        .collect()
}

async fn lookup(ctx: &ModuleCtx, actor: &Principal, id: Uuid) -> Result<App, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(actor)?).await?;
    let row = sqlx::query_as("SELECT id, collection_id, name, icon FROM apps WHERE id = $1")
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(missing)?;
    tx.commit().await?;
    app(row)
}

/// Resolve a launcher link against current collection access.
///
/// # Errors
/// Hidden, removed and unknown publications all return not-found.
pub async fn get(ctx: &ModuleCtx, actor: &Principal, id: Uuid) -> Result<App, Problem> {
    let entry = lookup(ctx, actor, id).await?;
    ctx.records()
        .map_err(|e| Problem::internal(&e))?
        .open(actor, entry.table_id)
        .await?;
    Ok(entry)
}

/// Recheck that the caller may still manage the table named by a stored answer.
///
/// # Errors
/// Returns not-found when the table is hidden and forbidden for a visible non-owner.
pub async fn reauthorize(ctx: &ModuleCtx, actor: &Principal, table: Uuid) -> Result<(), Problem> {
    let role = ctx
        .records()
        .map_err(|e| Problem::internal(&e))?
        .open(actor, table)
        .await?
        .role;
    if role != Role::Owner {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    Ok(())
}

async fn owner_tx(ctx: &ModuleCtx, actor: &Principal, table: Uuid) -> Result<HouseholdTx, Problem> {
    reauthorize(ctx, actor, table).await?;
    // Ownership is immutable. Serialize membership changes with publication and
    // check the account again after acquiring the household authorization lock.
    let mut tx = ctx.begin(&TxScope::from_principal(actor)?).await?;
    let authz = ctx.authz()?;
    authz.write(&mut tx, actor, &[], &[]).await?;
    let home = ObjectRef::new("core/household", tx.household().uuid());
    let account = actor.account_id().ok_or_else(missing)?;
    if authz
        .check_batch_as(&mut tx, account, "view", &[home])
        .await?
        != [true]
    {
        return Err(missing());
    }
    Ok(tx)
}

async fn finish(
    mut tx: HouseholdTx,
    ticket: Option<&IdempotencyCompletion>,
    entry: App,
) -> Result<App, Problem> {
    if let Some(ticket) = ticket {
        let saved = StoredResponse {
            status: 200,
            headers: vec![("content-type".into(), "application/json".into())],
            body: serde_json::to_vec(&entry)
                .map_err(|e| Problem::internal(&e))?
                .into(),
        };
        ticket.complete(tx.conn(), &saved).await?;
    }
    tx.commit().await?;
    Ok(entry)
}

/// Give the existing grid a fresh launcher identity without changing grants.
///
/// # Errors
/// Hidden tables are missing, visible non-owners are forbidden, invalid labels
/// and icons fail validation and a second publication conflicts.
pub async fn publish(
    ctx: &ModuleCtx,
    actor: &Principal,
    table: Uuid,
    name: &str,
    icon: &str,
    ticket: Option<&IdempotencyCompletion>,
) -> Result<App, Problem> {
    let mut tx = owner_tx(ctx, actor, table).await?;
    let name = name.trim();
    if !(1..=80).contains(&name.chars().count())
        || name.contains(char::is_control)
        || !icons::contains(icon)
    {
        return Err(Problem::core(CoreProblem::Validation));
    }
    let id = Uuid::now_v7();
    let row = sqlx::query_as(
        "INSERT INTO apps (household_id, id, collection_id, name, icon) VALUES ($1,$2,$3,$4,$5)
         ON CONFLICT (household_id, collection_id) DO NOTHING RETURNING id, collection_id, name, icon",
    )
    .bind(tx.household()).bind(id).bind(table).bind(name).bind(icon)
    .fetch_optional(tx.conn()).await.map_err(|e| Problem::internal(&e))?
    .ok_or_else(|| Problem::core(CoreProblem::Conflict))?;
    let parent = TupleKey::new(
        ObjectRef::new("tables/app", id),
        "parent",
        SubjectRef::new("tables/collection", table),
    );
    ctx.authz()?
        .write(&mut tx, actor, &[TupleWrite::permanent(parent)], &[])
        .await?;
    finish(tx, ticket, app(row)?).await
}

/// Invalidate only this link, preserving the original table and grants.
///
/// # Errors
/// Returns not-found for hidden or removed links and forbidden for visible non-owners.
pub async fn unpublish(
    ctx: &ModuleCtx,
    actor: &Principal,
    id: Uuid,
    ticket: Option<&IdempotencyCompletion>,
) -> Result<App, Problem> {
    let entry = lookup(ctx, actor, id).await?;
    let mut tx = owner_tx(ctx, actor, entry.table_id).await?;
    let deleted = sqlx::query("DELETE FROM apps WHERE id = $1 AND collection_id = $2")
        .bind(id)
        .bind(entry.table_id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    if deleted.rows_affected() != 1 {
        return Err(missing());
    }
    ctx.authz()?
        .remove_object(&mut tx, actor, &ObjectRef::new("tables/app", id))
        .await?;
    finish(tx, ticket, entry).await
}
