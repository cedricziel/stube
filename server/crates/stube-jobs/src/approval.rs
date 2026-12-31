//! The live approval behind one crossing (household-workflows D8), checked and held
//! until the transaction ends.

use sqlx::PgConnection;
use stube_sdk::{AccountId, HouseholdId};
use uuid::Uuid;

/// The approval one crossing was committed under.
pub(crate) struct Consent<'a> {
    pub(crate) household: HouseholdId,
    pub(crate) binding: Uuid,
    pub(crate) approval: Uuid,
    pub(crate) generation: i64,
    /// The module and row of the comparison's source.
    pub(crate) module: &'a str,
    pub(crate) row: Uuid,
    pub(crate) consumer: &'a str,
}

/// Rechecks `consent` and holds what it depends on until the transaction ends, so a
/// revocation either waits for it or is seen by it. `false` when any part is gone.
///
/// A real delivery already holds the binding in share mode, taken before its receipts.
/// That cannot deadlock while code that
/// locks a binding exclusively holds its creator's membership and grant in share mode at
/// most.
pub(crate) async fn lock_live(
    conn: &mut PgConnection,
    consent: &Consent<'_>,
) -> Result<bool, sqlx::Error> {
    let household = consent.household;
    let named: Option<(AccountId, Option<Uuid>)> = sqlx::query_as(
        "SELECT creator_id, tuple_id FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 AND approval_id = $3",
    )
    .bind(household)
    .bind(consent.binding)
    .bind(consent.approval)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((creator, tuple)) = named else {
        return Ok(false);
    };
    let member = sqlx::query(
        "SELECT 1 FROM core.memberships \
         WHERE household_id = $1 AND account_id = $2 FOR KEY SHARE",
    )
    .bind(household)
    .bind(creator)
    .fetch_optional(&mut *conn)
    .await?;
    if member.is_none() {
        return Ok(false);
    }
    if let Some(tuple) = tuple {
        let granted = sqlx::query(
            "SELECT 1 FROM core.authz_tuples WHERE household_id = $1 AND id = $2 FOR SHARE",
        )
        .bind(household)
        .bind(tuple)
        .fetch_optional(&mut *conn)
        .await?;
        if granted.is_none() {
            return Ok(false);
        }
    }
    let bound = sqlx::query(
        "SELECT 1 FROM core.record_comparisons \
         WHERE household_id = $1 AND binding_id = $2 AND generation = $3 \
           AND module = $4 AND row_id = $5 AND consumer = $6 AND creator_id = $7 \
         FOR SHARE",
    )
    .bind(household)
    .bind(consent.binding)
    .bind(consent.generation)
    .bind(consent.module)
    .bind(consent.row)
    .bind(consent.consumer)
    .bind(creator)
    .fetch_optional(&mut *conn)
    .await?;
    if bound.is_none() {
        return Ok(false);
    }
    let approved = sqlx::query(
        "SELECT 1 FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 AND approval_id = $3 \
           AND generation = $4 AND consumer = $5 \
         FOR SHARE",
    )
    .bind(household)
    .bind(consent.binding)
    .bind(consent.approval)
    .bind(consent.generation)
    .bind(consent.consumer)
    .fetch_optional(&mut *conn)
    .await?;
    if approved.is_none() {
        return Ok(false);
    }
    // Checked last: a grant can lapse while the locks above are waited for.
    sqlx::query_scalar(
        "SELECT $2::uuid IS NULL OR EXISTS ( \
           SELECT 1 FROM core.authz_tuples \
           WHERE household_id = $1 AND id = $2 \
             AND (expires_at IS NULL OR expires_at > clock_timestamp()))",
    )
    .bind(household)
    .bind(tuple)
    .fetch_one(conn)
    .await
}
