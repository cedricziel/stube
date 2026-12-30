//! Photos in a mounted folder through a whole server (files task 46.5): they get their date,
//! camera and previews, the disk stays as it is, and whoever may not see the folder sees none.
#![cfg(all(feature = "files", feature = "photos"))]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/mounted_photo.rs"]
mod mounted_photo;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use mounted_photo::photo;
use parity::{Fixture, Reply};
use serde_json::{Value, json};
use stube_sdk::db::sqlx::{self, Connection as _, PgConnection};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write photos:read photos:write";
const DEADLINE: Duration = Duration::from_secs(60);
const MOUNTS: &str = "/api/files/v1/mounts";

/// The settings of the mount.
const MOUNT: [&str; 4] = [
    "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__PATH",
    "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__READ_ONLY",
    "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__HOUSEHOLDS",
    "STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__WATCH",
];

/// The photo has everything that reading it gives.
const READ: &str = "SELECT (SELECT count(*) = 1 FROM m_photos.assets \
       WHERE state = 'ready' AND camera_make = 'Google' AND taken_source = 'exif') \
     AND (SELECT count(*) = 2 FROM m_photos.derivatives) \
     AND (SELECT bool_and(state = 'ready') FROM m_files.mounts)";
/// Nothing is left of any photo.
const NOTHING: &str = "SELECT NOT EXISTS (SELECT FROM m_photos.assets) \
     AND NOT EXISTS (SELECT FROM m_photos.derivatives) \
     AND NOT EXISTS (SELECT FROM core.blob_refs WHERE owner_module = 'photos') \
     AND NOT EXISTS (SELECT FROM m_files.mounts)";

struct World {
    f: Fixture,
    owner: String,
    mount: Value,
    /// The path of the photo in the API of Photos.
    photo: String,
    media: PathBuf,
    _disk: tempfile::TempDir,
}

impl World {
    /// `Media` in the owner's home, with one photo that was read.
    async fn new() -> Self {
        let disk = tempfile::tempdir().unwrap();
        let media = disk.path().canonicalize().unwrap().join("media");
        std::fs::create_dir_all(media.join("trip")).unwrap();
        std::fs::write(media.join("trip/lighthouse.jpg"), photo()).unwrap();
        let decoders = mounted_photo::decoders();
        let mut env: Vec<(&str, &str)> = decoders
            .iter()
            .map(|(name, value)| (*name, &**value))
            .collect();
        env.extend([
            ("STUBE_MODULES__FILES__ENABLED", "true"),
            ("STUBE_MODULES__PHOTOS__ENABLED", "true"),
            (MOUNT[0], media.to_str().unwrap()),
            (MOUNT[1], "true"),
            (MOUNT[2], r#"["*"]"#),
            (MOUNT[3], "false"),
        ]);
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(stube_files::Files::default()),
                Box::new(stube_photos::Photos::default()),
            ],
            &env,
        )
        .await;
        f.own_home().await;
        let owner = f.token("user", SCOPES, "/api", f.home);
        let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
        let mut w = Self {
            f,
            owner,
            mount: Value::Null,
            photo: String::new(),
            media,
            _disk: disk,
        };
        let home = &spaces.body["items"][0]["root"];
        let attach = json!({"config_id": "media", "parent": home, "name": "Media"});
        w.mount = w.call("POST", MOUNTS, Some(attach), 201);
        w.until(READ).await;
        let mut admin = PgConnection::connect(w.f.admin_url()).await.unwrap();
        let photo: Uuid = sqlx::query_scalar("SELECT id FROM m_photos.assets")
            .fetch_one(&mut admin)
            .await
            .unwrap();
        w.photo = format!("/api/photos/v1/assets/{photo}");
        w
    }

    /// `method` on `path` as the owner, which must answer `status`.
    fn call(&self, method: &str, path: &str, body: Option<Value>, status: u16) -> Value {
        let key = Uuid::now_v7().to_string();
        let reply = self
            .f
            .rest_with_idempotency(&self.owner, method, path, body, &key);
        assert_eq!(reply.status, status, "{method} {path}: {}", reply.text);
        reply.body
    }

    /// Waits until `query`, a condition over the whole database, holds.
    async fn until(&self, query: &'static str) {
        let started = Instant::now();
        let mut admin = PgConnection::connect(self.f.admin_url()).await.unwrap();
        while !sqlx::query_scalar::<_, bool>(query)
            .fetch_one(&mut admin)
            .await
            .unwrap()
        {
            assert!(started.elapsed() < DEADLINE, "never: {query}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// What `who` gets for the photo, its two previews and its original.
    fn asks(&self, who: &str) -> [u16; 4] {
        ["", "/thumbnail/thumb", "/thumbnail/preview", "/original"].map(|part| {
            let path = format!("{}{part}", self.photo);
            self.f.rest(who, "GET", &path, None).status
        })
    }

    fn timeline(&self, who: &str) -> Reply {
        let path = "/api/photos/v1/timeline/buckets";
        self.f.rest(who, "GET", path, None)
    }

    /// Name, content, time and permissions of everything on the disk.
    fn disk(&self) -> Vec<(PathBuf, Vec<u8>, SystemTime, bool)> {
        let mut found = Vec::new();
        let mut folders = vec![self.media.clone()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let meta = path.metadata().unwrap();
                let bytes = if meta.is_dir() {
                    folders.push(path.clone());
                    Vec::new()
                } else {
                    std::fs::read(&path).unwrap()
                };
                let modified = meta.modified().unwrap();
                found.push((path, bytes, modified, meta.permissions().readonly()));
            }
        }
        found.sort();
        found
    }
}

/// One test and one server: Files keeps its context for the whole process. The archived photo
/// leaves the timeline and the detached folder ends the rest, so those come last.
#[tokio::test(flavor = "multi_thread")]
async fn mounted_photos_through_a_whole_server() {
    let w = World::new().await;
    photos_in_a_folder_attached_long_ago_are_read(&w).await;
    a_member_whose_access_ended_sees_no_mounted_photo(&w).await;
    a_link_to_the_folder_opens_no_photo_and_no_preview(&w);
    the_reading_leaves_the_files_as_they_are(&w).await;
    a_switch_turned_off_for_music_stays_off_for_photos(&w).await;
    a_detached_folder_leaves_no_photo_and_no_preview(&w).await;
    w.f.stop().await;
}

async fn photos_in_a_folder_attached_long_ago_are_read(w: &World) {
    // As an earlier Stube left it: known from the scan, and no event or job will name it again.
    w.f.admin_sql(&[
        "DELETE FROM m_photos.derivatives",
        "UPDATE m_photos.assets SET state = 'pending', camera_make = NULL, taken_source = 'mtime', \
           tried_at = NULL",
        "UPDATE core.job_schedules SET next_run_at = now() WHERE name = 'photos.mounted'",
    ])
    .await;

    w.until(READ).await;

    let timeline = w.timeline(&w.owner);
    assert!(timeline.text.contains("2026-07"), "{}", timeline.text);
    assert_eq!(w.asks(&w.owner), [200; 4]);
}

async fn the_reading_leaves_the_files_as_they_are(w: &World) {
    let before = w.disk();
    assert_eq!(before.len(), 2);
    let asset = w.photo.rsplit('/').next().unwrap();
    let assets = json!([format!("stube:photos:asset:{asset}")]);

    for change in ["favourite", "archived"] {
        let change = json!({"assets": assets, change: true});
        w.call("POST", "/api/photos/v1/assets/state", Some(change), 200);
    }
    let title = json!({"title": "Coast"});
    let album = w.call("POST", "/api/photos/v1/albums", Some(title), 201);
    let album = album["id"].as_str().unwrap().rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/albums/{album}/assets");
    w.call("POST", &path, Some(json!({"assets": assets})), 200);
    w.until(
        "SELECT NOT EXISTS (SELECT FROM core.jobs \
           WHERE module = 'photos' AND state IN ('pending', 'running'))",
    )
    .await;

    assert_eq!(w.disk(), before);
}

async fn a_detached_folder_leaves_no_photo_and_no_preview(w: &World) {
    let before = w.disk();
    let mount = w.mount["id"].as_str().unwrap();

    w.call("DELETE", &format!("{MOUNTS}/{mount}"), None, 202);
    w.until(NOTHING).await;

    assert_eq!(w.asks(&w.owner), [404; 4]);
    assert_eq!(w.disk(), before);
}

async fn a_member_whose_access_ended_sees_no_mounted_photo(w: &World) {
    let member = w.f.new_member().await;
    let theirs = w.f.token_for(member, "user", SCOPES, "/api");
    assert_eq!(w.asks(&theirs), [404; 4]);
    let subject = format!("stube:core:account:{}", member.uuid());
    let share = json!({"object": w.mount["folder"], "subject": subject, "role": "viewer"});
    let share = w.call("POST", "/api/v1/shares", Some(share), 201);
    assert_eq!(w.asks(&theirs), [200; 4]);

    let share = format!("/api/v1/shares/{}", share["id"].as_str().unwrap());
    w.call("DELETE", &share, None, 204);

    assert_eq!(w.asks(&theirs), [404; 4]);
    let timeline = w.timeline(&theirs);
    assert_eq!(timeline.status, 200);
    assert!(!timeline.text.contains("2026-07"), "{}", timeline.text);
    assert_eq!(w.asks(&w.owner), [200; 4]);
}

async fn a_switch_turned_off_for_music_stays_off_for_photos(w: &World) {
    let mount = format!("{MOUNTS}/{}", w.mount["id"].as_str().unwrap());
    let off = json!({"background_reading": false});
    w.call("PATCH", &mount, Some(off), 200);
    std::fs::write(w.media.join("second.jpg"), photo()).unwrap();
    w.call("POST", &format!("{mount}/scan"), Some(json!({})), 202);
    w.until("SELECT count(*) = 2 FROM m_photos.assets").await;
    let tried = "SELECT count(*) = 1 FROM m_photos.assets \
         WHERE state = 'pending' AND tried_at IS NOT NULL AND read_attempts = 0 \
           AND camera_make IS NULL";
    w.until(tried).await;

    let member = w.f.new_member().await;
    let theirs = w.f.token_for(member, "user", SCOPES, "/api");
    let status = |who: &str| {
        let path = "/api/photos/v1/status";
        w.f.rest(who, "GET", path, None).body["mounted"].clone()
    };
    let waits = json!({"total": 2, "waiting": 1, "waits_for_room": false});
    assert_eq!(status(&w.owner), waits);
    assert_eq!(status(&theirs), Value::Null);

    let on = json!({"background_reading": true});
    w.call("PATCH", &mount, Some(on), 200);
    w.until("SELECT count(*) = 2 FROM m_photos.assets WHERE state = 'ready'")
        .await;
    assert_eq!(status(&w.owner)["waiting"], 0);
}

fn a_link_to_the_folder_opens_no_photo_and_no_preview(w: &World) {
    let link = json!({"object": w.mount["folder"], "role": "viewer"});
    let link = w.call("POST", "/api/v1/share-links", Some(link), 201);
    let secret = json!({"token": link["token"]});
    let redeemed =
        w.f.rest_anonymous("POST", "/api/v1/share-links/redeem", Some(secret));
    let link = redeemed.body["access_token"].as_str().unwrap();

    let answers = w.asks(link);

    assert!(
        answers
            .iter()
            .all(|status| [401, 403, 404].contains(status)),
        "{answers:?}"
    );
}
