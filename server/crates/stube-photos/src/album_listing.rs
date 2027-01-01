//! The photos of an album (photo-albums, design D11), owner-only phase: the caller's own album
//! lists the items they still hold, in the album's sort order.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    FieldError, HouseholdTx, ModuleCtx, PageRequest, Principal, Problem, query_fingerprint,
};
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, PrimitiveDateTime};
use uuid::Uuid;

use crate::album_items::{Readable, readable_album};
use crate::album_viewer;
use crate::album_viewer::Shown;
use crate::albums::account_id;
use crate::albums_rest::PhotosAlbumTotals;
use crate::http::{
    PhotosTimelineBucketItem, PhotosTimelineBucketItemRow, item_of, playable_stills,
};
use crate::library::library_ids;

const OP: &str = "photos.albums.assets";

fn invalid_since(detail: &str) -> Problem {
    Problem::validation([FieldError::new("/new_since", detail)])
}

fn parse_since(text: &str) -> Result<OffsetDateTime, Problem> {
    OffsetDateTime::parse(text, &Rfc3339).map_err(|_| invalid_since("expected an RFC 3339 time"))
}

/// The exact time, to the microsecond the database keeps.
fn format_since(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))
}

/// Where the previous page ended: the sort column of its last item as text, and its id.
#[derive(Serialize, Deserialize)]
struct ItemCursor {
    key: String,
    id: Uuid,
    /// The look new items are counted from, the same for every page of one read; `None` marks
    /// nothing, also in a cursor sealed before there were marks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    new_since: Option<String>,
}

#[derive(sqlx::FromRow)]
struct Row {
    #[sqlx(flatten)]
    item: PhotosTimelineBucketItemRow,
    sort_key: String,
    added_by: Uuid,
}

/// One page of [`list_assets_since`].
#[derive(Debug)]
pub(crate) struct AlbumAssets {
    pub(crate) items: Vec<PhotosTimelineBucketItem>,
    pub(crate) next_cursor: Option<String>,
    /// On the first page only.
    pub(crate) totals: Option<PhotosAlbumTotals>,
}

/// [`list_assets_since`] in its own household transaction, as the route and the tool call it.
pub(crate) async fn list_album_assets(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    album: Uuid,
    page: &PageRequest,
    new_since: Option<&str>,
) -> Result<AlbumAssets, Problem> {
    let max_set = crate::http::config(ctx)?.max_library_set;
    let mut tx = ctx.begin(scope).await?;
    let items = list_assets_since(ctx, &mut tx, principal, album, page, new_since, max_set).await?;
    tx.commit().await?;
    Ok(items)
}

/// What a listing pages over.
struct Entries {
    shown: Shown,
    /// The assets a listed still may take its clip from.
    playable_among: Vec<Uuid>,
    /// For each of `shown`, whether the caller added it.
    mine: Vec<bool>,
    /// Rows that must not give a photo its adder; see [`crate::curation::failing_rows`].
    failing: Vec<(Uuid, Uuid)>,
}

async fn entries(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    readable: &Readable,
    album: Uuid,
    max_set: u32,
) -> Result<Entries, Problem> {
    let account = readable.account;
    // Someone who added nothing sees what is passed on, and their library is not read.
    let reads = readable.mine() || album_viewer::added_to(tx, album, account).await?;
    let (listed, mut playable_among) = if reads {
        let library = library_ids(tx, ctx.authz()?, principal, max_set).await?;
        let listed = crate::copies::listed(tx, ctx.authz()?, principal, &library).await?;
        (Some(listed), library)
    } else {
        (None, Vec::new())
    };
    let shown = album_viewer::shown_to(tx, album, account, listed.as_deref()).await?;
    playable_among.extend(album_viewer::granted(tx, album).await?);
    let mine = (0..shown.ids.len()).map(|at| at < shown.own).collect();
    let failing =
        crate::curation::failing_rows(tx, ctx.authz()?, album, readable.owner, &shown.ids).await?;
    Ok(Entries {
        shown,
        playable_among,
        mine,
        failing,
    })
}

/// [`list_assets_since`] counting from the caller's last look.
#[cfg(test)]
pub(crate) async fn list_assets(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    page: &PageRequest,
    max_set: u32,
) -> Result<AlbumAssets, Problem> {
    list_assets_since(ctx, tx, principal, album, page, None, max_set).await
}

/// The photos of an album: of the caller's own, those they hold, that are not in the trash and
/// that they have not hidden (design D8); of one shared with them, those passed on. In the album's `sort` (`taken_desc`, `taken_asc` or
/// `added_desc`, the greater id first on a tie in the descending orders), with sealed keyset
/// cursors bound to the caller and the album.
///
/// The gate is that of [`readable_album`]. The owner's library is listed once and bounds the
/// page, so `max_set` caps it and the answer past it is `503 library-too-large`. Clips that
/// belong to a listed still are not entries of their own, as in the timeline.
///
/// What is new counts from `new_since`, a `totals.new_since` of an earlier read, or else from the
/// caller's last look. It applies to the first page; later pages keep what their cursor carries.
pub(crate) async fn list_assets_since(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    page: &PageRequest,
    new_since: Option<&str>,
    max_set: u32,
) -> Result<AlbumAssets, Problem> {
    let opened = Opened::new(ctx, tx, principal, album, max_set).await?;
    let sort = opened.readable.sort.clone();
    let fingerprint = query_fingerprint(&serde_json::json!({ "album": album, "sort": sort }))?;
    let after: Option<ItemCursor> = page
        .cursor
        .as_deref()
        .map(|cursor| {
            let keyset = ctx.cursors().open(principal, OP, fingerprint, cursor)?;
            serde_json::from_value(keyset).map_err(|error| {
                Problem::validation([FieldError::new("/cursor", error.to_string())])
            })
        })
        .transpose()?;
    let (reference, never_opened) = match &after {
        Some(after) => (
            after.new_since.as_deref().map(parse_since).transpose()?,
            false,
        ),
        None => opened.reference(ctx, tx, album, new_since).await?,
    };
    let sealed_since = reference.map(format_since).transpose()?;
    // Only once: a later page is of the same album.
    let totals = match after {
        None => {
            let mut totals = opened.totals(tx, album).await?;
            if let Some(since) = reference {
                totals.new = crate::album_visits::added_since(
                    tx,
                    album,
                    opened.readable.account,
                    Some(since),
                    opened.others(),
                )
                .await?;
            }
            totals.never_opened = never_opened;
            totals.new_since.clone_from(&sealed_since);
            Some(totals)
        }
        Some(_) => None,
    };
    let limit = i64::from(page.limit());
    let mut rows: Vec<Row> = opened
        .rows(
            tx,
            &statement(&sort, PAGED),
            album,
            after.as_ref(),
            limit + 1,
        )
        .await?;
    let has_more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    if has_more {
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    }
    let next_cursor = match rows.last() {
        Some(last) if has_more => {
            let keyset = serde_json::to_value(ItemCursor {
                key: last.sort_key.clone(),
                id: last.item.id,
                new_since: sealed_since.clone(),
            })
            .map_err(|error| Problem::internal(&error))?;
            Some(ctx.cursors().seal(principal, OP, fingerprint, &keyset)?)
        }
        _ => None,
    };
    let (items, adders): (Vec<PhotosTimelineBucketItemRow>, Vec<Uuid>) =
        rows.into_iter().map(|row| (row.item, row.added_by)).unzip();
    let playable = playable_stills(tx, principal, &opened.entries.playable_among, &items).await?;
    let new = match reference {
        Some(since) => opened.new_in(tx, album, since, &items).await?,
        None => HashSet::new(),
    };
    let items = items
        .into_iter()
        .zip(adders)
        .map(|(row, adder)| {
            let marked = new.contains(&row.id).then_some(true);
            let mut item = item_of(row, &playable)?;
            item.is_new = marked;
            item.added_by = Some(account_id(adder)?);
            Ok(item)
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    Ok(AlbumAssets {
        items,
        next_cursor,
        totals,
    })
}

/// The ids of every photo the album shows the caller, in the album's `sort`: the listing of
/// [`list_assets_since`] in one read, without paging. The access work of [`Opened::new`] is done once,
/// so a download of a large album does not repeat it for each page.
pub(crate) async fn list_ids(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    max_set: u32,
) -> Result<Vec<Uuid>, Problem> {
    let opened = Opened::new(ctx, tx, principal, album, max_set).await?;
    let sort = opened.readable.sort.clone();
    let rows: Vec<(Uuid,)> = opened
        .rows(tx, &statement(&sort, IDS), album, None, i64::MAX)
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// An album opened for its reader: the gate passed and what it shows worked out once.
struct Opened {
    readable: Readable,
    entries: Entries,
}

/// What a statement of [`statement`] selects.
const PAGED: &str = "a.id, a.taken_local, a.taken_source = 'file-time' AS no_capture_date, \
     a.width, a.height, a.kind, a.duration_ms, \
     shown.favourite, shown.archived, a.thumbhash, \
     COALESCE((SELECT LEFT(d.blob_hash, 12) FROM m_photos.derivatives d \
               WHERE d.household_id = a.household_id AND d.asset_id = a.id \
                 AND d.variant = 'thumb' ORDER BY d.format LIMIT 1), a.revision::text) AS thumb_v, \
     {column}::text AS sort_key, i.added_by";
const IDS: &str = "a.id";

/// The statement that lists what an album shows, in the album's order, from the cursor on.
fn statement(sort: &str, select: &str) -> String {
    let (column, cast, direction, comparison) = match sort {
        "taken_asc" => ("a.taken_local", "timestamp", "ASC", ">"),
        "added_desc" => ("i.added_at", "timestamptz", "DESC", "<"),
        _ => ("a.taken_local", "timestamp", "DESC", "<"),
    };
    let select = select.replace("{column}", column);
    format!(
        "SELECT {select} \
         FROM unnest($1::uuid[], $2::bool[], $7::bool[], $9::bool[]) \
              AS shown(id, favourite, archived, mine) \
         CROSS JOIN LATERAL (SELECT i.household_id, i.asset_id, i.added_at, i.added_by FROM album_items i \
           WHERE i.asset_id = shown.id AND i.album_id = $3 \
           ORDER BY (i.added_by = $8 AND shown.mine) DESC, \
             EXISTS (SELECT 1 FROM unnest($10::uuid[], $11::uuid[]) AS f(asset, adder) \
                      WHERE f.asset = i.asset_id AND f.adder = i.added_by), \
             i.added_at, i.added_by LIMIT 1) i \
         JOIN m_photos.assets a ON a.household_id = i.household_id AND a.id = i.asset_id \
         WHERE a.trashed_at IS NULL \
           AND ($4::text IS NULL OR ({column}, a.id) {comparison} ($4::{cast}, $5)) \
         ORDER BY {column} {direction}, a.id {direction} LIMIT $6"
    )
}

impl Opened {
    /// The counts and dates of everything the listing shows: the rows [`statement`] keeps,
    /// those of an item that is not in the trash, without what only a page needs.
    async fn totals(
        &self,
        tx: &mut HouseholdTx,
        album: Uuid,
    ) -> Result<PhotosAlbumTotals, Problem> {
        let (photos, videos, first, last): (
            i64,
            i64,
            Option<PrimitiveDateTime>,
            Option<PrimitiveDateTime>,
        ) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE a.kind <> 'video'), \
             count(*) FILTER (WHERE a.kind = 'video'), min(a.taken_local), max(a.taken_local) \
             FROM m_photos.assets a \
             WHERE a.household_id = core.current_household() AND a.id = ANY($1) \
               AND a.trashed_at IS NULL \
               AND a.id IN (SELECT i.asset_id FROM album_items i WHERE i.album_id = $2)",
        )
        .bind(&self.entries.shown.ids)
        .bind(album)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        Ok(PhotosAlbumTotals {
            photos,
            videos,
            first_taken: first.map(crate::meta::wall_clock_text),
            last_taken: last.map(crate::meta::wall_clock_text),
            new: 0,
            never_opened: false,
            new_since: None,
        })
    }

    /// The photos of the album somebody else added.
    fn others(&self) -> &[Uuid] {
        &self.entries.shown.ids[self.entries.shown.own..]
    }

    /// The look to count new items from, and whether the album was never opened by its reader.
    /// Nothing is new in an album never opened, or one of the reader's own that nobody else sees,
    /// as on the album list.
    async fn reference(
        &self,
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        album: Uuid,
        asked: Option<&str>,
    ) -> Result<(Option<OffsetDateTime>, bool), Problem> {
        let asked = asked.map(parse_since).transpose()?;
        if let Some(asked) = asked {
            let future: bool = sqlx::query_scalar("SELECT $1 > clock_timestamp()")
                .bind(asked)
                .fetch_one(tx.conn())
                .await
                .map_err(|error| Problem::internal(&error))?;
            if future {
                return Err(invalid_since("the time is after now"));
            }
        }
        let account = self.readable.account;
        let looked = crate::album_visits::visits(tx, account, &[album])
            .await?
            .remove(&album);
        let mine = self.readable.mine();
        if !mine && looked.is_none() {
            return Ok((None, true));
        }
        if mine && !crate::curation::shared(tx, ctx.authz()?, album, self.readable.owner).await? {
            return Ok((None, false));
        }
        // An owner who never looked counts from the start of time, as the list does.
        let since = asked.or(looked).unwrap_or(OffsetDateTime::UNIX_EPOCH);
        Ok((Some(since), false))
    }

    /// Which of `page` are new since `since`.
    async fn new_in(
        &self,
        tx: &mut HouseholdTx,
        album: Uuid,
        since: OffsetDateTime,
        page: &[PhotosTimelineBucketItemRow],
    ) -> Result<HashSet<Uuid>, Problem> {
        let others: HashSet<Uuid> = self.others().iter().copied().collect();
        let among: Vec<Uuid> = page
            .iter()
            .map(|row| row.id)
            .filter(|id| others.contains(id))
            .collect();
        let new = crate::album_visits::new_among(
            tx,
            album,
            self.readable.account,
            Some(since),
            &among,
            i64::MAX,
        )
        .await?;
        Ok(new.into_iter().collect())
    }

    async fn new(
        ctx: &ModuleCtx,
        tx: &mut HouseholdTx,
        principal: &Principal,
        album: Uuid,
        max_set: u32,
    ) -> Result<Self, Problem> {
        let readable = readable_album(ctx, tx, principal, album, false).await?;
        let entries = entries(ctx, tx, principal, &readable, album, max_set).await?;
        Ok(Self { readable, entries })
    }

    async fn rows<O>(
        &self,
        tx: &mut HouseholdTx,
        statement: &str,
        album: Uuid,
        after: Option<&ItemCursor>,
        limit: i64,
    ) -> Result<Vec<O>, Problem>
    where
        O: for<'r> sqlx::FromRow<'r, sqlx::postgres::PgRow> + Send + Unpin,
    {
        let Entries {
            shown,
            mine,
            failing,
            ..
        } = &self.entries;
        sqlx::query_as(sqlx::AssertSqlSafe(statement.to_owned()))
            .bind(&shown.ids)
            .bind(&shown.favourite)
            .bind(album)
            .bind(after.map(|after| after.key.clone()))
            .bind(after.map(|after| after.id))
            .bind(limit)
            .bind(&shown.archived)
            .bind(self.readable.account)
            .bind(mine)
            .bind(failing.iter().map(|(asset, _)| *asset).collect::<Vec<_>>())
            .bind(failing.iter().map(|(_, adder)| *adder).collect::<Vec<_>>())
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use stube_sdk::{Page, PageRequest};

    use stube_sdk::principal::{Jti, PrincipalKind, Role};

    use super::*;
    use crate::albums::tests::{Harness, album_of, harness, held, hide, item, status};
    use crate::http::tests::{asset, live_photo};
    use crate::test_support::{begin, household, member, migrated};

    const MAX_SET: u32 = 1000;

    /// `cursor` as it was sealed before a cursor carried the look new items are counted from.
    pub(crate) fn without_reference(
        h: &Harness,
        who: &Principal,
        album: Uuid,
        cursor: &str,
    ) -> String {
        let fingerprint =
            query_fingerprint(&serde_json::json!({ "album": album, "sort": "taken_desc" }))
                .unwrap();
        let mut keyset = h.ctx.cursors().open(who, OP, fingerprint, cursor).unwrap();
        keyset.as_object_mut().unwrap().remove("new_since");
        h.ctx.cursors().seal(who, OP, fingerprint, &keyset).unwrap()
    }

    fn page(limit: Option<u32>, cursor: Option<String>) -> PageRequest {
        PageRequest { cursor, limit }
    }

    async fn ids(h: &Harness, tx: &mut HouseholdTx, who: &Principal, album: Uuid) -> Vec<String> {
        let all = list_assets(&h.ctx, tx, who, album, &page(None, None), MAX_SET)
            .await
            .unwrap();
        all.items.into_iter().map(|item| item.id).collect()
    }

    fn global(id: Uuid) -> String {
        format!("stube:photos:asset:{id}")
    }

    async fn set(tx: &mut HouseholdTx, statement: &'static str, a: Uuid, b: Option<Uuid>) {
        sqlx::query(statement)
            .bind(a)
            .bind(b)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    /// An album of `owner` holding three photos taken at 10:00, 11:00 and 12:00, added in the
    /// order 11:00, 10:00, 12:00.
    async fn three(h: &Harness, tx: &mut HouseholdTx, owner: &Principal) -> (Uuid, [Uuid; 3]) {
        let album = album_of(h, tx, owner, "Three").await;
        let noon = held(tx, album, owner, "2026-07-12 12:00:00").await;
        let ten = held(tx, album, owner, "2026-07-12 10:00:00").await;
        let eleven = held(tx, album, owner, "2026-07-12 11:00:00").await;
        for (photo, seconds) in [(eleven, 1), (ten, 2), (noon, 3)] {
            sqlx::query(
                "UPDATE album_items SET added_at = now() + make_interval(secs => $2) \
                 WHERE asset_id = $1",
            )
            .bind(photo)
            .bind(f64::from(seconds))
            .execute(tx.conn())
            .await
            .unwrap();
        }
        (album, [ten, eleven, noon])
    }

    async fn content(tx: &mut HouseholdTx, ids: &[Uuid], byte: u8) {
        sqlx::query("UPDATE assets SET content_blake3 = $2 WHERE id = ANY($1)")
            .bind(ids)
            .bind(vec![byte; 32])
            .execute(tx.conn())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn identical_items_count_once() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Copies").await;
        let first = held(&mut tx, album, &owner, "2026-07-12 10:00:00").await;
        let second = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        content(&mut tx, &[first, second], 1).await;
        // A copy outside the album lends its flags to the one inside.
        let outside = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        content(&mut tx, &[outside], 1).await;
        set(
            &mut tx,
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, favourite) \
             VALUES (core.current_household(), $1, $2, true)",
            outside,
            Some(owner.account_id().unwrap().uuid()),
        )
        .await;

        let one = (
            1,
            Some(global(first)),
            Some(global(first)),
            vec![global(first)],
        );
        assert_eq!(shape(&h, &mut tx, &owner, album).await, one);
        let listed = list_assets(&h.ctx, &mut tx, &owner, album, &page(None, None), MAX_SET)
            .await
            .unwrap();
        assert!(listed.items[0].favourite);

        // An explicit cover that names another copy shows the listed one.
        set(
            &mut tx,
            "UPDATE albums SET cover_asset_id = $1 WHERE $2::uuid IS NULL",
            second,
            None,
        )
        .await;
        assert_eq!(shape(&h, &mut tx, &owner, album).await, one);

        hide(&mut tx, outside, &owner).await;
        assert_eq!(
            shape(&h, &mut tx, &owner, album).await,
            (0, None, None, vec![])
        );
    }

    #[tokio::test]
    async fn items_listed_in_album_sort_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;

        let mut seen = Vec::new();
        for sort in ["taken_desc", "taken_asc", "added_desc"] {
            sqlx::query("UPDATE albums SET sort = $1 WHERE id = $2")
                .bind(sort)
                .bind(album)
                .execute(tx.conn())
                .await
                .unwrap();
            seen.push(ids(&h, &mut tx, &owner, album).await);
        }

        assert_eq!(
            seen,
            [
                [noon, eleven, ten].map(global).to_vec(),
                [ten, eleven, noon].map(global).to_vec(),
                [noon, ten, eleven].map(global).to_vec(),
            ]
        );
        let first = list_assets(&h.ctx, &mut tx, &owner, album, &page(None, None), MAX_SET)
            .await
            .unwrap()
            .items
            .remove(0);
        assert_eq!(
            (first.kind.as_str(), first.w, first.h, first.has_motion),
            ("photo", Some(320), Some(240), false)
        );
        assert_eq!(first.taken_local, "2026-07-12 12:00:00.0");
    }

    #[tokio::test]
    async fn lists_say_which_photo_has_no_capture_date() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;
        for (photo, source) in [(ten, "file-time"), (eleven, "file-name"), (noon, "exif")] {
            sqlx::query("UPDATE assets SET taken_source = $2 WHERE id = $1")
                .bind(photo)
                .bind(source)
                .execute(tx.conn())
                .await
                .unwrap();
        }

        let in_album = list_assets(&h.ctx, &mut tx, &owner, album, &page(None, None), MAX_SET)
            .await
            .unwrap()
            .items;
        let authz = h.ctx.authz().unwrap();
        let visible = library_ids(&mut tx, authz, &owner, MAX_SET).await.unwrap();
        let listed = crate::copies::listed(&mut tx, authz, &owner, &visible)
            .await
            .unwrap();
        let in_month = crate::http::bucket_items(
            &mut tx,
            &owner,
            &visible,
            &listed,
            "2026-07",
            crate::timeline::TimelineView::Timeline,
            None,
        )
        .await
        .unwrap();

        for items in [in_album, in_month] {
            let items: Vec<serde_json::Value> = items
                .iter()
                .map(|item| serde_json::to_value(item).unwrap())
                .collect();
            let said: Vec<_> = items
                .iter()
                .map(|item| (item["id"].as_str().unwrap(), item.get("no_capture_date")))
                .collect();
            let yes = serde_json::json!(true);
            assert_eq!(
                said,
                [
                    (global(noon).as_str(), None),
                    (global(eleven).as_str(), None),
                    (global(ten).as_str(), Some(&yes)),
                ]
            );
            assert!(items[2].get("taken_source").is_none(), "{}", items[2]);
        }
    }

    #[tokio::test]
    async fn hidden_item_not_listed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;
        hide(&mut tx, eleven, &owner).await;

        let listed = ids(&h, &mut tx, &owner, album).await;

        assert_eq!(listed, [noon, ten].map(global).to_vec());
    }

    #[tokio::test]
    async fn other_accounts_hidden_flag_does_not_hide_for_owner() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;
        hide(&mut tx, eleven, &other).await;

        let listed = ids(&h, &mut tx, &owner, album).await;

        assert_eq!(listed, [noon, eleven, ten].map(global).to_vec());
    }

    #[tokio::test]
    async fn paired_clip_not_listed_as_own_entry() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, clip, &owner).await;

        let listed = list_assets(&h.ctx, &mut tx, &owner, album, &page(None, None), MAX_SET)
            .await
            .unwrap();

        assert_eq!(
            listed
                .items
                .iter()
                .map(|item| item.id.clone())
                .collect::<Vec<_>>(),
            [global(still)]
        );
        assert!(listed.items[0].has_motion);
    }

    /// What `owner` sees of `album`: the list's count and cover, the cover `get` finds, and the
    /// photos listed.
    async fn shape(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        album: Uuid,
    ) -> (i64, Option<String>, Option<String>, Vec<String>) {
        let query = crate::albums::AlbumsQuery::default();
        let listed = crate::albums::list(&h.ctx, tx, who, &query, MAX_SET)
            .await
            .unwrap();
        let got = crate::albums::get(&h.ctx, tx, who, album).await.unwrap();
        let summary = &listed.items[0];
        (
            summary.count,
            summary.cover.clone(),
            got.cover,
            ids(h, tx, who, album).await,
        )
    }

    #[tokio::test]
    async fn still_and_clip_count_once_and_list_the_still() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, clip, &owner).await;

        let seen = shape(&h, &mut tx, &owner, album).await;

        assert_eq!(
            seen,
            (
                1,
                Some(global(still)),
                Some(global(still)),
                vec![global(still)]
            )
        );
    }

    #[tokio::test]
    async fn clip_only_album_with_still_held_elsewhere_is_empty() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (_, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Clips").await;
        item(&mut tx, album, clip, &owner).await;

        let seen = shape(&h, &mut tx, &owner, album).await;

        assert_eq!(seen, (0, None, None, Vec::new()));
    }

    #[tokio::test]
    async fn hidden_still_withholds_its_clip_from_count_cover_and_listing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        item(&mut tx, album, still, &owner).await;
        item(&mut tx, album, clip, &owner).await;
        hide(&mut tx, still, &owner).await;

        let seen = shape(&h, &mut tx, &owner, album).await;

        assert_eq!(seen, (0, None, None, Vec::new()));
    }

    #[tokio::test]
    async fn clip_counted_and_listed_when_still_trashed_or_revoked() {
        use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (still, clip, still_file) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Clips").await;
        item(&mut tx, album, clip, &owner).await;
        let alone = (
            1,
            Some(global(clip)),
            Some(global(clip)),
            vec![global(clip)],
        );
        set(
            &mut tx,
            "UPDATE assets SET trashed_at = now() WHERE id = $1 AND $2::uuid IS NULL",
            still,
            None,
        )
        .await;

        let trashed = shape(&h, &mut tx, &owner, album).await;
        set(
            &mut tx,
            "UPDATE assets SET trashed_at = NULL WHERE id = $1 AND $2::uuid IS NULL",
            still,
            None,
        )
        .await;
        let withheld = shape(&h, &mut tx, &owner, album).await;
        let viewer = TupleKey::new(
            ObjectRef::new("files/file", still_file),
            "viewer",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[viewer])
            .await
            .unwrap();
        let revoked = shape(&h, &mut tx, &owner, album).await;

        assert_eq!(trashed, alone);
        assert_eq!(withheld, (0, None, None, Vec::new()));
        assert_eq!(revoked, alone);
    }

    #[tokio::test]
    async fn clip_counted_and_listed_when_pair_no_longer_holds() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let (_, clip, _) = live_photo(db, home, &owner).await;
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Clips").await;
        item(&mut tx, album, clip, &owner).await;
        set(
            &mut tx,
            "UPDATE assets SET folder_path = 'moved' WHERE id = $1 AND $2::uuid IS NULL",
            clip,
            None,
        )
        .await;

        let seen = shape(&h, &mut tx, &owner, album).await;

        assert_eq!(
            seen,
            (
                1,
                Some(global(clip)),
                Some(global(clip)),
                vec![global(clip)]
            )
        );
    }

    #[tokio::test]
    async fn trashed_item_not_listed_until_restored() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;
        let trash = "UPDATE assets SET trashed_at = now() WHERE id = $1 AND $2::uuid IS NULL";
        set(&mut tx, trash, eleven, None).await;

        let trashed = ids(&h, &mut tx, &owner, album).await;
        set(
            &mut tx,
            "UPDATE assets SET trashed_at = NULL WHERE id = $1 AND $2::uuid IS NULL",
            eleven,
            None,
        )
        .await;
        let restored = ids(&h, &mut tx, &owner, album).await;

        assert_eq!(trashed, [noon, ten].map(global).to_vec());
        assert_eq!(restored, [noon, eleven, ten].map(global).to_vec());
    }

    #[tokio::test]
    async fn revoked_item_drops_from_list_and_count() {
        use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Live").await;
        let file = Uuid::now_v7();
        let revoked = asset(&mut tx, &owner, file, "2026-07-12 10:00:00").await;
        item(&mut tx, album, revoked, &owner).await;
        let kept = held(&mut tx, album, &owner, "2026-07-12 11:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        item(&mut tx, album, theirs, &owner).await;
        let count = |page: Page<crate::albums::PhotosAlbumSummary>| page.items[0].count;
        let query = crate::albums::AlbumsQuery::default();
        let before = count(
            crate::albums::list(&h.ctx, &mut tx, &owner, &query, MAX_SET)
                .await
                .unwrap(),
        );
        assert_eq!(
            ids(&h, &mut tx, &owner, album).await,
            [global(kept), global(revoked)]
        );
        let viewer = TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[viewer])
            .await
            .unwrap();

        let after = count(
            crate::albums::list(&h.ctx, &mut tx, &owner, &query, MAX_SET)
                .await
                .unwrap(),
        );

        assert_eq!(ids(&h, &mut tx, &owner, album).await, [global(kept)]);
        assert_eq!((before, after), (2, 1));
    }

    #[tokio::test]
    async fn library_too_large_is_503() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;

        let problem = list_assets(&h.ctx, &mut tx, &owner, album, &page(None, None), 2)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 503);
        assert_eq!(
            problem.type_uri(),
            "urn:stube:problem:photos:library-too-large"
        );
    }

    /// Every page of the album at `limit`, as the ids in order and the size of each page.
    pub(crate) async fn walk(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        album: Uuid,
        limit: u32,
    ) -> (Vec<String>, Vec<usize>) {
        let (mut seen, mut sizes, mut cursor) = (Vec::new(), Vec::new(), None);
        loop {
            let got = list_assets(&h.ctx, tx, who, album, &page(Some(limit), cursor), MAX_SET)
                .await
                .unwrap();
            sizes.push(got.items.len());
            seen.extend(got.items.into_iter().map(|item| item.id));
            cursor = got.next_cursor;
            if cursor.is_none() {
                return (seen, sizes);
            }
        }
    }

    async fn sort_by(tx: &mut HouseholdTx, album: Uuid, sort: &str) {
        sqlx::query("UPDATE albums SET sort = $1 WHERE id = $2")
            .bind(sort)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();
    }

    /// The first page of one item, whose cursor the rejection tests carry elsewhere.
    async fn first_cursor(
        h: &Harness,
        tx: &mut HouseholdTx,
        who: &Principal,
        album: Uuid,
    ) -> String {
        list_assets(&h.ctx, tx, who, album, &page(Some(1), None), MAX_SET)
            .await
            .unwrap()
            .next_cursor
            .unwrap()
    }

    #[tokio::test]
    async fn pages_in_each_sort_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Burst").await;
        // Five photos, three of them taken in the same second, added in a known order.
        let mut photos = Vec::new();
        for (n, taken) in [0, 0, 1, 1, 1].into_iter().enumerate() {
            let id = held(
                &mut tx,
                album,
                &owner,
                &format!("2026-07-12 10:00:0{taken}"),
            )
            .await;
            sqlx::query("UPDATE album_items SET added_at = now() + make_interval(secs => $2) WHERE asset_id = $1")
                .bind(id)
                .bind(f64::from(u8::try_from(n).unwrap()))
                .execute(tx.conn())
                .await
                .unwrap();
            photos.push((taken, n, id));
        }
        let ordered = |key: fn(&(i32, usize, Uuid)) -> (i32, Uuid), descending: bool| {
            let mut all = photos.clone();
            all.sort_by_key(key);
            if descending {
                all.reverse();
            }
            all.into_iter()
                .map(|(_, _, id)| global(id))
                .collect::<Vec<_>>()
        };

        for (sort, expected) in [
            ("taken_desc", ordered(|p| (p.0, p.2), true)),
            ("taken_asc", ordered(|p| (p.0, p.2), false)),
            (
                "added_desc",
                ordered(|p| (i32::try_from(p.1).unwrap(), p.2), true),
            ),
        ] {
            sort_by(&mut tx, album, sort).await;

            let (paged, sizes) = walk(&h, &mut tx, &owner, album, 2).await;

            assert_eq!(sizes, [2, 2, 1], "{sort}");
            assert_eq!(paged, expected, "{sort}");
            assert_eq!(ids(&h, &mut tx, &owner, album).await, expected, "{sort}");
        }
    }

    #[tokio::test]
    async fn cursor_from_other_callers_album_is_rejected() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        let (theirs, _) = three(&h, &mut tx, &other).await;
        let cursor = first_cursor(&h, &mut tx, &owner, album).await;

        let borrowed = list_assets(
            &h.ctx,
            &mut tx,
            &other,
            theirs,
            &page(Some(1), Some(cursor)),
            MAX_SET,
        )
        .await
        .unwrap_err();

        assert_eq!(status(&borrowed), 400);
        assert_eq!(borrowed.type_uri(), "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn cursor_is_bound_to_the_caller() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        let cursor = first_cursor(&h, &mut tx, &owner, album).await;
        let fingerprint =
            query_fingerprint(&serde_json::json!({ "album": album, "sort": "taken_desc" }))
                .unwrap();

        // The gate keeps a non-owner from the cursor, so the binding is proved on the cursor itself.
        let own = h.ctx.cursors().open(&owner, OP, fingerprint, &cursor);
        let borrowed = h.ctx.cursors().open(&other, OP, fingerprint, &cursor);

        assert!(own.is_ok());
        assert!(borrowed.is_err());
    }

    #[tokio::test]
    async fn added_desc_tie_across_page_boundary() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Tied").await;
        sort_by(&mut tx, album, "added_desc").await;
        let mut photos = Vec::new();
        for (n, added) in [
            "2026-07-12 12:00:00+00",
            "2026-07-12 11:00:00+00",
            "2026-07-12 11:00:00+00",
        ]
        .into_iter()
        .enumerate()
        {
            let id = held(&mut tx, album, &owner, &format!("2026-07-12 10:0{n}:00")).await;
            sqlx::query("UPDATE album_items SET added_at = $2::timestamptz WHERE asset_id = $1")
                .bind(id)
                .bind(added)
                .execute(tx.conn())
                .await
                .unwrap();
            photos.push(id);
        }
        let (newest, a, b) = (photos[0], photos[1], photos[2]);
        let expected = [newest, a.max(b), a.min(b)].map(global).to_vec();

        // Pages of two end between the two photos added at the same instant.
        let (paged, sizes) = walk(&h, &mut tx, &owner, album, 2).await;

        assert_eq!(sizes, [2, 1]);
        assert_eq!(paged, expected);
    }

    #[tokio::test]
    async fn cursor_for_other_album_is_rejected() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        let (second, _) = three(&h, &mut tx, &owner).await;
        let cursor = first_cursor(&h, &mut tx, &owner, album).await;

        let elsewhere = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            second,
            &page(Some(1), Some(cursor.clone())),
            MAX_SET,
        )
        .await
        .unwrap_err();
        let same = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(1), Some(cursor)),
            MAX_SET,
        )
        .await
        .unwrap();

        assert_eq!(status(&elsewhere), 400);
        assert_eq!(same.items.len(), 1);
    }

    #[tokio::test]
    async fn cursor_after_sort_change_is_rejected() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        let cursor = first_cursor(&h, &mut tx, &owner, album).await;
        sort_by(&mut tx, album, "taken_asc").await;

        let stale = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(1), Some(cursor)),
            MAX_SET,
        )
        .await
        .unwrap_err();

        assert_eq!(status(&stale), 400);
        assert_eq!(stale.type_uri(), "urn:stube:problem:validation");
    }

    #[tokio::test]
    async fn item_revoked_between_pages_is_not_listed() {
        use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = album_of(&h, &mut tx, &owner, "Shrinking").await;
        let newest = held(&mut tx, album, &owner, "2026-07-12 10:03:00").await;
        // The owner holds the middle photo through a viewer tuple on its file.
        let file = Uuid::now_v7();
        let middle = asset(&mut tx, &owner, file, "2026-07-12 10:02:00").await;
        item(&mut tx, album, middle, &owner).await;
        let oldest = held(&mut tx, album, &owner, "2026-07-12 10:01:00").await;
        let before = ids(&h, &mut tx, &owner, album).await;
        let first = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(1), None),
            MAX_SET,
        )
        .await
        .unwrap();
        let viewer = TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[viewer])
            .await
            .unwrap();

        let rest = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(5), first.next_cursor),
            MAX_SET,
        )
        .await
        .unwrap();

        assert_eq!(before, [newest, middle, oldest].map(global).to_vec());
        assert_eq!(
            first
                .items
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [global(newest)]
        );
        assert_eq!(
            rest.items
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [global(oldest)]
        );
    }

    #[tokio::test]
    async fn item_hidden_between_pages_is_not_listed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, [ten, eleven, noon]) = three(&h, &mut tx, &owner).await;
        let first = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(1), None),
            MAX_SET,
        )
        .await
        .unwrap();
        hide(&mut tx, eleven, &owner).await;

        let rest = list_assets(
            &h.ctx,
            &mut tx,
            &owner,
            album,
            &page(Some(5), first.next_cursor),
            MAX_SET,
        )
        .await
        .unwrap();

        assert_eq!(first.items[0].id, global(noon));
        assert_eq!(
            rest.items
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [global(ten)]
        );
    }

    async fn denied(
        h: &Harness,
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        who: &Principal,
        album: Uuid,
    ) -> u16 {
        let mut tx = begin(db, home).await;
        let problem = list_assets(&h.ctx, &mut tx, who, album, &page(None, None), MAX_SET)
            .await
            .unwrap_err();
        status(&problem)
    }

    #[tokio::test]
    async fn other_member_admin_and_other_household_list_is_404() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let elsewhere = household(db, "B").await;
        let stranger = member(db, elsewhere, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        tx.commit().await.unwrap();

        let seen = [
            denied(&h, db, home, &other, album).await,
            denied(&h, db, home, &admin, album).await,
            denied(&h, db, elsewhere, &stranger, album).await,
            denied(&h, db, home, &owner, Uuid::now_v7()).await,
        ];

        assert_eq!(seen, [404; 4]);
    }

    #[tokio::test]
    async fn guest_and_roleless_former_owner_list_is_404() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        tx.commit().await.unwrap();
        let guest = owner.clone().with_membership_role(Role::Guest);
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("r"),
            ["photos:read"].into_iter().collect(),
        )
        .with_account_id(owner.account_id().unwrap())
        .with_household_id(home);

        let seen = [
            denied(&h, db, home, &guest, album).await,
            denied(&h, db, home, &roleless, album).await,
        ];

        assert_eq!(seen, [404; 2]);
    }

    #[tokio::test]
    async fn missing_owner_tuple_list_is_404() {
        use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        let tuple = TupleKey::new(
            ObjectRef::new("photos/album", album),
            "owner",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        );
        crate::test_support::engine()
            .write(&mut tx, &owner, &[], &[tuple])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(denied(&h, db, home, &owner, album).await, 404);
    }

    #[tokio::test]
    async fn link_list_is_403() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let (album, _) = three(&h, &mut tx, &owner).await;
        tx.commit().await.unwrap();
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read"].into_iter().collect(),
        )
        .with_household_id(home);

        assert_eq!(denied(&h, db, home, &link, album).await, 403);
    }
}
