//! A book is always bound to one authorized request transaction.

use crate::{Card, summaries};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem,
    authz::ObjectRef,
    db::sqlx,
    scope::{HouseholdTx, TxScope},
};
use uuid::Uuid;

/// How many contacts a book holds.
pub(crate) const MOST_CARDS: i64 = 10_000;

/// Access to the requesting member's household book.
#[derive(Debug)]
pub struct Book {
    pub(crate) tx: HouseholdTx,
    read: bool,
}

fn failed() -> Problem {
    Problem::core(CoreProblem::PreconditionFailed)
}

// SQL diagnostics can include a contact's UID or a failing row.
pub(crate) fn database_error(_: sqlx::Error) -> Problem {
    Problem::core(CoreProblem::Internal)
}

impl Book {
    /// Authorize discovery, reads and writes with the same membership check.
    ///
    /// # Errors
    /// Denies non-members and missing scopes, and propagates database or authorization
    /// failures.
    pub async fn open(
        ctx: &ModuleCtx,
        principal: &Principal,
        write: bool,
    ) -> Result<Self, Problem> {
        if !matches!(principal.kind(), PrincipalKind::User | PrincipalKind::Agent)
            || principal.account_id().is_none()
            || !principal.scopes().has(if write {
                "contacts:write"
            } else {
                "contacts:read"
            })
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let scope = TxScope::from_principal(principal)?;
        let mut tx = ctx.begin(&scope).await?;
        let home = ObjectRef::new("core/household", scope.household().uuid());
        if !ctx
            .authz()?
            .check(&mut tx, principal, "edit", &home)
            .await?
        {
            return Err(Problem::core(CoreProblem::Forbidden));
        }
        let read = principal.scopes().has("contacts:read");
        Ok(Self { tx, read })
    }

    /// Refuse a caller who may write but not read, before an answer tells what is saved.
    ///
    /// # Errors
    /// Denies a caller without `contacts:read`.
    pub fn readable(&self) -> Result<(), Problem> {
        if self.read {
            return Ok(());
        }
        Err(Problem::core(CoreProblem::Forbidden))
    }

    /// Fetch the current validator and unchanged vCard.
    ///
    /// # Errors
    /// Returns an internal problem on database failure.
    pub async fn get(&mut self, href: &str) -> Result<Option<(Uuid, String)>, Problem> {
        sqlx::query_as("SELECT etag, payload FROM cards WHERE household_id=$1 AND href=$2")
            .bind(self.tx.household().uuid())
            .bind(href)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(database_error)
    }

    /// Insert a new resource without overwriting an existing card.
    ///
    /// # Errors
    /// Fails the create condition for an occupied path, or conflicts on a duplicate UID.
    pub async fn create(&mut self, href: &str, card: &Card<'_>) -> Result<Uuid, Problem> {
        // A new phone must always be able to enumerate the entire book.
        // Serialize only creates in this household across the count and insert.
        let household = self.tx.household().uuid();
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("contacts:book:{household}"))
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM cards WHERE household_id=$1")
            .bind(household)
            .fetch_one(self.tx.conn())
            .await
            .map_err(database_error)?;
        if count >= MOST_CARDS {
            return Err(Problem::core(CoreProblem::InsufficientStorage));
        }
        let etag = Uuid::now_v7();
        let result=sqlx::query("INSERT INTO cards (household_id,href,uid,etag,payload,summary) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING")
            .bind(self.tx.household().uuid()).bind(href).bind(card.uid()).bind(etag).bind(card.source()).bind(summaries::of(card))
            .execute(self.tx.conn()).await.map_err(database_error)?;
        if result.rows_affected() == 1 {
            Ok(etag)
        } else if self.get(href).await?.is_some() {
            Err(failed())
        } else {
            Err(Problem::core(CoreProblem::Conflict))
        }
    }

    /// Replace the current representation while retaining its identity.
    ///
    /// # Errors
    /// Fails on a stale validator, changed UID or database error.
    pub async fn replace(
        &mut self,
        href: &str,
        expected: Uuid,
        card: &Card<'_>,
    ) -> Result<Uuid, Problem> {
        let etag = Uuid::now_v7();
        let result=sqlx::query("UPDATE cards SET etag=$1,payload=$2,summary=$7 WHERE household_id=$3 AND href=$4 AND etag=$5 AND uid=$6")
            .bind(etag).bind(card.source()).bind(self.tx.household().uuid()).bind(href).bind(expected).bind(card.uid()).bind(summaries::of(card))
            .execute(self.tx.conn()).await.map_err(database_error)?;
        if result.rows_affected() == 1 {
            Ok(etag)
        } else if self
            .get(href)
            .await?
            .is_some_and(|(tag, _)| tag == expected)
        {
            Err(Problem::core(CoreProblem::Conflict))
        } else {
            Err(failed())
        }
    }

    /// Remove exactly the version the caller saw.
    ///
    /// # Errors
    /// Fails on an absent or stale card or database error.
    pub async fn delete(&mut self, href: &str, expected: Uuid) -> Result<(), Problem> {
        let result = sqlx::query("DELETE FROM cards WHERE household_id=$1 AND href=$2 AND etag=$3")
            .bind(self.tx.household().uuid())
            .bind(href)
            .bind(expected)
            .execute(self.tx.conn())
            .await
            .map_err(database_error)?;
        if result.rows_affected() == 0 {
            return Err(failed());
        }
        Ok(())
    }

    /// Finish the request and persist any changes.
    ///
    /// # Errors
    /// Propagates commit failures, including a disabled module.
    pub async fn commit(self) -> Result<(), Problem> {
        self.tx.commit().await
    }
}

impl Book {
    pub(crate) async fn href_for_uid(&mut self, uid: &str) -> Result<Option<String>, Problem> {
        sqlx::query_scalar("SELECT href FROM cards WHERE household_id=$1 AND uid=$2")
            .bind(self.tx.household().uuid())
            .bind(uid)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(database_error)
    }

    pub(crate) async fn listing(&mut self) -> Result<Vec<(String, Uuid)>, Problem> {
        sqlx::query_as("SELECT href,etag FROM cards WHERE household_id=$1 ORDER BY href LIMIT $2")
            .bind(self.tx.household().uuid())
            .bind(MOST_CARDS + 1)
            .fetch_all(self.tx.conn())
            .await
            .map_err(database_error)
    }
}
