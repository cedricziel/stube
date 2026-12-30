use crate::search::{self, Indexed};
use crate::store::{ADDED, Store};
use http::StatusCode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, ObjectResolver,
    ObjectSummary, Page, PageRequest, Principal, Problem, TxScope,
    authz::AuthzTypeDef,
    collections::added::{self, LIMIT, NameRefused, valid_name},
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

/// Renders a list found by search, by its ID or in a share.
pub(super) struct Resolver {
    /// One that a person added. The core asks for those that the caller can see.
    added: bool,
}

impl Resolver {
    pub(super) const ALL: [Self; 2] = [Self { added: false }, Self { added: true }];

    const fn type_name(&self) -> &'static str {
        if self.added { ADDED.name() } else { "list" }
    }
}

impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        if self.added {
            "tasks/added"
        } else {
            "tasks/list"
        }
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
                .filter(|id| id.module() == "tasks" && id.type_name() == self.type_name())
                .map(GlobalId::uuid)
                .collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(if self.added {
                "SELECT id,name,now() FROM lists WHERE id=ANY($1) AND added AND deleted_at IS NULL"
            } else {
                "SELECT id,name,now() FROM household_lists WHERE id=ANY($1) AND deleted_at IS NULL"
            })
            .bind(ids)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, name, read)| {
                    let global = GlobalId::from_parts("tasks", self.type_name(), id)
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

/// Who sees a list now.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum SeenBy {
    You,
    Household,
    People,
}

#[derive(Serialize)]
pub(super) struct List {
    pub(super) id: Uuid,
    name: String,
    revision: i64,
    legacy: Option<String>,
    /// False for the original lists, which apps without named lists still use, for Private, and
    /// for an added one of somebody else.
    deletable: bool,
    kind: &'static str,
    /// Whether the caller can change its tasks, with the scopes that they have here.
    can_change: bool,
    seen_by: SeenBy,
    /// Only for an added one: whose it is. Missing once that account is gone.
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
    /// Only for one without an owner, and only when true: the caller can become its owner.
    #[serde(skip_serializing_if = "Option::is_none")]
    can_take_over: Option<bool>,
    /// The others who see it. Only with `People`, and only for who can change it, because they
    /// publish there.
    #[serde(skip_serializing_if = "Option::is_none")]
    people: Option<Vec<String>>,
    /// How many tasks are in it, completed ones too.
    tasks: i64,
    /// Only for a deleted one: until when it can come back (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    restorable_until: Option<String>,
}

type Row = (Uuid, String, i64, Option<String>, i32, i64);

fn person(account: Uuid) -> String {
    format!("stube:core:account:{account}")
}

impl Store {
    /// Who sees a list that the caller can use, and with `People` the others.
    async fn seen_by(&mut self, ctx: &ModuleCtx, id: Uuid) -> Result<(SeenBy, Vec<Uuid>), Problem> {
        if self.is_private(id) {
            return Ok((SeenBy::You, Vec::new()));
        }
        if !self.is_added(id) {
            return Ok((SeenBy::Household, Vec::new()));
        }
        let mut audience = ADDED.audience(ctx, &mut self.tx, id).await?;
        if audience.household {
            return Ok((SeenBy::Household, Vec::new()));
        }
        audience
            .accounts
            .retain(|other| *other != self.caller.uuid());
        audience.accounts.sort_unstable();
        Ok(match audience.accounts {
            others if others.is_empty() => (SeenBy::You, others),
            others => (SeenBy::People, others),
        })
    }

    /// Who sees a list, also in the words of a question.
    pub(super) async fn seen(
        &mut self,
        ctx: &ModuleCtx,
        id: Uuid,
    ) -> Result<(SeenBy, String), Problem> {
        let (seen_by, others) = self.seen_by(ctx, id).await?;
        let words = match (seen_by, others.len()) {
            (SeenBy::You, _) => "seen only by you".to_owned(),
            (SeenBy::Household, _) => "seen by all but guests".to_owned(),
            // As in the list, only who can change it learns how many there are.
            (SeenBy::People, _) if !self.changes(Some(id)) => "seen by other people too".to_owned(),
            (SeenBy::People, 1) => "seen by you and 1 other person".to_owned(),
            (SeenBy::People, n) => format!("seen by you and {n} other people"),
        };
        Ok((seen_by, words))
    }

    /// A list as the caller sees it. `deleted` has those that they can bring back.
    async fn described(
        &mut self,
        ctx: &ModuleCtx,
        row: Row,
        deleted: &[added::Row],
    ) -> Result<List, Problem> {
        let (id, name, revision, legacy, kind, tasks) = row;
        let deleted = deleted.iter().find(|row| row.id == id);
        // Nobody finds a deleted one but who can bring it back.
        let (seen_by, others) = match deleted {
            Some(_) => (SeenBy::You, Vec::new()),
            None => self.seen_by(ctx, id).await?,
        };
        let can_change = deleted.is_none() && self.writes && self.changes(Some(id));
        let named = can_change && seen_by == SeenBy::People;
        let abandoned = |row: &added::Row| row.id == id && row.owner.is_none();
        let takes = self.added.iter().any(abandoned) && {
            let caller = self.caller.uuid();
            let refusal = ADDED.take_over_refusal(ctx, &mut self.tx, id, caller);
            refusal.await?.is_none()
        };
        let added = deleted.or_else(|| self.added.iter().find(|row| row.id == id));
        let until = deleted.and_then(added::Row::kept_until);
        let until = until.map(|until| until.format(&Rfc3339)).transpose();
        Ok(List {
            id,
            name,
            revision,
            deletable: legacy.is_none()
                && kind != PRIVATE
                && added.is_none_or(|row| row.owner == Some(self.caller.uuid())),
            legacy,
            kind: match kind {
                SHARED => "shared",
                PRIVATE => "private",
                _ => "added",
            },
            can_change,
            seen_by,
            owner: added.and_then(|row| row.owner).map(person),
            can_take_over: takes.then_some(true),
            people: named.then(|| others.into_iter().map(person).collect()),
            tasks,
            restorable_until: until.map_err(|e| Problem::internal(&e))?,
        })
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

async fn one(ctx: &ModuleCtx, store: &mut Store, id: Uuid) -> Result<List, Problem> {
    let columns = columns();
    let row: Row = sqlx::query_as(AssertSqlSafe(format!(
        "SELECT {columns} FROM lists WHERE id=$1"
    )))
    .bind(id)
    .fetch_one(store.tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    store.described(ctx, row, &[]).await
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
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|r| ctx.cursors().seal(p, OP, fp, &json!((r.4, r.0))))
            .transpose()?
    } else {
        None
    };
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(store.described(ctx, row, &deleted).await?);
    }
    store.into_transaction().commit().await?;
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
            let id = made.id;
            store.adopt(made);
            id
        }
        Some(_) => {
            let error = FieldError::new("/kind", "Choose shared or added.");
            return Err(Problem::validation([error]));
        }
    };
    one(ctx, store, id).await
}

/// An added list is renamed by its owner alone, for everyone who sees it.
pub(super) async fn rename(
    ctx: &ModuleCtx,
    store: &mut Store,
    id: Uuid,
    name: &str,
    revision: i64,
) -> Result<List, Problem> {
    store.known(id)?;
    if store.is_private(id) {
        return Err(refused("default-list", "An original list stays"));
    }
    let added = store.added.iter().find(|row| row.id == id);
    if added.is_some_and(|row| row.owner != Some(store.caller.uuid())) {
        return Err(Problem::core(CoreProblem::Forbidden));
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
    one(ctx, store, id).await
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

/// Brings back a list that the caller deleted, with the tasks that were in it, only for them.
pub(super) async fn restore(
    ctx: &ModuleCtx,
    p: &Principal,
    store: &mut Store,
    id: Uuid,
) -> Result<List, Problem> {
    let deleted = store.deleted(ctx, p).await?;
    ADDED.restore(ctx, &mut store.tx, p, id).await?;
    ADDED.found_again(ctx, &mut store.tx, id).await?;
    raise_revision(&mut store.tx, id).await?;
    if let Some(row) = deleted.into_iter().find(|row| row.id == id) {
        store.adopt(row);
    }
    one(ctx, store, id).await
}

/// Makes the caller the owner of a list whose owner is gone. What was deleted before they could
/// see it stays unknown to them.
pub(super) async fn take_over(
    ctx: &ModuleCtx,
    p: &Principal,
    store: &mut Store,
    id: Uuid,
) -> Result<List, Problem> {
    store.known(id)?;
    if !store.is_added(id) {
        let error = FieldError::new(
            "",
            "Nobody can take over Private or a list of the household.",
        );
        return Err(Problem::validation([error]));
    }
    let taken = ADDED.take_over(ctx, &mut store.tx, p, id).await;
    taken.map_err(|problem| match problem.status() {
        StatusCode::CONFLICT => problem.with_detail("This list has an owner."),
        StatusCode::FORBIDDEN => {
            problem.with_detail("Only someone who can change this list can take it over.")
        }
        StatusCode::INSUFFICIENT_STORAGE => problem.with_detail(
            "You have as many lists as one person can have. A deleted one counts until it is gone for good.",
        ),
        _ => problem,
    })?;
    sqlx::query("UPDATE lists SET taken_over_at=now() WHERE id=$1")
        .bind(id)
        .execute(store.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
    raise_revision(&mut store.tx, id).await?;
    store.owns(id);
    one(ctx, store, id).await
}

/// What a person is asked before an assistant makes them the owner of a list. The name that
/// somebody chose comes last.
pub(super) async fn take_over_question(ctx: &ModuleCtx, p: &Principal, args: &Value) -> String {
    let known = async {
        let id = args["id"].as_str()?.parse().ok()?;
        let mut store = Store::open(ctx, p).await.ok()?;
        store.known(id).ok()?;
        let list = one(ctx, &mut store, id).await.ok()?;
        let (_, seen) = store.seen(ctx, id).await.ok()?;
        store.into_transaction().commit().await.ok()?;
        let name = crate::moves::short(&list.name, 40);
        Some(match list.kind {
            "added" => format!("Added list, {seen} ({name})"),
            "private" => "Private".to_owned(),
            _ => format!("List of the household ({name})"),
        })
    };
    let words = known.await.unwrap_or_else(|| "Unknown list".to_owned());
    format!("As owner you can share and delete it: {words}")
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
        let list = one(ctx, &mut store, id).await.ok()?;
        let (seen_by, seen) = store.seen(ctx, id).await.ok()?;
        store.into_transaction().commit().await.ok()?;
        let tasks = match list.tasks {
            1 => "its 1 task".to_owned(),
            tasks => format!("all {tasks} tasks"),
        };
        let name = crate::moves::short(&list.name, 40);
        Some(match list.kind {
            "added" => {
                // Nobody else gets it back with the list.
                let alone = if seen_by == SeenBy::You {
                    ""
                } else {
                    ", then only for you"
                };
                format!("With {tasks}, restorable for 30 days{alone}: Added list, {seen} ({name})")
            }
            _ => format!("Only when it is empty: List of the household ({name})"),
        })
    };
    known.await.unwrap_or_else(|| "Unknown list".to_owned())
}

/// What others get with a share, for the question before an assistant gives one. Who can change
/// a list also finds what was deleted in it and can still come back.
pub(super) async fn gained(ctx: &ModuleCtx, p: &Principal, args: &Value) -> String {
    let known = async {
        let id: GlobalId = args["object"].as_str()?.parse().ok()?;
        let mut store = Store::open(ctx, p).await.ok()?;
        store.known(id.uuid()).ok()?;
        let list = one(ctx, &mut store, id.uuid()).await.ok()?;
        store.into_transaction().commit().await.ok()?;
        Some(list.tasks)
    };
    let tasks = match known.await {
        Some(1) => "Its 1 task".to_owned(),
        Some(tasks) if tasks > 1 => format!("All {tasks} tasks"),
        // An empty one gets tasks later, and a number that cannot be read is not hidden.
        _ => "All its tasks".to_owned(),
    };
    let can = match args["new_role"].as_str().or(args["role"].as_str()) {
        Some("viewer") => " can be seen",
        _ => " can be seen and changed",
    };
    let subject = args["subject"].as_str().unwrap_or_default();
    let later = if subject.starts_with("stube:core:household:") {
        ", also by people who join later"
    } else {
        ""
    };
    format!("{tasks}{can}{later}")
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
