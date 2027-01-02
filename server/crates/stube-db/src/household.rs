//! Household transactions for a module (design D5).

use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{Actor, HouseholdTx, TxScope, TxSource};
use stube_sdk::{BoxFuture, CORE_ID};

use crate::{Db, DbError};

/// Opens household transactions for one module: bound to the scope's
/// household, outside instance scope, with the module's schema first on the
/// `search_path` and `pg_temp` last.
///
/// The binding is checked at commit (see [`HouseholdTx`]); it guards against
/// accidental setting changes by trusted native code, not deliberate ones.
#[derive(Debug, Clone)]
pub struct ModuleTxSource {
    db: Db,
    search_path: String,
    /// The module whose request writes are checked at commit; none for the core.
    module: Option<String>,
}

impl ModuleTxSource {
    /// Household transactions for module `id`, in schema `m_<id>`.
    ///
    /// # Errors
    ///
    /// [`DbError::InvalidModuleId`] unless `m_<id>` is a plain lowercase
    /// schema name, the same rule the migration runner applies.
    pub fn new(db: Db, id: &str) -> Result<Self, DbError> {
        let schema = crate::migrate::module_schema(id)
            .ok_or_else(|| DbError::InvalidModuleId { id: id.into() })?;
        Ok(Self {
            db,
            search_path: format!("{schema}, public, pg_temp"),
            module: (id != CORE_ID).then(|| id.to_owned()),
        })
    }

    /// Household transactions for a core crate, with schema `core` first on the
    /// `search_path`. Core tables are still subject to row-level security.
    #[must_use]
    pub fn core(db: Db) -> Self {
        Self {
            db,
            search_path: "core, public, pg_temp".to_owned(),
            module: None,
        }
    }
}

impl TxSource for ModuleTxSource {
    fn begin<'a>(&'a self, scope: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
        self.begin_scoped(scope, "BEGIN ISOLATION LEVEL READ COMMITTED")
    }
}

impl ModuleTxSource {
    /// Only read-only exports can use an older snapshot. Never commit module writes here.
    pub(crate) fn read_snapshot<'a>(
        &'a self,
        scope: &'a TxScope,
    ) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
        self.begin_scoped(scope, "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
    }

    fn begin_scoped<'a>(
        &'a self,
        scope: &'a TxScope,
        statement: &'static str,
    ) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
        Box::pin(async move {
            let household = scope.household();
            // Jobs and events are not checked: a purge waits for the module's running
            // jobs, and an event delivery holds the module's lock. Every other actor is,
            // also a new kind.
            let guarded = match scope.actor() {
                Actor::Job(_) | Actor::Event(_) => None,
                _ => self.module.as_deref(),
            };
            // The commit's check reads the household's choice after taking a lock, which
            // an older snapshot would not show; a core transaction may carry that check
            // too.
            let begun = self.db.pool().begin_with(statement).await;
            let mut tx = begun.map_err(|e| match e {
                // Overload, not a fault: callers may retry.
                sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed => {
                    Problem::core(CoreProblem::NotReady)
                }
                e => internal(e),
            })?;
            sqlx::query(
                "SELECT set_config('stube.household_id', $1, true), \
                        set_config('stube.scope', '', true), \
                        set_config('search_path', $2, true)",
            )
            .bind(household.uuid().to_string())
            .bind(&self.search_path)
            .execute(&mut *tx)
            .await
            .map_err(internal)?;
            let mut tx = HouseholdTx::new(tx, household, self.search_path.clone());
            tx.set_automation_parent(scope.automation_parent());
            if let Some(module) = guarded {
                tx.guard_module_writes(module);
            }
            Ok(tx)
        })
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    stube_sdk::database::note(&error);
    tracing::error!(%error, "could not begin a household transaction");
    Problem::core(CoreProblem::Internal)
}
