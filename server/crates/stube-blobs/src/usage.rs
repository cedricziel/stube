//! Storage usage and quota reservation (design decisions 4 and 5).
//!
//! A write reserves its bytes before it stages them: one statement per level, the
//! household first and then the account, in the caller's household transaction. Each
//! statement adds to `reserved_bytes` only while used plus reserved plus the new bytes
//! stay within the level's quota, so of two writers racing for the last bytes the row
//! lock lets exactly one through.
//!
//! Lock order on `core.storage_usage`, against deadlocks: the household row first, then
//! account rows by account ID. It holds within each call here; a caller's transaction
//! that charges one account and then frees another's in a later call can still cross.

use sqlx::{Acquire, PgConnection};
use stube_sdk::{AccountId, BlobError, HouseholdId, QuotaScope};
use uuid::Uuid;

use crate::config::Quota;

/// The quotas that apply where a household or account has none of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DefaultQuotas {
    /// `blobs.default_household_quota`.
    pub household: Quota,
    /// `blobs.default_account_quota`.
    pub account: Quota,
}

impl DefaultQuotas {
    fn limit(self, scope: QuotaScope) -> Option<i64> {
        let quota = match scope {
            QuotaScope::Account => self.account,
            _ => self.household,
        };
        match quota {
            Quota::Unlimited => None,
            Quota::Bytes(n) => Some(i64::try_from(n).unwrap_or(i64::MAX)),
        }
    }
}

/// The bytes held by `account` (without one, the household's for a manager and else 0)
/// and what the quotas still allow it, `None` when no level read has one. The household's figures move with what
/// other members hold, so they are read only for a caller who `manages` it.
pub(crate) async fn space(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: Option<AccountId>,
    defaults: DefaultQuotas,
    manages: bool,
) -> Result<(u64, Option<u64>), BlobError> {
    let account = account.map(|a| a.uuid());
    let mut used = 0;
    let mut left: Option<u64> = None;
    let levels = manages
        .then_some((None, QuotaScope::Household))
        .into_iter()
        .chain(account.map(|a| (Some(a), QuotaScope::Account)));
    for (level, scope) in levels {
        let (held, reserved, own): (i64, i64, Option<i64>) = sqlx::query_as(
            "SELECT COALESCE(u.used_bytes, 0), COALESCE(u.reserved_bytes, 0), q.limit_bytes \
               FROM (SELECT 1) one \
               LEFT JOIN core.storage_usage u \
                 ON u.household_id = $1 AND u.account_id IS NOT DISTINCT FROM $2 \
               LEFT JOIN core.storage_quotas q \
                 ON q.household_id = $1 AND q.account_id IS NOT DISTINCT FROM $2",
        )
        .bind(household.uuid())
        .bind(level)
        .fetch_one(&mut *conn)
        .await
        .map_err(backend)?;
        // The last level is the caller's own.
        used = u64::try_from(held).unwrap_or(0);
        if let Some(limit) = own.or_else(|| defaults.limit(scope)) {
            let free =
                u64::try_from(limit.saturating_sub(held.saturating_add(reserved))).unwrap_or(0);
            left = Some(left.map_or(free, |least| least.min(free)));
        }
    }
    Ok((used, left))
}

/// Reserves `bytes` in `household`, and in `account`'s share of it when set, creating
/// missing usage rows (instance scope may not insert, so this runs in the household's own
/// transaction).
///
/// # Errors
///
/// [`BlobError::InsufficientStorage`] naming the level that has no room, with neither
/// level changed; [`BlobError::Backend`] when the database fails.
pub async fn reserve(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: Option<AccountId>,
    bytes: u64,
    defaults: DefaultQuotas,
) -> Result<(), BlobError> {
    let bytes = i64::try_from(bytes).map_err(|_| BlobError::InsufficientStorage {
        scope: QuotaScope::Household,
    })?;
    let account = account.map(|a| a.uuid());
    sqlx::query(
        "INSERT INTO core.storage_usage (household_id, account_id) \
         VALUES ($1, NULL), ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(household.uuid())
    .bind(account)
    .execute(&mut *conn)
    .await
    .map_err(backend)?;

    // A savepoint, so a refused account level takes the household level back with it
    // even if the caller goes on to commit.
    let mut savepoint = conn.begin().await.map_err(backend)?;
    let levels = std::iter::once((None, QuotaScope::Household))
        .chain(account.map(|a| (Some(a), QuotaScope::Account)));
    for (level, scope) in levels {
        let default = defaults.limit(scope);
        let admitted = add_reserved(&mut savepoint, household, level, bytes, default).await?;
        if !admitted {
            savepoint.rollback().await.map_err(backend)?;
            return Err(BlobError::InsufficientStorage { scope });
        }
    }
    savepoint.commit().await.map_err(backend)
}

/// Adds `bytes` to one level's reservation if its quota (`default` when it has none of
/// its own) has room; whether it did.
async fn add_reserved(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: Option<Uuid>,
    bytes: i64,
    default: Option<i64>,
) -> Result<bool, BlobError> {
    let row: Option<i32> = sqlx::query_scalar(
        "UPDATE core.storage_usage u SET reserved_bytes = u.reserved_bytes + $3 \
         FROM (SELECT COALESCE( \
                 (SELECT q.limit_bytes FROM core.storage_quotas q \
                   WHERE q.household_id = $1 AND q.account_id IS NOT DISTINCT FROM $2), \
                 $4::bigint) AS limit_bytes) l \
         WHERE u.household_id = $1 AND u.account_id IS NOT DISTINCT FROM $2 \
           AND (l.limit_bytes IS NULL \
                OR u.used_bytes + u.reserved_bytes + $3 <= l.limit_bytes) \
         RETURNING 1",
    )
    .bind(household.uuid())
    .bind(account)
    .bind(bytes)
    .bind(default)
    .fetch_optional(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(row.is_some())
}

/// Whether `account`'s used plus reserved bytes in `household` stay within its quota
/// (`defaults.account` when it has none of its own). Run after adding to its usage, in
/// the same transaction, the usage row lock keeps two such checks from racing.
///
/// # Errors
///
/// [`BlobError::Backend`] when the database fails.
pub(crate) async fn within_quota(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: AccountId,
    defaults: DefaultQuotas,
) -> Result<bool, BlobError> {
    let fits: Option<bool> = sqlx::query_scalar(
        "SELECT l.limit_bytes IS NULL OR u.used_bytes + u.reserved_bytes <= l.limit_bytes \
           FROM core.storage_usage u, \
                (SELECT COALESCE( \
                   (SELECT q.limit_bytes FROM core.storage_quotas q \
                     WHERE q.household_id = $1 AND q.account_id = $2), \
                   $3::bigint) AS limit_bytes) l \
          WHERE u.household_id = $1 AND u.account_id = $2",
    )
    .bind(household.uuid())
    .bind(account.uuid())
    .bind(defaults.limit(QuotaScope::Account))
    .fetch_optional(conn)
    .await
    .map_err(backend)?;
    Ok(fits.unwrap_or(true))
}

/// Gives back `bytes` reserved by [`reserve`] at both levels.
///
/// # Errors
///
/// [`BlobError::Backend`] when the database fails.
pub async fn unreserve(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: Option<AccountId>,
    bytes: u64,
) -> Result<(), BlobError> {
    let account = account.map(|account| (Some(account.uuid()), bytes));
    let levels = std::iter::once((None, bytes)).chain(account);
    lower_reserved(conn, household, levels).await
}

/// Gives back `bytes` reserved for `account` alone, with the household's row locked first.
pub(crate) async fn unreserve_account(
    conn: &mut PgConnection,
    household: HouseholdId,
    account: AccountId,
    bytes: u64,
) -> Result<(), BlobError> {
    lower_reserved(conn, household, [(None, 0), (Some(account.uuid()), bytes)]).await
}

/// One statement per level: a single one would lock the rows in scan order.
async fn lower_reserved(
    conn: &mut PgConnection,
    household: HouseholdId,
    levels: impl IntoIterator<Item = (Option<Uuid>, u64)>,
) -> Result<(), BlobError> {
    for (level, bytes) in levels {
        let bytes = i64::try_from(bytes).unwrap_or(i64::MAX);
        sqlx::query(
            "UPDATE core.storage_usage SET reserved_bytes = greatest(reserved_bytes - $3, 0) \
             WHERE household_id = $1 AND account_id IS NOT DISTINCT FROM $2",
        )
        .bind(household.uuid())
        .bind(level)
        .bind(bytes)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
    }
    Ok(())
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "used as `map_err(backend)`, which passes the error by value"
)]
pub(crate) fn backend(error: sqlx::Error) -> BlobError {
    stube_sdk::database::note(&error);
    BlobError::Backend(error.to_string())
}
