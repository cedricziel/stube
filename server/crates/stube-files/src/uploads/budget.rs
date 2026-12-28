//! What one upload request link may take. A guest has no account, so no account quota
//! bounds it, and the household's is unlimited by default.

use http::header::RETRY_AFTER;
use stube_sdk::{CoreProblem, HouseholdTx, Principal, Problem};

use super::not_found;

const MAX_FILES: i32 = 500;
const MAX_BYTES: i64 = 500 * 1024 * 1024;
const MAX_PER_MINUTE: i32 = 60;

/// Says nothing about how much the link took or may take.
const FULL: &str =
    "This request can't take any more files. Ask the person who sent it for a new link.";

/// Whether the guest's link can take `size` more bytes now. It holds nothing: [`take`]
/// decides.
pub(super) async fn room(
    tx: &mut HouseholdTx,
    guest: &Principal,
    size: i64,
) -> Result<(), Problem> {
    check(tx, link(guest)?, size).await
}

/// Counts one file of `size` bytes against the guest's link, in the transaction that
/// stores it. The link's row stays locked until it ends, so uploads at the same time
/// cannot pass the budget together.
pub(super) async fn take(
    tx: &mut HouseholdTx,
    guest: &Principal,
    size: i64,
) -> Result<(), Problem> {
    let link = link(guest)?;
    sqlx::query(
        "INSERT INTO m_files.link_budgets (household_id, link_id) \
         VALUES (core.current_household(), $1) ON CONFLICT DO NOTHING",
    )
    .bind(&link)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    sqlx::query(
        "SELECT 1 FROM m_files.link_budgets \
         WHERE household_id = core.current_household() AND link_id = $1 FOR UPDATE",
    )
    .bind(&link)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    check(tx, link.clone(), size).await?;
    sqlx::query(
        "UPDATE m_files.link_budgets SET files = files + 1, bytes = bytes + $2, \
           window_started_at = CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_started_at ELSE clock_timestamp() END, \
           window_files = CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_files + 1 ELSE 1 END \
         WHERE household_id = core.current_household() AND link_id = $1",
    )
    .bind(&link)
    .bind(size)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(())
}

fn link(guest: &Principal) -> Result<String, Problem> {
    guest
        .link_id()
        .map(ToString::to_string)
        .ok_or_else(not_found)
}

async fn check(tx: &mut HouseholdTx, link: String, size: i64) -> Result<(), Problem> {
    let row: Option<(i32, i64, i32, i32)> = sqlx::query_as(
        "SELECT files, bytes, \
           CASE WHEN window_started_at > clock_timestamp() - interval '1 minute' \
             THEN window_files ELSE 0 END, \
           ceil(extract(epoch FROM window_started_at + interval '1 minute' - clock_timestamp()))::int \
         FROM m_files.link_budgets \
         WHERE household_id = core.current_household() AND link_id = $1",
    )
    .bind(link)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let (files, bytes, this_minute, wait) = row.unwrap_or_default();
    // Both refusals pass: a retry with the same key must run again.
    if files >= MAX_FILES || bytes.saturating_add(size) > MAX_BYTES {
        return Err(Problem::core(CoreProblem::InsufficientStorage)
            .with_detail(FULL)
            .not_replayable());
    }
    if this_minute >= MAX_PER_MINUTE {
        return Err(Problem::core(CoreProblem::RateLimited)
            .with_header(RETRY_AFTER, wait.max(1).into())
            .not_replayable());
    }
    Ok(())
}
