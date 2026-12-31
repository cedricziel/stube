//! The photos that were there before the photo worker: `photos.ml-kick` adds them to the
//! waiting ones, the newest first, a page at a time.

use stube_sdk::db::sqlx;
use stube_sdk::scope::HouseholdTx;
use uuid::Uuid;

use super::work::Work;

/// The photos of one page. The next one follows when fewer of the library than this wait.
const PAGE: i64 = 1000;

/// Adds the next photos of the library, until all of them were read once.
pub(super) async fn add_next(tx: &mut HouseholdTx, work: Work) -> Result<(), sqlx::Error> {
    let after: Option<Option<Uuid>> = sqlx::query_scalar(work.sql(
        "SELECT library_after FROM {households} \
         WHERE household_id = $1 AND library_read_at IS NULL",
    ))
    .bind(tx.household())
    .fetch_optional(tx.conn())
    .await?;
    let Some(after) = after else {
        return Ok(());
    };
    // One that failed and is tried again later does not wait. One that is being read does.
    let waiting: i64 = sqlx::query_scalar(work.sql(
        "SELECT count(*) FROM (SELECT FROM {photos} \
           WHERE household_id = $1 AND from_library AND needed \
             AND next_attempt_at <= now() LIMIT $2) waiting",
    ))
    .bind(tx.household())
    .bind(PAGE)
    .fetch_one(tx.conn())
    .await?;
    if waiting >= PAGE {
        return Ok(());
    }
    let (added, last) = add_page(tx, work, after).await?;
    if added == 0 && after.is_none() && waiting == 0 {
        sqlx::query(work.sql(
            "UPDATE {households} SET library_read_at = now(), updated_at = now() \
             WHERE household_id = $1",
        ))
        .bind(tx.household())
        .execute(tx.conn())
        .await?;
        return Ok(());
    }
    // After the last page the search starts at the newest photo again. A photo that became
    // ready behind the cursor while the search was still off is found then.
    let next = if added == PAGE { last } else { None };
    if next != after {
        sqlx::query(work.sql(
            "UPDATE {households} SET library_after = $2, updated_at = now() \
             WHERE household_id = $1",
        ))
        .bind(tx.household())
        .bind(next)
        .execute(tx.conn())
        .await?;
    }
    Ok(())
}

/// Adds the newest photos before `after` that have no row. Returns how many, and the oldest.
///
/// One in the trash is added too, because its restore tells nobody. A photo that is being
/// deleted is left out instead of waited for. The times keep the order within the page.
async fn add_page(
    tx: &mut HouseholdTx,
    work: Work,
    after: Option<Uuid>,
) -> Result<(i64, Option<Uuid>), sqlx::Error> {
    sqlx::query_as(work.sql(
        "WITH page AS MATERIALIZED ( \
           SELECT a.id, a.revision FROM m_photos.assets a \
           WHERE a.household_id = $1 AND a.kind = 'photo' AND a.state = 'ready' \
             AND ($2::uuid IS NULL OR a.id < $2) \
             AND NOT EXISTS (SELECT FROM {photos} s \
                             WHERE s.household_id = a.household_id AND s.asset_id = a.id) \
           ORDER BY a.id DESC LIMIT $3 FOR KEY SHARE OF a SKIP LOCKED \
         ), added AS ( \
           INSERT INTO {photos} \
             (household_id, asset_id, asset_revision, from_library, next_attempt_at) \
           SELECT $1, id, revision, true, \
             now() + interval '1 ms' * (row_number() OVER (ORDER BY id DESC) - $3) \
           FROM page ON CONFLICT DO NOTHING \
         ) \
         SELECT count(*), (array_agg(id ORDER BY id))[1] FROM page",
    ))
    .bind(tx.household())
    .bind(after)
    .bind(PAGE)
    .fetch_one(tx.conn())
    .await
}

/// Lets photos be read again that had no preview, once they are ready and out of the trash.
pub(super) async fn wake_restored(tx: &mut HouseholdTx, work: Work) -> Result<(), sqlx::Error> {
    sqlx::query(work.sql(
        "UPDATE {photos} s SET next_attempt_at = now(), last_error = NULL \
         FROM m_photos.assets a \
         WHERE s.household_id = $1 AND s.needed AND s.next_attempt_at = 'infinity' \
           AND a.household_id = s.household_id AND a.id = s.asset_id \
           AND a.state = 'ready' AND a.trashed_at IS NULL",
    ))
    .bind(tx.household())
    .execute(tx.conn())
    .await?;
    Ok(())
}
