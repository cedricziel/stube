//! Spending a refresh token, and the retry after a lost reply (design.md,
//! Decision 5a).
//!
//! Locks are taken in the order presented token, its successor, family, child
//! families, as every other grant does.

use stube_db::InstanceTx;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use super::revoke_children_since;
use crate::crypto::OpaqueToken;

/// A rotated token may be retried for less than this long after its rotation:
/// one full attempt of an app that gives up on a refresh after 30 s.
pub(super) const RETRY_WINDOW: Duration = Duration::seconds(60);
/// How often one rotation may be retried; bounds the tokens it can issue.
pub(super) const RETRIES: i16 = 3;
/// How far ahead of the clock a retry may date its access token: the retries of
/// one rotation, all in the second of that rotation. Bounds the lifetime that
/// quick rotations and retries can add up to.
pub(super) const MAX_AHEAD: Duration = Duration::seconds(RETRIES as i64);

/// An accepted retry.
pub(super) struct Retry {
    /// Its number, from 1.
    pub count: i16,
    /// The answer time of its access token, later than any earlier one's.
    pub answered_at: OffsetDateTime,
}

/// Marks `token` rotated; `false` when it already was. Of two requests the
/// second waits for the first to commit and then finds nothing to rotate.
pub(super) async fn rotate(
    tx: &mut InstanceTx,
    token: &OpaqueToken,
    now: OffsetDateTime,
) -> Result<bool, sqlx::Error> {
    let rotated = sqlx::query(
        "UPDATE core.refresh_tokens SET rotated_at = $2 \
         WHERE token_hash = $1 AND rotated_at IS NULL",
    )
    .bind(token.hash().as_bytes().as_slice())
    .bind(now)
    .execute(tx.conn())
    .await?
    .rows_affected();
    Ok(rotated == 1)
}

/// Records `successor` as what the rotated `token` was answered with, so a
/// lost answer can be retried.
pub(super) async fn answered_with(
    tx: &mut InstanceTx,
    token: &OpaqueToken,
    successor: &OpaqueToken,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE core.refresh_tokens SET successor_hash = $2 WHERE token_hash = $1")
        .bind(token.hash().as_bytes().as_slice())
        .bind(successor.hash().as_bytes().as_slice())
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Takes one retry of the rotated `token` of `family`: discards its unused
/// successor and ends the access that came with it. `None` when the use is a
/// reuse; the caller then revokes the family.
pub(super) async fn retry(
    tx: &mut InstanceTx,
    token: &OpaqueToken,
    family: Uuid,
    now: OffsetDateTime,
) -> Result<Option<Retry>, sqlx::Error> {
    let row: Option<(Vec<u8>, OffsetDateTime, i16)> = sqlx::query_as(
        "UPDATE core.refresh_tokens SET retries = retries + 1 \
         WHERE token_hash = $1 AND successor_hash IS NOT NULL \
           AND rotated_at > $2 AND retries < $3 \
         RETURNING successor_hash, rotated_at, retries",
    )
    .bind(token.hash().as_bytes().as_slice())
    .bind(now - RETRY_WINDOW)
    .bind(RETRIES)
    .fetch_optional(tx.conn())
    .await?;
    let Some((successor, rotated_at, count)) = row else {
        return Ok(None);
    };
    // Rotated without a successor of its own, it can never be retried itself.
    let discarded = sqlx::query(
        "UPDATE core.refresh_tokens SET rotated_at = $2 \
         WHERE token_hash = $1 AND rotated_at IS NULL",
    )
    .bind(successor)
    .bind(now)
    .execute(tx.conn())
    .await?
    .rows_affected();
    // Every earlier answer is dated at most `rotated_at` or the last retry, in
    // whole seconds. A revocation since the family was read wins.
    let answered_at: Option<OffsetDateTime> = sqlx::query_scalar(
        "UPDATE core.refresh_families SET retried_at = GREATEST( \
           date_trunc('second', $2::timestamptz), \
           date_trunc('second', GREATEST($3::timestamptz, retried_at)) + interval '1 second') \
         WHERE id = $1 AND revoked_at IS NULL RETURNING retried_at",
    )
    .bind(family)
    .bind(now)
    .bind(rotated_at)
    .fetch_optional(tx.conn())
    .await?;
    let Some(answered_at) = answered_at.filter(|at| discarded == 1 && *at <= now + MAX_AHEAD)
    else {
        return Ok(None);
    };
    revoke_children_since(tx, family, rotated_at, now).await?;
    Ok(Some(Retry { count, answered_at }))
}
