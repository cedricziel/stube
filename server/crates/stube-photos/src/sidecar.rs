//! Which asset an XMP sidecar belongs to (photos design D3, "Sidecar ownership").
//!
//! Ownership is a pure function of the photos and sidecars a folder holds now, so every
//! arrival order ends in the same pairing:
//!
//! 1. Only photos own sidecars. A video never does.
//! 2. A photo whose file name plus `.xmp` equals the sidecar's name (ignoring case) beats
//!    every photo that only shares the sidecar's stem.
//! 3. A sidecar from an upload link belongs only to a photo from the same link. For any other
//!    sidecar a photo that came through no link goes before both rules, so a photo from a
//!    link never takes the sidecar of another photo.
//! 4. Within a tier the lowest lower-cased file name wins, then the lowest file name in
//!    byte order, then the lowest asset id. The id only decides between rows that cannot
//!    exist side by side in one Files folder.
//!
//! Pairing is additionally scoped to the asset's and sidecar's Files space: a sidecar
//! from space A never pairs with a photo from space B, even when their folder paths match.
//! A `NULL` `space_id` (unknown legacy scope) is fail-closed: neither side of the pair can
//! have an unknown scope.

use std::collections::BTreeSet;

use stube_sdk::HouseholdTx;
use stube_sdk::db::sqlx;
use uuid::Uuid;

/// A sidecar's previous and new owner, for each sidecar whose owner changed.
pub(super) type Moves = Vec<(Option<Uuid>, Option<Uuid>)>;

/// At most this many look-alike assets are re-extracted for one recovered sidecar.
const RECOVERY_LOOKALIKES: i64 = 64;

/// Recomputes the owner of these sidecars and stores every change.
///
/// `$1` `household_id`  `$2` sidecar `file_id` (Sidecar scope; `NULL` for Media scope)
/// `$3` `folder_path`   `$4` `full_name`        `$5` `stem` (Media scope; all `NULL` for Sidecar scope)
/// `$6` `space_id`      (Media scope: `Some(uuid)`; Sidecar scope: `None`)
///
/// Fail-closed: a `NULL` `space_id` on either the sidecar or the candidate asset prevents
/// pairing (`s.space_id IS NOT NULL` guard on the inner subquery, and the Media-scope
/// outer-WHERE `s.space_id = $6::uuid` restricts the sidecar set to one space).
const ASSIGN_OWNERS: &str = "\
WITH wanted AS ( \
  SELECT s.file_id, s.asset_id AS previous, ( \
    SELECT a.id FROM m_photos.assets AS a \
    WHERE a.household_id = s.household_id AND a.folder_path = s.folder_path \
      AND a.kind = 'photo' \
      AND a.space_id = s.space_id AND s.space_id IS NOT NULL \
      AND (s.link_id IS NULL OR s.link_id = a.link_id) \
      AND (lower(a.file_name || '.xmp') = lower(s.full_name) \
           OR lower(regexp_replace(a.file_name, '\\.[^.]*$', '')) = lower(s.stem)) \
    ORDER BY (a.link_id IS NOT DISTINCT FROM s.link_id) DESC, \
             (lower(a.file_name || '.xmp') = lower(s.full_name)) DESC, \
             lower(a.file_name), a.file_name COLLATE \"C\", a.id \
    LIMIT 1) AS owner \
  FROM m_photos.sidecar_files AS s \
  WHERE s.household_id = $1 \
    AND (s.file_id = $2 \
         OR (s.folder_path = $3 \
             AND (lower(s.full_name) = lower($4::text) OR lower(s.stem) = lower($5::text)) \
             AND s.space_id = $6::uuid)) \
) \
UPDATE m_photos.sidecar_files AS s SET asset_id = wanted.owner \
FROM wanted \
WHERE s.household_id = $1 AND s.file_id = wanted.file_id \
  AND s.asset_id IS DISTINCT FROM wanted.owner \
RETURNING wanted.previous, wanted.owner";

/// Assets a sidecar could belong to under either name rule, whatever their kind.
///
/// `$1` `household_id`  `$2` `folder_path`  `$3` `full_name`  `$4` `stem`  `$5` limit  `$6` `space_id`
const LOOKALIKES: &str = "\
SELECT id FROM m_photos.assets \
WHERE household_id = $1 AND folder_path = $2 AND trashed_at IS NULL \
  AND space_id = $6::uuid AND space_id IS NOT NULL \
  AND (lower(file_name || '.xmp') = lower($3::text) \
       OR lower(regexp_replace(file_name, '\\.[^.]*$', '')) = lower($4::text)) \
ORDER BY id LIMIT $5";

/// The sidecars whose owner is recomputed.
#[derive(Debug, Clone, Copy)]
pub(super) enum Scope<'a> {
    /// One sidecar file.
    Sidecar(Uuid),
    /// The sidecars of `folder` that name `file_name` or share its `stem`: the ones a
    /// photo that just arrived could own. Only sidecars in `space_id` are considered.
    Media {
        folder: &'a str,
        file_name: &'a str,
        stem: &'a str,
        space_id: Uuid,
    },
}

/// Serializes every transaction of one household that pairs or deletes, until it ends.
///
/// The owner is computed from the rows a statement can see, so two transactions that each
/// miss the other's uncommitted photo or sidecar would leave a non-preferred owner. Take
/// this lock before the transaction's first write to `m_photos.assets` or
/// `m_photos.sidecar_files`, so no transaction waits for it while holding a row the lock
/// holder needs. The lock is per household because a sidecar's upsert can change its
/// folder.
pub(super) async fn lock_pairing(tx: &mut HouseholdTx) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!(
            "stube/photos/sidecar-pairing/{}",
            tx.household().uuid()
        ))
        .execute(tx.conn())
        .await?;
    Ok(())
}

/// Stores the deterministic owner of every sidecar in `scope` and returns the changes.
///
/// The caller must hold [`lock_pairing`].
pub(super) async fn assign_owners(
    tx: &mut HouseholdTx,
    scope: Scope<'_>,
) -> Result<Moves, sqlx::Error> {
    let (file, folder, full_name, stem, space_id) = match scope {
        Scope::Sidecar(file) => (Some(file), None::<&str>, None::<String>, None::<&str>, None),
        Scope::Media {
            folder,
            file_name,
            stem,
            space_id,
        } => (
            None,
            Some(folder),
            Some(format!("{file_name}.xmp")),
            Some(stem),
            Some(space_id),
        ),
    };
    sqlx::query_as(ASSIGN_OWNERS)
        .bind(tx.household())
        .bind(file)
        .bind(folder)
        .bind(full_name)
        .bind(stem)
        .bind(space_id)
        .fetch_all(tx.conn())
        .await
}

/// Every asset a change gained or lost.
pub(super) fn touched(moves: &[(Option<Uuid>, Option<Uuid>)]) -> BTreeSet<Uuid> {
    moves
        .iter()
        .flat_map(|(previous, owner)| [*previous, *owner])
        .flatten()
        .collect()
}

/// Settles one sidecar row that an older pairing rule wrote and returns the assets to
/// re-extract: the owner, even when it did not change, because it may have picked its
/// metadata before the full file name took priority; the previous owner when the owner
/// changed; and every look-alike, because it may have imported this sidecar before it
/// lost it.
///
/// Two-phase design:
/// 1. Hydrate `space_id` on the row (from the authoritative snapshot event).
/// 2. Only settle (`pairing_revision` 0 → 1) when at least one scoped candidate photo
///    exists. This prevents settling before `space_id` is known on the asset side,
///    which would otherwise silently leave the sidecar unowned even after the photo is
///    later hydrated.
///
/// A row is settled once: the revision mark makes a second call find nothing to settle.
/// Deferral (no candidate found) leaves `pairing_revision = 0` so the next snapshot
/// delivery retries. The work is bounded by `RECOVERY_LOOKALIKES` per sidecar.
pub(super) async fn recover(
    tx: &mut HouseholdTx,
    file: Uuid,
    space_id: Uuid,
) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    lock_pairing(tx).await?;
    // Phase 1: hydrate space_id.  Also handles sidecars that old code settled
    // (pairing_revision = 1) before migration 0004 added the space_id column; those rows
    // have pairing_revision = 1 AND space_id IS NULL and need re-pairing.
    let marked: Option<(String, String, String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE m_photos.sidecar_files SET space_id = $3 \
         WHERE household_id = $1 AND file_id = $2 \
           AND (pairing_revision < 1 OR (pairing_revision = 1 AND space_id IS NULL)) \
         RETURNING folder_path, full_name, stem, asset_id",
    )
    .bind(tx.household())
    .bind(file)
    .bind(space_id)
    .fetch_optional(tx.conn())
    .await?;
    let Some((folder, full_name, stem, previous)) = marked else {
        return Ok(BTreeSet::new());
    };
    // Phase 2: defer settlement until a scoped candidate photo exists.
    let has_candidate: bool = sqlx::query_scalar(
        "SELECT EXISTS ( \
           SELECT 1 FROM m_photos.assets \
           WHERE household_id = $1 AND folder_path = $2 AND space_id = $3 \
             AND kind = 'photo' AND trashed_at IS NULL \
             AND (lower(file_name || '.xmp') = lower($4::text) \
                  OR lower(regexp_replace(file_name, '\\.[^.]*$', '')) = lower($5::text)) \
         )",
    )
    .bind(tx.household())
    .bind(&folder)
    .bind(space_id)
    .bind(&full_name)
    .bind(&stem)
    .fetch_one(tx.conn())
    .await?;
    if !has_candidate {
        // No scoped replacement exists yet.  If this sidecar was previously attributed to a
        // cross-space asset, detach it now so the previous owner re-extracts without the
        // contaminating sidecar.  Deferral (previous == None) leaves pairing_revision = 0 so the
        // next snapshot delivery retries once a matching photo arrives.
        if let Some(prev) = previous {
            sqlx::query(
                "UPDATE m_photos.sidecar_files SET pairing_revision = 1 \
                 WHERE household_id = $1 AND file_id = $2 AND pairing_revision < 1",
            )
            .bind(tx.household())
            .bind(file)
            .execute(tx.conn())
            .await?;
            assign_owners(tx, Scope::Sidecar(file)).await?;
            let mut stale = BTreeSet::new();
            stale.insert(prev);
            return Ok(stale);
        }
        return Ok(BTreeSet::new());
    }
    // Phase 3: settle, recompute owner, collect stale assets.
    sqlx::query(
        "UPDATE m_photos.sidecar_files SET pairing_revision = 1 \
         WHERE household_id = $1 AND file_id = $2 AND pairing_revision < 1",
    )
    .bind(tx.household())
    .bind(file)
    .execute(tx.conn())
    .await?;
    let moves = assign_owners(tx, Scope::Sidecar(file)).await?;
    let owner = moves.first().map_or(previous, |(_, owner)| *owner);
    let mut stale = touched(&moves);
    stale.extend(owner);
    let lookalikes: Vec<Uuid> = sqlx::query_scalar(LOOKALIKES)
        .bind(tx.household())
        .bind(&folder)
        .bind(&full_name)
        .bind(&stem)
        .bind(RECOVERY_LOOKALIKES)
        .bind(space_id)
        .fetch_all(tx.conn())
        .await?;
    stale.extend(lookalikes);
    Ok(stale)
}
