//! A copy that leaves hands its flags and album places on (change `photos-identical-once`,
//! design 5). Changes reach the copies that exist when they are made, so without this a
//! later backup would lose them with the old files.
//!
//! [`hand_over`] runs in the transaction that trashes, deletes or rewrites a copy. It only
//! adds, to live assets of the same space with the same content, and writes no
//! authorization tuple.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::{ChangeKind, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

use crate::album_items::ALBUM_UPDATED;
use crate::albums::{COLLECTION, asset_id, global_id};

/// Gives the flags and album places of each of `leaving` to its twins.
pub(crate) async fn hand_over(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    leaving: &[Uuid],
) -> Result<(), Problem> {
    // The lateral join with `OFFSET 0` keeps the lookup by content hash whatever the
    // planner believes about the table.
    let twins: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT l.id, twin.id FROM m_photos.assets l CROSS JOIN LATERAL ( \
           SELECT t.id FROM m_photos.assets t \
            WHERE t.household_id = l.household_id AND t.content_blake3 = l.content_blake3 \
              AND t.space_id = l.space_id AND t.trashed_at IS NULL AND t.id <> l.id OFFSET 0) twin \
         WHERE l.household_id = $1 AND l.id = ANY($2) ORDER BY twin.id, l.id",
    )
    .bind(tx.household())
    .bind(leaving)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if twins.is_empty() {
        return Ok(());
    }
    let (from, to): (Vec<Uuid>, Vec<Uuid>) = twins.into_iter().unzip();
    flags(tx, &from, &to).await?;
    places(ctx, tx, &from, &to).await
}

/// ORs each account's flags on `from[n]` into its flags on `to[n]`.
async fn flags(tx: &mut HouseholdTx, from: &[Uuid], to: &[Uuid]) -> Result<(), Problem> {
    sqlx::query(
        "INSERT INTO m_photos.asset_account_state AS s \
           (household_id, asset_id, account_id, favourite, archived, hidden) \
         SELECT $1, twins.target, l.account_id, bool_or(l.favourite), bool_or(l.archived), \
                bool_or(l.hidden) \
           FROM unnest($2::uuid[], $3::uuid[]) AS twins(leaving, target) \
           JOIN m_photos.asset_account_state l \
             ON l.household_id = $1 AND l.asset_id = twins.leaving \
          WHERE l.favourite OR l.archived OR l.hidden \
          GROUP BY twins.target, l.account_id \
          ORDER BY twins.target, l.account_id \
         ON CONFLICT (household_id, asset_id, account_id) DO UPDATE \
         SET favourite = s.favourite OR EXCLUDED.favourite, \
             archived = s.archived OR EXCLUDED.archived, \
             hidden = s.hidden OR EXCLUDED.hidden, \
             version = s.version + 1, updated_at = now() \
         WHERE (EXCLUDED.favourite AND NOT s.favourite) OR (EXCLUDED.archived AND NOT s.archived) \
            OR (EXCLUDED.hidden AND NOT s.hidden)",
    )
    .bind(tx.household())
    .bind(from)
    .bind(to)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Puts `to[n]` where `from[n]` is in an album, if the album's owner could add it: they hold
/// it in their library. The new item keeps the old one's time, so the album keeps its order,
/// and a cover moves with its photo.
async fn places(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    from: &[Uuid],
    to: &[Uuid],
) -> Result<(), Problem> {
    let wanted: Vec<(Uuid, Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT al.id, al.owner_account, twins.leaving, twins.target \
           FROM unnest($1::uuid[], $2::uuid[]) AS twins(leaving, target) \
           JOIN album_items i ON i.asset_id = twins.leaving \
           JOIN albums al ON al.household_id = i.household_id AND al.id = i.album_id \
          ORDER BY al.id, twins.target, twins.leaving",
    )
    .bind(from)
    .bind(to)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut holders: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    let mut added: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for (album, owner, leaving, target) in wanted {
        if let Entry::Vacant(slot) = holders.entry(target) {
            let object = ObjectRef::new("photos/asset", target);
            let subjects = ctx.authz()?.list_subjects(tx, &object, "library").await?;
            let accounts = subjects
                .into_iter()
                .map(|subject| subject.object())
                .filter(|object| object.type_name == "core/account")
                .map(|object| object.id)
                .collect();
            slot.insert(accounts);
        }
        if !holders[&target].contains(&owner) {
            continue;
        }
        let inserted = sqlx::query(
            "INSERT INTO album_items (household_id, album_id, asset_id, added_by, added_at) \
             SELECT household_id, album_id, $3, added_by, added_at FROM album_items \
              WHERE album_id = $1 AND asset_id = $2 \
             ON CONFLICT (household_id, album_id, asset_id) DO NOTHING",
        )
        .bind(album)
        .bind(leaving)
        .bind(target)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        sqlx::query("UPDATE albums SET cover_asset_id = $3 WHERE id = $1 AND cover_asset_id = $2")
            .bind(album)
            .bind(leaving)
            .bind(target)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        if inserted.rows_affected() > 0 {
            added.entry(album).or_default().push(target);
        }
    }
    for (album, assets) in added {
        announce(ctx, tx, album, &assets).await?;
    }
    Ok(())
}

/// Moves the album's revision and tells the owner's clients to read it again. Nobody did
/// anything to the album, so there is no activity and it keeps its place in the list.
async fn announce(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    assets: &[Uuid],
) -> Result<(), Problem> {
    let revision: i64 = sqlx::query_scalar(
        "UPDATE albums SET revision = revision + 1 WHERE id = $1 RETURNING revision",
    )
    .bind(album)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let assets = assets
        .iter()
        .map(|asset| asset_id(*asset))
        .collect::<Result<Vec<_>, _>>()?;
    let data = serde_json::json!({
        "revision": revision,
        "change": "assets-added",
        "assets": assets,
    });
    let global = global_id(album)?;
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(
            tx,
            NewEvent::new(ALBUM_UPDATED, global.clone(), data.to_string())
                .subject_version(revision),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &[(global, ChangeKind::Updated)])
        .await
}
