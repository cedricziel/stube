//! Turns one approved comparison match into one Job and its execution record
//! (household-workflows D4, D8), in the delivery's transaction.

use sqlx::{Connection as _, PgConnection};
use stube_sdk::HouseholdId;
use stube_sdk::events::{DeliveryTx, EventId, RecordMatch};
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId};
use stube_sdk::scope::Actor;
use uuid::Uuid;

use crate::enqueue::{insert, internal};
use crate::registry::KindRegistry;

/// A match whose origin agrees with the delivery it was handed back to.
struct Verified<'a> {
    household: HouseholdId,
    event: Uuid,
    subscriber: &'a str,
    approval: Uuid,
    matched: &'a RecordMatch,
}

/// Enqueues `req` for `matched`. A refusal leaves neither a job nor an execution, even
/// when the handler goes on to commit its delivery.
pub(crate) async fn enqueue(
    delivery: &mut DeliveryTx,
    registry: &KindRegistry,
    module: &'static str,
    matched: &RecordMatch,
    req: EnqueueRequest,
) -> Result<JobId, JobError> {
    if req.dedup_key.is_some() {
        return Err(JobError::Invalid {
            field: "dedup_key",
            reason: "a matched job is already unique to its crossing".to_owned(),
        });
    }
    let verified = verify(delivery, module, matched).ok_or(JobError::Forbidden)?;
    let household = verified.household;
    let tx = delivery.household_tx().ok_or(JobError::Forbidden)?;
    let parent = crate::automation::parent(tx);
    let mut savepoint = tx.conn().begin().await.map_err(internal)?;
    lock_live_approval(&mut savepoint, &verified).await?;
    let job = insert(
        &mut savepoint,
        registry,
        module,
        Some(household),
        None,
        parent,
        req,
    )
    .await?
    .id;
    record_execution(&mut savepoint, &verified, job).await?;
    savepoint.commit().await.map_err(internal)?;
    Ok(job)
}

fn verify<'a>(
    delivery: &DeliveryTx,
    module: &str,
    matched: &'a RecordMatch,
) -> Option<Verified<'a>> {
    let scope = delivery.household_scope()?;
    let Actor::Event(current) = scope.actor() else {
        return None;
    };
    let (household, event, subscriber, approval) = matched.origin()?;
    let ours = subscriber
        .strip_prefix(module)
        .is_some_and(|rest| rest.starts_with('.'));
    let attached = delivery
        .record_matches()
        .iter()
        .any(|candidate| candidate.same_mint(matched));
    (ours
        && attached
        && household == scope.household()
        && current
            .as_str()
            .parse::<EventId>()
            .is_ok_and(|id| id.uuid() == event))
    .then_some(Verified {
        household,
        event,
        subscriber,
        approval: approval?,
        matched,
    })
}

/// Rechecks the approval and holds what it depends on until the delivery ends, so a
/// revocation either waits for this delivery or is seen by it.
///
/// A real delivery already holds the binding in share mode, taken before its receipts.
/// That cannot deadlock while code that locks a binding exclusively holds its creator's
/// membership and grant in share mode at most.
async fn lock_live_approval(
    conn: &mut PgConnection,
    verified: &Verified<'_>,
) -> Result<(), JobError> {
    let (household, matched) = (verified.household, verified.matched);
    let (creator, tuple): (Uuid, Option<Uuid>) = sqlx::query_as(
        "SELECT creator_id, tuple_id FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 AND approval_id = $3",
    )
    .bind(household)
    .bind(matched.binding())
    .bind(verified.approval)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?
    .ok_or(JobError::Forbidden)?;
    sqlx::query(
        "SELECT 1 FROM core.memberships \
         WHERE household_id = $1 AND account_id = $2 FOR KEY SHARE",
    )
    .bind(household)
    .bind(creator)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?
    .ok_or(JobError::Forbidden)?;
    if let Some(tuple) = tuple {
        sqlx::query(
            "SELECT 1 FROM core.authz_tuples WHERE household_id = $1 AND id = $2 FOR SHARE",
        )
        .bind(household)
        .bind(tuple)
        .fetch_optional(&mut *conn)
        .await
        .map_err(internal)?
        .ok_or(JobError::Forbidden)?;
    }
    sqlx::query(
        "SELECT 1 FROM core.record_comparisons \
         WHERE household_id = $1 AND binding_id = $2 AND generation = $3 \
           AND module = $4 AND row_id = $5 AND consumer = $6 AND creator_id = $7 \
         FOR SHARE",
    )
    .bind(household)
    .bind(matched.binding())
    .bind(matched.generation())
    .bind(matched.row().module())
    .bind(matched.row().uuid())
    .bind(verified.subscriber)
    .bind(creator)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?
    .ok_or(JobError::Forbidden)?;
    sqlx::query(
        "SELECT 1 FROM core.record_approvals \
         WHERE household_id = $1 AND binding_id = $2 AND approval_id = $3 \
           AND generation = $4 AND consumer = $5 \
         FOR SHARE",
    )
    .bind(household)
    .bind(matched.binding())
    .bind(verified.approval)
    .bind(matched.generation())
    .bind(verified.subscriber)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?
    .ok_or(JobError::Forbidden)?;
    // Checked last: a grant can lapse while the locks above are waited for.
    let live: bool = sqlx::query_scalar(
        "SELECT $2::uuid IS NULL OR EXISTS ( \
           SELECT 1 FROM core.authz_tuples \
           WHERE household_id = $1 AND id = $2 \
             AND (expires_at IS NULL OR expires_at > clock_timestamp()))",
    )
    .bind(household)
    .bind(tuple)
    .fetch_one(conn)
    .await
    .map_err(internal)?;
    if live {
        Ok(())
    } else {
        Err(JobError::Forbidden)
    }
}

/// Binds the crossing to `job`; refuses a crossing that already has an execution. The key
/// derives from the approval and event, so a redelivery after a rollback gets the same one.
async fn record_execution(
    conn: &mut PgConnection,
    verified: &Verified<'_>,
    job: JobId,
) -> Result<(), JobError> {
    let matched = verified.matched;
    let recorded = sqlx::query(
        "INSERT INTO core.record_executions \
           (household_id, execution_key, binding_id, rule, generation, module, row_id, \
            revision, action, event_id, approval_id, job_id) \
         SELECT household_id, $4, binding_id, rule, generation, module, row_id, \
                $5, action, $6, approval_id, $7 \
           FROM core.record_approvals \
          WHERE household_id = $1 AND binding_id = $2 AND approval_id = $3 \
         ON CONFLICT DO NOTHING",
    )
    .bind(verified.household)
    .bind(matched.binding())
    .bind(verified.approval)
    .bind(Uuid::new_v5(&verified.approval, verified.event.as_bytes()))
    .bind(matched.revision())
    .bind(verified.event)
    .bind(job)
    .execute(conn)
    .await
    .map_err(internal)?;
    if recorded.rows_affected() == 1 {
        Ok(())
    } else {
        Err(JobError::Forbidden)
    }
}
