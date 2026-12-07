//! App passwords (design.md §4): opaque `stube_app_` values used as the HTTP Basic
//! password on protocol routes under `/dav/`, never as bearer tokens. They are bound
//! to one household, carry module scopes only, and are looked up by hash; failed
//! lookups count in their own throttle buckets, so the `login:` limits never block a
//! valid app password.

use std::fmt;
use std::sync::Arc;

use stube_db::Db;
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
        let name = valid_name(request.name)?;
        let scopes = allowed_scopes(request.scopes, None, true)?;
        let value = OpaqueToken::generate(OpaqueKind::AppPassword)?;
        let now = self.clock.now();
        let password = AppPassword {
            id: Uuid::now_v7(),
            prefix: prefix_of(value.expose()),
            name: name.to_owned(),
            household_id: household,
            scopes,
            last_used_at: None,
            created_at: now,
        };
        let mut tx = self.db.instance_tx().await?;
        sqlx::query(
            "INSERT INTO core.app_passwords (id, token_hash, prefix, account_id, \
               household_id, name, scopes, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(password.id)
        .bind(value.hash().as_bytes().as_slice())
        .bind(&password.prefix)
        .bind(account)
        .bind(household)
        .bind(&password.name)
        .bind(&password.scopes)
        .bind(password.created_at)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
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
    /// # Errors
    ///
    /// [`AppPasswordError::RateLimited`] before any lookup while the username has too
    /// many failures, [`AppPasswordError::Unauthenticated`] for any wrong input, or
    /// [`AppPasswordError::Db`].
    pub async fn authenticate(
        &self,
        username: &str,
        password: &str,
    ) -> Result<Principal, AppPasswordError> {
        // A malformed value can never match, but still counts as a failure.
        let Some(token) = OpaqueToken::parse(OpaqueKind::AppPassword, password) else {
            let _counted = self.reserve(username).await?;
            return Err(AppPasswordError::Unauthenticated);
        };
        let reserved = self.reserve(username).await?;
        let mut tx = self.db.instance_tx().await?;
        let row: Option<(Uuid, AccountId, HouseholdId, Vec<String>)> = sqlx::query_as(
            "SELECT id, account_id, household_id, scopes FROM core.app_passwords \
             WHERE token_hash = $1",
        )
        .bind(token.hash().as_bytes().as_slice())
        .fetch_optional(tx.conn())
        .await?;
        let Some((id, account_id, household_id, scopes)) = row else {
            return Err(AppPasswordError::Unauthenticated);
        };
        let Some(standing) = standing(&mut tx, account_id, Some(household_id)).await? else {
            return Err(AppPasswordError::Unauthenticated);
        };
        // The Basic username must name the account the hash belongs to; unknown and
        // known names take the same path.
        if username_key(username) != standing.username() {
            return Err(AppPasswordError::Unauthenticated);
        }
        sqlx::query("UPDATE core.app_passwords SET last_used_at = $2 WHERE id = $1")
            .bind(id)
            .bind(self.clock.now())
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        self.release(reserved).await;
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
        Ok(principal)
    }

    /// Reserves one attempt of `username`'s failure bucket.
    async fn reserve(
        &self,
        username: &str,
    ) -> Result<crate::authn::throttle::Reservation, AppPasswordError> {
        Ok(self
            .throttle
            .reserve(
                Bucket::AppPasswordUsername,
                &username_key(username),
                self.clock.now(),
            )
            .await?)
    }

    /// Takes back a reservation whose attempt succeeded; a failure only leaves one
    /// extra failure counted, so it is logged.
    async fn release(&self, reservation: crate::authn::throttle::Reservation) {
        if let Err(error) = self.throttle.release(reservation).await {
            tracing::warn!(%error, "could not release an app password throttle reservation");
        }
    }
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
