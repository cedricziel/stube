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

/// Stores the deterministic owner of every sidecar in `scope` and returns the changes.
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
