//! Photos and Music follow a folder that gets another name or place in Files. Real: the uploads
//! over `WebDAV`, the changes over REST and `WebDAV`, their events and the jobs of both modules.
//! The media tools are inert stubs, so no photo becomes `ready` by itself.
#![cfg(all(feature = "files", feature = "photos", feature = "music"))]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;
#[path = "common/photos_tools.rs"]
mod photos_tools;

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parity::{Fixture, Reply, request_bytes};
use serde_json::{Value, json};
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_sdk::db::sqlx::{self, Connection as _, PgConnection};
use stube_sdk::events::NewEvent;
use stube_testkit::media::{heic_with_exif, tiff};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write photos:read music:read";
const DEADLINE: Duration = Duration::from_secs(20);

struct World {
    f: Fixture,
    owner: String,
    basic: String,
    home: String,
    /// Where the module keeps the folder path and the name of each file.
    table: &'static str,
}

impl World {
    async fn new(module: &str) -> Self {
        let mut env: Vec<(String, String)> = ["FILES", module]
            .map(|name| (format!("STUBE_MODULES__{name}__ENABLED"), "true".into()))
            .into();
        let (module, table): (Box<dyn stube_sdk::Module>, _) = if module == "PHOTOS" {
            env.extend(photos_tools::startup_env());
            (Box::new(stube_photos::Photos::default()), "m_photos.assets")
        } else {
            (Box::new(stube_music::Music::default()), "m_music.tracks")
        };
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let files: Box<dyn stube_sdk::Module> = Box::new(stube_files::Files::default());
        let f = Fixture::with_modules_and_env(vec![files, module], &env).await;
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                f.account,
                f.home,
                &NewAppPassword {
                    name: "computer",
                    scopes: &["files:read", "files:write"],
                },
            )
            .await
            .unwrap();
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("parity:{}", password.value.as_str()));
        let owner = f.token_for(f.account, "user", SCOPES, "/api");
        let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
        let items = spaces.body["items"].as_array().unwrap();
        let home = items.iter().find(|space| space["kind"] == "home").unwrap();
        let home = home["root"].as_str().unwrap().to_owned();
        Self {
            f,
            owner,
            basic,
            home,
            table,
        }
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

    fn dav(&self, method: &str, path: &str, extra: &[(&str, String)], body: &[u8]) -> Reply {
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Basic {}", self.basic)),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        headers.extend(extra.iter().map(|(k, v)| ((*k).to_owned(), v.clone())));
        let path = format!("/dav/files/home/{path}");
        request_bytes(&self.f.addr, method, &path, &headers, body)
    }

    fn put(&self, path: &str, body: &[u8]) {
        let put = self.dav("PUT", path, &[], body);
        assert!(matches!(put.status, 201 | 204), "{path}: {}", put.text);
    }

    fn folder(&self, parent: &str, name: &str) -> String {
        let folder = json!({"parent": parent, "name": name});
        let folder = self.call("POST", "/api/files/v1/folders", folder, 201);
        folder["id"].as_str().unwrap().to_owned()
    }

    fn patch(&self, id: &str, change: Value) {
        self.call("PATCH", &node(id), change, 200);
    }

    /// The global ID of `name` in `folder`.
    fn child(&self, folder: &str, name: &str) -> String {
        let path = format!("/api/files/v1/folders/{}/children", local(folder));
        let nodes = self.f.rest(&self.owner, "GET", &path, None).body;
        let items = nodes["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == name).unwrap();
        item["id"].as_str().unwrap().to_owned()
    }

    fn delete_for_good(&self, id: &str) {
        self.call("DELETE", &node(id), json!({}), 204);
        let trash = format!("/api/files/v1/trash/{}", local(id));
        self.call("DELETE", &trash, json!({}), 204);
    }

    /// Makes Files publish folder events as it did before it sent the old path.
    async fn without_old_paths(&self) {
        let statements = "CREATE FUNCTION public.old_shape() RETURNS trigger LANGUAGE plpgsql AS $$ \
               BEGIN NEW.envelope := NEW.envelope #- '{data,old_path}' #- '{data,old_parent}'; \
               RETURN NEW; END $$; \
             CREATE TRIGGER old_shape BEFORE INSERT ON core.events FOR EACH ROW \
               WHEN (NEW.type LIKE 'dev.stube.files.folder.%') \
               EXECUTE FUNCTION public.old_shape();";
        let mut admin = self.admin().await;
        sqlx::raw_sql(statements).execute(&mut admin).await.unwrap();
    }

    /// Runs the place recovery, as the first start after the update does, and answers how many
    /// events it published. An existing household gets a new run when its module is turned on.
    async fn recover_places(&self) -> i64 {
        let mut admin = self.admin().await;
        let generation = "SELECT coalesce(max(backfill_generation), 0) FROM core.event_lanes \
             WHERE subscriber = $1 AND backfill_state = 'none'";
        let lane = stube_files::place_recovery::SUBSCRIBER;
        let events = "SELECT count(*) FROM core.events WHERE type = 'dev.stube.files.file.moved'";
        let before: i64 = sqlx::query_scalar(generation)
            .bind(lane)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let known: i64 = sqlx::query_scalar(events)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        let home = format!("stube:core:household:{}", self.f.home.uuid());
        let on = "dev.stube.core.module.enabled";
        let on = NewEvent::new(on, home.parse().unwrap(), r#"{"module":"files"}"#);
        let mut tx = self.f.db().instance_tx().await.unwrap();
        stube_jobs::events::publish_instance(&mut tx, self.f.home, on)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let started = Instant::now();
        loop {
            let now: i64 = sqlx::query_scalar(generation)
                .bind(lane)
                .fetch_one(&mut admin)
                .await
                .unwrap();
            if now > before {
                break;
            }
            assert!(started.elapsed() < DEADLINE, "the recovery did not run");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let now: i64 = sqlx::query_scalar(events)
            .fetch_one(&mut admin)
            .await
            .unwrap();
        now - known
    }

    /// What a person or a sync client sees of the file `id`, the feeds, and how many jobs ran
    /// other than those a schedule starts and those that only compare stored paths and names.
    async fn seen(&self, id: &str, path: &str) -> Vec<Value> {
        let get = |path: &str| {
            let read = self.f.rest(&self.owner, "GET", path, None);
            assert_eq!(read.status, 200, "{path}: {}", read.text);
            read.body
        };
        let depth = [("Depth", "0".to_owned())];
        let work: Vec<String> = sqlx::query_scalar(
            "SELECT kind || count(*) FROM core.jobs WHERE kind NOT LIKE 'core.%' \
               AND schedule_id IS NULL \
               AND kind NOT IN ('photos.pair', 'photos.curation-check', 'music.album-refresh') \
             GROUP BY kind ORDER BY kind",
        )
        .fetch_all(&mut self.admin().await)
        .await
        .unwrap();
        vec![
            get(&node(id)),
            get(&format!("/api/files/v1/files/{}/versions", local(id))),
            get("/api/v1/activity"),
            get("/api/v1/notifications"),
            json!(self.dav("PROPFIND", path, &depth, b"").text),
            json!(work),
        ]
    }

    /// The module's own ID of the file `name`, trashed or not.
    async fn row(&self, name: &str) -> Option<Uuid> {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT id FROM {} WHERE file_name = $1",
            self.table
        )))
        .bind(name)
        .fetch_optional(&mut self.admin().await)
        .await
        .unwrap()
    }

    async fn live(&self, name: &str) -> bool {
        sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT trashed_at IS NULL FROM {} WHERE file_name = $1",
            self.table
        )))
        .bind(name)
        .fetch_one(&mut self.admin().await)
        .await
        .unwrap()
    }

    /// Waits until every event is delivered and no job is left.
    async fn settled(&self) {
        let started = Instant::now();
        let mut admin = self.admin().await;
        loop {
            let busy: Vec<String> = sqlx::query_scalar(
                "SELECT subscriber FROM core.event_lanes WHERE position < target \
                 UNION ALL SELECT kind FROM core.jobs WHERE run_at < now() + interval '2 seconds' \
                   AND state::text IN ('scheduled', 'pending', 'running') \
                 UNION ALL SELECT subscriber FROM core.event_subscriptions \
                  WHERE scanned < (SELECT max(position) FROM core.events) \
                 UNION ALL SELECT type FROM core.events WHERE position IS NULL",
            )
            .fetch_all(&mut admin)
            .await
            .unwrap();
            if busy.is_empty() {
                return;
            }
            assert!(started.elapsed() < DEADLINE, "still busy: {busy:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn gone(&self, name: &str) {
        let started = Instant::now();
        while self.row(name).await.is_some() {
            assert!(started.elapsed() < DEADLINE, "{name} is still there");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Waits until the only XMP file is in `folder` and belongs to `asset`.
    async fn sidecar(&self, folder: &str, asset: Uuid) {
        let started = Instant::now();
        let mut admin = self.admin().await;
        loop {
            let known: Vec<(String, Option<Uuid>)> =
                sqlx::query_as("SELECT folder_path, asset_id FROM m_photos.sidecar_files")
                    .fetch_all(&mut admin)
                    .await
                    .unwrap();
            if known == [(folder.to_owned(), Some(asset))] {
                return;
            }
            assert!(started.elapsed() < DEADLINE, "{known:?}, not in {folder}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn admin(&self) -> PgConnection {
        PgConnection::connect(self.f.admin_url()).await.unwrap()
    }

    /// Waits until the module knows `name` in `folder` and nowhere else.
    async fn known(&self, folder: &str, name: &str, step: &str) {
        let started = Instant::now();
        let mut admin = self.admin().await;
        loop {
            let folders: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "SELECT folder_path FROM {} WHERE file_name = $1 AND trashed_at IS NULL",
                self.table
            )))
            .bind(name)
            .fetch_all(&mut admin)
            .await
            .unwrap();
            if folders == [folder] {
                return;
            }
            assert!(
                started.elapsed() < DEADLINE,
                "{step}: {name} is in {folders:?}, not in {folder}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn local(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn node(id: &str) -> String {
    format!("/api/files/v1/nodes/{}", local(id))
}

/// Every way a file gets another folder path.
async fn follows_every_way(w: &World, name: impl Fn(&str) -> String, body: &[u8]) {
    let (one, two, three) = (name("one"), name("two"), name("three"));
    let trips = w.folder(&w.home, "Trips");
    let year = w.folder(&trips, "2026");
    w.put(&format!("Trips/2026/{one}"), body);
    w.known("Trips/2026", &one, "uploaded").await;

    w.patch(&trips, json!({"name": "Travel"}));
    let elsewhere = w.folder(&w.home, "Elsewhere");
    w.put(&format!("Elsewhere/{two}"), body);
    w.known("Elsewhere", &two, "uploaded after a rename").await;
    w.known("Travel/2026", &one, "renamed").await;

    w.patch(&year, json!({"parent": elsewhere, "name": "Summer"}));
    w.known("Elsewhere/Summer", &one, "moved over REST").await;
    let to = format!("http://{}/dav/files/home/Travel/Back", w.f.addr);
    let moved = w.dav("MOVE", "Elsewhere/Summer", &[("Destination", to)], b"");
    assert_eq!(moved.status, 201, "{}", moved.text);
    w.known("Travel/Back", &one, "moved over WebDAV").await;

    w.f.own_home().await;
    let family = json!({"name": "Family", "audience": "everyone", "role": "editor"});
    let family = w.call("POST", "/api/files/v1/spaces", family, 201);
    let file = w.child(&elsewhere, &two);
    w.patch(&file, json!({"parent": family["root"]}));
    w.known("", &two, "moved to another space").await;

    w.call("DELETE", &node(&year), json!({}), 204);
    w.folder(&trips, "Back");
    w.put(&format!("Travel/Back/{three}"), body);
    w.known("Travel/Back", &three, "took the free name").await;
    let restore = format!("/api/files/v1/trash/{}/restore", local(&year));
    w.call("POST", &restore, json!({}), 200);
    w.known("Travel/Back (1)", &one, "restored beside it").await;
    w.known("Travel/Back", &three, "stayed beside it").await;
    w.call("DELETE", &node(&year), json!({}), 204);
    w.call("POST", &restore, json!({"parent": elsewhere}), 200);
    w.known("Elsewhere/Back (1)", &one, "restored elsewhere")
        .await;

    w.delete_for_good(&year);
    w.gone(&one).await;
    w.known("Travel/Back", &three, "outlived it").await;
}

/// Files once named no old path. Such an event stops nothing, and what lies under the old path
/// by then is not mistaken for what the folder holds. The place recovery then corrects the
/// paths, and nobody notices anything else.
async fn passes_over_an_old_event(w: &World, name: impl Fn(&str) -> String, body: &[u8]) {
    let [one, two, three, four] = ["one", "two", "three", "four"].map(name);
    let trips = w.folder(&w.home, "Trips");
    for name in [&one, &four] {
        w.put(&format!("Trips/{name}"), body);
        w.known("Trips", name, "uploaded").await;
    }
    let before = w.row(&one).await;
    w.without_old_paths().await;

    w.patch(&trips, json!({"name": "Travel"}));
    let again = w.folder(&w.home, "Trips");
    w.put(&format!("Trips/{two}"), body);
    w.delete_for_good(&again);
    w.folder(&w.home, "Elsewhere");
    w.put(&format!("Elsewhere/{three}"), body);

    w.known("Elsewhere", &three, "uploaded after an old event")
        .await;
    w.gone(&two).await;
    assert!(before.is_some());
    assert_eq!(w.row(&one).await, before, "the file is still in Files");

    let path = format!("Travel/{one}");
    let id = w.child(&trips, &one);
    let trashed = w.child(&trips, &four);
    w.call("DELETE", &node(&trashed), json!({}), 204);
    w.settled().await;
    let seen = w.seen(&id, &path).await;
    assert_eq!(w.recover_places().await, 1);
    w.known("Travel", &one, "announced again").await;
    w.settled().await;
    assert_eq!(w.row(&one).await, before);
    assert!(!w.live(&four).await, "it stays in the trash");
    for (now, before) in w.seen(&id, &path).await.iter().zip(&seen) {
        assert_eq!(now, before);
    }
}

fn photo(name: &str) -> String {
    format!("{name}.HEIC")
}

fn song(name: &str) -> String {
    format!("{name}.flac")
}

fn heic() -> Vec<u8> {
    heic_with_exif(&tiff(vec![], vec![], vec![]))
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_follows_folders() {
    let w = World::new("PHOTOS").await;
    follows_every_way(&w, photo, &heic()).await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn music_follows_folders() {
    let w = World::new("MUSIC").await;
    follows_every_way(&w, song, b"fLaC").await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn photos_passes_over_an_old_event() {
    let w = World::new("PHOTOS").await;
    passes_over_an_old_event(&w, photo, &heic()).await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn music_passes_over_an_old_event() {
    let w = World::new("MUSIC").await;
    passes_over_an_old_event(&w, song, b"fLaC").await;
    w.f.stop().await;
}

/// The XMP file goes with its photo, and a share on the folder shows the same photo as before.
#[tokio::test(flavor = "multi_thread")]
async fn a_renamed_folder_keeps_sidecars_and_shares() {
    let w = World::new("PHOTOS").await;
    let trips = w.folder(&w.home, "Trips");
    w.put("Trips/one.HEIC", &heic());
    w.put("Trips/one.xmp", b"<x:xmpmeta xmlns:x='adobe:ns:meta/'/>");
    w.known("Trips", "one.HEIC", "uploaded").await;
    let asset = w.row("one.HEIC").await.unwrap();
    let member = w.f.new_member().await;
    let subject = format!("stube:core:account:{}", member.uuid());
    let share = json!({"object": trips, "subject": subject, "role": "viewer"});
    w.call("POST", "/api/v1/shares", share, 201);
    let member = w.f.token_for(member, "user", SCOPES, "/api");
    let path = format!("/api/photos/v1/assets/{asset}");
    w.sidecar("Trips", asset).await;
    assert_eq!(w.f.rest(&member, "GET", &path, None).status, 200);

    w.patch(&trips, json!({"name": "Travel"}));
    w.known("Travel", "one.HEIC", "renamed").await;
    w.sidecar("Travel", asset).await;
    assert_eq!(w.f.rest(&member, "GET", &path, None).status, 200);

    w.folder(&w.home, "Private");
    let file = w.child(&trips, "one.HEIC");
    let private = w.child(&w.home, "Private");
    w.patch(&file, json!({"parent": private}));
    w.known("Private", "one.HEIC", "moved out").await;
    assert_eq!(w.f.rest(&member, "GET", &path, None).status, 404);
    w.f.stop().await;
}
