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

use crate::events;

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
    pub(crate) const fn as_str(self) -> &'static str {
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

impl AccountStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Disabled => "disabled",
        }
    }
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
    /// The language the person reads Stube in.
    pub language: Language,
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
            language: Language::stored(row.try_get("language")?),
            version: row.try_get("version")?,
            created_at: row.try_get("created_at")?,
        })
    }
}

const ACCOUNT_COLUMNS: &str = "id, kind, username, display_name, email, email_verified, status, \
                               instance_admin, language, version, created_at";

/// The language a person reads Stube in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Language {
    /// Each device's own language.
    Device,
    /// English.
    English,
    /// German with "du".
    German,
    /// German with "Sie".
    GermanFormal,
}

impl Language {
    /// Every choice, in the order people see them.
    pub const ALL: [Self; 4] = [
        Self::Device,
        Self::English,
        Self::German,
        Self::GermanFormal,
    ];

    /// The BCP 47 tag, or none to follow the device.
    #[must_use]
    pub const fn tag(self) -> Option<&'static str> {
        match self {
            Self::Device => None,
            Self::English => Some("en"),
            Self::German => Some("de"),
            Self::GermanFormal => Some("de-x-formal"),
        }
    }

    /// The choice stored as `tag`, if this server knows it.
    #[must_use]
    pub fn from_tag(tag: Option<&str>) -> Option<Self> {
        Self::ALL.into_iter().find(|choice| choice.tag() == tag)
    }

    /// The choice in a row. A tag this server does not know follows the device, so that it
    /// never keeps a person out.
    pub(crate) fn stored(tag: Option<&str>) -> Self {
        Self::from_tag(tag).unwrap_or(Self::Device)
    }
}

/// What [`Accounts::update_profile`] changes; an absent field stays.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ProfileChanges<'a> {
    pub(crate) display_name: Option<&'a str>,
    pub(crate) username: Option<&'a str>,
    pub(crate) language: Option<Language>,
}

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
    /// The passkey offered as a first sign-in method already belongs to an account.
    #[error("this passkey is already registered")]
    CredentialInUse,
    /// The account or membership does not exist.
    #[error("not found")]
    NotFound,
    /// The account may not do this: it is disabled, a service account, or
    /// its role does not allow the change.
    #[error("the account may not make this change")]
    Forbidden,
    /// The change would make the member an owner or admin with more rights than
    /// before, and the caller did not allow a promotion.
    #[error("a promotion to owner or admin needs a recent sign-in")]
    Promotion,
    /// The account is already a member of the household.
    #[error("already a member")]
    AlreadyMember,
    /// The change would leave the household without an owner.
    #[error("the household would have no owner left: make someone else an owner first")]
    LastOwner {
        /// The household that would lose its last owner.
        household: HouseholdId,
    },
    /// The change would leave the instance without an active instance admin.
    #[error("the instance would have no active instance admin left")]
    LastInstanceAdmin,
    /// The account is a service account, so signing it out would lock it out.
    #[error("a service account never signs in, so it cannot be signed out")]
    NeverSignsIn,
    /// The household was deleted too short a time ago to be brought back.
    #[error(
        "the household was deleted a moment ago, and requests may still be running: \
         try again in 5 minutes"
    )]
    DeletedJustNow,
    /// The deletion of the household's data has started, so it cannot come back.
    #[error("the household cannot be restored any more, because deleting its data has started")]
    PurgeStarted,
    /// The event of the change could not be written, so the change did not commit.
    #[error("the event of the change could not be written")]
    Event(#[source] stube_sdk::events::EventError),
    /// The account changed since the version the caller read.
    #[error("the account changed meanwhile")]
    VersionMismatch,
    /// The household name is invalid.
    #[error(transparent)]
    Household(HouseholdError),
    /// The operating system could not supply randomness for a token.
    #[error(transparent)]
    Random(#[from] crate::crypto::RandomError),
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
pub(crate) fn normalize_username(username: &str) -> Result<String, AccountError> {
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
pub(crate) fn normalize_display_name(name: &str) -> Result<String, AccountError> {
    normalize_label(name, MAX_DISPLAY_NAME).ok_or(AccountError::InvalidDisplayName)
}

/// `label` trimmed, when 1 to `max` characters without control characters
/// remain: the rule for display names and credential names.
pub(crate) fn normalize_label(label: &str, max: usize) -> Option<String> {
    let label = label.trim();
    (!label.is_empty() && label.chars().count() <= max && !label.chars().any(char::is_control))
        .then(|| label.to_owned())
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
        Self::create_as_in(tx, AccountId::new(), new).await
    }

    /// [`Self::create_in`] under the ID `id`, chosen before the account exists: a first
    /// sign-in method is made for it before either is stored.
    pub(crate) async fn create_as_in(
        tx: &mut InstanceTx,
        id: AccountId,
        new: NewAccount,
    ) -> Result<Account, AccountError> {
        let username = normalize_username(&new.username)?;
        let display_name = normalize_display_name(&new.display_name)?;
        let inserted = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "INSERT INTO core.accounts \
               (id, kind, username, display_name, email, email_verified, instance_admin, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, now()) \
             ON CONFLICT (username) DO NOTHING \
             RETURNING {ACCOUNT_COLUMNS}"
        )))
        .bind(id)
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
        let account = Self::get_in(&mut tx, id).await?;
        tx.commit().await?;
        Ok(account)
    }

    /// The account with `id`, read inside `tx`.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn get_in(
        tx: &mut InstanceTx,
        id: AccountId,
    ) -> Result<Option<Account>, AccountError> {
        Ok(sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {ACCOUNT_COLUMNS} FROM core.accounts WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(tx.conn())
        .await?)
    }

    /// The id of the account named `username` (normalized as at creation),
    /// if any.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn id_by_username(&self, username: &str) -> Result<Option<AccountId>, AccountError> {
        let Ok(username) = normalize_username(username) else {
            return Ok(None);
        };
        let mut tx = self.db.instance_tx().await?;
        let id = sqlx::query_scalar("SELECT id FROM core.accounts WHERE username = $1")
            .bind(username)
            .fetch_optional(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(id)
    }

    /// Changes the given fields of `account`, provided its version is still
    /// `version`; returns the account with its version advanced by one.
    ///
    /// # Errors
    ///
    /// [`AccountError::Forbidden`] for the language of an account that is not a person's,
    /// [`AccountError::InvalidUsername`], [`AccountError::InvalidDisplayName`],
    /// [`AccountError::UsernameTaken`], [`AccountError::NotFound`] or
    /// [`AccountError::VersionMismatch`].
    pub(crate) async fn update_profile(
        &self,
        account: AccountId,
        version: i64,
        changes: ProfileChanges<'_>,
    ) -> Result<Account, AccountError> {
        let display_name = changes
            .display_name
            .map(normalize_display_name)
            .transpose()?;
        let username = changes.username.map(normalize_username).transpose()?;
        let mut tx = self.db.instance_tx().await?;
        let updated = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "UPDATE core.accounts SET display_name = coalesce($3, display_name), \
               username = coalesce($4, username), \
               language = CASE WHEN $5 THEN $6 ELSE language END, \
               version = core.next_version(version) \
             WHERE id = $1 AND version = $2 \
             RETURNING {ACCOUNT_COLUMNS}"
        )))
        .bind(account)
        .bind(version)
        .bind(display_name)
        .bind(username)
        .bind(changes.language.is_some())
        .bind(changes.language.and_then(Language::tag))
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_unique_violation() => AccountError::UsernameTaken,
            _ => AccountError::from(e),
        })?;
        let updated: Option<Account> = updated;
        let Some(updated) = updated else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM core.accounts WHERE id = $1)")
                    .bind(account)
                    .fetch_one(tx.conn())
                    .await?;
            return Err(if exists {
                AccountError::VersionMismatch
            } else {
                AccountError::NotFound
            });
        };
        // Dropping the transaction undoes the change.
        if changes.language.is_some() && updated.kind != AccountKind::Person {
            return Err(AccountError::Forbidden);
        }
        tx.commit().await?;
        Ok(updated)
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
        let household = Self::create_household_in(&mut tx, creator, name).await?;
        tx.commit().await?;
        Ok(household)
    }

    /// Creates a household with `creator` as its first owner inside `tx`.
    ///
    /// # Errors
    ///
    /// As [`Self::create_household`].
    pub async fn create_household_in(
        tx: &mut InstanceTx,
        creator: AccountId,
        name: &str,
    ) -> Result<Household, AccountError> {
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
        let household = Households::create_in(tx, name).await?;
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
        events::publish(
            tx,
            household.id,
            events::MEMBERSHIP_CREATED,
            creator,
            Role::Owner,
        )
        .await?;
        Ok(household)
    }

    /// Adds `account` to `household` with `role`. The caller has already
    /// decided the account may join (an accepted invitation or join offer).
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown account or household,
    /// [`AccountError::Forbidden`] for a disabled account, or for a service
    /// account given `owner` or `admin` or a second household, or
    /// [`AccountError::AlreadyMember`].
    pub async fn add_member(
        &self,
        household: HouseholdId,
        account: AccountId,
        role: Role,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        Self::add_member_in(&mut tx, household, account, role).await?;
        tx.commit().await?;
        Ok(())
    }

    /// [`Self::add_member`] inside `tx`, so the caller can record what
    /// admitted the account in the same transaction.
    ///
    /// # Errors
    ///
    /// As [`Self::add_member`].
    pub async fn add_member_in(
        tx: &mut InstanceTx,
        household: HouseholdId,
        account: AccountId,
        role: Role,
    ) -> Result<(), AccountError> {
        // Accounts before households: the lock order every operation follows.
        let (kind, status): (String, String) =
            sqlx::query_as("SELECT kind, status FROM core.accounts WHERE id = $1 FOR SHARE")
                .bind(account)
                .fetch_optional(tx.conn())
                .await?
                .ok_or(AccountError::NotFound)?;
        if status != "active" {
            return Err(AccountError::Forbidden);
        }
        if kind == "service" {
            // A service account is a member or guest of exactly one household.
            let memberships: i64 =
                sqlx::query_scalar("SELECT count(*) FROM core.memberships WHERE account_id = $1")
                    .bind(account)
                    .fetch_one(tx.conn())
                    .await?;
            if memberships > 0 || !matches!(role, Role::Member | Role::Guest) {
                return Err(AccountError::Forbidden);
            }
        }
        lock_household(tx, household).await?;
        let inserted = sqlx::query(
            "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
             VALUES ($1, $2, $3, now()) ON CONFLICT DO NOTHING",
        )
        .bind(household)
        .bind(account)
        .bind(role_str(role))
        .execute(tx.conn())
        .await?;
        if inserted.rows_affected() == 0 {
            return Err(AccountError::AlreadyMember);
        }
        events::publish(tx, household, events::MEMBERSHIP_CREATED, account, role).await?;
        Ok(())
    }

    /// Changes `target`'s role in `household` on behalf of `actor`, a member
    /// of it: owners change any role; admins move members and guests between
    /// `member` and `guest` only; members and guests change nothing.
    ///
    /// # Errors
    ///
    /// [`AccountError::Forbidden`] when `actor` may not make the change,
    /// [`AccountError::NotFound`] when `target` is no member, or
    /// [`AccountError::LastOwner`] when the last owner would be demoted.
    pub async fn change_role(
        &self,
        household: HouseholdId,
        actor: AccountId,
        target: AccountId,
        role: Role,
    ) -> Result<(), AccountError> {
        self.set_role(household, actor, target, role, true).await
    }

    /// [`Self::change_role`] for an `actor` without a recent sign-in: every
    /// change but a promotion to owner or admin.
    ///
    /// # Errors
    ///
    /// As [`Self::change_role`], and [`AccountError::Promotion`].
    pub async fn change_role_without_promotion(
        &self,
        household: HouseholdId,
        actor: AccountId,
        target: AccountId,
        role: Role,
    ) -> Result<(), AccountError> {
        self.set_role(household, actor, target, role, false).await
    }

    async fn set_role(
        &self,
        household: HouseholdId,
        actor: AccountId,
        target: AccountId,
        role: Role,
        may_promote: bool,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        lock_household(&mut tx, household).await?;
        let (actor_role, current) = managed_roles(&mut tx, household, actor, target).await?;
        if !may_manage(actor_role, role) {
            return Err(AccountError::Forbidden);
        }
        // A service account is a member or guest, never an owner or admin: an owner could
        // otherwise promote one and then demote the last person owner.
        if !matches!(role, Role::Member | Role::Guest) {
            let kind: Option<String> =
                sqlx::query_scalar("SELECT kind FROM core.accounts WHERE id = $1")
                    .bind(target)
                    .fetch_optional(tx.conn())
                    .await?;
            if kind.as_deref() == Some("service") {
                return Err(AccountError::Forbidden);
            }
        }
        // Under the lock: a demotion that lands meanwhile must not be undone.
        if !may_promote && promotes(current, role) {
            return Err(AccountError::Promotion);
        }
        if current == Role::Owner && role != Role::Owner {
            ensure_other_owner(&mut tx, household, target).await?;
        }
        sqlx::query(
            "UPDATE core.memberships SET role = $3 WHERE household_id = $1 AND account_id = $2",
        )
        .bind(household)
        .bind(target)
        .bind(role_str(role))
        .execute(tx.conn())
        .await?;
        if current != role {
            events::publish(&mut tx, household, events::MEMBERSHIP_UPDATED, target, role).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Removes `target` from `household` on behalf of `actor`, revokes
    /// `target`'s token families bound to it, deletes `target`'s app passwords
    /// and personal access tokens for it and records a join block:
    /// `left` when `actor` is `target`, `removed` otherwise.
    /// Anyone may leave; removing someone else follows the rules of
    /// [`Self::change_role`].
    ///
    /// # Errors
    ///
    /// As [`Self::change_role`].
    pub async fn remove_member(
        &self,
        household: HouseholdId,
        actor: AccountId,
        target: AccountId,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        lock_household(&mut tx, household).await?;
        let current = if actor == target {
            member_role(&mut tx, household, target)
                .await?
                .ok_or(AccountError::NotFound)?
        } else {
            managed_roles(&mut tx, household, actor, target).await?.1
        };
        if current == Role::Owner {
            ensure_other_owner(&mut tx, household, target).await?;
        }
        crate::sign_out::revoke_app_credentials(&mut tx, Some(target), Some(household)).await?;
        sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
            .bind(household)
            .bind(target)
            .execute(tx.conn())
            .await?;
        events::publish(
            &mut tx,
            household,
            events::MEMBERSHIP_REMOVED,
            target,
            current,
        )
        .await?;
        sqlx::query(
            "INSERT INTO core.join_blocks (household_id, account_id, reason) VALUES ($1, $2, $3) \
             ON CONFLICT (household_id, account_id) DO UPDATE SET reason = EXCLUDED.reason",
        )
        .bind(household)
        .bind(target)
        .bind(if actor == target { "left" } else { "removed" })
        .execute(tx.conn())
        .await?;
        crate::household::revoke_families(&mut tx, household, Some(target)).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Ends `target`'s access to `household` until they sign in again: only
    /// sign-ins after `at` count there. The membership stays, and so do app
    /// passwords and personal access tokens unless `app_credentials`.
    ///
    /// # Errors
    ///
    /// As [`Self::change_role`], and [`AccountError::NeverSignsIn`] for a
    /// service account.
    pub async fn sign_out_member(
        &self,
        household: HouseholdId,
        actor: AccountId,
        target: AccountId,
        app_credentials: bool,
        at: OffsetDateTime,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        lock_household(&mut tx, household).await?;
        managed_roles(&mut tx, household, actor, target).await?;
        let updated = sqlx::query(
            "UPDATE core.memberships m SET signed_out_at = $3 FROM core.accounts a \
             WHERE m.household_id = $1 AND m.account_id = $2 \
               AND a.id = m.account_id AND a.kind = 'person'",
        )
        .bind(household)
        .bind(target)
        .bind(at)
        .execute(tx.conn())
        .await?;
        if updated.rows_affected() == 0 {
            return Err(AccountError::NeverSignsIn);
        }
        crate::household::revoke_families(&mut tx, household, Some(target)).await?;
        if app_credentials {
            crate::sign_out::revoke_app_credentials(&mut tx, Some(target), Some(household)).await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Sets `account`'s status.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`], or [`AccountError::LastInstanceAdmin`]
    /// when the last active instance admin would be disabled.
    pub async fn set_status(
        &self,
        account: AccountId,
        status: AccountStatus,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        lock_for_admin_change(&mut tx, account, status != AccountStatus::Active).await?;
        sqlx::query(
            "UPDATE core.accounts SET status = $2, version = core.next_version(version) \
             WHERE id = $1 AND status <> $2",
        )
        .bind(account)
        .bind(status.as_str())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Grants or clears `account`'s instance-admin flag.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`], or [`AccountError::LastInstanceAdmin`]
    /// when the last active instance admin would lose the flag.
    pub async fn set_instance_admin(
        &self,
        account: AccountId,
        instance_admin: bool,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        lock_for_admin_change(&mut tx, account, !instance_admin).await?;
        sqlx::query(
            "UPDATE core.accounts SET instance_admin = $2, version = core.next_version(version) \
             WHERE id = $1 AND instance_admin <> $2",
        )
        .bind(account)
        .bind(instance_admin)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Deletes `account` and, by cascade, its memberships, sessions,
    /// credentials and tokens; the `sid`s of its refresh families and
    /// browser sessions are recorded as revoked.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`], [`AccountError::LastInstanceAdmin`], or
    /// [`AccountError::LastOwner`] naming a household it owns alone.
    pub async fn delete(&self, account: AccountId) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        // Locks the account before reading its memberships, so no household
        // or ownership can be added to it until the deletion commits.
        lock_for_admin_change(&mut tx, account, true).await?;
        let households: Vec<HouseholdId> =
            sqlx::query_scalar("SELECT household_id FROM core.memberships WHERE account_id = $1")
                .bind(account)
                .fetch_all(tx.conn())
                .await?;
        // A household purged meanwhile has no owner left to protect.
        lock_households(&mut tx, &households).await?;
        // The target's own status does not matter: a disabled sole owner must not be
        // deleted either. Only a replacement has to be an active person owner.
        let sole_owner: Option<HouseholdId> = sqlx::query_scalar(
            "SELECT m.household_id FROM core.memberships m \
             WHERE m.account_id = $1 AND m.role = 'owner' AND NOT EXISTS ( \
               SELECT 1 FROM core.memberships o \
               JOIN core.accounts oa ON oa.id = o.account_id \
               WHERE o.household_id = m.household_id AND o.role = 'owner' \
                 AND o.account_id <> $1 AND oa.kind = 'person' AND oa.status = 'active') \
             ORDER BY m.household_id LIMIT 1",
        )
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
        if let Some(household) = sole_owner {
            return Err(AccountError::LastOwner { household });
        }
        // Access tokens stop at once, not at expiry.
        crate::sign_out::end_sign_ins(&mut tx, account, None).await?;
        let memberships = memberships_of(&mut tx, account).await?;
        // Read before the deletion takes its join blocks with it.
        let households_known = households_of(&mut tx, account).await?;
        sqlx::query("DELETE FROM core.accounts WHERE id = $1")
            .bind(account)
            .execute(tx.conn())
            .await?;
        for (household, role) in memberships {
            events::publish(
                &mut tx,
                household,
                events::MEMBERSHIP_REMOVED,
                account,
                role,
            )
            .await?;
        }
        for household in households_known {
            events::publish_deleted(&mut tx, household, account).await?;
        }
        tx.commit().await?;
        Ok(())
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
        let role = member_role(&mut tx, household, account).await?;
        tx.commit().await?;
        Ok(role)
    }
}

/// Every household `account` belongs to, with its role there.
pub(crate) async fn memberships_of(
    tx: &mut InstanceTx,
    account: AccountId,
) -> Result<Vec<(HouseholdId, Role)>, AccountError> {
    let rows: Vec<(HouseholdId, String)> =
        sqlx::query_as("SELECT household_id, role FROM core.memberships WHERE account_id = $1")
            .bind(account)
            .fetch_all(tx.conn())
            .await?;
    rows.into_iter()
        .map(|(household, role)| Ok((household, parse_role(&role)?)))
        .collect()
}

/// Every household `account` belongs to or has left.
pub(crate) async fn households_of(
    tx: &mut InstanceTx,
    account: AccountId,
) -> Result<Vec<HouseholdId>, AccountError> {
    let households = sqlx::query_scalar(
        "SELECT household_id FROM core.memberships WHERE account_id = $1 \
         UNION SELECT household_id FROM core.join_blocks WHERE account_id = $1",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await?;
    Ok(households)
}

pub(crate) fn parse_role(role: &str) -> Result<Role, AccountError> {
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

/// The stored spelling of `role`.
pub(crate) const fn role_str(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
        Role::Guest => "guest",
    }
}

/// Whether a member with role `actor` may manage a membership that has, or
/// is given, role `role`.
const fn may_manage(actor: Role, role: Role) -> bool {
    match actor {
        Role::Owner => true,
        Role::Admin => matches!(role, Role::Member | Role::Guest),
        Role::Member | Role::Guest => false,
    }
}

/// Whether going from `current` to `role` gives new rights as owner or admin.
const fn promotes(current: Role, role: Role) -> bool {
    match role {
        Role::Owner => !matches!(current, Role::Owner),
        Role::Admin => matches!(current, Role::Member | Role::Guest),
        Role::Member | Role::Guest => false,
    }
}

/// Serializes membership changes of `households` (distinct ids, locked in id
/// order) for the rest of `tx` and returns those that exist. Operations lock
/// accounts before households, so concurrent callers cannot deadlock. Membership inserts
/// only take a key-share lock on the household row, so they are not blocked.
async fn lock_households(
    tx: &mut InstanceTx,
    households: &[HouseholdId],
) -> Result<Vec<HouseholdId>, AccountError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM core.households WHERE id = ANY($1) ORDER BY id FOR NO KEY UPDATE",
    )
    .bind(households)
    .fetch_all(tx.conn())
    .await?)
}

/// Locks one household as [`lock_households`] does.
async fn lock_household(tx: &mut InstanceTx, household: HouseholdId) -> Result<(), AccountError> {
    if lock_households(tx, &[household]).await?.is_empty() {
        Err(AccountError::NotFound)
    } else {
        Ok(())
    }
}

async fn member_role(
    tx: &mut InstanceTx,
    household: HouseholdId,
    account: AccountId,
) -> Result<Option<Role>, AccountError> {
    let role: Option<String> = sqlx::query_scalar(
        "SELECT role FROM core.memberships WHERE household_id = $1 AND account_id = $2",
    )
    .bind(household)
    .bind(account)
    .fetch_optional(tx.conn())
    .await?;
    role.map(|r| parse_role(&r)).transpose()
}

/// The roles of `actor` and `target` in `household`, when `actor` is an
/// active member that may manage `target`'s current role.
async fn managed_roles(
    tx: &mut InstanceTx,
    household: HouseholdId,
    actor: AccountId,
    target: AccountId,
) -> Result<(Role, Role), AccountError> {
    let actor_role: Option<String> = sqlx::query_scalar(
        "SELECT m.role FROM core.memberships m JOIN core.accounts a ON a.id = m.account_id \
         WHERE m.household_id = $1 AND m.account_id = $2 AND a.status = 'active'",
    )
    .bind(household)
    .bind(actor)
    .fetch_optional(tx.conn())
    .await?;
    let actor_role = parse_role(&actor_role.ok_or(AccountError::Forbidden)?)?;
    let current = member_role(tx, household, target)
        .await?
        .ok_or(AccountError::NotFound)?;
    if may_manage(actor_role, current) {
        Ok((actor_role, current))
    } else {
        Err(AccountError::Forbidden)
    }
}

/// Fails unless `household` has at least two owners; call with the household
/// locked.
async fn ensure_other_owner(
    tx: &mut InstanceTx,
    household: HouseholdId,
    target: AccountId,
) -> Result<(), AccountError> {
    let others: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.memberships m \
         JOIN core.accounts a ON a.id = m.account_id \
         WHERE m.household_id = $1 AND m.role = 'owner' AND m.account_id <> $2 \
           AND a.kind = 'person' AND a.status = 'active'",
    )
    .bind(household)
    .bind(target)
    .fetch_one(tx.conn())
    .await?;
    if others > 0 {
        Ok(())
    } else {
        Err(AccountError::LastOwner { household })
    }
}

/// Locks `account` together with every active instance admin (one query,
/// in id order) for the rest of `tx`. When `removes_admin` and `account` is
/// the only active admin among the locked rows, fails: the decision uses the
/// locked rows, so concurrent changes cannot remove the last two at once.
async fn lock_for_admin_change(
    tx: &mut InstanceTx,
    account: AccountId,
    removes_admin: bool,
) -> Result<(), AccountError> {
    let locked: Vec<(AccountId, bool)> = sqlx::query_as(
        "SELECT id, instance_admin AND status = 'active' FROM core.accounts \
         WHERE id = $1 OR (instance_admin AND status = 'active') ORDER BY id FOR UPDATE",
    )
    .bind(account)
    .fetch_all(tx.conn())
    .await?;
    if !locked.iter().any(|(id, _)| *id == account) {
        return Err(AccountError::NotFound);
    }
    let mut active = locked
        .iter()
        .filter(|(_, active)| *active)
        .map(|(id, _)| *id);
    if removes_admin && active.next() == Some(account) && active.next().is_none() {
        return Err(AccountError::LastInstanceAdmin);
    }
    Ok(())
}
