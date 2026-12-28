//! App passwords (design.md §4): opaque `stube_app_` values used as the HTTP Basic
//! password on protocol routes under `/dav/`, never as bearer tokens. They are bound
//! to one household, carry module scopes only, and are looked up by hash; failed
//! lookups count in their own throttle bucket, and no throttle blocks a valid one.

use std::fmt;
use std::sync::Arc;

use stube_db::{Db, InstanceTx};
use stube_sdk::principal::{Jti, PrincipalKind};
use stube_sdk::{AccountId, BoxFuture, CoreProblem, HouseholdId, Principal, Problem};
use time::OffsetDateTime;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::pat::{allowed_scopes, prefix_of, valid_name};
use crate::authn::throttle::{Bucket, RateLimited, Throttle, ThrottleError, username_key};
use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError};
use crate::oauth::scopes::for_role;
use crate::oauth::token::standing;

/// An app password as stored; never its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPassword {
    /// The row's id.
    pub id: Uuid,
    /// The value's identifying prefix.
    pub prefix: String,
    /// The device name its owner gave it.
    pub name: String,
    /// The household it acts in.
    pub household_id: HouseholdId,
    /// What it may do there.
    pub scopes: Vec<String>,
    /// When it last authenticated a request.
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was created.
    pub created_at: OffsetDateTime,
}

/// An app password just created: its row and the value, shown once.
pub struct CreatedAppPassword {
    /// The stored row.
    pub password: AppPassword,
    /// The value; only its hash remains stored.
    pub value: Zeroizing<String>,
}

impl fmt::Debug for CreatedAppPassword {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatedAppPassword")
            .field("password", &self.password)
            .finish_non_exhaustive()
    }
}

/// What a creation asks for.
#[derive(Debug, Clone, Copy)]
pub struct NewAppPassword<'a> {
    /// The device name.
    pub name: &'a str,
    /// The module scopes it carries.
    pub scopes: &'a [&'a str],
}

/// An app-password operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AppPasswordError {
    /// A rule shared with personal access tokens failed (name or module scope).
    #[error(transparent)]
    Token(#[from] super::pat::PersonalTokenError),
    /// No such app password belongs to the account.
    #[error("no such app password")]
    NotFound,
    /// The username's failure bucket is full; the credentials were not evaluated.
    #[error("too many failed app password attempts")]
    RateLimited(RateLimited),
    /// The username, password, account, household or membership does not hold.
    #[error("invalid app password")]
    Unauthenticated,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
}

impl From<ThrottleError> for AppPasswordError {
    fn from(error: ThrottleError) -> Self {
        match error {
            ThrottleError::Limited(limited) => Self::RateLimited(limited),
            ThrottleError::Db(error) => Self::Db(error),
        }
    }
}

impl From<sqlx::Error> for AppPasswordError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(stube_db::DbError::Sqlx(error))
    }
}

/// A listed app-password row: id, prefix, name, household, scopes, last use, created.
type PasswordRow = (
    Uuid,
    String,
    String,
    HouseholdId,
    Vec<String>,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

/// A password found by its hash: id, account, household, scopes, those it replaces.
type ValidRow = (
    Uuid,
    AccountId,
    HouseholdId,
    Vec<String>,
    Vec<Uuid>,
    OffsetDateTime,
);

/// App passwords in `core.app_passwords`, and their Basic authentication.
#[derive(Debug, Clone)]
pub struct AppPasswords {
    db: Db,
    throttle: Throttle,
    clock: Arc<dyn Clock>,
}

impl AppPasswords {
    /// App passwords in `db` with lifetimes and buckets taken from `clock`.
    #[must_use]
    pub fn new(db: Db, clock: Arc<dyn Clock>) -> Self {
        Self {
            throttle: Throttle::new(db.clone()),
            db,
            clock,
        }
    }

    /// Creates `request` for `account` in `household`.
    ///
    /// # Errors
    ///
    /// [`AppPasswordError::Token`] for a bad name or a non-module scope, or
    /// [`AppPasswordError::Db`] / [`AppPasswordError::Random`].
    pub async fn create(
        &self,
        account: AccountId,
        household: HouseholdId,
        request: &NewAppPassword<'_>,
    ) -> Result<CreatedAppPassword, AppPasswordError> {
        let mut tx = self.db.instance_tx().await?;
        let created = self
            .create_in(&mut tx, account, household, request, &[])
            .await?;
        tx.commit().await?;
        Ok(created)
    }

    /// [`Self::create`] in `tx`; the first use of the new password ends those it
    /// `replaces`.
    pub(crate) async fn create_in(
        &self,
        tx: &mut InstanceTx,
        account: AccountId,
        household: HouseholdId,
        request: &NewAppPassword<'_>,
        replaces: &[Uuid],
    ) -> Result<CreatedAppPassword, AppPasswordError> {
        let name = valid_name(request.name)?;
        let scopes = allowed_scopes(request.scopes, None, true)?;
        let value = OpaqueToken::generate(OpaqueKind::AppPassword)?;
        let id = Uuid::now_v7();
        let prefix = prefix_of(value.expose());
        // The database's time, like the membership's: the two are compared.
        let created_at = sqlx::query_scalar(
            "INSERT INTO core.app_passwords (id, token_hash, prefix, account_id, \
               household_id, name, scopes, created_at, replaces) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now(), $8) RETURNING created_at",
        )
        .bind(id)
        .bind(value.hash().as_bytes().as_slice())
        .bind(&prefix)
        .bind(account)
        .bind(household)
        .bind(name)
        .bind(&scopes)
        .bind(replaces)
        .fetch_one(tx.conn())
        .await?;
        let password = AppPassword {
            id,
            prefix,
            name: name.to_owned(),
            household_id: household,
            scopes,
            last_used_at: None,
            created_at,
        };
        Ok(CreatedAppPassword {
            password,
            value: Zeroizing::new(value.expose().to_owned()),
        })
    }

    /// The account's app passwords, oldest first.
    ///
    /// # Errors
    ///
    /// [`AppPasswordError::Db`].
    pub async fn list(&self, account: AccountId) -> Result<Vec<AppPassword>, AppPasswordError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<PasswordRow> = sqlx::query_as(
            "SELECT id, prefix, name, household_id, scopes, last_used_at, created_at \
             FROM core.app_passwords WHERE account_id = $1 ORDER BY created_at, id",
        )
        .bind(account)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, prefix, name, household_id, scopes, last_used_at, created_at)| AppPassword {
                    id,
                    prefix,
                    name,
                    household_id,
                    scopes,
                    last_used_at,
                    created_at,
                },
            )
            .collect())
    }

    /// Deletes the account's app password `id`; another account's id is
    /// [`AppPasswordError::NotFound`].
    ///
    /// # Errors
    ///
    /// [`AppPasswordError::NotFound`] or [`AppPasswordError::Db`].
    pub async fn revoke(&self, account: AccountId, id: Uuid) -> Result<(), AppPasswordError> {
        let mut tx = self.db.instance_tx().await?;
        let deleted =
            sqlx::query("DELETE FROM core.app_passwords WHERE id = $1 AND account_id = $2")
                .bind(id)
                .bind(account)
                .execute(tx.conn())
                .await?
                .rows_affected();
        tx.commit().await?;
        if deleted == 0 {
            return Err(AppPasswordError::NotFound);
        }
        Ok(())
    }

    /// The principal `username` and `password` authenticate, or why not.
    ///
    /// Wrong input is counted for the username only after the lookup, so that whoever
    /// knows a username cannot keep its owner's devices out. A value has 256 random bits,
    /// so looking up every guess does not help to find one.
    ///
    /// # Errors
    ///
    /// [`AppPasswordError::Unauthenticated`] for any wrong input,
    /// [`AppPasswordError::RateLimited`] instead once the username has too many of them,
    /// or [`AppPasswordError::Db`].
    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<Principal, AppPasswordError> {
        if let Some(principal) = self.valid(username, password).await? {
            return Ok(principal);
        }
        let key = username_key(username);
        let _counted = self
            .throttle
            .reserve(Bucket::AppPasswordUsername, &key, self.clock.now())
            .await?;
        Err(AppPasswordError::Unauthenticated)
    }

    /// The principal of `username`'s app password `password`, if it is valid now.
    async fn valid(
        &self,
        username: &str,
        password: &str,
    ) -> Result<Option<Principal>, AppPasswordError> {
        let Some(token) = OpaqueToken::parse(OpaqueKind::AppPassword, password) else {
            return Ok(None);
        };
        let mut tx = self.db.instance_tx().await?;
        let row: Option<ValidRow> = sqlx::query_as(
            "SELECT id, account_id, household_id, scopes, replaces, created_at \
             FROM core.app_passwords \
             WHERE token_hash = $1",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let Some((id, account_id, household_id, scopes, replaces, created_at)) = row else {
            return Ok(None);
        };
        let Some(standing) = standing(&mut tx, account_id, Some(household_id)).await? else {
            return Ok(None);
        };
        if !standing.covers(created_at) {
            return Ok(None);
        }
        // The Basic username must name the account the hash belongs to; unknown and
        // known names take the same path.
        if username_key(username) != standing.username() {
            return Ok(None);
        }
        if !replaces.is_empty() {
            // An open link for these passwords now ends this one too, unless this one opens
            // more. Before the password itself, the order in which redeeming a link takes them.
            sqlx::query(
                "UPDATE core.device_setups SET replaces = replaces || $1 \
                 WHERE account_id = $2 AND household_id = $3 AND replaces && $4 AND $5 <@ apps",
            )
            .bind(id)
            .bind(account_id)
            .bind(household_id)
            .bind(&replaces)
            .bind(apps_of(&scopes))
            .execute(tx.conn())
            .await?;
        }
        let used = sqlx::query(
            "UPDATE core.app_passwords SET last_used_at = $2, replaces = '{}' WHERE id = $1",
        )
        .bind(id)
        .bind(self.clock.now())
        .execute(tx.conn())
        .await?
        .rows_affected();
        if used == 0 {
            // Revoked or superseded since the lookup.
            return Ok(None);
        }
        if !replaces.is_empty() {
            sqlx::query(
                "DELETE FROM core.app_passwords \
                 WHERE id = ANY($1) AND account_id = $2 AND household_id = $3",
            )
            .bind(&replaces)
            .bind(account_id)
            .bind(household_id)
            .execute(tx.conn())
            .await?;
        }
        tx.commit().await?;
        let scopes = for_role(scopes, standing.role);
        let mut principal = Principal::mint(
            PrincipalKind::User,
            Jti::new(id.to_string()),
            scopes.into_iter().collect(),
        )
        .with_account_id(account_id)
        .with_client_id(stube_sdk::ClientId::new(format!("app-password:{id}")))
        .with_household_id(household_id);
        if let Some(role) = standing.role {
            principal = principal.with_membership_role(role);
        }
        Ok(Some(principal))
    }
}

/// The modules that `scopes` open.
fn apps_of(scopes: &[String]) -> Vec<&str> {
    scopes
        .iter()
        .filter_map(|scope| scope.split(':').next())
        .collect()
}

impl stube_sdk::AppPasswordVerifier for AppPasswords {
    fn verify<'a>(
        &'a self,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async move {
            match self.authenticate(username, password).await {
                Ok(principal) => Ok(principal),
                Err(AppPasswordError::RateLimited(limited)) => Err(limited.problem()),
                Err(
                    AppPasswordError::Unauthenticated
                    | AppPasswordError::NotFound
                    | AppPasswordError::Token(_),
                ) => Err(Problem::core(CoreProblem::Unauthenticated)),
                Err(error @ (AppPasswordError::Db(_) | AppPasswordError::Random(_))) => {
                    tracing::error!(%error, "app password verification failed");
                    Err(Problem::internal(&error))
                }
            }
        })
    }
}
