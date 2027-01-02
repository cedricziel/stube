//! Household weekly assignments.
use crate::deletions::{self, Deletion, Kind, Restored};
use crate::phone::{OnPhone, on_one_line};
use crate::store::{HOUSEHOLD, Store, failed};
use futures_util::TryStreamExt as _;
use serde::Serialize;
use serde_json::json;
use std::collections::BTreeSet;
use stube_ical::TaskChange;
use stube_sdk::{
    BoxFuture, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx, ObjectResolver,
    ObjectSummary, Page, PageRequest, Principal, Problem, TxScope,
    authz::{AuthzTypeDef, ObjectRef},
    db::sqlx::{self, AssertSqlSafe},
    exports::ExportSink,
    query_fingerprint,
    time::{Date, OffsetDateTime},
};
use uuid::Uuid;

pub(super) fn chore_type() -> AuthzTypeDef {
    AuthzTypeDef::new("chore")
        .permission("view", ["household:edit"])
        .permission("edit", ["household:edit"])
        .visibility("view")
}

/// One weekly household commitment.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Chore {
    /// Local chore ID.
    pub id: Uuid,
    /// Member-entered description.
    pub title: String,
    /// Next occurrence as a calendar date.
    pub due_on: String,
    /// Only present while the assignee can edit the household.
    pub assignee: Option<stube_sdk::AccountId>,
    /// Expected revision for a correction.
    pub revision: i64,
    /// What its phone text needs people to know.
    #[serde(flatten)]
    pub phone: OnPhone,
}

pub(crate) async fn editors(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
) -> Result<BTreeSet<Uuid>, Problem> {
    let home = ObjectRef::new("core/household", tx.household().uuid());
    Ok(ctx
        .authz()?
        .list_subjects(tx, &home, "edit")
        .await?
        .into_iter()
        .filter(|s| s.type_name == "core/account" && s.relation.is_none())
        .map(|s| s.id)
        .collect())
}

fn invalid(path: &str) -> Problem {
    Problem::validation([FieldError::new(path, "Enter a valid weekly assignment.")])
}

pub(crate) fn date(value: &str, path: &str) -> Result<Date, Problem> {
    use stube_sdk::time::format_description::parse_borrowed;
    let fmt = parse_borrowed::<2>("[year]-[month]-[day]").map_err(|e| Problem::internal(&e))?;
    Date::parse(value, &fmt)
        .ok()
        .filter(|d| d.year() > 0 && value.len() == 10 && d.to_string() == value)
        .ok_or_else(|| invalid(path))
}

/// The change of the date in the phone's text.
fn on(due: Date) -> Result<TaskChange, Problem> {
    let due = stube_ical::day(&due.to_string()).ok_or_else(|| invalid("/due_on"))?;
    Ok(TaskChange {
        due: Some(due),
        ..TaskChange::default()
    })
}

fn valid_title(title: &str) -> Result<&str, Problem> {
    let title = title.trim();
    if title.is_empty() || title.contains('\0') || title.chars().count() > 200 {
        return Err(invalid("/title"));
    }
    Ok(title)
}

impl Store {
    /// Assign a weekly chore to a current editor.
    ///
    /// # Errors
    /// Invalid dates, titles or assignments fail validation.
    pub async fn add_chore(
        &mut self,
        ctx: &ModuleCtx,
        title: &str,
        due_on: &str,
        assignee: Uuid,
    ) -> Result<Chore, Problem> {
        self.add_chore_to(ctx, title, due_on, assignee, None).await
    }
    pub(super) async fn add_chore_to(
        &mut self,
        ctx: &ModuleCtx,
        title: &str,
        due_on: &str,
        assignee: Uuid,
        list_id: Option<Uuid>,
    ) -> Result<Chore, Problem> {
        let title = valid_title(title)?;
        let due = date(due_on, "/due_on")?;
        self.changeable(list_id)?;
        if !self.people(ctx, list_id).await?.contains(&assignee) {
            return Err(invalid("/assignee"));
        }
        let list_id = self.list_to_change(list_id, Kind::Chore).await?;
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO chores(household_id,id,title,due_on,assignee,list_id) VALUES($1,$2,$3,$4,$5,$6)",
        )
        .bind(self.tx.household())
        .bind(id)
        .bind(title)
        .bind(due)
        .bind(assignee)
        .bind(list_id).execute(self.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Chore {
            id,
            title: title.to_owned(),
            due_on: due_on.to_owned(),
            assignee: Some(
                stube_sdk::AccountId::from_uuid(assignee).map_err(|e| Problem::internal(&e))?,
            ),
            revision: 0,
            phone: OnPhone::default(),
        })
    }
    /// Advance the occurrence shown to the caller by exactly one week.
    ///
    /// # Errors
    /// A stale date or a changed assignment needs a fresh read. Taking over
    /// is explicit and applies only when the former assignee is ineligible.
    pub async fn complete_chore(
        &mut self,
        ctx: &ModuleCtx,
        id: Uuid,
        due_on: &str,
        take_over: bool,
    ) -> Result<Chore, Problem> {
        let found = self.task(Kind::Chore, id).await;
        let list = found.as_ref().ok().and_then(|task| task.list);
        let allowed = self.people(ctx, list).await?;
        found?;
        let (title, current, account): (String, Date, Uuid) =
            sqlx::query_as("SELECT title,due_on,assignee FROM chores WHERE id=$1")
                .bind(id)
                .fetch_one(self.tx.conn())
                .await
                .map_err(failed)?;
        let expected = date(due_on, "/due_on")?;
        let needs_takeover = !allowed.contains(&account);
        if expected != current || take_over != needs_takeover {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let assignee = if take_over {
            self.caller
        } else {
            stube_sdk::AccountId::from_uuid(account).map_err(|e| Problem::internal(&e))?
        };
        let next = match self.next_week(id).await? {
            Some(day) => date(&day.to_string(), "/due_on")?,
            None => current
                .checked_add(stube_sdk::time::Duration::days(7))
                .filter(|d| d.year() <= 9999)
                .ok_or_else(|| invalid("/due_on"))?,
        };
        let change = TaskChange {
            done: Some(false),
            ..on(next)?
        };
        let phone = self.follow(id, &change).await?;
        let revision = sqlx::query_scalar(
            "UPDATE chores SET due_on=$2,assignee=$3,revision=core.next_version(revision),
             updated_at=now() WHERE id=$1 RETURNING revision",
        )
        .bind(id)
        .bind(next)
        .bind(assignee.uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Chore {
            id,
            title,
            due_on: next.to_string(),
            assignee: Some(assignee),
            revision,
            phone,
        })
    }
    /// Replaces the name, date and assignee for the revision the member saw.
    ///
    /// # Errors
    /// Invalid input fails validation. A newer revision conflicts.
    pub(super) async fn edit_chore(
        &mut self,
        ctx: &ModuleCtx,
        id: Uuid,
        title: &str,
        due_on: &str,
        assignee: stube_sdk::AccountId,
        revision: i64,
    ) -> Result<Chore, Problem> {
        let title = valid_title(title)?;
        let due = date(due_on, "/due_on")?;
        let found = self.task(Kind::Chore, id).await;
        let list = found.as_ref().ok().and_then(|task| task.list);
        let allowed = self.people(ctx, list).await?;
        if !allowed.contains(&assignee.uuid()) {
            return Err(invalid("/assignee"));
        }
        if found?.revision != revision {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let (name, day): (String, Date) =
            sqlx::query_as("SELECT title,due_on FROM chores WHERE id=$1")
                .bind(id)
                .fetch_one(self.tx.conn())
                .await
                .map_err(failed)?;
        let mut change = TaskChange::default();
        if name != title || day != due {
            change = on(due)?;
            change.title = (name != title).then(|| on_one_line(title));
        }
        let phone = self.follow(id, &change).await?;
        let revision = sqlx::query_scalar(
            "UPDATE chores SET title=$2,due_on=$3,assignee=$4,
             revision=core.next_version(revision),updated_at=now() WHERE id=$1 RETURNING revision",
        )
        .bind(id)
        .bind(title)
        .bind(due)
        .bind(assignee.uuid())
        .fetch_one(self.tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        Ok(Chore {
            id,
            title: title.to_owned(),
            due_on: due_on.to_owned(),
            assignee: Some(assignee),
            revision,
            phone,
        })
    }
    /// Deletes a chore for the revision the member saw.
    pub(super) async fn delete_chore(
        &mut self,
        ctx: &ModuleCtx,
        id: Uuid,
        revision: i64,
    ) -> Result<Deletion, Problem> {
        let deleted = deletions::delete(ctx, self, (Kind::Chore, id), revision).await;
        self.people(ctx, None).await?;
        deleted
    }
    /// Undoes one deletion, which may hold chores.
    pub(super) async fn restore(
        &mut self,
        ctx: &ModuleCtx,
        deletion_id: Uuid,
    ) -> Result<Restored, Problem> {
        let restored = deletions::restore(self, deletion_id).await;
        self.people(ctx, None).await?;
        restored
    }
}

/// Read assignments, hiding assignees who can no longer edit.
///
/// # Errors
/// Returns forbidden without edit or validation for a bad cursor.
pub async fn list(
    ctx: &ModuleCtx,
    p: &Principal,
    request: &PageRequest,
) -> Result<Page<Chore>, Problem> {
    selected(
        ctx,
        p,
        &crate::lists::Selection {
            page: request.clone(),
            list_id: None,
        },
    )
    .await
}
pub(super) async fn selected(
    ctx: &ModuleCtx,
    p: &Principal,
    selection: &crate::lists::Selection,
) -> Result<Page<Chore>, Problem> {
    const OP: &str = "tasks_list_chores";
    let mut store = Store::open(ctx, p).await?;
    let request = &selection.page;
    let list_id = store.list(selection.list_id, Kind::Chore).await?;
    let fp = query_fingerprint(selection)?;
    let after = match &request.cursor {
        None => Uuid::nil(),
        Some(cursor) => serde_json::from_value(ctx.cursors().open(p, OP, fp, cursor)?)
            .map_err(|e| Problem::internal(&e))?,
    };
    let limit = request.limit();
    let mut rows: Vec<(Uuid, String, Date, Uuid, i64, bool, bool)> = sqlx::query_as(
        "SELECT id,title,due_on,assignee,revision,coalesce(p.has_more,false),coalesce(p.repeats,false)
         FROM chores AS t LEFT JOIN phone_tasks AS p ON p.chore_id=t.id
         WHERE id>$1 AND t.list_id IS NOT DISTINCT FROM $3
         AND deleted_at IS NULL ORDER BY id LIMIT $2",
    )
    .bind(after)
    .bind(i64::from(limit) + 1)
    .bind(list_id)
    .fetch_all(store.tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let allowed = store.people(ctx, list_id).await?;
    store.into_transaction().commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|row| ctx.cursors().seal(p, OP, fp, &json!(row.0)))
            .transpose()?
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|(id, title, due, account, revision, more, repeats)| Chore {
            id,
            title,
            due_on: due.to_string(),
            assignee: allowed
                .get(&account)
                .and_then(|id| stube_sdk::AccountId::from_uuid(*id).ok()),
            revision,
            phone: OnPhone::new(more, repeats),
        })
        .collect();
    Ok(Page { items, next_cursor })
}

pub(super) struct Resolver;
impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        "tasks/chore"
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
                .filter(|id| id.module() == "tasks" && id.type_name() == "chore")
                .map(GlobalId::uuid)
                .collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, String, OffsetDateTime, Option<Uuid>)> =
                sqlx::query_as(AssertSqlSafe(format!(
                    "SELECT id,title,updated_at,list_id FROM chores
                 WHERE id=ANY($1) AND deleted_at IS NULL AND {HOUSEHOLD}"
                )))
                .bind(ids)
                .fetch_all(tx.conn())
                .await
                .map_err(|e| Problem::internal(&e))?;
            tx.commit().await?;
            rows.into_iter()
                .map(|(id, title, updated, list_id)| {
                    let id = GlobalId::from_parts("tasks", "chore", id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        id,
                        self.object_type(),
                        title,
                        "list",
                        updated,
                        list_id.map_or_else(
                            || "/tasks/chores".to_owned(),
                            |id| format!("/tasks/lists/stube:tasks:list:{id}"),
                        ),
                    ))
                })
                .collect()
        })
    }
}

/// Writes the chores that `filter` names. `people` can do them, or else who can change what is
/// the household's.
pub(super) async fn export(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    people: Option<BTreeSet<Uuid>>,
    filter: &str,
    out: &mut dyn ExportSink,
) -> Result<(), Problem> {
    let people = match people {
        Some(people) => people,
        None => editors(ctx, tx).await?,
    };
    let allowed = Vec::from_iter(people);
    let mut file = out.file("tasks/chores.json").await?;
    file.write_all(b"[")?;
    let mut rows = sqlx::query_scalar::<_, String>(AssertSqlSafe(format!(
        "SELECT json_build_object('id',id,'list_id',list_id,'title',title,'due_on',due_on,'frequency','weekly',
 'assignee',CASE WHEN assignee = ANY($1) THEN assignee END,
 'ical',(SELECT ical FROM phone_tasks WHERE chore_id=chores.id))::text
 FROM chores WHERE deleted_at IS NULL AND {filter} ORDER BY id"
    )))
    .bind(allowed)
    .fetch(tx.conn());
    let mut first = true;
    while let Some(row) = rows.try_next().await.map_err(|e| Problem::internal(&e))? {
        if !first {
            file.write_all(b",")?;
        }
        file.write_all(row.as_bytes())?;
        first = false;
    }
    file.write_all(b"]")
}
