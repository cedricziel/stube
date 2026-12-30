#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use serde_json::json;
    use stube_sdk::authz::{Authz, ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::blobs::Blobs;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{EventId, Events};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::{
        BoxFuture, Capability, EventEnvelope, GlobalId, Manifest, Principal, Problem,
        time::OffsetDateTime,
    };
    use uuid::Uuid;

    use crate::http::tests::asset;
    use crate::ingest::tests::{EventRecorder, JobsRecorder, deliver, file_event, handler};
    use crate::intelligence::Hook;
    use crate::test_support::{
        NoContent, ReferenceSet, begin, engine, household, member, migrated,
    };

    const FILE_CREATED: &str = "dev.stube.files.file.created";
    const FILE_UPDATED: &str = "dev.stube.files.file.updated";
    const FILE_MOVED: &str = "dev.stube.files.file.moved";
    const FILE_TRASHED: &str = "dev.stube.files.file.trashed";
    const FILE_RESTORED: &str = "dev.stube.files.file.restored";
    const FILE_DELETED: &str = "dev.stube.files.file.deleted";
    const FOLDER_TRASHED: &str = "dev.stube.files.folder.trashed";
    const FOLDER_RESTORED: &str = "dev.stube.files.folder.restored";
    const ASSET_DELETED: &str = "dev.stube.photos.asset.deleted";

    #[derive(Debug, Clone, Copy)]
    struct Enabled;

    impl HouseholdModules for Enabled {
        fn is_enabled<'a>(
            &'a self,
            _: stube_sdk::HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(true) })
        }

        fn enabled_set(
            &self,
            _: stube_sdk::HouseholdId,
        ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(std::collections::BTreeSet::new()) })
        }
    }

    fn handler_with_blobs(
        events: Arc<EventRecorder>,
        blobs: Arc<ReferenceSet>,
    ) -> Arc<dyn stube_sdk::events::EventHandler> {
        handler_with_hook(events, blobs, None)
    }

    fn handler_with_hook(
        events: Arc<EventRecorder>,
        blobs: Arc<ReferenceSet>,
        hook: Hook,
    ) -> Arc<dyn stube_sdk::events::EventHandler> {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Events,
            Capability::Authz,
            Capability::Blobs,
            Capability::Jobs,
        ]);
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let authz: Arc<dyn Authz> =
            Arc::new(stube_authz::ModuleAuthz::new(Arc::new(engine()), "photos"));
        let events: Arc<dyn Events> = events;
        let blobs: Arc<dyn Blobs> = blobs;
        let jobs: Arc<dyn stube_sdk::jobs::Jobs> = Arc::new(JobsRecorder::default());
        let ctx = ModuleCtxBuilder::new(&manifest, crate::test_support::pairing_off(), metrics)
            .service(Capability::Authz, authz)
            .service(Capability::Events, events)
            .service(Capability::Blobs, blobs)
            .service(Capability::Jobs, jobs)
            .content(Arc::new(NoContent))
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(Enabled))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap();
        crate::ingest::tests::handler_with_hook(ctx, hook)
    }

    /// Adds a photo and deletes its file for good, with `hook`; returns the photo's asset.
    pub(crate) async fn delete_with_hook(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        hook: Hook,
    ) -> Uuid {
        let handler = handler_with_hook(Arc::default(), Arc::default(), hook);
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let deleted = file_event(home, &file, "image/jpeg", "managed", FILE_DELETED);
        deliver(db, handler.as_ref(), &deleted).await;
        asset
    }

    async fn seed_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        handler: &dyn stube_sdk::events::EventHandler,
    ) -> GlobalId {
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let event = file_event(home, &file, "image/jpeg", "managed", FILE_CREATED);
        deliver(db, handler, &event).await;
        file
    }

    fn lifecycle_event(
        home: stube_sdk::HouseholdId,
        subject: GlobalId,
        event_type: &str,
        data: serde_json::Value,
    ) -> EventEnvelope {
        EventEnvelope::new(
            EventId::new(),
            home,
            "files",
            event_type,
            subject,
            data,
            OffsetDateTime::now_utc(),
        )
    }

    async fn asset_id(db: &stube_db::Db, home: stube_sdk::HouseholdId, file: &GlobalId) -> Uuid {
        let mut tx = begin(db, home).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn new_version_keeps_overrides() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let events = Arc::new(EventRecorder::default());
        let handler = handler(true, events);
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("INSERT INTO m_photos.asset_overrides (household_id, asset_id, description, updated_by) VALUES ($1, $2, 'kept', $3)")
            .bind(home).bind(asset).bind(Uuid::now_v7()).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();

        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_UPDATED);
        event.data["content_version"] = json!(2);
        event.data["blake3"] =
            json!("1111111111111111111111111111111111111111111111111111111111111111");
        event.data["changed"] = json!(["content"]);
        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (i64, String, Option<String>, i64) = sqlx::query_as(
            "SELECT a.content_version, a.state, o.description, a.revision FROM m_photos.assets a \
             LEFT JOIN m_photos.asset_overrides o ON o.household_id = a.household_id AND o.asset_id = a.id \
             WHERE a.household_id = $1 AND a.id = $2",
        ).bind(home).bind(asset).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (2, "pending".to_owned(), Some("kept".to_owned()), 2));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn move_updates_path_without_extract() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_MOVED);
        event.data["path"] = json!("Trips/IMG_0001.jpg");

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (String, String, i64) = sqlx::query_as(
            "SELECT folder_path, state, content_version FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        ).bind(home).bind(asset).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, ("Trips".to_owned(), "ready".to_owned(), 1));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn trashed_hidden_everywhere() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let event = file_event(home, &file, "image/jpeg", "managed", FILE_TRASHED);

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let trashed: Option<OffsetDateTime> = sqlx::query_scalar(
            "SELECT trashed_at FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(
            trashed.is_some(),
            "trashed asset must be hidden by lifecycle queries"
        );
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn restore_keeps_albums() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET trashed_at = now() WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query("INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, favourite) VALUES ($1, $2, $3, true)")
            .bind(home).bind(asset).bind(Uuid::now_v7()).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        let event = file_event(home, &file, "image/jpeg", "managed", FILE_RESTORED);

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (Option<OffsetDateTime>, Uuid, bool) = sqlx::query_as(
            "SELECT a.trashed_at, s.asset_id, s.favourite FROM m_photos.assets a \
             JOIN m_photos.asset_account_state s ON s.household_id = a.household_id AND s.asset_id = a.id \
             WHERE a.household_id = $1 AND a.id = $2",
        ).bind(home).bind(asset).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (None, asset, true));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn delete_releases_blobs_and_tuples() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let events = Arc::new(EventRecorder::default());
        let blobs = Arc::new(ReferenceSet::default());
        let handler = handler_with_blobs(events, blobs.clone());
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let owner = GlobalId::from_parts("photos", "asset", asset).unwrap();
        blobs.0.lock().unwrap().push(owner.clone());
        let deleted = file_event(home, &file, "image/jpeg", "managed", FILE_DELETED);

        deliver(db, handler.as_ref(), &deleted).await;

        assert!(
            !blobs.contains(&owner),
            "asset's blob references must be released"
        );
        let mut tx = begin(db, home).await;
        let tuples: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples WHERE household_id = $1 AND object_type = 'photos/asset' AND object_id = $2",
        ).bind(home).bind(asset).fetch_one(tx.conn()).await.unwrap();
        let assets: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!((tuples, assets), (0, 0));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn delete_calls_hook_asset_deleted() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let events = Arc::new(EventRecorder::default());
        let handler = handler_with_blobs(events.clone(), Arc::new(ReferenceSet::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let deleted = file_event(home, &file, "image/jpeg", "managed", FILE_DELETED);

        deliver(db, handler.as_ref(), &deleted).await;

        let expected = GlobalId::from_parts("photos", "asset", asset).unwrap();
        let published = events.0.lock().unwrap();
        let deleted: Vec<_> = published
            .iter()
            .filter(|event| event.type_ == ASSET_DELETED)
            .collect();
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0].subject, expected);
    }

    async fn folder_path_event(event_type: &str, changed: &[&str]) {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        let event = lifecycle_event(
            home,
            folder.clone(),
            event_type,
            json!({
                "id": folder,
                "name": "Trips",
                "path": "Trips",
                "old_path": "Camera",
                "space": Uuid::nil(),
                "changed": changed,
            }),
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let path: String = sqlx::query_scalar(
            "SELECT folder_path FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(path, "Trips");
        tx.commit().await.unwrap();
    }

    /// Files repeats where a file is after folder changes Photos could not follow.
    #[tokio::test]
    async fn a_repeated_place_changes_the_path_and_nothing_else() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (live, live_file) = b.copy(db, "Trips").await;
        let (trashed, trashed_file) = b.copy(db, "Trips").await;
        b.mark(db, live).await;
        b.hide(db, live).await;
        let states = b.states(db).await;
        b.tree.file(db, &trashed_file, FILE_TRASHED).await;
        let album = b.in_album(db).await;
        let row = async |asset: Uuid| -> serde_json::Value {
            let mut tx = begin(db, b.tree.home).await;
            sqlx::query_scalar(
                "SELECT to_jsonb(a) - 'folder_path' - 'revision' - 'updated_at' \
                 FROM m_photos.assets a WHERE id = $1",
            )
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        };
        let before = (row(live).await, row(trashed).await);

        for file in [&live_file, &trashed_file] {
            let mut event = event_in_place(db, b.tree.home, file, FILE_MOVED).await;
            let name = event.data["name"].as_str().unwrap().to_owned();
            event.data["path"] = json!(format!("Travel/{name}"));
            event.data["live"] = json!(true);
            deliver(db, b.tree.handler.as_ref(), &event).await;
            let revision = revision(db, b.tree.home, live).await;
            deliver(db, b.tree.handler.as_ref(), &event).await;
            assert_eq!(self::revision(db, b.tree.home, live).await, revision);
        }

        assert_eq!((row(live).await, row(trashed).await), before);
        assert_eq!(b.states(db).await, states);
        assert_eq!(b.in_album(db).await, album);
        let mut tx = begin(db, b.tree.home).await;
        let folders: Vec<String> =
            sqlx::query_scalar("SELECT DISTINCT folder_path FROM m_photos.assets")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(folders, ["Travel"]);
    }

    /// The trash of a folder hides what Photos knows below its path; a live file's own event
    /// says when that was another folder's photo.
    #[tokio::test]
    async fn a_live_file_shows_a_photo_another_folder_hid() {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let (asset, file) = t.asset_at(db, "Trips").await;
        t.folder(db, Uuid::now_v7(), "Trips", FOLDER_TRASHED).await;
        assert!(!eligible(db, t.home, asset).await);

        let mut event = event_in_place(db, t.home, &file, FILE_MOVED).await;
        event.data["path"] = json!("Travel/beach.jpg");
        event.data["live"] = json!(true);
        deliver(db, t.handler.as_ref(), &event).await;

        assert!(eligible(db, t.home, asset).await);
    }

    /// A file can leave the trash under another name, in another folder.
    #[tokio::test]
    async fn restore_elsewhere_updates_the_place_without_extract() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET state = 'ready', trashed_at = now()")
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_RESTORED);
        event.data["name"] = json!("Beach (1).JPG");
        event.data["path"] = json!("Kept/Beach (1).JPG");

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let place: (String, String, String, bool) = sqlx::query_as(
            "SELECT folder_path, file_name, state, trashed_at IS NULL FROM m_photos.assets \
             WHERE file_id = $1",
        )
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            place,
            ("Kept".into(), "Beach (1).JPG".into(), "ready".into(), true)
        );
    }

    #[tokio::test]
    async fn folder_move_uses_old_path_and_path() {
        folder_path_event("dev.stube.files.folder.moved", &[]).await;
    }

    #[tokio::test]
    async fn folder_rename_rewrites_path() {
        folder_path_event("dev.stube.files.folder.updated", &["name"]).await;
    }

    #[tokio::test]
    async fn file_rename_updates_path_without_extract() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_UPDATED);
        event.data["name"] = json!("Lake.jpg");
        event.data["path"] = json!("Camera/Lake.jpg");
        event.data["changed"] = json!(["name"]);

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (String, String, i64) = sqlx::query_as(
            "SELECT file_name, state, content_version FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        ).bind(home).bind(asset).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, ("Lake.jpg".to_owned(), "ready".to_owned(), 1));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn file_rename_queues_the_ready_asset_with_its_new_name() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let file = seed_asset(db, home, handler.as_ref()).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_UPDATED);
        event.data["name"] = json!("Lake.jpg");
        event.data["path"] = json!("Camera/Lake.jpg");
        event.data["changed"] = json!(["name"]);

        deliver(db, handler.as_ref(), &event).await;

        let documents = queue.documents.lock().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id.uuid(), asset);
        assert!(documents[0].body.contains("Lake.jpg"));
    }

    /// A ready asset seeded through `handler`; returns its file and asset ids.
    async fn ready_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        handler: &dyn stube_sdk::events::EventHandler,
    ) -> (GlobalId, Uuid) {
        let file = seed_asset(db, home, handler).await;
        let asset = asset_id(db, home, &file).await;
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (file, asset)
    }

    #[tokio::test]
    async fn file_move_with_the_same_name_queues_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let (file, _) = ready_asset(db, home, handler.as_ref()).await;
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_MOVED);
        event.data["path"] = json!("Trips/IMG_0001.jpg");

        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(queue.documents.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn refused_index_fails_a_rename_delivery_with_search_index_failed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let (file, _) = ready_asset(db, home, handler.as_ref()).await;
        queue.fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_UPDATED);
        event.data["name"] = json!("Lake.jpg");
        event.data["path"] = json!("Camera/Lake.jpg");
        event.data["changed"] = json!(["name"]);

        let code = crate::ingest::tests::deliver_refused(db, handler.as_ref(), &event).await;

        assert_eq!(
            code,
            stube_sdk::jobs::ErrorCode::new("search-index-failed").unwrap()
        );
    }

    async fn revision(db: &stube_db::Db, home: stube_sdk::HouseholdId, asset: Uuid) -> i64 {
        let mut tx = begin(db, home).await;
        sqlx::query_scalar("SELECT revision FROM m_photos.assets WHERE id = $1")
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn file_trash_and_restore_sync_every_returned_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let (file, asset) = ready_asset(db, home, handler.as_ref()).await;

        let trash = file_event(home, &file, "image/jpeg", "managed", FILE_TRASHED);
        deliver(db, handler.as_ref(), &trash).await;
        let trashed = revision(db, home, asset).await;
        assert_eq!(*queue.removals.lock().unwrap(), [(asset, trashed)]);
        assert_eq!(queue.documents.lock().unwrap().len(), 0);

        let restore = file_event(home, &file, "image/jpeg", "managed", FILE_RESTORED);
        deliver(db, handler.as_ref(), &restore).await;
        let restored = revision(db, home, asset).await;
        assert!(restored > trashed);
        let documents = queue.documents.lock().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id.uuid(), asset);
        assert_eq!(documents[0].revision, restored);
    }

    #[tokio::test]
    async fn refused_index_fails_a_restore_delivery_with_search_index_failed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let (file, _) = ready_asset(db, home, handler.as_ref()).await;
        let trash = file_event(home, &file, "image/jpeg", "managed", FILE_TRASHED);
        deliver(db, handler.as_ref(), &trash).await;
        queue.fail.store(true, std::sync::atomic::Ordering::SeqCst);

        let restore = file_event(home, &file, "image/jpeg", "managed", FILE_RESTORED);
        let code = crate::ingest::tests::deliver_refused(db, handler.as_ref(), &restore).await;

        let expected = stube_sdk::jobs::ErrorCode::new("search-index-failed").unwrap();
        assert_eq!(code, expected);
    }

    #[tokio::test]
    async fn still_delete_queues_the_freed_clip_at_a_higher_revision() {
        use crate::search::tests::{New, READY, insert};
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (still, clip) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let still_file = insert(&mut tx, still, &READY).await;
        let paired = New {
            kind: "video",
            motion_of: Some(still),
            ..READY
        };
        insert(&mut tx, clip, &paired).await;
        tx.commit().await.unwrap();
        let before = revision(db, home, clip).await;
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_deleting(queue.clone());
        let file = GlobalId::from_parts("files", "file", still_file).unwrap();

        let event = file_event(home, &file, "image/jpeg", "managed", FILE_DELETED);
        deliver(db, handler.as_ref(), &event).await;

        let documents = queue.documents.lock().unwrap();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id.uuid(), clip);
        assert_eq!(documents[0].revision, before + 1);
    }

    const SUB: &str = "FolderCanary/Sub";

    struct Folder {
        home: stube_sdk::HouseholdId,
        node: GlobalId,
        space: Uuid,
        /// Assets and files: `[0]` revived by the restore, `[1]` stays trashed, `[2]` has no removal.
        files: [(Uuid, GlobalId); 3],
    }

    fn folder_event(f: &Folder, kind: &str) -> EventEnvelope {
        EventEnvelope::new(
            EventId::new(),
            f.home,
            "files",
            kind,
            f.node.clone(),
            json!({"path": SUB, "space": f.space}),
            OffsetDateTime::now_utc(),
        )
    }

    /// `kind` about `file`, which is where Photos knows it.
    async fn event_in_place(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        kind: &str,
    ) -> EventEnvelope {
        let mut event = file_event(home, file, "image/jpeg", "managed", kind);
        let mut tx = begin(db, home).await;
        let place: Option<(String, String, Uuid)> = sqlx::query_as(
            "SELECT file_name, folder_path || '/' || file_name, space_id FROM m_photos.assets \
             WHERE file_id = $1",
        )
        .bind(file.uuid())
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        if let Some((name, path, space)) = place {
            event.data["name"] = json!(name);
            event.data["path"] = json!(path);
            event.data["space"] = json!(space);
        }
        event
    }

    async fn eligible(db: &stube_db::Db, home: stube_sdk::HouseholdId, asset: Uuid) -> bool {
        let mut tx = begin(db, home).await;
        sqlx::query_scalar(
            "SELECT trashed_at IS NULL AND state = 'ready' AND motion_of IS NULL \
             FROM m_photos.assets WHERE id = $1",
        )
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    /// Three ready assets in one folder: `files[0]` and `files[1]` are trashed one by one, so
    /// their documents are removed; the folder trash then takes `files[2]` without removing it.
    async fn trashed_folder(
        db: &stube_db::Db,
        handler: &dyn stube_sdk::events::EventHandler,
    ) -> Folder {
        use crate::search::tests::{READY, insert};
        let home = household(db, "Photos").await;
        let (space, ids) = (Uuid::now_v7(), [(); 3].map(|()| Uuid::now_v7()));
        let mut tx = begin(db, home).await;
        let mut files = Vec::new();
        for id in ids {
            let file = insert(&mut tx, id, &READY).await;
            files.push((id, GlobalId::from_parts("files", "file", file).unwrap()));
        }
        sqlx::query("UPDATE m_photos.assets SET space_id = $1 WHERE id = ANY($2)")
            .bind(space)
            .bind(ids.as_slice())
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let node = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        let files = files.try_into().unwrap();
        let state = Folder {
            home,
            node,
            space,
            files,
        };
        for (_, file) in &state.files[..2] {
            let trash = file_event(home, file, "image/jpeg", "managed", FILE_TRASHED);
            deliver(db, handler, &trash).await;
        }
        deliver(db, handler, &folder_event(&state, FOLDER_TRASHED)).await;
        state
    }

    /// What the folder restore leaves behind, once its three kinds of event have arrived.
    async fn restored(db: &stube_db::Db, f: &Folder, queue: &crate::search::tests::Queue) {
        let removed = queue.removals.lock().unwrap().clone();
        let tombstone = |asset: Uuid| removed.iter().find(|r| r.0 == asset).unwrap().1;
        let [(revived, _), (kept, _), (plain, _)] = f.files.clone();
        let (revisions, kept_documents) = {
            let documents = queue.documents.lock().unwrap();
            let of = |asset: Uuid| documents.iter().filter(move |d| d.id.uuid() == asset);
            (
                of(revived).map(|d| d.revision).collect::<Vec<_>>(),
                of(kept).count(),
            )
        };
        assert!(
            revisions.iter().any(|r| *r > tombstone(revived)),
            "{revisions:?}"
        );
        assert!(eligible(db, f.home, revived).await);
        assert_eq!(kept_documents, 0);
        assert!(!removed.iter().any(|r| r.0 == plain));
        assert!(eligible(db, f.home, plain).await);
    }

    #[tokio::test]
    async fn folder_restore_then_file_events_requeue_a_removed_document_and_keep_a_trashed_one_hidden()
     {
        let test_db = migrated().await;
        let db = test_db.db();
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let f = trashed_folder(db, handler.as_ref()).await;

        deliver(db, handler.as_ref(), &folder_event(&f, FOLDER_RESTORED)).await;
        for (index, kind) in [(0, FILE_RESTORED), (2, FILE_RESTORED), (1, FILE_TRASHED)] {
            let event = event_in_place(db, f.home, &f.files[index].1, kind).await;
            deliver(db, handler.as_ref(), &event).await;
        }

        restored(db, &f, &queue).await;
        assert!(!eligible(db, f.home, f.files[1].0).await);
    }

    #[tokio::test]
    async fn file_events_then_folder_restore_requeue_a_removed_document_and_queue_nothing_for_a_trashed_one()
     {
        let test_db = migrated().await;
        let db = test_db.db();
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let f = trashed_folder(db, handler.as_ref()).await;

        for (index, kind) in [(0, FILE_RESTORED), (2, FILE_RESTORED), (1, FILE_TRASHED)] {
            let event = event_in_place(db, f.home, &f.files[index].1, kind).await;
            deliver(db, handler.as_ref(), &event).await;
        }
        deliver(db, handler.as_ref(), &folder_event(&f, FOLDER_RESTORED)).await;

        restored(db, &f, &queue).await;
        assert!(!eligible(db, f.home, f.files[1].0).await);
    }

    #[tokio::test]
    async fn per_file_trash_after_a_folder_trash_removes_no_document() {
        let test_db = migrated().await;
        let db = test_db.db();
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let f = trashed_folder(db, handler.as_ref()).await;

        let event = file_event(f.home, &f.files[2].1, "image/jpeg", "managed", FILE_TRASHED);
        deliver(db, handler.as_ref(), &event).await;

        let removed = queue.removals.lock().unwrap().clone();
        assert!(!removed.iter().any(|r| r.0 == f.files[2].0), "{removed:?}");
    }

    /// Folders by id and path in one space, for the nested and path-reuse cases.
    struct Tree {
        home: stube_sdk::HouseholdId,
        space: Uuid,
        handler: Arc<dyn stube_sdk::events::EventHandler>,
    }

    async fn tree(db: &stube_db::Db) -> Tree {
        let queue = Arc::new(crate::search::tests::Queue::default());
        Tree {
            home: household(db, "Photos").await,
            space: Uuid::now_v7(),
            handler: crate::ingest::tests::handler_with_search(true, queue),
        }
    }

    impl Tree {
        async fn asset_at(&self, db: &stube_db::Db, path: &str) -> (Uuid, GlobalId) {
            use crate::search::tests::{READY, insert};
            let id = Uuid::now_v7();
            let mut tx = begin(db, self.home).await;
            let file = insert(&mut tx, id, &READY).await;
            sqlx::query("UPDATE m_photos.assets SET space_id = $2, folder_path = $3 WHERE id = $1")
                .bind(id)
                .bind(self.space)
                .bind(path)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            (id, GlobalId::from_parts("files", "file", file).unwrap())
        }

        async fn folder(&self, db: &stube_db::Db, id: Uuid, path: &str, kind: &str) {
            let node = GlobalId::from_parts("files", "folder", id).unwrap();
            let data = json!({"path": path, "space": self.space});
            let event = EventEnvelope::new(
                EventId::new(),
                self.home,
                "files",
                kind,
                node,
                data,
                OffsetDateTime::now_utc(),
            );
            deliver(db, self.handler.as_ref(), &event).await;
        }

        async fn file(&self, db: &stube_db::Db, file: &GlobalId, kind: &str) {
            let event = event_in_place(db, self.home, file, kind).await;
            deliver(db, self.handler.as_ref(), &event).await;
        }

        async fn marker(&self, db: &stube_db::Db, asset: Uuid) -> Option<Uuid> {
            let mut tx = begin(db, self.home).await;
            sqlx::query_scalar("SELECT trashed_by_folder FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap()
        }

        /// How many rows a reindex would submit.
        async fn reindexable(&self, db: &stube_db::Db) -> i64 {
            let mut tx = begin(db, self.home).await;
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM m_photos.assets WHERE {}",
                crate::search::ELIGIBLE
            )))
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }
    }

    #[tokio::test]
    async fn folder_restore_alone_revives_no_individually_trashed_row() {
        let test_db = migrated().await;
        let db = test_db.db();
        let queue = Arc::new(crate::search::tests::Queue::default());
        let handler = crate::ingest::tests::handler_with_search(true, queue.clone());
        let f = trashed_folder(db, handler.as_ref()).await;

        deliver(db, handler.as_ref(), &folder_event(&f, FOLDER_RESTORED)).await;

        assert!(!eligible(db, f.home, f.files[0].0).await);
        assert!(!eligible(db, f.home, f.files[1].0).await);
        assert!(
            eligible(db, f.home, f.files[2].0).await,
            "the folder's own row"
        );
        let mut tx = begin(db, f.home).await;
        let reindexed: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM m_photos.assets WHERE {}",
            crate::search::ELIGIBLE
        )))
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(reindexed, 1);
    }

    fn file_viewer(file: &GlobalId, who: &Principal) -> TupleKey {
        TupleKey::new(
            ObjectRef::new("files/file", file.uuid()),
            "viewer",
            SubjectRef::new("core/account", who.account_id().unwrap().uuid()),
        )
    }

    /// Alice's backups: copies of one photo in folders of one space, with an album of hers.
    struct Backups {
        tree: Tree,
        alice: Principal,
        album: Uuid,
        events: Arc<EventRecorder>,
    }

    impl Backups {
        async fn new(db: &stube_db::Db) -> Self {
            let mut tree = tree(db).await;
            let events = Arc::default();
            tree.handler = crate::ingest::tests::handler_with_albums(db, Arc::clone(&events));
            let alice = member(db, tree.home, "owner").await;
            let album = Uuid::now_v7();
            let mut tx = begin(db, tree.home).await;
            sqlx::query(
                "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
                 VALUES (core.current_household(), $1, $2, 'Trip')",
            )
            .bind(album)
            .bind(alice.account_id().unwrap().uuid())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            Self {
                tree,
                alice,
                album,
                events,
            }
        }

        /// A copy `who` holds in `folder` of `space`.
        async fn copy_of(
            &self,
            db: &stube_db::Db,
            who: &Principal,
            folder: &str,
            space: Uuid,
        ) -> (Uuid, GlobalId) {
            let file = Uuid::now_v7();
            let mut tx = begin(db, self.tree.home).await;
            let id = asset(&mut tx, who, file, "2026-07-12 10:00:00").await;
            sqlx::query(
                "UPDATE m_photos.assets SET content_blake3 = $2, space_id = $3, folder_path = $4 \
                 WHERE id = $1",
            )
            .bind(id)
            .bind(vec![7u8; 32])
            .bind(space)
            .bind(folder)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (id, GlobalId::from_parts("files", "file", file).unwrap())
        }

        async fn copy(&self, db: &stube_db::Db, folder: &str) -> (Uuid, GlobalId) {
            self.copy_of(db, &self.alice, folder, self.tree.space).await
        }

        /// Favourites and archives `asset` and puts it in the album, as its cover.
        async fn mark(&self, db: &stube_db::Db, asset: Uuid) {
            let account = self.alice.account_id().unwrap().uuid();
            let mut tx = begin(db, self.tree.home).await;
            for statement in [
                "INSERT INTO m_photos.asset_account_state \
                   (household_id, asset_id, account_id, favourite, archived) \
                 VALUES (core.current_household(), $1, $2, true, true)",
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 SELECT core.current_household(), id, $1, $2 FROM m_photos.albums",
                "UPDATE m_photos.albums SET cover_asset_id = $1 WHERE owner_account = $2",
            ] {
                sqlx::query(statement)
                    .bind(asset)
                    .bind(account)
                    .execute(tx.conn())
                    .await
                    .unwrap();
            }
            tx.commit().await.unwrap();
        }

        async fn hide(&self, db: &stube_db::Db, asset: Uuid) {
            let mut tx = begin(db, self.tree.home).await;
            sqlx::query(
                "UPDATE m_photos.asset_account_state SET hidden = true WHERE asset_id = $1",
            )
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// Everything the members set on photos.
        async fn states(&self, db: &stube_db::Db) -> Vec<serde_json::Value> {
            let mut tx = begin(db, self.tree.home).await;
            sqlx::query_scalar(
                "SELECT to_jsonb(s) FROM m_photos.asset_account_state s ORDER BY asset_id",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap()
        }

        /// `(favourite, archived)` of `asset` for Alice.
        async fn flags(&self, db: &stube_db::Db, asset: Uuid) -> Option<(bool, bool)> {
            let mut tx = begin(db, self.tree.home).await;
            sqlx::query_as(
                "SELECT favourite, archived FROM m_photos.asset_account_state \
                 WHERE asset_id = $1 AND account_id = $2",
            )
            .bind(asset)
            .bind(self.alice.account_id().unwrap().uuid())
            .fetch_optional(tx.conn())
            .await
            .unwrap()
        }

        /// The album's assets and its cover.
        async fn in_album(&self, db: &stube_db::Db) -> (Vec<Uuid>, Option<Uuid>) {
            let mut tx = begin(db, self.tree.home).await;
            let items = sqlx::query_scalar(
                "SELECT asset_id FROM m_photos.album_items WHERE album_id = $1 ORDER BY asset_id",
            )
            .bind(self.album)
            .fetch_all(tx.conn())
            .await
            .unwrap();
            let cover = sqlx::query_scalar("SELECT cover_asset_id FROM m_photos.albums")
                .fetch_one(tx.conn())
                .await
                .unwrap();
            (items, cover)
        }
    }

    #[tokio::test]
    async fn a_trashed_folder_hands_flags_to_the_remaining_copy() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, _) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;

        b.tree
            .folder(db, Uuid::now_v7(), "Old", FOLDER_TRASHED)
            .await;

        assert_eq!(b.flags(db, new).await, Some((true, true)));
        assert_eq!(b.flags(db, old).await, Some((true, true)), "nothing leaves");
    }

    #[tokio::test]
    async fn a_twin_takes_the_album_place() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;

        b.tree.file(db, &old_file, FILE_TRASHED).await;

        assert_eq!(b.in_album(db).await, (vec![old, new], Some(new)));
    }

    #[tokio::test]
    async fn the_earliest_of_the_leaving_copies_keeps_its_time() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (first, _) = b.copy(db, "Old").await;
        let (second, _) = b.copy(db, "Old").await;
        let (new, _) = b.copy(db, "New").await;
        b.mark(db, first).await;
        b.mark(db, second).await;
        let mut tx = begin(db, b.tree.home).await;
        for (asset, year) in [(first, 2024), (second, 2020)] {
            sqlx::query(
                "UPDATE m_photos.album_items SET added_at = make_timestamptz($2, 1, 1, 0, 0, 0) \
                 WHERE asset_id = $1",
            )
            .bind(asset)
            .bind(year)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        b.tree
            .folder(db, Uuid::now_v7(), "Old", FOLDER_TRASHED)
            .await;

        let mut tx = begin(db, b.tree.home).await;
        let year: i32 = sqlx::query_scalar(
            "SELECT date_part('year', added_at AT TIME ZONE 'UTC')::int \
             FROM m_photos.album_items WHERE asset_id = $1",
        )
        .bind(new)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(year, 2020);
    }

    #[tokio::test]
    async fn a_folder_removed_untrashed_hands_over_to_what_stays() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        let (below, below_file) = b.copy(db, "Old/Copies").await;
        let (new, _) = b.copy(db, "New").await;
        b.mark(db, old).await;

        b.tree.file(db, &below_file, FILE_DELETED).await;
        b.tree.file(db, &old_file, FILE_DELETED).await;

        assert_eq!(b.flags(db, new).await, Some((true, true)));
        assert_eq!(b.flags(db, below).await, None, "it left too");
        let (items, cover) = b.in_album(db).await;
        assert!(items.contains(&new), "{items:?}");
        assert_eq!(cover, Some(new));
    }

    #[tokio::test]
    async fn a_large_hand_over_is_split_into_events() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let mut kept = Vec::new();
        for content in 1..=3u8 {
            let (old, _) = b.copy(db, "Old").await;
            let (new, _) = b.copy(db, "New").await;
            let mut tx = begin(db, b.tree.home).await;
            sqlx::query("UPDATE m_photos.assets SET content_blake3 = $2 WHERE id = ANY($1)")
                .bind(vec![old, new])
                .bind(vec![content; 32])
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            b.mark(db, old).await;
            kept.push(crate::albums::asset_id(new).unwrap());
        }

        b.tree
            .folder(db, Uuid::now_v7(), "Old", FOLDER_TRASHED)
            .await;

        let events = b.events.0.lock().unwrap();
        let updates: Vec<serde_json::Value> = events
            .iter()
            .filter(|event| event.type_ == crate::album_items::ALBUM_UPDATED)
            .map(|event| serde_json::from_str(&event.data).unwrap())
            .collect();
        assert_eq!(updates.len(), 2, "{updates:?}");
        assert_eq!(updates[0]["revision"], updates[1]["revision"]);
        let named: Vec<&str> = updates
            .iter()
            .flat_map(|update| update["assets"].as_array().unwrap())
            .map(|asset| asset.as_str().unwrap())
            .collect();
        assert_eq!(named, kept);
    }

    /// A copy shared with Alice, marked like her own, then unshared and cleared on hers.
    #[tokio::test]
    async fn a_revoked_copy_brings_nothing_back() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let bob = member(db, b.tree.home, "member").await;
        let (mine, _) = b.copy(db, "Old").await;
        let (theirs, file) = b.copy_of(db, &bob, "Bob", b.tree.space).await;
        let grant = file_viewer(&file, &b.alice);
        let mut tx = begin(db, b.tree.home).await;
        let write = TupleWrite::permanent(grant.clone());
        engine().write(&mut tx, &bob, &[write], &[]).await.unwrap();
        tx.commit().await.unwrap();
        b.mark(db, mine).await;
        b.mark(db, theirs).await;
        let mut tx = begin(db, b.tree.home).await;
        engine().write(&mut tx, &bob, &[], &[grant]).await.unwrap();
        for statement in [
            "DELETE FROM m_photos.asset_account_state WHERE asset_id = $1",
            "DELETE FROM m_photos.album_items WHERE asset_id = $1",
        ] {
            sqlx::query(statement)
                .bind(mine)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        b.tree.file(db, &file, FILE_TRASHED).await;

        assert_eq!(b.flags(db, mine).await, None);
        assert_eq!(b.in_album(db).await.0, [theirs]);
    }

    /// An external scan deletes a file without trashing it, and removes its tuples in the
    /// transaction that publishes the event.
    #[tokio::test]
    async fn a_file_removed_untrashed_hands_over() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;
        let mut tx = begin(db, b.tree.home).await;
        let object = ObjectRef::new("files/file", old_file.uuid());
        engine()
            .remove_object(&mut tx, &b.alice, &object)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        b.tree.file(db, &old_file, FILE_DELETED).await;

        assert_eq!(b.flags(db, new).await, Some((true, true)));
        assert_eq!(b.in_album(db).await.1, Some(new));
    }

    #[tokio::test]
    async fn many_twins_take_one_place_and_hand_it_on() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let mut twins = Vec::new();
        for _ in 0..20 {
            twins.push(b.copy(db, "New").await);
        }

        b.tree.file(db, &old_file, FILE_TRASHED).await;
        let first = twins[0].0;
        assert_eq!(b.in_album(db).await, (vec![old, first], Some(first)));

        b.tree.file(db, &twins[0].1, FILE_TRASHED).await;
        let next = twins[1].0;
        assert_eq!(b.in_album(db).await, (vec![old, first, next], Some(next)));
    }

    #[tokio::test]
    async fn a_copy_already_in_the_album_takes_over() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        let (there, _) = b.copy(db, "There").await;
        b.copy(db, "New").await;
        b.mark(db, there).await;
        b.mark(db, old).await;

        b.tree.file(db, &old_file, FILE_TRASHED).await;

        assert_eq!(b.in_album(db).await, (vec![old, there], Some(there)));
    }

    #[tokio::test]
    async fn an_album_place_goes_to_the_stored_copy_first() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        let (mounted, _) = b.copy(db, "Mounted").await;
        let (stored, _) = b.copy(db, "Stored").await;
        let mut tx = begin(db, b.tree.home).await;
        sqlx::query("UPDATE m_photos.assets SET origin = 'external' WHERE id = $1")
            .bind(mounted)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        b.mark(db, old).await;

        b.tree.file(db, &old_file, FILE_TRASHED).await;

        assert_eq!(b.in_album(db).await, (vec![old, stored], Some(stored)));
    }

    #[tokio::test]
    async fn restore_makes_no_double() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;
        b.tree.file(db, &old_file, FILE_TRASHED).await;

        b.tree.file(db, &old_file, FILE_RESTORED).await;

        let account = Some(b.alice.account_id().unwrap().uuid());
        let mut tx = begin(db, b.tree.home).await;
        let listed = crate::copies::resolve(&mut tx, &[old, new], account)
            .await
            .unwrap();
        assert_eq!(listed.ids, [old]);
        let in_album = listed.among([(old, 0), (new, 0)]);
        assert_eq!(in_album.ids, [old]);
    }

    #[tokio::test]
    async fn purge_keeps_them() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;
        // Deleted outright, with no trash before it.
        b.tree.file(db, &old_file, FILE_DELETED).await;

        assert_eq!(b.flags(db, new).await, Some((true, true)));
        assert_eq!(b.in_album(db).await, (vec![new], Some(new)));
    }

    #[tokio::test]
    async fn a_purge_after_the_trash_undoes_no_later_change() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;
        b.tree.file(db, &old_file, FILE_TRASHED).await;
        let mut tx = begin(db, b.tree.home).await;
        sqlx::query("UPDATE m_photos.asset_account_state SET archived = false WHERE asset_id = $1")
            .bind(new)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();

        b.tree.file(db, &old_file, FILE_DELETED).await;

        assert_eq!(b.flags(db, new).await, Some((true, false)));
    }

    #[tokio::test]
    async fn new_content_hands_over() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (new, _) = b.copy(db, "New").await;
        let mut event = file_event(
            b.tree.home,
            &old_file,
            "image/jpeg",
            "managed",
            FILE_UPDATED,
        );
        event.data["changed"] = json!(["content"]);
        event.data["content_version"] = json!(2);
        event.data["blake3"] = json!("11".repeat(32));

        deliver(db, b.tree.handler.as_ref(), &event).await;

        assert_eq!(b.flags(db, new).await, Some((true, true)));
        assert_eq!(b.in_album(db).await.0, vec![old, new]);
    }

    #[tokio::test]
    async fn another_space_gets_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (elsewhere, _) = b.copy_of(db, &b.alice, "Old", Uuid::now_v7()).await;

        b.tree.file(db, &old_file, FILE_TRASHED).await;

        assert_eq!(b.flags(db, elsewhere).await, None);
        assert_eq!(b.in_album(db).await.0, vec![old]);
    }

    #[tokio::test]
    async fn an_unheld_twin_takes_none() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let bob = member(db, b.tree.home, "member").await;
        let (old, old_file) = b.copy(db, "Old").await;
        b.mark(db, old).await;
        let (bobs, _) = b.copy_of(db, &bob, "Old", b.tree.space).await;

        b.tree.file(db, &old_file, FILE_TRASHED).await;

        assert_eq!(b.in_album(db).await.0, vec![old]);
        assert_eq!(b.flags(db, bobs).await, None);
    }

    #[tokio::test]
    async fn restoring_a_parent_keeps_a_separately_trashed_child_folder_trashed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let (parent, child) = (Uuid::now_v7(), Uuid::now_v7());
        let (p1, p1_file) = t.asset_at(db, "Root/P").await;
        let (c1, c1_file) = t.asset_at(db, "Root/P/C").await;
        t.folder(db, child, "Root/P/C", FOLDER_TRASHED).await;
        t.folder(db, parent, "Root/P", FOLDER_TRASHED).await;

        // Only the folder handler ran: the pump's per-file events were lost.
        t.folder(db, parent, "Root/P", FOLDER_RESTORED).await;

        assert!(eligible(db, t.home, p1).await);
        assert!(!eligible(db, t.home, c1).await);
        assert_eq!(t.reindexable(db).await, 1, "a reindex submits only P's row");
        assert_eq!(t.marker(db, c1).await, Some(child));

        // The pump's Trashed for a row that is already trashed keeps its marker.
        t.file(db, &c1_file, FILE_TRASHED).await;
        t.file(db, &p1_file, FILE_RESTORED).await;
        assert_eq!(t.marker(db, c1).await, Some(child));
        assert!(!eligible(db, t.home, c1).await);

        t.folder(db, child, "Root/P/C", FOLDER_RESTORED).await;
        assert!(eligible(db, t.home, c1).await);
        assert_eq!(t.marker(db, c1).await, None);
    }

    #[tokio::test]
    async fn a_per_file_restore_clears_the_marker_and_a_self_trashed_row_survives_a_folder_restore()
    {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let folder = Uuid::now_v7();
        let (a, a_file) = t.asset_at(db, "Root/P").await;
        t.folder(db, folder, "Root/P", FOLDER_TRASHED).await;
        assert_eq!(t.marker(db, a).await, Some(folder));

        t.file(db, &a_file, FILE_RESTORED).await;
        assert!(eligible(db, t.home, a).await);
        assert_eq!(t.marker(db, a).await, None);

        t.file(db, &a_file, FILE_TRASHED).await;
        t.folder(db, folder, "Root/P", FOLDER_RESTORED).await;
        assert!(!eligible(db, t.home, a).await, "trashed on its own");
    }

    /// The trash of a folder with a photo's former path hides it although its file is live. If
    /// that file then goes to the trash, the photo no longer depends on the folder.
    #[tokio::test]
    async fn a_folder_restore_shows_no_photo_whose_file_was_trashed_after_it() {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let folder = Uuid::now_v7();
        let (photo, file) = t.asset_at(db, "Trips").await;
        t.folder(db, folder, "Trips", FOLDER_TRASHED).await;
        let mut event = event_in_place(db, t.home, &file, FILE_TRASHED).await;
        event.data["path"] = json!("Travel/beach.jpg");
        deliver(db, t.handler.as_ref(), &event).await;

        t.folder(db, folder, "Trips", FOLDER_RESTORED).await;

        assert!(!eligible(db, t.home, photo).await);
        event.type_ = FILE_RESTORED.into();
        deliver(db, t.handler.as_ref(), &event).await;
        assert!(eligible(db, t.home, photo).await);
    }

    /// The photo returns with its own flags and album place; what a copy was given stays.
    #[tokio::test]
    async fn a_repeated_place_returns_a_hidden_photo_and_leaves_its_copy_as_it_is() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let (photo, file) = b.copy(db, "Trips").await;
        b.mark(db, photo).await;
        let (copy, _) = b.copy(db, "New").await;
        let folder = Uuid::now_v7();
        b.tree.folder(db, folder, "Trips", FOLDER_TRASHED).await;
        assert!(!eligible(db, b.tree.home, photo).await);

        let mut event = event_in_place(db, b.tree.home, &file, FILE_MOVED).await;
        event.data["path"] = json!("Travel/beach.jpg");
        event.data["live"] = json!(true);
        event.data["changed"] = json!([]);
        deliver(db, b.tree.handler.as_ref(), &event).await;

        assert!(eligible(db, b.tree.home, photo).await);
        for asset in [photo, copy] {
            assert_eq!(b.flags(db, asset).await, Some((true, true)));
        }
        let mut both = vec![photo, copy];
        both.sort_unstable();
        assert_eq!(b.in_album(db).await, (both, Some(copy)));
    }

    /// What a member set on a photo survives the trash and the return of its folder.
    #[tokio::test]
    async fn a_folder_restore_leaves_archived_and_hidden_photos_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let b = Backups::new(db).await;
        let folder = Uuid::now_v7();
        let (photo, _) = b.copy(db, "Trips").await;
        b.mark(db, photo).await;
        b.hide(db, photo).await;
        let before = b.states(db).await;

        b.tree.folder(db, folder, "Trips", FOLDER_TRASHED).await;
        b.tree.folder(db, folder, "Trips", FOLDER_RESTORED).await;

        assert!(eligible(db, b.tree.home, photo).await);
        assert_eq!(b.states(db).await, before);
        assert_eq!(before[0]["archived"], true);
        assert_eq!(before[0]["hidden"], true);
    }

    #[tokio::test]
    async fn a_folder_restore_follows_the_folder_id_not_the_path_or_the_space() {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
        let (a, _) = t.asset_at(db, "Root/P").await;
        t.folder(db, first, "Root/P", FOLDER_TRASHED).await;
        let (b, _) = t.asset_at(db, "Root/P").await;
        t.folder(db, second, "Root/P", FOLDER_TRASHED).await;
        let elsewhere = Tree {
            space: Uuid::now_v7(),
            home: t.home,
            handler: t.handler.clone(),
        };

        elsewhere.folder(db, first, "Root/P", FOLDER_RESTORED).await;
        assert!(!eligible(db, t.home, a).await, "another space");
        t.folder(db, first, "Root/P", FOLDER_RESTORED).await;

        assert!(eligible(db, t.home, a).await);
        assert!(
            !eligible(db, t.home, b).await,
            "another folder at the same path"
        );
    }

    #[tokio::test]
    async fn a_row_trashed_before_the_marker_fails_closed_until_its_per_file_restore() {
        let test_db = migrated().await;
        let db = test_db.db();
        let t = tree(db).await;
        let folder = Uuid::now_v7();
        let (a, a_file) = t.asset_at(db, "Root/P").await;
        let mut tx = begin(db, t.home).await;
        sqlx::query("UPDATE m_photos.assets SET trashed_at = now() WHERE id = $1")
            .bind(a)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(t.marker(db, a).await, None, "a legacy row");

        t.folder(db, folder, "Root/P", FOLDER_RESTORED).await;
        assert!(!eligible(db, t.home, a).await);

        t.file(db, &a_file, FILE_RESTORED).await;
        assert!(eligible(db, t.home, a).await);
    }

    /// A tree whose index queue the test can read.
    async fn queued_tree(db: &stube_db::Db) -> (Tree, Arc<crate::search::tests::Queue>) {
        let queue = Arc::new(crate::search::tests::Queue::default());
        let tree = Tree {
            home: household(db, "Photos").await,
            space: Uuid::now_v7(),
            handler: crate::ingest::tests::handler_with_search(true, queue.clone()),
        };
        (tree, queue)
    }

    async fn set_state(db: &stube_db::Db, t: &Tree, asset: Uuid, state: &str) {
        let mut tx = begin(db, t.home).await;
        sqlx::query("UPDATE m_photos.assets SET state = $2 WHERE id = $1")
            .bind(asset)
            .bind(state)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    /// What the end of `derive.rs` does: the `ready` update, which has no trash guard, then
    /// the search sync.
    async fn derive_ready(
        db: &stube_db::Db,
        t: &Tree,
        queue: &Arc<crate::search::tests::Queue>,
        asset: Uuid,
    ) {
        let mut tx = begin(db, t.home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready', revision = revision + 1 \
             WHERE id = $1 AND state IN ('pending', 'failed')",
        )
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        let ctx = crate::search::tests::ctx(queue);
        crate::search::sync(&ctx, &mut tx, asset).await.unwrap();
        tx.commit().await.unwrap();
    }

    fn documents_of(queue: &crate::search::tests::Queue, asset: Uuid) -> Vec<i64> {
        let documents = queue.documents.lock().unwrap();
        let of = documents.iter().filter(|doc| doc.id.uuid() == asset);
        of.map(|doc| doc.revision).collect()
    }

    /// A photo that turned `ready` while its folder was trashed, after the folder restore
    /// and before any per-file event: the row is eligible and has no document.
    async fn revived_without_document(
        db: &stube_db::Db,
    ) -> (Tree, Arc<crate::search::tests::Queue>, Uuid, GlobalId) {
        let (t, queue) = queued_tree(db).await;
        let folder = Uuid::now_v7();
        let (asset, file) = t.asset_at(db, "Root/P").await;
        set_state(db, &t, asset, "pending").await;
        t.folder(db, folder, "Root/P", FOLDER_TRASHED).await;
        assert_eq!(t.marker(db, asset).await, Some(folder));

        derive_ready(db, &t, &queue, asset).await;
        assert_eq!(documents_of(&queue, asset), Vec::<i64>::new());
        assert!(!eligible(db, t.home, asset).await, "still trashed");

        t.folder(db, folder, "Root/P", FOLDER_RESTORED).await;
        assert!(eligible(db, t.home, asset).await);
        assert_eq!(documents_of(&queue, asset), Vec::<i64>::new());
        (t, queue, asset, file)
    }

    #[tokio::test]
    async fn a_photo_ready_in_a_trashed_folder_gets_its_document_from_the_per_file_restore() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (t, queue, asset, file) = revived_without_document(db).await;

        t.file(db, &file, FILE_RESTORED).await;

        let current = revision(db, t.home, asset).await;
        assert_eq!(documents_of(&queue, asset), [current]);
    }

    #[tokio::test]
    async fn reindex_recovers_a_revived_row_with_the_document_the_restore_event_submits() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (t, queue, asset, file) = revived_without_document(db).await;
        let mut tx = begin(db, t.home).await;
        let reindexed = crate::search::tests::reindexed(&mut tx).await;
        drop(tx);

        t.file(db, &file, FILE_RESTORED).await;

        let documents = queue.documents.lock().unwrap().clone();
        assert_eq!(documents.len(), 1);
        assert_eq!(documents[0].id.uuid(), asset);
        assert_eq!(reindexed, documents);
    }

    #[tokio::test]
    async fn an_individually_trashed_row_stays_documentless_through_folder_file_and_reindex() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (t, queue) = queued_tree(db).await;
        let folder = Uuid::now_v7();
        let (own, own_file) = t.asset_at(db, "Root/P").await;
        let (inside, inside_file) = t.asset_at(db, "Root/P").await;
        t.file(db, &own_file, FILE_TRASHED).await;
        let removed = revision(db, t.home, own).await;

        t.folder(db, folder, "Root/P", FOLDER_TRASHED).await;
        assert_eq!(t.marker(db, own).await, None, "trashed on its own");
        t.folder(db, folder, "Root/P", FOLDER_RESTORED).await;
        t.file(db, &own_file, FILE_TRASHED).await;
        t.file(db, &inside_file, FILE_RESTORED).await;

        assert!(!eligible(db, t.home, own).await);
        assert!(eligible(db, t.home, inside).await);
        assert_eq!(documents_of(&queue, own), Vec::<i64>::new());
        let removals = queue.removals.lock().unwrap().clone();
        assert_eq!(removals, [(own, removed)]);
        let mut tx = begin(db, t.home).await;
        let reindexed = crate::search::tests::reindexed(&mut tx).await;
        let ids: Vec<Uuid> = reindexed.iter().map(|doc| doc.id.uuid()).collect();
        assert_eq!(ids, [inside]);
    }

    #[tokio::test]
    async fn a_restored_row_left_pending_by_a_hookless_writer_is_not_submitted_until_ready() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (t, queue) = queued_tree(db).await;
        let (asset, file) = t.asset_at(db, "Root/P").await;
        t.file(db, &file, FILE_TRASHED).await;
        set_state(db, &t, asset, "pending").await;

        t.file(db, &file, FILE_RESTORED).await;

        assert_eq!(documents_of(&queue, asset), Vec::<i64>::new());
        let current = revision(db, t.home, asset).await;
        assert_eq!(
            queue.removals.lock().unwrap().last(),
            Some(&(asset, current))
        );
        derive_ready(db, &t, &queue, asset).await;
        let ready = revision(db, t.home, asset).await;
        assert_eq!(documents_of(&queue, asset), [ready]);
    }
}
