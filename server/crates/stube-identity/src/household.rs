//! The current household as its members see and manage it: name, version
//! and soft deletion (the `accounts` spec). Membership changes live in
//! [`crate::accounts::Accounts`], next to the invariants they keep.

use stube_db::households::{Households, normalize_name};
use stube_db::{Db, InstanceTx};
use stube_sdk::HouseholdId;
use time::OffsetDateTime;

use crate::accounts::AccountError;
use crate::oauth::token::REVOKED_SID_KEEP;

/// A household that is not deleted.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct HouseholdInfo {
    /// The household's id.
    pub id: HouseholdId,
    /// Its name.
    pub name: String,
    /// When it was created.
    pub created_at: OffsetDateTime,
    /// Bumped on every change; the entity tag of `/household`.
    pub version: i64,
}

/// Reads, renames and soft-deletes households.
#[derive(Debug, Clone)]
pub struct HouseholdStore {
    db: Db,
}

/// The household's row with its version; `lock` adds `FOR UPDATE`. A
/// household created outside identity has no settings row yet: version 1.
async fn read(
    tx: &mut InstanceTx,
    household: HouseholdId,
    lock: bool,
) -> Result<Option<HouseholdInfo>, AccountError> {
    macro_rules! select {
        ($suffix:literal) => {
            concat!(
                "SELECT h.id, h.name, h.created_at, coalesce(s.version, 1) \
                 FROM core.households h \
                 LEFT JOIN core.household_settings s ON s.household_id = h.id \
                 WHERE h.id = $1 AND h.deleted_at IS NULL",
                $suffix
            )
        };
    }
    let sql = if lock {
        select!(" FOR UPDATE OF h")
    } else {
        select!("")
    };
    let row: Option<(HouseholdId, String, OffsetDateTime, i64)> = sqlx::query_as(sql)
        .bind(household)
        .fetch_optional(tx.conn())
        .await?;
    Ok(row.map(|(id, name, created_at, version)| HouseholdInfo {
        id,
        name,
        created_at,
        version,
    }))
}

impl HouseholdStore {
    /// The store on `db`.
    #[must_use]
    pub const fn new(db: Db) -> Self {
        Self { db }
    }

    /// `household`, unless it is unknown or deleted.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn get(&self, household: HouseholdId) -> Result<Option<HouseholdInfo>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let info = read(&mut tx, household, false).await?;
        tx.commit().await?;
        Ok(info)
    }

    /// Renames `household` when it is still at `version`.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`], [`AccountError::VersionMismatch`] or
    /// [`AccountError::Household`] for an invalid name.
    pub async fn rename(
        &self,
        household: HouseholdId,
        version: i64,
        name: &str,
    ) -> Result<HouseholdInfo, AccountError> {
        let name = normalize_name(name)?;
        let mut tx = self.db.instance_tx().await?;
        let current = read(&mut tx, household, true)
            .await?
            .ok_or(AccountError::NotFound)?;
        if current.version != version {
            return Err(AccountError::VersionMismatch);
        }
        sqlx::query("UPDATE core.households SET name = $2 WHERE id = $1")
            .bind(household)
            .bind(name)
            .execute(tx.conn())
            .await?;
        let version: i64 = sqlx::query_scalar(
            "INSERT INTO core.household_settings (household_id, version) VALUES ($1, 2) \
             ON CONFLICT (household_id) DO UPDATE \
             SET version = core.household_settings.version + 1 RETURNING version",
        )
        .bind(household)
        .fetch_one(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(HouseholdInfo {
            name: name.to_owned(),
            version,
            ..current
        })
    }

    /// Soft-deletes `household` and revokes every refresh family bound to
    /// it, recording their `sid`s so their access tokens stop at once.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown or already deleted
    /// household.
    pub async fn delete(&self, household: HouseholdId) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        read(&mut tx, household, true)
            .await?
            .ok_or(AccountError::NotFound)?;
        Households::soft_delete_in(&mut tx, household).await?;
        sqlx::query(
            "WITH revoked AS ( \
               UPDATE core.refresh_families SET revoked_at = now() \
               WHERE household_id = $1 AND revoked_at IS NULL \
               RETURNING id, absolute_expires_at) \
             INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
             SELECT id, now(), now() + make_interval(secs => $2) FROM revoked \
             ON CONFLICT (sid) DO NOTHING",
        )
        .bind(household)
        .bind(REVOKED_SID_KEEP.as_seconds_f64())
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
