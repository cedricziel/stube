//! The daily job that deletes households whose 30 days are over (household-deletion
//! design D1, D2).

use crate::exports::Contexts;
use crate::household_purge::{self, Deleted, JOB, PurgeError};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use stube_blobs::store::BlobStore;
use stube_db::{Db, ModuleTxSource};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{
    AllContributions, BoxFuture, Contributions, CoreProblem, HouseholdId, ModuleError, Problem,
    PurgeHook,
};
const EVERY_DAY: &str = "30 3 * * *";
/// Where a purge stopped, for the log: no cause that could quote a row.
struct Failure {
    step: String,
    table: String,
    reason: String,
}

fn failure(step: impl Into<String>, error: Option<PurgeError>) -> Failure {
    let (table, reason) = match error {
        Some(PurgeError::Table { table, reason }) => (table, reason),
        Some(PurgeError::Left { table }) => (table, "rows are left".to_owned()),
        _ => Default::default(),
    };
    Failure {
        step: step.into(),
        table,
        reason,
    }
}

/// The services the job uses, filled once the core started.
#[derive(Debug)]
pub struct Api {
    db: Db,
    blobs: BlobStore,
    contributions: Arc<AllContributions>,
    contexts: Contexts,
}

impl Api {
    /// The purge job over `db`, `blobs`, the modules' contributions and their contexts.
    #[must_use]
    pub fn new(
        db: Db,
        blobs: BlobStore,
        contributions: Arc<AllContributions>,
        contexts: Contexts,
    ) -> Self {
        Self {
            db,
            blobs,
            contributions,
            contexts,
        }
    }

    /// Purges every due household, oldest first; `true` when one of them failed. A failure
    /// does not stop the others.
    ///
    /// # Errors
    ///
    /// [`PurgeError::Db`] when the list of due households cannot be read.
    pub async fn run(&self) -> Result<bool, PurgeError> {
        let mut failed = false;
        for household in household_purge::due(&self.db).await? {
            let result = match household_purge::start(&self.db, household).await {
                // Restored since the list was read, or finished by another run.
                Err(PurgeError::NotDeleted) => continue,
                Err(error) => Err(failure("start", Some(error))),
                Ok(()) => {
                    tracing::info!(%household, "household purge started");
                    self.purge(household).await
                }
            };
            match result {
                Ok((deleted, files)) => tracing::info!(
                    %household, rows = deleted.rows, tables = deleted.tables, files,
                    "household purge finished"
                ),
                Err(Failure {
                    step,
                    table,
                    reason,
                }) => {
                    failed = true;
                    tracing::error!(%household, step, table, reason, "household purge failed");
                }
            }
        }
        Ok(failed)
    }

    /// Each step can be repeated, and the household's row goes last: an interrupted purge
    /// starts again from the first step.
    async fn purge(&self, household: HouseholdId) -> Result<(Deleted, u64), Failure> {
        for (module, hook) in self.contributions.get::<Box<dyn PurgeHook>>() {
            self.run_hook(household, module, hook.as_ref())
                .await
                .map_err(|_| failure(format!("hook of {module}"), None))?;
        }
        let files = self.blobs.purge_household(household).await;
        let files = files.map_err(|_| failure("files", None))?;
        let deleted = household_purge::delete_rows(&self.db, household)
            .await
            .map_err(|error| failure("rows", Some(error)))?;
        match household_purge::delete_household_row(&self.db, household).await {
            // Another run was faster.
            Ok(()) | Err(PurgeError::NotStarted) => Ok((deleted, files)),
            Err(error) => Err(failure("household", Some(error))),
        }
    }

    async fn run_hook(
        &self,
        household: HouseholdId,
        module: &'static str,
        hook: &dyn PurgeHook,
    ) -> Result<(), Problem> {
        let internal = || Problem::core(CoreProblem::Internal);
        let ctx = self.contexts.get(module).ok_or_else(internal)?;
        let source = ModuleTxSource::new(self.db.clone(), module).map_err(|_| internal())?;
        let scope = TxScope::for_job(household, JOB);
        let mut tx = source.begin(&scope).await.map_err(|_| internal())?;
        sqlx::query("SET LOCAL statement_timeout = '15min'")
            .execute(tx.conn())
            .await
            .map_err(|_| internal())?;
        hook.purge(&ctx, &mut tx).await?;
        tx.commit().await.map_err(|_| internal())
    }
}

/// The handle the core fills once its services exist.
pub type ApiHandle = Arc<OnceLock<Api>>;
struct PurgeJob(ApiHandle);

fn code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

impl JobHandler for PurgeJob {
    fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Some(api) = handle.get() else {
                return JobOutcome::Retry {
                    after: None,
                    code: code("not-ready"),
                };
            };
            match api.run().await {
                Ok(false) => JobOutcome::Done,
                // The next day's run tries again. Retrying here as well would let the runs
                // of several days pile up.
                Ok(true) => JobOutcome::Permanent {
                    code: code("purge-failed"),
                },
                Err(_) => JobOutcome::Retry {
                    after: None,
                    code: code("database-error"),
                },
            }
        })
    }
}

/// Contributes the job and its daily schedule.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(
            JobKind::new(JOB, Arc::new(PurgeJob(handle.clone()))).lease(Duration::from_secs(300)),
        );
        contributions.add(RecurringJob::new(JOB, JOB, EVERY_DAY));
        Ok(())
    }
}
