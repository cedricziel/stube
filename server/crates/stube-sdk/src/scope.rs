//! Which household a database transaction works in. A [`TxScope`] comes only from a
//! verified [`Principal`] or, for core code, from a job or event, so a module cannot
//! open a transaction for a household id it read from a request (R21).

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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TxScope {
    household: HouseholdId,
    actor: Actor,
}

impl TxScope {
    /// The scope of a request by `principal`, in the household its token is bound to.
    ///
    /// # Errors
    ///
    /// `household-required` when the token is not bound to a household.
    pub fn from_principal(principal: &Principal) -> Result<Self, Problem> {
        let household = principal
            .household_id
            .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))?;
        Ok(Self {
            household,
            actor: Actor::Principal(Box::new(principal.clone())),
        })
    }

    /// The scope of a job of kind `job` running for `household`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub fn for_job(household: HouseholdId, job: impl Into<String>) -> Self {
        Self {
            household,
            actor: Actor::Job(JobRef(job.into())),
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
}

/// A database transaction bound to one household; every query in it sees only that
/// household's rows.
#[derive(Debug)]
pub struct HouseholdTx {
    tx: Transaction<'static, Postgres>,
    household: HouseholdId,
}

impl HouseholdTx {
    /// Wraps a transaction that is already bound to `household`.
    #[doc(hidden)]
    #[cfg(any(test, feature = "core-mint"))]
    #[must_use]
    pub const fn new(tx: Transaction<'static, Postgres>, household: HouseholdId) -> Self {
        Self { tx, household }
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

    /// Commits the transaction.
    ///
    /// # Errors
    ///
    /// The database error.
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }

    /// Rolls the transaction back.
    ///
    /// # Errors
    ///
    /// The database error.
    pub async fn rollback(self) -> Result<(), sqlx::Error> {
        self.tx.rollback().await
    }
}

/// Opens household transactions; implemented by `stube-db`.
pub trait TxSource: Send + Sync {
    /// A transaction bound to `scope`'s household.
    fn begin<'a>(&'a self, scope: &'a TxScope) -> BoxFuture<'a, Result<HouseholdTx, Problem>>;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::principal::{Jti, PrincipalKind, Scopes};

    #[test]
    fn principal_without_household_is_household_required() {
        let mut principal = Principal::mint(PrincipalKind::User, Jti::new("t"), Scopes::default());

        let problem = TxScope::from_principal(&principal).unwrap_err();
        assert_eq!(problem.type_uri(), "urn:stube:problem:household-required");
        assert_eq!(problem.status(), http::StatusCode::FORBIDDEN);

        let household = HouseholdId::new();
        principal.household_id = Some(household);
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
}
