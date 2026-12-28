//! What one upload request link may take. A guest has no account, so no account quota
//! bounds it, and the household's is unlimited by default.
//!
//! Bytes on the way count like stored ones: an upload is admitted with a hold in
//! `link_uploads`, taken and grown under the lock of the link's budget row. A hold
//! whose lease ran out is taken back at the next admission, and its owner can no longer
//! publish.

use http::header::RETRY_AFTER;
use stube_sdk::{CoreProblem, HouseholdTx, Problem};
use uuid::Uuid;

const MAX_FILES: i64 = 500;
const MAX_BYTES: i64 = 500 * 1024 * 1024;
const MAX_PER_MINUTE: i32 = 60;
const MAX_AT_ONCE: i64 = 3;

/// What a retry of a file still on the way is told to wait, in seconds: a few such
/// waits outlast the time a silent upload takes to end.
const RUNNING_WAIT: u16 = 15;

/// How much an upload of unknown length holds at a time.
const STEP: i64 = 8 * 1024 * 1024;

/// How long a hold lasts without being renewed, in seconds.
pub(super) const LEASE_SECONDS: f64 = 180.0;

/// Says nothing about how much the link took or may take.
const FULL: &str =
    "This request can't take any more files. Ask the person who sent it for a new link.";

/// An upload the link may now receive.
pub(super) struct Admission {
    pub(super) id: Uuid,
    pub(super) held: i64,
    /// The content already delivered under the request's key: the body is only compared
    /// with it.
    pub(super) delivered: Option<Vec<u8>>,
}

/// Admits one upload of `declared` bytes into `folder`, counting it towards the minute.
pub(super) async fn admit(
    tx: &mut HouseholdTx,
    link: &str,
    folder: Uuid,
    declared: Option<i64>,
    key: Option<&str>,
) -> Result<Admission, Problem> {
    let (files, bytes, this_minute, wait) = lock(tx, link).await?;
    sqlx::query(
        "DELETE FROM m_files.link_uploads \
         WHERE household_id = core.current_household() AND link_id = $1 \
           AND lease_until <= clock_timestamp()",
    )
    .bind(link)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let delivered = match key {
        Some(key) => {
            let found: Option<(Option<Vec<u8>>, bool)> = sqlx::query_as(
                "SELECT content_hash, lease_until IS NOT NULL FROM m_files.link_uploads \
                 WHERE household_id = core.current_household() AND link_id = $1 \
                   AND idempotency_key = $2",
            )
            .bind(link)
            .bind(key)
            .fetch_optional(tx.conn())
            .await
            .map_err(internal)?;
            match found {
                Some((_, true)) => {
                    // A first try the client lost is noticed only once it has stalled.
                    return Err(Problem::core(CoreProblem::Conflict)
                        .with_header(RETRY_AFTER, RUNNING_WAIT.into())
                        .not_replayable());
                }
                found => found.and_then(|(hash, _)| hash),
            }
        }
        None => None,
    };
    // A repeat in flight carries the hash it is compared with: it brings no file.
    let (running, new_files, held): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE content_hash IS NULL), \
                coalesce(sum(held), 0)::bigint \
         FROM m_files.link_uploads \
         WHERE household_id = core.current_household() AND link_id = $1 \
           AND lease_until IS NOT NULL",
    )
    .bind(link)
    .fetch_one(tx.conn())
    .await
    .map_err(internal)?;
    let size = match delivered {
        Some(_) => 0,
        None => declared.unwrap_or(0),
    };
    if delivered.is_none() {
        if files >= MAX_FILES || bytes.saturating_add(size) > MAX_BYTES {
            return Err(full());
        }
        // Only the uploads on the way fill it: one of them may still fail.
        if files + new_files >= MAX_FILES || (bytes + held).saturating_add(size) > MAX_BYTES {
            return Err(busy(5));
        }
    }
    if running >= MAX_AT_ONCE {
        return Err(busy(5));
    }
    if this_minute >= MAX_PER_MINUTE {
        return Err(busy(wait));
    }
    sqlx::query(
        "UPDATE m_files.link_budgets SET \
           window_started_at = CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_started_at ELSE clock_timestamp() END, \
           window_files = CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_files + 1 ELSE 1 END \
         WHERE household_id = core.current_household() AND link_id = $1",
    )
    .bind(link)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.link_uploads \
           (household_id, link_id, id, folder_id, held, lease_until, idempotency_key, content_hash) \
         VALUES (core.current_household(), $1, $2, $3, $4, \
           clock_timestamp() + make_interval(secs => $5), $6, $7)",
    )
    .bind(link)
    .bind(id)
    .bind(folder)
    .bind(size)
    .bind(LEASE_SECONDS)
    .bind(key.filter(|_| delivered.is_none()))
    .bind(&delivered)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    Ok(Admission {
        id,
        held: size,
        delivered,
    })
}

/// Holds at least `total` bytes for the upload `id`, and returns what it now holds.
pub(super) async fn grow(
    tx: &mut HouseholdTx,
    link: &str,
    id: Uuid,
    total: i64,
) -> Result<i64, Problem> {
    let (_, bytes, ..) = lock(tx, link).await?;
    let others: i64 = sqlx::query_scalar(
        "SELECT coalesce(sum(held), 0)::bigint FROM m_files.link_uploads \
         WHERE household_id = core.current_household() AND link_id = $1 AND id <> $2 \
           AND lease_until > clock_timestamp()",
    )
    .bind(link)
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(internal)?;
    if total > MAX_BYTES - bytes {
        return Err(full());
    }
    let room = MAX_BYTES - bytes - others;
    if total > room {
        return Err(busy(5));
    }
    let held = (total.saturating_add(STEP - 1) / STEP * STEP).min(room);
    let grown = sqlx::query(
        "UPDATE m_files.link_uploads SET held = $3 \
         WHERE household_id = core.current_household() AND link_id = $1 AND id = $2 \
           AND lease_until > clock_timestamp()",
    )
    .bind(link)
    .bind(id)
    .bind(held)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    if grown.rows_affected() == 0 {
        return Err(lost());
    }
    Ok(held)
}

/// Keeps the hold of the upload `id`, unless its lease already ran out.
pub(super) async fn renew(tx: &mut HouseholdTx, link: &str, id: Uuid) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.link_uploads \
         SET lease_until = clock_timestamp() + make_interval(secs => $3) \
         WHERE household_id = core.current_household() AND link_id = $1 AND id = $2 \
           AND lease_until > clock_timestamp()",
    )
    .bind(link)
    .bind(id)
    .bind(LEASE_SECONDS)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    Ok(())
}

/// Gives back what the upload `id` holds. A delivered file is not touched.
pub(super) async fn release(tx: &mut HouseholdTx, link: &str, id: Uuid) -> Result<(), Problem> {
    sqlx::query(
        "DELETE FROM m_files.link_uploads \
         WHERE household_id = core.current_household() AND link_id = $1 AND id = $2 \
           AND lease_until IS NOT NULL",
    )
    .bind(link)
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    Ok(())
}

/// Turns the hold of the upload `id` into one delivered file of `size` bytes, in the
/// transaction that stores it. It fails when the upload no longer owns its hold.
pub(super) async fn deliver(
    tx: &mut HouseholdTx,
    link: &str,
    id: Uuid,
    size: i64,
    hash: &[u8],
) -> Result<(), Problem> {
    let (files, bytes, ..) = lock(tx, link).await?;
    let mut owned = sqlx::query(
        "UPDATE m_files.link_uploads SET lease_until = NULL, held = $3, content_hash = $4 \
         WHERE household_id = core.current_household() AND link_id = $1 AND id = $2 \
           AND lease_until > clock_timestamp() AND idempotency_key IS NOT NULL",
    )
    .bind(link)
    .bind(id)
    .bind(size)
    .bind(hash)
    .execute(tx.conn())
    .await
    .map_err(internal)?
    .rows_affected();
    if owned == 0 {
        owned = sqlx::query(
            "DELETE FROM m_files.link_uploads \
             WHERE household_id = core.current_household() AND link_id = $1 AND id = $2 \
               AND lease_until > clock_timestamp() AND idempotency_key IS NULL",
        )
        .bind(link)
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(internal)?
        .rows_affected();
    }
    if owned == 0 {
        return Err(lost());
    }
    if files >= MAX_FILES || bytes.saturating_add(size) > MAX_BYTES {
        return Err(full());
    }
    sqlx::query(
        "UPDATE m_files.link_budgets SET files = files + 1, bytes = bytes + $2 \
         WHERE household_id = core.current_household() AND link_id = $1",
    )
    .bind(link)
    .bind(size)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    Ok(())
}

/// Locks the link's budget row until the transaction ends, and returns the files and
/// bytes delivered, the uploads admitted this minute and the seconds until it ends.
async fn lock(tx: &mut HouseholdTx, link: &str) -> Result<(i64, i64, i32, i32), Problem> {
    sqlx::query(
        "INSERT INTO m_files.link_budgets (household_id, link_id) \
         VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
    )
    .bind(link)
    .execute(tx.conn())
    .await
    .map_err(internal)?;
    sqlx::query_as(
        "SELECT files::bigint, bytes, \
           CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_files ELSE 0 END, \
           ceil(extract(epoch FROM window_started_at + interval '1 minute' - clock_timestamp()))::int \
         FROM m_files.link_budgets \
         WHERE household_id = core.current_household() AND link_id = $1 FOR UPDATE",
    )
    .bind(link)
    .fetch_one(tx.conn())
    .await
    .map_err(internal)
}

#[expect(clippy::needless_pass_by_value, reason = "passed to map_err")]
fn internal(error: sqlx::Error) -> Problem {
    Problem::internal(&error)
}

fn full() -> Problem {
    Problem::core(CoreProblem::InsufficientStorage)
        .with_detail(FULL)
        .not_replayable()
}

/// Passes by itself: the guest tries again after `seconds`.
pub(super) fn busy(seconds: i32) -> Problem {
    Problem::core(CoreProblem::RateLimited)
        .with_header(RETRY_AFTER, seconds.max(1).into())
        .not_replayable()
}

fn lost() -> Problem {
    Problem::core(CoreProblem::Conflict).not_replayable()
}
