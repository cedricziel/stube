//! Ending every sign-in of an account at once, or its access to one household.

use stube_db::InstanceTx;
use stube_sdk::{AccountId, HouseholdId};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::authn::session::ABSOLUTE_TIMEOUT;

/// Ends `account`'s browser sign-ins and refresh families and records their
/// IDs as revoked `sid`s, so their access tokens stop at once. `keep`, a
/// token's `sid`, spares that sign-in and the families handed over from it or
/// to it.
pub(crate) async fn end_sign_ins(
    tx: &mut InstanceTx,
    account: AccountId,
    keep: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    end_device_setups(tx, Some(account), None).await?;
    // Before the families: a code being redeemed holds its session's row, so
    // this waits for the family it begins, and the next statement ends that.
    sqlx::query(
        "WITH ended AS ( \
           DELETE FROM core.sessions WHERE account_id = $1 AND id IS DISTINCT FROM $2 \
           RETURNING id, created_at) \
         INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         SELECT id, now(), created_at + $3 FROM ended \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(account)
    .bind(keep)
    .bind(ABSOLUTE_TIMEOUT)
    .execute(tx.conn())
    .await?;
    // After the sessions: an approval under way holds its session's row. Before the
    // families: a code being redeemed holds its own.
    end_device_requests(tx, Some(account), None).await?;
    // A handoff that held its parent's row has then committed its child, which
    // the next statement sees.
    lock_families(tx, Some(account), None).await?;
    sqlx::query(
        "WITH kept AS ( \
           SELECT coalesce(parent_sid, id) AS root FROM core.refresh_families \
           WHERE id = $2 AND account_id = $1), \
         ended AS ( \
           UPDATE core.refresh_families f SET revoked_at = now() \
           WHERE f.account_id = $1 AND f.revoked_at IS NULL AND NOT EXISTS ( \
             SELECT 1 FROM kept WHERE kept.root IN (f.id, f.parent_sid)) \
           RETURNING f.id, f.absolute_expires_at) \
         INSERT INTO core.revoked_sids (sid, revoked_at, expires_at) \
         SELECT id, now(), absolute_expires_at FROM ended \
         ON CONFLICT (sid) DO NOTHING",
    )
    .bind(account)
    .bind(keep)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Locks the live refresh families of `account` and bound to `household`, of
/// either when not given, before a statement that ends several of them: apps
/// before the web sessions handed over from them, the order a refresh retry
/// and a revocation take. Taken the other way round the two would deadlock,
/// and PostgreSQL might cancel the sign-out.
pub(crate) async fn lock_families(
    tx: &mut InstanceTx,
    account: Option<AccountId>,
    household: Option<HouseholdId>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "SELECT 1 FROM core.refresh_families \
         WHERE ($1::uuid IS NULL OR account_id = $1) \
           AND ($2::uuid IS NULL OR household_id = $2) AND revoked_at IS NULL \
         ORDER BY parent_sid IS NOT NULL, id FOR NO KEY UPDATE",
    )
    .bind(account)
    .bind(household)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Whether a sign-in at `auth_time` may still be used in a household that
/// signed the member out at `signed_out_at`. A missing time counts as earlier,
/// and so does a tie: tokens carry whole seconds.
pub(crate) fn accepts(
    signed_out_at: Option<OffsetDateTime>,
    auth_time: Option<OffsetDateTime>,
) -> bool {
    signed_out_at
        .is_none_or(|out| auth_time.is_some_and(|at| at.unix_timestamp() > out.unix_timestamp()))
}

/// Deletes the device requests that `account` approved for `household`, of either when
/// not given, and that no device has redeemed yet.
pub(crate) async fn end_device_requests(
    tx: &mut InstanceTx,
    account: Option<AccountId>,
    household: Option<HouseholdId>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM core.device_authorizations WHERE account_id IS NOT NULL \
           AND ($1::uuid IS NULL OR account_id = $1) \
           AND ($2::uuid IS NULL OR household_id = $2)",
    )
    .bind(account)
    .bind(household)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Deletes the open device setup links of `account` and for `household`, of either when
/// not given. Before the app passwords: a link being redeemed holds its row, so this
/// waits for the password it makes, and the next statement sees that.
pub(crate) async fn end_device_setups(
    tx: &mut InstanceTx,
    account: Option<AccountId>,
    household: Option<HouseholdId>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "DELETE FROM core.device_setups \
         WHERE ($1::uuid IS NULL OR account_id = $1) \
           AND ($2::uuid IS NULL OR household_id = $2)",
    )
    .bind(account)
    .bind(household)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Deletes the device setup links, app passwords and personal access tokens of `account`
/// and for `household`, of either when not given.
pub(crate) async fn revoke_app_credentials(
    tx: &mut InstanceTx,
    account: Option<AccountId>,
    household: Option<HouseholdId>,
) -> Result<(), sqlx::Error> {
    end_device_setups(tx, account, household).await?;
    for sql in [
        "DELETE FROM core.app_passwords \
         WHERE ($1::uuid IS NULL OR account_id = $1) \
           AND ($2::uuid IS NULL OR household_id = $2)",
        "DELETE FROM core.personal_access_tokens \
         WHERE ($1::uuid IS NULL OR account_id = $1) \
           AND ($2::uuid IS NULL OR household_id = $2)",
    ] {
        sqlx::query(sql)
            .bind(account)
            .bind(household)
            .execute(tx.conn())
            .await?;
    }
    Ok(())
}
