//! Which asset an XMP sidecar belongs to (photos design D3, "Sidecar ownership").
//!
//! Ownership is a pure function of the photos and sidecars a folder holds now, so every
//! arrival order ends in the same pairing:
//!
//! 1. Only photos own sidecars. A video never does.
//! 2. A photo whose file name plus `.xmp` equals the sidecar's name (ignoring case) beats
//!    every photo that only shares the sidecar's stem.
//! 3. Within a tier the lowest lower-cased file name wins, then the lowest file name in
//!    byte order, then the lowest asset id. The id only decides between rows that cannot
//!    exist side by side in one Files folder.

use std::collections::BTreeSet;

use stube_sdk::HouseholdTx;
use stube_sdk::db::sqlx;
use uuid::Uuid;

/// A sidecar's previous and new owner, for each sidecar whose owner changed.
pub(super) type Moves = Vec<(Option<Uuid>, Option<Uuid>)>;

/// At most this many look-alike assets are re-extracted for one recovered sidecar.
const RECOVERY_LOOKALIKES: i64 = 64;

/// Recomputes the owner of these sidecars and stores every change.
const ASSIGN_OWNERS: &str = "\
WITH wanted AS ( \
  SELECT s.file_id, s.asset_id AS previous, ( \
    SELECT a.id FROM m_photos.assets AS a \
    WHERE a.household_id = s.household_id AND a.folder_path = s.folder_path \
      AND a.kind = 'photo' \
      AND (lower(a.file_name || '.xmp') = lower(s.full_name) \
           OR lower(regexp_replace(a.file_name, '\\.[^.]*$', '')) = lower(s.stem)) \
    ORDER BY (lower(a.file_name || '.xmp') = lower(s.full_name)) DESC, \
             lower(a.file_name), a.file_name COLLATE \"C\", a.id \
    LIMIT 1) AS owner \
  FROM m_photos.sidecar_files AS s \
  WHERE s.household_id = $1 \
    AND (s.file_id = $2 \
         OR (s.folder_path = $3 \
             AND (lower(s.full_name) = lower($4::text) OR lower(s.stem) = lower($5::text)))) \
) \
UPDATE m_photos.sidecar_files AS s SET asset_id = wanted.owner \
FROM wanted \
WHERE s.household_id = $1 AND s.file_id = wanted.file_id \
  AND s.asset_id IS DISTINCT FROM wanted.owner \
RETURNING wanted.previous, wanted.owner";

/// Assets a sidecar could belong to under either name rule, whatever their kind.
const LOOKALIKES: &str = "\
SELECT id FROM m_photos.assets \
WHERE household_id = $1 AND folder_path = $2 AND trashed_at IS NULL \
  AND (lower(file_name || '.xmp') = lower($3::text) \
       OR lower(regexp_replace(file_name, '\\.[^.]*$', '')) = lower($4::text)) \
ORDER BY id LIMIT $5";

/// The sidecars whose owner is recomputed.
#[derive(Debug, Clone, Copy)]
pub(super) enum Scope<'a> {
    /// One sidecar file.
    Sidecar(Uuid),
    /// The sidecars of `folder` that name `file_name` or share its `stem`: the ones a
    /// photo that just arrived could own.
    Media {
        folder: &'a str,
        file_name: &'a str,
        stem: &'a str,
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
    let (file, folder, full_name, stem) = match scope {
        Scope::Sidecar(file) => (Some(file), None, None, None),
        Scope::Media {
            folder,
            file_name,
            stem,
        } => (
            None,
            Some(folder),
            Some(format!("{file_name}.xmp")),
            Some(stem),
        ),
    };
    sqlx::query_as(ASSIGN_OWNERS)
        .bind(tx.household())
        .bind(file)
        .bind(folder)
        .bind(full_name)
        .bind(stem)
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
/// A row is settled once: the revision mark makes a second call return nothing. The
/// work is bounded by `RECOVERY_LOOKALIKES` and stays inside the caller's household.
pub(super) async fn recover(
    tx: &mut HouseholdTx,
    file: Uuid,
) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    lock_pairing(tx).await?;
    let marked: Option<(String, String, String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE m_photos.sidecar_files SET pairing_revision = 1 \
         WHERE household_id = $1 AND file_id = $2 AND pairing_revision < 1 \
         RETURNING folder_path, full_name, stem, asset_id",
    )
    .bind(tx.household())
    .bind(file)
    .fetch_optional(tx.conn())
    .await?;
    let Some((folder, full_name, stem, previous)) = marked else {
        return Ok(BTreeSet::new());
    };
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
        .fetch_all(tx.conn())
        .await?;
    stale.extend(lookalikes);
    Ok(stale)
}
