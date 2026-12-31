//! The one way to lists and tasks: a transaction that knows which lists its caller may use.
//!
//! A list decides who reads and changes the tasks in it. A task has no rule of its own, so
//! nothing finds one by its ID alone.

use std::collections::BTreeSet;

use serde_json::Value;
use stube_sdk::{
    AccountId, CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem, TxScope,
    authz::ObjectRef,
    collections::{
        Collections,
        added::{Added, Row},
        hold_access,
    },
    db::sqlx,
};
use uuid::Uuid;

use crate::deletions::Kind;

/// The private list of each member. The household's part is all lists in `household_lists`.
pub(crate) const PRIVATE: Collections =
    Collections::new("tasks", "private", "private_lists").private_only();
/// The lists that people add. Its owner decides who else sees or changes one.
pub(crate) const ADDED: Added = Added::new("tasks", "added", "lists");

/// Limits a query over tasks to those of the household. For what has no caller, or answers
/// everyone alike: search, exports and links.
pub(crate) const HOUSEHOLD: &str =
    "(list_id IS NULL OR list_id IN (SELECT id FROM household_lists))";

/// What a request does to the access of others until its transaction ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Hold {
    /// It only reads.
    Nothing,
    /// It writes, beside others that write.
    Together,
    /// It changes access itself, so one of these runs at a time in a household.
    Alone,
}

/// A transaction with the lists that the caller may use.
#[derive(Debug)]
pub struct Store {
    pub(crate) tx: HouseholdTx,
    pub(crate) caller: AccountId,
    /// Whether the household's lists are among them. A guest has no part in those.
    pub(crate) household: bool,
    pub(crate) private: Option<Uuid>,
    /// Those that a person added and the caller can see.
    pub(crate) added: Vec<Row>,
    /// Whether the token may change anything. The host refuses a write before it comes here,
    /// so only what a list says about itself needs it.
    pub(crate) writes: bool,
    /// Also the household's deleted ones, whose tasks an undo brings back.
    lists: Vec<Uuid>,
}

/// What a stored answer was about.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Target {
    NewList,
    List(Uuid),
    DeletedList(Uuid),
    /// The list that a task is added to, or the original one.
    In(Option<Uuid>),
    Task(Kind, Uuid),
    Deletion(Uuid),
}

/// A locked task.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Task {
    pub(crate) revision: i64,
    pub(crate) list: Option<Uuid>,
}

#[expect(clippy::needless_pass_by_value, reason = "passed to map_err")]
pub(crate) fn failed(error: sqlx::Error) -> Problem {
    Problem::internal(&error)
}

/// Who can change what is in an added list now.
pub(crate) async fn added_editors(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    list: Uuid,
) -> Result<BTreeSet<Uuid>, Problem> {
    let object = ADDED.object(list);
    let editors = ctx.authz()?.list_subjects(tx, &object, "edit").await?;
    Ok(editors.into_iter().map(|person| person.id).collect())
}

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

impl Store {
    /// Checks live access before a read. A request that writes or repeats an answer uses
    /// `holding`.
    ///
    /// # Errors
    /// Requires an account that may use a list, and a working database.
    pub async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        Self::holding(ctx, principal, Hold::Nothing).await
    }

    /// Checks live access, which stays as it is until the transaction ends.
    pub(crate) async fn holding(
        ctx: &ModuleCtx,
        principal: &Principal,
        hold: Hold,
    ) -> Result<Self, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let tx = ctx.begin(&scope).await?;
        Self::holding_in(ctx, principal, hold, tx).await
    }

    /// Checks live access in a transaction the host already opened for this principal's
    /// household.
    pub(crate) async fn holding_in(
        ctx: &ModuleCtx,
        principal: &Principal,
        hold: Hold,
        mut tx: HouseholdTx,
    ) -> Result<Self, Problem> {
        let scope = TxScope::from_principal(principal)?;
        if tx.household() != scope.household() {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let household = ObjectRef::new("core/household", scope.household().uuid());
        let caller = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let private = PRIVATE.open(ctx, &mut tx, principal, "edit").await?.private;
        if hold == Hold::Alone {
            ctx.authz()?.write(&mut tx, principal, &[], &[]).await?;
        }
        if hold != Hold::Nothing {
            hold_access(ctx, &mut tx, principal).await?;
        }
        let household = ctx
            .authz()?
            .check(&mut tx, principal, "edit", &household)
            .await?;
        if !household && private.is_none() {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let added = ADDED.open(ctx, &mut tx, principal, (true, true)).await?;
        let mut lists: Vec<_> = private
            .into_iter()
            .chain(added.iter().map(|row| row.id))
            .collect();
        if household {
            let shared: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM household_lists")
                .fetch_all(tx.conn())
                .await
                .map_err(failed)?;
            lists.extend(shared);
        }
        Ok(Self {
            tx,
            caller,
            household,
            private,
            added,
            writes: principal.scopes().has("tasks:write"),
            lists,
        })
    }

    /// Whether the caller can see the list that a task names. The original lists have no ID
    /// there.
    fn reaches(&self, list: Option<Uuid>) -> bool {
        list.map_or(self.household, |id| self.lists.contains(&id))
    }

    /// Whether the caller can change what is in a list that they can see. Only who somebody
    /// lets see an added one cannot.
    pub(crate) fn changes(&self, list: Option<Uuid>) -> bool {
        let row = self.added.iter().find(|row| Some(row.id) == list);
        row.is_none_or(|row| row.edits)
    }

    /// Refuses a list that the caller cannot see like an unknown one, and then one that they
    /// can only see. Every change goes through here, also one that is repeated.
    pub(crate) fn changeable(&self, list: Option<Uuid>) -> Result<(), Problem> {
        if !self.reaches(list) {
            return Err(missing());
        }
        self.changes(list)
            .then_some(())
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }

    /// The household's lists are for its editors alone.
    pub(crate) fn household(&self) -> Result<(), Problem> {
        self.household
            .then_some(())
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }

    /// The lists that the caller may use, the household's deleted ones too.
    pub(crate) fn lists(&self) -> &[Uuid] {
        &self.lists
    }

    pub(crate) fn is_private(&self, list: Uuid) -> bool {
        self.private == Some(list)
    }

    /// Whether somebody else added it.
    pub(crate) fn is_others(&self, list: Option<Uuid>) -> bool {
        let row = self.added.iter().find(|row| Some(row.id) == list);
        row.is_some_and(|row| row.owner != Some(self.caller.uuid()))
    }

    pub(crate) fn is_added(&self, list: Uuid) -> bool {
        self.added.iter().any(|row| row.id == list)
    }

    /// Lets the rest of this request use a list that it made or brought back.
    pub(crate) fn adopt(&mut self, mut row: Row) {
        (row.edits, row.deleted_at) = (true, None);
        self.lists.push(row.id);
        self.added.push(row);
    }

    /// Notes that the caller became the owner of a list in this request.
    pub(crate) fn owns(&mut self, list: Uuid) {
        let caller = self.caller.uuid();
        for row in self.added.iter_mut().filter(|row| row.id == list) {
            (row.owner, row.edits) = (Some(caller), true);
        }
    }

    /// Whether it is no list of the household, so that search knows nothing about it.
    pub(crate) fn is_own(&self, list: Uuid) -> bool {
        self.is_private(list) || self.is_added(list)
    }

    /// Who can see what is in this list now.
    pub(crate) async fn audience(
        &mut self,
        ctx: &ModuleCtx,
        list: Option<Uuid>,
    ) -> Result<BTreeSet<Uuid>, Problem> {
        match list {
            Some(id) if self.is_private(id) => Ok(BTreeSet::from([self.caller.uuid()])),
            Some(id) if self.is_added(id) => {
                let seen = ADDED.audience(ctx, &mut self.tx, id).await?;
                Ok(seen.accounts.into_iter().collect())
            }
            _ => crate::chores::editors(ctx, &mut self.tx).await,
        }
    }

    /// Those that the caller deleted and can bring back.
    pub(crate) async fn deleted(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
    ) -> Result<Vec<Row>, Problem> {
        ADDED.deleted(ctx, &mut self.tx, principal).await
    }

    /// Who can do a weekly task in this list. Read it once the task is locked: a demotion may
    /// have committed since `open`, and then this refuses the caller.
    pub(crate) async fn people(
        &mut self,
        ctx: &ModuleCtx,
        list: Option<Uuid>,
    ) -> Result<BTreeSet<Uuid>, Problem> {
        let caller = self.caller.uuid();
        if let Some(id) = list.filter(|id| self.is_added(*id)) {
            let people = added_editors(ctx, &mut self.tx, id).await?;
            if self.changes(list) && !people.contains(&caller) {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            return Ok(people);
        }
        if !self.household || list.is_some_and(|id| self.is_private(id)) {
            return Ok(BTreeSet::from([caller]));
        }
        let editors = crate::chores::editors(ctx, &mut self.tx).await?;
        if !editors.contains(&caller) {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        Ok(editors)
    }

    /// Refuses to repeat an answer about a list that the caller has lost since.
    pub(crate) async fn replay(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
        target: Target,
        answer: &Value,
    ) -> Result<(), Problem> {
        let lists: Vec<Option<Uuid>> = match target {
            Target::NewList => {
                self.household()?;
                if answer["kind"] != "added" {
                    return Ok(());
                }
                let id = answer["id"].as_str().and_then(|id| id.parse().ok());
                vec![Some(id.ok_or_else(missing)?)]
            }
            Target::List(id) => vec![Some(id)],
            Target::DeletedList(id) => {
                let deleted = self.deleted(ctx, principal).await?;
                if deleted.iter().any(|row| row.id == id) {
                    return Ok(());
                }
                vec![Some(id)]
            }
            Target::In(list) => vec![list],
            Target::Task(kind, id) => {
                let sql = match kind {
                    Kind::Item => "SELECT list_id FROM shopping_items WHERE id=$1",
                    Kind::Chore => "SELECT list_id FROM chores WHERE id=$1",
                };
                sqlx::query_scalar(sql)
                    .bind(id)
                    .fetch_all(self.tx.conn())
                    .await
                    .map_err(failed)?
            }
            Target::Deletion(id) => self.lists_of(id).await?,
        };
        // Of what is gone for good nobody can say whose it was. Only the household's answers
        // are repeated then, as they always were.
        if lists.is_empty() && !self.household {
            return Err(missing());
        }
        lists.into_iter().try_for_each(|list| self.changeable(list))
    }

    /// Refuses a list that the caller may not use like one that does not exist.
    pub(crate) fn known(&self, list: Uuid) -> Result<(), Problem> {
        self.reaches(Some(list)).then_some(()).ok_or_else(missing)
    }

    /// As [`Self::list`], for a change of what is in it.
    pub(crate) async fn list_to_change(
        &mut self,
        id: Option<Uuid>,
        kind: Kind,
    ) -> Result<Option<Uuid>, Problem> {
        let list = self.list(id, kind).await?;
        self.changeable(list)?;
        Ok(list)
    }

    /// How tasks name this list, `None` for the original one of this kind. Only the native
    /// default has no ID there: a weekly task in Shopping still names it.
    pub(crate) async fn list(
        &mut self,
        id: Option<Uuid>,
        kind: Kind,
    ) -> Result<Option<Uuid>, Problem> {
        let Some(id) = id else {
            return self.household.then_some(None).ok_or_else(missing);
        };
        self.known(id)?;
        // The lock makes deleting the list wait for a task that is being added to it.
        sqlx::query_scalar(
            "SELECT CASE WHEN legacy=$2 THEN NULL ELSE id END FROM lists
             WHERE id=$1 AND deleted_at IS NULL FOR SHARE",
        )
        .bind(id)
        .bind(kind.original())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(failed)?
        .ok_or_else(missing)
    }

    /// Locks a task. Every change of one starts here. A task in a
    /// list that the caller may not use gets the answer for an unknown one.
    pub(crate) async fn task(&mut self, kind: Kind, id: Uuid) -> Result<Task, Problem> {
        let sql = match kind {
            Kind::Item => {
                "SELECT revision,list_id FROM shopping_items
                 WHERE id=$1 AND deleted_at IS NULL FOR UPDATE"
            }
            Kind::Chore => {
                "SELECT revision,list_id FROM chores
                 WHERE id=$1 AND deleted_at IS NULL FOR UPDATE"
            }
        };
        let found: Option<(i64, Option<Uuid>)> = sqlx::query_as(sql)
            .bind(id)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(failed)?;
        let (revision, list) = found.ok_or_else(missing)?;
        self.changeable(list)?;
        Ok(Task { revision, list })
    }

    /// Refuses a deletion with a task in a list that the caller may not use, or none left. One
    /// made before they could see the list is unknown to them.
    pub(crate) async fn deletion(&mut self, id: Uuid) -> Result<(), Problem> {
        let lists = self.lists_of(id).await?;
        if lists.is_empty() {
            return Err(missing());
        }
        lists.into_iter().try_for_each(|list| self.changeable(list))
    }

    async fn lists_of(&mut self, deletion: Uuid) -> Result<Vec<Option<Uuid>>, Problem> {
        let found: Vec<(Option<Uuid>, bool, bool)> = sqlx::query_as(
            "SELECT t.list_id,coalesce($2=ANY(t.seen_by),false),
                 coalesce(l.taken_over_at>=t.deleted_at,false)
             FROM (SELECT list_id,deleted_at,deletion_seen_by AS seen_by FROM shopping_items
                   WHERE deletion_id=$1
                   UNION ALL SELECT list_id,deleted_at,deletion_seen_by FROM chores
                   WHERE deletion_id=$1) AS t LEFT JOIN lists AS l ON l.id=t.list_id
             WHERE t.deleted_at IS NULL OR t.deleted_at > now() - interval '30 days'",
        )
        .bind(deletion)
        .bind(self.caller)
        .fetch_all(self.tx.conn())
        .await
        .map_err(failed)?;
        // Who took a list over learns nothing that was deleted before they saw it.
        let unseen =
            |(list, seen, before): &(_, bool, bool)| !seen && (*before || self.is_others(*list));
        if found.iter().any(unseen) {
            return Err(missing());
        }
        let mut lists: Vec<_> = found.into_iter().map(|(list, ..)| list).collect();
        lists.dedup();
        Ok(lists)
    }

    /// Returns the transaction for atomic reply storage and commit.
    #[must_use]
    pub fn into_transaction(self) -> HouseholdTx {
        self.tx
    }
}
