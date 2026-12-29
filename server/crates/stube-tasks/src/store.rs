//! The one way to lists and tasks: a transaction that knows which lists its caller may use.
//!
//! A list decides who reads and changes the tasks in it. A task has no rule of its own, so
//! nothing finds one by its ID alone.

use stube_sdk::{
    AccountId, CoreProblem, HouseholdTx, ModuleCtx, Principal, Problem, TxScope, authz::ObjectRef,
    db::sqlx,
};
use uuid::Uuid;

use crate::deletions::Kind;

/// Limits a query over tasks to those of the household. For what has no caller, or answers
/// everyone alike: search, exports and links.
pub(crate) const HOUSEHOLD: &str =
    "(list_id IS NULL OR list_id IN (SELECT id FROM household_lists))";

/// A transaction with the lists that the caller may use.
#[derive(Debug)]
pub struct Store {
    pub(crate) tx: HouseholdTx,
    pub(crate) caller: AccountId,
    /// Also deleted ones, whose tasks an undo brings back.
    lists: Vec<Uuid>,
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
    /// Requires an account with household edit permission and a working database.
    pub async fn open(ctx: &ModuleCtx, principal: &Principal) -> Result<Self, Problem> {
        let scope = TxScope::from_principal(principal)?;
        let household = ObjectRef::new("core/household", scope.household().uuid());
        let mut tx = ctx.begin(&scope).await?;
        let caller = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        if !ctx
            .authz()?
            .check(&mut tx, principal, "edit", &household)
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let lists = sqlx::query_scalar("SELECT id FROM household_lists")
            .fetch_all(tx.conn())
            .await
            .map_err(failed)?;
        Ok(Self { tx, caller, lists })
    }

    /// Whether the caller may use the list that a task names. The original lists have no ID
    /// there.
    fn reaches(&self, list: Option<Uuid>) -> bool {
        list.is_none_or(|id| self.lists.contains(&id))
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
        let Some(id) = id else { return Ok(None) };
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

    /// Locks a task and returns its revision. Every change of one starts here. A task in a
    /// list that the caller may not use gets the answer for an unknown one.
    pub(crate) async fn task(&mut self, kind: Kind, id: Uuid) -> Result<i64, Problem> {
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
            .filter(|(_, list)| self.reaches(*list))
            .map(|(revision, _)| revision)
            .ok_or_else(missing)
    }

    /// Refuses a deletion with a task in a list that the caller may not use, or none left.
    pub(crate) async fn deletion(&mut self, id: Uuid) -> Result<(), Problem> {
        let lists: Vec<Option<Uuid>> = sqlx::query_scalar(
            "SELECT list_id FROM shopping_items WHERE deletion_id=$1
               AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days')
             UNION SELECT list_id FROM chores WHERE deletion_id=$1
               AND (deleted_at IS NULL OR deleted_at > now() - interval '30 days')",
        )
        .bind(id)
        .fetch_all(self.tx.conn())
        .await
        .map_err(failed)?;
        if lists.is_empty() || !lists.into_iter().all(|list| self.reaches(list)) {
            return Err(missing());
        }
        Ok(())
    }

    /// Returns the transaction for atomic reply storage and commit.
    #[must_use]
    pub fn into_transaction(self) -> HouseholdTx {
        self.tx
    }
}
