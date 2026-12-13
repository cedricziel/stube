//! Editing an album's details (photo-albums, owner-only phase): its title, description and
//! sort order. Nothing else about an album is editable here: the cover, sharing and the
//! item list have their own operations.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use serde::Deserialize;
use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::events::NewEvent;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, CoreProblem, FieldError, GlobalId, HouseholdTx, IdempotencyCompletion, ModuleCtx,
    Principal, Problem, StoredResponse,
};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::album_items::{ALBUM_UPDATED, own_album};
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
}

impl PhotosUpdateAlbum {
    /// Reads a request body, as the route and the tool both do: a JSON object that names at
    /// least one of `title`, `description` and `sort`, each a string. Any other field, a
    /// cover or a share link among them, is a fault of its own, pointing at it.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        let fields: BTreeMap<String, serde_json::Value> = serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
        let mut update = Self::default();
        let mut faults = Vec::new();
        for (name, value) in fields {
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
                "name at least one of `title`, `description` and `sort`",
            ));
        }
        if faults.is_empty() {
            Ok(update)
        } else {
            Err(Problem::validation(faults))
        }
    }

    /// The values after trimming the title, or the faults of the ones that do not fit.
    fn checked(self) -> Result<Self, Problem> {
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
        if faults.is_empty() {
            Ok(Self { title, ..self })
        } else {
            Err(Problem::validation(faults))
        }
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
    let (title, description, revision): (String, String, i64) =
        sqlx::query_as("SELECT title, description, revision FROM albums WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
    precondition(revision)?;
    let patch = patch.checked()?;
    let changes = patch.title.as_ref().is_some_and(|new| *new != title)
        || patch
            .description
            .as_ref()
            .is_some_and(|new| *new != description)
        || patch.sort.as_ref().is_some_and(|new| *new != sort);
    if changes {
        let revision: i64 = sqlx::query_scalar(
            "UPDATE albums SET title = coalesce($2, title), \
             description = coalesce($3, description), sort = coalesce($4, sort), \
             revision = revision + 1, updated_at = now() WHERE id = $1 RETURNING revision",
        )
        .bind(id)
        .bind(patch.title)
        .bind(patch.description)
        .bind(patch.sort)
        .fetch_one(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        record(ctx, tx, id, account, revision).await?;
    }
    albums::get(ctx, tx, principal, id).await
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
    use stube_sdk::principal::{Jti, PrincipalKind, Role};
    use stube_sdk::{HouseholdId, PageRequest};

    use stube_sdk::time::OffsetDateTime;

    use super::*;
    use crate::album_listing::list_assets;
    use crate::albums::tests::{Harness, album_of, harness, held, status};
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
}
