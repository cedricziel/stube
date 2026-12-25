//! Ending every sign-in of an account at once.

use stube_db::InstanceTx;
use stube_sdk::AccountId;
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
    // Twice: a handoff that held its parent's row while the first pass waited
    // has committed a child that only a later statement sees.
    for _ in 0..2 {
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
    }
    Ok(())
}

/// Deletes `account`'s app passwords and personal access tokens.
pub(crate) async fn revoke_app_credentials(
    tx: &mut InstanceTx,
    account: AccountId,
) -> Result<(), sqlx::Error> {
    for sql in [
        "DELETE FROM core.app_passwords WHERE account_id = $1",
        "DELETE FROM core.personal_access_tokens WHERE account_id = $1",
    ] {
        sqlx::query(sql).bind(account).execute(tx.conn()).await?;
    }
    Ok(())
}
