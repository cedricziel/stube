//! What a claimed job may do in its member's name (household-workflows D4, D8). The host
//! reads all of it from the execution recorded for exactly this claim; the payload, the
//! module and the caller supply nothing.
//!
//! Locks, in order: the modules' advisory locks by name, the source collection,
//! membership and binding (the caller, through Records), then membership, grant, binding
//! and approval (`approval::lock_live`), whatever the target locks, and last the job row. The
//! first ones are held until the target commits. The job row is not: a heartbeat updates
//! it, so holding it would cost the action its own lease. `HouseholdTx::guard_job` takes it
//! for the commit alone. A heartbeat, a cancel or an outcome therefore waits at most for
//! one commit. A heartbeat and an outcome take nothing after the row, and a module purge
//! takes its module's lock before it. A module that cancels a job and then waits for one of
//! these locks makes the commit give up after its bounded wait; the action rolls back and
//! may be repeated.
//!
//! Whether the member's account is active and the household still exists and is not
//! suspended is read before the action's transaction (`ActionClaim::admit`) and not held:
//! accounts are visible only in instance scope. Disabling an account or deleting or
//! suspending a household stops later actions, while one that is already past the check
//! may finish.
//!
//! An attempt that lost its claim is always `Unavailable`. Another attempt decides about the
//! job, so this one must not report anything final.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use sqlx::PgConnection;
use stube_db::InstanceTx;
use stube_sdk::actions::{ActionCall, ActionDispatcher, ActionError};
use stube_sdk::jobs::{JobError, JobId};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{AccountId, BoxFuture, HouseholdId, Principal};
use uuid::Uuid;

use crate::approval::{Consent, lock_live};
use crate::enqueue::module_enabled;
use crate::queue::Claimed;
use crate::registry::KindRegistry;

/// Runs the action bound to a claim; the host implements it over the modules it started.
pub trait ActionHost: fmt::Debug + Send + Sync {
    /// Runs the action of `claim`.
    ///
    /// # Errors
    ///
    /// A safe [`ActionError`].
    fn run(&self, claim: ActionClaim) -> BoxFuture<'_, Result<(), ActionError>>;
}

/// One attempt of a household job, as its worker claimed it.
#[derive(Clone)]
pub struct ActionClaim {
    job: JobId,
    token: Uuid,
    household: HouseholdId,
}

impl fmt::Debug for ActionClaim {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ActionClaim")
            .field("job", &self.job)
            .field("household", &self.household)
            .finish_non_exhaustive()
    }
}

/// The dispatcher a job context carries.
struct Dispatcher {
    host: Arc<dyn ActionHost>,
    claim: ActionClaim,
}

impl ActionDispatcher for Dispatcher {
    fn dispatch(&self) -> BoxFuture<'_, Result<(), ActionError>> {
        self.host.run(self.claim.clone())
    }
}

/// The dispatcher for `job`; none for an instance job or without a host.
pub(crate) fn dispatcher(
    registry: &KindRegistry,
    job: &Claimed,
) -> Option<Arc<dyn ActionDispatcher>> {
    Some(Arc::new(Dispatcher {
        host: registry.action_host()?,
        claim: ActionClaim {
            job: job.id,
            token: job.claim_token,
            household: job.household?,
        },
    }))
}

/// What a claim asks for, read before the action's own transaction is open.
pub struct Asked {
    /// The action recorded for the claim, so the host can open its owner's transaction.
    pub action: String,
    creator: Option<AccountId>,
}

impl fmt::Debug for Asked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Asked")
            .field("action", &self.action)
            .finish_non_exhaustive()
    }
}

/// The execution of a live claim, before the locks that make its approval certain.
pub struct Execution {
    household: HouseholdId,
    key: Uuid,
    action: String,
    binding: Uuid,
    approval: Uuid,
    generation: i64,
    module: String,
    row: Uuid,
    consumer: String,
    creator: AccountId,
}

impl fmt::Debug for Execution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Execution")
            .field("action", &self.action)
            .field("household", &self.household)
            .finish_non_exhaustive()
    }
}

/// What the execution of a claim records, and who still approves it from which consumer.
struct Recorded {
    cancel_requested: bool,
    execution_key: Uuid,
    action: String,
    binding: Uuid,
    approval: Uuid,
    generation: i64,
    module: String,
    row: Uuid,
    event: Uuid,
    approved_by: Option<(AccountId, String)>,
}

impl ActionClaim {
    /// The household the worker claimed the job in.
    #[must_use]
    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    /// The action recorded for this claim and who approves it.
    ///
    /// # Errors
    ///
    /// [`ActionError::Forbidden`] for a job without an execution, and
    /// [`ActionError::Unavailable`] for a claim that is not current or when the database
    /// failed.
    pub async fn asked(&self, conn: &mut PgConnection) -> Result<Asked, ActionError> {
        let recorded = self.recorded(conn).await?;
        Ok(Asked {
            action: recorded.action,
            creator: recorded.approved_by.map(|(creator, _)| creator),
        })
    }

    /// Checks that the approving account is active and the household is not deleted or
    /// suspended. It holds none; end `tx` before the action's transaction opens.
    ///
    /// # Errors
    ///
    /// [`ActionError::Stopped`] when the account is inactive, the household is gone or
    /// suspended, or the approval ended, and [`ActionError::Unavailable`] when the
    /// database failed.
    pub async fn admit(&self, asked: &Asked, tx: &mut InstanceTx) -> Result<(), ActionError> {
        let admitted: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.accounts WHERE id = $1 AND status = 'active') \
                AND EXISTS (SELECT 1 FROM core.households WHERE id = $2 AND deleted_at IS NULL) \
                AND NOT EXISTS (SELECT 1 FROM core.household_settings \
                  WHERE household_id = $2 AND suspended_at IS NOT NULL)",
        )
        .bind(asked.creator)
        .bind(self.household)
        .fetch_one(tx.conn())
        .await
        .map_err(unavailable)?;
        admitted.then_some(()).ok_or(ActionError::Stopped)
    }

    /// Reads the execution in the action's own transaction `tx`, holds its modules on,
    /// stamps the automation parent and lets `tx` commit only while this claim is live.
    ///
    /// # Errors
    ///
    /// As [`Self::asked`], and [`ActionError::Stopped`] when the job was cancelled, the
    /// approval ended or a module it needs is off.
    pub async fn execution(
        &self,
        tx: &mut HouseholdTx,
        registry: &KindRegistry,
    ) -> Result<Execution, ActionError> {
        if tx.household() != self.household {
            return Err(ActionError::Forbidden);
        }
        let recorded = self.recorded(tx.conn()).await?;
        let (Some((creator, consumer)), false) = (recorded.approved_by, recorded.cancel_requested)
        else {
            return Err(ActionError::Stopped);
        };
        let modules: BTreeSet<&str> = [&recorded.module, &consumer, &recorded.action]
            .map(|name| name.split('.').next().unwrap_or_default())
            .into();
        for module in modules {
            module_enabled(tx.conn(), registry, self.household, module)
                .await
                .map_err(|error| match error {
                    JobError::ModuleDisabled => ActionError::Stopped,
                    _ => ActionError::Unavailable,
                })?;
        }
        tx.set_automation_parent(Some(recorded.event));
        tx.guard_job(self.job.uuid(), self.token);
        Ok(Execution {
            household: self.household,
            key: recorded.execution_key,
            action: recorded.action,
            binding: recorded.binding,
            approval: recorded.approval,
            generation: recorded.generation,
            module: recorded.module,
            row: recorded.row,
            consumer,
            creator,
        })
    }

    async fn recorded(&self, conn: &mut PgConnection) -> Result<Recorded, ActionError> {
        type Row = (
            bool,
            Uuid,
            String,
            Uuid,
            Uuid,
            i64,
            String,
            Uuid,
            Uuid,
            Option<AccountId>,
            Option<String>,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT j.cancel_requested, e.execution_key, e.action, e.binding_id, \
                    e.approval_id, e.generation, e.module, e.row_id, e.event_id, \
                    a.creator_id, a.consumer \
               FROM core.jobs j \
               JOIN core.record_executions e \
                 ON e.household_id = j.household_id AND e.job_id = j.id \
                AND e.event_id = j.automation_parent \
               LEFT JOIN core.record_approvals a \
                 ON a.household_id = e.household_id AND a.binding_id = e.binding_id \
                AND a.approval_id = e.approval_id AND a.generation = e.generation \
                AND a.rule = e.rule AND a.action = e.action \
                AND split_part(a.consumer, '.', 1) = j.module \
              WHERE j.id = $1 AND j.household_id = $2 AND j.claim_token = $3 \
                AND j.state = 'running'",
        )
        .bind(self.job)
        .bind(self.household)
        .bind(self.token)
        .fetch_optional(&mut *conn)
        .await
        .map_err(unavailable)?;
        let Some(row) = row else {
            return Err(self.without_execution(conn).await?);
        };
        Ok(Recorded {
            cancel_requested: row.0,
            execution_key: row.1,
            action: row.2,
            binding: row.3,
            approval: row.4,
            generation: row.5,
            module: row.6,
            row: row.7,
            event: row.8,
            approved_by: row.9.zip(row.10),
        })
    }

    /// Why no execution was found: the job has none, or the claim is no longer current.
    async fn without_execution(&self, conn: &mut PgConnection) -> Result<ActionError, ActionError> {
        let current: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM core.jobs \
              WHERE id = $1 AND household_id = $2 AND claim_token = $3 AND state = 'running')",
        )
        .bind(self.job)
        .bind(self.household)
        .bind(self.token)
        .fetch_one(conn)
        .await
        .map_err(unavailable)?;
        Ok(if current {
            ActionError::Forbidden
        } else {
            ActionError::Unavailable
        })
    }
}

impl Execution {
    /// The comparison's binding.
    #[must_use]
    pub const fn binding(&self) -> Uuid {
        self.binding
    }

    /// The approved generation.
    #[must_use]
    pub const fn generation(&self) -> i64 {
        self.generation
    }

    /// The module that owns the source.
    #[must_use]
    pub fn module(&self) -> &str {
        &self.module
    }

    /// The source row in [`Self::module`].
    #[must_use]
    pub const fn row(&self) -> Uuid {
        self.row
    }

    /// The subscriber the member approved.
    #[must_use]
    pub fn consumer(&self) -> &str {
        &self.consumer
    }

    /// The approving member without any scope, to recheck the source with. Records looks
    /// only at their account, so the least role stands in until theirs is held.
    #[must_use]
    pub fn reader(&self) -> Principal {
        self.member(self.creator, Role::Guest, Scopes::default())
    }

    /// Holds the approval until `tx` ends and returns the call it allows: the member with
    /// their current role and exactly the approved scopes, the confirmed input and the
    /// key every repetition shares. Call it once the source is held.
    ///
    /// # Errors
    ///
    /// [`ActionError::Stopped`] when the approval ended, and
    /// [`ActionError::Unavailable`] when the database failed.
    pub async fn call(&self, tx: &mut HouseholdTx) -> Result<ActionCall, ActionError> {
        let consent = Consent {
            household: self.household,
            binding: self.binding,
            approval: self.approval,
            generation: self.generation,
            module: &self.module,
            row: self.row,
            consumer: &self.consumer,
        };
        let approved = lock_live(tx.conn(), &consent)
            .await
            .map_err(unavailable)?
            .ok_or(ActionError::Stopped)?;
        let scopes = Scopes::from_iter(approved.scopes);
        let actor = self.member(approved.creator, approved.role, scopes);
        ActionCall::new(actor, self.key.to_string(), &self.action, approved.input)
            .map_err(|_| ActionError::Forbidden)
    }

    fn member(&self, account: AccountId, role: Role, scopes: Scopes) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new(self.key.to_string()), scopes)
            .with_account_id(account)
            .with_household_id(self.household)
            .with_membership_role(role)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(unavailable)`, which passes the error by value"
)]
fn unavailable(error: sqlx::Error) -> ActionError {
    tracing::warn!(%error, "checking an action's authority failed");
    ActionError::Unavailable
}
