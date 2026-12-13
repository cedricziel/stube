//! What an album holds (photo-albums, design D11), owner-only phase: adding photos to the
//! caller's own album. Membership is the `album_items` table alone, so nothing here writes an
//! authorization tuple and nothing an album holds becomes visible to anyone new.

use std::collections::HashSet;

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

/// Adds the photos `request` names to the caller's own album `album`, up to `max_items`.
///
/// The gate is the one `get` and the list have: a non-guest household role, album `view` and
/// the owner row, else `404`; a link principal gets `403`. The album row stays locked until
/// commit, so adds to one album run one after another and the limit holds.
///
/// Each id is classified by what the caller may learn about it, in this order: not a live
/// photo of the household, one the caller has hidden, a clip that its still withholds, or one
/// the caller cannot `view`, is `not-found`; one they can view but do not hold in their
/// `library` is `forbidden`; only a held one can be `already-present` or added. A photo the
/// album holds but the caller no longer sees therefore reports why it is
/// invisible, never that the album holds it.
///
/// Only a request that adds something changes anything: the revision, one `Add` activity,
/// `dev.stube.photos.album.updated` and the change are recorded together, and no tuple is
/// written, because the table alone is the membership in the owner-only phase.
pub(crate) async fn add(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    request: PhotosAddAssets,
    max_items: usize,
) -> Result<PhotosAddedAssets, Problem> {
    let (account, _) = own_album(ctx, tx, principal, album, true).await?;
    let ids = request.ids()?;
    let (mut outcome, candidates) = classify(ctx, tx, principal, album, account, ids).await?;
    if candidates.is_empty() {
        return Ok(outcome);
    }

    let held: i64 = sqlx::query_scalar("SELECT count(*) FROM album_items WHERE album_id = $1")
        .bind(album)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let held = usize::try_from(held).unwrap_or(usize::MAX);
    if held.saturating_add(candidates.len()) > max_items {
        return Err(Problem::module(
            "photos",
            "album-limit",
            StatusCode::CONFLICT,
            "Album full",
        ));
    }
    let inserted = insert_items(tx, album, &candidates, account).await?;
    for id in candidates {
        if inserted.contains(&id) {
            outcome.added.push(asset_id(id)?);
        } else {
            outcome.skipped.push(PhotosSkippedAsset {
                id: asset_id(id)?,
                reason: PhotosSkipReason::AlreadyPresent,
            });
        }
    }
    if !outcome.added.is_empty() {
        record(ctx, tx, album, account, &outcome.added).await?;
    }
    Ok(outcome)
}

/// The gate: a household role that may use albums, album `view` and the owner row, which it
/// locks until commit when `lock` is set. Returns the caller's account and the album's sort.
pub(crate) async fn own_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    lock: bool,
) -> Result<(Uuid, String), Problem> {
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
    match row {
        Some((owner, sort)) if owner == account => Ok((account, sort)),
        _ => Err(not_found()),
    }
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

/// Sorts `ids` into the ones to add and the ones to skip, each skipped with the reason the
/// caller may learn (see [`add`]).
async fn classify(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    ids: Vec<Uuid>,
) -> Result<(PhotosAddedAssets, Vec<Uuid>), Problem> {
    let authz = ctx.authz()?;
    let live: HashSet<Uuid> =
        sqlx::query_scalar("SELECT id FROM assets WHERE id = ANY($1) AND trashed_at IS NULL")
            .bind(&ids)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
            .into_iter()
            .collect();
    // The caller's own hidden photos are left out of albums (design D8): as a photo that is
    // not there, whether or not the album holds it.
    let hidden: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.asset_account_state \
         WHERE asset_id = ANY($1) AND account_id = $2 AND hidden",
    )
    .bind(&ids)
    .bind(account)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    let withheld = withheld_clips(ctx, tx, principal, &ids).await?;
    let present: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM album_items WHERE album_id = $1 AND asset_id = ANY($2)",
    )
    .bind(album)
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .into_iter()
    .collect();
    let mut outcome = PhotosAddedAssets::default();
    let mut candidates = Vec::new();
    for id in ids {
        let object = ObjectRef::new("photos/asset", id);
        let reason = if !live.contains(&id) || hidden.contains(&id) || withheld.contains(&id) {
            Some(PhotosSkipReason::NotFound)
        } else if authz.check(tx, principal, "library", &object).await? {
            present
                .contains(&id)
                .then_some(PhotosSkipReason::AlreadyPresent)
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
            None => candidates.push(id),
        }
    }
    Ok((outcome, candidates))
}

/// What an add that changed the album leaves behind: the revision, one `Add` activity, the
/// event and the change, the change last so the collection's counter stays locked until commit.
async fn record(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    added: &[String],
) -> Result<(), Problem> {
    let revision: i64 = sqlx::query_scalar(
        "UPDATE albums SET revision = revision + 1, updated_at = now() \
         WHERE id = $1 RETURNING revision",
    )
    .bind(album)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let global = global_id(album)?;
    let actor = GlobalId::from_parts("core", "account", account)
        .map_err(|error| Problem::internal(&error))?;
    ctx.activity()
        .map_err(|error| Problem::internal(&error))?
        .record(
            tx,
            NewActivity::new(ActivityType::Add, actor, global.clone()).target(global.clone()),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    let data = serde_json::json!({
        "revision": revision,
        "change": "assets-added",
        "assets": added,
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
         ON CONFLICT (household_id, album_id, asset_id) DO NOTHING RETURNING asset_id",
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
        if self.assets.is_empty() || self.assets.len() > MAX_ADD {
            return Err(Problem::validation([FieldError::new(
                "/assets",
                format!("name 1 to {MAX_ADD} photos"),
            )]));
        }
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        let mut faults = Vec::new();
        for (index, id) in self.assets.iter().enumerate() {
            match id.parse::<GlobalId>() {
                Ok(id) if id.module() == "photos" && id.type_name() == "asset" => {
                    if seen.insert(id.uuid()) {
                        ids.push(id.uuid());
                    }
                }
                _ => faults.push(FieldError::new(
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
}
