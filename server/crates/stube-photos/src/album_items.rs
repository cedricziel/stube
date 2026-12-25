//! What an album holds: adding and removing photos, by the owner and by those the owner lets
//! add. Membership is the `album_items` table, one row for each adder; what a shared album
//! passes on is mirrored in `album_grants` by the curation check.

use std::collections::{BTreeSet, HashMap, HashSet};

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::authz::ObjectRef;
use stube_sdk::events::NewEvent;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, CoreProblem, FieldError, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx,
    Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::albums::{COLLECTION, asset_id, global_id, holds_role};

/// The event type published when an album changes.
pub(crate) const ALBUM_UPDATED: &str = "dev.stube.photos.album.updated";

/// The most items one album holds.
pub(crate) const MAX_ALBUM_ITEMS: usize = 50_000;

/// The most ids one add request names.
pub(crate) const MAX_ADD: usize = 500;

/// Photos to add to an album, by global id.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhotosAddAssets {
    /// 1 to 500 global asset ids, `stube:photos:asset:<uuid>`.
    #[serde(default)]
    pub(crate) assets: Vec<String>,
}

/// Why an id was not added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PhotosSkipReason {
    /// The photo does not exist, is in the trash or the caller cannot view it.
    NotFound,
    /// The caller can view the photo but does not hold it in their library.
    Forbidden,
    /// The album already holds the photo.
    AlreadyPresent,
}

/// An id an add left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct PhotosSkippedAsset {
    pub(crate) id: String,
    pub(crate) reason: PhotosSkipReason,
}

/// What an add did, in the order the request named the ids.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct PhotosAddedAssets {
    pub(crate) added: Vec<String>,
    pub(crate) skipped: Vec<PhotosSkippedAsset>,
}

/// Photos to remove from an album, by global id.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct PhotosRemoveAssets {
    /// 1 to 500 global asset ids, `stube:photos:asset:<uuid>`.
    #[serde(default)]
    pub(crate) assets: Vec<String>,
}

/// Why an id was not removed. One reason covers every case, so an answer never tells a photo
/// the caller cannot see from one the album does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum PhotosRemoveSkipReason {
    /// The album does not show the photo to the caller.
    NotFound,
}

/// An id a removal left alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct PhotosRemoveSkipped {
    pub(crate) id: String,
    pub(crate) reason: PhotosRemoveSkipReason,
}

/// What a removal did, in the order the request named the ids.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ToSchema)]
pub(crate) struct PhotosRemovedAssets {
    pub(crate) removed: Vec<String>,
    pub(crate) skipped: Vec<PhotosRemoveSkipped>,
}

/// [`add`] in its own household transaction, as the route and the tool call it. A route that
/// holds an idempotency `completion` has the replay stored in that transaction, so the items
/// and their replay commit together or not at all.
pub(crate) async fn add_assets(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    album: Uuid,
    request: PhotosAddAssets,
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosAddedAssets, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let added = add(ctx, &mut tx, principal, album, request, MAX_ALBUM_ITEMS).await?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&added).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(added)
}

/// [`remove`] in its own household transaction, with the replay stored in it as for
/// [`add_assets`].
pub(crate) async fn remove_assets(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    album: Uuid,
    request: PhotosRemoveAssets,
    completion: Option<&IdempotencyCompletion>,
) -> Result<PhotosRemovedAssets, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let removed = remove(ctx, &mut tx, principal, album, request).await?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&removed).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(removed)
}

/// Adds the photos `request` names to `album`, up to `max_items`.
///
/// The gate is that of [`readable_album`], then album `add`, and for anyone but the owner an
/// album that is not left behind, else `403`. The album row stays locked until commit, so adds
/// to one album run one after another and the limit holds.
///
/// Each id is classified by what the caller may learn about it, in this order: not a live
/// photo of the household, one the caller has hidden, a clip that its still withholds, or one
/// the caller cannot `view`, is `not-found`; one they can view but do not hold in their
/// `library` is `forbidden`, as is, for a contributor, one they may not pass on (`curate`);
/// only another can be `already-present` or added. A photo the album holds but the caller no
/// longer sees therefore reports why it is invisible, never that the album holds it.
///
/// Only a request that adds something changes anything: the revision, one `Add` activity,
/// `dev.stube.photos.album.updated` and the change are recorded together.
pub(crate) async fn add(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    request: PhotosAddAssets,
    max_items: usize,
) -> Result<PhotosAddedAssets, Problem> {
    let readable = readable_album(ctx, tx, principal, album, true).await?;
    let (account, mine) = (readable.account, readable.mine());
    let authz = ctx.authz()?;
    let object = ObjectRef::new("photos/album", album);
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    if !authz.check(tx, principal, "add", &object).await?
        || (!mine && crate::members::owner_gone(tx, authz, album, readable.owner).await?)
    {
        return Err(forbidden());
    }
    let ids = request.ids()?;
    let (mut outcome, candidates) = classify(ctx, tx, principal, &readable, album, ids).await?;
    if candidates.is_empty() {
        return Ok(outcome);
    }

    // A trashed photo's row takes no room: it shows again only if the photo is restored. The
    // limit counts photos, so one that several people hold counts once.
    let held: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT i.asset_id) FROM album_items i JOIN assets a \
           ON a.household_id = i.household_id AND a.id = i.asset_id \
         WHERE i.album_id = $1 AND a.trashed_at IS NULL",
    )
    .bind(album)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let held = usize::try_from(held).unwrap_or(usize::MAX);
    // Every copy goes in, so that losing one file leaves the photo in the album.
    let rows: Vec<Uuid> = candidates
        .iter()
        .flat_map(|candidate| candidate.copies.iter().copied())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let already: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT asset_id) FROM album_items \
          WHERE album_id = $1 AND asset_id = ANY($2)",
    )
    .bind(album)
    .bind(&rows)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let new = rows
        .len()
        .saturating_sub(usize::try_from(already).unwrap_or(usize::MAX));
    if held.saturating_add(new) > max_items {
        return Err(Problem::module(
            "photos",
            "album-limit",
            StatusCode::CONFLICT,
            "Album full",
        ));
    }
    let inserted = insert_items(tx, album, &rows, account).await?;
    for Candidate { id, shown, .. } in candidates {
        if inserted.contains(&id) && !shown {
            outcome.added.push(asset_id(id)?);
        } else {
            outcome.skipped.push(PhotosSkippedAsset {
                id: asset_id(id)?,
                reason: PhotosSkipReason::AlreadyPresent,
            });
        }
    }
    if !outcome.added.is_empty() {
        let change = Change::new(ActivityType::Add, "assets-added", &outcome.added);
        record(ctx, tx, album, account, change).await?;
        crate::curation::after_add(ctx, tx, album, readable.owner).await?;
    }
    Ok(outcome)
}

/// The gate of a removal, with the album row locked. A removal that leaves someone else's row
/// behind judges the album again, which takes the pairing lock, and that lock comes before the
/// album row. A long pairing run or curation check holds it, so it is taken only for an album
/// that is shared or has more than one adder.
async fn lock_for_removal(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
) -> Result<Readable, Problem> {
    let gate = readable_album(ctx, tx, principal, album, false).await?;
    let mut paired = may_judge_again(ctx, tx, album, gate.owner).await?;
    if paired {
        lock_pairing(tx).await?;
    }
    savepoint(tx, "SAVEPOINT removal").await?;
    let mut readable = readable_album(ctx, tx, principal, album, true).await?;
    // Shared or added to in between: let go of the row and take both in order.
    if !paired && may_judge_again(ctx, tx, album, readable.owner).await? {
        savepoint(tx, "ROLLBACK TO SAVEPOINT removal").await?;
        paired = true;
        lock_pairing(tx).await?;
        readable = readable_album(ctx, tx, principal, album, paired).await?;
    }
    Ok(readable)
}

async fn lock_pairing(tx: &mut HouseholdTx) -> Result<(), Problem> {
    crate::sidecar::lock_pairing(tx)
        .await
        .map_err(|error| Problem::internal(&error))
}

async fn may_judge_again(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    owner: Uuid,
) -> Result<bool, Problem> {
    let several: bool = sqlx::query_scalar(
        "SELECT count(DISTINCT added_by) > 1 FROM album_items WHERE album_id = $1",
    )
    .bind(album)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(several || crate::curation::shared(tx, ctx.authz()?, album, owner).await?)
}

async fn savepoint(tx: &mut HouseholdTx, statement: &'static str) -> Result<(), Problem> {
    sqlx::query(statement)
        .execute(tx.conn())
        .await
        .map(drop)
        .map_err(|error| Problem::internal(&error))
}

/// Takes the photos `request` names out of `album`: no photo, file or permission is touched,
/// only the grants the album itself made.
///
/// The gate is that of [`readable_album`], under the same lock as [`add`]. The owner takes out
/// any photo the album shows them, with every row of the same photo; anyone else only their own
/// rows. A row's photo must be held in the caller's library or, for the owner, be passed on,
/// and be neither in the trash, hidden by the caller (design D8) nor a clip its still
/// withholds. Every other id is `not-found` and left as it is, so the answer never says why.
///
/// Removing a still also deletes the row of its paired clip, if the album holds one and the pair
/// still holds; the clip's id is in neither the answer nor the event. A cover that names a
/// removed photo or clip is cleared, so the cover is the newest held photo again. Only a removal
/// that took something out changes anything: the revision, one `Remove` activity,
/// `dev.stube.photos.album.updated` and the change are recorded together.
pub(crate) async fn remove(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    request: PhotosRemoveAssets,
) -> Result<PhotosRemovedAssets, Problem> {
    let readable = lock_for_removal(ctx, tx, principal, album).await?;
    let (account, mine) = (readable.account, readable.mine());
    let ids = distinct_ids(&request.assets)?;
    // The owner takes out anyone's photo, everyone else only what they added.
    let adder = (!mine).then_some(account);
    let mut shown = shown_items(ctx, tx, principal, album, account, adder, &ids).await?;
    if mine {
        shown.extend(granted_items(ctx, tx, principal, album, account, &ids).await?);
    }
    let mut outcome = PhotosRemovedAssets::default();
    let mut eligible = Vec::new();
    for id in ids {
        if shown.contains(&id) {
            eligible.push(id);
        } else {
            outcome.skipped.push(PhotosRemoveSkipped {
                id: asset_id(id)?,
                reason: PhotosRemoveSkipReason::NotFound,
            });
        }
    }
    if eligible.is_empty() {
        return Ok(outcome);
    }
    let mut copies: Vec<Uuid> = crate::copies::copies_of(tx, ctx.authz()?, principal, &eligible)
        .await?
        .into_values()
        .flatten()
        .collect();
    if mine {
        copies.extend(identical_items(tx, album, &eligible).await?);
    }
    let gone: Vec<Uuid> = sqlx::query_scalar(concat!(
        "DELETE FROM album_items WHERE album_id = $1 \
           AND ($3::uuid IS NULL OR added_by = $3) AND (asset_id = ANY($2) OR asset_id IN ( \
           SELECT a.id FROM m_photos.assets a JOIN m_photos.assets still \
             ON still.household_id = a.household_id AND still.id = a.motion_of \
           WHERE still.id = ANY($2) AND ",
        crate::timeline::pair_holds!("a", "still"),
        ")) RETURNING asset_id"
    ))
    .bind(album)
    .bind(&copies)
    .bind(adder)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let gone: Vec<Uuid> = gone
        .into_iter()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    crate::curation::after_remove(ctx, tx, principal, album, &gone).await?;
    for id in eligible {
        outcome.removed.push(asset_id(id)?);
    }
    let change = Change::new(ActivityType::Remove, "assets-removed", &outcome.removed);
    // A photo someone else still holds in the album stays its cover.
    let cleared: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM unnest($2::uuid[]) AS id WHERE NOT EXISTS ( \
           SELECT 1 FROM album_items i WHERE i.album_id = $1 AND i.asset_id = id)",
    )
    .bind(album)
    .bind(&gone)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    record(ctx, tx, album, account, change.clearing(&cleared)).await?;
    Ok(outcome)
}

/// The ids among `ids` that the caller's own listing of `album` shows, which is what a removal
/// may take out.
pub(crate) async fn shown_items(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    adder: Option<Uuid>,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let held: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT i.asset_id FROM album_items i JOIN m_photos.assets a \
           ON a.household_id = i.household_id AND a.id = i.asset_id \
         WHERE i.album_id = $1 AND i.asset_id = ANY($2) AND a.trashed_at IS NULL \
           AND NOT EXISTS (SELECT 1 FROM m_photos.asset_account_state s \
                            WHERE s.household_id = a.household_id AND s.asset_id = a.id \
                              AND s.account_id = $3 AND s.hidden) \
           AND ($4::uuid IS NULL OR i.added_by = $4)",
    )
    .bind(album)
    .bind(ids)
    .bind(account)
    .bind(adder)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let withheld = withheld_clips(ctx, tx, principal, &held).await?;
    let authz = ctx.authz()?;
    let copies = crate::copies::copies_of(tx, authz, principal, &held).await?;
    let hidden = hidden_among(tx, account, &copies).await?;
    let mut shown = HashSet::new();
    for id in held.into_iter().filter(|id| !hidden.contains(id)) {
        let object = ObjectRef::new("photos/asset", id);
        if !withheld.contains(&id) && authz.check(tx, principal, "library", &object).await? {
            shown.insert(id);
        }
    }
    Ok(shown)
}

/// The ids among `ids` that `album` shows its audience as an item, whoever holds them: the
/// owner is part of that audience.
async fn granted_items(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, Problem> {
    let granted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT i.asset_id FROM album_items i JOIN album_grants g \
           ON g.household_id = i.household_id AND g.album_id = i.album_id \
          AND g.asset_id = i.asset_id \
         WHERE i.album_id = $1 AND i.asset_id = ANY($2)",
    )
    .bind(album)
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let copies = crate::copies::copies_of(tx, ctx.authz()?, principal, &granted).await?;
    let hidden = hidden_among(tx, account, &copies).await?;
    Ok(granted
        .into_iter()
        .filter(|id| !hidden.contains(id))
        .collect())
}

/// The items of `album` that are the same photo as one of `ids`, whoever added them.
async fn identical_items(
    tx: &mut HouseholdTx,
    album: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, Problem> {
    let alike: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT i.asset_id FROM album_items i JOIN assets a \
           ON a.household_id = i.household_id AND a.id = i.asset_id \
         WHERE i.album_id = $1 AND a.content_blake3 IN ( \
           SELECT content_blake3 FROM assets WHERE id = ANY($2))",
    )
    .bind(album)
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let every: Vec<Uuid> = alike.iter().chain(ids).copied().collect();
    let content = crate::curation::content_of(tx, &every).await?;
    let wanted: HashSet<_> = ids.iter().filter_map(|id| content.get(id)).collect();
    Ok(alike
        .into_iter()
        .filter(|id| content.get(id).is_some_and(|own| wanted.contains(own)))
        .collect())
}

/// An album the caller may read: their own, or one shared with them.
pub(crate) struct Readable {
    /// The caller.
    pub(crate) account: Uuid,
    pub(crate) owner: Uuid,
    pub(crate) sort: String,
}

impl Readable {
    pub(crate) fn mine(&self) -> bool {
        self.account == self.owner
    }
}

/// The gate of every read: a household role that may use albums and album `view`, else `404`;
/// a link principal gets `403`. The row is locked until commit when `lock` is set.
pub(crate) async fn readable_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    lock: bool,
) -> Result<Readable, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    crate::state::ensure_member(principal)?;
    if !holds_role(principal) {
        return Err(not_found());
    }
    let account = principal.account_id().ok_or_else(not_found)?.uuid();
    let object = ObjectRef::new("photos/album", album);
    if !ctx.authz()?.check(tx, principal, "view", &object).await? {
        return Err(not_found());
    }
    let statement = if lock {
        "SELECT owner_account, sort FROM albums WHERE id = $1 FOR UPDATE"
    } else {
        "SELECT owner_account, sort FROM albums WHERE id = $1"
    };
    let row: Option<(Uuid, String)> = sqlx::query_as(statement)
        .bind(album)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let (owner, sort) = row.ok_or_else(not_found)?;
    // An owner tuple on an album whose row names someone else is a fault, not a share.
    if owner != account && ctx.authz()?.check(tx, principal, "delete", &object).await? {
        return Err(not_found());
    }
    Ok(Readable {
        account,
        owner,
        sort,
    })
}

/// The gate of every change: [`readable_album`] and the owner row, else `404`. Returns the
/// caller's account and the album's sort.
pub(crate) async fn own_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    lock: bool,
) -> Result<(Uuid, String), Problem> {
    let readable = readable_album(ctx, tx, principal, album, lock).await?;
    if !readable.mine() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok((readable.account, readable.sort))
}

/// The ids among the keys of `copies` of which `account` has hidden any copy.
async fn hidden_among(
    tx: &mut HouseholdTx,
    account: Uuid,
    copies: &HashMap<Uuid, Vec<Uuid>>,
) -> Result<HashSet<Uuid>, Problem> {
    let every: Vec<Uuid> = copies.values().flatten().copied().collect();
    let hidden: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.asset_account_state \
         WHERE asset_id = ANY($1) AND account_id = $2 AND hidden",
    )
    .bind(&every)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    Ok(copies
        .iter()
        .filter(|(_, all)| all.iter().any(|copy| hidden.contains(copy)))
        .map(|(id, _)| *id)
        .collect())
}

/// The Live Photo clips among `ids` that a live still the caller holds withholds, as in the
/// timeline: the clip is not an asset of its own in an album, so it is not counted, covered,
/// listed or added.
async fn withheld_clips(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let authz = ctx.authz()?;
    let pairs: Vec<(Uuid, Uuid)> = sqlx::query_as(concat!(
        "SELECT a.id, a.motion_of FROM m_photos.assets a \
         JOIN m_photos.assets still \
           ON still.household_id = a.household_id AND still.id = a.motion_of \
         WHERE a.id = ANY($1) AND a.trashed_at IS NULL AND still.trashed_at IS NULL AND ",
        crate::timeline::pair_holds!("a", "still")
    ))
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut withheld = HashSet::new();
    for (clip, still) in pairs {
        let object = ObjectRef::new("photos/asset", still);
        if authz.check(tx, principal, "library", &object).await? {
            withheld.insert(clip);
        }
    }
    Ok(withheld)
}

/// A photo to add.
struct Candidate {
    id: Uuid,
    copies: Vec<Uuid>,
    /// The album shows it already, as someone else's: the caller's row is stored, so that it
    /// stays when theirs goes, and nothing new appears.
    shown: bool,
}

/// The candidates whose photo the album shows to its audience.
async fn already_shown(
    tx: &mut HouseholdTx,
    album: Uuid,
    candidates: &[Candidate],
) -> Result<HashSet<Uuid>, Problem> {
    let ids: Vec<Uuid> = candidates.iter().map(|candidate| candidate.id).collect();
    let granted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT g.asset_id FROM album_grants g \
           JOIN assets a ON a.household_id = g.household_id AND a.id = g.asset_id \
          WHERE g.album_id = $1 AND (g.asset_id = ANY($2) OR a.content_blake3 IN ( \
            SELECT content_blake3 FROM assets WHERE id = ANY($2)))",
    )
    .bind(album)
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if granted.is_empty() {
        return Ok(HashSet::new());
    }
    let every: Vec<Uuid> = ids.iter().chain(&granted).copied().collect();
    let content = crate::curation::content_of(tx, &every).await?;
    let shown: HashSet<_> = granted.iter().filter_map(|id| content.get(id)).collect();
    Ok(ids
        .into_iter()
        // The asset itself first: an unread hash has no content to compare.
        .filter(|id| granted.contains(id) || content.get(id).is_some_and(|own| shown.contains(own)))
        .collect())
}

async fn may_curate(
    tx: &mut HouseholdTx,
    authz: &dyn stube_sdk::authz::Authz,
    principal: &Principal,
    copies: &[Uuid],
) -> Result<bool, Problem> {
    for copy in copies {
        let object = ObjectRef::new("photos/asset", *copy);
        if authz.check(tx, principal, "curate", &object).await? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Sorts `ids` into the ones to add and the ones to skip, each skipped with the reason the
/// caller may learn (see [`add`]).
async fn classify(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    readable: &Readable,
    album: Uuid,
    ids: Vec<Uuid>,
) -> Result<(PhotosAddedAssets, Vec<Candidate>), Problem> {
    let account = readable.account;
    let authz = ctx.authz()?;
    let live: HashSet<Uuid> =
        sqlx::query_scalar("SELECT id FROM assets WHERE id = ANY($1) AND trashed_at IS NULL")
            .bind(&ids)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
            .into_iter()
            .collect();
    let mut copies = crate::copies::copies_of(tx, authz, principal, &ids).await?;
    // The caller's own hidden photos are left out of albums (design D8): as a photo that is
    // not there, whether or not the album holds it. Hiding one copy hides the photo.
    let hidden = hidden_among(tx, account, &copies).await?;
    let withheld = withheld_clips(ctx, tx, principal, &ids).await?;
    let every: Vec<Uuid> = copies.values().flatten().copied().collect();
    // Only the caller's own rows: someone else's must not keep theirs out, or tell them
    // about a photo the album does not show.
    let present: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM album_items \
          WHERE album_id = $1 AND asset_id = ANY($2) AND added_by = $3",
    )
    .bind(album)
    .bind(&every)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    let mut outcome = PhotosAddedAssets::default();
    let mut candidates = Vec::new();
    for id in ids {
        let object = ObjectRef::new("photos/asset", id);
        let copies = copies.remove(&id).unwrap_or_else(|| vec![id]);
        let reason = if !live.contains(&id) || hidden.contains(&id) || withheld.contains(&id) {
            Some(PhotosSkipReason::NotFound)
        } else if authz.check(tx, principal, "library", &object).await? {
            // A contributor publishes to someone else's audience, which takes the right to
            // pass the photo on.
            if !readable.mine() && !may_curate(tx, authz, principal, &copies).await? {
                Some(PhotosSkipReason::Forbidden)
            } else {
                copies
                    .iter()
                    .any(|copy| present.contains(copy))
                    .then_some(PhotosSkipReason::AlreadyPresent)
            }
        } else if authz.check(tx, principal, "view", &object).await? {
            Some(PhotosSkipReason::Forbidden)
        } else {
            Some(PhotosSkipReason::NotFound)
        };
        match reason {
            Some(reason) => outcome.skipped.push(PhotosSkippedAsset {
                id: asset_id(id)?,
                reason,
            }),
            None => candidates.push(Candidate {
                id,
                copies,
                shown: false,
            }),
        }
    }
    let shown = already_shown(tx, album, &candidates).await?;
    for candidate in &mut candidates {
        candidate.shown = shown.contains(&candidate.id);
    }
    Ok((outcome, candidates))
}

/// What changed an album's items: the activity it records, the `change` its event names and the
/// photos it names, and the rows whose cover, if one of them is it, it clears.
struct Change<'a> {
    kind: ActivityType,
    name: &'static str,
    assets: &'a [String],
    cleared: &'a [Uuid],
}

impl<'a> Change<'a> {
    fn new(kind: ActivityType, name: &'static str, assets: &'a [String]) -> Self {
        Self {
            kind,
            name,
            assets,
            cleared: &[],
        }
    }

    fn clearing(self, cleared: &'a [Uuid]) -> Self {
        Self { cleared, ..self }
    }
}

/// The activity of a `kind` of change to the album's items: the album is its object and its
/// target, and, for a kind that leaves something (`Remove`), the album is also its origin. An
/// add has no origin.
fn activity(kind: ActivityType, actor: GlobalId, album: &GlobalId) -> NewActivity {
    let activity = NewActivity::new(kind, actor, album.clone()).target(album.clone());
    if kind.requires_origin() {
        activity.origin(album.clone())
    } else {
        activity
    }
}

/// What a change to the album's items leaves behind: the revision (and a cover that is gone),
/// one activity, the event and the change, the change last so the collection's counter stays
/// locked until commit.
async fn record(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    change: Change<'_>,
) -> Result<(), Problem> {
    let revision: i64 = sqlx::query_scalar(
        "UPDATE albums SET revision = core.next_version(revision), updated_at = now(), \
                cover_asset_id = CASE WHEN cover_asset_id = ANY($2) THEN NULL ELSE cover_asset_id END \
         WHERE id = $1 RETURNING revision",
    )
    .bind(album)
    .bind(change.cleared)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let global = global_id(album)?;
    let actor = GlobalId::from_parts("core", "account", account)
        .map_err(|error| Problem::internal(&error))?;
    ctx.activity()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, activity(change.kind, actor, &global))
        .await
        .map_err(|error| Problem::internal(&error))?;
    let data = serde_json::json!({
        "revision": revision,
        "change": change.name,
        "assets": change.assets,
    });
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

/// Inserts the photos not yet in the album and returns the ones it inserted. A row that a
/// racing writer put there first is left alone, so the answer never claims it.
async fn insert_items(
    tx: &mut HouseholdTx,
    album: Uuid,
    candidates: &[Uuid],
    account: Uuid,
) -> Result<HashSet<Uuid>, Problem> {
    let inserted = sqlx::query_scalar(
        "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
         SELECT core.current_household(), $1, a, $3 FROM unnest($2::uuid[]) AS a \
         ON CONFLICT (household_id, album_id, asset_id, added_by) DO NOTHING RETURNING asset_id",
    )
    .bind(album)
    .bind(candidates)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(inserted.into_iter().collect())
}

impl PhotosAddAssets {
    /// Reads a request body, as the route and the tool both do.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
    }

    /// The distinct photo ids, in the order the request first names them.
    fn ids(&self) -> Result<Vec<Uuid>, Problem> {
        distinct_ids(&self.assets)
    }
}

impl PhotosRemoveAssets {
    /// Reads a request body, as the route and the tool both do.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
    }
}

/// The photo a global id `stube:photos:asset:<uuid>` names, or `None` for any other text.
pub(crate) fn asset_uuid(id: &str) -> Option<Uuid> {
    let id = id.parse::<GlobalId>().ok()?;
    (id.module() == "photos" && id.type_name() == "asset").then(|| id.uuid())
}

/// The distinct photo ids `assets` names, in the order it first names them: 1 to [`MAX_ADD`]
/// global photo ids, else a validation problem that points at what is wrong.
fn distinct_ids(assets: &[String]) -> Result<Vec<Uuid>, Problem> {
    if assets.is_empty() || assets.len() > MAX_ADD {
        return Err(Problem::validation([FieldError::new(
            "/assets",
            format!("name 1 to {MAX_ADD} photos"),
        )]));
    }
    let mut seen = HashSet::new();
    let mut ids = Vec::new();
    let mut faults = Vec::new();
    for (index, id) in assets.iter().enumerate() {
        match asset_uuid(id) {
            Some(id) => {
                if seen.insert(id) {
                    ids.push(id);
                }
            }
            None => faults.push(FieldError::new(
                format!("/assets/{index}"),
                "a photo is `stube:photos:asset:<uuid>`",
            )),
        }
    }
    if faults.is_empty() {
        Ok(ids)
    } else {
        Err(Problem::validation(faults))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use stube_db::Db;
    use stube_db::testing::TestDb;
    use stube_sdk::activity::ActivityType;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::principal::{Jti, PrincipalKind, Role};
    use stube_sdk::{ChangeKind, HouseholdId};

    use super::*;
    use crate::albums::tests::{Harness, album_of, global_asset, harness, status};
    use crate::http::tests::asset;
    use crate::test_support::{begin, household, member, migrated, wait_for_lock_waiter};

    const LIMIT: usize = MAX_ALBUM_ITEMS;

    struct World {
        test_db: TestDb,
        home: HouseholdId,
        owner: Principal,
        h: Harness,
    }

    async fn world() -> World {
        let test_db = migrated().await;
        let home = household(test_db.db(), "A").await;
        let owner = member(test_db.db(), home, "member").await;
        let h = harness(test_db.db());
        World {
            test_db,
            home,
            owner,
            h,
        }
    }

    fn body(ids: &[Uuid]) -> PhotosAddAssets {
        PhotosAddAssets {
            assets: ids.iter().map(|id| global_asset(*id)).collect(),
        }
    }

    impl World {
        fn db(&self) -> &Db {
            self.test_db.db()
        }

        async fn album(&self) -> Uuid {
            let mut tx = begin(self.db(), self.home).await;
            let id = album_of(&self.h, &mut tx, &self.owner, "Trip").await;
            tx.commit().await.unwrap();
            id
        }

        /// A photo `who` holds, and the file it comes from.
        async fn photo_of(&self, who: &Principal) -> (Uuid, Uuid) {
            let mut tx = begin(self.db(), self.home).await;
            let file = Uuid::now_v7();
            let id = asset(&mut tx, who, file, "2026-07-12 10:00:00").await;
            tx.commit().await.unwrap();
            (id, file)
        }

        /// Hides `photo` for `who`, as their own state.
        async fn hide(&self, photo: Uuid, who: &Principal) {
            let mut tx = begin(self.db(), self.home).await;
            crate::albums::tests::hide(&mut tx, photo, who).await;
            tx.commit().await.unwrap();
        }

        async fn photo(&self) -> Uuid {
            self.photo_of(&self.owner).await.0
        }

        /// One add in its own committed transaction, as the route runs it.
        async fn add_with(
            &self,
            who: &Principal,
            album: Uuid,
            request: PhotosAddAssets,
            limit: usize,
        ) -> Result<PhotosAddedAssets, Problem> {
            let mut tx = begin(self.db(), self.home).await;
            let added = add(&self.h.ctx, &mut tx, who, album, request, limit).await?;
            tx.commit().await.unwrap();
            Ok(added)
        }

        async fn add(&self, album: Uuid, ids: &[Uuid]) -> Result<PhotosAddedAssets, Problem> {
            self.add_with(&self.owner, album, body(ids), LIMIT).await
        }

        async fn rows(&self, album: Uuid) -> i64 {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query_scalar("SELECT count(*) FROM album_items WHERE album_id = $1")
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        async fn revision(&self, album: Uuid) -> i64 {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query_scalar("SELECT revision FROM albums WHERE id = $1")
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        fn activities(&self) -> Vec<(ActivityType, Uuid, Option<Uuid>)> {
            self.h
                .activity
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|a| {
                    (
                        a.kind,
                        a.object.uuid(),
                        a.target.as_ref().map(GlobalId::uuid),
                    )
                })
                .collect()
        }

        /// What each recorded activity names as the object, the target and the origin.
        fn shapes(&self) -> Vec<(ActivityType, Uuid, Option<Uuid>, Option<Uuid>)> {
            self.h
                .activity
                .0
                .lock()
                .unwrap()
                .iter()
                .map(|a| {
                    (
                        a.kind,
                        a.object.uuid(),
                        a.target.as_ref().map(GlobalId::uuid),
                        a.origin.as_ref().map(GlobalId::uuid),
                    )
                })
                .collect()
        }

        fn updates(&self) -> Vec<NewEvent> {
            self.h
                .events
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|event| event.type_ == ALBUM_UPDATED)
                .cloned()
                .collect()
        }

        fn updated_changes(&self) -> usize {
            self.h
                .changes
                .0
                .lock()
                .unwrap()
                .iter()
                .flat_map(|(_, changes)| changes)
                .filter(|(_, kind)| *kind == ChangeKind::Updated)
                .count()
        }
    }

    fn skipped(id: Uuid, reason: PhotosSkipReason) -> PhotosSkippedAsset {
        PhotosSkippedAsset {
            id: global_asset(id),
            reason,
        }
    }

    async fn trash(w: &World, photo: Uuid) {
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Removes `who`'s `viewer` tuple on `file`: they lose `library` and `view` of its photos.
    async fn revoke_file(w: &World, who: &Principal, file: Uuid) {
        let viewer = TupleKey::new(
            ObjectRef::new("files/file", file),
            "viewer",
            SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
        );
        let mut tx = begin(w.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, who, &[], &[viewer])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A direct `viewer` tuple on the photo: `view` without `library`.
    async fn share_view(w: &World, photo: Uuid, to: &Principal) {
        let viewer = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("photos/asset", photo),
            "viewer",
            SubjectRef::new("core/account", to.account_id().unwrap().uuid()),
        ));
        let mut tx = begin(w.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, to, &[viewer], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// Two photos of the owner with the same content.
    async fn twins(w: &World) -> (Uuid, Uuid) {
        let (first, second) = (w.photo().await, w.photo().await);
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET content_blake3 = $2 WHERE id = ANY($1)")
            .bind(vec![first, second])
            .bind(vec![1u8; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (first, second)
    }

    #[tokio::test]
    async fn add_holds_every_copy() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = twins(&w).await;

        let added = w.add(album, &[second]).await.unwrap();

        assert_eq!(added.added, [global_asset(second)]);
        assert_eq!(w.rows(album).await, 2);
        let again = w.add(album, &[first]).await.unwrap();
        assert_eq!(
            again.skipped,
            [skipped(first, PhotosSkipReason::AlreadyPresent)]
        );
        assert_eq!(w.revision(album).await, 2);
    }

    #[tokio::test]
    async fn add_of_a_held_photo_writes_nothing_for_a_new_copy() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = twins(&w).await;
        let mut tx = begin(w.db(), w.home).await;
        crate::albums::tests::item(&mut tx, album, first, &w.owner).await;
        tx.commit().await.unwrap();

        let added = w.add(album, &[second]).await.unwrap();

        assert_eq!(
            added.skipped,
            [skipped(second, PhotosSkipReason::AlreadyPresent)]
        );
        assert_eq!(w.rows(album).await, 1);
    }

    #[tokio::test]
    async fn add_of_every_copy_grants_nobody_access() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = twins(&w).await;
        let other = member(w.db(), w.home, "member").await;

        w.add(album, &[first]).await.unwrap();

        let mut tx = begin(w.db(), w.home).await;
        for id in [first, second] {
            let object = ObjectRef::new("photos/asset", id);
            let may =
                w.h.ctx
                    .authz()
                    .unwrap()
                    .check(&mut tx, &other, "view", &object)
                    .await
                    .unwrap();
            assert!(!may);
        }
    }

    /// A photo of someone else with the content of one of the owner's.
    async fn stranger_twin(w: &World, mine: Uuid, content: u8) -> (Uuid, Uuid) {
        let other = member(w.db(), w.home, "member").await;
        let (theirs, file) = w.photo_of(&other).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET content_blake3 = $2 WHERE id = ANY($1)")
            .bind(vec![mine, theirs])
            .bind(vec![content; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        (theirs, file)
    }

    /// Puts `photo` in `album` as `who`'s, granted to the audience when `shown`.
    async fn row_of(w: &World, album: Uuid, photo: Uuid, who: &Principal, shown: bool) {
        let mut tx = begin(w.db(), w.home).await;
        crate::albums::tests::item(&mut tx, album, photo, who).await;
        if shown {
            sqlx::query(
                "INSERT INTO album_grants (household_id, album_id, asset_id) \
                 VALUES (core.current_household(), $1, $2) ON CONFLICT DO NOTHING",
            )
            .bind(album)
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_visible_copy_is_stored_and_answers_already_present() {
        let w = world().await;
        let album = w.album().await;
        let mine = w.photo().await;
        let (theirs, _) = stranger_twin(&w, mine, 7).await;
        let other = member(w.db(), w.home, "member").await;
        row_of(&w, album, theirs, &other, true).await;

        for _ in 0..2 {
            let added = w.add(album, &[mine]).await.unwrap();

            assert_eq!(
                added.skipped,
                [skipped(mine, PhotosSkipReason::AlreadyPresent)]
            );
            assert_eq!(w.rows(album).await, 2);
        }
        assert_eq!(w.revision(album).await, 1);
    }

    #[tokio::test]
    async fn unseen_copy_is_not_revealed() {
        let w = world().await;
        let album = w.album().await;
        let mine = w.photo().await;
        let (theirs, _) = stranger_twin(&w, mine, 7).await;
        let other = member(w.db(), w.home, "member").await;
        row_of(&w, album, theirs, &other, false).await;
        // The very asset, in the album as someone else's and not shown.
        let second = w.photo().await;
        row_of(&w, album, second, &other, false).await;

        let added = w.add(album, &[mine, second]).await.unwrap();

        assert_eq!(added.added, [global_asset(mine), global_asset(second)]);
        assert_eq!(w.rows(album).await, 4);
    }

    #[tokio::test]
    async fn a_shown_photo_with_an_unread_hash_is_already_present() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET content_blake3 = NULL WHERE id = $1")
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let other = member(w.db(), w.home, "member").await;
        row_of(&w, album, photo, &other, true).await;

        let added = w.add(album, &[photo]).await.unwrap();

        assert_eq!(
            added.skipped,
            [skipped(photo, PhotosSkipReason::AlreadyPresent)]
        );
    }

    #[tokio::test]
    async fn each_adder_keeps_their_row_when_a_copy_leaves() {
        let w = world().await;
        let (first, second) = (w.album().await, w.album().await);
        let bob = member(w.db(), w.home, "member").await;
        let carol = member(w.db(), w.home, "member").await;
        let (leaving, file_x) = w.photo_of(&w.owner).await;
        let (staying, file_y) = w.photo_of(&w.owner).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET content_blake3 = $2, space_id = $3 WHERE id = ANY($1)")
            .bind(vec![leaving, staying])
            .bind(vec![9u8; 32])
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
        let viewers: Vec<TupleWrite> = [file_x, file_y]
            .iter()
            .flat_map(|file| {
                [&bob, &carol].map(|who| {
                    TupleWrite::permanent(TupleKey::new(
                        ObjectRef::new("files/file", *file),
                        "viewer",
                        SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
                    ))
                })
            })
            .collect();
        crate::test_support::engine()
            .write(&mut tx, &w.owner, &viewers, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        // In the second album Bob holds the staying copy already, and Carol does not.
        for album in [first, second] {
            row_of(&w, album, leaving, &bob, false).await;
            row_of(&w, album, leaving, &carol, false).await;
        }
        row_of(&w, second, staying, &bob, false).await;
        trash(&w, leaving).await;

        let mut tx = begin(w.db(), w.home).await;
        crate::handover::hand_over(&w.h.ctx, &mut tx, &[leaving])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let mut both = [bob, carol].map(|who| who.account_id().unwrap().uuid());
        both.sort_unstable();
        for album in [first, second] {
            let mut tx = begin(w.db(), w.home).await;
            let adders: Vec<Uuid> = sqlx::query_scalar(
                "SELECT added_by FROM album_items WHERE album_id = $1 AND asset_id = $2 \
                 ORDER BY added_by",
            )
            .bind(album)
            .bind(staying)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            assert_eq!(adders, both);
        }
    }

    async fn tuple(w: &World, album: Uuid, relation: &'static str, who: &Principal, on: bool) {
        let key = TupleKey::new(
            ObjectRef::new("photos/album", album),
            relation,
            SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
        );
        let mut tx = begin(w.db(), w.home).await;
        let (write, delete) = if on {
            (vec![TupleWrite::permanent(key)], vec![])
        } else {
            (vec![], vec![key])
        };
        crate::test_support::engine()
            .write(&mut tx, &w.owner, &write, &delete)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// A household member who may add to `album`.
    async fn contributor(w: &World, album: Uuid) -> Principal {
        let who = member(w.db(), w.home, "member").await;
        tuple(w, album, "contributor", &who, true).await;
        who
    }

    /// A photo `who` holds and may pass on.
    async fn own_photo(w: &World, who: &Principal) -> Uuid {
        let (photo, file) = w.photo_of(who).await;
        let editor = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("files/file", file),
            "editor",
            SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
        ));
        let mut tx = begin(w.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, who, &[editor], &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        photo
    }

    async fn add_as(
        w: &World,
        who: &Principal,
        album: Uuid,
        ids: &[Uuid],
    ) -> Result<PhotosAddedAssets, Problem> {
        w.add_with(who, album, body(ids), LIMIT).await
    }

    async fn remove_as(
        w: &World,
        who: &Principal,
        album: Uuid,
        ids: &[Uuid],
    ) -> Result<PhotosRemovedAssets, Problem> {
        let mut tx = begin(w.db(), w.home).await;
        let request = PhotosRemoveAssets {
            assets: ids.iter().map(|id| global_asset(*id)).collect(),
        };
        let removed = remove(&w.h.ctx, &mut tx, who, album, request).await?;
        tx.commit().await.unwrap();
        Ok(removed)
    }

    /// The accounts with a row for `photo` in `album`, sorted.
    async fn adders(w: &World, album: Uuid, photo: Uuid) -> Vec<Uuid> {
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query_scalar(
            "SELECT added_by FROM album_items WHERE album_id = $1 AND asset_id = $2 \
             ORDER BY added_by",
        )
        .bind(album)
        .bind(photo)
        .fetch_all(tx.conn())
        .await
        .unwrap()
    }

    fn id_of(who: &Principal) -> Uuid {
        who.account_id().unwrap().uuid()
    }

    #[tokio::test]
    async fn contributor_adds_own_photo() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let photo = own_photo(&w, &bob).await;

        let added = add_as(&w, &bob, album, &[photo]).await.unwrap();

        assert_eq!(added.added, [global_asset(photo)]);
        assert_eq!(adders(&w, album, photo).await, [id_of(&bob)]);
        assert_eq!(w.revision(album).await, 2);
    }

    #[tokio::test]
    async fn viewer_add_is_forbidden() {
        let w = world().await;
        let album = w.album().await;
        let carol = member(w.db(), w.home, "member").await;
        tuple(&w, album, "viewer", &carol, true).await;
        let photo = own_photo(&w, &carol).await;
        let stranger = member(w.db(), w.home, "member").await;

        assert_eq!(
            status(&add_as(&w, &carol, album, &[photo]).await.unwrap_err()),
            403
        );
        assert_eq!(
            status(&add_as(&w, &stranger, album, &[photo]).await.unwrap_err()),
            404
        );
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn view_only_photo_is_skipped() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let seen = own_photo(&w, &w.owner).await;
        share_view(&w, seen, &bob).await;
        // In Bob's library through a file they may look at, not pass on.
        let held = w.photo_of(&bob).await.0;

        let added = add_as(&w, &bob, album, &[seen, held]).await.unwrap();

        assert_eq!(
            added.skipped,
            [
                skipped(seen, PhotosSkipReason::Forbidden),
                skipped(held, PhotosSkipReason::Forbidden)
            ]
        );
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn left_behind_album_takes_no_photo() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let photo = own_photo(&w, &bob).await;
        tuple(&w, album, "owner", &w.owner, false).await;

        assert_eq!(
            status(&add_as(&w, &bob, album, &[photo]).await.unwrap_err()),
            403
        );
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn contributor_cannot_remove_others_photos() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let carol = contributor(&w, album).await;
        let owners = own_photo(&w, &w.owner).await;
        let carols = own_photo(&w, &carol).await;
        row_of(&w, album, owners, &w.owner, true).await;
        row_of(&w, album, carols, &carol, true).await;

        let removed = remove_as(&w, &bob, album, &[owners, carols]).await.unwrap();

        assert_eq!(removed.removed, Vec::<String>::new());
        assert_eq!(removed.skipped.len(), 2);
        assert_eq!(w.rows(album).await, 2);
    }

    #[tokio::test]
    async fn owner_removes_every_copy() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let carol = contributor(&w, album).await;
        let bobs = own_photo(&w, &bob).await;
        let (carols, _) = stranger_twin(&w, bobs, 7).await;
        row_of(&w, album, bobs, &bob, true).await;
        row_of(&w, album, carols, &carol, false).await;

        let removed = remove_as(&w, &w.owner, album, &[bobs]).await.unwrap();

        assert_eq!(removed.removed, [global_asset(bobs)]);
        assert_eq!(w.rows(album).await, 0);
        let mut tx = begin(w.db(), w.home).await;
        let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM album_grants")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(grants, 0);
    }

    #[tokio::test]
    async fn viewer_again_removes_their_own() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let carol = contributor(&w, album).await;
        let photo = own_photo(&w, &bob).await;
        row_of(&w, album, photo, &bob, true).await;
        row_of(&w, album, photo, &carol, false).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE albums SET cover_asset_id = $2 WHERE id = $1")
            .bind(album)
            .bind(photo)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        tuple(&w, album, "contributor", &bob, false).await;
        tuple(&w, album, "viewer", &bob, true).await;

        let removed = remove_as(&w, &bob, album, &[photo]).await.unwrap();

        assert_eq!(removed.removed, [global_asset(photo)]);
        assert_eq!(adders(&w, album, photo).await, [id_of(&carol)]);
        // The photo is still in the album, so it stays the cover.
        let mut tx = begin(w.db(), w.home).await;
        let cover: Option<Uuid> =
            sqlx::query_scalar("SELECT cover_asset_id FROM albums WHERE id = $1")
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(cover, Some(photo));
    }

    #[tokio::test]
    async fn only_a_shared_album_removal_waits_for_pairing() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        let mut pairing = begin(w.db(), w.home).await;
        crate::sidecar::lock_pairing(&mut pairing).await.unwrap();

        let named = [photo];
        let removal = remove_as(&w, &w.owner, album, &named);
        let removed = tokio::time::timeout(Duration::from_secs(10), removal)
            .await
            .expect("an album nobody shares does not wait")
            .unwrap();

        assert_eq!(removed.removed, [global_asset(photo)]);
    }

    #[tokio::test]
    async fn an_identical_photo_takes_over_without_a_gap() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let carol = contributor(&w, album).await;
        let bobs = own_photo(&w, &bob).await;
        let carols = own_photo(&w, &carol).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET content_blake3 = $2 WHERE id = ANY($1)")
            .bind(vec![bobs, carols])
            .bind(vec![5u8; 32])
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        add_as(&w, &bob, album, &[bobs]).await.unwrap();
        row_of(&w, album, carols, &carol, false).await;

        remove_as(&w, &bob, album, &[bobs]).await.unwrap();

        // No job has run: the removal itself handed the photo over to Carol's.
        let mut tx = begin(w.db(), w.home).await;
        let granted: Vec<Uuid> = sqlx::query_scalar("SELECT asset_id FROM album_grants")
            .fetch_all(tx.conn())
            .await
            .unwrap();
        assert_eq!(granted, [carols]);
        let object = ObjectRef::new("photos/asset", carols);
        assert!(
            crate::test_support::engine()
                .check(&mut tx, &bob, "view", &object)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn a_photo_two_people_hold_is_read_once() {
        let w = world().await;
        let album = w.album().await;
        let bob = contributor(&w, album).await;
        let shared = own_photo(&w, &w.owner).await;
        let other = own_photo(&w, &w.owner).await;
        row_of(&w, album, shared, &w.owner, true).await;
        row_of(&w, album, shared, &bob, true).await;
        row_of(&w, album, other, &w.owner, true).await;

        let every = crate::albums::AlbumsQuery {
            filter: Some("all".to_owned()),
            ..Default::default()
        };
        for who in [&w.owner, &bob] {
            let mut tx = begin(w.db(), w.home).await;
            let (mut seen, sizes) =
                crate::album_listing::tests::walk(&w.h, &mut tx, who, album, 1).await;
            seen.sort_unstable();
            assert_eq!(seen, [global_asset(shared), global_asset(other)]);
            assert_eq!(sizes, [1, 1]);
            let cards = crate::albums::list(&w.h.ctx, &mut tx, who, &every, 1000)
                .await
                .unwrap();
            assert_eq!(cards.items[0].count, 2);
            assert_eq!(cards.items[0].cover, Some(global_asset(other)));
        }
        // Two photos fill an album of two, however many rows hold them.
        let third = own_photo(&w, &w.owner).await;
        let full = w.add_with(&w.owner, album, body(&[third]), 2).await;
        assert_eq!(status(&full.unwrap_err()), 409);
        let fits = w.add_with(&w.owner, album, body(&[third]), 3).await;
        assert_eq!(fits.unwrap().added, [global_asset(third)]);
    }

    #[tokio::test]
    async fn naming_an_unheld_twin_does_not_add_it() {
        let w = world().await;
        for (content, state) in [(7, "live"), (8, "trashed"), (9, "unknown")] {
            let album = w.album().await;
            let mine = w.photo().await;
            let mut theirs = stranger_twin(&w, mine, content).await.0;
            match state {
                "trashed" => trash(&w, theirs).await,
                "unknown" => theirs = Uuid::now_v7(),
                _ => {}
            }

            let added = w
                .add_with(&w.owner, album, body(&[mine, theirs]), 1)
                .await
                .unwrap();

            assert_eq!(added.added, [global_asset(mine)], "{state}");
            assert_eq!(
                added.skipped,
                [skipped(theirs, PhotosSkipReason::NotFound)],
                "{state}"
            );
            assert_eq!(w.rows(album).await, 1, "{state}");
        }
    }

    #[tokio::test]
    async fn a_row_of_a_photo_no_longer_held_does_not_make_the_twin_present() {
        let w = world().await;
        let album = w.album().await;
        let mine = w.photo().await;
        let (theirs, _) = stranger_twin(&w, mine, 7).await;
        let mut tx = begin(w.db(), w.home).await;
        crate::albums::tests::item(&mut tx, album, theirs, &w.owner).await;
        tx.commit().await.unwrap();

        let added = w.add(album, &[mine, theirs]).await.unwrap();

        assert_eq!(added.added, [global_asset(mine)]);
        assert_eq!(w.rows(album).await, 2);
    }

    /// An unheld clip paired to the owner's still must not turn it into another item.
    #[tokio::test]
    async fn naming_an_unheld_clip_keeps_the_stills_copies() {
        let w = world().await;
        let album = w.album().await;
        let (still, plain) = twins(&w).await;
        let other = member(w.db(), w.home, "member").await;
        let (clip, _) = w.photo_of(&other).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET space_id = $2, file_etag = 'e' WHERE id = $1")
            .bind(still)
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE assets c SET kind = 'video', motion_of = $2, content_blake3 = $3, \
               space_id = s.space_id, folder_path = s.folder_path, file_etag = 'e', \
               state = 'ready' FROM assets s WHERE s.id = $2 AND c.id = $1",
        )
        .bind(clip)
        .bind(still)
        .bind(vec![9u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        w.add(album, &[still, clip]).await.unwrap();

        let mut tx = begin(w.db(), w.home).await;
        let mut held: Vec<Uuid> =
            sqlx::query_scalar("SELECT asset_id FROM album_items WHERE album_id = $1")
                .bind(album)
                .fetch_all(tx.conn())
                .await
                .unwrap();
        held.sort_unstable();
        let mut expected = vec![still, plain];
        expected.sort_unstable();
        assert_eq!(held, expected);
    }

    /// Rows of trashed photos come back with them, and until then take no room.
    #[tokio::test]
    async fn a_trashed_photo_takes_no_room() {
        let w = world().await;
        let album = w.album().await;
        let (old, new) = (w.photo().await, w.photo().await);
        w.add(album, &[old]).await.unwrap();
        trash(&w, old).await;

        let added = w.add_with(&w.owner, album, body(&[new]), 1).await.unwrap();

        assert_eq!(added.added, [global_asset(new)]);
    }

    #[tokio::test]
    async fn remove_drops_every_copy() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = twins(&w).await;
        let kept = w.photo().await;
        w.add(album, &[first, kept]).await.unwrap();
        w.set_cover(album, second).await;

        let gone = w.remove(album, &[first]).await;

        assert_eq!(gone.removed, [global_asset(first)]);
        assert_eq!(w.rows(album).await, 1);
        assert_eq!(w.cover_column(album).await, None);
    }

    #[tokio::test]
    async fn non_owner_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let (first, _) = twins(&w).await;
        let other = member(w.db(), w.home, "member").await;
        w.add(album, &[first]).await.unwrap();

        let added = w.add_with(&other, album, body(&[first]), LIMIT).await;
        let removed = w.remove_with(&other, album, &[first]).await;

        assert_eq!(status(&added.unwrap_err()), 404);
        assert_eq!(status(&removed.unwrap_err()), 404);
        assert_eq!(w.rows(album).await, 2);
    }

    #[tokio::test]
    async fn add_skips_invisible_as_not_found() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;
        let mine = w.photo().await;
        let theirs = w.photo_of(&other).await.0;
        let unknown = Uuid::now_v7();

        let result = w.add(album, &[mine, theirs, unknown]).await.unwrap();

        assert_eq!(result.added, [global_asset(mine)]);
        assert_eq!(
            result.skipped,
            [
                skipped(theirs, PhotosSkipReason::NotFound),
                skipped(unknown, PhotosSkipReason::NotFound)
            ]
        );
        assert_eq!(w.rows(album).await, 1);
    }

    #[tokio::test]
    async fn view_only_asset_add_is_skipped_forbidden() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;
        let theirs = w.photo_of(&other).await.0;
        share_view(&w, theirs, &w.owner).await;

        let result = w.add(album, &[theirs]).await.unwrap();

        assert_eq!(result.added, Vec::<String>::new());
        assert_eq!(
            result.skipped,
            [skipped(theirs, PhotosSkipReason::Forbidden)]
        );
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn trashed_asset_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        trash(&w, photo).await;

        let result = w.add(album, &[photo]).await.unwrap();

        assert_eq!(result.skipped, [skipped(photo, PhotosSkipReason::NotFound)]);
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn already_present_is_skipped() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = (w.photo().await, w.photo().await);
        w.add(album, &[first]).await.unwrap();

        let result = w.add(album, &[first, second]).await.unwrap();

        assert_eq!(result.added, [global_asset(second)]);
        assert_eq!(
            result.skipped,
            [skipped(first, PhotosSkipReason::AlreadyPresent)]
        );
        assert_eq!(w.rows(album).await, 2);
    }

    #[tokio::test]
    async fn duplicate_ids_in_request_add_once() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;

        let result = w.add(album, &[photo, photo]).await.unwrap();

        assert_eq!(result.added, [global_asset(photo)]);
        assert_eq!(result.skipped, Vec::<PhotosSkippedAsset>::new());
        assert_eq!(w.rows(album).await, 1);
    }

    #[tokio::test]
    async fn add_records_one_activity_event_and_change() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = (w.photo().await, w.photo().await);

        w.add(album, &[first, second]).await.unwrap();

        let adds: Vec<_> = w
            .activities()
            .into_iter()
            .filter(|(kind, _, _)| *kind == ActivityType::Add)
            .collect();
        assert_eq!(adds, [(ActivityType::Add, album, Some(album))]);
        // An add has a target and no origin: a feed that read one would be reading a removal.
        let added: Vec<_> = w
            .shapes()
            .into_iter()
            .filter(|(kind, ..)| *kind == ActivityType::Add)
            .collect();
        assert_eq!(added, [(ActivityType::Add, album, Some(album), None)]);
        let updates = w.updates();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].subject.uuid(), album);
        assert_eq!(updates[0].subject_version, Some(2));
        let data: serde_json::Value = serde_json::from_str(&updates[0].data).unwrap();
        assert_eq!(data["change"], "assets-added");
        assert_eq!(data["revision"], 2);
        assert_eq!(
            data["assets"],
            serde_json::json!([global_asset(first), global_asset(second)])
        );
        assert_eq!(w.updated_changes(), 1);
        let changes = w.h.changes.0.lock().unwrap();
        let last = changes.last().unwrap();
        assert_eq!(last.0, "photos/albums");
        assert_eq!(last.1[0].0.uuid(), album);
        assert_eq!(last.1[0].1, ChangeKind::Updated);
    }

    #[tokio::test]
    async fn add_bumps_revision() {
        let w = world().await;
        let album = w.album().await;
        assert_eq!(w.revision(album).await, 1);

        w.add(album, &[w.photo().await]).await.unwrap();
        assert_eq!(w.revision(album).await, 2);
        w.add(album, &[w.photo().await]).await.unwrap();
        assert_eq!(w.revision(album).await, 3);
    }

    #[tokio::test]
    async fn nothing_added_records_nothing() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;
        let theirs = w.photo_of(&other).await.0;

        let result = w.add(album, &[theirs, Uuid::now_v7()]).await.unwrap();

        assert_eq!(result.added, Vec::<String>::new());
        assert_eq!(w.revision(album).await, 1);
        assert_eq!(w.updates().len(), 0);
        assert_eq!(w.updated_changes(), 0);
        assert!(
            w.activities()
                .iter()
                .all(|(kind, _, _)| *kind != ActivityType::Add)
        );
    }

    #[tokio::test]
    async fn noop_add_keeps_revision_and_records_nothing() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();

        let again = w.add(album, &[photo]).await.unwrap();

        assert_eq!(again.added, Vec::<String>::new());
        assert_eq!(w.revision(album).await, 2);
        assert_eq!(w.updates().len(), 1);
        assert_eq!(w.updated_changes(), 1);
        let adds = w
            .activities()
            .iter()
            .filter(|(kind, _, _)| *kind == ActivityType::Add)
            .count();
        assert_eq!(adds, 1);
    }

    #[tokio::test]
    async fn album_limit_problem() {
        let w = world().await;
        let album = w.album().await;
        let photos = [
            w.photo().await,
            w.photo().await,
            w.photo().await,
            w.photo().await,
        ];
        w.add_with(&w.owner, album, body(&photos[..2]), 3)
            .await
            .unwrap();

        let problem = w
            .add_with(&w.owner, album, body(&photos[2..]), 3)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 409);
        assert_eq!(problem.type_uri(), "urn:stube:problem:photos:album-limit");
        assert_eq!(w.rows(album).await, 2);
        assert_eq!(w.revision(album).await, 2);
        // The same request names one photo too many; one photo fits, and so does a repeat.
        let fits = w
            .add_with(&w.owner, album, body(&photos[2..3]), 3)
            .await
            .unwrap();
        assert_eq!(fits.added.len(), 1);
        let repeat = w
            .add_with(&w.owner, album, body(&photos[..3]), 3)
            .await
            .unwrap();
        assert_eq!(repeat.added, Vec::<String>::new());
    }

    #[tokio::test]
    async fn too_many_or_empty_or_malformed_ids_is_validation_problem() {
        let w = world().await;
        let album = w.album().await;
        let photo = global_asset(w.photo().await);
        let too_many = PhotosAddAssets {
            assets: vec![photo.clone(); MAX_ADD + 1],
        };
        let cases = [
            (too_many, "/assets"),
            (PhotosAddAssets::default(), "/assets"),
            (
                PhotosAddAssets {
                    assets: vec![photo.clone(), "junk".to_owned()],
                },
                "/assets/1",
            ),
            (
                PhotosAddAssets {
                    assets: vec![format!("stube:photos:album:{album}")],
                },
                "/assets/0",
            ),
            (
                PhotosAddAssets {
                    assets: vec![format!("stube:files:file:{album}")],
                },
                "/assets/0",
            ),
        ];

        for (request, pointer) in cases {
            let problem = w
                .add_with(&w.owner, album, request, LIMIT)
                .await
                .unwrap_err();
            assert_eq!(status(&problem), 400);
            let rendered = serde_json::to_string(&problem).unwrap();
            assert!(rendered.contains(pointer), "{pointer}: {rendered}");
        }
        assert_eq!(w.rows(album).await, 0);
        assert_eq!(w.revision(album).await, 1);
    }

    #[tokio::test]
    async fn at_the_per_request_limit_is_accepted() {
        let w = world().await;
        let album = w.album().await;
        let photo = global_asset(w.photo().await);

        let result = w
            .add_with(
                &w.owner,
                album,
                PhotosAddAssets {
                    assets: vec![photo; MAX_ADD],
                },
                LIMIT,
            )
            .await
            .unwrap();

        assert_eq!(result.added.len(), 1);
    }

    #[tokio::test]
    async fn other_member_admin_and_other_household_add_is_404() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;
        let admin = member(w.db(), w.home, "admin").await;
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let photo = w.photo().await;

        for who in [&other, &admin] {
            let problem = w
                .add_with(who, album, body(&[photo]), LIMIT)
                .await
                .unwrap_err();
            assert_eq!(status(&problem), 404);
        }
        // Another household's member acts in their own household, where the album is not.
        let mut tx = begin(w.db(), elsewhere).await;
        let problem = add(&w.h.ctx, &mut tx, &stranger, album, body(&[photo]), LIMIT)
            .await
            .unwrap_err();
        assert_eq!(status(&problem), 404);
        let unknown = w
            .add_with(&w.owner, Uuid::now_v7(), body(&[photo]), LIMIT)
            .await
            .unwrap_err();
        assert_eq!(status(&unknown), 404);
        assert_eq!(w.rows(album).await, 0);
        assert_eq!(w.revision(album).await, 1);
    }

    #[tokio::test]
    async fn guest_and_roleless_former_owner_add_is_404() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let guest = w.owner.clone().with_membership_role(Role::Guest);
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("r"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_account_id(w.owner.account_id().unwrap())
        .with_household_id(w.home);

        for who in [&guest, &roleless] {
            let problem = w
                .add_with(who, album, body(&[photo]), LIMIT)
                .await
                .unwrap_err();
            assert_eq!(status(&problem), 404);
        }
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn link_add_is_403() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read"].into_iter().collect(),
        )
        .with_household_id(w.home);

        let problem = w
            .add_with(&link, album, body(&[photo]), LIMIT)
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
    }

    #[tokio::test]
    async fn missing_owner_tuple_add_is_404() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let owner_tuple = TupleKey::new(
            ObjectRef::new("photos/album", album),
            "owner",
            SubjectRef::new("core/account", w.owner.account_id().unwrap().uuid()),
        );
        let mut tx = begin(w.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, &w.owner, &[], &[owner_tuple])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let problem = w.add(album, &[photo]).await.unwrap_err();

        assert_eq!(status(&problem), 404);
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn add_writes_no_tuples() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let count = |w: &World| {
            let (db, home) = (w.db().clone(), w.home);
            async move {
                let mut tx = begin(&db, home).await;
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM core.authz_tuples")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap()
            }
        };
        let before = count(&w).await;

        w.add(album, &[photo]).await.unwrap();

        assert_eq!(count(&w).await, before);
    }

    #[tokio::test]
    async fn already_present_but_revoked_reports_visibility_reason() {
        let w = world().await;
        let album = w.album().await;
        let (photo, file) = w.photo_of(&w.owner).await;
        w.add(album, &[photo]).await.unwrap();
        revoke_file(&w, &w.owner, file).await;

        let gone = w.add(album, &[photo]).await.unwrap();
        assert_eq!(gone.skipped, [skipped(photo, PhotosSkipReason::NotFound)]);

        share_view(&w, photo, &w.owner).await;
        let viewable = w.add(album, &[photo]).await.unwrap();
        assert_eq!(
            viewable.skipped,
            [skipped(photo, PhotosSkipReason::Forbidden)]
        );
        assert_eq!(w.revision(album).await, 2);
    }

    #[tokio::test]
    async fn already_present_but_trashed_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        trash(&w, photo).await;

        let result = w.add(album, &[photo]).await.unwrap();

        assert_eq!(result.skipped, [skipped(photo, PhotosSkipReason::NotFound)]);
    }

    #[tokio::test]
    async fn cross_household_asset_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let mut tx = begin(w.db(), elsewhere).await;
        let foreign = asset(&mut tx, &stranger, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let theirs = album_of(&w.h, &mut tx, &stranger, "Theirs").await;
        tx.commit().await.unwrap();

        let result = w.add(album, &[foreign]).await.unwrap();
        assert_eq!(
            result.skipped,
            [skipped(foreign, PhotosSkipReason::NotFound)]
        );
        let mine = w.photo().await;
        let problem = w.add(theirs, &[mine]).await.unwrap_err();
        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn insert_leaves_rows_already_present_alone() {
        let w = world().await;
        let album = w.album().await;
        let (a, b, c) = (w.photo().await, w.photo().await, w.photo().await);
        let account = w.owner.account_id().unwrap().uuid();
        let mut tx = begin(w.db(), w.home).await;
        insert_items(&mut tx, album, &[a, b], account)
            .await
            .unwrap();

        let inserted = insert_items(&mut tx, album, &[b, c], account)
            .await
            .unwrap();

        assert_eq!(inserted, HashSet::from([c]));
    }

    /// The first add runs but has not committed; the second starts meanwhile and must wait
    /// for the album row (`FOR UPDATE`), which the first holds until its commit, rather than
    /// reach the items. Returns what each answered.
    async fn overlapping(
        w: &World,
        album: Uuid,
        first: &[Uuid],
        second: &[Uuid],
        limit: usize,
    ) -> (PhotosAddedAssets, Result<PhotosAddedAssets, Problem>) {
        let mut open = begin(w.db(), w.home).await;
        let before = add(&w.h.ctx, &mut open, &w.owner, album, body(first), limit)
            .await
            .unwrap();
        let after = w.add_with(&w.owner, album, body(second), limit);
        tokio::pin!(after);
        let waiter = wait_for_lock_waiter(w.db(), "FOR UPDATE");
        tokio::pin!(waiter);
        // The second add must reach the album row and wait there, not run to the end and not
        // wait later on an item.
        tokio::select! {
            () = &mut waiter => {}
            done = &mut after => panic!("the second add finished without waiting: {done:?}"),
        }
        open.commit().await.unwrap();
        let after = tokio::time::timeout(Duration::from_secs(10), after)
            .await
            .expect("the second add did not finish after the first committed");
        (before, after)
    }

    #[tokio::test]
    async fn concurrent_adds_cannot_pass_album_limit() {
        let w = world().await;
        let album = w.album().await;
        let first = w.photo().await;
        w.add(album, &[first]).await.unwrap();
        let photos = [
            w.photo().await,
            w.photo().await,
            w.photo().await,
            w.photo().await,
        ];

        let (won, lost) = overlapping(&w, album, &photos[..2], &photos[2..], 3).await;

        assert_eq!(won.added.len(), 2);
        let refused = lost.unwrap_err();
        assert_eq!(refused.type_uri(), "urn:stube:problem:photos:album-limit");
        assert_eq!(status(&refused), 409);
        assert_eq!(w.rows(album).await, 3);
        assert_eq!(w.revision(album).await, 3);
    }

    #[tokio::test]
    async fn concurrent_adds_of_same_assets_add_once() {
        let w = world().await;
        let album = w.album().await;
        let (a, b) = (w.photo().await, w.photo().await);

        let (won, lost) = overlapping(&w, album, &[a, b], &[a, b], LIMIT).await;

        let lost = lost.unwrap();
        assert_eq!(won.added, [global_asset(a), global_asset(b)]);
        assert_eq!(won.skipped, Vec::<PhotosSkippedAsset>::new());
        assert_eq!(lost.added, Vec::<String>::new());
        assert_eq!(
            lost.skipped,
            [
                skipped(a, PhotosSkipReason::AlreadyPresent),
                skipped(b, PhotosSkipReason::AlreadyPresent)
            ]
        );
        assert_eq!(w.rows(album).await, 2);
        assert_eq!(w.revision(album).await, 2);
        assert_eq!(w.updates().len(), 1);
        let adds = w
            .activities()
            .iter()
            .filter(|(kind, _, _)| *kind == ActivityType::Add)
            .count();
        assert_eq!(adds, 1);
    }

    #[tokio::test]
    async fn concurrent_adds_in_opposite_order_add_once() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = (w.photo().await, w.photo().await);

        let (won, lost) = overlapping(&w, album, &[first, second], &[second, first], LIMIT).await;

        let lost = lost.unwrap();
        assert_eq!(won.added.len(), 2);
        assert_eq!(lost.added, Vec::<String>::new());
        assert_eq!(
            lost.skipped,
            [
                skipped(second, PhotosSkipReason::AlreadyPresent),
                skipped(first, PhotosSkipReason::AlreadyPresent)
            ]
        );
        assert_eq!(w.rows(album).await, 2);
        assert_eq!(w.revision(album).await, 2);
        assert_eq!(w.updates().len(), 1);
        let adds = w
            .activities()
            .iter()
            .filter(|(kind, _, _)| *kind == ActivityType::Add)
            .count();
        assert_eq!(adds, 1);
    }

    #[tokio::test]
    async fn adding_own_hidden_asset_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.hide(photo, &w.owner).await;

        let result = w.add(album, &[photo]).await.unwrap();

        assert_eq!(result.skipped, [skipped(photo, PhotosSkipReason::NotFound)]);
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn already_present_then_hidden_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        w.hide(photo, &w.owner).await;

        let result = w.add(album, &[photo]).await.unwrap();

        assert_eq!(result.skipped, [skipped(photo, PhotosSkipReason::NotFound)]);
        assert_eq!(w.rows(album).await, 1);
    }

    #[tokio::test]
    async fn hidden_only_add_writes_nothing() {
        let w = world().await;
        let album = w.album().await;
        let (hidden, trashed) = (w.photo().await, w.photo().await);
        w.hide(hidden, &w.owner).await;
        trash(&w, trashed).await;
        let other = member(w.db(), w.home, "member").await;
        let foreign = w.photo_of(&other).await.0;

        let result = w
            .add(album, &[hidden, trashed, foreign, Uuid::now_v7()])
            .await
            .unwrap();

        assert_eq!(result.added, Vec::<String>::new());
        assert_eq!(result.skipped.len(), 4);
        assert_eq!(w.rows(album).await, 0);
        assert_eq!(w.revision(album).await, 1);
        assert_eq!(w.updates().len(), 0);
        assert_eq!(w.updated_changes(), 0);
        assert!(
            w.activities()
                .iter()
                .all(|(kind, _, _)| *kind != ActivityType::Add)
        );
    }

    #[tokio::test]
    async fn other_accounts_hidden_flag_does_not_affect_owner() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        let other = member(w.db(), w.home, "member").await;
        w.hide(photo, &other).await;

        let result = w.add(album, &[photo]).await.unwrap();

        assert_eq!(result.added, [global_asset(photo)]);
        let mut tx = begin(w.db(), w.home).await;
        let page = crate::albums::list(
            &w.h.ctx,
            &mut tx,
            &w.owner,
            &crate::albums::AlbumsQuery::default(),
            1000,
        )
        .await
        .unwrap();
        assert_eq!(
            (page.items[0].count, page.items[0].cover.clone()),
            (1, Some(global_asset(photo)))
        );
        let got = crate::albums::get(&w.h.ctx, &mut tx, &w.owner, album)
            .await
            .unwrap();
        assert_eq!(got.cover, Some(global_asset(photo)));
    }

    #[tokio::test]
    async fn adding_withheld_clip_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let (_, clip, _) = crate::http::tests::live_photo(w.db(), w.home, &w.owner).await;

        let result = w.add(album, &[clip]).await.unwrap();

        assert_eq!(result.skipped, [skipped(clip, PhotosSkipReason::NotFound)]);
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn adding_clip_of_hidden_still_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let (still, clip, _) = crate::http::tests::live_photo(w.db(), w.home, &w.owner).await;
        w.hide(still, &w.owner).await;

        let result = w.add(album, &[clip]).await.unwrap();

        assert_eq!(result.skipped, [skipped(clip, PhotosSkipReason::NotFound)]);
        assert_eq!(w.rows(album).await, 0);
    }
    fn rm_body(ids: &[Uuid]) -> PhotosRemoveAssets {
        PhotosRemoveAssets {
            assets: ids.iter().map(|id| global_asset(*id)).collect(),
        }
    }

    fn not_found(id: Uuid) -> PhotosRemoveSkipped {
        PhotosRemoveSkipped {
            id: global_asset(id),
            reason: PhotosRemoveSkipReason::NotFound,
        }
    }

    impl World {
        /// One removal in its own committed transaction, as the route runs it.
        async fn remove_with(
            &self,
            who: &Principal,
            album: Uuid,
            ids: &[Uuid],
        ) -> Result<PhotosRemovedAssets, Problem> {
            let mut tx = begin(self.db(), self.home).await;
            let removed = remove(&self.h.ctx, &mut tx, who, album, rm_body(ids)).await?;
            tx.commit().await.unwrap();
            Ok(removed)
        }

        async fn remove(&self, album: Uuid, ids: &[Uuid]) -> PhotosRemovedAssets {
            self.remove_with(&self.owner, album, ids).await.unwrap()
        }

        /// A live photo's still and clip, both rows of `album`, as an album that held the clip
        /// before the pair formed does.
        async fn live_in(&self, album: Uuid) -> (Uuid, Uuid) {
            let (still, clip, _) =
                crate::http::tests::live_photo(self.db(), self.home, &self.owner).await;
            let account = self.owner.account_id().unwrap().uuid();
            let mut tx = begin(self.db(), self.home).await;
            insert_items(&mut tx, album, &[still, clip], account)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            (still, clip)
        }

        async fn set_cover(&self, album: Uuid, cover: Uuid) {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
                .bind(cover)
                .bind(album)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        async fn cover_column(&self, album: Uuid) -> Option<Uuid> {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query_scalar("SELECT cover_asset_id FROM albums WHERE id = $1")
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        /// What `owner`'s list shows of `album`: its count and cover.
        async fn shown(&self, album: Uuid) -> (i64, Option<String>) {
            let mut tx = begin(self.db(), self.home).await;
            let page = crate::albums::list(
                &self.h.ctx,
                &mut tx,
                &self.owner,
                &crate::albums::AlbumsQuery::default(),
                1000,
            )
            .await
            .unwrap();
            let summary = page
                .items
                .iter()
                .find(|a| a.id == global_album(album))
                .unwrap();
            (summary.count, summary.cover.clone())
        }

        fn removals(&self) -> Vec<(ActivityType, Uuid, Option<Uuid>)> {
            self.activities()
                .into_iter()
                .filter(|(kind, _, _)| *kind == ActivityType::Remove)
                .collect()
        }
    }

    fn global_album(id: Uuid) -> String {
        global_id(id).unwrap().to_string()
    }

    /// The change an event names and the photos it carries, as the feed's data says.
    fn change_of(event: &NewEvent) -> (String, serde_json::Value) {
        let data: serde_json::Value = serde_json::from_str(&event.data).unwrap();
        (
            data["change"].as_str().unwrap().to_owned(),
            data["assets"].clone(),
        )
    }

    #[tokio::test]
    async fn owner_removes_item_and_records_one_remove() {
        let w = world().await;
        let album = w.album().await;
        let (first, second) = (w.photo().await, w.photo().await);
        w.add(album, &[first, second]).await.unwrap();

        let result = w.remove(album, &[first]).await;

        assert_eq!(result.removed, [global_asset(first)]);
        assert_eq!(result.skipped, Vec::<PhotosRemoveSkipped>::new());
        assert_eq!(w.rows(album).await, 1);
        assert_eq!(w.revision(album).await, 3);
        assert_eq!(w.removals(), [(ActivityType::Remove, album, Some(album))]);
        // A removal names the album as the object, the target and the origin it left.
        let removed: Vec<_> = w
            .shapes()
            .into_iter()
            .filter(|(kind, ..)| *kind == ActivityType::Remove)
            .collect();
        assert_eq!(
            removed,
            [(ActivityType::Remove, album, Some(album), Some(album))]
        );
        assert_eq!(w.updates().len(), 2);
    }

    #[tokio::test]
    async fn noop_remove_keeps_revision_and_records_nothing() {
        let w = world().await;
        let album = w.album().await;
        let (held, outside) = (w.photo().await, w.photo().await);
        w.add(album, &[held]).await.unwrap();
        let updates = (w.updates().len(), w.updated_changes());

        let result = w.remove(album, &[outside, Uuid::now_v7()]).await;

        assert_eq!(result.removed, Vec::<String>::new());
        assert_eq!(result.skipped.len(), 2);
        assert_eq!(w.rows(album).await, 1);
        assert_eq!(w.revision(album).await, 2);
        assert_eq!((w.updates().len(), w.updated_changes()), updates);
        assert_eq!(w.removals().len(), 0);
    }

    #[tokio::test]
    async fn hidden_trashed_revoked_and_absent_ids_are_not_found_and_kept() {
        let w = world().await;
        let album = w.album().await;
        let (hidden, trashed, revoked, absent) = (
            w.photo().await,
            w.photo().await,
            w.photo_of(&w.owner).await,
            w.photo().await,
        );
        w.add(album, &[hidden, trashed, revoked.0]).await.unwrap();
        w.hide(hidden, &w.owner).await;
        trash(&w, trashed).await;
        revoke_file(&w, &w.owner, revoked.1).await;
        let unknown = Uuid::now_v7();

        let result = w
            .remove(album, &[hidden, trashed, revoked.0, absent, unknown])
            .await;

        assert_eq!(result.removed, Vec::<String>::new());
        assert_eq!(
            result.skipped,
            [hidden, trashed, revoked.0, absent, unknown].map(not_found)
        );
        assert_eq!(w.rows(album).await, 3);
        assert_eq!(w.revision(album).await, 2);
        assert_eq!(w.removals().len(), 0);
    }

    #[tokio::test]
    async fn withheld_clip_id_is_not_found() {
        let w = world().await;
        let album = w.album().await;
        let (still, clip) = w.live_in(album).await;

        let result = w.remove(album, &[clip]).await;

        assert_eq!(result.removed, Vec::<String>::new());
        assert_eq!(result.skipped, [not_found(clip)]);
        assert_eq!(w.rows(album).await, 2);
        assert_eq!(w.revision(album).await, 1);
        // The clip's still is the one thing a removal could name.
        assert_eq!(w.remove(album, &[still]).await.removed.len(), 1);
    }

    #[tokio::test]
    async fn removing_still_removes_paired_clip_row() {
        let w = world().await;
        let album = w.album().await;
        let (still, clip) = w.live_in(album).await;

        let result = w.remove(album, &[still]).await;

        assert_eq!(result.removed, [global_asset(still)]);
        assert_eq!(w.rows(album).await, 0);
        let updates = w.updates();
        let (change, assets) = change_of(&updates[0]);
        assert_eq!(change, "assets-removed");
        assert_eq!(assets, serde_json::json!([global_asset(still)]));
        let said = format!("{result:?}{:?}", updates[0].data);
        assert!(!said.contains(&clip.to_string()));
    }

    #[tokio::test]
    async fn clip_row_stays_removable_when_its_pair_no_longer_holds() {
        let w = world().await;
        let album = w.album().await;
        let (still, clip) = w.live_in(album).await;
        let mut tx = begin(w.db(), w.home).await;
        sqlx::query("UPDATE assets SET folder_path = 'moved' WHERE id = $1")
            .bind(clip)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let both = w.remove(album, &[still]).await;
        assert_eq!(both.removed, [global_asset(still)]);
        assert_eq!(w.rows(album).await, 1);

        let alone = w.remove(album, &[clip]).await;
        assert_eq!(alone.removed, [global_asset(clip)]);
        assert_eq!(w.rows(album).await, 0);
    }

    #[tokio::test]
    async fn removing_cover_clears_it_and_falls_back() {
        let w = world().await;
        let album = w.album().await;
        let (older, newer) = (w.photo().await, w.photo().await);
        w.add(album, &[older, newer]).await.unwrap();
        w.set_cover(album, older).await;
        assert_eq!(w.shown(album).await.1, Some(global_asset(older)));

        w.remove(album, &[older]).await;

        assert_eq!(w.cover_column(album).await, None);
        assert_eq!(w.shown(album).await.1, Some(global_asset(newer)));
    }

    #[tokio::test]
    async fn removing_still_clears_a_cover_that_names_its_clip() {
        let w = world().await;
        let album = w.album().await;
        let (still, clip) = w.live_in(album).await;
        let other = w.photo().await;
        w.add(album, &[other]).await.unwrap();
        w.set_cover(album, clip).await;

        w.remove(album, &[still]).await;

        assert_eq!(w.cover_column(album).await, None);
        assert_eq!(w.shown(album).await.1, Some(global_asset(other)));
    }

    #[tokio::test]
    async fn a_cover_that_is_not_removed_stays() {
        let w = world().await;
        let album = w.album().await;
        let (kept, gone) = (w.photo().await, w.photo().await);
        w.add(album, &[kept, gone]).await.unwrap();
        w.set_cover(album, kept).await;

        w.remove(album, &[gone]).await;

        assert_eq!(w.cover_column(album).await, Some(kept));
    }

    #[tokio::test]
    async fn count_follows_removal() {
        let w = world().await;
        let album = w.album().await;
        let photos = [w.photo().await, w.photo().await, w.photo().await];
        w.add(album, &photos).await.unwrap();
        let (live, _) = w.live_in(album).await;
        assert_eq!(w.shown(album).await.0, 4);

        w.remove(album, &[photos[0], live]).await;

        assert_eq!(w.shown(album).await.0, 2);
    }

    #[tokio::test]
    async fn removed_event_and_change_carry_removed_ids() {
        let w = world().await;
        let album = w.album().await;
        let (a, b, c) = (w.photo().await, w.photo().await, w.photo().await);
        w.add(album, &[a, b, c]).await.unwrap();
        let before = w.updated_changes();

        w.remove(album, &[c, a]).await;

        let updates = w.updates();
        assert_eq!(updates.len(), 2);
        let last = &updates[1];
        assert_eq!(last.subject.uuid(), album);
        assert_eq!(last.subject_version, Some(3));
        let (change, assets) = change_of(last);
        assert_eq!(change, "assets-removed");
        assert_eq!(
            assets,
            serde_json::json!([global_asset(c), global_asset(a)])
        );
        let data: serde_json::Value = serde_json::from_str(&last.data).unwrap();
        assert_eq!(data["revision"], 3);
        assert_eq!(w.updated_changes(), before + 1);
        let changes = w.h.changes.0.lock().unwrap();
        let last = changes.last().unwrap();
        assert_eq!(
            (last.0.as_str(), last.1[0].0.uuid()),
            ("photos/albums", album)
        );
    }

    #[tokio::test]
    async fn remove_writes_no_tuples() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        let count = |w: &World| {
            let (db, home) = (w.db().clone(), w.home);
            async move {
                let mut tx = begin(&db, home).await;
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM core.authz_tuples")
                    .fetch_one(tx.conn())
                    .await
                    .unwrap()
            }
        };
        let before = count(&w).await;

        w.remove(album, &[photo]).await;

        assert_eq!(count(&w).await, before);
    }

    #[tokio::test]
    async fn remove_keeps_assets_and_files() {
        let w = world().await;
        let album = w.album().await;
        let (photo, _) = w.photo_of(&w.owner).await;
        let (still, clip) = w.live_in(album).await;
        w.add(album, &[photo]).await.unwrap();
        let assets = |w: &World| {
            let (db, home) = (w.db().clone(), w.home);
            async move {
                let mut tx = begin(&db, home).await;
                sqlx::query_as::<_, (Uuid, Option<Uuid>, bool)>(
                    "SELECT id, motion_of, trashed_at IS NULL FROM assets ORDER BY id",
                )
                .fetch_all(tx.conn())
                .await
                .unwrap()
            }
        };
        let before = assets(&w).await;

        w.remove(album, &[photo, still]).await;

        assert_eq!(assets(&w).await, before);
        assert_eq!(before.len(), 3);
        assert!(before.iter().any(|(id, _, _)| *id == clip));
    }

    #[tokio::test]
    async fn other_member_admin_and_other_household_remove_is_404() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;
        let admin = member(w.db(), w.home, "admin").await;
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();

        for who in [&other, &admin] {
            let problem = w.remove_with(who, album, &[photo]).await.unwrap_err();
            assert_eq!(status(&problem), 404);
        }
        let mut tx = begin(w.db(), elsewhere).await;
        let problem = remove(&w.h.ctx, &mut tx, &stranger, album, rm_body(&[photo]))
            .await
            .unwrap_err();
        assert_eq!(status(&problem), 404);
        let unknown = w
            .remove_with(&w.owner, Uuid::now_v7(), &[photo])
            .await
            .unwrap_err();
        assert_eq!(status(&unknown), 404);
        assert_eq!((w.rows(album).await, w.revision(album).await), (1, 2));
    }

    #[tokio::test]
    async fn guest_roleless_former_owner_and_missing_owner_tuple_remove_is_404() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        let guest = w.owner.clone().with_membership_role(Role::Guest);
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("r"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_account_id(w.owner.account_id().unwrap())
        .with_household_id(w.home);

        for who in [&guest, &roleless] {
            let problem = w.remove_with(who, album, &[photo]).await.unwrap_err();
            assert_eq!(status(&problem), 404);
        }
        let owner_tuple = TupleKey::new(
            ObjectRef::new("photos/album", album),
            "owner",
            SubjectRef::new("core/account", w.owner.account_id().unwrap().uuid()),
        );
        let mut tx = begin(w.db(), w.home).await;
        crate::test_support::engine()
            .write(&mut tx, &w.owner, &[], &[owner_tuple])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let problem = w.remove_with(&w.owner, album, &[photo]).await.unwrap_err();
        assert_eq!(status(&problem), 404);
        assert_eq!((w.rows(album).await, w.revision(album).await), (1, 2));
    }

    #[tokio::test]
    async fn link_remove_is_403() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read"].into_iter().collect(),
        )
        .with_household_id(w.home);

        let problem = w.remove_with(&link, album, &[photo]).await.unwrap_err();

        assert_eq!(status(&problem), 403);
        assert_eq!(w.rows(album).await, 1);
    }

    #[tokio::test]
    async fn remove_validation_names_what_is_wrong() {
        let w = world().await;
        let album = w.album().await;
        for (assets, pointer) in [
            (Vec::new(), "/assets"),
            (vec![global_asset(Uuid::now_v7()); 501], "/assets"),
            (vec!["nonsense".to_owned()], "/assets/0"),
        ] {
            let mut tx = begin(w.db(), w.home).await;
            let problem = remove(
                &w.h.ctx,
                &mut tx,
                &w.owner,
                album,
                PhotosRemoveAssets { assets },
            )
            .await
            .unwrap_err();
            assert_eq!(status(&problem), 400);
            assert!(format!("{problem:?}").contains(pointer), "{problem:?}");
        }
    }

    #[tokio::test]
    async fn concurrent_add_and_remove_serialize() {
        let w = world().await;
        let album = w.album().await;
        let (held, fresh) = (w.photo().await, w.photo().await);
        w.add(album, &[held]).await.unwrap();

        // An add that has not committed holds the album row: the removal waits for it.
        let mut open = begin(w.db(), w.home).await;
        add(&w.h.ctx, &mut open, &w.owner, album, body(&[fresh]), LIMIT)
            .await
            .unwrap();
        let ids = [held];
        let after = w.remove_with(&w.owner, album, &ids);
        tokio::pin!(after);
        let waiter = wait_for_lock_waiter(w.db(), "FOR UPDATE");
        tokio::pin!(waiter);
        tokio::select! {
            () = &mut waiter => {}
            done = &mut after => panic!("the removal finished without waiting: {done:?}"),
        }
        open.commit().await.unwrap();
        let removed = tokio::time::timeout(Duration::from_secs(10), after)
            .await
            .expect("the removal did not finish after the add committed")
            .unwrap();

        assert_eq!(removed.removed, [global_asset(held)]);
        assert_eq!(w.rows(album).await, 1);
        assert_eq!(w.revision(album).await, 4);

        // And a removal that has not committed holds it against an add.
        let mut open = begin(w.db(), w.home).await;
        remove(&w.h.ctx, &mut open, &w.owner, album, rm_body(&[fresh]))
            .await
            .unwrap();
        let after = w.add_with(&w.owner, album, body(&[held]), LIMIT);
        tokio::pin!(after);
        let waiter = wait_for_lock_waiter(w.db(), "FOR UPDATE");
        tokio::pin!(waiter);
        tokio::select! {
            () = &mut waiter => {}
            done = &mut after => panic!("the add finished without waiting: {done:?}"),
        }
        open.commit().await.unwrap();
        let added = tokio::time::timeout(Duration::from_secs(10), after)
            .await
            .expect("the add did not finish after the removal committed")
            .unwrap();
        assert_eq!(added.added, [global_asset(held)]);
        assert_eq!((w.rows(album).await, w.revision(album).await), (1, 6));
    }

    #[tokio::test]
    async fn forced_rls_keeps_remove_inside_household() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo().await;
        w.add(album, &[photo]).await.unwrap();
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let mut tx = begin(w.db(), elsewhere).await;
        let theirs = album_of(&w.h, &mut tx, &stranger, "Theirs").await;
        tx.commit().await.unwrap();

        // Their album, with this household's photo id: nothing of this household is reachable.
        let mut tx = begin(w.db(), elsewhere).await;
        let result = remove(&w.h.ctx, &mut tx, &stranger, theirs, rm_body(&[photo]))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(result.skipped, [not_found(photo)]);
        // And this household's album from theirs.
        let mut tx = begin(w.db(), elsewhere).await;
        let problem = remove(&w.h.ctx, &mut tx, &stranger, album, rm_body(&[photo]))
            .await
            .unwrap_err();
        assert_eq!(status(&problem), 404);
        assert_eq!((w.rows(album).await, w.revision(album).await), (1, 2));
    }
}
