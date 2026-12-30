use crate::search::{self, Indexed};
use crate::store::{ADDED, Store};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, ObjectResolver,
    ObjectSummary, Page, PageRequest, Principal, Problem, TxScope,
    authz::AuthzTypeDef,
    collections::added::{LIMIT, NameRefused, valid_name},
    db::sqlx::{self, AssertSqlSafe},
    query_fingerprint,
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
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

/// Which lists to show.
#[derive(Deserialize, Serialize)]
pub(super) struct Which {
    #[serde(flatten)]
    page: PageRequest,
    /// Only those that the caller deleted and can bring back.
    #[serde(default)]
    deleted: bool,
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
    /// Only for a deleted one: until when it can come back (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    restorable_until: Option<String>,
}

type Row = (Uuid, String, i64, Option<String>, i32, i64);
impl From<Row> for List {
    fn from((id, name, revision, legacy, kind, tasks): Row) -> Self {
        Self {
            id,
            name,
            revision,
            deletable: legacy.is_none() && kind != PRIVATE,
            legacy,
            kind: match kind {
                SHARED => "shared",
                PRIVATE => "private",
                _ => "added",
            },
            tasks,
            restorable_until: None,
        }
    }
}

const SHARED: i32 = 0;
const PRIVATE: i32 = 1;
/// The kind of a list, in the order that they are shown.
const KIND: &str = "CASE WHEN added THEN 2 WHEN account_id IS NOT NULL THEN 1 ELSE 0 END";

/// The columns of [`Row`], with [`KIND`] in its place. Only an item in the original Shopping list names no list.
const ROW: &str = "id,name,revision,legacy,{kind},
    (SELECT count(*) FROM shopping_items AS t WHERE t.deleted_at IS NULL
       AND (t.list_id=lists.id OR (t.list_id IS NULL AND lists.legacy='shopping')))
    + (SELECT count(*) FROM chores AS t WHERE t.deleted_at IS NULL
       AND (t.list_id=lists.id OR (t.list_id IS NULL AND lists.legacy='chores')))";

fn columns() -> String {
    ROW.replace("{kind}", KIND)
}

async fn one(store: &mut Store, id: Uuid) -> Result<List, Problem> {
    let columns = columns();
    let row: Row = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {columns} FROM lists WHERE id=$1"
    )))
    .bind(id)
    .fetch_one(store.tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(row.into())
}

/// Makes the household's first two lists, when nobody has opened Tasks yet.
pub(super) async fn originals(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), Problem> {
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
    Ok(())
}

pub(super) async fn page(
    ctx: &ModuleCtx,
    p: &Principal,
    which: &Which,
) -> Result<Page<List>, Problem> {
    const OP: &str = "tasks_list_lists";
    let mut store = Store::open(ctx, p).await?;
    let request = &which.page;
    let fp = query_fingerprint(which)?;
    let after: (i32, Uuid) = match &request.cursor {
        None => (SHARED, Uuid::nil()),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let deleted = if which.deleted {
        store.deleted(ctx, p).await?
    } else {
        Vec::new()
    };
    let own: Vec<Uuid> = if which.deleted {
        deleted.iter().map(|row| row.id).collect()
    } else {
        let added = store.added.iter().map(|row| row.id);
        store.private.into_iter().chain(added).collect()
    };
    let shared = store.household && !which.deleted;
    let tx = &mut store.tx;
    if request.cursor.is_none() && shared {
        originals(ctx, tx).await?;
    }
    let limit = request.limit();
    let columns = columns();
    // The household's first: an app that knows no other kind opens the first one.
    let mut rows: Vec<Row> = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {columns} FROM lists
         WHERE ({KIND},id)>($1,$2) AND (deleted_at IS NOT NULL)=$6
           AND ((account_id IS NULL AND NOT added AND $4) OR id=ANY($5))
         ORDER BY {KIND},id LIMIT $3",
    )))
    .bind(after.0)
    .bind(after.1)
    .bind(i64::from(limit) + 1)
    .bind(shared)
    .bind(own)
    .bind(which.deleted)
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
    let mut items: Vec<List> = rows.into_iter().map(List::from).collect();
    for list in &mut items {
        let until = deleted.iter().find(|row| row.id == list.id);
        let until = until.and_then(stube_sdk::collections::added::Row::kept_until);
        let until = until.map(|until| until.format(&Rfc3339)).transpose();
        list.restorable_until = until.map_err(|e| Problem::internal(&e))?;
    }
    Ok(Page { items, next_cursor })
}

/// A name that does not say something false about who sees the list.
fn named(name: &str) -> Result<String, Problem> {
    valid_name(name, 80).map_err(|refused| {
        let detail = match refused {
            NameRefused::Hidden => {
                "Leave out characters that are invisible or change the direction of text."
            }
            NameRefused::Reserved => "Private and Household say who sees a list. Choose another.",
            _ => "Enter 1 to 80 characters.",
        };
        Problem::validation([FieldError::new("/name", detail)])
    })
}

/// Makes a list that only the caller sees, or one of the household's, as without `kind`.
pub(super) async fn create(
    ctx: &ModuleCtx,
    p: &Principal,
    store: &mut Store,
    name: &str,
    kind: Option<&str>,
) -> Result<List, Problem> {
    // A guest has no part in the household's lists, and adds none.
    store.household()?;
    let name = named(name)?;
    let id = match kind {
        None | Some("shared") => {
            let id = Uuid::now_v7();
            sqlx::query("INSERT INTO lists(household_id,id,name) VALUES($1,$2,$3)")
                .bind(store.tx.household())
                .bind(id)
                .bind(name)
                .execute(store.tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            id
        }
        Some("added") => {
            let made = ADDED.create(ctx, &mut store.tx, p, &name, &[]).await;
            let made = made.map_err(|problem| {
                if problem.status() != StatusCode::INSUFFICIENT_STORAGE {
                    return problem;
                }
                problem.with_detail(format!(
                    "You can add {LIMIT} lists. A deleted one counts until it is gone for good."
                ))
            })?;
            made.id
        }
        Some(_) => {
            let error = FieldError::new("/kind", "Choose shared or added.");
            return Err(Problem::validation([error]));
        }
    };
    one(store, id).await
}

pub(super) async fn rename(
    store: &mut Store,
    id: Uuid,
    name: &str,
    revision: i64,
) -> Result<List, Problem> {
    store.known(id)?;
    if store.is_private(id) {
        return Err(refused("default-list", "An original list stays"));
    }
    let name = named(name)?;
    let failed = |e: sqlx::Error| Problem::internal(&e);
    let current: i64 = sqlx::query_scalar(
        "SELECT revision FROM lists WHERE id=$1 AND deleted_at IS NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(store.tx.conn())
    .await
    .map_err(failed)?
    .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if current != revision {
        return Err(Problem::core(CoreProblem::Conflict));
    }
    sqlx::query("UPDATE lists SET name=$2, revision=core.next_version(revision) WHERE id=$1")
        .bind(id)
        .bind(name)
        .execute(store.tx.conn())
        .await
        .map_err(failed)?;
    one(store, id).await
}

#[derive(Serialize)]
pub(super) struct Deleted {
    id: Uuid,
}

/// Deletes a list for the revision the member saw: an added one with its tasks, which can come
/// back with it, and one of the household's when it is empty.
pub(super) async fn delete(
    ctx: &ModuleCtx,
    p: &Principal,
    store: &mut Store,
    id: Uuid,
    revision: i64,
) -> Result<Deleted, Problem> {
    store.known(id)?;
    if store.is_private(id) {
        return Err(refused("default-list", "An original list stays"));
    }
    let added = store.is_added(id);
    let tx = &mut store.tx;
    let failed = |e: sqlx::Error| Problem::internal(&e);
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('tasks/lists/' || $1::text, 0))")
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(failed)?;
    if added {
        // It takes its locks before the one on the row. A refusal undoes all of it.
        ADDED.delete(ctx, tx, p, id).await?;
        let current: i64 = sqlx::query_scalar("SELECT revision FROM lists WHERE id=$1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(failed)?;
        if current != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        raise_revision(tx, id).await?;
        return Ok(Deleted { id });
    }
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

/// Brings back a list that the caller deleted, with the tasks that were in it.
pub(super) async fn restore(
    ctx: &ModuleCtx,
    p: &Principal,
    store: &mut Store,
    id: Uuid,
) -> Result<List, Problem> {
    ADDED.restore(ctx, &mut store.tx, p, id).await?;
    ADDED.found_again(ctx, &mut store.tx, id).await?;
    raise_revision(&mut store.tx, id).await?;
    one(store, id).await
}

async fn raise_revision(tx: &mut HouseholdTx, id: Uuid) -> Result<(), Problem> {
    sqlx::query("UPDATE lists SET revision=core.next_version(revision) WHERE id=$1")
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

/// What goes and that it can come back, for the question before an assistant deletes a list.
/// The name that somebody chose comes last, so that it cannot say something else about that.
pub(super) async fn question(ctx: &ModuleCtx, p: &Principal, args: &Value) -> String {
    let known = async {
        let id = args["id"].as_str()?.parse().ok()?;
        let mut store = Store::open(ctx, p).await.ok()?;
        store.known(id).ok()?;
        let list = one(&mut store, id).await.ok()?;
        store.into_transaction().commit().await.ok()?;
        let tasks = match list.tasks {
            1 => "its 1 task".to_owned(),
            tasks => format!("all {tasks} tasks"),
        };
        let name = crate::moves::short(&list.name, 40);
        Some(match list.kind {
            "added" => format!(
                "With {tasks}, restorable for 30 days: Added list, seen only by you ({name})"
            ),
            _ => format!("Only when it is empty: List of the household ({name})"),
        })
    };
    known.await.unwrap_or_else(|| "Unknown list".to_owned())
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
