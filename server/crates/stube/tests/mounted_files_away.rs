//! A file on a mounted disk that one scan misses keeps what people made of it (files task
//! 46.6). Real: the scans of Files, their events, Photos, Music, the search, a link and `WebDAV`.
#![cfg(all(feature = "files", feature = "music", feature = "photos"))]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parity::{Fixture, Reply, request_bytes};
use serde_json::{Value, json};
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_sdk::db::sqlx::{self, Connection as _, PgConnection};
use uuid::Uuid;

const SCOPES: &str =
    "core:read core:write files:read files:write photos:read photos:write music:read";
const DEADLINE: Duration = Duration::from_secs(60);
const MOUNTS: &str = "/api/files/v1/mounts";

struct World {
    f: Fixture,
    owner: String,
    agent: String,
    link: String,
    basic: String,
    mount: String,
    media: PathBuf,
    _disk: tempfile::TempDir,
}

impl World {
    /// `Media` in the owner's home, with a photo and a song that Photos and Music know.
    async fn new() -> Self {
        let disk = tempfile::tempdir().unwrap();
        let media = disk.path().canonicalize().unwrap().join("media");
        std::fs::create_dir(&media).unwrap();
        std::fs::write(media.join("lighthouse.jpg"), b"photo").unwrap();
        std::fs::write(media.join("song.flac"), b"song").unwrap();
        let mut env: Vec<(String, String)> = ["FILES", "PHOTOS", "MUSIC"]
            .map(|module| (format!("STUBE_MODULES__{module}__ENABLED"), "true".into()))
            .into();
        env.extend(photos_tools::startup_env());
        for (name, value) in [
            ("PATH", media.to_str().unwrap()),
            ("READ_ONLY", "true"),
            ("HOUSEHOLDS", r#"["*"]"#),
            ("WATCH", "false"),
        ] {
            let name = format!("STUBE_MODULES__FILES__EXTERNAL_MOUNTS__MEDIA__{name}");
            env.push((name, value.to_owned()));
        }
        // The fixture keeps the names of its variables for the life of the process.
        let env: Vec<(&'static str, String)> = env
            .into_iter()
            .map(|(name, value)| (&*name.leak(), value))
            .collect();
        let env: Vec<_> = env.iter().map(|(name, value)| (*name, &**value)).collect();
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(stube_files::Files::default()),
                Box::new(stube_photos::Photos::default()),
                Box::new(stube_music::Music::default()),
            ],
            &env,
        )
        .await;
        f.own_home().await;
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                f.account,
                f.home,
                &NewAppPassword {
                    name: "computer",
                    scopes: &["files:read"],
                },
            )
            .await
            .unwrap();
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("parity:{}", password.value.as_str()));
        let owner = f.token("user", SCOPES, "/api", f.home);
        let agent = f.token("agent", "files:read files:write", "/mcp", f.home);
        let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
        let mut w = Self {
            f,
            owner,
            agent,
            link: String::new(),
            basic,
            mount: String::new(),
            media,
            _disk: disk,
        };
        let home = &spaces.body["items"][0]["root"];
        let attach = json!({"config_id": "media", "parent": home, "name": "Media"});
        let mount = w.call("POST", MOUNTS, attach, 201);
        mount["id"].as_str().unwrap().clone_into(&mut w.mount);
        let link = json!({"object": mount["folder"], "role": "viewer"});
        let link = w.call("POST", "/api/v1/share-links", link, 201);
        let token = json!({"token": link["token"]});
        let path = "/api/v1/share-links/redeem";
        let link = w.f.rest_anonymous("POST", path, Some(token));
        link.body["access_token"]
            .as_str()
            .unwrap()
            .clone_into(&mut w.link);
        w
    }

    /// `method` on `path` as the owner, which must answer `status`.
    fn call(&self, method: &str, path: &str, body: Value, status: u16) -> Value {
        let key = Uuid::now_v7().to_string();
        let reply = self
            .f
            .rest_with_idempotency(&self.owner, method, path, Some(body), &key);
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

    async fn id(&self, query: &'static str) -> Uuid {
        let mut admin = PgConnection::connect(self.f.admin_url()).await.unwrap();
        sqlx::query_scalar(query)
            .fetch_one(&mut admin)
            .await
            .unwrap()
    }

    fn scan(&self) {
        let path = format!("{MOUNTS}/{}/scan", self.mount);
        self.call("POST", &path, json!({}), 202);
    }

    fn found(&self, query: &str) -> usize {
        let path = format!("/api/files/v1/search?q={query}");
        let found = self.f.rest(&self.owner, "GET", &path, None);
        found.body["items"].as_array().unwrap().len()
    }

    /// Waits until the search finds `lighthouse` as often as `times`.
    async fn finds(&self, times: usize) {
        let started = Instant::now();
        while self.found("lighthouse") != times {
            assert!(started.elapsed() < DEADLINE, "not found {times} times");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    fn dav(&self, path: &str) -> Reply {
        let auth = format!("Basic {}", self.basic);
        let headers = [("Authorization", auth.as_str()), ("Depth", "1")]
            .map(|(name, value)| (name.to_owned(), value.to_owned()));
        request_bytes(&self.f.addr, "PROPFIND", path, &headers, b"")
    }

    /// The photos the album shows.
    fn album(&self, album: &str) -> usize {
        let path = format!("/api/photos/v1/albums/{album}/assets");
        let shown = self.f.rest(&self.owner, "GET", &path, None);
        assert_eq!(shown.status, 200, "{}", shown.text);
        shown.body["items"].as_array().unwrap().len()
    }
}

/// Photos and Music know both files as being there.
const HERE: &str = "SELECT (SELECT count(*) = 1 FROM m_photos.assets WHERE trashed_at IS NULL) \
     AND (SELECT count(*) = 1 FROM m_music.tracks WHERE trashed_at IS NULL) \
     AND (SELECT bool_and(state = 'ready') FROM m_files.mounts)";
/// Both files are gone, and both modules know.
const AWAY: &str = "SELECT (SELECT count(*) = 1 FROM m_photos.assets WHERE trashed_at IS NOT NULL) \
     AND (SELECT count(*) = 1 FROM m_music.tracks WHERE trashed_at IS NOT NULL) \
     AND (SELECT bool_and(state = 'ready') FROM m_files.mounts)";
/// What a person made of the photo and the song.
const KEPT: &str = "SELECT (SELECT count(*) = 1 FROM m_photos.asset_account_state WHERE favourite) \
     AND (SELECT count(*) = 1 FROM m_photos.album_items) \
     AND (SELECT count(*) = 1 FROM m_music.playlist_entries) \
     AND (SELECT count(*) = 1 FROM m_music.annotations WHERE starred_at IS NOT NULL)";

/// A stored preview of the photo.
const PREVIEW: &str = "SELECT (SELECT count(*) = 1 FROM m_photos.derivatives) \
     AND (SELECT count(*) = 1 FROM core.blob_refs WHERE owner_module = 'photos')";
/// Photos and Music have dropped both files and what was made of them.
const DROPPED: &str = "SELECT NOT EXISTS (SELECT FROM m_photos.assets) \
     AND NOT EXISTS (SELECT FROM m_photos.derivatives) \
     AND NOT EXISTS (SELECT FROM core.blob_refs WHERE owner_module = 'photos') \
     AND NOT EXISTS (SELECT FROM m_photos.album_items) \
     AND NOT EXISTS (SELECT FROM m_photos.asset_account_state) \
     AND NOT EXISTS (SELECT FROM m_music.tracks) \
     AND NOT EXISTS (SELECT FROM m_music.playlist_entries) \
     AND NOT EXISTS (SELECT FROM m_music.annotations)";

/// One test and one server: Music keeps its context for the whole process.
#[tokio::test(flavor = "multi_thread")]
async fn what_people_made_survives_a_missed_scan_and_ends_after_thirty_days() {
    let w = World::new().await;
    w.until(HERE).await;
    let photo = w.id("SELECT id FROM m_photos.assets").await;
    let file = w.id("SELECT file_id FROM m_photos.assets").await;
    let track = w.id("SELECT id FROM m_music.tracks").await;
    let mut admin = PgConnection::connect(w.f.admin_url()).await.unwrap();
    // Photos does not read mounted photos yet, and Music has no way to make a playlist yet.
    for made in [
        "UPDATE m_photos.assets SET state = 'ready', width = 4, height = 3",
        "INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) \
         SELECT household_id, id, $1, 'Kitchen' FROM m_music.tracks",
        "INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, \
         track_id, added_by) SELECT household_id, id, id, 1, id, $1 FROM m_music.tracks",
        "INSERT INTO m_music.annotations (household_id, account_id, object_type, object_id, \
         starred_at) SELECT household_id, $1, 'track', id, now() FROM m_music.tracks",
    ] {
        let query = sqlx::query(made);
        let query = if made.contains("$1") {
            query.bind(w.f.account.uuid())
        } else {
            query
        };
        query.execute(&mut admin).await.unwrap();
    }
    let assets = json!([format!("stube:photos:asset:{photo}")]);
    let favourite = json!({"assets": assets, "favourite": true});
    w.call("POST", "/api/photos/v1/assets/state", favourite, 200);
    let title = json!({"title": "Coast"});
    let album = w.call("POST", "/api/photos/v1/albums", title, 201);
    let album = album["id"].as_str().unwrap().rsplit(':').next().unwrap();
    let path = format!("/api/photos/v1/albums/{album}/assets");
    w.call("POST", &path, json!({"assets": assets}), 200);
    w.until(KEPT).await;
    assert_eq!(w.album(album), 1);
    w.finds(1).await;
    let node = format!("/api/files/v1/nodes/{file}");
    assert_eq!(w.f.rest(&w.link, "GET", &node, None).status, 200);
    let folder = "/dav/files/home/Media/";
    assert!(w.dav(folder).text.contains("lighthouse.jpg"));

    // The disk stays, so this is a removal and not a disk that is away.
    std::fs::write(w.media.join("other.txt"), b"other").unwrap();
    let aside = w.media.with_extension("aside");
    std::fs::create_dir(&aside).unwrap();
    let names = ["lighthouse.jpg", "song.flac"];
    for name in names {
        std::fs::rename(w.media.join(name), aside.join(name)).unwrap();
    }
    w.scan();
    w.until(AWAY).await;

    w.finds(0).await;
    assert_eq!(w.album(album), 0);
    for who in [&w.owner, &w.link] {
        assert_eq!(w.f.rest(who, "GET", &node, None).status, 404);
    }
    assert!(!w.dav(folder).text.contains("lighthouse.jpg"));
    let trash = w.f.mcp_call(&w.agent, "files_list_trash", &json!({}));
    assert_eq!(trash.structured()["items"], json!([]), "{}", trash.text);
    w.until(KEPT).await;

    for name in names {
        std::fs::rename(aside.join(name), w.media.join(name)).unwrap();
    }
    w.scan();
    w.until(HERE).await;

    assert_eq!(w.id("SELECT id FROM m_photos.assets").await, photo);
    assert_eq!(w.id("SELECT id FROM m_music.tracks").await, track);
    w.until(KEPT).await;
    assert_eq!(w.album(album), 1);
    w.finds(1).await;
    for who in [&w.owner, &w.link] {
        assert_eq!(w.f.rest(who, "GET", &node, None).status, 200);
    }

    w.f.admin_sql(&[
        "INSERT INTO core.blobs (household_id, hash, size, sha256, state, unreferenced_since) \
         SELECT household_id, decode(repeat('ab', 32), 'hex'), 9, decode(repeat('cd', 32), 'hex'), \
           'present', NULL FROM m_photos.assets",
        "INSERT INTO core.blob_refs (household_id, hash, owner_module, owner_type, owner_id) \
         SELECT household_id, decode(repeat('ab', 32), 'hex'), 'photos', 'asset', id \
         FROM m_photos.assets",
        "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, blob_hash, \
           width, height, bytes) \
         SELECT household_id, id, 'thumb', 'webp', repeat('ab', 32), 4, 3, 9 FROM m_photos.assets",
    ])
    .await;
    for name in names {
        std::fs::remove_file(w.media.join(name)).unwrap();
    }
    w.scan();
    w.until(AWAY).await;
    w.until(KEPT).await;
    w.until(PREVIEW).await;

    w.f.admin_sql(&[
        "UPDATE m_files.missing_nodes SET missing_since = now() - interval '31 days'",
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         SELECT gen_random_uuid(), household_id, 'default', 'files.trash-retention', 'files', \
           '{}', 'pending' FROM m_files.mounts",
        "SELECT pg_notify('core_jobs', 'default')",
    ])
    .await;
    w.until(DROPPED).await;
    assert_eq!(w.album(album), 0);
    w.f.stop().await;
}
