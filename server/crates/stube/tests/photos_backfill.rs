//! Existing Files rows become visible in Photos through ordinary server startup.
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
#[expect(dead_code, reason = "helpers the other test binaries use")]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use sha2::Digest as _;
use stube::config::Sources;
use stube::server;
use stube_authz::engine::Engine;
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::testing::TestDb;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx::{self, Connection as _};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{AccountId, CORE_ID, HouseholdId, Module, Principal};
use stube_testkit::media::{Movie, TiffValue, jpeg_with_exif, movie, tag, tiff};
use tempfile::TempDir;
use uuid::Uuid;

use inprocess::{serve, wait_ready};
use net::closed_port;

#[tokio::test(flavor = "multi_thread")]
#[expect(
    clippy::too_many_lines,
    reason = "the fixture demonstrates persisted pre-start state through the public startup path"
)]
async fn startup_backfill_exposes_existing_managed_file_in_photos_timeline() {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = BTreeMap::from([
        ("STUBE_DATABASE__URL".to_owned(), test_db.url().to_owned()),
        ("STUBE_SERVER__LISTEN".to_owned(), addr.clone()),
        (
            "STUBE_OBSERVABILITY__ADMIN_ENABLED".to_owned(),
            "false".to_owned(),
        ),
        (
            "STUBE_MODULES__FILES__ENABLED".to_owned(),
            "true".to_owned(),
        ),
        (
            "STUBE_MODULES__PHOTOS__ENABLED".to_owned(),
            "true".to_owned(),
        ),
    ]);
    env.insert(
        "STUBE_SERVER__DATA_DIR".to_owned(),
        dir.path().join("data").display().to_string(),
    );
    env.extend(photos_tools::startup_env());
    let sources = Sources {
        config_arg: None,
        env,
        cwd: dir.path().to_path_buf(),
    };
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(stube_files::Files),
        Box::new(stube_photos::Photos::default()),
    ];
    let loaded = server::load(&sources, modules).unwrap();

    // Seed a database that already contains the enabled household and file before the
    // production server performs its normal startup subscription pass.
    let mut migrations = vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_web::migrations(),
        stube_authz::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_gateway::migrations(),
        stube_blobs::migrations(),
        stube_mcp::migrations(),
    ];
    migrations.extend(loaded.module_migrations().unwrap());
    migrate(db, &migrations).await.unwrap();

    let household = Households::new(db.clone())
        .create("Existing Photos household")
        .await
        .unwrap()
        .id;
    let account = AccountId::new();
    let space = Uuid::now_v7();
    let root = Uuid::now_v7();
    let file = Uuid::now_v7();
    let mut admin = sqlx::PgConnection::connect(test_db.admin_url())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Timeline member', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'owner', now())",
    )
    .bind(household)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled, updated_by) \
         VALUES ($1, 'files', true, $2), ($1, 'photos', true, $2)",
    )
    .bind(household)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.spaces \
         (household_id, id, kind, account_id, name, name_key, root_id, created_by) \
         VALUES ($1, $2, 'home', $3, '', '', $4, $3)",
    )
    .bind(household)
    .bind(space)
    .bind(account.uuid())
    .bind(root)
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes \
         (household_id, id, kind, space_id, name, name_key, origin, created_by) \
         VALUES ($1, $2, 'folder', $3, 'Home', 'home', 'managed', $4)",
    )
    .bind(household)
    .bind(root)
    .bind(space)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes \
         (household_id, id, kind, space_id, parent_id, name, name_key, origin, blob_hash, \
          size, media_type, version, content_version, created_by, modified_at) \
         VALUES ($1, $2, 'file', $3, $4, 'existing.jpg', 'existing.jpg', 'managed', $5, \
          128, 'image/jpeg', 7, 7, $6, '2026-01-15T12:00:00Z')",
    )
    .bind(household)
    .bind(file)
    .bind(space)
    .bind(root)
    .bind([7_u8; 32].as_slice())
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    let indexed_before_start: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
    )
    .bind(household)
    .bind(file)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(indexed_before_start, 0);
    admin.close().await.unwrap();

    let running = serve(loaded, axum::Router::new());
    wait_ready(&addr).await;

    let principal = member_principal(account, household);
    let authz = photos_authz();
    let photos_tx = ModuleTxSource::new(db.clone(), "photos").unwrap();
    let file_view = TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("files/file", file),
        "viewer",
        SubjectRef::new("core/account", account.uuid()),
    ));
    let mut tx = photos_tx
        .begin(&TxScope::for_job(household, "photos.startup-test"))
        .await
        .unwrap();
    authz
        .write(&mut tx, &principal, &[file_view], &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let mut tx = photos_tx
                .begin(&TxScope::for_job(household, "photos.startup-test"))
                .await
                .unwrap();
            let indexed: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM m_photos.assets \
                 WHERE household_id = $1 AND file_id = $2)",
            )
            .bind(household)
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if indexed {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("startup snapshot backfill did not index the existing file");

    let mut tx = photos_tx
        .begin(&TxScope::for_job(household, "photos.startup-test"))
        .await
        .unwrap();
    let indexed: (String, String, i64) = sqlx::query_as(
        "SELECT origin, state, content_version FROM m_photos.assets \
         WHERE household_id = $1 AND file_id = $2",
    )
    .bind(household)
    .bind(file)
    .fetch_one(tx.conn())
    .await
    .unwrap();
    assert_eq!(indexed, ("managed".to_owned(), "pending".to_owned(), 7));
    let buckets = stube_photos::timeline::bucket_list(
        &mut tx,
        &authz,
        &principal,
        stube_photos::timeline::TimelineView::Timeline,
        None,
        100,
    )
    .await
    .unwrap();
    assert_eq!(buckets.buckets.len(), 1);
    assert_eq!(buckets.buckets[0].key, "2026-01");
    assert_eq!(buckets.buckets[0].count, 1);
    tx.commit().await.unwrap();

    running.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
#[expect(
    clippy::too_many_lines,
    reason = "the fixture demonstrates upgrade recovery through ordinary server startup"
)]
async fn startup_recovery_extracts_existing_pending_photo_and_video_without_reupload() {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db();
    let dir = TempDir::new().unwrap();
    let addr = format!("127.0.0.1:{}", closed_port());
    let mut env = BTreeMap::from([
        ("STUBE_DATABASE__URL".to_owned(), test_db.url().to_owned()),
        ("STUBE_SERVER__LISTEN".to_owned(), addr.clone()),
        (
            "STUBE_OBSERVABILITY__ADMIN_ENABLED".to_owned(),
            "false".to_owned(),
        ),
        (
            "STUBE_MODULES__FILES__ENABLED".to_owned(),
            "true".to_owned(),
        ),
        (
            "STUBE_MODULES__PHOTOS__ENABLED".to_owned(),
            "true".to_owned(),
        ),
    ]);
    env.insert(
        "STUBE_SERVER__DATA_DIR".to_owned(),
        dir.path().join("data").display().to_string(),
    );
    env.extend(photos_tools::startup_env());
    let sources = Sources {
        config_arg: None,
        env,
        cwd: dir.path().to_path_buf(),
    };
    let modules: Vec<Box<dyn Module>> = vec![
        Box::new(stube_files::Files),
        Box::new(stube_photos::Photos::default()),
    ];
    let loaded = server::load(&sources, modules).unwrap();
    let mut migrations = vec![
        stube_db::core_migrations(),
        stube_identity::migrations(),
        stube_web::migrations(),
        stube_authz::migrations(),
        stube_jobs::migrations(),
        stube_search::migrations(),
        stube_gateway::migrations(),
        stube_blobs::migrations(),
        stube_mcp::migrations(),
    ];
    migrations.extend(loaded.module_migrations().unwrap());
    migrate(db, &migrations).await.unwrap();

    let household = Households::new(db.clone())
        .create("Photos extraction upgrade")
        .await
        .unwrap()
        .id;
    let account = AccountId::new();
    let space = Uuid::now_v7();
    let root = Uuid::now_v7();
    let photo_file = Uuid::now_v7();
    let video_file = Uuid::now_v7();
    let photo_asset = Uuid::now_v7();
    let video_asset = Uuid::now_v7();
    let mut admin = sqlx::PgConnection::connect(test_db.admin_url())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Upgrade member', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, 'owner', now())",
    )
    .bind(household)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.household_modules (household_id, module_id, enabled, updated_by) \
         VALUES ($1, 'files', true, $2), ($1, 'photos', true, $2)",
    )
    .bind(household)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.spaces \
         (household_id, id, kind, account_id, name, name_key, root_id, created_by) \
         VALUES ($1, $2, 'home', $3, '', '', $4, $3)",
    )
    .bind(household)
    .bind(space)
    .bind(account.uuid())
    .bind(root)
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes \
         (household_id, id, kind, space_id, name, name_key, origin, created_by) \
         VALUES ($1, $2, 'folder', $3, 'Home', 'home', 'managed', $4)",
    )
    .bind(household)
    .bind(root)
    .bind(space)
    .bind(account.uuid())
    .execute(&mut admin)
    .await
    .unwrap();
    let photo_bytes = jpeg_with_exif(&tiff(
        vec![(tag::MAKE, TiffValue::Ascii("Upgrade camera".into()))],
        vec![(
            tag::DATE_TIME_ORIGINAL,
            TiffValue::Ascii("2024:03:04 05:06:07".into()),
        )],
        Vec::new(),
    ));
    let mut existing_movie = Movie::default();
    existing_movie.duration = 12_000;
    let video_bytes = movie(&existing_movie);
    for (file, name, media_type, kind, asset, content) in [
        (
            photo_file,
            "existing.jpg",
            "image/jpeg",
            "photo",
            photo_asset,
            photo_bytes.as_slice(),
        ),
        (
            video_file,
            "existing.mp4",
            "video/mp4",
            "video",
            video_asset,
            video_bytes.as_slice(),
        ),
    ] {
        let hash = blake3::hash(content).to_hex().to_string();
        let sha256 = sha2::Sha256::digest(content);
        sqlx::query(
            "INSERT INTO core.blobs \
             (household_id, hash, size, sha256, media_type, state, unreferenced_since) \
             VALUES ($1, decode($2, 'hex'), $3, $4, $5, 'present', NULL)",
        )
        .bind(household)
        .bind(&hash)
        .bind(i64::try_from(content.len()).unwrap())
        .bind(sha256.as_slice())
        .bind(media_type)
        .execute(&mut admin)
        .await
        .unwrap();
        let blob_hash = blake3::hash(content).as_bytes().to_vec();
        sqlx::query(
            "INSERT INTO m_files.nodes \
             (household_id, id, kind, space_id, parent_id, name, name_key, origin, blob_hash, \
              size, media_type, version, content_version, created_by, modified_at) \
             VALUES ($1, $2, 'file', $3, $4, $5, $5, 'managed', $6, $9, $7, 7, 7, $8, \
                     '2026-01-15T12:00:00Z')",
        )
        .bind(household)
        .bind(file)
        .bind(space)
        .bind(root)
        .bind(name)
        .bind(&blob_hash)
        .bind(media_type)
        .bind(account.uuid())
        .bind(i64::try_from(content.len()).unwrap())
        .execute(&mut admin)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO core.blob_refs \
             (household_id, hash, owner_module, owner_type, owner_id, account_id) \
             VALUES ($1, decode($2, 'hex'), 'files', 'file', $3, $4)",
        )
        .bind(household)
        .bind(&hash)
        .bind(file)
        .bind(account.uuid())
        .execute(&mut admin)
        .await
        .unwrap();
        let object_path = dir
            .path()
            .join("data/blobs/v1")
            .join(household.uuid().to_string())
            .join(&hash[0..2])
            .join(&hash[2..4])
            .join(&hash);
        std::fs::create_dir_all(object_path.parent().unwrap()).unwrap();
        std::fs::write(object_path, content).unwrap();
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 7, 'managed', $4, $5, $7, $6, 'Home', 'pending', \
                     '2026-01-15T12:00:00', '2026-01-15T12:00:00Z', 'mtime')",
        )
        .bind(household)
        .bind(asset)
        .bind(file)
        .bind(kind)
        .bind(media_type)
        .bind(name)
        .bind(i64::try_from(content.len()).unwrap())
        .execute(&mut admin)
        .await
        .unwrap();
    }

    // This lane represents G5's completed snapshot pass from before G6 existed. The
    // recovery subscriber must get a fresh snapshot lane on upgrade.
    sqlx::query(
        "INSERT INTO core.event_subscriptions (subscriber, scanned, last_seen_at) \
         SELECT 'photos.files', coalesce(max(position), 0), now() FROM core.events \
         ON CONFLICT (subscriber) DO NOTHING",
    )
    .execute(&mut admin)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.event_lanes \
         (subscriber, household_id, position, target, backfill_state) \
         VALUES ('photos.files', $1, 0, 0, 'none') ON CONFLICT DO NOTHING",
    )
    .bind(household)
    .execute(&mut admin)
    .await
    .unwrap();
    let pre_upgrade_assets: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 \
         AND id IN ($2, $3) AND state = 'pending'",
    )
    .bind(household)
    .bind(photo_asset)
    .bind(video_asset)
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(pre_upgrade_assets, 2);
    admin.close().await.unwrap();

    let running = serve(loaded, axum::Router::new());
    wait_ready(&addr).await;
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let mut admin = sqlx::PgConnection::connect(test_db.admin_url())
                .await
                .unwrap();
            let extracted: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 \
                 AND ((id = $2 AND file_etag IS NOT NULL AND camera_make = 'Upgrade camera') \
                   OR (id = $3 AND file_etag IS NOT NULL AND duration_ms = 12000))",
            )
            .bind(household)
            .bind(photo_asset)
            .bind(video_asset)
            .fetch_one(&mut admin)
            .await
            .unwrap();
            admin.close().await.unwrap();
            if extracted == 2 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("upgrade recovery did not extract both existing media files");

    let mut admin = sqlx::PgConnection::connect(test_db.admin_url())
        .await
        .unwrap();
    let extraction_jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM core.jobs WHERE household_id = $1 \
         AND kind = 'photos.extract' \
         AND payload->>'asset' IN ($2, $3)",
    )
    .bind(household)
    .bind(photo_asset.to_string())
    .bind(video_asset.to_string())
    .fetch_one(&mut admin)
    .await
    .unwrap();
    assert_eq!(extraction_jobs, 2, "one extraction job per existing file");
    let extracted: Vec<(Uuid, Option<String>, Option<i32>)> = sqlx::query_as(
        "SELECT id, camera_make, duration_ms FROM m_photos.assets \
         WHERE household_id = $1 AND id IN ($2, $3) ORDER BY id",
    )
    .bind(household)
    .bind(photo_asset)
    .bind(video_asset)
    .fetch_all(&mut admin)
    .await
    .unwrap();
    assert_eq!(
        extracted.len(),
        2,
        "recovery keeps the pre-upgrade asset rows"
    );
    assert!(
        extracted
            .iter()
            .any(|(_, make, _)| make.as_deref() == Some("Upgrade camera"))
    );
    assert!(
        extracted
            .iter()
            .any(|(_, _, duration)| *duration == Some(12_000))
    );
    admin.close().await.unwrap();
    running.shutdown().await.unwrap();
}

fn member_principal(account: AccountId, household: HouseholdId) -> Principal {
    let scopes: Scopes = ["core:read", "photos:read", "photos:write"]
        .into_iter()
        .collect();
    Principal::mint(PrincipalKind::User, Jti::new("startup-test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Owner)
}

fn photos_authz() -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let photos = stube_photos::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|definition| (CORE_ID, definition))
            .chain(files.iter().map(|definition| ("files", definition)))
            .chain(photos.iter().map(|definition| ("photos", definition))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}
