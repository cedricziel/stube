//! When each person last looked at an album (change `photos-album-new-markers`). Only the
//! person themselves is ever told.

use std::collections::{BTreeSet, HashMap};

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::notify::SubjectRead;
use stube_sdk::scope::TxScope;
use stube_sdk::{AccountId, Authz, GlobalId, HouseholdTx, ModuleCtx, Principal, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::album_items::readable_album;

/// The most new photos counted: clients show it as "99+".
const COUNT_CAP: i64 = 100;

/// Records that the caller saw `album` as it was at `through`, and reads their notices about
/// it. The visit never moves back, and never past now.
pub(crate) async fn mark_seen(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    through: OffsetDateTime,
) -> Result<(), Problem> {
    let readable = readable_album(ctx, tx, principal, album, false).await?;
    sqlx::query(
        "INSERT INTO m_photos.album_visits (household_id, account_id, album_id, looked_at) \
         VALUES (core.current_household(), $1, $2, LEAST($3, now())) \
         ON CONFLICT (household_id, account_id, album_id) \
         DO UPDATE SET looked_at = GREATEST(album_visits.looked_at, excluded.looked_at)",
    )
    .bind(readable.account)
    .bind(album)
    .bind(through)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let visitor = AccountId::from_uuid(readable.account).map_err(|e| Problem::internal(&e))?;
    let subject = GlobalId::from_parts(crate::MODULE_ID, "album", album)
        .map_err(|error| Problem::internal(&error))?;
    ctx.notify()
        .map_err(|error| Problem::internal(&error))?
        .mark_subject_read(tx, SubjectRead::new(visitor, subject))
        .await?;
    Ok(())
}

/// [`mark_seen`] in its own household transaction.
pub(crate) async fn mark_seen_in_own_tx(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    album: Uuid,
    through: OffsetDateTime,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    mark_seen(ctx, &mut tx, principal, album, through).await?;
    tx.commit().await?;
    Ok(())
}

/// When `account` last looked at each of `albums` they ever did.
pub(crate) async fn visits(
    tx: &mut HouseholdTx,
    account: Uuid,
    albums: &[Uuid],
) -> Result<HashMap<Uuid, OffsetDateTime>, Problem> {
    let rows: Vec<(Uuid, OffsetDateTime)> = sqlx::query_as(
        "SELECT album_id, looked_at FROM m_photos.album_visits \
         WHERE account_id = $1 AND album_id = ANY($2)",
    )
    .bind(account)
    .bind(albums)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(rows.into_iter().collect())
}

/// Keeps when `album` first passed `assets` on, which is when others can first see them: a
/// photo seen then stays seen, also when its grant is removed and written again.
pub(crate) async fn first_shown(
    tx: &mut HouseholdTx,
    album: Uuid,
    assets: &[Uuid],
) -> Result<(), Problem> {
    // Not `now()`: the check's transaction may have started before somebody looked.
    sqlx::query(
        "UPDATE m_photos.album_items i SET first_shown_at = COALESCE( \
           (SELECT min(o.first_shown_at) FROM m_photos.album_items o \
             WHERE o.album_id = i.album_id AND o.asset_id = i.asset_id), clock_timestamp()) \
         WHERE i.album_id = $1 AND i.asset_id = ANY($2) AND i.first_shown_at IS NULL",
    )
    .bind(album)
    .bind(assets)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Those of `among`, photos `album` shows `account`, that are new to them: somebody else added
/// them and the album first passed them on after `since` (ever, when `None`). A photo the account
/// added or hid is not new to them. At most `limit` of them. The album list's count and an
/// album's item marks both come from here, so they cannot differ.
pub(crate) async fn new_among(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    since: Option<OffsetDateTime>,
    among: &[Uuid],
    limit: i64,
) -> Result<Vec<Uuid>, Problem> {
    sqlx::query_scalar(
        "SELECT DISTINCT i.asset_id FROM m_photos.album_items i \
           WHERE i.album_id = $1 AND i.added_by <> $2 AND i.asset_id = ANY($4) \
             AND i.first_shown_at IS NOT NULL \
             AND ($3::timestamptz IS NULL OR i.first_shown_at > $3) \
             AND NOT EXISTS (SELECT 1 FROM m_photos.album_items mine \
                   WHERE mine.album_id = i.album_id AND mine.asset_id = i.asset_id \
                     AND mine.added_by = $2) \
             AND NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                   WHERE s.household_id = i.household_id AND s.account_id = $2 \
                     AND s.asset_id = i.asset_id AND s.hidden) \
           LIMIT $5",
    )
    .bind(album)
    .bind(account)
    .bind(since)
    .bind(among)
    .bind(limit)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The number of [`new_among`], counted up to [`COUNT_CAP`].
pub(crate) async fn added_since(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    since: Option<OffsetDateTime>,
    shown: &[Uuid],
) -> Result<i64, Problem> {
    let new = new_among(tx, album, account, since, shown, COUNT_CAP).await?;
    i64::try_from(new.len()).map_err(|error| Problem::internal(&error))
}

/// Forgets the visits of who can no longer view `album`, so that a later share is new to them.
pub(crate) async fn prune(
    tx: &mut HouseholdTx,
    authz: &dyn Authz,
    album: Uuid,
    owner: Uuid,
) -> Result<(), Problem> {
    let visitors: Vec<Uuid> =
        sqlx::query_scalar("SELECT account_id FROM m_photos.album_visits WHERE album_id = $1")
            .bind(album)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    if visitors.iter().all(|visitor| *visitor == owner) {
        return Ok(());
    }
    let object = ObjectRef::new("photos/album", album);
    let viewers: BTreeSet<Uuid> = authz
        .list_subjects(tx, &object, "view")
        .await?
        .into_iter()
        .filter(|subject| subject.type_name == "core/account")
        .map(|subject| subject.id)
        .collect();
    let gone: Vec<Uuid> = visitors
        .into_iter()
        .filter(|visitor| *visitor != owner && !viewers.contains(visitor))
        .collect();
    sqlx::query("DELETE FROM m_photos.album_visits WHERE album_id = $1 AND account_id = ANY($2)")
        .bind(album)
        .bind(gone)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::album_notices::tests::World;

    /// Bob opens the album; who had notices about what marked read.
    async fn visit(world: &World) -> Vec<(Uuid, GlobalId)> {
        let ctx = world.context.get().unwrap();
        let scope = TxScope::from_principal(&world.bob).unwrap();
        mark_seen_in_own_tx(
            ctx,
            &scope,
            &world.bob,
            world.album,
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
        let reads = world.inbox.1.lock().unwrap();
        reads
            .iter()
            .map(|read| (read.recipient.uuid(), read.subject.clone()))
            .collect()
    }

    #[tokio::test]
    async fn a_recorded_visit_reads_the_notices() {
        let world = World::new().await;
        let album = GlobalId::from_parts("photos", "album", world.album).unwrap();

        let reads = visit(&world).await;

        assert_eq!(reads, [(world.bob.account_id().unwrap().uuid(), album)]);
    }

    #[tokio::test]
    async fn another_members_notice_stays_unread() {
        let world = World::new().await;
        let visitor = world.bob.account_id().unwrap().uuid();

        let reads = visit(&world).await;

        assert!(reads.iter().all(|(recipient, _)| *recipient == visitor));
    }
}
