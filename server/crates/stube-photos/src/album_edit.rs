//! Editing an album's details (photo-albums, owner-only phase): its title, description, sort
//! order and cover. Nothing else about an album is editable here: sharing and the item list
//! have their own operations.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use serde::{Deserialize, Deserializer};
use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::events::NewEvent;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, CoreProblem, FieldError, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx,
    Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::album_items::{ALBUM_UPDATED, asset_uuid, own_album, shown_items};
use crate::album_viewer;
use crate::albums::{self, Album, COLLECTION, MAX_DESCRIPTION, MAX_TITLE, SORTS, global_id};
use crate::state::escape;

/// What an owner changes about an album; a field left out stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, ToSchema)]
pub(crate) struct PhotosUpdateAlbum {
    /// 1 to 200 characters, trimmed. Never `null`.
    #[schema(nullable = false)]
    pub(crate) title: Option<String>,
    /// At most 2000 characters; empty clears it. Never `null`.
    #[schema(nullable = false)]
    pub(crate) description: Option<String>,
    /// `taken_desc`, `taken_asc` or `added_desc`. Never `null`.
    #[schema(nullable = false)]
    pub(crate) sort: Option<String>,
    /// A global photo id (`stube:photos:asset:<uuid>`) sets the cover, a photo the album shows
    /// the caller; `null` clears the chosen one, so the album falls back to its newest photo;
    /// left out, the cover stays. The one field that may be `null`.
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>)]
    pub(crate) cover: Option<CoverChange>,
}

/// What an update does to the cover, when it names the cover at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CoverChange {
    /// Choose this photo, a global id.
    Set(String),
    /// Drop the chosen cover: the album shows its newest photo again.
    Clear,
}

/// A `cover` that is there is `Some`, `null` included, so it is told apart from one left out.
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<CoverChange>, D::Error> {
    let chosen = Option::<String>::deserialize(deserializer)?;
    Ok(Some(chosen.map_or(CoverChange::Clear, CoverChange::Set)))
}

/// What every refusal of a cover says, whatever the reason: the photo is not in the album,
/// the caller does not hold it, it is trashed or hidden, it is a clip its still withholds, or
/// it belongs to another household. The reason would tell the caller what they may not know.
const COVER_REFUSED: &str = "a cover is a photo this album shows you";

impl PhotosUpdateAlbum {
    /// Reads a request body, as the route and the tool both do: a JSON object that names at
    /// least one of `title`, `description`, `sort` and `cover`. The first three are strings;
    /// `cover` is a string or `null`. Any other field, a share link among them, is a fault of
    /// its own, pointing at it.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        let fields: BTreeMap<String, serde_json::Value> = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        let mut update = Self::default();
        let mut faults = Vec::new();
        for (name, value) in fields {
            if name == "cover" {
                match value {
                    serde_json::Value::Null => update.cover = Some(CoverChange::Clear),
                    serde_json::Value::String(id) => update.cover = Some(CoverChange::Set(id)),
                    _ => faults.push(FieldError::new("/cover", "must be a string or null")),
                }
                continue;
            }
            let slot = match name.as_str() {
                "title" => &mut update.title,
                "description" => &mut update.description,
                "sort" => &mut update.sort,
                _ => {
                    faults.push(FieldError::new(
                        format!("/{}", escape(&name)),
                        "not a field an update can change",
                    ));
                    continue;
                }
            };
            match value {
                serde_json::Value::String(text) => *slot = Some(text),
                _ => faults.push(FieldError::new(
                    format!("/{}", escape(&name)),
                    "must be a string",
                )),
            }
        }
        if faults.is_empty() && update == Self::default() {
            faults.push(FieldError::new(
                "",
                "name at least one of `title`, `description`, `sort` and `cover`",
            ));
        }
        if faults.is_empty() {
            Ok(update)
        } else {
            Err(Problem::validation(faults))
        }
    }

    /// The values after trimming the title, with the faults of the ones that do not fit.
    fn checked(self) -> (Self, Vec<FieldError>) {
        let mut faults = Vec::new();
        let title = self.title.map(|title| title.trim().to_owned());
        if let Some(title) = &title
            && (title.is_empty() || title.chars().count() > MAX_TITLE)
        {
            faults.push(FieldError::new(
                "/title",
                format!("a title is 1 to {MAX_TITLE} characters"),
            ));
        }
        if let Some(description) = &self.description
            && description.chars().count() > MAX_DESCRIPTION
        {
            faults.push(FieldError::new(
                "/description",
                format!("a description is at most {MAX_DESCRIPTION} characters"),
            ));
        }
        if let Some(sort) = &self.sort
            && !SORTS.contains(&sort.as_str())
        {
            faults.push(FieldError::new(
                "/sort",
                format!("a sort is one of {}", SORTS.join(", ")),
            ));
        }
        if let Some(CoverChange::Set(cover)) = &self.cover
            && asset_uuid(cover).is_none()
        {
            faults.push(FieldError::new(
                "/cover",
                "a cover is `stube:photos:asset:<uuid>`",
            ));
        }
        (Self { title, ..self }, faults)
    }
}

/// The precondition of a revision the caller read: `412` when the album has moved on.
pub(crate) fn expecting(revision: i64) -> impl FnOnce(i64) -> Result<(), Problem> {
    move |current| {
        if current == revision {
            Ok(())
        } else {
            Err(Problem::core(CoreProblem::PreconditionFailed))
        }
    }
}

/// The `428` of an edit that names no revision, for a route that was sent no `If-Match`.
pub(crate) fn precondition_required() -> Problem {
    Problem::module(
        "photos",
        "precondition-required",
        StatusCode::PRECONDITION_REQUIRED,
        "Precondition required",
    )
}

/// [`update`] in its own household transaction, as the route and the tool call it. A route
/// that holds an idempotency `completion` has the replay stored in that transaction, so the
/// edit and its replay commit together or not at all.
pub(crate) async fn update_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
    precondition: impl FnOnce(i64) -> Result<(), Problem>,
    patch: PhotosUpdateAlbum,
    completion: Option<&IdempotencyCompletion>,
) -> Result<Album, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let album = update(ctx, &mut tx, principal, id, precondition, patch).await?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&album).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::OK.as_u16(),
            headers: vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("etag".to_owned(), album.etag_text()),
            ],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(album)
}

/// Changes the title, description and sort of the caller's own album `id`.
///
/// The gate is the one an add has: a non-guest household role, album `view` and the owner row,
/// else `404`; a link principal gets `403`. The row stays locked until commit, so the revision
/// `precondition` sees is the one the edit replaces. The precondition runs after the gate,
/// so a caller who may not see the album learns nothing from it; the values are checked
/// after it, so a stale caller is told to re-read before it is told what to fix.
///
/// A request that changes nothing changes nothing: the album comes back as it is, with no
/// revision, activity, event or change. Otherwise the revision, `updated_at`, one `Update`
/// activity, `dev.stube.photos.album.updated` and the change are recorded together. The event
/// carries the revision and what kind of change it was, never the title or the description.
pub(crate) async fn update(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
    precondition: impl FnOnce(i64) -> Result<(), Problem>,
    patch: PhotosUpdateAlbum,
) -> Result<Album, Problem> {
    let (account, sort) = own_album(ctx, tx, principal, id, true).await?;
    let (title, description, cover, revision): (String, String, Option<Uuid>, i64) =
        sqlx::query_as(
            "SELECT title, description, cover_asset_id, revision FROM albums WHERE id = $1",
        )
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    precondition(revision)?;
    let patch = checked(ctx, tx, principal, id, account, patch).await?;
    let new_cover = patch.cover.as_ref().map(|chosen| match chosen {
        CoverChange::Set(id) => asset_uuid(id),
        CoverChange::Clear => None,
    });
    let changes = patch.title.as_ref().is_some_and(|new| *new != title)
        || patch
            .description
            .as_ref()
            .is_some_and(|new| *new != description)
        || patch.sort.as_ref().is_some_and(|new| *new != sort)
        || new_cover.is_some_and(|new| new != cover);
    if changes {
        let revision: i64 = sqlx::query_scalar(
            "UPDATE albums SET title = coalesce($2, title), \
             description = coalesce($3, description), sort = coalesce($4, sort), \
             cover_asset_id = CASE WHEN $5 THEN $6 ELSE cover_asset_id END, \
             revision = core.next_version(revision), updated_at = now() WHERE id = $1 RETURNING revision",
        )
        .bind(id)
        .bind(patch.title)
        .bind(patch.description)
        .bind(patch.sort)
        .bind(new_cover.is_some())
        .bind(new_cover.flatten())
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        crate::album_search::sync(ctx, tx, id).await?;
        record(ctx, tx, id, account, revision).await?;
    }
    albums::get(ctx, tx, principal, id).await
}

/// The patch with its values checked: every fault of a value that does not fit, and, for a
/// cover that is well formed, whether the caller's own listing of the album shows it. A cover
/// that it does not show is refused with one answer whatever the reason, so the refusal
/// never says what the caller may not know.
async fn checked(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    album: Uuid,
    account: Uuid,
    patch: PhotosUpdateAlbum,
) -> Result<PhotosUpdateAlbum, Problem> {
    let (patch, mut faults) = patch.checked();
    if let Some(CoverChange::Set(cover)) = &patch.cover
        && let Some(photo) = asset_uuid(cover)
        && !shown_items(ctx, tx, principal, album, account, None, &[photo])
            .await?
            .contains(&photo)
        && !album_viewer::from_others(tx, album, account)
            .await?
            .contains(&photo)
    {
        faults.push(FieldError::new("/cover", COVER_REFUSED));
    }
    if faults.is_empty() {
        Ok(patch)
    } else {
        Err(Problem::validation(faults))
    }
}

/// What an edit that changed the album leaves behind: one `Update` activity, the event and
/// the change, the change last so the collection's counter stays locked until commit.
async fn record(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    album: Uuid,
    account: Uuid,
    revision: i64,
) -> Result<(), Problem> {
    let global = global_id(album)?;
    let actor = GlobalId::from_parts("core", "account", account)
        .map_err(|error| Problem::internal(&error))?;
    ctx.activity()
        .map_err(|error| Problem::internal(&error))?
        .record(
            tx,
            NewActivity::new(ActivityType::Update, actor, global.clone()),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    let data = serde_json::json!({ "revision": revision, "change": "details-updated" });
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

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use stube_db::Db;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey};
    use stube_sdk::principal::{Jti, PrincipalKind, Role};
    use stube_sdk::{HouseholdId, PageRequest};

    use stube_sdk::time::OffsetDateTime;

    use super::*;
    use crate::album_items::{PhotosRemoveAssets, remove};
    use crate::album_listing::list_assets;
    use crate::albums::tests::{
        Harness, album_of, global_asset, harness, held, hide, share_album, status,
    };
    use crate::test_support::{begin, household, member, migrated, wait_for_lock_waiter};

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

    fn patch(
        title: Option<&str>,
        description: Option<&str>,
        sort: Option<&str>,
    ) -> PhotosUpdateAlbum {
        PhotosUpdateAlbum {
            title: title.map(str::to_owned),
            description: description.map(str::to_owned),
            sort: sort.map(str::to_owned),
            cover: None,
        }
    }

    fn cover_to(photo: Uuid) -> PhotosUpdateAlbum {
        PhotosUpdateAlbum {
            cover: Some(CoverChange::Set(global_asset(photo))),
            ..PhotosUpdateAlbum::default()
        }
    }

    fn clear_cover() -> PhotosUpdateAlbum {
        PhotosUpdateAlbum {
            cover: Some(CoverChange::Clear),
            ..PhotosUpdateAlbum::default()
        }
    }

    fn title(title: &str) -> PhotosUpdateAlbum {
        patch(Some(title), None, None)
    }

    /// What an album's row holds.
    #[derive(Debug, PartialEq, Eq, sqlx::FromRow)]
    struct Row {
        title: String,
        description: String,
        sort: String,
        revision: i64,
        updated_at: OffsetDateTime,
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

        /// One edit in its own committed transaction, as the route runs it.
        async fn edit_with(
            &self,
            who: &Principal,
            album: Uuid,
            precondition: impl FnOnce(i64) -> Result<(), Problem>,
            patch: PhotosUpdateAlbum,
        ) -> Result<Album, Problem> {
            let mut tx = begin(self.db(), self.home).await;
            let edited = update(&self.h.ctx, &mut tx, who, album, precondition, patch).await?;
            tx.commit().await.unwrap();
            Ok(edited)
        }

        async fn edit(&self, album: Uuid, patch: PhotosUpdateAlbum) -> Result<Album, Problem> {
            let revision = self.row(album).await.revision;
            self.edit_with(&self.owner, album, expecting(revision), patch)
                .await
        }

        async fn row(&self, album: Uuid) -> Row {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query_as(
                "SELECT title, description, sort, revision, updated_at FROM albums WHERE id = $1",
            )
            .bind(album)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        fn updates(&self) -> Vec<NewEvent> {
            let events = self.h.events.0.lock().unwrap();
            events
                .iter()
                .filter(|event| event.type_ == ALBUM_UPDATED)
                .cloned()
                .collect()
        }

        fn update_activities(&self) -> Vec<NewActivity> {
            let activities = self.h.activity.0.lock().unwrap();
            activities
                .iter()
                .filter(|activity| activity.kind == ActivityType::Update)
                .cloned()
                .collect()
        }

        fn updated_changes(&self) -> usize {
            let changes = self.h.changes.0.lock().unwrap();
            changes
                .iter()
                .flat_map(|(_, changes)| changes)
                .filter(|(_, kind)| *kind == ChangeKind::Updated)
                .count()
        }

        /// Nothing an edit leaves behind exists, and the row is as it was.
        async fn assert_untouched(&self, album: Uuid, before: &Row) {
            assert_eq!(&self.row(album).await, before);
            assert_eq!(self.updates().len(), 0);
            assert_eq!(self.update_activities().len(), 0);
            assert_eq!(self.updated_changes(), 0);
        }
    }

    #[tokio::test]
    async fn owner_renames_album_bumps_revision_and_records_update() {
        let w = world().await;
        let album = w.album().await;
        let before = w.row(album).await;

        let edited = w
            .edit(
                album,
                patch(Some("  Alps  "), Some("Two weeks"), Some("added_desc")),
            )
            .await
            .unwrap();

        assert_eq!(edited.title, "Alps");
        assert_eq!(edited.description, "Two weeks");
        assert_eq!(edited.sort, "added_desc");
        assert_eq!(edited.revision, 2);
        assert_eq!(edited.role, "owner");
        let after = w.row(album).await;
        assert_eq!(after.revision, 2);
        assert!(after.updated_at > before.updated_at);
        assert_eq!(edited.updated_at, after.updated_at);
        let activities = w.update_activities();
        assert_eq!(activities.len(), 1);
        assert_eq!(activities[0].object.uuid(), album);
        assert_eq!(
            activities[0].actor.uuid(),
            w.owner.account_id().unwrap().uuid()
        );
        assert_eq!(w.updates().len(), 1);
        assert_eq!(w.updated_changes(), 1);
    }

    #[tokio::test]
    async fn each_field_changes_alone() {
        let w = world().await;
        let album = w.album().await;

        for (change, expected) in [
            (title("Alps"), ("Alps", "", "taken_desc")),
            (
                patch(None, Some("Snow"), None),
                ("Alps", "Snow", "taken_desc"),
            ),
            (
                patch(None, None, Some("taken_asc")),
                ("Alps", "Snow", "taken_asc"),
            ),
            // An empty description clears it.
            (patch(None, Some(""), None), ("Alps", "", "taken_asc")),
        ] {
            w.edit(album, change).await.unwrap();
            let row = w.row(album).await;
            assert_eq!((&*row.title, &*row.description, &*row.sort), expected);
        }
        assert_eq!(w.row(album).await.revision, 5);
    }

    #[tokio::test]
    async fn stale_rename_is_412_problem() {
        let w = world().await;
        let album = w.album().await;
        let read = w.row(album).await.revision;
        w.edit(album, title("First")).await.unwrap();
        let before = w.row(album).await;
        let (events, activities, changes) = (
            w.updates().len(),
            w.update_activities().len(),
            w.updated_changes(),
        );

        let stale = w
            .edit_with(&w.owner, album, expecting(read), title("Second"))
            .await
            .unwrap_err();

        assert_eq!(status(&stale), 412);
        assert_eq!(stale.type_uri(), "urn:stube:problem:precondition-failed");
        // A stale caller is told to re-read before it is told what to fix.
        let blank = w
            .edit_with(&w.owner, album, expecting(read), title("  "))
            .await
            .unwrap_err();
        assert_eq!(status(&blank), 412);
        assert_eq!(w.row(album).await, before);
        assert_eq!(w.updates().len(), events);
        assert_eq!(w.update_activities().len(), activities);
        assert_eq!(w.updated_changes(), changes);
    }

    #[tokio::test]
    async fn blank_title_is_validation_problem() {
        let w = world().await;
        let album = w.album().await;
        let before = w.row(album).await;

        for (bad, pointer) in [
            (title("   "), "/title"),
            (title(""), "/title"),
            (title(&"t".repeat(201)), "/title"),
            (
                patch(Some("ok"), Some(&"d".repeat(2001)), None),
                "/description",
            ),
        ] {
            let problem = w.edit(album, bad).await.unwrap_err();
            assert_eq!(status(&problem), 400);
            assert_eq!(problem.type_uri(), "urn:stube:problem:validation");
            let body = serde_json::to_string(&problem).unwrap();
            assert!(body.contains(pointer), "{body}");
        }
        // The limits themselves fit: 200 characters of title, 2000 of description.
        w.edit(
            album,
            patch(Some(&"é".repeat(200)), Some(&"d".repeat(2000)), None),
        )
        .await
        .unwrap();
        assert_eq!(w.row(album).await.revision, before.revision + 1);
    }

    #[tokio::test]
    async fn unknown_sort_is_validation_problem() {
        let w = world().await;
        let album = w.album().await;
        let before = w.row(album).await;

        let problem = w
            .edit(album, patch(Some("Alps"), None, Some("newest")))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 400);
        let body = serde_json::to_string(&problem).unwrap();
        assert!(body.contains("/sort"), "{body}");
        // One fault rejects the whole request: the valid title did not apply.
        w.assert_untouched(album, &before).await;
    }

    #[test]
    fn parse_names_held_and_unknown_fields() {
        for (body, pointer) in [
            (
                r#"{"cover_asset_id":"stube:photos:asset:x"}"#,
                "/cover_asset_id",
            ),
            (r#"{"title":"a","link_token":"x"}"#, "/link_token"),
            (r#"{"role":"owner"}"#, "/role"),
            (r#"{"title":7}"#, "/title"),
            (r#"{"description":null}"#, "/description"),
            (r#"{"sort":["taken_asc"]}"#, "/sort"),
            ("{}", ""),
            ("[]", ""),
            ("", ""),
        ] {
            let problem = PhotosUpdateAlbum::parse(body.as_bytes()).unwrap_err();
            assert_eq!(status(&problem), 400, "{body}");
            assert_eq!(problem.type_uri(), "urn:stube:problem:validation", "{body}");
            let text = serde_json::to_string(&problem).unwrap();
            assert!(
                text.contains(&format!("\"pointer\":\"{pointer}\"")),
                "{body}: {text}"
            );
        }
        let all =
            PhotosUpdateAlbum::parse(br#"{"title":"a","description":"b","sort":"taken_asc"}"#)
                .unwrap();
        assert_eq!(all, patch(Some("a"), Some("b"), Some("taken_asc")));
    }

    #[test]
    fn parse_escapes_field_names_in_pointers() {
        for (body, pointer) in [
            (r#"{"a/b":1}"#, "/a~1b"),
            (r#"{"a~b":1}"#, "/a~0b"),
            (r#"{"~1":1}"#, "/~01"),
        ] {
            let problem = PhotosUpdateAlbum::parse(body.as_bytes()).unwrap_err();
            let text = serde_json::to_string(&problem).unwrap();
            assert!(
                text.contains(&format!("\"pointer\":\"{pointer}\"")),
                "{body}: {text}"
            );
        }
    }

    #[tokio::test]
    async fn noop_patch_keeps_revision_and_records_nothing() {
        let w = world().await;
        let album = w.album().await;
        w.edit(album, patch(Some("Alps"), Some("Snow"), Some("taken_asc")))
            .await
            .unwrap();
        let before = w.row(album).await;
        let (events, activities, changes) = (
            w.updates().len(),
            w.update_activities().len(),
            w.updated_changes(),
        );

        // Every value equals the stored one, the title once trimmed.
        let same = w
            .edit(
                album,
                patch(Some("  Alps "), Some("Snow"), Some("taken_asc")),
            )
            .await
            .unwrap();
        let partial = w
            .edit(album, patch(None, Some("Snow"), None))
            .await
            .unwrap();

        for answer in [&same, &partial] {
            assert_eq!(answer.revision, before.revision);
            assert_eq!(answer.updated_at, before.updated_at);
            assert_eq!(answer.title, "Alps");
        }
        assert_eq!(w.row(album).await, before);
        assert_eq!(w.updates().len(), events);
        assert_eq!(w.update_activities().len(), activities);
        assert_eq!(w.updated_changes(), changes);
        // Even a no-op needs the revision the caller read.
        let stale = w
            .edit_with(&w.owner, album, expecting(9), title("Alps"))
            .await
            .unwrap_err();
        assert_eq!(status(&stale), 412);
    }

    /// What every caller who may not edit the album gets: the same status for a stale
    /// revision, a bad value and a good one, and nothing changed.
    async fn assert_refused(w: &World, who: &Principal, album: Uuid, expected: u16) {
        let before = w.row(album).await;
        for (precondition, attempt) in [
            (before.revision, title("Mine now")),
            (before.revision + 5, title("Mine now")),
            (before.revision, title("   ")),
            (before.revision, patch(None, None, Some("newest"))),
        ] {
            let problem = w
                .edit_with(who, album, expecting(precondition), attempt)
                .await
                .unwrap_err();
            assert_eq!(status(&problem), expected);
        }
        w.assert_untouched(album, &before).await;
    }

    #[tokio::test]
    async fn other_member_patch_is_404_problem() {
        let w = world().await;
        let album = w.album().await;
        let other = member(w.db(), w.home, "member").await;

        assert_refused(&w, &other, album, 404).await;
    }

    #[tokio::test]
    async fn admin_patch_is_404_problem() {
        let w = world().await;
        let album = w.album().await;
        let admin = member(w.db(), w.home, "admin").await;

        assert_refused(&w, &admin, album, 404).await;
    }

    #[tokio::test]
    async fn cross_household_patch_is_404_problem() {
        let w = world().await;
        let album = w.album().await;
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let before = w.row(album).await;

        // The stranger acts in their own household, where the album does not exist.
        let mut tx = begin(w.db(), elsewhere).await;
        let problem = update(
            &w.h.ctx,
            &mut tx,
            &stranger,
            album,
            expecting(1),
            title("Mine"),
        )
        .await
        .unwrap_err();
        let unknown = w
            .edit_with(&w.owner, Uuid::now_v7(), expecting(1), title("Nobody's"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 404);
        assert_eq!(status(&unknown), 404);
        w.assert_untouched(album, &before).await;
    }

    #[tokio::test]
    async fn guest_patch_is_404_problem() {
        let w = world().await;
        let album = w.album().await;
        let guest = w.owner.clone().with_membership_role(Role::Guest);
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("r"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_account_id(w.owner.account_id().unwrap())
        .with_household_id(w.home);

        assert_refused(&w, &guest, album, 404).await;
        assert_refused(&w, &roleless, album, 404).await;
    }

    #[tokio::test]
    async fn link_principal_patch_is_403_problem() {
        let w = world().await;
        let album = w.album().await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_household_id(w.home);

        assert_refused(&w, &link, album, 403).await;
    }

    #[tokio::test]
    async fn sort_change_invalidates_listing_cursor() {
        let w = world().await;
        let album = w.album().await;
        let mut tx = begin(w.db(), w.home).await;
        for taken in [
            "2026-07-12 10:00:00",
            "2026-07-12 11:00:00",
            "2026-07-12 12:00:00",
        ] {
            held(&mut tx, album, &w.owner, taken).await;
        }
        tx.commit().await.unwrap();
        let first = || PageRequest {
            cursor: None,
            limit: Some(1),
        };
        let mut tx = begin(w.db(), w.home).await;
        let cursor = list_assets(&w.h.ctx, &mut tx, &w.owner, album, &first(), 1000)
            .await
            .unwrap()
            .next_cursor
            .unwrap();
        drop(tx);

        // A new title keeps the cursor good; a new sort order ends it.
        w.edit(album, title("Renamed")).await.unwrap();
        let mut tx = begin(w.db(), w.home).await;
        let again = PageRequest {
            cursor: Some(cursor.clone()),
            limit: Some(1),
        };
        list_assets(&w.h.ctx, &mut tx, &w.owner, album, &again, 1000)
            .await
            .unwrap();
        drop(tx);
        w.edit(album, patch(None, None, Some("taken_asc")))
            .await
            .unwrap();
        let mut tx = begin(w.db(), w.home).await;
        let stale = list_assets(&w.h.ctx, &mut tx, &w.owner, album, &again, 1000)
            .await
            .unwrap_err();

        assert_eq!(status(&stale), 400);
        assert_eq!(stale.type_uri(), "urn:stube:problem:validation");
        let restarted = list_assets(&w.h.ctx, &mut tx, &w.owner, album, &first(), 1000)
            .await
            .unwrap();
        assert_eq!(restarted.items.len(), 1);
        assert!(restarted.next_cursor.is_some());
    }

    #[tokio::test]
    async fn updated_event_has_no_title() {
        let w = world().await;
        let album = w.album().await;

        w.edit(
            album,
            patch(
                Some("Surprise party"),
                Some("Keep it secret"),
                Some("added_desc"),
            ),
        )
        .await
        .unwrap();

        let events = w.updates();
        assert_eq!(events.len(), 1);
        let data: serde_json::Value = serde_json::from_str(&events[0].data).unwrap();
        assert_eq!(
            data,
            serde_json::json!({ "revision": 2, "change": "details-updated" })
        );
        assert!(!events[0].data.contains("Surprise"));
        assert!(!events[0].data.contains("secret"));
        assert_eq!(events[0].subject.uuid(), album);
        assert_eq!(events[0].subject_version, Some(2));
        let activities = w.update_activities();
        assert!(activities[0].target.is_none());
        let serialized = format!("{activities:?}");
        assert!(!serialized.contains("Surprise"), "{serialized}");
    }

    #[tokio::test]
    async fn forced_rls_keeps_an_edit_inside_its_household() {
        let w = world().await;
        let album = w.album().await;
        let elsewhere = household(w.db(), "B").await;
        let before = w.row(album).await;

        let mut tx = begin(w.db(), elsewhere).await;
        let touched = sqlx::query(
            "UPDATE albums SET title = 'x', description = 'x', sort = 'taken_asc', \
             revision = revision + 1 WHERE id = $1",
        )
        .bind(album)
        .execute(tx.conn())
        .await
        .unwrap()
        .rows_affected();
        tx.commit().await.unwrap();

        assert_eq!(touched, 0);
        assert_eq!(w.row(album).await, before);
    }

    /// The first edit has not committed; the second starts meanwhile with the same revision
    /// and must wait for the album row, then find the revision gone.
    #[tokio::test]
    async fn racing_edits_with_one_revision_let_one_win() {
        let w = world().await;
        let album = w.album().await;
        let read = w.row(album).await.revision;
        let mut open = begin(w.db(), w.home).await;
        update(
            &w.h.ctx,
            &mut open,
            &w.owner,
            album,
            expecting(read),
            title("First"),
        )
        .await
        .unwrap();
        let second = w.edit_with(&w.owner, album, expecting(read), title("Second"));
        tokio::pin!(second);
        let waiter = wait_for_lock_waiter(w.db(), "FOR UPDATE");
        tokio::pin!(waiter);
        tokio::select! {
            () = &mut waiter => {}
            done = &mut second => panic!("the second edit finished without waiting: {done:?}"),
        }
        open.commit().await.unwrap();

        let second = tokio::time::timeout(Duration::from_secs(10), second)
            .await
            .expect("the second edit did not finish after the first committed")
            .unwrap_err();

        assert_eq!(status(&second), 412);
        let row = w.row(album).await;
        assert_eq!((row.title.as_str(), row.revision), ("First", read + 1));
    }

    impl World {
        /// A photo the owner holds, in `album`, taken at `taken`.
        async fn photo_in(&self, album: Uuid, taken: &str) -> Uuid {
            let mut tx = begin(self.db(), self.home).await;
            let id = held(&mut tx, album, &self.owner, taken).await;
            tx.commit().await.unwrap();
            id
        }

        /// The cover the row holds: the chosen one, if any.
        async fn chosen_cover(&self, album: Uuid) -> Option<Uuid> {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query_scalar("SELECT cover_asset_id FROM albums WHERE id = $1")
                .bind(album)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        /// The cover the owner is shown, by the album itself and by the list.
        async fn shown_covers(&self, album: Uuid) -> (Option<String>, Option<String>) {
            let mut tx = begin(self.db(), self.home).await;
            let got = albums::get(&self.h.ctx, &mut tx, &self.owner, album)
                .await
                .unwrap();
            let page = albums::list(
                &self.h.ctx,
                &mut tx,
                &self.owner,
                &albums::AlbumsQuery::default(),
                1000,
            )
            .await
            .unwrap();
            let id = global_id(album).unwrap().to_string();
            let listed = page.items.into_iter().find(|a| a.id == id).unwrap();
            (got.cover, listed.cover)
        }

        /// A photo `who` holds in `home`, outside any album, and the file it comes from.
        async fn photo_of(&self, who: &Principal, home: HouseholdId, taken: &str) -> (Uuid, Uuid) {
            let mut tx = begin(self.db(), home).await;
            let file = Uuid::now_v7();
            let id = crate::http::tests::asset(&mut tx, who, file, taken).await;
            tx.commit().await.unwrap();
            (id, file)
        }

        /// Puts `photo` in `album` as a row, as an album that held it before a rule did.
        async fn join(&self, album: Uuid, photo: Uuid) {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query(
                "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(album)
            .bind(photo)
            .bind(self.owner.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn sql(&self, statement: &'static str, id: Uuid) {
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query(statement)
                .bind(id)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// Takes `who`'s `viewer` tuple on `file` away: they lose `library` of its photos.
        async fn revoke(&self, who: &Principal, file: Uuid) {
            let viewer = TupleKey::new(
                ObjectRef::new("files/file", file),
                "viewer",
                SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
            );
            let mut tx = begin(self.db(), self.home).await;
            crate::test_support::engine()
                .write(&mut tx, who, &[], &[viewer])
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// How many updated events, update activities and updated changes exist.
        fn recorded(&self) -> (usize, usize, usize) {
            (
                self.updates().len(),
                self.update_activities().len(),
                self.updated_changes(),
            )
        }
    }

    #[tokio::test]
    async fn owner_sets_cover_bumps_revision() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        let newer = w.photo_in(album, "2026-07-12 10:00:00").await;
        let before = w.row(album).await;
        assert_eq!(w.shown_covers(album).await.0, Some(global_asset(newer)));

        let edited = w.edit(album, cover_to(older)).await.unwrap();

        assert_eq!(edited.cover, Some(global_asset(older)));
        assert_eq!(edited.revision, before.revision + 1);
        let after = w.row(album).await;
        assert_eq!(after.revision, before.revision + 1);
        assert!(after.updated_at > before.updated_at);
        assert_eq!(w.chosen_cover(album).await, Some(older));
        // Only the cover moved.
        assert_eq!(
            (&*after.title, &*after.description, &*after.sort),
            (&*before.title, &*before.description, &*before.sort)
        );
        assert_eq!(w.recorded(), (1, 1, 1));
        assert_eq!(
            w.update_activities()[0].actor.uuid(),
            w.owner.account_id().unwrap().uuid()
        );
    }

    #[tokio::test]
    async fn null_cover_falls_back_to_newest() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        let newer = w.photo_in(album, "2026-07-12 10:00:00").await;
        w.edit(album, cover_to(older)).await.unwrap();
        assert_eq!(w.shown_covers(album).await.0, Some(global_asset(older)));

        let cleared = w.edit(album, clear_cover()).await.unwrap();

        assert_eq!(cleared.cover, Some(global_asset(newer)));
        assert_eq!(w.chosen_cover(album).await, None);
        assert_eq!(w.row(album).await.revision, 3);
        assert_eq!(w.recorded(), (2, 2, 2));
        let (got, listed) = w.shown_covers(album).await;
        assert_eq!(
            (got, listed),
            (Some(global_asset(newer)), Some(global_asset(newer)))
        );
    }

    #[tokio::test]
    async fn omitted_cover_keeps_it() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        w.photo_in(album, "2026-07-12 10:00:00").await;
        w.edit(album, cover_to(older)).await.unwrap();

        // Every other field alone leaves the cover where it was.
        for change in [
            title("Alps"),
            patch(None, Some("Snow"), None),
            patch(None, None, Some("taken_asc")),
        ] {
            let edited = w.edit(album, change).await.unwrap();
            assert_eq!(edited.cover, Some(global_asset(older)));
            assert_eq!(w.chosen_cover(album).await, Some(older));
        }
        assert_eq!(w.row(album).await.revision, 5);
    }

    #[tokio::test]
    async fn cover_and_title_change_together_in_one_revision() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        w.photo_in(album, "2026-07-12 10:00:00").await;
        let mut both = cover_to(older);
        both.title = Some("Alps".to_owned());

        let edited = w.edit(album, both).await.unwrap();

        assert_eq!((edited.title.as_str(), edited.revision), ("Alps", 2));
        assert_eq!(edited.cover, Some(global_asset(older)));
        assert_eq!(w.recorded(), (1, 1, 1));
    }

    #[tokio::test]
    async fn noop_cover_keeps_revision() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        w.photo_in(album, "2026-07-12 10:00:00").await;

        // No cover is chosen yet, so clearing it changes nothing.
        let none = w.edit(album, clear_cover()).await.unwrap();
        assert_eq!(none.revision, 1);
        w.edit(album, cover_to(older)).await.unwrap();
        let before = w.row(album).await;
        let recorded = w.recorded();

        let same = w.edit(album, cover_to(older)).await.unwrap();
        let same_with_title = {
            let mut patch = cover_to(older);
            patch.title = Some("  Trip ".to_owned());
            w.edit(album, patch).await.unwrap()
        };

        for answer in [&same, &same_with_title] {
            assert_eq!(answer.revision, before.revision);
            assert_eq!(answer.updated_at, before.updated_at);
            assert_eq!(answer.cover, Some(global_asset(older)));
        }
        assert_eq!(w.row(album).await, before);
        assert_eq!(w.recorded(), recorded);
        // Even a no-op needs the revision the caller read.
        let stale = w
            .edit_with(&w.owner, album, expecting(9), cover_to(older))
            .await
            .unwrap_err();
        assert_eq!(status(&stale), 412);
    }

    #[tokio::test]
    async fn hidden_trashed_revoked_absent_withheld_clip_and_foreign_cover_is_one_validation() {
        let w = world().await;
        let album = w.album().await;
        let keep = w.photo_in(album, "2026-07-10 10:00:00").await;
        let hidden = w.photo_in(album, "2026-07-11 10:00:00").await;
        let trashed = w.photo_in(album, "2026-07-12 10:00:00").await;
        let (revoked, revoked_file) = w.photo_of(&w.owner, w.home, "2026-07-13 10:00:00").await;
        w.join(album, revoked).await;
        let (still, clip, _) = crate::http::tests::live_photo(w.db(), w.home, &w.owner).await;
        w.join(album, still).await;
        w.join(album, clip).await;
        // Not in the album: a photo the owner holds, one another member holds, one no one has.
        let outside = w.photo_of(&w.owner, w.home, "2026-07-14 10:00:00").await.0;
        let other = member(w.db(), w.home, "member").await;
        let theirs = w.photo_of(&other, w.home, "2026-07-14 11:00:00").await.0;
        // A photo of another household, under an id the owner is told about nowhere.
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let foreign = w
            .photo_of(&stranger, elsewhere, "2026-07-14 12:00:00")
            .await
            .0;
        let mut tx = begin(w.db(), w.home).await;
        hide(&mut tx, hidden, &w.owner).await;
        tx.commit().await.unwrap();
        w.sql(
            "UPDATE assets SET trashed_at = now() WHERE id = $1",
            trashed,
        )
        .await;
        w.revoke(&w.owner, revoked_file).await;
        let before = w.row(album).await;

        let mut problems = Vec::new();
        for refused in [
            hidden,
            trashed,
            revoked,
            clip,
            outside,
            theirs,
            foreign,
            Uuid::now_v7(),
        ] {
            let problem = w.edit(album, cover_to(refused)).await.unwrap_err();
            assert_eq!(status(&problem), 400, "{refused}");
            assert_eq!(problem.type_uri(), "urn:stube:problem:validation");
            let body = serde_json::to_string(&problem).unwrap();
            assert!(body.contains("\"pointer\":\"/cover\""), "{body}");
            assert!(body.contains(COVER_REFUSED), "{body}");
            assert!(!body.contains(&refused.to_string()), "{body}");
            problems.push(body);
        }
        // One answer for every reason, so none of them is told apart.
        assert!(
            problems.windows(2).all(|pair| pair[0] == pair[1]),
            "{problems:?}"
        );
        w.assert_untouched(album, &before).await;
        assert_eq!(w.chosen_cover(album).await, None);
        // The paired still and a held photo are fine: the refusals are about the photos.
        w.edit(album, cover_to(still)).await.unwrap();
        w.edit(album, cover_to(keep)).await.unwrap();
        assert_eq!(w.chosen_cover(album).await, Some(keep));
    }

    #[tokio::test]
    async fn malformed_cover_is_validation_that_names_the_format() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo_in(album, "2026-07-10 10:00:00").await;
        let before = w.row(album).await;

        for bad in [
            String::new(),
            photo.to_string(),
            format!("stube:photos:album:{photo}"),
            format!("stube:files:file:{photo}"),
            "stube:photos:asset:nope".to_owned(),
        ] {
            let problem = w
                .edit(
                    album,
                    PhotosUpdateAlbum {
                        cover: Some(CoverChange::Set(bad.clone())),
                        ..PhotosUpdateAlbum::default()
                    },
                )
                .await
                .unwrap_err();
            assert_eq!(status(&problem), 400, "{bad}");
            let body = serde_json::to_string(&problem).unwrap();
            assert!(body.contains("\"pointer\":\"/cover\""), "{bad}: {body}");
        }
        w.assert_untouched(album, &before).await;
    }

    /// What every caller who may not edit the album gets for a cover: the same status for a
    /// real photo, a null, a stale revision and a made-up id, and nothing changed.
    async fn assert_cover_refused(
        w: &World,
        who: &Principal,
        album: Uuid,
        photo: Uuid,
        expected: u16,
    ) {
        let before = w.row(album).await;
        for (precondition, attempt) in [
            (before.revision, cover_to(photo)),
            (before.revision + 5, cover_to(photo)),
            (before.revision, cover_to(Uuid::now_v7())),
            (before.revision, clear_cover()),
        ] {
            let problem = w
                .edit_with(who, album, expecting(precondition), attempt)
                .await
                .unwrap_err();
            assert_eq!(status(&problem), expected);
        }
        w.assert_untouched(album, &before).await;
        assert_eq!(w.chosen_cover(album).await, None);
    }

    #[tokio::test]
    async fn other_member_admin_guest_and_household_cover_is_404_and_link_is_403() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo_in(album, "2026-07-10 10:00:00").await;
        let other = member(w.db(), w.home, "member").await;
        let admin = member(w.db(), w.home, "admin").await;
        let guest = w.owner.clone().with_membership_role(Role::Guest);
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("l"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_household_id(w.home);

        for who in [&other, &admin, &guest] {
            assert_cover_refused(&w, who, album, photo, 404).await;
        }
        assert_cover_refused(&w, &link, album, photo, 403).await;

        // Another household does not see the album at all.
        let elsewhere = household(w.db(), "B").await;
        let stranger = member(w.db(), elsewhere, "member").await;
        let before = w.row(album).await;
        let mut tx = begin(w.db(), elsewhere).await;
        let problem = update(
            &w.h.ctx,
            &mut tx,
            &stranger,
            album,
            expecting(1),
            cover_to(photo),
        )
        .await
        .unwrap_err();
        assert_eq!(status(&problem), 404);
        w.assert_untouched(album, &before).await;
    }

    #[tokio::test]
    async fn cover_validation_after_authorization_and_revision() {
        let w = world().await;
        let album = w.album().await;
        let photo = w.photo_in(album, "2026-07-10 10:00:00").await;
        let read = w.row(album).await.revision;
        w.edit(album, title("Moved on")).await.unwrap();
        let before = w.row(album).await;
        let recorded = w.recorded();
        let outside = Uuid::now_v7();
        let other = member(w.db(), w.home, "member").await;

        // A caller who may not see the album learns nothing from a bad cover: 404.
        let denied = w
            .edit_with(&other, album, expecting(read), cover_to(outside))
            .await
            .unwrap_err();
        assert_eq!(status(&denied), 404);
        // A stale owner is told to re-read before the cover is judged: 412.
        let stale = w
            .edit_with(&w.owner, album, expecting(read), cover_to(outside))
            .await
            .unwrap_err();
        assert_eq!(status(&stale), 412);
        let stale_good = w
            .edit_with(&w.owner, album, expecting(read), cover_to(photo))
            .await
            .unwrap_err();
        assert_eq!(status(&stale_good), 412);
        // A current owner is told what is wrong, the title's fault beside the cover's.
        let mut both = cover_to(outside);
        both.title = Some("   ".to_owned());
        let invalid = w
            .edit_with(&w.owner, album, expecting(before.revision), both)
            .await
            .unwrap_err();
        assert_eq!(status(&invalid), 400);
        let body = serde_json::to_string(&invalid).unwrap();
        assert!(body.contains("\"pointer\":\"/title\""), "{body}");
        assert!(body.contains("\"pointer\":\"/cover\""), "{body}");
        assert_eq!(w.row(album).await, before);
        assert_eq!(w.recorded(), recorded);
    }

    #[tokio::test]
    async fn stale_cover_choice_never_overwrites_a_newer_cover() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        let middle = w.photo_in(album, "2026-07-11 10:00:00").await;
        w.photo_in(album, "2026-07-12 10:00:00").await;
        let read = w.row(album).await.revision;
        // Another device chooses a cover after this one read the album.
        w.edit(album, cover_to(middle)).await.unwrap();

        let stale = w
            .edit_with(&w.owner, album, expecting(read), cover_to(older))
            .await
            .unwrap_err();
        let stale_clear = w
            .edit_with(&w.owner, album, expecting(read), clear_cover())
            .await
            .unwrap_err();

        assert_eq!(status(&stale), 412);
        assert_eq!(status(&stale_clear), 412);
        assert_eq!(w.chosen_cover(album).await, Some(middle));
        assert_eq!(w.row(album).await.revision, read + 1);
    }

    #[tokio::test]
    async fn cover_shown_by_get_and_list() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        let newer = w.photo_in(album, "2026-07-12 10:00:00").await;
        assert_eq!(
            w.shown_covers(album).await,
            (Some(global_asset(newer)), Some(global_asset(newer)))
        );

        w.edit(album, cover_to(older)).await.unwrap();

        assert_eq!(
            w.shown_covers(album).await,
            (Some(global_asset(older)), Some(global_asset(older)))
        );
    }

    #[tokio::test]
    async fn cover_event_has_no_ids() {
        let w = world().await;
        let album = w.album().await;
        let older = w.photo_in(album, "2026-07-10 10:00:00").await;
        w.photo_in(album, "2026-07-12 10:00:00").await;

        w.edit(album, cover_to(older)).await.unwrap();
        w.edit(album, clear_cover()).await.unwrap();

        let events = w.updates();
        assert_eq!(events.len(), 2);
        for (event, revision) in events.iter().zip([2, 3]) {
            let data: serde_json::Value = serde_json::from_str(&event.data).unwrap();
            assert_eq!(
                data,
                serde_json::json!({ "revision": revision, "change": "details-updated" })
            );
            assert!(!event.data.contains(&older.to_string()), "{}", event.data);
            assert_eq!(event.subject.uuid(), album);
            assert_eq!(event.subject_version, Some(revision));
        }
        for activity in w.update_activities() {
            assert!(activity.target.is_none());
            assert!(!format!("{activity:?}").contains(&older.to_string()));
        }
    }

    #[test]
    fn parse_reads_cover_as_id_null_or_left_out() {
        let id = global_asset(Uuid::now_v7());
        let set = PhotosUpdateAlbum::parse(format!(r#"{{"cover":"{id}"}}"#).as_bytes()).unwrap();
        assert_eq!(set.cover, Some(CoverChange::Set(id)));
        // `null` alone is a request: it is told apart from a body that names nothing.
        let cleared = PhotosUpdateAlbum::parse(br#"{"cover":null}"#).unwrap();
        assert_eq!(cleared.cover, Some(CoverChange::Clear));
        let left_out = PhotosUpdateAlbum::parse(br#"{"title":"a"}"#).unwrap();
        assert_eq!(left_out.cover, None);
        let both = PhotosUpdateAlbum::parse(br#"{"title":"a","cover":null}"#).unwrap();
        assert_eq!(
            (both.title.as_deref(), both.cover),
            (Some("a"), Some(CoverChange::Clear))
        );

        for (body, pointer) in [
            (r#"{"cover":7}"#, "/cover"),
            (r#"{"cover":["x"]}"#, "/cover"),
            (r#"{"cover":{"id":"x"}}"#, "/cover"),
            (r#"{"cover":true}"#, "/cover"),
            (r#"{"cover":null,"cover_asset_id":null}"#, "/cover_asset_id"),
            (r#"{"cover":null,"title":null}"#, "/title"),
        ] {
            let problem = PhotosUpdateAlbum::parse(body.as_bytes()).unwrap_err();
            let text = serde_json::to_string(&problem).unwrap();
            assert!(
                text.contains(&format!("\"pointer\":\"{pointer}\"")),
                "{body}: {text}"
            );
        }
    }

    #[test]
    fn deserializing_keeps_null_apart_from_left_out() {
        let null: PhotosUpdateAlbum = serde_json::from_str(r#"{"cover":null}"#).unwrap();
        let out: PhotosUpdateAlbum = serde_json::from_str("{}").unwrap();
        assert_eq!((null.cover, out.cover), (Some(CoverChange::Clear), None));
    }

    impl World {
        /// Someone else's photo in `album`, passed on to them and the owner as a contribution is.
        async fn contributed(&self, album: Uuid, taken: &str) -> (Uuid, Principal) {
            let who = member(self.db(), self.home, "member").await;
            let photo = self.photo_of(&who, self.home, taken).await.0;
            let mut tx = begin(self.db(), self.home).await;
            sqlx::query(
                "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(album)
            .bind(photo)
            .bind(who.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            share_album(&mut tx, &self.owner, album, &who, &[photo]).await;
            tx.commit().await.unwrap();
            (photo, who)
        }

        /// The owner's cover, whether it was chosen, and the list's cover.
        async fn told(&self, album: Uuid) -> (Option<String>, bool, Option<String>) {
            let mut tx = begin(self.db(), self.home).await;
            let got = albums::get(&self.h.ctx, &mut tx, &self.owner, album)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            (
                got.cover,
                got.cover_chosen == Some(true),
                self.shown_covers(album).await.1,
            )
        }
    }

    fn told_as(photo: Uuid, chosen: bool) -> (Option<String>, bool, Option<String>) {
        (Some(global_asset(photo)), chosen, Some(global_asset(photo)))
    }

    /// What takes a contributed photo out of sight for a while, and what brings it back.
    const WHILE_AWAY: [(&str, &str); 2] = [
        (
            "DELETE FROM album_grants WHERE asset_id = $1",
            "INSERT INTO album_grants (household_id, album_id, asset_id) \
             SELECT household_id, album_id, asset_id FROM album_items WHERE asset_id = $1",
        ),
        (
            "UPDATE assets SET trashed_at = now() WHERE id = $1",
            "UPDATE assets SET trashed_at = NULL WHERE id = $1",
        ),
    ];

    /// The cover `who` is told, whether it was chosen, and the cover of their album list.
    async fn answer(
        w: &World,
        who: &Principal,
        album: Uuid,
    ) -> (Option<String>, bool, Option<String>) {
        let mut tx = begin(w.db(), w.home).await;
        let got = albums::get(&w.h.ctx, &mut tx, who, album).await.unwrap();
        let query = albums::AlbumsQuery {
            filter: Some("all".into()),
            ..Default::default()
        };
        let page = albums::list(&w.h.ctx, &mut tx, who, &query, 1000)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let id = global_id(album).unwrap().to_string();
        let listed = page.items.into_iter().find(|a| a.id == id).unwrap();
        (got.cover, got.cover_chosen == Some(true), listed.cover)
    }

    async fn run(w: &World, sql: &'static str, ids: &[Uuid]) {
        let mut tx = begin(w.db(), w.home).await;
        for id in ids {
            sqlx::query(sql).bind(id).execute(tx.conn()).await.unwrap();
        }
        tx.commit().await.unwrap();
    }

    /// An album where someone's contribution is chosen as cover and the owner holds an
    /// identical copy of it, beside the owner, a contributor and a viewer.
    async fn chosen_with_a_copy(
        w: &World,
        copy_taken: &str,
    ) -> (Uuid, Uuid, Uuid, [(&'static str, Principal); 3]) {
        let album = w.album().await;
        let copy = w.photo_in(album, copy_taken).await;
        let other = w.photo_in(album, "2026-07-12 10:00:00").await;
        let (chosen, _) = w.contributed(album, "2026-07-10 10:00:00").await;
        let (_, contributor) = w.contributed(album, "2026-07-01 10:00:00").await;
        let viewer = member(w.db(), w.home, "member").await;
        let mut tx = begin(w.db(), w.home).await;
        share_album(&mut tx, &w.owner, album, &viewer, &[copy, other]).await;
        tx.commit().await.unwrap();
        run(
            w,
            "UPDATE assets SET content_blake3 = decode(repeat('cd', 32), 'hex') WHERE id = $1",
            &[copy, chosen],
        )
        .await;
        w.edit(album, cover_to(chosen)).await.unwrap();
        let owner = w.owner.clone();
        let callers = [
            ("owner", owner),
            ("contributor", contributor),
            ("viewer", viewer),
        ];
        (album, chosen, copy, callers)
    }

    #[tokio::test]
    async fn a_hidden_choice_neither_names_nor_picks_the_cover() {
        let w = world().await;
        for (away, back) in WHILE_AWAY {
            // The identical copy is older than another photo, then the newest one.
            for copy_taken in ["2026-07-05 10:00:00", "2026-07-20 10:00:00"] {
                let (album, chosen, copy, callers) = chosen_with_a_copy(&w, copy_taken).await;
                for (name, who) in &callers {
                    assert!(answer(&w, who, album).await.1, "{name} before {away}");
                }

                run(&w, away, &[chosen]).await;

                for (name, who) in &callers {
                    let (cover, told, listed) = answer(&w, who, album).await;
                    let newest = if copy_taken.starts_with("2026-07-20") {
                        Some(global_asset(copy))
                    } else {
                        None
                    };
                    assert!(!told, "{name} {away} {copy_taken}");
                    assert_ne!(cover, Some(global_asset(chosen)), "{name} {away}");
                    assert_eq!(listed, cover, "{name} {away} {copy_taken}");
                    match newest {
                        Some(newest) => assert_eq!(cover, Some(newest), "{name} {away}"),
                        None => assert_ne!(
                            cover,
                            Some(global_asset(copy)),
                            "{name} {away}: the hidden choice picked the cover"
                        ),
                    }
                }
                run(&w, back, &[chosen]).await;
            }
        }
    }

    #[tokio::test]
    async fn a_visible_choice_counts_when_an_own_copy_stands_in() {
        let w = world().await;
        let (album, _, copy, callers) = chosen_with_a_copy(&w, "2026-07-05 10:00:00").await;
        let (_, owner) = &callers[0];

        let (cover, told, listed) = answer(&w, owner, album).await;

        assert_eq!((cover, told), (Some(global_asset(copy)), true));
        assert_eq!(listed, Some(global_asset(copy)));
    }

    #[tokio::test]
    async fn owner_chooses_a_photo_someone_else_added() {
        let w = world().await;
        let album = w.album().await;
        let mine = w.photo_in(album, "2026-07-10 10:00:00").await;
        let (theirs, _) = w.contributed(album, "2026-07-09 10:00:00").await;
        assert_eq!(w.told(album).await, told_as(mine, false));

        let edited = w.edit(album, cover_to(theirs)).await.unwrap();

        assert_eq!(edited.cover, Some(global_asset(theirs)));
        assert_eq!(edited.cover_chosen, Some(true));
        assert_eq!(w.told(album).await, told_as(theirs, true));
        let cleared = w.edit(album, clear_cover()).await.unwrap();
        assert_eq!(cleared.cover_chosen, Some(false));
        assert_eq!(w.told(album).await, told_as(mine, false));
    }

    #[tokio::test]
    async fn a_contributor_cannot_choose_the_cover() {
        let w = world().await;
        let album = w.album().await;
        let (theirs, who) = w.contributed(album, "2026-07-09 10:00:00").await;

        let refused = w
            .edit_with(&who, album, expecting(1), cover_to(theirs))
            .await
            .unwrap_err();

        assert_eq!(status(&refused), 404);
        assert_eq!(w.chosen_cover(album).await, None);
    }

    #[tokio::test]
    async fn a_chosen_cover_out_of_sight_is_not_named_and_returns_with_the_photo() {
        for (away, back) in WHILE_AWAY {
            let w = world().await;
            let album = w.album().await;
            let mine = w.photo_in(album, "2026-07-10 10:00:00").await;
            let (theirs, _) = w.contributed(album, "2026-07-09 10:00:00").await;
            w.edit(album, cover_to(theirs)).await.unwrap();

            w.sql(away, theirs).await;

            assert_eq!(w.told(album).await, told_as(mine, false), "{away}");
            let refused = w.edit(album, cover_to(theirs)).await.unwrap_err();
            assert_eq!(status(&refused), 400, "{away}");

            w.sql(back, theirs).await;

            assert_eq!(w.told(album).await, told_as(theirs, true), "{back}");
        }
    }

    #[tokio::test]
    async fn a_choice_made_while_the_old_one_is_out_of_sight_replaces_it() {
        for newest in [false, true] {
            let w = world().await;
            let album = w.album().await;
            let older = w.photo_in(album, "2026-07-08 10:00:00").await;
            let mine = w.photo_in(album, "2026-07-10 10:00:00").await;
            let (theirs, _) = w.contributed(album, "2026-07-09 10:00:00").await;
            w.edit(album, cover_to(theirs)).await.unwrap();
            let (away, back) = WHILE_AWAY[0];
            w.sql(away, theirs).await;

            let change = if newest {
                clear_cover()
            } else {
                cover_to(older)
            };
            w.edit(album, change).await.unwrap();
            w.sql(back, theirs).await;

            let expected = if newest {
                told_as(mine, false)
            } else {
                told_as(older, true)
            };
            assert_eq!(w.told(album).await, expected);
        }
    }

    #[tokio::test]
    async fn a_chosen_cover_that_is_gone_for_good_is_cleared() {
        for by_owner in [true, false] {
            let w = world().await;
            let album = w.album().await;
            let mine = w.photo_in(album, "2026-07-10 10:00:00").await;
            let (theirs, who) = w.contributed(album, "2026-07-09 10:00:00").await;
            w.edit(album, cover_to(theirs)).await.unwrap();

            let mut tx = begin(w.db(), w.home).await;
            let request = PhotosRemoveAssets {
                assets: vec![global_asset(theirs)],
            };
            let by = if by_owner { &w.owner } else { &who };
            remove(&w.h.ctx, &mut tx, by, album, request).await.unwrap();
            tx.commit().await.unwrap();

            assert_eq!(w.chosen_cover(album).await, None);
            assert_eq!(w.told(album).await, told_as(mine, false));
        }
    }
}
