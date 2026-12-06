//! Household transactions for a module (design D5).

use stube_sdk::BoxFuture;
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};

use crate::Db;

/// Opens household transactions for one module: bound to the scope's
/// household, outside instance scope, with the module's schema first on the
/// `search_path` and `pg_temp` last.
#[derive(Debug, Clone)]
pub struct ModuleTxSource {
    db: Db,
    search_path: String,
}

impl ModuleTxSource {
    /// Household transactions for module `id`, in schema `m_<id>`.
    #[must_use]
    pub fn new(db: Db, id: &str) -> Self {
        Self {
            db,
            search_path: format!("m_{}, public, pg_temp", id.replace('-', "_")),
        }
    }
}

impl TxSource for ModuleTxSource {
    fn begin<'a>(&'a self, scope: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>> {
        Box::pin(async move {
            let household = scope.household();
            let mut tx = self.db.pool().begin().await.map_err(internal)?;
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
            Ok(HouseholdTx::new(tx, household, self.search_path.clone()))
        })
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    tracing::error!(%error, "could not begin a household transaction");
    Problem::core(CoreProblem::Internal)
}
