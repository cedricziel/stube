//! Schema `m_photos` (design D18).

use stube_sdk::Migration;

/// The migrations of schema `m_photos`. The tables of photo intelligence belong
/// here too, with the next free numbers (design SA-11).
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "photos",
        sql: include_str!("../migrations/0001_photos.sql"),
    },
    Migration {
        version: 2,
        name: "timeline-cache-revisions",
        sql: include_str!("../migrations/0002_timeline_cache_revisions.sql"),
    },
    Migration {
        version: 3,
        name: "sidecar-pairing-revision",
        sql: include_str!("../migrations/0003_sidecar_pairing_revision.sql"),
    },
    Migration {
        version: 4,
        name: "space-id",
        sql: include_str!("../migrations/0004_space_id.sql"),
    },
    Migration {
        version: 5,
        name: "content-identifier",
        sql: include_str!("../migrations/0005_content_identifier.sql"),
    },
    Migration {
        version: 6,
        name: "motion-lookup",
        sql: include_str!("../migrations/0006_motion_lookup.sql"),
    },
    Migration {
        version: 7,
        name: "identifier-version",
        sql: include_str!("../migrations/0007_identifier_version.sql"),
    },
    Migration {
        version: 8,
        name: "motion-invariants",
        sql: include_str!("../migrations/0008_motion_invariants.sql"),
    },
    Migration {
        version: 9,
        name: "albums",
        sql: include_str!("../migrations/0009_albums.sql"),
    },
    Migration {
        version: 10,
        name: "trashed-by-folder",
        sql: include_str!("../migrations/0010_trashed_by_folder.sql"),
    },
    Migration {
        version: 11,
        name: "album-grants",
        sql: include_str!("../migrations/0011_album_grants.sql"),
    },
    Migration {
        version: 12,
        name: "home-spaces",
        sql: include_str!("../migrations/0012_home_spaces.sql"),
    },
    Migration {
        version: 13,
        name: "left-albums",
        sql: include_str!("../migrations/0013_left_albums.sql"),
    },
    Migration {
        version: 14,
        name: "album-adders",
        sql: include_str!("../migrations/0014_album_adders.sql"),
    },
    Migration {
        version: 15,
        name: "album-visits",
        sql: include_str!("../migrations/0015_album_visits.sql"),
    },
    Migration {
        version: 16,
        name: "place-version",
        sql: include_str!("../migrations/0016_place_version.sql"),
    },
    Migration {
        version: 17,
        name: "phone-backups",
        sql: include_str!("../migrations/0017_phone_backups.sql"),
    },
    Migration {
        version: 18,
        name: "sidecar-supplement",
        sql: include_str!("../migrations/0018_sidecar_supplement.sql"),
    },
    Migration {
        version: 19,
        name: "link-uploads",
        sql: include_str!("../migrations/0019_link_uploads.sql"),
    },
    Migration {
        version: 20,
        name: "file-catch-up",
        sql: include_str!("../migrations/0020_file_catch_up.sql"),
    },
    Migration {
        version: 21,
        name: "photo-reading",
        sql: include_str!("../migrations/0021_photo_reading.sql"),
    },
    Migration {
        version: 22,
        name: "faces",
        sql: include_str!("../migrations/0022_faces.sql"),
    },
    Migration {
        version: 23,
        name: "photo-worker-silence",
        sql: include_str!("../migrations/0023_photo_worker_silence.sql"),
    },
    Migration {
        version: 24,
        name: "mounted-photos",
        sql: include_str!("../migrations/0024_mounted_photos.sql"),
    },
    Migration {
        version: 25,
        name: "waiting-tries",
        sql: include_str!("../migrations/0025_waiting_tries.sql"),
    },
    Migration {
        version: 26,
        name: "face-reading",
        sql: include_str!("../migrations/0026_face_reading.sql"),
    },
    Migration {
        version: 27,
        name: "face-grouping",
        sql: include_str!("../migrations/0027_face_grouping.sql"),
    },
    Migration {
        version: 28,
        name: "face-seeding",
        sql: include_str!("../migrations/0028_face_seeding.sql"),
    },
    Migration {
        version: 29,
        name: "face-suppression-revision",
        sql: include_str!("../migrations/0029_face_suppression_revision.sql"),
    },
    Migration {
        version: 30,
        name: "face-purge",
        sql: include_str!("../migrations/0030_face_purge.sql"),
    },
    Migration {
        version: 31,
        name: "exif-version",
        sql: include_str!("../migrations/0031_exif_version.sql"),
    },
];

#[cfg(test)]
mod tests {
    use sqlx::{AssertSqlSafe, Connection, PgConnection};
    use stube_db::testing::TestDb;
    use uuid::Uuid;

    use crate::test_support::{begin, household, migrate, migrate_to, migrated};

    /// Every table the migrations create; the RLS test writes one row into each.
    const TABLES: [&str; 26] = [
        "m_photos.assets",
        "m_photos.asset_overrides",
        "m_photos.asset_account_state",
        "m_photos.timeline_revisions",
        "m_photos.account_state_revisions",
        "m_photos.derivatives",
        "m_photos.sidecar_files",
        "m_photos.stube_sidecars",
        "m_photos.albums",
        "m_photos.album_items",
        "m_photos.album_grants",
        "m_photos.home_spaces",
        "m_photos.left_albums",
        "m_photos.left_album_photos",
        "m_photos.album_visits",
        "m_photos.phone_backups",
        "m_photos.file_catch_up",
        "m_photos.ml_household_state",
        "m_photos.ml_asset_state",
        "m_photos.ml_face_household_state",
        "m_photos.ml_face_asset_state",
        "m_photos.ml_asset_embeddings",
        "m_photos.ml_persons",
        "m_photos.ml_faces",
        "m_photos.ml_face_rejections",
        "m_photos.ml_face_suppressions",
    ];

    /// Inserts an asset for `file_id`; returns its id or the database error.
    async fn insert_asset(
        tx: &mut stube_sdk::HouseholdTx,
        file_id: Uuid,
    ) -> Result<Uuid, sqlx::Error> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source) VALUES (core.current_household(), $1, $2, 1, 'managed', 'photo', \
             'image/jpeg', 4, 'a.jpg', 'Photos', 'pending', now(), now(), 'mtime')",
        )
        .bind(id)
        .bind(file_id)
        .execute(tx.conn())
        .await
        .map(|_| id)
    }

    /// One row in each of the tables, in `home`'s own transaction.
    async fn fill(db: &stube_db::Db, home: stube_sdk::HouseholdId) {
        let mut tx = begin(db, home).await;
        let asset = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        for statement in [
            "INSERT INTO m_photos.file_catch_up (household_id, run) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.asset_overrides (household_id, asset_id, updated_by) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.asset_account_state (household_id, asset_id, account_id, \
             favourite) VALUES (core.current_household(), $1, $1, true)",
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, \
             blob_hash, width, height, bytes) VALUES (core.current_household(), $1, 'thumb', \
             'webp', 'aa', 16, 16, 100)",
            "INSERT INTO m_photos.sidecar_files (household_id, file_id, content_version, \
             folder_path, stem, full_name) VALUES (core.current_household(), $1, 1, \
             'Photos', 'a', 'a.jpg.xmp')",
            "INSERT INTO m_photos.stube_sidecars (household_id, asset_id, blob_hash, revision) \
             VALUES (core.current_household(), $1, 'bb', 1)",
            "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
             VALUES (core.current_household(), $1, $1, 'a')",
            "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
             VALUES (core.current_household(), $1, $1, $1)",
            "INSERT INTO m_photos.album_grants (household_id, album_id, asset_id) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.home_spaces (household_id, space_id, account_id) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.left_albums (household_id, album_id) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.left_album_photos (household_id, album_id, asset_id) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.phone_backups (household_id, account_id, device_id, \
             observed_ms, completed, done, failed, queued, skipped, unread_shared) \
             VALUES (core.current_household(), $1, $1, 1, false, 1, 2, 3, 4, 5)",
            "INSERT INTO m_photos.album_visits (household_id, account_id, album_id, looked_at) \
             VALUES (core.current_household(), $1, $1, now())",
            "INSERT INTO m_photos.ml_household_state (household_id, library_after) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.ml_asset_state (household_id, asset_id, asset_revision) \
             VALUES (core.current_household(), $1, 1)",
            "INSERT INTO m_photos.ml_face_household_state (household_id, library_after) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.ml_face_asset_state (household_id, asset_id, asset_revision) \
             VALUES (core.current_household(), $1, 1)",
            "INSERT INTO m_photos.ml_asset_embeddings (household_id, asset_id, model_key, \
             asset_revision, embedding) VALUES (core.current_household(), $1, 'm@1', 1, '{1,2}')",
            "INSERT INTO m_photos.ml_persons (household_id, id) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
             model_key, box, landmarks, score, quality, embedding, person_id, assignment) \
             VALUES (core.current_household(), $1, $1, 1, 'm@1', '{0,0,1,1}', \
             array_fill(0.5::real, ARRAY[10]), 1, 1, '{1,0}', $1, 'auto')",
            "INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.ml_face_suppressions \
             (household_id, asset_id, id, box, asset_revision) \
             VALUES (core.current_household(), $1, $1, '{0,0,1,1}', 1)",
        ] {
            sqlx::query(statement)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn photos_tables_enforce_tenant_rls() {
        let test_db = migrated().await;
        let db = test_db.db();
        stube_db::invariants::check_schema(db).await.unwrap();
        let a = household(db, "A").await;
        let b = household(db, "B").await;
        fill(db, a).await;
        fill(db, b).await;

        for me in [a, b] {
            let mut tx = begin(db, me).await;
            for table in TABLES {
                // `table` comes from the constant list above.
                let seen: Vec<Uuid> = sqlx::query_scalar(AssertSqlSafe(format!(
                    "SELECT DISTINCT household_id FROM {table}"
                )))
                .fetch_all(tx.conn())
                .await
                .unwrap();
                assert_eq!(seen, [me.uuid()], "{table}");
            }
            tx.commit().await.unwrap();
        }
    }

    /// A superuser may install pgvector in `core`, where the module's transactions do not look.
    #[tokio::test]
    async fn photos_needs_no_pgvector_on_its_path() {
        let test_db = TestDb::migrated().await.unwrap();
        let mut admin = PgConnection::connect(test_db.admin_url()).await.unwrap();
        sqlx::query("ALTER EXTENSION vector SET SCHEMA core")
            .execute(&mut admin)
            .await
            .unwrap();
        let db = test_db.db();

        migrate(db).await.unwrap();

        let home = household(db, "A").await;
        fill(db, home).await;
    }

    #[tokio::test]
    async fn two_people_can_hold_the_same_photo_in_an_album() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let asset = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        let album = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.albums (household_id, id, owner_account, title) \
             VALUES (core.current_household(), $1, $1, 'a')",
        )
        .bind(album)
        .execute(tx.conn())
        .await
        .unwrap();
        for adder in [album, Uuid::now_v7()] {
            sqlx::query(
                "INSERT INTO m_photos.album_items (household_id, album_id, asset_id, added_by) \
                 VALUES (core.current_household(), $1, $2, $3)",
            )
            .bind(album)
            .bind(asset)
            .bind(adder)
            .execute(tx.conn())
            .await
            .unwrap();
        }
    }

    /// Writes what the photo worker's reading leaves for `asset`, with a person of its own.
    async fn insert_reading(
        tx: &mut stube_sdk::HouseholdTx,
        asset: Uuid,
    ) -> Result<(), sqlx::Error> {
        for statement in [
            "INSERT INTO m_photos.ml_asset_state (household_id, asset_id, asset_revision) \
             VALUES (core.current_household(), $1, 1)",
            "INSERT INTO m_photos.ml_face_asset_state (household_id, asset_id, asset_revision) \
             VALUES (core.current_household(), $1, 1)",
            "INSERT INTO m_photos.ml_asset_embeddings (household_id, asset_id, model_key, \
             asset_revision, embedding) VALUES (core.current_household(), $1, 'm@1', 1, '{1,2}')",
            "INSERT INTO m_photos.ml_persons (household_id, id) \
             VALUES (core.current_household(), $1)",
            "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
             model_key, box, landmarks, score, quality, embedding, person_id, assignment) \
             VALUES (core.current_household(), $1, $1, 1, 'm@1', '{0,0,1,1}', \
             array_fill(0.5::real, ARRAY[10]), 1, 1, '{1,0}', $1, 'auto')",
            "INSERT INTO m_photos.ml_face_rejections (household_id, face_id, person_id) \
             VALUES (core.current_household(), $1, $1)",
            "INSERT INTO m_photos.ml_face_suppressions \
             (household_id, asset_id, id, box, asset_revision) \
             VALUES (core.current_household(), $1, $1, '{0,0,1,1}', 1)",
        ] {
            sqlx::query(statement)
                .bind(asset)
                .execute(tx.conn())
                .await?;
        }
        Ok(())
    }

    #[tokio::test]
    async fn a_deleted_photo_takes_all_that_was_read_along() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let deleted = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        let kept = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        for asset in [deleted, kept] {
            insert_reading(&mut tx, asset).await.unwrap();
        }

        sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
            .bind(deleted)
            .execute(tx.conn())
            .await
            .unwrap();

        for (table, column) in [
            ("ml_asset_state", "asset_id"),
            ("ml_face_asset_state", "asset_id"),
            ("ml_asset_embeddings", "asset_id"),
            ("ml_faces", "asset_id"),
            ("ml_face_rejections", "face_id"),
            ("ml_face_suppressions", "asset_id"),
        ] {
            let left: Vec<Uuid> = sqlx::query_scalar(AssertSqlSafe(format!(
                "SELECT {column} FROM m_photos.{table}"
            )))
            .fetch_all(tx.conn())
            .await
            .unwrap();
            assert_eq!(left, [kept], "{table}");
        }
        let people: i64 = sqlx::query_scalar("SELECT count(*) FROM m_photos.ml_persons")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(people, 2, "a name outlives its photos");
    }

    #[tokio::test]
    async fn a_person_cannot_go_while_a_face_names_them() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        fill(db, home).await;
        let mut tx = begin(db, home).await;

        let error = sqlx::query("DELETE FROM m_photos.ml_persons")
            .execute(tx.conn())
            .await
            .unwrap_err();

        let constraint = error
            .as_database_error()
            .and_then(|e| e.constraint())
            .unwrap_or_default();
        assert_eq!(constraint, "ml_faces_person_fk");
    }

    #[tokio::test]
    async fn a_face_is_assigned_only_with_a_person() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        fill(db, home).await;
        for statement in [
            "UPDATE m_photos.ml_faces SET person_id = NULL",
            "UPDATE m_photos.ml_faces SET assignment = 'pending'",
        ] {
            let mut tx = begin(db, home).await;
            let error = sqlx::query(statement).execute(tx.conn()).await.unwrap_err();
            let constraint = error
                .as_database_error()
                .and_then(|e| e.constraint())
                .unwrap_or_default();
            assert_eq!(constraint, "ml_faces_assigned", "{statement}");
        }
    }

    #[tokio::test]
    async fn a_face_cannot_name_another_households_person() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (a, b) = (household(db, "A").await, household(db, "B").await);
        fill(db, a).await;
        fill(db, b).await;
        let mut tx = begin(db, a).await;
        let theirs: Uuid = sqlx::query_scalar("SELECT id FROM m_photos.ml_persons")
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db, b).await;

        let error = sqlx::query("UPDATE m_photos.ml_faces SET person_id = $1")
            .bind(theirs)
            .execute(tx.conn())
            .await
            .unwrap_err();

        let constraint = error
            .as_database_error()
            .and_then(|e| e.constraint())
            .unwrap_or_default();
        assert_eq!(constraint, "ml_faces_person_fk");
    }

    /// The update meets a household whose photos were already read for the search.
    #[tokio::test]
    async fn faces_get_their_own_state_beside_what_was_read_before() {
        let test_db = TestDb::migrated().await.unwrap();
        let db = test_db.db();
        migrate_to(db, 25).await.unwrap();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let asset = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        for statement in [
            "INSERT INTO m_photos.ml_household_state (household_id, semantic_on, library_after) \
             VALUES (core.current_household(), true, $1)",
            "INSERT INTO m_photos.ml_asset_state (household_id, asset_id, asset_revision, \
             clip_needed, clip_failures) VALUES (core.current_household(), $1, 7, false, 5)",
        ] {
            sqlx::query(statement)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        migrate(db).await.unwrap();

        let mut tx = begin(db, home).await;
        let read: (bool, Uuid, i64, bool, i16) = sqlx::query_as(
            "SELECT is_on, library_after, asset_revision, needed, failures \
             FROM m_photos.ml_household_state JOIN m_photos.ml_asset_state USING (household_id)",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(read, (true, asset, 7, false, 5));
        let faces: i64 = sqlx::query_scalar(
            "SELECT (SELECT count(*) FROM m_photos.ml_face_household_state) \
                  + (SELECT count(*) FROM m_photos.ml_face_asset_state)",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(faces, 0, "nobody has asked for faces");
    }

    #[tokio::test]
    async fn a_photo_that_does_not_exist_gets_no_vector_and_no_face() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (a, b) = (household(db, "A").await, household(db, "B").await);
        let mut tx = begin(db, a).await;
        let foreign = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        tx.commit().await.unwrap();

        for asset in [Uuid::now_v7(), foreign] {
            for statement in [
                "INSERT INTO m_photos.ml_asset_embeddings (household_id, asset_id, model_key, \
                 asset_revision, embedding) \
                 VALUES (core.current_household(), $1, 'm@1', 1, '{1,2}')",
                "INSERT INTO m_photos.ml_asset_state (household_id, asset_id, asset_revision) \
                 VALUES (core.current_household(), $1, 1)",
                "INSERT INTO m_photos.ml_face_asset_state (household_id, asset_id, asset_revision) \
                 VALUES (core.current_household(), $1, 1)",
                "INSERT INTO m_photos.ml_faces (household_id, id, asset_id, asset_revision, \
                 model_key, box, landmarks, score, quality, embedding, assignment) \
                 VALUES (core.current_household(), $1, $1, 1, 'm@1', '{0,0,1,1}', \
                 array_fill(0.5::real, ARRAY[10]), 1, 1, '{1,0}', 'pending')",
                "INSERT INTO m_photos.ml_face_suppressions \
             (household_id, asset_id, id, box, asset_revision) \
                 VALUES (core.current_household(), $1, $1, '{0,0,1,1}', 1)",
            ] {
                let mut tx = begin(db, b).await;
                let error = sqlx::query(statement)
                    .bind(asset)
                    .execute(tx.conn())
                    .await
                    .unwrap_err();
                let kind = error
                    .as_database_error()
                    .map(sqlx::error::DatabaseError::kind);
                assert!(
                    matches!(kind, Some(sqlx::error::ErrorKind::ForeignKeyViolation)),
                    "{error}"
                );
            }
        }
    }

    #[tokio::test]
    async fn asset_unique_per_file() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let file = Uuid::now_v7();
        insert_asset(&mut tx, file).await.unwrap();

        let error = insert_asset(&mut tx, file).await.unwrap_err();

        let constraint = error
            .as_database_error()
            .and_then(|e| e.constraint())
            .unwrap_or_default();
        assert!(constraint.contains("file_id"), "{constraint}");
    }

    #[tokio::test]
    async fn content_identifier_holds_one_to_sixty_four_characters() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        for (identifier, accepted) in [
            ("a", true),
            ("a".repeat(64).as_str(), true),
            ("", false),
            ("a".repeat(65).as_str(), false),
        ] {
            let mut tx = begin(db, home).await;
            let asset = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
            let result =
                sqlx::query("UPDATE m_photos.assets SET content_identifier = $2 WHERE id = $1")
                    .bind(asset)
                    .bind(identifier)
                    .execute(tx.conn())
                    .await;
            assert_eq!(result.is_ok(), accepted, "{}", identifier.len());
        }
    }

    #[tokio::test]
    async fn identifier_version_starts_unread() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let asset = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();

        let unread: Option<i64> =
            sqlx::query_scalar("SELECT identifier_version FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(unread, None);

        let read: i64 = sqlx::query_scalar(
            "UPDATE m_photos.assets SET identifier_version = 3 WHERE id = $1 \
             RETURNING identifier_version",
        )
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(read, 3);
    }

    #[tokio::test]
    async fn motion_partner_lookup_has_one_unique_index() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;

        let definitions: Vec<String> = sqlx::query_scalar(
            "SELECT indexdef FROM pg_indexes WHERE schemaname = 'm_photos' \
             AND indexname IN ('assets_motion_of', 'assets_motion_of_unique')",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();

        assert_eq!(definitions.len(), 1, "{definitions:?}");
        let definition = &definitions[0];
        assert!(
            definition.contains("assets_motion_of_unique"),
            "{definition}"
        );
        assert!(definition.contains("UNIQUE"), "{definition}");
        assert!(
            definition.contains("(household_id, motion_of)"),
            "{definition}"
        );
        assert!(definition.contains("motion_of IS NOT NULL"), "{definition}");
    }

    /// Inserts a video whose `motion_of` is `still`.
    async fn insert_clip(
        tx: &mut stube_sdk::HouseholdTx,
        still: Uuid,
    ) -> Result<Uuid, sqlx::Error> {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_photos.assets (household_id, id, file_id, content_version, origin, \
             kind, media_type, size, file_name, folder_path, state, taken_local, taken_at, \
             taken_source, motion_of) VALUES (core.current_household(), $1, $2, 1, 'managed', \
             'video', 'video/quicktime', 4, 'a.mov', 'Photos', 'ready', now(), now(), 'mtime', $3)",
        )
        .bind(id)
        .bind(Uuid::now_v7())
        .bind(still)
        .execute(tx.conn())
        .await
        .map(|_| id)
    }

    #[tokio::test]
    async fn motion_of_is_unique_per_still() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let still = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        insert_clip(&mut tx, still).await.unwrap();

        let error = insert_clip(&mut tx, still).await.unwrap_err();

        let constraint = error
            .as_database_error()
            .and_then(|e| e.constraint())
            .unwrap_or_default();
        assert_eq!(constraint, "assets_motion_of_unique");
    }

    #[tokio::test]
    async fn deleting_the_still_clears_motion_of() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "A").await;
        let mut tx = begin(db, home).await;
        let still = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        let clip = insert_clip(&mut tx, still).await.unwrap();

        sqlx::query("DELETE FROM m_photos.assets WHERE id = $1")
            .bind(still)
            .execute(tx.conn())
            .await
            .unwrap();

        let (motion_of, household_id): (Option<Uuid>, Uuid) =
            sqlx::query_as("SELECT motion_of, household_id FROM m_photos.assets WHERE id = $1")
                .bind(clip)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(motion_of, None, "the clip's pairing ends with the still");
        assert_eq!(household_id, home.uuid(), "only motion_of is cleared");
    }

    #[tokio::test]
    async fn motion_of_cannot_name_another_households_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (a, b) = (household(db, "A").await, household(db, "B").await);
        let mut tx = begin(db, a).await;
        let still = insert_asset(&mut tx, Uuid::now_v7()).await.unwrap();
        tx.commit().await.unwrap();
        let mut tx = begin(db, b).await;

        let error = insert_clip(&mut tx, still).await.unwrap_err();

        let constraint = error
            .as_database_error()
            .and_then(|e| e.constraint())
            .unwrap_or_default();
        assert_eq!(constraint, "assets_motion_of_fk");
    }
}
