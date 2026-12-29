use crate::search::{self, Indexed};
use crate::store::Store;
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::json;
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, ObjectResolver,
    ObjectSummary, Page, PageRequest, Principal, Problem, TxScope,
    authz::AuthzTypeDef,
    db::sqlx::{self, AssertSqlSafe},
    query_fingerprint,
    time::OffsetDateTime,
};
use uuid::Uuid;

pub(super) fn list_type() -> AuthzTypeDef {
    AuthzTypeDef::new("list")
        .permission("view", ["household:edit"])
        .permission("edit", ["household:edit"])
        .visibility("view")
}

/// Renders a list found by search or by its ID.
pub(super) struct Resolver;
impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        "tasks/list"
    }
    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let ids: Vec<_> = ids
                .iter()
                .filter(|id| id.module() == "tasks" && id.type_name() == "list")
                .map(GlobalId::uuid)
                .collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
                "SELECT id,name,now() FROM household_lists WHERE id=ANY($1) AND deleted_at IS NULL",
            )
            .bind(ids)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, name, read)| {
                    let global = GlobalId::from_parts("tasks", "list", id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        global,
                        self.object_type(),
                        name,
                        "list",
                        read,
                        format!("/tasks/lists/stube:tasks:list:{id}"),
                    ))
                })
                .collect()
        })
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct Selection {
    #[serde(flatten)]
    pub page: PageRequest,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_id: Option<Uuid>,
}

#[derive(Serialize)]
pub(super) struct List {
    pub(super) id: Uuid,
    name: String,
    revision: i64,
    legacy: Option<String>,
    /// False for the original lists, which apps without named lists still use, and for Private.
    deletable: bool,
    /// Who sees it.
    kind: &'static str,
    /// How many tasks are in it, completed ones too.
    tasks: i64,
}

type Row = (Uuid, String, i64, Option<String>, bool, i64);
impl From<Row> for List {
    fn from((id, name, revision, legacy, private, tasks): Row) -> Self {
        Self {
            id,
            name,
            revision,
            deletable: legacy.is_none() && !private,
            legacy,
            kind: if private { "private" } else { "shared" },
            tasks,
        }
    }
}

/// The columns of [`Row`]. Only an item in the original Shopping list names no list.
const ROW: &str = "id,name,revision,legacy,account_id IS NOT NULL,
    (SELECT count(*) FROM shopping_items AS t WHERE t.deleted_at IS NULL
       AND (t.list_id=lists.id OR (t.list_id IS NULL AND lists.legacy='shopping')))
    + (SELECT count(*) FROM chores AS t WHERE t.deleted_at IS NULL
       AND (t.list_id=lists.id OR (t.list_id IS NULL AND lists.legacy='chores')))";

pub(super) async fn page(
    ctx: &ModuleCtx,
    p: &Principal,
    request: &PageRequest,
) -> Result<Page<List>, Problem> {
    const OP: &str = "tasks_list_lists";
    let mut store = Store::open(ctx, p).await?;
    let fp = query_fingerprint(request)?;
    let after: (bool, Uuid) = match &request.cursor {
        None => (false, Uuid::nil()),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let tx = &mut store.tx;
    if request.cursor.is_none() && store.household {
        let created: Vec<Uuid> = sqlx::query_scalar(
            "INSERT INTO lists(household_id,id,name,legacy)
            VALUES ($1,$2,'Shopping','shopping'),($1,$3,'Chores','chores')
            ON CONFLICT (household_id,legacy) DO NOTHING RETURNING id",
        )
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        for id in created {
            search::sync(ctx, tx, Indexed::List, id).await?;
        }
    }
    let limit = request.limit();
    // The household's first: an app that knows no other kind opens the first one.
    let mut rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {ROW} FROM lists
         WHERE (account_id IS NOT NULL,id)>($1,$2) AND deleted_at IS NULL
           AND ((account_id IS NULL AND NOT added AND $4) OR id=$5)
         ORDER BY account_id IS NOT NULL,id LIMIT $3",
    )))
    .bind(after.0)
    .bind(after.1)
    .bind(i64::from(limit) + 1)
    .bind(store.household)
    .bind(store.private)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    store.into_transaction().commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|r| ctx.cursors().seal(p, OP, fp, &json!((r.4, r.0))))
            .transpose()?
    } else {
        None
    };
    Ok(Page {
        items: rows.into_iter().map(List::from).collect(),
        next_cursor,
    })
}

pub(super) async fn save(
    store: &mut Store,
    name: &str,
    existing: Option<(Uuid, i64)>,
) -> Result<List, Problem> {
    let name = name.trim();
    if name.is_empty() || name.contains('\0') || name.chars().count() > 80 {
        return Err(Problem::validation([FieldError::new(
            "/name",
            "Enter 1 to 80 characters without NUL.",
        )]));
    }
    if let Some((id, _)) = existing {
        store.known(id)?;
        if store.is_private(id) {
            return Err(refused("default-list", "An original list stays"));
        }
    } else {
        store.household()?;
    }
    let tx = &mut store.tx;
    let row: Row = if let Some((id, revision)) = existing {
        let current: i64 = sqlx::query_scalar(
            "SELECT revision FROM lists WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
        if current != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        sqlx::query_as(AssertSqlSafe(format!(
            "UPDATE lists SET name=$2, revision=core.next_version(revision)
             WHERE id=$1 RETURNING {ROW}",
        )))
        .bind(id)
        .bind(name)
        .fetch_one(tx.conn())
        .await
    } else {
        sqlx::query_as(AssertSqlSafe(format!(
            "INSERT INTO lists(household_id,id,name) VALUES($1,$2,$3) RETURNING {ROW}",
        )))
        .bind(tx.household())
        .bind(Uuid::now_v7())
        .bind(name)
        .fetch_one(tx.conn())
        .await
    }
    .map_err(|e| Problem::internal(&e))?;
    Ok(row.into())
}

#[derive(Serialize)]
pub(super) struct Deleted {
    id: Uuid,
}

/// Deletes an empty named list for the revision the member saw.
pub(super) async fn delete(store: &mut Store, id: Uuid, revision: i64) -> Result<Deleted, Problem> {
    store.known(id)?;
    if store.is_private(id) {
        return Err(refused("default-list", "An original list stays"));
    }
    let tx = &mut store.tx;
    let failed = |e: sqlx::Error| Problem::internal(&e);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('tasks/lists/' || $1::text, 0))")
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(failed)?;
    let (current, legacy): (i64, Option<String>) = sqlx::query_as(
        "SELECT revision,legacy FROM lists WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(failed)?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if legacy.is_some() {
        return Err(refused("default-list", "An original list stays"));
    }
    if current != revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    // A statement of its own, so it sees what was added while the lock was awaited.
    let used: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM shopping_items WHERE list_id=$1 AND deleted_at IS NULL)
         OR EXISTS (SELECT 1 FROM chores WHERE list_id=$1 AND deleted_at IS NULL)",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(failed)?;
    if used {
        return Err(refused("list-not-empty", "The list still has tasks"));
    }
    sqlx::query(
        "UPDATE lists SET deleted_at=now(), revision=core.next_version(revision) WHERE id=$1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(failed)?;
    Ok(Deleted { id })
}

fn refused(slug: &'static str, title: &'static str) -> Problem {
    Problem::module("tasks", slug, StatusCode::CONFLICT, title)
}

/// Makes list deletion wait for an export, so no exported task names a missing list.
pub(super) async fn hold_for_export(tx: &mut HouseholdTx) -> Result<(), Problem> {
    sqlx::query(
        "SELECT pg_advisory_xact_lock_shared(hashtextextended('tasks/lists/' || $1::text, 0))",
    )
    .bind(tx.household())
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// Brings back the lists holding the tasks of one deletion, before the tasks themselves.
pub(super) async fn revive(tx: &mut HouseholdTx, deletion_id: Uuid) -> Result<(), Problem> {
    let failed = |e: sqlx::Error| Problem::internal(&e);
    let lists: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM lists WHERE id IN (
             SELECT list_id FROM shopping_items
             WHERE deletion_id=$1 AND deleted_at > now() - interval '30 days'
             UNION SELECT list_id FROM chores
             WHERE deletion_id=$1 AND deleted_at > now() - interval '30 days')
         FOR UPDATE",
    )
    .bind(deletion_id)
    .fetch_all(tx.conn())
    .await
    .map_err(failed)?;
    sqlx::query(
        "UPDATE lists SET deleted_at=NULL, revision=core.next_version(revision)
         WHERE id = ANY($1) AND deleted_at IS NOT NULL",
    )
    .bind(lists)
    .execute(tx.conn())
    .await
    .map_err(failed)?;
    Ok(())
}
