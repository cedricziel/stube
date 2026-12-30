//! The one way to lists and tasks: a transaction that knows which lists its caller may use.
//!
//! A list decides who reads and changes the tasks in it. A task has no rule of its own, so
//! nothing finds one by its ID alone.

use std::collections::BTreeSet;

use serde_json::Value;
use stube_sdk::{
    AccountId, CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem, TxScope,
    authz::{AuthzTypeDef, ObjectRef},
    collections::{
        Collections,
        added::{Added, Row},
    },
    db::sqlx,
};
use uuid::Uuid;

use crate::deletions::Kind;

/// The private list of each member. The household's part is all lists in `household_lists`.
pub(crate) const PRIVATE: Collections =
    Collections::new("tasks", "private", "private_lists").private_only();
/// The lists that people add. Only the person who adds one uses it.
pub(crate) const ADDED: Added = Added::new("tasks", "added", "lists");

/// Without roles nobody can share one: every check here takes who finds a list for someone who
/// can change it.
pub(crate) fn added_type() -> AuthzTypeDef {
    let mut added = ADDED.authz_type();
    added.share_roles.clear();
    added
}

/// Limits a query over tasks to those of the household. For what has no caller, or answers
/// everyone alike: search, exports and links.
pub(crate) const HOUSEHOLD: &str =
    "(list_id IS NULL OR list_id IN (SELECT id FROM household_lists))";

/// A transaction with the lists that the caller may use.
#[derive(Debug)]
pub struct Store {
    pub(crate) tx: HouseholdTx,
    pub(crate) caller: AccountId,
    /// Whether the household's lists are among them. A guest has no part in those.
    pub(crate) household: bool,
    pub(crate) private: Option<Uuid>,
    /// Those that the caller added and has not deleted.
    pub(crate) added: Vec<Row>,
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

fn missing() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

impl Store {
    /// Checks live access before any read, mutation or replay.
    ///
    /// # Errors
    /// Requires an account that may use a list, and a working database.
    pub async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let household = ObjectRef::new("core/household", scope.household().uuid());
        let mut tx = ctx.begin(&scope).await?;
        let caller = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let private = PRIVATE.open(ctx, &mut tx, principal, "edit").await?.private;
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
            lists,
        })
    }

    /// Whether the caller may use the list that a task names. The original lists have no ID
    /// there.
    fn reaches(&self, list: Option<Uuid>) -> bool {
        list.map_or(self.household, |id| self.lists.contains(&id))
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

    pub(crate) fn is_added(&self, list: Uuid) -> bool {
        self.added.iter().any(|row| row.id == list)
    }

    /// Whether nobody but the caller uses this list.
    pub(crate) fn only_mine(&self, list: Uuid) -> bool {
        self.is_private(list) || self.is_added(list)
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
        if !self.household || list.is_some_and(|id| self.only_mine(id)) {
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
        let known = lists.iter().all(|list| self.reaches(*list));
        if !known || (lists.is_empty() && !self.household) {
            return Err(missing());
        }
        Ok(())
    }

    /// Refuses a list that the caller may not use like one that does not exist.
    pub(crate) fn known(&self, list: Uuid) -> Result<(), Problem> {
        self.reaches(Some(list)).then_some(()).ok_or_else(missing)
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
        found
            .map(|(revision, list)| Task { revision, list })
            .filter(|task| self.reaches(task.list))
            .ok_or_else(missing)
    }

    /// Refuses a deletion with a task in a list that the caller may not use, or none left.
    pub(crate) async fn deletion(&mut self, id: Uuid) -> Result<(), Problem> {
        let lists = self.lists_of(id).await?;
        if lists.is_empty() || !lists.into_iter().all(|list| self.reaches(list)) {
            return Err(missing());
        }
        Ok(())
    }

    async fn lists_of(&mut self, deletion: Uuid) -> Result<Vec<Option<Uuid>>, Problem> {
        sqlx::query_scalar(
            "SELECT list_id FROM shopping_items WHERE deletion_id=$1
               AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days')
             UNION SELECT list_id FROM chores WHERE deletion_id=$1
               AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days')",
        )
        .bind(deletion)
        .fetch_all(self.tx.conn())
        .await
        .map_err(failed)
    }

    /// Returns the transaction for atomic reply storage and commit.
    #[must_use]
    pub fn into_transaction(self) -> HouseholdTx {
        self.tx
    }
}
