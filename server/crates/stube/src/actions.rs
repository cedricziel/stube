//! Runs the action a claimed job was approved for, in the owning module's context and one
//! transaction that holds the member's approval until the action commits
//! (household-workflows D4, D8). `stube_jobs::dispatch` names the lock order.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::comparisons::ComparisonStores;
use stube_db::{Db, ModuleTxSource};
use stube_jobs::KindRegistry;
use stube_jobs::dispatch::{ActionClaim, ActionHost, Execution};
use stube_sdk::actions::{ActionError, ActionHandler};
use stube_sdk::{
    AllContributions, BoxFuture, GlobalId, HouseholdTx, ModuleCtx, Problem, TxScope, TxSource as _,
};

/// The modules of this process whose actions its jobs may run.
pub(crate) struct Actions {
    pub(crate) db: Db,
    pub(crate) kinds: Arc<KindRegistry>,
    pub(crate) contributions: Arc<AllContributions>,
    pub(crate) contexts: BTreeMap<&'static str, ModuleCtx>,
    pub(crate) comparison_stores: ComparisonStores,
}

impl fmt::Debug for Actions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Actions")
            .field("modules", &self.contexts.keys())
            .finish_non_exhaustive()
    }
}

impl ActionHost for Actions {
    fn run(&self, claim: ActionClaim) -> BoxFuture<'_, Result<(), ActionError>> {
        Box::pin(self.dispatch(claim))
    }
}

impl Actions {
    async fn dispatch(&self, claim: ActionClaim) -> Result<(), ActionError> {
        let scope = TxScope::for_job(claim.household(), "core.action");
        let core = ModuleTxSource::core(self.db.clone());
        let mut read = core.begin(&scope).await.map_err(refused)?;
        let asked = claim.asked(read.conn()).await?;
        read.rollback().await.map_err(refused)?;
        let (owner, handler) = self
            .contributions
            .get::<Box<dyn ActionHandler>>()
            .find(|(_, handler)| handler.descriptor().action == asked.action)
            .ok_or(ActionError::Forbidden)?;
        // A module that did not start says nothing about the approval.
        let target = self.contexts.get(owner).ok_or(ActionError::Unavailable)?;
        let mut instance = self.db.instance_tx().await.map_err(failed)?;
        claim.admit(&asked, &mut instance).await?;
        instance.commit().await.map_err(failed)?;

        let mut tx = target.begin(&scope).await.map_err(refused)?;
        let execution = claim.execution(&mut tx, &self.kinds).await?;
        self.hold_source(&mut tx, &execution).await?;
        let call = execution.call(&mut tx).await?.with_transaction(tx)?;
        handler.descriptor().check_input(call.input())?;
        match handler.invoke(target, &call).await {
            // The handler did not commit the transaction that holds the approval, so nothing
            // it may have done elsewhere counts as the approved action.
            Ok(_) if call.take_transaction().is_ok() => Err(ActionError::Internal),
            Ok(_) => Ok(()),
            // A handler cannot tell a lost connection from a fault of its own. Repeating
            // the key is safe either way, and the job's attempts bound it.
            Err(ActionError::Internal) => Err(ActionError::Unavailable),
            Err(error) => Err(error),
        }
    }

    async fn hold_source(
        &self,
        tx: &mut HouseholdTx,
        execution: &Execution,
    ) -> Result<(), ActionError> {
        let records = self
            .comparison_stores
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(execution.module())
            .cloned()
            .ok_or(ActionError::Unavailable)?;
        let row = GlobalId::from_parts(execution.module(), "record", execution.row())
            .map_err(|_| ActionError::Forbidden)?;
        records
            .lock_comparison_for_action(
                tx,
                &execution.reader(),
                execution.binding(),
                execution.generation(),
                execution.consumer(),
                &row,
            )
            .await
            .map_err(refused)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(failed)`, which passes the error by value"
)]
fn failed(error: stube_db::DbError) -> ActionError {
    tracing::warn!(%error, "reading an action's account and household failed");
    ActionError::Unavailable
}

/// Whoever may not read the source any more ended the approval; anything else is transient.
#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(refused)`, which passes the problem by value"
)]
fn refused(problem: Problem) -> ActionError {
    if problem.status().is_client_error() {
        ActionError::Stopped
    } else {
        ActionError::Unavailable
    }
}
