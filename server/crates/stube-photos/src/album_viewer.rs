//! An album as someone it is shared with sees it (change `photos-family-albums`, design 4):
//! exactly the photos the owner passes on, never more through the viewer's own library.

use stube_sdk::{HouseholdTx, Problem};
use uuid::Uuid;

/// What a shared album shows of some granted photos.
#[derive(Debug, Default)]
pub(crate) struct Visible {
    /// The photos it lists, the chosen cover first and then the newest.
    pub(crate) ids: Vec<Uuid>,
}

impl Visible {
    pub(crate) fn count(&self) -> i64 {
        i64::try_from(self.ids.len()).unwrap_or(i64::MAX)
    }

    pub(crate) fn cover(&self) -> Option<Uuid> {
        self.ids.first().copied()
    }
}

/// The photos of `album` that carry an `in_album` grant, clips of Live Photos included.
pub(crate) async fn granted(tx: &mut HouseholdTx, album: Uuid) -> Result<Vec<Uuid>, Problem> {
    sqlx::query_scalar("SELECT asset_id FROM m_photos.album_grants WHERE album_id = $1")
        .bind(album)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))
}

/// What `album` lists of the `granted` photos: its live items, without a clip its granted
/// still withholds.
pub(crate) async fn visible(
    tx: &mut HouseholdTx,
    album: Uuid,
    granted: &[Uuid],
) -> Result<Visible, Problem> {
    let ids = sqlx::query_scalar(concat!(
        "SELECT a.id FROM (SELECT DISTINCT household_id, album_id, asset_id \
                            FROM m_photos.album_items WHERE album_id = $1) i \
         JOIN m_photos.albums al ON al.household_id = i.household_id AND al.id = i.album_id \
         JOIN m_photos.assets a ON a.household_id = i.household_id AND a.id = i.asset_id \
         WHERE a.id = ANY($2) AND a.trashed_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM m_photos.assets still \
                 WHERE still.household_id = a.household_id AND still.id = a.motion_of \
                   AND still.id = ANY($2) AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("a", "still"),
        ") \
         ORDER BY COALESCE(a.id = al.cover_asset_id, false) DESC, a.taken_local DESC, a.id DESC"
    ))
    .bind(album)
    .bind(granted)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(Visible { ids })
}
