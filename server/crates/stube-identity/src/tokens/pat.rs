//! Personal access tokens (design.md §4): an opaque `stube_pat_` value whose only
//! stored form is its SHA-256 hash. A token is bound to one household, carries only
//! `/api` (kind `user`) and scopes no wider than the member's role there, and needs a
//! recent authentication to create.

use std::fmt;

use stube_db::Db;
use stube_sdk::ids::is_valid_segment;
use stube_sdk::principal::{INSTANCE_ADMIN_SCOPE, Role};
use stube_sdk::{AccountId, HouseholdId};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::clock::Clock;
use crate::crypto::{OpaqueKind, OpaqueToken, RandomError};
use crate::oauth::scopes::CORE_ADMIN;
use crate::oauth::token::standing;

/// A personal access token needs a recent sign-in to create.
pub const DEFAULT_DAYS: i64 = 90;
/// The longest lifetime a personal access token may have (design.md §4).
pub const MAX_DAYS: i64 = 365;
/// The longest name a token or app password may carry.
pub const MAX_NAME: usize = 100;
/// How many characters of the value identify it in listings: the kind prefix and the
/// first base64url characters, never enough to shorten guessing.
const PREFIX_LEN: usize = 16;
/// What a personal access token is stored as its resource: `/api` only.
pub const RESOURCE: &str = "api";

/// A token as stored; never its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonalAccessToken {
    /// The row's id.
    pub id: Uuid,
    /// The value's identifying prefix.
    pub prefix: String,
    /// The owner's name for it.
    pub name: String,
    /// The household it acts in.
    pub household_id: HouseholdId,
    /// What it may do there.
    pub scopes: Vec<String>,
    /// When it stops working.
    pub expires_at: OffsetDateTime,
    /// When it last authenticated a request.
    pub last_used_at: Option<OffsetDateTime>,
    /// When it was created.
    pub created_at: OffsetDateTime,
}

/// A token just created: its row and the value, shown once.
pub struct CreatedPersonalToken {
    /// The stored row.
    pub token: PersonalAccessToken,
    /// The value; only its hash remains stored.
    pub value: Zeroizing<String>,
}

impl fmt::Debug for CreatedPersonalToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CreatedPersonalToken")
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

/// What a creation asks for.
#[derive(Debug, Clone, Copy)]
pub struct NewPersonalToken<'a> {
    /// The owner's name for it.
    pub name: &'a str,
    /// The scopes it carries.
    pub scopes: &'a [&'a str],
    /// Its lifetime in days; [`DEFAULT_DAYS`] when absent.
    pub expires_in_days: Option<i64>,
}

/// A token a verifier accepted in its household.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPersonalToken {
    /// The row's id.
    pub id: Uuid,
    /// The account the token belongs to.
    pub account_id: AccountId,
    /// The household it acts in.
    pub household_id: HouseholdId,
    /// The scopes it was created with.
    pub scopes: Vec<String>,
    /// The account's live role there.
    pub role: Option<Role>,
}

/// A token operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PersonalTokenError {
    /// The name is empty, too long or carries control characters.
    #[error("a name is 1 to {MAX_NAME} characters")]
    InvalidName,
    /// The scope is not one a personal access token may carry.
    #[error("`{0}` is not a scope a personal access token may carry")]
    InvalidScope(String),
    /// The requested lifetime exceeds [`MAX_DAYS`].
    #[error("a personal access token lives at most {MAX_DAYS} days")]
    ExpiryTooLong,
    /// The requested lifetime is not positive.
    #[error("a personal access token lives at least one day")]
    ExpiryInvalid,
    /// The role does not allow a requested scope.
    #[error("the membership role does not allow one of the requested scopes")]
    Forbidden,
    /// No such token belongs to the account.
    #[error("no such personal access token")]
    NotFound,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] stube_db::DbError),
    /// The operating system's random number generator failed.
    #[error(transparent)]
    Random(#[from] RandomError),
}

impl From<sqlx::Error> for PersonalTokenError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(stube_db::DbError::Sqlx(error))
    }
}

/// A listed token row: id, prefix, name, household, scopes, expiry, last use, created.
type TokenRow = (
    Uuid,
    String,
    String,
    HouseholdId,
    Vec<String>,
    OffsetDateTime,
    Option<OffsetDateTime>,
    OffsetDateTime,
);

/// Personal access tokens in `core.personal_access_tokens`.
#[derive(Debug, Clone)]
pub struct PersonalAccessTokens {
    db: Db,
    clock: std::sync::Arc<dyn Clock>,
}

impl PersonalAccessTokens {
    /// Tokens in `db` with lifetimes taken from `clock`.
    #[must_use]
    pub fn new(db: Db, clock: std::sync::Arc<dyn Clock>) -> Self {
        Self { db, clock }
    }

    /// Creates `request` for `account` in `household`, where the account's role is
    /// `role`.
    ///
    /// # Errors
    ///
    /// [`PersonalTokenError::InvalidName`], [`PersonalTokenError::InvalidScope`],
    /// [`PersonalTokenError::ExpiryTooLong`], [`PersonalTokenError::ExpiryInvalid`],
    /// [`PersonalTokenError::Forbidden`] for `core:admin` below owner or admin, or
    /// [`PersonalTokenError::Db`] / [`PersonalTokenError::Random`].
    pub async fn create(
        &self,
        account: AccountId,
        household: HouseholdId,
        role: Option<Role>,
        request: &NewPersonalToken<'_>,
    ) -> Result<CreatedPersonalToken, PersonalTokenError> {
        let name = valid_name(request.name)?;
        let scopes = allowed_scopes(request.scopes, role, false)?;
        let days = match request.expires_in_days.unwrap_or(DEFAULT_DAYS) {
            days if days > MAX_DAYS => return Err(PersonalTokenError::ExpiryTooLong),
            days if days < 1 => return Err(PersonalTokenError::ExpiryInvalid),
            days => days,
        };
        let value = OpaqueToken::generate(OpaqueKind::PersonalAccess)?;
        let now = self.clock.now();
        let mut token = PersonalAccessToken {
            id: Uuid::now_v7(),
            prefix: prefix_of(value.expose()),
            name: name.to_owned(),
            household_id: household,
            scopes: scopes.clone(),
            expires_at: now + Duration::days(days),
            last_used_at: None,
            created_at: now,
        };
        let mut tx = self.db.instance_tx().await?;
        // The database's time, like the membership's: the two are compared.
        token.created_at = sqlx::query_scalar(
            "INSERT INTO core.personal_access_tokens (id, token_hash, prefix, account_id, \
               household_id, name, resource, scopes, expires_at, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, now()) \
             RETURNING created_at",
        )
        .bind(token.id)
        .bind(value.hash().as_bytes().as_slice())
        .bind(&token.prefix)
        .bind(account)
        .bind(household)
        .bind(&token.name)
        .bind(RESOURCE)
        .bind(&scopes)
        .bind(token.expires_at)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(CreatedPersonalToken {
            token,
            value: Zeroizing::new(value.expose().to_owned()),
        })
    }

    /// The token `presented` names, while it is unexpired and its account may still
    /// use it in its household; `last_used_at` is refreshed. `None` otherwise.
    ///
    /// # Errors
    ///
    /// [`stube_db::DbError`] when the database fails.
    pub async fn resolve(
        &self,
        presented: &OpaqueToken,
    ) -> Result<Option<ResolvedPersonalToken>, stube_db::DbError> {
        let now = self.clock.now();
        let mut tx = self.db.instance_tx().await?;
        let row: Option<(Uuid, AccountId, HouseholdId, Vec<String>, OffsetDateTime)> =
            sqlx::query_as(
                "SELECT id, account_id, household_id, scopes, created_at \
             FROM core.personal_access_tokens \
             WHERE token_hash = $1 AND expires_at > $2",
            )
            .bind(presented.hash().as_bytes().as_slice())
            .bind(now)
            .fetch_optional(tx.conn())
            .await?;
        let Some((id, account_id, household_id, scopes, created_at)) = row else {
            return Ok(None);
        };
        let Some(standing) = standing(&mut tx, account_id, Some(household_id)).await? else {
            return Ok(None);
        };
        if !standing.covers(created_at) {
            return Ok(None);
        }
        sqlx::query("UPDATE core.personal_access_tokens SET last_used_at = $2 WHERE id = $1")
            .bind(id)
            .bind(now)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(Some(ResolvedPersonalToken {
            id,
            account_id,
            household_id,
            scopes,
            role: standing.role,
        }))
    }

    /// The account's unexpired tokens, oldest first.
    ///
    /// # Errors
    ///
    /// [`stube_db::DbError`] when the database fails.
    pub async fn list(
        &self,
        account: AccountId,
    ) -> Result<Vec<PersonalAccessToken>, stube_db::DbError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<TokenRow> = sqlx::query_as(
            "SELECT id, prefix, name, household_id, scopes, expires_at, last_used_at, \
                   created_at FROM core.personal_access_tokens \
                 WHERE account_id = $1 AND expires_at > $2 ORDER BY created_at, id",
        )
        .bind(account)
        .bind(self.clock.now())
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(
                |(id, prefix, name, household_id, scopes, expires_at, last_used_at, created_at)| {
                    PersonalAccessToken {
                        id,
                        prefix,
                        name,
                        household_id,
                        scopes,
                        expires_at,
                        last_used_at,
                        created_at,
                    }
                },
            )
            .collect())
    }

    /// Deletes the account's token `id`; another account's id is
    /// [`PersonalTokenError::NotFound`].
    ///
    /// # Errors
    ///
    /// [`PersonalTokenError::NotFound`], or [`PersonalTokenError::Db`].
    pub async fn revoke(&self, account: AccountId, id: Uuid) -> Result<(), PersonalTokenError> {
        let mut tx = self.db.instance_tx().await?;
        let deleted = sqlx::query(
            "DELETE FROM core.personal_access_tokens WHERE id = $1 AND account_id = $2",
        )
        .bind(id)
        .bind(account)
        .execute(tx.conn())
        .await?
        .rows_affected();
        tx.commit().await?;
        if deleted == 0 {
            return Err(PersonalTokenError::NotFound);
        }
        Ok(())
    }
}

/// The name as stored, or [`PersonalTokenError::InvalidName`].
pub(crate) fn valid_name(name: &str) -> Result<&str, PersonalTokenError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control) {
        return Err(PersonalTokenError::InvalidName);
    }
    Ok(name)
}

/// The value's identifying prefix, safe to list.
pub(crate) fn prefix_of(value: &str) -> String {
    value.chars().take(PREFIX_LEN).collect()
}

/// The scopes a token may carry: no duplicates, well-formed, never `instance:admin`,
/// `core:admin` only for owners and admins, and (for app passwords, `module_only`)
/// nothing of `core`.
pub(crate) fn allowed_scopes(
    scopes: &[&str],
    role: Option<Role>,
    module_only: bool,
) -> Result<Vec<String>, PersonalTokenError> {
    let mut allowed: Vec<String> = Vec::new();
    for scope in scopes {
        if allowed.iter().any(|s| s == scope) {
            continue;
        }
        if *scope == INSTANCE_ADMIN_SCOPE {
            return Err(PersonalTokenError::InvalidScope((*scope).to_owned()));
        }
        if *scope == CORE_ADMIN {
            if module_only {
                return Err(PersonalTokenError::InvalidScope((*scope).to_owned()));
            }
            if !matches!(role, Some(Role::Owner | Role::Admin)) {
                return Err(PersonalTokenError::Forbidden);
            }
        } else if !(is_module_scope(scope) || (!module_only && is_core_scope(scope))) {
            return Err(PersonalTokenError::InvalidScope((*scope).to_owned()));
        }
        allowed.push((*scope).to_owned());
    }
    Ok(allowed)
}

/// `core:read` or `core:write`.
fn is_core_scope(scope: &str) -> bool {
    matches!(scope, "core:read" | "core:write")
}

/// `<module>:read` or `<module>:write` for a module other than `core`.
fn is_module_scope(scope: &str) -> bool {
    scope.split_once(':').is_some_and(|(module, access)| {
        matches!(access, "read" | "write") && module != "core" && is_valid_segment(module)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_never_include_instance_admin_or_widen_the_role() {
        assert_eq!(
            allowed_scopes(&["files:read", "files:read"], Some(Role::Member), false).unwrap(),
            vec!["files:read"]
        );
        for (scopes, role, module_only, expected) in [
            (&["core:admin"][..], Some(Role::Member), false, "forbidden"),
            (&["core:admin"][..], Some(Role::Owner), true, "invalid"),
            (&["instance:admin"][..], Some(Role::Owner), false, "invalid"),
            (&["openid"][..], Some(Role::Member), false, "invalid"),
            (&["files:delete"][..], Some(Role::Member), false, "invalid"),
            (&["core:read"][..], Some(Role::Member), true, "invalid"),
        ] {
            let error = allowed_scopes(scopes, role, module_only).unwrap_err();
            let kind = match error {
                PersonalTokenError::Forbidden => "forbidden",
                PersonalTokenError::InvalidScope(_) => "invalid",
                other => panic!("{other:?}"),
            };
            assert_eq!(kind, expected, "{scopes:?} {role:?}");
        }
        assert_eq!(
            allowed_scopes(&["core:admin"], Some(Role::Admin), false).unwrap(),
            vec!["core:admin"]
        );
    }

    #[test]
    fn prefix_identifies_without_exposing_the_secret() {
        let value = format!("stube_pat_{}", "A".repeat(43));
        let prefix = prefix_of(&value);
        assert_eq!(prefix.len(), PREFIX_LEN);
        assert!(value.starts_with(&prefix));
        assert!(value.len() - prefix.len() >= 32);
    }
}
