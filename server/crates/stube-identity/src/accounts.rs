//! Accounts, households and memberships (the `accounts` spec), with the
//! invariants every mutation keeps: at least one owner per household and at
//! least one active instance admin. Each operation runs in one `InstanceTx`
//! and locks the rows its invariant depends on before checking it.

use sqlx::Row;
use sqlx::postgres::PgRow;
use stube_db::households::{Household, HouseholdError, Households};
use stube_db::{Db, DbError, InstanceTx};
use stube_sdk::{AccountId, HouseholdId, Role};
use time::OffsetDateTime;

/// Longest username, in characters.
const MAX_USERNAME: usize = 64;
/// Longest display name, in characters.
const MAX_DISPLAY_NAME: usize = 200;

/// Whether an account is a person or a service account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccountKind {
    /// A person who signs in interactively.
    Person,
    /// A household's service account; never signs in interactively.
    Service,
}

impl AccountKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Service => "service",
        }
    }
}

/// Whether an account may sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AccountStatus {
    /// Signs in and its tokens authenticate.
    Active,
    /// Neither signs in nor authenticates.
    Disabled,
}

/// An account record.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Account {
    /// The account's id.
    pub id: AccountId,
    /// Person or service.
    pub kind: AccountKind,
    /// The unique, lowercase username.
    pub username: String,
    /// The name shown to others.
    pub display_name: String,
    /// The email address, if known.
    pub email: Option<String>,
    /// Whether the email address was verified.
    pub email_verified: bool,
    /// Active or disabled.
    pub status: AccountStatus,
    /// Whether the account administers the instance.
    pub instance_admin: bool,
    /// Bumped on every change; the entity tag of `/me`.
    pub version: i64,
    /// When the account was created.
    pub created_at: OffsetDateTime,
}

impl sqlx::FromRow<'_, PgRow> for Account {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        let decode = |column: &str, e: String| sqlx::Error::ColumnDecode {
            index: column.into(),
            source: e.into(),
        };
        let kind: String = row.try_get("kind")?;
        let status: String = row.try_get("status")?;
        Ok(Self {
            id: row.try_get("id")?,
            kind: match kind.as_str() {
                "person" => AccountKind::Person,
                "service" => AccountKind::Service,
                other => return Err(decode("kind", format!("unknown account kind `{other}`"))),
            },
            username: row.try_get("username")?,
            display_name: row.try_get("display_name")?,
            email: row.try_get("email")?,
            email_verified: row.try_get("email_verified")?,
            status: match status.as_str() {
                "active" => AccountStatus::Active,
                "disabled" => AccountStatus::Disabled,
                other => return Err(decode("status", format!("unknown status `{other}`"))),
            },
            instance_admin: row.try_get("instance_admin")?,
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

const ACCOUNT_COLUMNS: &str = "id, kind, username, display_name, email, email_verified, status, \
                               instance_admin, version, created_at";

/// The fields of a new account.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct NewAccount {
    /// Person or service.
    pub kind: AccountKind,
    /// The requested username; trimmed and lowercased.
    pub username: String,
    /// The display name; trimmed.
    pub display_name: String,
    /// The email address, if known.
    pub email: Option<String>,
    /// Whether the email address was verified.
    pub email_verified: bool,
    /// Whether the account administers the instance (bootstrap only).
    pub instance_admin: bool,
}

impl NewAccount {
    /// A person account without email and without the instance-admin flag.
    #[must_use]
    pub fn person(username: &str, display_name: &str) -> Self {
        Self {
            kind: AccountKind::Person,
            username: username.into(),
            display_name: display_name.into(),
            email: None,
            email_verified: false,
            instance_admin: false,
        }
    }
}

/// An account, household or membership operation was refused or failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AccountError {
    /// The username is not 1 to 64 characters of `a-z`, `0-9`, `.`, `_`,
    /// `-` starting with a letter or digit.
    #[error(
        "a username has 1 to 64 characters from a-z, 0-9, `.`, `_` and `-` and starts with a \
         letter or digit"
    )]
    InvalidUsername,
    /// The display name is blank, too long or contains control characters.
    #[error("a display name has 1 to 200 characters and no control characters")]
    InvalidDisplayName,
    /// Another account has the username.
    #[error("the username is taken")]
    UsernameTaken,
    /// The account or membership does not exist.
    #[error("not found")]
    NotFound,
    /// The account may not do this: it is disabled, a service account, or
    /// its role does not allow the change.
    #[error("the account may not make this change")]
    Forbidden,
    /// The household name is invalid.
    #[error(transparent)]
    Household(HouseholdError),
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for AccountError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

impl From<HouseholdError> for AccountError {
    fn from(error: HouseholdError) -> Self {
        match error {
            HouseholdError::Db(e) => Self::Db(e),
            other => Self::Household(other),
        }
    }
}

/// Trims and lowercases `username` and checks its alphabet.
fn normalize_username(username: &str) -> Result<String, AccountError> {
    // ASCII lowercasing only: Unicode case mapping would turn look-alikes
    // such as the Kelvin sign into ASCII letters.
    let username = username.trim().to_ascii_lowercase();
    let mut chars = username.chars();
    let valid = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "._-".contains(c))
        && username.len() <= MAX_USERNAME;
    if valid {
        Ok(username)
    } else {
        Err(AccountError::InvalidUsername)
    }
}

/// Trims `name` and checks its length and characters.
fn normalize_display_name(name: &str) -> Result<String, AccountError> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_DISPLAY_NAME
        || name.chars().any(char::is_control)
    {
        return Err(AccountError::InvalidDisplayName);
    }
    Ok(name.into())
}

/// Accounts, households and memberships.
#[derive(Debug, Clone)]
pub struct Accounts {
    db: Db,
}

impl Accounts {
    /// The service on `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Creates an account.
    ///
    /// # Errors
    ///
    /// [`AccountError::InvalidUsername`], [`AccountError::InvalidDisplayName`]
    /// or [`AccountError::UsernameTaken`].
    pub async fn create(&self, new: NewAccount) -> Result<Account, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let account = Self::create_in(&mut tx, new).await?;
        tx.commit().await?;
        Ok(account)
    }

    /// Creates an account inside `tx`.
    ///
    /// # Errors
    ///
    /// As [`Self::create`].
    pub async fn create_in(tx: &mut InstanceTx, new: NewAccount) -> Result<Account, AccountError> {
        let username = normalize_username(&new.username)?;
        let display_name = normalize_display_name(&new.display_name)?;
        let inserted = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO core.accounts \
               (id, kind, username, display_name, email, email_verified, instance_admin, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
             ON CONFLICT (username) DO NOTHING \
             RETURNING {ACCOUNT_COLUMNS}"
        )))
        .bind(AccountId::new())
        .bind(new.kind.as_str())
        .bind(username)
        .bind(display_name)
        .bind(new.email.as_deref().map(str::trim).filter(|e| !e.is_empty()))
        .bind(new.email_verified)
        .bind(new.instance_admin)
        .fetch_optional(tx.conn())
        .await?;
        inserted.ok_or(AccountError::UsernameTaken)
    }

    /// The account with `id`.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn get(&self, id: AccountId) -> Result<Option<Account>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let account = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS} FROM core.accounts WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(account)
    }

    /// Creates a household with `creator` as its first owner, in one
    /// transaction.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown creator,
    /// [`AccountError::Forbidden`] for a service or disabled creator, or
    /// [`AccountError::Household`] for an invalid name.
    pub async fn create_household(
        &self,
        creator: AccountId,
        name: &str,
    ) -> Result<Household, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        // Locks the creator so a concurrent deletion cannot leave an
        // ownerless household behind. Service accounts belong to exactly one
        // household and disabled accounts act nowhere, so neither may own a
        // new one.
        let creator_state: Option<(String, String)> =
            sqlx::query_as("SELECT kind, status FROM core.accounts WHERE id = $1 FOR SHARE")
                .bind(creator)
                .fetch_optional(tx.conn())
                .await?;
        match creator_state {
            None => return Err(AccountError::NotFound),
            Some((kind, status)) if kind != "person" || status != "active" => {
                return Err(AccountError::Forbidden);
            }
            Some(_) => {}
        }
        let household = Households::create_in(&mut tx, name).await?;
        sqlx::query("INSERT INTO core.household_settings (household_id) VALUES ($1)")
            .bind(household.id)
            .execute(tx.conn())
            .await?;
        sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, 'owner', now())",
        )
        .bind(household.id)
        .bind(creator)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(household)
    }

    /// The role of `account` in `household`, if it is a member.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn role(
        &self,
        household: HouseholdId,
        account: AccountId,
    ) -> Result<Option<Role>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let role: Option<String> = sqlx::query_scalar(
            "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household)
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        role.map(|r| parse_role(&r)).transpose()
    }
}

fn parse_role(role: &str) -> Result<Role, AccountError> {
    match role {
        "owner" => Ok(Role::Owner),
        "admin" => Ok(Role::Admin),
        "member" => Ok(Role::Member),
        "guest" => Ok(Role::Guest),
        other => Err(AccountError::Db(DbError::Sqlx(sqlx::Error::ColumnDecode {
            index: "role".into(),
            source: format!("unknown role `{other}`").into(),
        }))),
    }
}
