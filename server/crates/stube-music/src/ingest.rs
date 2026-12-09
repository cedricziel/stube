//! Files snapshot and event ingestion for Music's derived library.

#[cfg(test)]
mod tests {
    use stube_db::ModuleTxSource;
    use stube_sdk::GlobalId;
    use stube_sdk::HouseholdId;
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventId};
    use stube_sdk::scope::{TxScope, TxSource};
    use stube_sdk::snapshot::SnapshotSource;
    use uuid::Uuid;

    use crate::index::IndexPayload;
    use crate::music_test_common as common;

    const FILE_SNAPSHOT: &str = "dev.stube.files.file.snapshot";

    struct Fixture {
        db: stube_db::testing::TestDb,
        household: HouseholdId,
        file_id: Uuid,
        event: EventEnvelope,
        world: common::World,
    }

    async fn fixture(name: &str, media_type: &str) -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music ingestion").await;
        let files = common::Files::default();
        let content = wav();
        let file = files.versioned(household, &content, "\"version-1\"");
        let file_id = file.uuid();
        let world = common::world(db.db(), &files);
        let space_id = Uuid::now_v7();
        let root_id = Uuid::now_v7();
        let mut files_tx = ModuleTxSource::new(db.db().clone(), stube_files::MODULE_ID)
            .unwrap()
            .begin(&TxScope::for_job(household, "files.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id) \
             VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
        )
        .bind(space_id)
        .bind(Uuid::now_v7())
        .bind(root_id)
        .execute(files_tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
             VALUES (core.current_household(), $1, 'folder', $2, 'root', 'root', 'managed')",
        )
        .bind(root_id)
        .bind(space_id)
        .execute(files_tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
             origin, blob_hash, media_type, size) \
             VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'managed', $6, $7, $8)",
        )
        .bind(file_id)
        .bind(space_id)
        .bind(root_id)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .bind(vec![7_u8; 32])
        .bind(media_type)
        .bind(i64::try_from(content.len()).unwrap())
        .execute(files_tx.conn())
        .await
        .unwrap();
        files_tx.commit().await.unwrap();

        let files_source = ModuleTxSource::new(db.db().clone(), stube_files::MODULE_ID).unwrap();
        let mut snapshot_tx = files_source
            .begin(&TxScope::for_job(household, "files.snapshot-test"))
            .await
            .unwrap();
        let page = stube_files::snapshot::FilesSnapshot
            .page(&world.music, &mut snapshot_tx, None, 10)
            .await
            .unwrap();
        snapshot_tx.commit().await.unwrap();
        let record = page
            .records
            .into_iter()
            .find(|record| record.subject.uuid() == file_id)
            .unwrap();
        assert_eq!(record.subject_version, Some(1));
        let event_id = EventId::new();
        let event = EventEnvelope::new(
            event_id,
            household,
            stube_files::MODULE_ID,
            FILE_SNAPSHOT,
            record.subject,
            record.data,
            record.time,
        )
        .with_subject_version(record.subject_version)
        .with_snapshot();
        Fixture {
            db,
            household,
            file_id,
            event,
            world,
        }
    }

    fn wav() -> Vec<u8> {
        let mut bytes = Vec::with_capacity(48);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&40_u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&8_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    async fn deliver(
        fixture: &Fixture,
        event: &EventEnvelope,
    ) -> Result<(), stube_sdk::jobs::ErrorCode> {
        let scope = TxScope::for_event(fixture.household, event.id.uuid().to_string());
        let tx = ModuleTxSource::new(fixture.db.db().clone(), crate::MODULE_ID)
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        let result = super::handle_delivery(&fixture.world.music, &mut delivery, event).await;
        if result.is_ok() {
            delivery.into_household().unwrap().commit().await.unwrap();
        }
        result
    }

    async fn deliver_via_subscriber(
        fixture: &Fixture,
        event: &EventEnvelope,
    ) -> Result<(), stube_sdk::jobs::ErrorCode> {
        crate::index::remember_context(&fixture.world.music);
        let scope = TxScope::for_event(fixture.household, event.id.uuid().to_string());
        let tx = ModuleTxSource::new(fixture.db.db().clone(), crate::MODULE_ID)
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        let result = super::FilesHandler.handle(&mut delivery, event).await;
        if result.is_ok() {
            delivery.into_household().unwrap().commit().await.unwrap();
        }
        result
    }

    fn file_event(
        fixture: &Fixture,
        type_: &str,
        version: i64,
        changes: serde_json::Value,
    ) -> EventEnvelope {
        let mut event = fixture.event.clone();
        event.id = EventId::new();
        event.type_ = type_.into();
        event.subject_version = Some(version);
        if let serde_json::Value::Object(changes) = changes {
            for (key, value) in changes {
                event.data[&key] = value;
            }
        }
        event
    }

    fn folder_event(
        fixture: &Fixture,
        type_: &str,
        id: Uuid,
        data: serde_json::Value,
    ) -> EventEnvelope {
        let subject = GlobalId::from_parts("files", "folder", id).unwrap();
        let mut event = EventEnvelope::new(
            EventId::new(),
            fixture.household,
            "files",
            type_,
            subject,
            data,
            fixture.event.time,
        );
        event.subject_version = Some(2);
        event
    }

    fn folder_data(
        fixture: &Fixture,
        folder_id: Uuid,
        path: &str,
        old_path: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": format!("stube:files:folder:{folder_id}"),
            "space": fixture.event.data["space"],
            "parent": fixture.event.data["parent"],
            "name": path.rsplit('/').next().unwrap_or(path),
            "path": path,
            "old_path": old_path,
            "old_parent": fixture.event.data["parent"],
            "changed": ["name", "path"],
        })
    }

    async fn set_track_folder_path(fixture: &Fixture, path: &str) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET folder_path=$2 WHERE household_id=core.current_household() AND file_id=$1")
            .bind(fixture.file_id).bind(path).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn insert_track_at_path(
        fixture: &Fixture,
        id: Uuid,
        file_id: Uuid,
        space: Uuid,
        path: &str,
    ) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, folder_path, \
              file_name, state, title, sort_title, title_key) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 48, 'audio/flac', $5, \
                     'Rain.flac', 'indexed', 'Rain', 'Rain', 'rain')",
        )
        .bind(id)
        .bind(file_id)
        .bind(space)
        .bind(Uuid::now_v7())
        .bind(path)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn insert_folder_image(fixture: &Fixture, file_id: Uuid, space: Uuid, path: &str) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.folder_images \
             (household_id, file_id, file_version, space_id, folder_id, folder_path, role, priority, size) \
             VALUES (core.current_household(), $1, 1, $2, $3, $4, 'album', 0, 100)",
        )
        .bind(file_id)
        .bind(space)
        .bind(Uuid::now_v7())
        .bind(path)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed_track(fixture: &Fixture) -> Uuid {
        deliver(fixture, &fixture.event).await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.tracks WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn snapshot_creates_pending_track() {
        let fixture = fixture("01 - Rain.flac", "audio/flac").await;

        deliver_via_subscriber(&fixture, &fixture.event)
            .await
            .unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let track = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT title, state, file_version FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(track, ("01 - Rain".into(), "pending".into(), 1));
        let source = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
             WHERE household_id = core.current_household() AND object_type = 'music/track' \
               AND object_id = (SELECT id FROM m_music.tracks \
                 WHERE household_id = core.current_household() AND file_id = $1) \
               AND relation = 'source' AND subject_type = 'files/file' AND subject_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(source, "the track source tuple is committed with the track");
        tx.commit().await.unwrap();

        let file = GlobalId::from_parts("files", "file", fixture.file_id).unwrap();
        let scope = TxScope::for_job(fixture.household, "music.index");
        let content = fixture
            .world
            .music
            .content()
            .unwrap()
            .read(&scope, &file, stube_sdk::blobs::ByteRange::Full)
            .await
            .unwrap();
        assert_eq!(common::body(content).await, wav());

        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].payload.contains(&fixture.file_id.to_string()));

        let payload = serde_json::from_str(&jobs[0].payload).unwrap();
        let scope = TxScope::for_job(fixture.household, "music.index");
        let outcome = crate::index::run(&fixture.world.music, &scope, payload).await;
        assert!(matches!(outcome, stube_sdk::jobs::JobOutcome::Done));
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let state = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT state, error_code FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(state, ("indexed".into(), None));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn index_enqueue_failure_rolls_back_track_and_source_tuple() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        fixture.world.jobs.fail_next_enqueue();

        let result = deliver(&fixture, &fixture.event).await;

        assert!(matches!(result, Err(error) if error.as_str() == "index-enqueue-failed"));
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let track_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let tuple_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
             WHERE household_id = core.current_household() AND object_type = 'music/track' \
               AND subject_type = 'files/file' AND subject_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(!track_exists);
        assert!(!tuple_exists);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn non_audio_file_is_ignored() {
        let fixture = fixture("notes.pdf", "application/pdf").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let tracks = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.tracks WHERE household_id = core.current_household()",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(tracks, 0);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn stale_version_is_noop() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let newer = fixture.event.clone().with_subject_version(Some(2));
        deliver(&fixture, &newer).await.unwrap();
        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let version = sqlx::query_scalar::<_, i64>(
            "SELECT file_version FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(version, 2);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 1);
    }

    #[tokio::test]
    async fn stores_no_hash_mount_or_host_path() {
        let fixture = fixture("Rain.flac", "audio/flac").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT to_jsonb(track) FROM m_music.tracks track \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let columns = row.as_object().unwrap();
        for forbidden in ["blake3", "blob_hash", "mount", "mount_id", "host_path"] {
            assert!(!columns.contains_key(forbidden), "persisted {forbidden}");
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn snapshot_with_live_false_is_stored_trashed() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let mut event = fixture.event.clone();
        event.data["live"] = serde_json::Value::Bool(false);

        deliver(&fixture, &event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let trashed = sqlx::query_scalar::<_, bool>(
            "SELECT trashed_at IS NOT NULL FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(trashed);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_image_snapshot_is_recorded() {
        let fixture = fixture("cover.jpg", "image/jpeg").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let image = sqlx::query_as::<_, (String, i16)>(
            "SELECT role, priority FROM m_music.folder_images \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(image, ("album".into(), 0));
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn folder_event_is_rejected() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let mut event = fixture.event.clone();
        event.type_ = "dev.stube.files.folder.created".into();

        assert!(deliver(&fixture, &event).await.is_err());
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn file_rename_updates_path_without_reparse() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let rename = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({"name":"New Rain.flac", "path":"Live/New Rain.flac", "changed":["name"]}),
        );

        deliver(&fixture, &rename).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, String, String, String, i64)>(
            "SELECT id, file_name, folder_path, title, revision FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                id,
                "New Rain.flac".into(),
                "Live".into(),
                "New Rain".into(),
                1
            )
        );
        tx.commit().await.unwrap();
        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 2);
        assert!(
            !serde_json::from_str::<IndexPayload>(&jobs[1].payload)
                .unwrap()
                .reparse
        );
    }

    #[tokio::test]
    async fn move_keeps_track_id() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let new_space = Uuid::now_v7();
        let new_parent = Uuid::now_v7();
        let moved = file_event(
            &fixture,
            "dev.stube.files.file.moved",
            2,
            serde_json::json!({"space":new_space, "parent":format!("stube:files:folder:{new_parent}"), "path":"Albums/Rain.flac"}),
        );

        deliver(&fixture, &moved).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, Uuid, String)>(
            "SELECT id, space_id, folder_path FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(row, (id, new_space, "Albums".into()));
        tx.commit().await.unwrap();
        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 2);
        assert!(
            !serde_json::from_str::<IndexPayload>(&jobs[1].payload)
                .unwrap()
                .reparse
        );
    }

    #[tokio::test]
    async fn trash_hides_track_keeps_annotations_and_entries() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &trash).await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].type_, "dev.stube.music.track.deleted");
        assert_eq!(published[0].subject_version, Some(2));

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let state = sqlx::query_as::<_, (bool, bool, bool)>(
            "SELECT trashed_at IS NOT NULL, \
             EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1), \
             EXISTS (SELECT 1 FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1) \
             FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(state, (true, true, true));
        tx.commit().await.unwrap();
    }

    async fn insert_track_markers(fixture: &Fixture, track_id: Uuid) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let account = Uuid::now_v7();
        let playlist = Uuid::now_v7();
        sqlx::query("INSERT INTO m_music.annotations (household_id, account_id, object_type, object_id, starred_at) VALUES (core.current_household(), $1, 'track', $2, now())")
            .bind(account).bind(track_id).execute(tx.conn()).await.unwrap();
        sqlx::query("INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) VALUES (core.current_household(), $1, $2, 'Saved')")
            .bind(playlist).bind(account).execute(tx.conn()).await.unwrap();
        sqlx::query("INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, track_id) VALUES (core.current_household(), $1, $2, 0, $3)")
            .bind(playlist).bind(Uuid::now_v7()).bind(track_id).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn restore_brings_back_same_id_and_stars() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );
        let restore = file_event(
            &fixture,
            "dev.stube.files.file.restored",
            3,
            serde_json::json!({"live":true}),
        );
        deliver(&fixture, &trash).await.unwrap();
        deliver(&fixture, &restore).await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(
            published
                .iter()
                .map(|event| event.type_.as_str())
                .collect::<Vec<_>>(),
            [
                "dev.stube.music.track.deleted",
                "dev.stube.music.track.created"
            ]
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, bool, bool)>(
            "SELECT id, trashed_at IS NULL, EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1) \
             FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (id, true, true));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn trash_then_restore_out_of_order_converges() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );
        let restore = file_event(
            &fixture,
            "dev.stube.files.file.restored",
            3,
            serde_json::json!({"live":true}),
        );
        deliver(&fixture, &restore).await.unwrap();
        deliver(&fixture, &trash).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (bool, i64)>(
            "SELECT trashed_at IS NULL, file_version FROM m_music.tracks WHERE household_id=core.current_household() AND file_id=$1",
        ).bind(fixture.file_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (true, 3));
        tx.commit().await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(published.len(), 1);
        assert_eq!(published[0].type_, "dev.stube.music.track.created");
        assert_eq!(published[0].subject_version, Some(3));
    }

    #[tokio::test]
    async fn delete_removes_track_entries_annotations_and_tuples() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let deleted = file_event(
            &fixture,
            "dev.stube.files.file.deleted",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &deleted).await.unwrap();
        assert_eq!(
            fixture.world.events.published()[0].type_,
            "dev.stube.music.track.deleted"
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let remaining = sqlx::query_as::<_, (bool, bool, bool, bool)>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1), \
             EXISTS (SELECT 1 FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1), \
             EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1), \
             EXISTS (SELECT 1 FROM core.authz_tuples WHERE household_id=core.current_household() AND object_type='music/track' AND object_id=$1)",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(remaining, (false, false, false, false));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn delete_keeps_play_meta_without_track() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let play_id = Uuid::now_v7();
        let account = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("INSERT INTO m_music.plays (household_id, id, account_id, track_id, played_at, meta) VALUES (core.current_household(), $1, $2, $3, now(), '{\"title\":\"Rain\"}')")
            .bind(play_id).bind(account).bind(id).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        let deleted = file_event(
            &fixture,
            "dev.stube.files.file.deleted",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &deleted).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Option<Uuid>, serde_json::Value)>(
            "SELECT track_id, meta FROM m_music.plays WHERE household_id=core.current_household() AND id=$1",
        ).bind(play_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (None, serde_json::json!({"title":"Rain"})));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_move_rewrites_prefix_in_space_only() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;
        let other_space = Uuid::now_v7();
        let other_id = Uuid::now_v7();
        let other_file = Uuid::now_v7();
        insert_track_at_path(&fixture, other_id, other_file, other_space, "Old/Child").await;
        let folder_id = Uuid::now_v7();
        let moved = folder_event(
            &fixture,
            "dev.stube.files.folder.moved",
            folder_id,
            folder_data(&fixture, folder_id, "New", "Old"),
        );

        deliver(&fixture, &moved).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let paths = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, folder_path FROM m_music.tracks WHERE household_id=core.current_household() AND id=ANY($1) ORDER BY id",
        ).bind(vec![id, other_id]).fetch_all(tx.conn()).await.unwrap();
        assert!(paths.contains(&(id, "New/Child".into())));
        assert!(paths.contains(&(other_id, "Old/Child".into())));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_rename_rewrites_prefix() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;
        let image_id = Uuid::now_v7();
        let space = Uuid::parse_str(fixture.event.data["space"].as_str().unwrap()).unwrap();
        insert_folder_image(&fixture, image_id, space, "Old/Child").await;
        let folder_id = Uuid::now_v7();
        let updated = folder_event(
            &fixture,
            "dev.stube.files.folder.updated",
            folder_id,
            folder_data(&fixture, folder_id, "Renamed", "Old"),
        );

        deliver(&fixture, &updated).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let path = sqlx::query_scalar::<_, String>(
            "SELECT folder_path FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(path, "Renamed/Child");
        let image_path = sqlx::query_scalar::<_, String>(
            "SELECT folder_path FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$1",
        ).bind(image_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(image_path, "Renamed/Child");
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_delete_removes_subtree_rows() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;
        insert_track_markers(&fixture, id).await;
        let image_id = Uuid::now_v7();
        let space = Uuid::parse_str(fixture.event.data["space"].as_str().unwrap()).unwrap();
        insert_folder_image(&fixture, image_id, space, "Old/Child").await;
        let folder_id = Uuid::now_v7();
        let deleted = folder_event(
            &fixture,
            "dev.stube.files.folder.deleted",
            folder_id,
            folder_data(&fixture, folder_id, "Old", "Old"),
        );

        deliver(&fixture, &deleted).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let remaining = sqlx::query_as::<_, (bool, bool, bool, bool)>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1), \
             EXISTS (SELECT 1 FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1), \
             EXISTS (SELECT 1 FROM core.authz_tuples WHERE household_id=core.current_household() AND object_type='music/track' AND object_id=$1), \
             EXISTS (SELECT 1 FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$2)",
        ).bind(id).bind(image_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(remaining, (false, false, false, false));
        tx.commit().await.unwrap();
    }
}
use serde::Deserialize;
use std::sync::Arc;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, Contributions, GlobalId, ModuleCtx};
use uuid::Uuid;

use crate::index::IndexPayload;

const FILE_EVENT_TYPES: &[&str] = &[
    "dev.stube.files.file.created",
    "dev.stube.files.file.updated",
    "dev.stube.files.file.moved",
    "dev.stube.files.file.trashed",
    "dev.stube.files.file.restored",
    "dev.stube.files.file.deleted",
    "dev.stube.files.file.snapshot",
];
const FILES_MODULE_ID: &str = "files";

/// Adds the household subscriber that seeds Music's derived file rows and index jobs.
pub fn contribute(contributions: &mut Contributions) {
    // Backfill emits synthetic snapshot events; the second subscriber receives live Files events.
    contributions.add(
        EventSubscriber::new(
            "music.files",
            ["dev.stube.files.file.snapshot"],
            Arc::new(FilesHandler),
        )
        .backfill(),
    );
    contributions.add(EventSubscriber::new(
        "music.files-live",
        ["dev.stube.files.file.*"],
        Arc::new(FilesHandler),
    ));
}

#[derive(Debug)]
struct FilesHandler;

impl EventHandler for FilesHandler {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = crate::index::module_context() else {
                return Err(code("not-ready"));
            };
            handle_delivery(ctx, tx, event).await
        })
    }
}

async fn handle_delivery(
    ctx: &ModuleCtx,
    delivery: &mut DeliveryTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let scope = delivery
        .household_scope()
        .cloned()
        .ok_or_else(|| code("not-household"))?;
    let tx = delivery
        .household_tx()
        .ok_or_else(|| code("not-household"))?;
    handle(ctx, tx, &scope, event).await
}

const AUDIO_MIME_TYPES: &[&str] = &[
    "audio/mpeg",
    "audio/flac",
    "audio/x-flac",
    "audio/ogg",
    "audio/opus",
    "audio/vorbis",
    "application/ogg",
    "audio/mp4",
    "audio/x-m4a",
    "audio/aac",
    "audio/wav",
    "audio/x-wav",
    "audio/aiff",
    "audio/x-aiff",
    "audio/x-ape",
    "audio/wavpack",
    "audio/x-wavpack",
    "audio/x-ms-wma",
];

#[derive(Debug, Deserialize)]
struct FileData {
    id: String,
    space: Uuid,
    parent: Option<String>,
    path: String,
    name: String,
    media_type: Option<String>,
    size: i64,
    live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FolderImage {
    role: &'static str,
    priority: i16,
}

/// Applies a Files file event in the delivery transaction.
///
/// The host advances the event cursor only when this transaction commits. The same
/// transaction contains the Music row, its source tuple and the index enqueue.
async fn handle(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    if scope.household() != event.household
        || event.subject.module() != FILES_MODULE_ID
        || !FILE_EVENT_TYPES.contains(&event.type_.as_str())
    {
        return Err(code("event-invalid"));
    }
    let data: FileData = serde_json::from_value(event.data.clone()).map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files event data is invalid");
        code("event-invalid")
    })?;
    let file: GlobalId = data.id.parse().map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files event ID is invalid");
        code("event-invalid")
    })?;
    let parent: GlobalId = data
        .parent
        .as_deref()
        .ok_or_else(|| code("event-invalid"))?
        .parse()
        .map_err(|error| {
            tracing::warn!(%error, event.id = %event.id, "Music Files parent ID is invalid");
            code("event-invalid")
        })?;
    if file != event.subject
        || file.module() != FILES_MODULE_ID
        || file.type_name() != "file"
        || parent.module() != FILES_MODULE_ID
        || parent.type_name() != "folder"
        || data.size < 0
    {
        return Err(code("event-invalid"));
    }
    let version = event.subject_version.ok_or_else(|| code("event-invalid"))?;
    if version < 1 {
        return Err(code("event-invalid"));
    }

    if is_audio(data.media_type.as_deref()) {
        let Some(track_id) =
            upsert_track(tx, event, &data, file.uuid(), parent.uuid(), version).await?
        else {
            return Ok(());
        };
        let tuple = TupleWrite::permanent(TupleKey::new(
            ObjectRef::new("music/track", track_id),
            "source",
            SubjectRef::new("files/file", file.uuid()),
        ));
        ctx.authz()
            .map_err(|error| {
                tracing::warn!(?error, event.id = %event.id, "Music authorization service unavailable");
                code("authorization-unavailable")
            })?
            .write_scoped(tx, scope, &[tuple], &[])
            .await
            .map_err(|error| {
                tracing::warn!(?error, event.id = %event.id, "Music source tuple write failed");
                code("authorization-write-failed")
            })?;
        let payload = IndexPayload::new(file.uuid(), true);
        let request = EnqueueRequest::typed::<IndexPayload>(&payload)
            .map_err(|error| {
                tracing::warn!(%error, event.id = %event.id, "Music index payload serialization failed");
                code("payload-invalid")
            })?
            .dedup_key(format!("index:{}", file.uuid()));
        ctx.jobs()
            .map_err(|error| {
                tracing::warn!(?error, event.id = %event.id, "Music Jobs service unavailable");
                code("jobs-unavailable")
            })?
            .enqueue(tx, request)
            .await
            .map_err(|error| {
                tracing::warn!(?error, event.id = %event.id, "Music index enqueue failed");
                code("index-enqueue-failed")
            })?;
        return Ok(());
    }

    if let Some(image) = folder_image(&data.name) {
        upsert_folder_image(tx, event, &data, file.uuid(), parent.uuid(), version, image).await?;
    }
    Ok(())
}

async fn upsert_track(
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
    data: &FileData,
    file_id: Uuid,
    folder_id: Uuid,
    version: i64,
) -> Result<Option<Uuid>, ErrorCode> {
    let mime = data
        .media_type
        .as_deref()
        .ok_or_else(|| code("event-invalid"))?;
    let file_name = data.name.as_str();
    let title = title_from_name(file_name);
    let config = crate::config::MusicConfig::default();
    let sort_title = crate::normalise::sort_name(&title, &config.ignored_articles);
    let title_key = crate::normalise::key(&title);
    let folder_path = data.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let row = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO m_music.tracks \
           (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
            folder_path, file_name, trashed_at, state, title, sort_title, title_key) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7, $8, $9, \
                 CASE WHEN $10 THEN NULL ELSE now() END, 'pending', $11, $12, $13) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           file_version = EXCLUDED.file_version, space_id = EXCLUDED.space_id, \
           folder_id = EXCLUDED.folder_id, size = EXCLUDED.size, mime = EXCLUDED.mime, \
           folder_path = EXCLUDED.folder_path, file_name = EXCLUDED.file_name, \
           trashed_at = EXCLUDED.trashed_at, state = 'pending', error_code = NULL, \
           tag_status = 'none', title = EXCLUDED.title, sort_title = EXCLUDED.sort_title, \
           title_key = EXCLUDED.title_key, revision = tracks.revision + 1, updated_at = now() \
         WHERE tracks.file_version < EXCLUDED.file_version \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(file_id)
    .bind(version)
    .bind(data.space)
    .bind(folder_id)
    .bind(data.size)
    .bind(mime)
    .bind(folder_path)
    .bind(file_name)
    .bind(data.live)
    .bind(&title)
    .bind(sort_title)
    .bind(title_key)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music track snapshot write failed");
        code("database-unavailable")
    })?;
    Ok(row)
}

async fn upsert_folder_image(
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
    data: &FileData,
    file_id: Uuid,
    folder_id: Uuid,
    version: i64,
    image: FolderImage,
) -> Result<(), ErrorCode> {
    let folder_path = data.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    sqlx::query(
        "INSERT INTO m_music.folder_images \
           (household_id, file_id, file_version, space_id, folder_id, folder_path, \
            role, priority, size, trashed_at) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7, $8, \
                 CASE WHEN $9 THEN NULL ELSE now() END) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           file_version = EXCLUDED.file_version, space_id = EXCLUDED.space_id, \
           folder_id = EXCLUDED.folder_id, folder_path = EXCLUDED.folder_path, \
           role = EXCLUDED.role, priority = EXCLUDED.priority, size = EXCLUDED.size, \
           trashed_at = EXCLUDED.trashed_at \
         WHERE folder_images.file_version < EXCLUDED.file_version",
    )
    .bind(file_id)
    .bind(version)
    .bind(data.space)
    .bind(folder_id)
    .bind(folder_path)
    .bind(image.role)
    .bind(image.priority)
    .bind(data.size)
    .bind(data.live)
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music folder image snapshot write failed");
        code("database-unavailable")
    })?;
    Ok(())
}

fn is_audio(media_type: Option<&str>) -> bool {
    let Some(media_type) = media_type else {
        return false;
    };
    let mime = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    AUDIO_MIME_TYPES.contains(&mime.as_str())
}

fn folder_image(name: &str) -> Option<FolderImage> {
    let (stem, extension) = name.rsplit_once('.')?;
    if !["jpg", "jpeg", "png", "webp"].contains(&extension.to_ascii_lowercase().as_str()) {
        return None;
    }
    let stem = stem.to_ascii_lowercase();
    if stem == "artist" {
        return Some(FolderImage {
            role: "artist",
            priority: 0,
        });
    }
    let priority = match stem.as_str() {
        "cover" => 0,
        "folder" => 1,
        "front" => 2,
        "album" => 3,
        "albumart" => 4,
        _ => return None,
    };
    Some(FolderImage {
        role: "album",
        priority,
    })
}

fn title_from_name(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(stem, _)| stem)
        .filter(|stem| !stem.is_empty())
        .unwrap_or(name)
        .to_owned()
}

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}
