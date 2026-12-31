//! The default purge over the real schemas of every shipped module (core-foundation
//! design D14): triggers, cascades and references a test module would not have.

#![cfg(all(feature = "files", feature = "music", feature = "photos"))]
#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_sdk::db::sqlx;
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource as _};
use stube_sdk::{HouseholdId, Module};

/// One row in every table of Files.
const FILES: &str = "
INSERT INTO spaces (household_id, id, kind, name, name_key, root_id, account_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000001',
        'home', '', '', '00000000-0000-7000-8000-000000000002',
        '00000000-0000-7000-8000-000000000005');
INSERT INTO nodes (household_id, id, kind, space_id, parent_id, name, name_key, origin, blob_hash)
SELECT current_setting('stube.household_id')::uuid, id::uuid, kind,
       '00000000-0000-7000-8000-000000000001', parent::uuid, name, name, 'managed', hash
FROM (VALUES
  ('00000000-0000-7000-8000-000000000002', 'folder', NULL, 'root', NULL::bytea),
  ('00000000-0000-7000-8000-000000000003', 'file', '00000000-0000-7000-8000-000000000002',
   'a.jpg', decode(repeat('ab', 32), 'hex'))
) AS n (id, kind, parent, name, hash);
INSERT INTO sync_reports (household_id, folder_id, account_id, state)
SELECT household_id, root_id, account_id, 'pending' FROM spaces WHERE kind = 'home';
INSERT INTO sync_pairings (household_id, folder_id, account_id, pairing_id, label)
SELECT household_id, root_id, account_id, '00000000-0000-7000-8000-000000000008', 'work'
FROM spaces WHERE kind = 'home';
INSERT INTO notebooks (household_id, folder_id, created_by)
SELECT household_id, root_id, account_id FROM spaces WHERE kind = 'home';
INSERT INTO paperwork (household_id, node_id, supplier, document_date, amount_minor, currency)
SELECT household_id, id, 'Stadtwerke', '2026-11-03', 8420, 'EUR' FROM nodes WHERE kind = 'file';
INSERT INTO note_marks (household_id, note_id, kind, key, text)
SELECT household_id, id, 'link', 'plan', 'Plan' FROM nodes WHERE kind = 'file';
INSERT INTO note_index (household_id, note_id, content_version, rules)
SELECT household_id, id, 1, 1 FROM nodes WHERE kind = 'file';
UPDATE nodes SET content_version = 2 WHERE kind = 'file';
INSERT INTO previous_versions (household_id, file_id, account_id, content_version, size, media_type, blob_hash)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000003',
        '00000000-0000-7000-8000-000000000005', 1, 42, 'image/jpeg', decode(repeat('cd', 32), 'hex'));
INSERT INTO note_versions (household_id, id, file_id, space_id, content_version, saved_at, size,
                           blob_hash)
SELECT household_id, '00000000-0000-7000-8000-000000000009', id, space_id, 1, now(), 42,
       decode(repeat('cd', 32), 'hex')
FROM nodes WHERE id = '00000000-0000-7000-8000-000000000003';
INSERT INTO mounts (household_id, id, config_id, folder_id, state, created_by)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000004',
        'nas', '00000000-0000-7000-8000-000000000002', 'ready',
        '00000000-0000-7000-8000-000000000005');
INSERT INTO missing_nodes (household_id, id, mount_id, kind, parent_id, ext_path, size, version,
                           content_version, created_at)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-00000000000a',
        '00000000-0000-7000-8000-000000000004', 'file', '00000000-0000-7000-8000-000000000002',
        'a.jpg', 1, 1, 1, now());
INSERT INTO dav_props (household_id, node_id, namespace, name, value)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000003',
        'ns', 'colour', 'red');
INSERT INTO dav_locks (household_id, token, node_id, depth_infinity, account_id, expires_at)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000006',
        '00000000-0000-7000-8000-000000000003', false,
        '00000000-0000-7000-8000-000000000005', now());
INSERT INTO copy_nodes (household_id, target_root, source_id, target_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000002',
        '00000000-0000-7000-8000-000000000003', '00000000-0000-7000-8000-000000000003');
INSERT INTO link_budgets (household_id, link_id)
VALUES (current_setting('stube.household_id')::uuid,
        'stube:core:link:00000000-0000-7000-8000-000000000007');
INSERT INTO link_uploads (household_id, link_id, id, folder_id, lease_until)
VALUES (current_setting('stube.household_id')::uuid,
        'stube:core:link:00000000-0000-7000-8000-000000000007',
        '00000000-0000-7000-8000-000000000008', '00000000-0000-7000-8000-000000000002', now());
INSERT INTO content_text (household_id, blob_hash, status, extractor_version, text)
VALUES (current_setting('stube.household_id')::uuid, decode(repeat('ab', 32), 'hex'), 'text', 1,
        'Zaunpfosten');
INSERT INTO scan_text (household_id, blob_hash, status, reader_version, step, text)
VALUES (current_setting('stube.household_id')::uuid, decode(repeat('ab', 32), 'hex'), 'read', 1, 1,
        'Zaunpfosten');
";

/// One row in every table of Photos: a still with its motion clip, in an album. The
/// revision tables fill through their triggers.
const PHOTOS: &str = "
INSERT INTO assets (household_id, id, file_id, content_version, origin, kind, media_type, size,
                    file_name, folder_path, state, taken_local, taken_at, taken_source, motion_of)
SELECT current_setting('stube.household_id')::uuid, id::uuid, id::uuid, 1, 'managed', kind,
       'image/jpeg', 1, 'a', '/', 'ready', now(), now(), 'exif', motion_of::uuid
FROM (VALUES
  ('00000000-0000-7000-8000-000000000011', 'photo', NULL),
  ('00000000-0000-7000-8000-000000000012', 'video', '00000000-0000-7000-8000-000000000011')
) AS a (id, kind, motion_of);
INSERT INTO asset_overrides (household_id, asset_id, updated_by)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        '00000000-0000-7000-8000-000000000005');
INSERT INTO asset_account_state (household_id, asset_id, account_id, favourite)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        '00000000-0000-7000-8000-000000000005', true);
INSERT INTO derivatives (household_id, asset_id, variant, format, blob_hash, width, height, bytes)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        'thumb', 'webp', 'hash', 1, 1, 1);
INSERT INTO sidecar_files (household_id, file_id, content_version, folder_path, stem, full_name)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000013',
        1, '/', 'a', 'a.xmp');
INSERT INTO stube_sidecars (household_id, asset_id, blob_hash, revision)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        'hash', 1);
INSERT INTO albums (household_id, id, owner_account, title, cover_asset_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000014',
        '00000000-0000-7000-8000-000000000005', 'Holiday',
        '00000000-0000-7000-8000-000000000011');
INSERT INTO album_items (household_id, album_id, asset_id, added_by)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000014',
        '00000000-0000-7000-8000-000000000011', '00000000-0000-7000-8000-000000000005');
INSERT INTO album_grants (household_id, album_id, asset_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000014',
        '00000000-0000-7000-8000-000000000011');
INSERT INTO home_spaces (household_id, space_id, account_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000001',
        '00000000-0000-7000-8000-000000000005');
INSERT INTO album_visits (household_id, account_id, album_id, looked_at)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000005',
        '00000000-0000-7000-8000-000000000014', now());
INSERT INTO phone_backups (household_id, account_id, device_id, observed_ms, completed,
                           done, failed, queued, skipped, unread_shared)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000005',
        '00000000-0000-7000-8000-000000000015', 1000, false, 1, 0, 1, 0, 0);
INSERT INTO file_catch_up (household_id, run)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000016');
INSERT INTO left_albums (household_id, album_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000014');
INSERT INTO left_album_photos (household_id, album_id, asset_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000014',
        '00000000-0000-7000-8000-000000000011');
INSERT INTO ml_household_state (household_id) VALUES (current_setting('stube.household_id')::uuid);
INSERT INTO ml_asset_state (household_id, asset_id, asset_revision)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011', 1);
INSERT INTO ml_face_household_state (household_id) VALUES (current_setting('stube.household_id')::uuid);
INSERT INTO ml_face_asset_state (household_id, asset_id, asset_revision)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011', 1);
INSERT INTO ml_asset_embeddings (household_id, asset_id, model_key, asset_revision, embedding)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        'model@1', 1, '{1,2}');
INSERT INTO ml_persons (household_id, id, name)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000016', 'Anna');
INSERT INTO ml_faces (household_id, id, asset_id, asset_revision, model_key, box, landmarks, score,
                      quality, embedding, person_id, assignment)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000017',
        '00000000-0000-7000-8000-000000000011', 1, 'model@1', '{0,0,1,1}',
        array_fill(0.5::real, ARRAY[10]), 1, 1, '{1,0}', '00000000-0000-7000-8000-000000000016',
        'auto');
INSERT INTO ml_face_rejections (household_id, face_id, person_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000017',
        '00000000-0000-7000-8000-000000000016');
INSERT INTO ml_face_suppressions (household_id, asset_id, id, box)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000011',
        '00000000-0000-7000-8000-000000000018', '{0,0,1,1}');
";

/// One row in every table of Music.
const MUSIC: &str = "
INSERT INTO artists (household_id, id, name, sort_name, name_key)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000021',
        'Band', 'Band', 'band');
INSERT INTO artwork (household_id, id, content_hash, origin, origin_file_id, mime, width, height)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000022',
        'hash', 'folder', '00000000-0000-7000-8000-000000000023', 'image/jpeg', 1, 1);
INSERT INTO albums (household_id, id, album_key, title, sort_title, title_key, folder_path,
                    artwork_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000024',
        'key', 'Album', 'Album', 'album', '/', '00000000-0000-7000-8000-000000000022');
INSERT INTO album_artists (household_id, album_id, position, artist_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000024',
        0, '00000000-0000-7000-8000-000000000021');
INSERT INTO tracks (household_id, id, file_id, file_version, space_id, folder_id, size, mime,
                    folder_path, file_name, state, title, sort_title, title_key, album_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000025',
        '00000000-0000-7000-8000-000000000026', 1, '00000000-0000-7000-8000-000000000001',
        '00000000-0000-7000-8000-000000000002', 1, 'audio/flac', '/', 'a.flac', 'indexed',
        'Song', 'Song', 'song', '00000000-0000-7000-8000-000000000024');
INSERT INTO track_artists (household_id, track_id, role, position, artist_id, credited_name)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000025',
        'artist', 0, '00000000-0000-7000-8000-000000000021', 'Band');
INSERT INTO folder_images (household_id, file_id, file_version, space_id, folder_id, folder_path,
                           role, priority, size)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000023', 1,
        '00000000-0000-7000-8000-000000000001', '00000000-0000-7000-8000-000000000002', '/',
        'album', 0, 1);
INSERT INTO album_covers (household_id, album_id, file_id, artwork_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000024',
        '00000000-0000-7000-8000-000000000023', '00000000-0000-7000-8000-000000000022');
INSERT INTO playlists (household_id, id, owner_account_id, name)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000027',
        '00000000-0000-7000-8000-000000000005', 'Mix');
INSERT INTO playlist_entries (household_id, playlist_id, entry_id, position, track_id)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000027',
        '00000000-0000-7000-8000-000000000028', 0, '00000000-0000-7000-8000-000000000025');
INSERT INTO annotations (household_id, account_id, object_type, object_id, rating)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000005',
        'track', '00000000-0000-7000-8000-000000000025', 5);
INSERT INTO plays (household_id, id, account_id, track_id, played_at, meta)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000029',
        '00000000-0000-7000-8000-000000000005', '00000000-0000-7000-8000-000000000025', now(),
        '{}');
INSERT INTO file_catch_up (household_id, run)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-00000000002a');
INSERT INTO play_queues (household_id, account_id, track_ids)
VALUES (current_setting('stube.household_id')::uuid, '00000000-0000-7000-8000-000000000005',
        ARRAY['00000000-0000-7000-8000-000000000025'::uuid]);
";

async fn begin(db: &stube_db::Db, module: &str, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), module)
        .unwrap()
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap()
}

/// The household's row count in each household table of `module`.
async fn rows(db: &stube_db::Db, module: &str, household: HouseholdId) -> Vec<(String, i64)> {
    let mut tx = begin(db, module, household).await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.columns \
         WHERE table_schema = $1 AND column_name = 'household_id' ORDER BY 1",
    )
    .bind(format!("m_{module}"))
    .fetch_all(tx.conn())
    .await
    .unwrap();
    let mut counts = Vec::new();
    for table in tables {
        let count = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE household_id = $1"
        )))
        .bind(household)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        counts.push((table, count));
    }
    tx.rollback().await.unwrap();
    counts
}

#[tokio::test]
async fn default_purge_empties_every_shipped_module_for_one_household() {
    // The modules the server binary ships.
    let modules: [(Box<dyn Module>, &str); 3] = [
        (Box::new(stube_files::Files::default()), FILES),
        (Box::new(stube_music::Music::default()), MUSIC),
        (Box::new(stube_photos::Photos::default()), PHOTOS),
    ];
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    let mut sources = vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        stube_gateway::migrations(),
        stube_jobs::migrations(),
        // Installs `btree_gin`, which Music indexes with.
        stube_search::migrations(),
        stube_notify::migrations(),
    ];
    sources.extend(
        modules
            .iter()
            .map(|(module, _)| MigrationSource::module(module.manifest().id, module.migrations())),
    );
    migrate(&db, &sources).await.unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;

    for (module, seed) in &modules {
        let module = module.manifest().id;
        for household in [a, b] {
            let mut tx = begin(&db, module, household).await;
            sqlx::raw_sql(*seed).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        }
        let before = rows(&db, module, b).await;
        let unseeded: Vec<_> = before.iter().filter(|(_, count)| *count == 0).collect();
        assert!(
            unseeded.is_empty(),
            "seed these tables of {module}: {unseeded:?}"
        );

        let mut tx = begin(&db, module, a).await;
        stube::module_purge::purge_data(&mut tx, module, None)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let left: Vec<_> = rows(&db, module, a)
            .await
            .into_iter()
            .filter(|(_, count)| *count != 0)
            .collect();
        assert_eq!(left, [], "{module} keeps rows of the purged household");
        assert_eq!(
            rows(&db, module, b).await,
            before,
            "{module} lost rows of the other household"
        );
    }
}

/// A list with one item, and a rule of another module that watches the item.
const RECORDS: &str = "
INSERT INTO core.record_collections (household_id, module, id, owner_id, title)
VALUES (current_setting('stube.household_id')::uuid, 'MODULE',
        '00000000-0000-7000-8000-000000000031', '00000000-0000-7000-8000-000000000005', 'Pantry');
INSERT INTO core.record_fields (household_id, module, collection_id, id, name, kind, ordinal)
SELECT current_setting('stube.household_id')::uuid, 'MODULE',
       '00000000-0000-7000-8000-000000000031', id::uuid, name, 'decimal', ordinal
FROM (VALUES ('00000000-0000-7000-8000-000000000032', 'Stock', 0),
             ('00000000-0000-7000-8000-000000000033', 'Minimum', 1)) AS f (id, name, ordinal);
INSERT INTO core.record_rows (household_id, module, collection_id, id, cells)
VALUES (current_setting('stube.household_id')::uuid, 'MODULE',
        '00000000-0000-7000-8000-000000000031', '00000000-0000-7000-8000-000000000034', '{}');
INSERT INTO core.record_comparisons (household_id, binding_id, generation, module, collection_id,
                                     row_id, stock_field_id, minimum_field_id, creator_id)
VALUES (current_setting('stube.household_id')::uuid, gen_random_uuid(), 1, 'MODULE',
        '00000000-0000-7000-8000-000000000031', '00000000-0000-7000-8000-000000000034',
        '00000000-0000-7000-8000-000000000032', '00000000-0000-7000-8000-000000000033',
        '00000000-0000-7000-8000-000000000005');
INSERT INTO core.record_executions (household_id, execution_key, binding_id, rule, generation,
                                    module, row_id, revision, action, event_id, approval_id, job_id)
VALUES (current_setting('stube.household_id')::uuid, gen_random_uuid(), gen_random_uuid(),
        gen_random_uuid()::text, 1, 'MODULE', '00000000-0000-7000-8000-000000000034', 1, 'add',
        gen_random_uuid(), gen_random_uuid(), gen_random_uuid());
";

/// How many collections, fields, rows and executions `module` has, and rules with a source.
async fn records(db: &stube_db::Db, module: &str, household: HouseholdId) -> Vec<i64> {
    let mut tx = begin(db, module, household).await;
    let counts = sqlx::query_scalar(
        "SELECT ARRAY[
           (SELECT count(*) FROM core.record_collections WHERE module = $1),
           (SELECT count(*) FROM core.record_fields WHERE module = $1),
           (SELECT count(*) FROM core.record_rows WHERE module = $1),
           (SELECT count(*) FROM core.record_executions WHERE module = $1),
           (SELECT count(*) FROM core.record_comparisons WHERE module = $1 AND row_id IS NOT NULL)]",
    )
    .bind(module)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    counts
}

#[tokio::test]
async fn purge_deletes_the_records_of_one_module_for_one_household() {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    let sources = [
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_authz::migrations(),
        stube_gateway::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_notify::migrations(),
    ];
    migrate(&db, &sources).await.unwrap();
    let households = Households::new(db.clone());
    let a = households.create("A").await.unwrap().id;
    let b = households.create("B").await.unwrap().id;
    for household in [a, b] {
        for module in ["tables", "shelf"] {
            let mut tx = begin(&db, module, household).await;
            let seed = RECORDS.replace("MODULE", module);
            sqlx::raw_sql(sqlx::AssertSqlSafe(seed))
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    }
    let full = [1, 2, 1, 1, 1];
    assert_eq!(records(&db, "tables", a).await, full);

    let mut tx = begin(&db, "tables", a).await;
    stube::module_purge::purge_data(&mut tx, "tables", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(records(&db, "tables", a).await, [0; 5]);
    assert_eq!(records(&db, "shelf", a).await, full, "another module");
    assert_eq!(records(&db, "tables", b).await, full, "another household");
}
