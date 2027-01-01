//! `core.households`, managed in instance scope.

use std::collections::BTreeMap;

use sqlx::Row;
use sqlx::postgres::PgRow;
use stube_sdk::{AccountId, BoxFuture, HouseholdId, Language, Languages, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{Db, DbError, InstanceTx};

/// A household record.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Household {
    /// The household's id (a v7 UUID).
    pub id: HouseholdId,
    /// The display name, trimmed.
    pub name: String,
    /// When the household was created.
    pub created_at: OffsetDateTime,
    /// When the household was soft-deleted, if it was.
    pub deleted_at: Option<OffsetDateTime>,
}

// By hand: the crate does not enable sqlx's proc-macro features.
impl sqlx::FromRow<'_, PgRow> for Household {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            created_at: row.try_get("created_at")?,
            deleted_at: row.try_get("deleted_at")?,
        })
    }
}

/// A household operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum HouseholdError {
    /// The name is blank, longer than 200 characters after trimming, or
    /// contains control characters.
    #[error("a household name must have 1 to 200 characters and no control characters")]
    InvalidName,
    /// No household has the id.
    #[error("no such household")]
    NotFound,
    /// The database failed.
    #[error(transparent)]
    Db(#[from] DbError),
}

impl From<sqlx::Error> for HouseholdError {
    fn from(error: sqlx::Error) -> Self {
        Self::Db(DbError::Sqlx(error))
    }
}

/// The display names of those `accounts` that are members of `household` now; the
/// others are absent. Accounts are readable in instance scope only, so a household
/// transaction cannot answer this.
///
/// # Errors
///
/// When the database fails.
pub async fn member_names(
    db: &Db,
    household: HouseholdId,
    accounts: &[Uuid],
) -> Result<BTreeMap<Uuid, String>, DbError> {
    if accounts.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut tx = db.instance_tx().await?;
    let names: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT a.id, a.display_name FROM core.accounts a \
         JOIN core.memberships m ON m.account_id = a.id \
         WHERE m.household_id = $1 AND a.id = ANY($2)",
    )
    .bind(household.uuid())
    .bind(accounts)
    .fetch_all(tx.conn())
    .await?;
    tx.commit().await?;
    Ok(names.into_iter().collect())
}

/// The language that `account` chose, as a BCP 47 tag; `None` follows each device.
///
/// # Errors
///
/// When the database fails.
pub async fn account_language(db: &Db, account: Uuid) -> Result<Option<String>, DbError> {
    let mut tx = db.instance_tx().await?;
    let chosen = sqlx::query_scalar("SELECT language FROM core.accounts WHERE id = $1")
        .bind(account)
        .fetch_optional(tx.conn())
        .await?;
    tx.commit().await?;
    Ok(chosen.flatten())
}

impl Languages for Db {
    fn chosen(&self, account: AccountId) -> BoxFuture<'_, Result<Option<Language>, Problem>> {
        Box::pin(async move {
            let chosen = account_language(self, account.uuid()).await;
            let chosen = chosen.map_err(|error| Problem::internal(&error))?;
            // A tag this server does not know follows the device.
            Ok(chosen.as_deref().and_then(Language::from_tag))
        })
    }
}

/// `name` trimmed, when 1 to 200 characters without control characters remain.
///
/// # Errors
///
/// [`HouseholdError::InvalidName`] otherwise.
pub fn normalize_name(name: &str) -> Result<&str, HouseholdError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err(HouseholdError::InvalidName);
    }
    Ok(name)
}

/// Creates, reads and soft-deletes households.
#[derive(Debug, Clone)]
pub struct Households {
    db: Db,
}

impl Households {
    /// Households stored in `db`.
    #[must_use]
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Creates a household named `name` (trimmed).
    ///
    /// # Errors
    ///
    /// [`HouseholdError::InvalidName`] for a blank or overlong name.
    pub async fn create(&self, name: &str) -> Result<Household, HouseholdError> {
        let mut tx = self.db.instance_tx().await?;
        let household = Self::create_in(&mut tx, name).await?;
        tx.commit().await?;
        Ok(household)
    }

    /// Creates a household named `name` (trimmed) inside `tx`, so the caller
    /// can add the rows that belong with it (such as its first owner) in the
    /// same transaction.
    ///
    /// # Errors
    ///
    /// [`HouseholdError::InvalidName`] for a blank or overlong name.
    pub async fn create_in(tx: &mut InstanceTx, name: &str) -> Result<Household, HouseholdError> {
        let name = normalize_name(name)?;
        Ok(sqlx::query_as(
            "INSERT INTO core.households (id, name) VALUES ($1, $2) \
             RETURNING id, name, created_at, deleted_at",
        )
        .bind(HouseholdId::new())
        .bind(name)
        .fetch_one(tx.conn())
        .await?)
    }

    /// The household with `id`, deleted or not.
    ///
    /// # Errors
    ///
    /// [`HouseholdError::Db`] when the database fails.
    pub async fn get(&self, id: HouseholdId) -> Result<Option<Household>, HouseholdError> {
        let mut tx = self.db.instance_tx().await?;
        let household = sqlx::query_as(
            "SELECT id, name, created_at, deleted_at FROM core.households WHERE id = $1",
        )
        .bind(id)
        .fetch_optional(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(household)
    }

    /// Every household not soft-deleted, oldest first.
    ///
    /// # Errors
    ///
    /// [`HouseholdError::Db`] when the database fails.
    pub async fn list_active(&self) -> Result<Vec<Household>, HouseholdError> {
        let mut tx = self.db.instance_tx().await?;
        let households = sqlx::query_as(
            "SELECT id, name, created_at, deleted_at FROM core.households \
             WHERE deleted_at IS NULL ORDER BY created_at, id",
        )
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(households)
    }

    /// Soft-deletes the household; a second call keeps the first time.
    ///
    /// # Errors
    ///
    /// [`HouseholdError::NotFound`] for an unknown id, or
    /// [`HouseholdError::Db`] when the database fails.
    pub async fn soft_delete(&self, id: HouseholdId) -> Result<(), HouseholdError> {
        let mut tx = self.db.instance_tx().await?;
        Self::soft_delete_in(&mut tx, id).await?;
        tx.commit().await?;
        Ok(())
    }

    /// [`Self::soft_delete`] inside `tx`, so the caller can revoke what
    /// belongs to the household in the same transaction. A second call
    /// keeps the first `deleted_at`.
    ///
    /// # Errors
    ///
    /// As [`Self::soft_delete`].
    pub async fn soft_delete_in(
        tx: &mut InstanceTx,
        id: HouseholdId,
    ) -> Result<(), HouseholdError> {
        let updated = sqlx::query(
            "UPDATE core.households SET deleted_at = coalesce(deleted_at, now()) WHERE id = $1",
        )
        .bind(id)
        .execute(tx.conn())
        .await?;
        if updated.rows_affected() == 0 {
            return Err(HouseholdError::NotFound);
        }
        Ok(())
    }
}
