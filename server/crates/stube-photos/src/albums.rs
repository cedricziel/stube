//! Albums (photo-albums, design D11), owner-only phase: an album is its owner's private
//! collection. Membership lives in `album_items` alone; the album's only authorization
//! tuple is its `owner`, so an album gives nobody access to a photo (design D11).

use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use stube_sdk::activity::{ActivityType, NewActivity};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::events::{EventType, NewEvent};
use stube_sdk::principal::Role;
use stube_sdk::scope::TxScope;
use stube_sdk::{
    ChangeKind, Contributions, CoreProblem, FieldError, GlobalId, HouseholdTx, ModuleCtx,
    Principal, Problem, time::OffsetDateTime,
};
use stube_sdk::{IdempotencyCompletion, StoredResponse};
use utoipa::ToSchema;
use uuid::Uuid;

/// The event type published when an album is created.
pub(crate) const ALBUM_CREATED: &str = "dev.stube.photos.album.created";

/// A new album as its owner describes it.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct NewAlbum {
    /// 1 to 200 characters, trimmed.
    pub(crate) title: String,
    /// At most 2000 characters; empty when left out.
    #[serde(default)]
    pub(crate) description: Option<String>,
}

impl NewAlbum {
    /// Reads a request body, as the route and the tool both do.
    pub(crate) fn parse(body: &[u8]) -> Result<Self, Problem> {
        serde_json::from_slice(body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))
    }
}

/// An album as its owner sees it.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub(crate) struct Album {
    /// The global album id, `stube:photos:album:<uuid>`.
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) description: String,
    /// The global id of the cover asset, only while the caller holds it in their library.
    pub(crate) cover: Option<String>,
    /// `taken_desc`, `taken_asc` or `added_desc`.
    pub(crate) sort: String,
    /// Counts every change to the album.
    pub(crate) revision: i64,
    /// The caller's role; `owner` while albums are owner-only.
    pub(crate) role: &'static str,
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) created_at: OffsetDateTime,
    #[serde(with = "stube_sdk::time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub(crate) updated_at: OffsetDateTime,
}

impl Album {
    /// The REST path that names the album, which `201 Location` carries.
    pub(crate) fn location(&self) -> String {
        let id = self.id.rsplit(':').next().unwrap_or_default();
        format!("/api/photos/v1/albums/{id}")
    }
}

/// [`create`] in its own household transaction, as the routes and tools call it. A route
/// that holds an idempotency `completion` has the replay stored in that transaction, so the
/// album and its replay commit together or not at all.
pub(crate) async fn create_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    new: NewAlbum,
    completion: Option<&IdempotencyCompletion>,
) -> Result<Album, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let album = create(ctx, &mut tx, principal, new).await?;
    if let Some(completion) = completion {
        let body = serde_json::to_vec(&album).map_err(|error| Problem::internal(&error))?;
        let stored = StoredResponse {
            status: StatusCode::CREATED.as_u16(),
            headers: vec![
                ("content-type".to_owned(), "application/json".to_owned()),
                ("location".to_owned(), album.location()),
            ],
            body: body.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await?;
    Ok(album)
}

/// [`get`] in its own household transaction, as the routes and tools call it.
pub(crate) async fn get_album(
    ctx: &ModuleCtx,
    scope: &TxScope,
    principal: &Principal,
    id: Uuid,
) -> Result<Album, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let album = get(ctx, &mut tx, principal, id).await?;
    tx.commit().await?;
    Ok(album)
}

const MAX_TITLE: usize = 200;
const MAX_DESCRIPTION: usize = 2000;
const COLLECTION: &str = "photos/albums";

/// Creates an album owned by `principal`: the row, its owner tuple, the `Create` activity,
/// the change and the event, in the caller's household transaction.
pub(crate) async fn create(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    new: NewAlbum,
) -> Result<Album, Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    crate::state::ensure_member(principal)?;
    // An allowlist: a token that names no household role, or a guest's, cannot create.
    if !matches!(
        principal.membership_role(),
        Some(Role::Owner | Role::Admin | Role::Member)
    ) {
        return Err(forbidden());
    }
    let account = principal.account_id().ok_or_else(forbidden)?.uuid();
    let title = new.title.trim().to_owned();
    let description = new.description.unwrap_or_default();
    let mut faults = Vec::new();
    if title.is_empty() || title.chars().count() > MAX_TITLE {
        faults.push(FieldError::new(
            "/title",
            format!("a title is 1 to {MAX_TITLE} characters"),
        ));
    }
    if description.chars().count() > MAX_DESCRIPTION {
        faults.push(FieldError::new(
            "/description",
            format!("a description is at most {MAX_DESCRIPTION} characters"),
        ));
    }
    if !faults.is_empty() {
        return Err(Problem::validation(faults));
    }

    let id = Uuid::now_v7();
    let (created_at, updated_at): (OffsetDateTime, OffsetDateTime) = sqlx::query_as(
        "INSERT INTO albums (household_id, id, owner_account, title, description) \
         VALUES (core.current_household(), $1, $2, $3, $4) RETURNING created_at, updated_at",
    )
    .bind(id)
    .bind(account)
    .bind(&title)
    .bind(&description)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;

    let global = global_id(id)?;
    let owner = TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("photos/album", id),
        "owner",
        SubjectRef::new("core/account", account),
    ));
    ctx.authz()?.write(tx, principal, &[owner], &[]).await?;
    let actor = GlobalId::from_parts("core", "account", account)
        .map_err(|error| Problem::internal(&error))?;
    ctx.activity()
        .map_err(|error| Problem::internal(&error))?
        .record(
            tx,
            NewActivity::new(ActivityType::Create, actor, global.clone()),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(
            tx,
            NewEvent::new(ALBUM_CREATED, global.clone(), r#"{"revision":1}"#).subject_version(1),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    // Last: the collection's counter stays locked until commit.
    ctx.changes()
        .map_err(|error| Problem::internal(&error))?
        .record(tx, COLLECTION, &[(global.clone(), ChangeKind::Created)])
        .await?;

    Ok(Album {
        id: global.to_string(),
        title,
        description,
        cover: None,
        sort: "taken_desc".to_owned(),
        revision: 1,
        role: "owner",
        created_at,
        updated_at,
    })
}

/// The album `id` as its owner sees it. Every other caller, and an unknown id, gets the
/// same `404`.
pub(crate) async fn get(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    id: Uuid,
) -> Result<Album, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let object = ObjectRef::new("photos/album", id);
    if !ctx.authz()?.check(tx, principal, "view", &object).await? {
        return Err(not_found());
    }
    let row: Option<AlbumRow> = sqlx::query_as(
        "SELECT a.owner_account, a.title, a.description, c.id AS cover_asset_id, a.sort, \
                a.revision, a.created_at, a.updated_at \
         FROM albums a LEFT JOIN assets c ON c.household_id = a.household_id \
           AND c.id = a.cover_asset_id AND c.trashed_at IS NULL \
         WHERE a.id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let row = row.ok_or_else(not_found)?;
    // Only the owner holds `view` in this phase; a row that names someone else is a fault.
    if principal.account_id().map(|account| account.uuid()) != Some(row.owner_account) {
        return Err(not_found());
    }
    let cover = match row.cover_asset_id {
        Some(asset) => {
            let object = ObjectRef::new("photos/asset", asset);
            if ctx
                .authz()?
                .check(tx, principal, "library", &object)
                .await?
            {
                Some(
                    GlobalId::from_parts("photos", "asset", asset)
                        .map_err(|error| Problem::internal(&error))?
                        .to_string(),
                )
            } else {
                None
            }
        }
        None => None,
    };
    Ok(Album {
        id: global_id(id)?.to_string(),
        title: row.title,
        description: row.description,
        cover,
        sort: row.sort,
        revision: row.revision,
        role: "owner",
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

#[derive(sqlx::FromRow)]
struct AlbumRow {
    owner_account: Uuid,
    title: String,
    description: String,
    cover_asset_id: Option<Uuid>,
    sort: String,
    revision: i64,
    created_at: OffsetDateTime,
    updated_at: OffsetDateTime,
}

fn global_id(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("photos", "album", id).map_err(|error| Problem::internal(&error))
}

/// Declares the album event type.
pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(EventType::new(ALBUM_CREATED));
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex};

    use sqlx::AssertSqlSafe;
    use stube_sdk::activity::{
        Activity, ActivityError, ActivityType, FeedPage, FeedQuery, NewActivity,
    };
    use stube_sdk::authz::{Authz, ObjectRef};
    use stube_sdk::changes::{ChangeFilter, ChangeKind, ChangeSet, Changes, SyncState};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::principal::{Jti, PrincipalKind};
    use stube_sdk::problem::CoreProblem;
    use stube_sdk::{
        BoxFuture, Capability, GlobalId, HouseholdId, Manifest, ModuleCtx, Principal, Problem,
    };
    use uuid::Uuid;

    use super::{ALBUM_CREATED, Album, NewAlbum, create, get};
    use crate::http::tests::asset;
    use crate::ingest::tests::EventRecorder;
    use crate::test_support::{begin, household, member, migrated};

    #[derive(Debug, Default)]
    pub(crate) struct ActivityRecorder(Mutex<Vec<NewActivity>>);

    impl Activity for ActivityRecorder {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            activity: NewActivity,
        ) -> BoxFuture<'a, Result<Uuid, ActivityError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(activity);
                Ok(Uuid::now_v7())
            })
        }

        fn feed<'a>(
            &'a self,
            _: &'a Principal,
            _: FeedQuery,
        ) -> BoxFuture<'a, Result<FeedPage, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
        }
    }

    type Recorded = Vec<(String, Vec<(GlobalId, ChangeKind)>)>;

    #[derive(Debug, Default)]
    pub(crate) struct ChangesRecorder(Mutex<Recorded>);

    impl Changes for ChangesRecorder {
        fn record<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            collection: &'a str,
            changes: &'a [(GlobalId, ChangeKind)],
        ) -> BoxFuture<'a, Result<(), Problem>> {
            Box::pin(async move {
                self.0
                    .lock()
                    .unwrap()
                    .push((collection.to_owned(), changes.to_vec()));
                Ok(())
            })
        }

        fn state<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
        ) -> BoxFuture<'a, Result<SyncState, Problem>> {
            Box::pin(async { Ok(SyncState::new("s")) })
        }

        fn since<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a SyncState,
            _: u32,
            _: &'a dyn ChangeFilter,
        ) -> BoxFuture<'a, Result<ChangeSet, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::CannotCalculateChanges)) })
        }
    }

    #[derive(Debug, Clone, Copy)]
    struct AllEnabled;

    impl HouseholdModules for AllEnabled {
        fn is_enabled<'a>(
            &'a self,
            _: HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(true) })
        }

        fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(BTreeSet::new()) })
        }
    }

    pub(crate) struct Harness {
        pub(crate) ctx: ModuleCtx,
        authz: Arc<dyn Authz>,
        events: Arc<EventRecorder>,
        activity: Arc<ActivityRecorder>,
        changes: Arc<ChangesRecorder>,
    }

    pub(crate) fn harness(db: &stube_db::Db) -> Harness {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Db,
            Capability::Events,
            Capability::Authz,
            Capability::Activity,
        ]);
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(crate::test_support::engine()),
            "photos",
        ));
        let events = Arc::new(EventRecorder::default());
        let activity = Arc::new(ActivityRecorder::default());
        let changes = Arc::new(ChangesRecorder::default());
        let events_service: Arc<dyn stube_sdk::events::Events> = events.clone();
        let activity_service: Arc<dyn Activity> = activity.clone();
        let changes_service: Arc<dyn Changes> = changes.clone();
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let ctx = ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics)
            .service(Capability::Authz, Arc::clone(&authz))
            .service(Capability::Events, events_service)
            .activity(activity_service)
            .changes(changes_service)
            .tx_source(Arc::new(
                stube_db::ModuleTxSource::new(db.clone(), crate::MODULE_ID).unwrap(),
            ))
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(AllEnabled))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap();
        Harness {
            ctx,
            authz,
            events,
            activity,
            changes,
        }
    }

    fn new_album(title: &str) -> NewAlbum {
        NewAlbum {
            title: title.to_owned(),
            description: None,
        }
    }

    fn id_of(album: &Album) -> Uuid {
        album.id.parse::<GlobalId>().unwrap().uuid()
    }

    fn status(problem: &Problem) -> u16 {
        problem.status().as_u16()
    }

    use stube_sdk::HouseholdTx;

    #[tokio::test]
    async fn create_makes_owner_and_activity() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let album = create(&h.ctx, &mut tx, &owner, new_album("  Summer  "))
            .await
            .unwrap();

        assert_eq!(album.title, "Summer");
        assert_eq!(album.revision, 1);
        assert_eq!(album.role, "owner");
        let object = ObjectRef::new("photos/album", id_of(&album));
        assert!(
            h.authz
                .check(&mut tx, &owner, "delete", &object)
                .await
                .unwrap()
        );
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM albums WHERE id = $1")
            .bind(id_of(&album))
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(rows, 1);
        let activities = h.activity.0.lock().unwrap();
        assert_eq!(activities.len(), 1);
        assert_eq!(activities[0].kind, ActivityType::Create);
        assert_eq!(activities[0].object.uuid(), id_of(&album));
        assert_eq!(
            activities[0].actor.uuid(),
            owner.account_id().unwrap().uuid()
        );
        let changes = h.changes.0.lock().unwrap();
        assert_eq!(changes.len(), 1);
        assert_eq!(changes[0].0, "photos/albums");
        assert_eq!(changes[0].1.len(), 1);
        assert_eq!(changes[0].1[0].1, ChangeKind::Created);
        let events = h.events.0.lock().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].type_, ALBUM_CREATED);
        assert_eq!(events[0].subject.uuid(), id_of(&album));
    }

    #[tokio::test]
    async fn guest_create_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &guest, new_album("Mine"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn link_principal_create_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let link = Principal::mint(
            PrincipalKind::Link,
            Jti::new("link"),
            ["photos:read", "photos:write"].into_iter().collect(),
        )
        .with_household_id(home);
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &link, new_album("Mine"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        drop(owner);
    }

    #[tokio::test]
    async fn blank_title_is_validation_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);

        for (new, pointer) in [
            (new_album("   "), "/title"),
            (new_album(&"t".repeat(201)), "/title"),
            (
                NewAlbum {
                    title: "ok".to_owned(),
                    description: Some("d".repeat(2001)),
                },
                "/description",
            ),
        ] {
            let mut tx = begin(db, home).await;
            let problem = create(&h.ctx, &mut tx, &owner, new).await.unwrap_err();
            assert_eq!(status(&problem), 400);
            let body = serde_json::to_string(&problem).unwrap();
            assert!(body.contains(pointer), "{body}");
        }
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn owner_gets_album() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let made = create(&h.ctx, &mut tx, &owner, new_album("Summer"))
            .await
            .unwrap();

        let got = get(&h.ctx, &mut tx, &owner, id_of(&made)).await.unwrap();

        assert_eq!(got.id, made.id);
        assert_eq!(got.title, "Summer");
        assert_eq!(got.description, "");
        assert_eq!(got.cover, None);
        assert_eq!(got.sort, "taken_desc");
        assert_eq!(got.role, "owner");
    }

    async fn made_by_owner(
        h: &Harness,
        db: &stube_db::Db,
        home: HouseholdId,
        owner: &Principal,
    ) -> Uuid {
        let mut tx = begin(db, home).await;
        let album = create(&h.ctx, &mut tx, owner, new_album("Private"))
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id_of(&album)
    }

    #[tokio::test]
    async fn admin_private_album_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let mut tx = begin(db, home).await;

        let problem = get(&h.ctx, &mut tx, &admin, id).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn other_member_get_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let guest = member(db, home, "guest").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;

        for who in [&other, &guest] {
            let mut tx = begin(db, home).await;
            let problem = get(&h.ctx, &mut tx, who, id).await.unwrap_err();
            assert_eq!(status(&problem), 404);
        }
    }

    #[tokio::test]
    async fn cross_household_get_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let a = household(db, "A").await;
        let b = household(db, "B").await;
        let owner = member(db, a, "member").await;
        let stranger = member(db, b, "owner").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, a, &owner).await;
        let mut tx = begin(db, b).await;

        let problem = get(&h.ctx, &mut tx, &stranger, id).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    #[tokio::test]
    async fn unknown_album_is_404_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = get(&h.ctx, &mut tx, &owner, Uuid::now_v7())
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 404);
    }

    /// The permission gate behind the feed: the activity names the album, and the core
    /// shows it only to a viewer who holds `view` on that object, which is the owner's
    /// alone. This does not read the feed;
    /// `album_create_activity_hidden_from_other_member_and_admin_in_feed` in
    /// `server/crates/stube/tests/photos_albums.rs` reads the real feed.
    #[tokio::test]
    async fn activity_target_gate_denies_other_member_and_admin() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let named = h.activity.0.lock().unwrap()[0].object.uuid();
        assert_eq!(named, id);
        let mut tx = begin(db, home).await;
        let object = ObjectRef::new("photos/album", named);

        assert!(
            h.authz
                .check(&mut tx, &owner, "view", &object)
                .await
                .unwrap()
        );
        for who in [&other, &admin] {
            assert!(!h.authz.check(&mut tx, who, "view", &object).await.unwrap());
        }
    }

    /// The permission gate behind `/changes`: the change names the album, and the core
    /// folds it into a delta only for a viewer who holds `view` on that object. This does
    /// not read a delta; `album_change_hidden_from_other_member_and_admin_in_changes` in
    /// `server/crates/stube/tests/photos_albums.rs` reads the real change log through the
    /// production filter.
    #[tokio::test]
    async fn change_target_gate_denies_other_member_and_admin() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let admin = member(db, home, "admin").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let changed = h.changes.0.lock().unwrap()[0].1[0].0.uuid();
        assert_eq!(changed, id);
        let mut tx = begin(db, home).await;
        let object = ObjectRef::new("photos/album", changed);

        for who in [&other, &admin] {
            assert!(!h.authz.check(&mut tx, who, "view", &object).await.unwrap());
        }
    }

    #[tokio::test]
    async fn forced_rls_blocks_other_household_rows() {
        let test_db = migrated().await;
        let db = test_db.db();
        let a = household(db, "A").await;
        let b = household(db, "B").await;
        let owner = member(db, a, "member").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, a, &owner).await;
        let mut tx = begin(db, a).await;
        let asset = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO assets (household_id, id, file_id, content_version, origin, kind, \
             media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source) VALUES (core.current_household(), $1, $1, 1, 'managed', 'photo', \
             'image/jpeg', 4, 'a.jpg', 'Photos', 'pending', now(), now(), 'mtime')",
        )
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO album_items (household_id, album_id, asset_id, added_by) \
             VALUES (core.current_household(), $1, $2, $3)",
        )
        .bind(id)
        .bind(asset)
        .bind(owner.account_id().unwrap().uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = begin(db, b).await;
        for table in ["albums", "album_items"] {
            let seen: i64 =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                    .fetch_one(tx.conn())
                    .await
                    .unwrap();
            assert_eq!(seen, 0, "{table}");
        }
        let updated = sqlx::query("UPDATE albums SET title = 'x' WHERE id = $1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap()
            .rows_affected();
        assert_eq!(updated, 0);
        let forged = sqlx::query(
            "INSERT INTO albums (household_id, id, owner_account, title) \
             VALUES ($1, $2, $2, 'x')",
        )
        .bind(a.uuid())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await;
        assert!(forged.is_err());
    }

    #[tokio::test]
    async fn owner_tuple_only() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let id = made_by_owner(&h, db, home, &owner).await;
        let mut tx = begin(db, home).await;

        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT relation, subject_type, subject_id::text FROM core.authz_tuples \
             WHERE object_type = 'photos/album' AND object_id = $1",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .unwrap();
        let in_album: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples WHERE relation = 'in_album'",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();

        assert_eq!(
            rows,
            [(
                "owner".to_owned(),
                "core/account".to_owned(),
                owner.account_id().unwrap().uuid().to_string()
            )]
        );
        assert_eq!(in_album, 0);
    }

    /// R1: a token that names no household role is not a household member.
    #[tokio::test]
    async fn principal_without_membership_role_is_403_problem() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let account = member(db, home, "member").await.account_id().unwrap();
        let roleless = Principal::mint(
            PrincipalKind::User,
            Jti::new("roleless"),
            ["photos:write"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(home);
        let h = harness(db);
        let mut tx = begin(db, home).await;

        let problem = create(&h.ctx, &mut tx, &roleless, new_album("No"))
            .await
            .unwrap_err();

        assert_eq!(status(&problem), 403);
        assert!(h.events.0.lock().unwrap().is_empty());
    }

    /// R2: a cover shows only while it is live and in the caller's library.
    #[tokio::test]
    async fn cover_hidden_without_library() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Covers"))
                .await
                .unwrap(),
        );
        let mine = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 10:00:00").await;
        let theirs = asset(&mut tx, &other, Uuid::now_v7(), "2026-07-12 11:00:00").await;
        let trashed = asset(&mut tx, &owner, Uuid::now_v7(), "2026-07-12 12:00:00").await;
        sqlx::query("UPDATE assets SET trashed_at = now() WHERE id = $1")
            .bind(trashed)
            .execute(tx.conn())
            .await
            .unwrap();

        for (cover, shown) in [(mine, true), (theirs, false), (trashed, false)] {
            sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
                .bind(cover)
                .bind(album)
                .execute(tx.conn())
                .await
                .unwrap();
            let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();
            let expected = shown.then(|| format!("stube:photos:asset:{cover}"));
            assert_eq!(got.cover, expected, "cover {cover}");
        }
    }

    /// A cover that was allowed and then revoked: losing the source file's `view` takes the
    /// cover away on the next read, because the library check is live.
    #[tokio::test]
    async fn cover_hidden_after_library_revoked() {
        use stube_sdk::authz::{SubjectRef, TupleKey};

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Covers"))
                .await
                .unwrap(),
        );
        let file = Uuid::now_v7();
        let cover = asset(&mut tx, &owner, file, "2026-07-12 10:00:00").await;
        sqlx::query("UPDATE albums SET cover_asset_id = $1 WHERE id = $2")
            .bind(cover)
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();
        let shown = Some(format!("stube:photos:asset:{cover}"));
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().cover,
            shown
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

        let got = get(&h.ctx, &mut tx, &owner, album).await.unwrap();
        assert_eq!(got.cover, None);
        assert_eq!(got.title, "Covers");
    }

    /// R3: the role comes from the row, so a row that names another owner is not found.
    #[tokio::test]
    async fn role_derived_from_owner() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let owner = member(db, home, "member").await;
        let other = member(db, home, "member").await;
        let h = harness(db);
        let mut tx = begin(db, home).await;
        let album = id_of(
            &create(&h.ctx, &mut tx, &owner, new_album("Mine"))
                .await
                .unwrap(),
        );
        assert_eq!(
            get(&h.ctx, &mut tx, &owner, album).await.unwrap().role,
            "owner"
        );
        sqlx::query("UPDATE albums SET owner_account = $1 WHERE id = $2")
            .bind(other.account_id().unwrap().uuid())
            .bind(album)
            .execute(tx.conn())
            .await
            .unwrap();

        let problem = get(&h.ctx, &mut tx, &owner, album).await.unwrap_err();

        assert_eq!(status(&problem), 404);
    }
}
