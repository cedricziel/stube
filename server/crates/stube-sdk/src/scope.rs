//! Which household a database transaction works in. A [`TxScope`] comes only from a
//! verified [`Principal`] or, for core code, from a job or event, so a module cannot
//! open a transaction for a household id it read from a request (R21).

use std::fmt;

use sqlx::{PgConnection, Postgres, Transaction};

use crate::BoxFuture;
use crate::ids::HouseholdId;
use crate::principal::Principal;
use crate::problem::{CoreProblem, Problem};

/// On whose behalf a transaction runs.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Actor {
    /// An authenticated caller.
    Principal(Box<Principal>),
    /// A background job.
    Job(JobRef),
    /// An event delivery.
    Event(EventRef),
}

/// The job a transaction runs for, by job kind (e.g. `files.thumbnail`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRef(String);

impl JobRef {
    /// The job kind.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The event delivery a transaction runs for, by event id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventRef(String);

impl EventRef {
    /// The event id.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The household and actor of a database transaction. Modules get one from a principal;
/// only host code (`core-mint`) can make one for a job or an event.
#[derive(Clone, PartialEq, Eq)]
pub struct TxScope {
    household: HouseholdId,
    actor: Actor,
    /// The host-stamped automation parent, if this scope carries one.
    automation_parent: Option<uuid::Uuid>,
}

impl fmt::Debug for TxScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TxScope")
            .field("household", &self.household)
            .field("actor", &self.actor)
            .finish_non_exhaustive()
    }
}

impl TxScope {
    /// The scope of a request by `principal`, in the household its token is bound to.
    ///
    /// # Errors
    ///
    /// `household-required` when the token is not bound to a household.
    pub fn from_principal(principal: &Principal) -> Result<Self, Problem> {
        let household = principal.require_household()?;
        Ok(Self {
            household,
            actor: Actor::Principal(Box::new(principal.clone())),
            automation_parent: None,
        })
    }

    /// The scope of a job of kind `job` running for `household`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn for_job(household: HouseholdId, job: impl Into<String>) -> Self {
        Self::mint_for_job(household, job)
    }

    /// [`TxScope::for_job`] for SDK types only the host can construct, such as
    /// [`crate::jobs::JobCtx`].
    pub(crate) fn mint_for_job(household: HouseholdId, job: impl Into<String>) -> Self {
        Self {
            household,
            actor: Actor::Job(JobRef(job.into())),
            automation_parent: None,
        }
    }

    /// The scope of delivering event `event` in `household`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn for_event(household: HouseholdId, event: impl Into<String>) -> Self {
        Self {
            household,
            actor: Actor::Event(EventRef(event.into())),
            automation_parent: None,
        }
    }

    /// The household.
    #[must_use]
    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    /// The actor.
    #[must_use]
    pub const fn actor(&self) -> &Actor {
        &self.actor
    }

    /// The host-stamped automation parent of this scope, if any; host code only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn automation_parent(&self) -> Option<uuid::Uuid> {
        self.automation_parent
    }

    pub(crate) fn set_automation_parent(&mut self, parent: Option<uuid::Uuid>) {
        self.automation_parent = parent;
    }
}

/// The name of the advisory lock of one module in one household: held exclusive by a
/// change of the choice and by a purge, shared by what must not overlap them.
#[doc(hidden)]
#[must_use]
pub fn module_lock_name(household: HouseholdId, module: &str) -> String {
    format!("stube/household-module/{household}/{module}")
}

/// How long a commit waits for a change that is under way to a module choice or to the
/// job it acts for.
const COMMIT_WAIT: &str = "2500ms";

/// A database transaction bound to one household: row-level security limits its
/// queries to that household's rows while the binding is in place.
///
/// Before committing it reads `stube.household_id`, `stube.scope` and `search_path`
/// back and rolls back if any of them differs from the binding (design D5), so a
/// transaction left in another household never commits. The check sees only the
/// final values: it catches code that changes a setting by mistake, not code that
/// switches and restores it on purpose. Native modules are trusted code; untrusted
/// (WASM) guests are refused setting changes per statement (design D18).
#[derive(Debug)]
pub struct HouseholdTx {
    tx: Transaction<'static, Postgres>,
    household: HouseholdId,
    search_path: String,
    /// The module whose data the commit must still be allowed to change.
    guarded_module: Option<String>,
    /// The job attempt that must still be current at the commit.
    guarded_job: Option<Box<JobAttempt>>,
    /// Built only by the host (`new` is behind `core-mint`), so only there is it read.
    #[cfg(any(test, feature = "core-mint"))]
    state: TxState,
}

/// One claim of a job.
struct JobAttempt {
    job: uuid::Uuid,
    claim_token: uuid::Uuid,
}

impl fmt::Debug for JobAttempt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobAttempt")
            .field("job", &self.job)
            .finish_non_exhaustive()
    }
}

impl JobAttempt {
    /// Holds the job row and says why the commit may not follow. Only the commit comes
    /// after this: the attempt's own heartbeat updates the row, so holding it any longer
    /// would cost the attempt its lease.
    async fn refusal(&self, conn: &mut PgConnection) -> Option<Problem> {
        let held = async {
            sqlx::query("SELECT set_config('lock_timeout', $1, true)")
                .bind(COMMIT_WAIT)
                .execute(&mut *conn)
                .await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT cancel_requested FROM core.jobs \
                 WHERE id = $1 AND claim_token = $2 AND state = 'running' FOR SHARE",
            )
            .bind(self.job)
            .bind(self.claim_token)
            .fetch_optional(conn)
            .await
        };
        match held.await {
            Ok(Some(false)) => None,
            Ok(Some(true)) => Some(Problem::core(CoreProblem::Conflict)),
            // Another attempt decides about the job, so this one reports nothing final.
            Ok(None) => Some(Problem::core(CoreProblem::NotReady)),
            Err(error) => {
                tracing::warn!(%error, "job attempt check failed; rolling back");
                Some(Problem::core(CoreProblem::NotReady))
            }
        }
    }
}

#[cfg(any(test, feature = "core-mint"))]
/// Per-transaction state core services keep with a transaction (for example the
/// authorization engine's memo), one value per type; dropped with the transaction.
#[derive(Default)]
struct TxState(std::collections::HashMap<std::any::TypeId, Box<dyn std::any::Any + Send>>);

#[cfg(any(test, feature = "core-mint"))]
#[derive(Default)]
struct AutomationParent(Option<uuid::Uuid>);

#[cfg(any(test, feature = "core-mint"))]
impl fmt::Debug for TxState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TxState")
            .field("entries", &self.0.len())
            .finish()
    }
}

impl HouseholdTx {
    /// Wraps a transaction the caller has bound to `household` with `search_path`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn new(
        tx: Transaction<'static, Postgres>,
        household: HouseholdId,
        search_path: String,
    ) -> Self {
        Self {
            tx,
            household,
            search_path,
            guarded_module: None,
            guarded_job: None,
            state: TxState::default(),
        }
    }

    /// Makes the commit of what this transaction wrote depend on the household not
    /// having turned `module` off.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn guard_module_writes(&mut self, module: impl Into<String>) {
        let module = module.into();
        // The core has no choice a household can turn off.
        if module != crate::CORE_ID {
            self.guarded_module = Some(module);
        }
    }

    /// Makes the commit depend on `job` still running under `claim_token` with no
    /// cancellation requested.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn guard_job(&mut self, job: uuid::Uuid, claim_token: uuid::Uuid) {
        self.guarded_job = Some(Box::new(JobAttempt { job, claim_token }));
    }

    /// This transaction's state of type `T`, created on first use; for core services
    /// (behind `core-mint`), which use their own private types as keys.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn state<T: Default + Send + 'static>(&mut self) -> &mut T {
        self.state
            .0
            .entry(std::any::TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .unwrap_or_else(|| unreachable!("entries are keyed by their own type"))
    }

    /// The connection and this transaction's state of type `T` together, so a core
    /// service can query while it holds its state.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn conn_and_state<T: Default + Send + 'static>(&mut self) -> (&mut PgConnection, &mut T) {
        let state = self
            .state
            .0
            .entry(std::any::TypeId::of::<T>())
            .or_insert_with(|| Box::new(T::default()))
            .downcast_mut::<T>()
            .unwrap_or_else(|| unreachable!("entries are keyed by their own type"));
        (&mut self.tx, state)
    }

    /// Stamps the host automation parent on writes made through this transaction; host
    /// code only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    pub fn set_automation_parent(&mut self, parent: Option<uuid::Uuid>) {
        self.state::<AutomationParent>().0 = parent;
    }

    /// The host automation parent stamped on this transaction, if any; host code only.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn automation_parent(&mut self) -> Option<uuid::Uuid> {
        self.state::<AutomationParent>().0
    }

    /// The household this transaction is bound to.
    #[must_use]
    pub const fn household(&self) -> HouseholdId {
        self.household
    }

    /// The connection to run queries on.
    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Commits the transaction if its household binding is unchanged and, for a
    /// module's request that wrote, the household has not turned the module off.
    ///
    /// # Errors
    ///
    /// The transaction is rolled back with `not-found` when the household turned the
    /// module off, `not-ready` when a change of that choice did not finish in time, and
    /// `internal` when the binding changed. `internal` also when the database fails. A
    /// transaction the host tied to a job attempt is rolled back with `conflict` when the
    /// job was cancelled and with `not-ready` when the attempt is no longer current.
    /// The cause is logged.
    pub async fn commit(mut self) -> Result<(), Problem> {
        // The check rides on the query every commit sends, so it costs no round trip.
        let query = match &self.guarded_module {
            // Left to right: the wait is bounded before the gate takes the lock.
            // Only the commit follows, so no other statement gets the bound.
            Some(module) => sqlx::query_as(
                "SELECT current_setting('stube.household_id', true), \
                 current_setting('stube.scope', true), current_setting('search_path'), \
                 CASE WHEN set_config('lock_timeout', $3, true) IS NOT NULL \
                 THEN core.module_write_gate($1, $2, $4) END",
            )
            .bind(self.household)
            .bind(module.clone())
            .bind(COMMIT_WAIT)
            .bind(module_lock_name(self.household, module)),
            None => sqlx::query_as(
                "SELECT current_setting('stube.household_id', true), \
                 current_setting('stube.scope', true), current_setting('search_path'), 'ok'",
            ),
        };
        let (household, scope, search_path, gate): (
            Option<String>,
            Option<String>,
            String,
            String,
        ) = query.fetch_one(&mut *self.tx).await.map_err(internal)?;
        let bound = household.as_deref() == Some(self.household.uuid().to_string().as_str())
            && scope.as_deref().unwrap_or_default().is_empty()
            && search_path == self.search_path;
        let refusal = if bound {
            match gate.as_str() {
                "ok" => None,
                // What the gateway answers for a module that is off. A retry after the
                // module is on again must run, not replay this.
                "off" => Some(Problem::core(CoreProblem::NotFound).not_replayable()),
                "busy" => Some(Problem::core(CoreProblem::NotReady)),
                other => {
                    tracing::error!(gate = other, "module write check failed; rolling back");
                    Some(Problem::core(CoreProblem::Internal))
                }
            }
        } else {
            tracing::error!(
                household = %self.household,
                "household transaction binding changed inside the transaction; rolling back"
            );
            Some(Problem::core(CoreProblem::Internal))
        };
        let refusal = match (refusal, &self.guarded_job) {
            (None, Some(attempt)) => attempt.refusal(&mut self.tx).await,
            (refusal, _) => refusal,
        };
        if let Some(problem) = refusal {
            self.tx.rollback().await.map_err(internal)?;
            return Err(problem);
        }
        self.tx.commit().await.map_err(internal)
    }

    /// Rolls the transaction back.
    ///
    /// # Errors
    ///
    /// `internal` when the database fails; the cause is logged.
    pub async fn rollback(self) -> Result<(), Problem> {
        self.tx.rollback().await.map_err(internal)
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(internal)`, which passes the error by value"
)]
fn internal(error: sqlx::Error) -> Problem {
    crate::database::note(&error);
    tracing::error!(%error, "household transaction failed");
    Problem::core(CoreProblem::Internal)
}

/// Opens household transactions; implemented by `stube-db`.
pub trait TxSource: Send + Sync {
    /// A transaction bound to `scope`'s household.
    fn begin<'a>(&'a self, scope: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>>;
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::jobs::{JobControl, JobCtx, JobError, JobId};
    use crate::principal::{Jti, PrincipalKind, Scopes};

    struct NoControl;

    impl JobControl for NoControl {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _tx: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[test]
    fn debug_omits_automation_parent() {
        let parent = uuid::Uuid::now_v7();
        let household = HouseholdId::new();

        let mut scope = TxScope::for_job(household, "files.thumbnail");
        scope.set_automation_parent(Some(parent));
        assert_eq!(scope.automation_parent(), Some(parent));
        let scope_debug = format!("{scope:?}");
        assert!(!scope_debug.contains(&parent.to_string()), "{scope_debug}");

        let ctx = JobCtx::new(
            JobId::new(),
            "files.thumbnail",
            Some(household),
            1,
            Arc::new(NoControl),
        )
        .with_automation_parent(Some(parent));
        assert_eq!(ctx.scope().unwrap().automation_parent(), Some(parent));
        let ctx_debug = format!("{ctx:?}");
        assert!(!ctx_debug.contains(&parent.to_string()), "{ctx_debug}");
    }

    #[test]
    fn principal_without_household_is_household_required() {
        let principal = Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default());

        let problem = TxScope::from_principal(&principal).unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:household-required");
        assert_eq!(problem.status(), http::StatusCode::FORBIDDEN);

        let household = HouseholdId::new();
        let principal = principal.with_household_id(household);
        let scope = TxScope::from_principal(&principal).unwrap();
        assert_eq!(scope.household(), household);
        assert_eq!(scope.actor(), &Actor::Principal(Box::new(principal)));

        let job = TxScope::for_job(household, "files.thumbnail");
        assert!(matches!(job.actor(), Actor::Job(j) if j.as_str() == "files.thumbnail"));
    }

    #[test]
    fn module_cannot_build_scope_from_household_id() {
        trybuild::TestCases::new().compile_fail("tests/ui/scope_from_household_id.rs");
    }

    /// Runs against `STUBE_TEST_DATABASE_URL` when set (CI covers this path through
    /// `stube-db`'s task 8.2 tests); skipped otherwise. Uses only transaction-local
    /// settings, so it needs no database of its own.
    #[tokio::test]
    async fn binding_changed_in_transaction_rolls_back_at_commit() {
        let Ok(url) = std::env::var("STUBE_TEST_DATABASE_URL") else {
            return;
        };
        let pool = sqlx::PgPool::connect(&url).await.unwrap();
        let household = HouseholdId::new();
        let path = "public, pg_temp";
        let other = HouseholdId::new().uuid().to_string();

        for (change, expect_ok) in [
            (None, true),
            (Some(("stube.household_id", other.as_str())), false),
            (Some(("stube.scope", "instance")), false),
            (Some(("search_path", "pg_catalog")), false),
        ] {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query(
                "SELECT set_config('stube.household_id', $1, true), \
                        set_config('stube.scope', '', true), \
                        set_config('search_path', $2, true)",
            )
            .bind(household.uuid().to_string())
            .bind(path)
            .execute(&mut *tx)
            .await
            .unwrap();
            let mut htx = HouseholdTx::new(tx, household, path.to_owned());
            if let Some((setting, value)) = change {
                sqlx::query("SELECT set_config($1, $2, true)")
                    .bind(setting)
                    .bind(value)
                    .execute(htx.conn())
                    .await
                    .unwrap();
            }

            let result = htx.commit().await;

            assert_eq!(result.is_ok(), expect_ok, "{change:?}");
            if let Err(problem) = result {
                assert_eq!(problem.type_uri(), "urn:stube:problem:internal");
            }
        }
    }
}
