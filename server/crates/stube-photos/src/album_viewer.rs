//! What an album shows someone: the photos it passes on (change `photos-family-albums`,
//! design 4) and, for who added any, their own (change `photos-album-contributors`,
//! decision 3). Someone who added nothing never sees more through their own library.

use std::collections::{HashMap, HashSet};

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
    Ok(added_among(tx, &[album], account).await?.contains(&album))
}

/// Those of `albums` that `account` put anything into.
pub(crate) async fn added_among(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    account: Uuid,
) -> Result<HashSet<Uuid>, Problem> {
    let added: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT album_id FROM m_photos.album_items \
          WHERE album_id = ANY($1) AND added_by = $2",
    )
    .bind(albums)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(added.into_iter().collect())
}

/// [`visible`] of what each of `albums` grants, read at once: per album in the order it
/// lists them, the cover first. An album that passes nothing on has no entry.
pub(crate) async fn passed(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
) -> Result<HashMap<Uuid, Visible>, Problem> {
    passed_of(tx, albums, None).await
}

/// [`passed`], of the photos somebody other than `besides` added when one is named.
async fn passed_of(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    besides: Option<Uuid>,
) -> Result<HashMap<Uuid, Visible>, Problem> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(concat!(
        "SELECT i.album_id, a.id FROM (SELECT DISTINCT household_id, album_id, asset_id \
                            FROM m_photos.album_items WHERE album_id = ANY($1) \
                             AND ($2::uuid IS NULL OR added_by <> $2)) i \
         JOIN m_photos.albums al ON al.household_id = i.household_id AND al.id = i.album_id \
         JOIN m_photos.assets a ON a.household_id = i.household_id AND a.id = i.asset_id \
         JOIN m_photos.album_grants g ON g.household_id = i.household_id \
          AND g.album_id = i.album_id AND g.asset_id = i.asset_id \
         WHERE a.trashed_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM m_photos.assets still \
                 JOIN m_photos.album_grants sg ON sg.household_id = still.household_id \
                  AND sg.asset_id = still.id \
                 WHERE still.household_id = a.household_id AND still.id = a.motion_of \
                   AND sg.album_id = i.album_id AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("a", "still"),
        ") \
         ORDER BY i.album_id, COALESCE(a.id = al.cover_asset_id, false) DESC, \
                  a.taken_local DESC, a.id DESC"
    ))
    .bind(albums)
    .bind(besides)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut passed: HashMap<Uuid, Visible> = HashMap::new();
    for (album, id) in rows {
        passed.entry(album).or_default().ids.push(id);
    }
    Ok(passed)
}

/// The photos others added to `album` that it passes on, as `account` sees them: without one
/// they have hidden, or whose identical copy they have.
pub(crate) async fn from_others(
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
) -> Result<Vec<Uuid>, Problem> {
    let mut others = from_others_in(tx, &[album], account).await?;
    Ok(others.remove(&album).unwrap_or_default())
}

/// [`from_others`] of each of `albums`, read at once.
async fn from_others_in(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    account: Uuid,
) -> Result<HashMap<Uuid, Vec<Uuid>>, Problem> {
    let (of, ids): (Vec<Uuid>, Vec<Uuid>) = passed_of(tx, albums, Some(account))
        .await?
        .into_iter()
        .flat_map(|(album, visible)| visible.ids.into_iter().map(move |id| (album, id)))
        .unzip();
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT p.album_id, x.id FROM unnest($1::uuid[], $3::uuid[]) p (album_id, asset_id) \
           JOIN m_photos.assets x ON x.id = p.asset_id \
          WHERE NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                 JOIN m_photos.assets h \
                   ON h.household_id = s.household_id AND h.id = s.asset_id \
                WHERE s.household_id = x.household_id AND s.account_id = $2 AND s.hidden \
                  AND (h.id = x.id OR h.content_blake3 = x.content_blake3))",
    )
    .bind(of)
    .bind(account)
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut others: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for (album, id) in rows {
        others.entry(album).or_default().push(id);
    }
    Ok(others)
}

/// What `album` shows `account`: the photos they added and still hold, then what others added
/// and the album passes on, each photo once, their own first.
#[derive(Default)]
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
    let mut shown = shown_in(tx, &[album], account, listed).await?;
    Ok(shown.remove(&album).unwrap_or_default())
}

/// [`shown_to`] of each of `albums`, read at once.
pub(crate) async fn shown_in(
    tx: &mut HouseholdTx,
    albums: &[Uuid],
    account: Uuid,
    listed: Option<&Listed>,
) -> Result<HashMap<Uuid, Shown>, Problem> {
    let mut members: HashMap<Uuid, Vec<(Uuid, bool)>> = HashMap::new();
    if listed.is_some() {
        let rows: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
            "SELECT i.album_id, a.id, a.state = 'failed' \
               FROM (SELECT DISTINCT household_id, album_id, asset_id FROM m_photos.album_items \
                      WHERE album_id = ANY($1) AND added_by = $2) i \
               JOIN m_photos.assets a \
                 ON a.household_id = i.household_id AND a.id = i.asset_id \
              WHERE a.trashed_at IS NULL",
        )
        .bind(albums)
        .bind(account)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        for (album, id, failed) in rows {
            members.entry(album).or_default().push((id, failed));
        }
    }
    let mut others = from_others_in(tx, albums, account).await?;
    let mut shown: HashMap<Uuid, Shown> = HashMap::new();
    // Every photo of the albums that hold both, to tell identical ones apart.
    let mut every: HashSet<Uuid> = HashSet::new();
    for &album in albums {
        let mut own = Shown::default();
        if let (Some(listed), Some(members)) = (listed, members.remove(&album)) {
            let among = listed.among(members);
            own = Shown {
                own: among.ids.len(),
                ids: among.ids,
                favourite: among.favourite,
                archived: among.archived,
            };
        }
        if let Some(others) = others.get(&album)
            && own.own > 0
        {
            every.extend(own.ids.iter().chain(others));
        }
        shown.insert(album, own);
    }
    let every: Vec<Uuid> = every.into_iter().collect();
    let content = if every.is_empty() {
        HashMap::new()
    } else {
        crate::curation::content_of(tx, &every).await?
    };
    for (album, shown) in &mut shown {
        let mut others = others.remove(album).unwrap_or_default();
        if shown.own > 0 {
            let mine: HashSet<Uuid> = shown.ids.iter().copied().collect();
            let taken: HashSet<_> = shown.ids.iter().filter_map(|id| content.get(id)).collect();
            others.retain(|id| {
                !mine.contains(id) && content.get(id).is_none_or(|own| !taken.contains(own))
            });
        }
        shown.favourite.resize(shown.own + others.len(), false);
        shown.archived.resize(shown.own + others.len(), false);
        shown.ids.extend(others);
    }
    Ok(shown)
}
