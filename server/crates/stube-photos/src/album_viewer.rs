//! What an album shows someone: the photos it passes on (change `photos-family-albums`,
//! design 4) and, for who added any, their own (change `photos-album-contributors`,
//! decision 3). Someone who added nothing never sees more through their own library.

use std::collections::HashSet;

use stube_sdk::{HouseholdTx, Problem};
use uuid::Uuid;

use crate::copies::Listed;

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

/// Whether `account` put anything into `album`, which is what makes their library worth
/// reading for it.
pub(crate) async fn added_to(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
) -> Result<bool, Problem> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_photos.album_items \
          WHERE album_id = $1 AND added_by = $2)",
    )
    .bind(album)
    .bind(account)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The photos others added to `album` that it passes on, as `account` sees them: without one
/// they have hidden, or whose identical copy they have.
pub(crate) async fn from_others(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
) -> Result<Vec<Uuid>, Problem> {
    let granted = granted(tx, album).await?;
    let passed = visible(tx, album, &granted).await?.ids;
    sqlx::query_scalar(
        "SELECT x.id FROM m_photos.assets x WHERE x.id = ANY($3) \
           AND EXISTS (SELECT 1 FROM m_photos.album_items i \
                        WHERE i.album_id = $1 AND i.asset_id = x.id AND i.added_by <> $2) \
           AND NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                 JOIN m_photos.assets h \
                   ON h.household_id = s.household_id AND h.id = s.asset_id \
                WHERE s.household_id = x.household_id AND s.account_id = $2 AND s.hidden \
                  AND (h.id = x.id OR h.content_blake3 = x.content_blake3))",
    )
    .bind(album)
    .bind(account)
    .bind(passed)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// What `album` shows `account`: the photos they added and still hold, then what others added
/// and the album passes on, each photo once, their own first.
pub(crate) struct Shown {
    pub(crate) ids: Vec<Uuid>,
    pub(crate) favourite: Vec<bool>,
    pub(crate) archived: Vec<bool>,
    /// How many of `ids`, from the front, are the caller's own.
    pub(crate) own: usize,
}

/// `listed` is the caller's library, which is read only for the owner and for who added
/// something.
pub(crate) async fn shown_to(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    listed: Option<&Listed>,
) -> Result<Shown, Problem> {
    let (mut ids, mut favourite, mut archived) = (Vec::new(), Vec::new(), Vec::new());
    if let Some(listed) = listed {
        let members: Vec<(Uuid, bool)> = sqlx::query_as(
            "SELECT a.id, a.state = 'failed' FROM m_photos.assets a \
             WHERE a.trashed_at IS NULL AND a.id IN ( \
               SELECT asset_id FROM m_photos.album_items WHERE album_id = $1 AND added_by = $2)",
        )
        .bind(album)
        .bind(account)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let own = listed.among(members);
        (ids, favourite, archived) = (own.ids, own.favourite, own.archived);
    }
    let own = ids.len();
    let mut others = from_others(tx, album, account).await?;
    if own > 0 && !others.is_empty() {
        let every: Vec<Uuid> = ids.iter().chain(&others).copied().collect();
        let content = crate::curation::content_of(tx, &every).await?;
        let mine: HashSet<Uuid> = ids.iter().copied().collect();
        let taken: HashSet<_> = ids.iter().filter_map(|id| content.get(id)).collect();
        others.retain(|id| {
            !mine.contains(id) && content.get(id).is_none_or(|own| !taken.contains(own))
        });
    }
    favourite.resize(own + others.len(), false);
    archived.resize(own + others.len(), false);
    ids.extend(others);
    Ok(Shown {
        ids,
        favourite,
        archived,
        own,
    })
}
