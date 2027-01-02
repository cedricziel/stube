//! The current household as its members see and manage it: name, version,
//! soft deletion and the member list (the `accounts` spec). Membership
//! changes live in [`crate::accounts::Accounts`], next to the invariants
//! they keep.

use stube_db::households::{Households, normalize_name};
use stube_db::{Db, InstanceTx};
use stube_sdk::{AccountId, HouseholdId, Role};
use time::{Date, Duration, OffsetDateTime};

use crate::accounts::{AccountError, AccountKind, parse_role};
use crate::oauth::token::REVOKED_SID_KEEP;

/// How long a deletion must be over before it can be undone. A request that was accepted
/// before it may still save a share link or a password, and the undo must see that to end it.
/// The gateway remembers an active household for 30 s (`STATUS_TTL`). Then the body, and
/// after it the handler, each have the route's 30 s (`stube_sdk::route::DEFAULT_TIMEOUT`,
/// which every route that makes one keeps), with the 30 s `statement_timeout` of a database
/// wait between them. Pages have no route limit: they read the household after the form.
const RESTORE_AFTER: Duration = Duration::minutes(5);

/// Days after a deletion before a household's data is deleted for good.
pub const PURGE_AFTER_DAYS: i32 = 30;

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

/// A household that is deleted, as whoever runs the server lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DeletedHousehold {
    /// The household's id.
    pub id: HouseholdId,
    /// Its name.
    pub name: String,
    /// When it was deleted.
    pub deleted_at: OffsetDateTime,
    /// The last whole day, in UTC, on which it can be brought back.
    pub last_day: Date,
}

/// A member as the household lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Member {
    /// The account.
    pub id: AccountId,
    /// Person or service.
    pub kind: AccountKind,
    /// Its username.
    pub username: String,
    /// Its display name.
    pub display_name: String,
    /// Its email address, if known.
    pub email: Option<String>,
    /// Its role in the household.
    pub role: Role,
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

/// Revokes the refresh families bound to `household` (only `account`'s,
/// when given) and records their `sid`s, so their access tokens stop at once
/// and come back with no later membership. Device requests approved for it
/// end first: one being redeemed holds its row, so its family is seen here.
pub(crate) async fn revoke_families(
    tx: &mut InstanceTx,
    household: HouseholdId,
    account: Option<AccountId>,
) -> Result<(), AccountError> {
    crate::sign_out::end_device_requests(tx, account, Some(household)).await?;
    crate::sign_out::lock_families(tx, account, Some(household)).await?;
    sqlx::query(
        "WITH revoked AS ( \
           UPDATE core.refresh_families SET revoked_at = now() \
           WHERE household_id = $1 AND ($2::uuid IS NULL OR account_id = $2) \
             AND revoked_at IS NULL \
           RETURNING id) \
         INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         SELECT id, now(), now() + make_interval(secs => $3) FROM revoked \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(household)
    .bind(account)
    .bind(REVOKED_SID_KEEP.as_seconds_f64())
    .execute(tx.conn())
    .await?;
    // Families that began as a handoff from one of them, whichever household
    // they were switched to since (amendment I7).
    sqlx::query(
        "WITH revoked AS ( \
           UPDATE core.refresh_families c SET revoked_at = now() \
           FROM core.refresh_families p \
           WHERE c.parent_sid = p.id AND p.household_id = $1 \
             AND ($2::uuid IS NULL OR p.account_id = $2) \
             AND p.revoked_at IS NOT NULL AND c.revoked_at IS NULL \
           RETURNING c.id) \
         INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         SELECT id, now(), now() + make_interval(secs => $3) FROM revoked \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(household)
    .bind(account)
    .bind(REVOKED_SID_KEEP.as_seconds_f64())
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Ends every way in to `household`: sign-ins before `now`, refresh families,
/// device sign-ins, credentials of all accounts, consents, open invitations
/// and service account secrets. Share links follow by a trigger on the household. The caller holds the household row lock.
async fn end_access(
    tx: &mut InstanceTx,
    household: HouseholdId,
    now: OffsetDateTime,
) -> Result<(), AccountError> {
    sqlx::query(
        "UPDATE core.memberships SET signed_out_at = greatest(signed_out_at, $2) \
         WHERE household_id = $1",
    )
    .bind(household)
    .bind(now)
    .execute(tx.conn())
    .await?;
    // Setups before passwords and families, as signing out does.
    crate::sign_out::revoke_app_credentials(tx, None, Some(household)).await?;
    revoke_families(tx, household, None).await?;
    for sql in [
        "DELETE FROM core.consent_grants WHERE household_id = $1",
        "UPDATE core.invitations SET revoked_at = now() \
         WHERE household_id = $1 AND revoked_at IS NULL",
        "UPDATE core.oauth_clients c SET secret_hash = NULL FROM core.memberships m \
         WHERE m.household_id = $1 AND m.account_id = c.service_account_id",
    ] {
        sqlx::query(sql).bind(household).execute(tx.conn()).await?;
    }
    Ok(())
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
            // No row reads as version 1, so the first change takes the one after it.
            "INSERT INTO core.household_settings (household_id, version) \
             VALUES ($1, core.next_version(1)) ON CONFLICT (household_id) DO UPDATE \
             SET version = core.next_version(core.household_settings.version) RETURNING version",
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

    /// Soft-deletes `household` and ends every way in to it.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown or already deleted
    /// household.
    pub async fn delete(
        &self,
        household: HouseholdId,
        now: OffsetDateTime,
    ) -> Result<(), AccountError> {
        let mut tx = self.db.instance_tx().await?;
        read(&mut tx, household, true)
            .await?
            .ok_or(AccountError::NotFound)?;
        Households::soft_delete_in(&mut tx, household).await?;
        end_access(&mut tx, household, now).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Brings a deleted household back and ends every way in to it again, so
    /// nothing left from a deletion before this rule works. Returns its name.
    ///
    /// # Errors
    ///
    /// [`AccountError::NotFound`] for an unknown or active household,
    /// [`AccountError::DeletedJustNow`] within five minutes of the deletion, or
    /// [`AccountError::PurgeStarted`] once the deletion of its data has started.
    pub async fn restore(
        &self,
        household: HouseholdId,
        now: OffsetDateTime,
    ) -> Result<String, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        // The database's time on both sides.
        let deleted: Option<(String, bool, bool)> = sqlx::query_as(
            "SELECT name, deleted_at <= now() - make_interval(secs => $2), \
                    purge_started_at IS NOT NULL FROM core.households \
             WHERE id = $1 AND deleted_at IS NOT NULL FOR UPDATE",
        )
        .bind(household)
        .bind(RESTORE_AFTER.as_seconds_f64())
        .fetch_optional(tx.conn())
        .await?;
        let (name, over, purge_started) = deleted.ok_or(AccountError::NotFound)?;
        if purge_started {
            return Err(AccountError::PurgeStarted);
        }
        if !over {
            return Err(AccountError::DeletedJustNow);
        }
        end_access(&mut tx, household, now).await?;
        sqlx::query("UPDATE core.households SET deleted_at = NULL WHERE id = $1")
            .bind(household)
            .execute(tx.conn())
            .await?;
        tx.commit().await?;
        Ok(name)
    }

    /// The deleted households that can still come back, newest deletion first.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn deleted(&self) -> Result<Vec<DeletedHousehold>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<(HouseholdId, String, OffsetDateTime, OffsetDateTime)> = sqlx::query_as(
            "SELECT id, name, deleted_at, \
                    greatest(deleted_at, tracked_since) + make_interval(days => $1 - 1) \
             FROM core.households WHERE deleted_at IS NOT NULL AND purge_started_at IS NULL \
             ORDER BY deleted_at DESC, id DESC",
        )
        .bind(PURGE_AFTER_DAYS)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(rows
            .into_iter()
            .map(|(id, name, deleted_at, last)| DeletedHousehold {
                id,
                name,
                deleted_at,
                last_day: last.date(),
            })
            .collect())
    }

    /// The members of `household`, by display name.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn members(&self, household: HouseholdId) -> Result<Vec<Member>, AccountError> {
        self.list(household, None).await
    }

    /// `account`'s membership of `household`, if any.
    ///
    /// # Errors
    ///
    /// [`AccountError::Db`] when the database fails.
    pub async fn member(
        &self,
        household: HouseholdId,
        account: AccountId,
    ) -> Result<Option<Member>, AccountError> {
        Ok(self.list(household, Some(account)).await?.pop())
    }

    async fn list(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> Result<Vec<Member>, AccountError> {
        let mut tx = self.db.instance_tx().await?;
        let rows: Vec<(AccountId, bool, String, String, Option<String>, String)> = sqlx::query_as(
            "SELECT a.id, a.kind = 'service', a.username, a.display_name, a.email, m.role \
             FROM core.memberships m JOIN core.accounts a ON a.id = m.account_id \
             WHERE m.household_id = $1 AND ($2::uuid IS NULL OR m.account_id = $2) \
             ORDER BY lower(a.display_name), a.id",
        )
        .bind(household)
        .bind(account)
        .fetch_all(tx.conn())
        .await?;
        tx.commit().await?;
        rows.into_iter()
            .map(|(id, service, username, display_name, email, role)| {
                Ok(Member {
                    id,
                    kind: if service {
                        AccountKind::Service
                    } else {
                        AccountKind::Person
                    },
                    username,
                    display_name,
                    email,
                    role: parse_role(&role)?,
                })
            })
            .collect()
    }
}
