//! Instance-scope transactions: rows admitted by `stube_instance_*` policies,
//! never household rows. Not reachable from `ModuleCtx`.

use sqlx::{PgConnection, Postgres, Transaction};

use crate::{Db, DbError};

const SEARCH_PATH: &str = "core, public, pg_temp";

/// A transaction in instance scope.
#[derive(Debug)]
pub struct InstanceTx {
    tx: Transaction<'static, Postgres>,
}

impl Db {
    /// Begins a transaction in instance scope: no household, `stube.scope =
    /// 'instance'`, `search_path = core, public, pg_temp`.
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlx`] when the database fails.
    pub async fn instance_tx(&self) -> Result<InstanceTx, DbError> {
        let mut tx = self.pool().begin().await?;
        sqlx::query(
            "SELECT set_config('stube.household_id', '', true), \
                    set_config('stube.scope', 'instance', true), \
                    set_config('search_path', $1, true)",
        )
        .bind(SEARCH_PATH)
        .execute(&mut *tx)
        .await?;
        Ok(InstanceTx { tx })
    }
}

impl InstanceTx {
    /// The transaction, for host code that hands it to a delivery transaction.
    #[doc(hidden)]
    #[must_use]
    pub fn into_transaction(self) -> Transaction<'static, Postgres> {
        self.tx
    }

    /// The connection, for queries. Never use it for transaction control
    /// (`COMMIT`, `ROLLBACK`): end the transaction with [`Self::commit`] or
    /// [`Self::rollback`].
    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Commits, after checking that no statement changed the scope settings;
    /// otherwise rolls back.
    ///
    /// # Errors
    ///
    /// [`DbError::BindingChanged`] when a setting changed, or
    /// [`DbError::Sqlx`].
    pub async fn commit(mut self) -> Result<(), DbError> {
        let (household, scope, search_path): (Option<String>, Option<String>, String) =
            sqlx::query_as(
                "SELECT current_setting('stube.household_id', true), \
                        current_setting('stube.scope', true), \
                        current_setting('search_path')",
            )
            .fetch_one(&mut *self.tx)
            .await?;
        let bound = household.unwrap_or_default().is_empty()
            && scope.as_deref() == Some("instance")
            && search_path == SEARCH_PATH;
        if !bound {
            self.tx.rollback().await?;
            return Err(DbError::BindingChanged);
        }
        self.tx.commit().await?;
        Ok(())
    }

    /// Rolls back.
    ///
    /// # Errors
    ///
    /// [`DbError::Sqlx`] when the database fails.
    pub async fn rollback(self) -> Result<(), DbError> {
        self.tx.rollback().await?;
        Ok(())
    }
}
