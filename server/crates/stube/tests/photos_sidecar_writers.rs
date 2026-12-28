//! Whose XMP file counts beside the one an import wrote. Real: the uploads over `WebDAV`,
//! REST and an upload link, their events, and the ingest and extract jobs. The media tools
//! are inert stubs, so no asset becomes `ready`; the captions come from extraction alone.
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
use stube_sdk::AccountId;
use stube_sdk::db::sqlx::{self, Connection as _};
use stube_testkit::media::{TiffValue, heic_with_exif, tag, tiff};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write photos:read";
const DEADLINE: Duration = Duration::from_secs(60);
const OURS: &str = "From the export";
const THEIRS: &str = "From somebody else";

fn xmp(text: &str, supplement: bool) -> String {
    let mark = if supplement {
        "<stube:supplement>True</stube:supplement>"
    } else {
        ""
    };
    format!(
        "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF \
         xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:stube=\"https://stube.dev/ns/1.0/\">{mark}\
         <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{text}</rdf:li></rdf:Alt>\
         </dc:description></rdf:Description></rdf:RDF></x:xmpmeta>"
    )
}

struct World {
    f: Fixture,
    owner: String,
    basic: String,
    home: String,
}

/// A folder with `IMG_1.HEIC`, its asset, and a link that may only upload there.
struct Album {
    id: String,
    name: String,
    asset: Uuid,
    link: String,
}

impl World {
    async fn new() -> Self {
        let mut env: Vec<(String, String)> = vec![
            ("STUBE_MODULES__FILES__ENABLED".into(), "true".into()),
            ("STUBE_MODULES__PHOTOS__ENABLED".into(), "true".into()),
        ];
        env.extend(photos_tools::startup_env());
        let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(stube_files::Files::default()),
                Box::new(stube_photos::Photos::default()),
            ],
            &env,
        )
        .await;
        let password = AppPasswords::new(f.db().clone(), Arc::new(SystemClock))
            .create(
                f.account,
                f.home,
                &NewAppPassword {
                    name: "editor",
                    scopes: &["files:read", "files:write"],
                },
            )
            .await
            .unwrap();
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("parity:{}", password.value.as_str()));
        let owner = f.token_for(f.account, "user", SCOPES, "/api");
        let spaces = f.rest(&owner, "GET", "/api/files/v1/spaces", None);
        let home = spaces.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|space| space["kind"] == "home")
            .unwrap()["root"]
            .as_str()
            .unwrap()
            .to_owned();
        Self {
            f,
            owner,
            basic,
            home,
        }
    }

    fn call(&self, token: &str, method: &str, path: &str, body: Value) -> Reply {
        let key = Uuid::now_v7().to_string();
        self.f
            .rest_with_idempotency(token, method, path, Some(body), &key)
    }

    fn bytes(
        &self,
        auth: &str,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Reply {
        let mut headers = vec![
            ("Authorization".to_owned(), auth.to_owned()),
            ("Content-Length".to_owned(), body.len().to_string()),
        ];
        headers.extend(
            extra
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
        );
        request_bytes(&self.f.addr, method, path, &headers, body)
    }

    /// `name` in `album` from the owner's computer, new or in place of the old content.
    fn dav(&self, album: &Album, name: &str, body: &[u8]) {
        let path = format!("/dav/files/home/{}/{name}", album.name);
        let basic = format!("Basic {}", self.basic);
        let put = self.bytes(&basic, "PUT", &path, &[], body);
        assert!(matches!(put.status, 201 | 204), "{name}: {}", put.text);
    }

    /// `name` in `album` through its upload link.
    fn submit(&self, album: &Album, name: &str, body: &[u8]) {
        self.submit_with(&album.link, album, name, body);
    }

    fn submit_with(&self, link: &str, album: &Album, name: &str, body: &[u8]) {
        let path = format!("/api/files/v1/submissions/{}?name={name}", local(&album.id));
        let auth = format!("Bearer {link}");
        let sent = self.bytes(&auth, "POST", &path, &[], body);
        assert_eq!(sent.status, 204, "{}", sent.text);
    }

    fn blob(&self, token: &str, body: &str) -> Value {
        let length = body.len().to_string();
        let extra = [
            ("Upload-Complete", "?1"),
            ("Upload-Length", length.as_str()),
        ];
        let auth = format!("Bearer {token}");
        let sent = self.bytes(&auth, "POST", "/api/v1/uploads", &extra, body.as_bytes());
        assert_eq!(sent.status, 201, "{}", sent.text);
        sent.body["blake3"].clone()
    }

    fn create(&self, token: &str, album: &Album, name: &str, body: &str) -> Reply {
        let blob = self.blob(token, body);
        let file = json!({"parent": album.id, "name": name, "blob": blob});
        self.call(token, "POST", "/api/files/v1/files", file)
    }

    async fn sharee(&self, album: &Album, role: &str) -> String {
        let account: AccountId = self.f.new_member().await;
        let subject = format!("stube:core:account:{}", account.uuid());
        let share = json!({"object": album.id, "subject": subject, "role": role});
        let shared = self.call(&self.owner, "POST", "/api/v1/shares", share);
        assert_eq!(shared.status, 201, "{}", shared.text);
        self.f.token_for(account, "user", SCOPES, "/api")
    }

    /// A new upload link's token for `folder`.
    fn upload_link(&self, folder: &str) -> String {
        let link = json!({"object": folder, "role": "uploader"});
        let link = self.call(&self.owner, "POST", "/api/v1/share-links", link);
        assert_eq!(link.status, 201, "{}", link.text);
        let token = json!({"token": link.body["token"]});
        let redeemed = self
            .f
            .rest_anonymous("POST", "/api/v1/share-links/redeem", Some(token));
        assert_eq!(redeemed.status, 200, "{}", redeemed.text);
        redeemed.body["access_token"].as_str().unwrap().to_owned()
    }

    async fn album(&self) -> Album {
        let mut album = self.empty_album();
        self.dav(&album, "IMG_1.HEIC", &photo(&album.name));
        album.asset = self.asset_in(&album.name).await;
        album
    }

    fn empty_album(&self) -> Album {
        let name = format!("Album-{}", Uuid::now_v7());
        let folder = json!({"parent": self.home, "name": name});
        let folder = self.call(&self.owner, "POST", "/api/files/v1/folders", folder);
        assert_eq!(folder.status, 201, "{}", folder.text);
        let id = folder.body["id"].as_str().unwrap().to_owned();
        let link = self.upload_link(&id);
        Album {
            id,
            name,
            asset: Uuid::nil(),
            link,
        }
    }

    /// The global ID of the file `name` in `folder`.
    fn file(&self, folder: &str, name: &str) -> Option<String> {
        let path = format!("/api/files/v1/folders/{}/children", local(folder));
        let nodes = self.f.rest(&self.owner, "GET", &path, None);
        let items = nodes.body["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == name)?;
        Some(item["id"].as_str().unwrap().to_owned())
    }

    /// What `asset` shows, once Photos settled.
    async fn details(&self, asset: Uuid) -> Value {
        self.caption(asset).await;
        let path = format!("/api/photos/v1/assets/{asset}");
        let read = self.f.rest(&self.owner, "GET", &path, None).body;
        let shown = [
            "description",
            "taken_local",
            "taken_at",
            "location",
            "rating",
            "camera",
            "sources",
        ];
        shown
            .iter()
            .map(|key| ((*key).to_owned(), read[*key].clone()))
            .collect()
    }

    async fn asset_in(&self, folder: &str) -> Uuid {
        self.asset_of(folder, "IMG_1.HEIC").await
    }

    async fn asset_of(&self, folder: &str, name: &str) -> Uuid {
        let started = Instant::now();
        loop {
            let mut admin = sqlx::PgConnection::connect(self.f.admin_url())
                .await
                .unwrap();
            let found: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM m_photos.assets WHERE folder_path = $1 AND file_name = $2",
            )
            .bind(folder)
            .bind(name)
            .fetch_optional(&mut admin)
            .await
            .unwrap();
            if let Some(id) = found {
                return id;
            }
            assert!(started.elapsed() < DEADLINE, "no asset in {folder}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Moves the XMP file `id` to `album` and waits until Photos knows it there: `caption` waits
    /// for a new name or content, not for a new folder.
    async fn move_sidecar(&self, id: &str, album: &Album) {
        let path = format!("/api/files/v1/nodes/{}", local(id));
        let moved = self.call(&self.owner, "PATCH", &path, json!({ "parent": album.id }));
        assert_eq!(moved.status, 200, "{}", moved.text);
        let started = Instant::now();
        let mut admin = sqlx::PgConnection::connect(self.f.admin_url())
            .await
            .unwrap();
        loop {
            let arrived: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM m_photos.sidecar_files \
                 WHERE file_id = $1 AND folder_path = $2)",
            )
            .bind(Uuid::parse_str(local(id)).unwrap())
            .bind(&album.name)
            .fetch_one(&mut admin)
            .await
            .unwrap();
            if arrived {
                return;
            }
            assert!(started.elapsed() < DEADLINE, "not in {}", album.name);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The caption once Photos knows every XMP file as Files has it and has read them.
    async fn caption(&self, asset: Uuid) -> Option<String> {
        let started = Instant::now();
        let mut admin = sqlx::PgConnection::connect(self.f.admin_url())
            .await
            .unwrap();
        loop {
            let settled: bool = sqlx::query_scalar(
                "SELECT NOT EXISTS (SELECT 1 FROM m_files.nodes n \
                   LEFT JOIN m_photos.sidecar_files s ON s.file_id = n.id \
                    AND s.content_version = n.content_version AND s.full_name = n.name \
                   WHERE n.name LIKE '%.xmp' AND s.file_id IS NULL) \
                 AND NOT EXISTS (SELECT 1 FROM core.jobs WHERE kind = 'photos.extract' \
                   AND state::text IN ('scheduled', 'pending', 'running'))",
            )
            .fetch_one(&mut admin)
            .await
            .unwrap();
            if settled {
                break;
            }
            assert!(started.elapsed() < DEADLINE, "Photos did not settle");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let path = format!("/api/photos/v1/assets/{asset}");
        let read = self.f.rest(&self.owner, "GET", &path, None);
        assert_eq!(read.status, 200, "{}", read.text);
        read.body["description"].as_str().map(str::to_owned)
    }
}

/// A picture whose own EXIF names `model`, which also keeps it apart from the others.
fn photo(model: &str) -> Vec<u8> {
    heic_with_exif(&tiff(
        vec![(tag::MODEL, TiffValue::Ascii(model.to_owned()))],
        vec![(
            tag::DATE_TIME_ORIGINAL,
            TiffValue::Ascii("2024:07:15 12:00:00".into()),
        )],
        vec![],
    ))
}

/// An XMP file that states every detail Photos takes from one.
fn full_xmp(text: &str) -> String {
    xmp(text, false).replace(
        "<dc:description>",
        "<exif:DateTimeOriginal xmlns:exif=\"http://ns.adobe.com/exif/1.0/\">2001-02-03T04:05:06</exif:DateTimeOriginal>\
         <exif:GPSLatitude xmlns:exif=\"http://ns.adobe.com/exif/1.0/\">10,30.0N</exif:GPSLatitude>\
         <exif:GPSLongitude xmlns:exif=\"http://ns.adobe.com/exif/1.0/\">20,30.0E</exif:GPSLongitude>\
         <xmp:Rating xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">1</xmp:Rating><dc:description>",
    )
}

fn local(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_link_never_gets_ahead_of_the_owners_details() {
    let w = World::new().await;
    let (ours, theirs) = (xmp(OURS, true), xmp(THEIRS, false));

    let after = w.album().await;
    w.dav(&after, "IMG_1.HEIC.xmp", ours.as_bytes());
    assert_eq!(w.caption(after.asset).await.as_deref(), Some(OURS));
    w.submit(&after, "IMG_1.xmp", theirs.as_bytes());
    assert_eq!(
        w.caption(after.asset).await.as_deref(),
        Some(OURS),
        "link last"
    );

    let before = w.album().await;
    w.submit(&before, "IMG_1.xmp", theirs.as_bytes());
    w.caption(before.asset).await;
    w.dav(&before, "IMG_1.HEIC.xmp", ours.as_bytes());
    assert_eq!(
        w.caption(before.asset).await.as_deref(),
        Some(OURS),
        "link first"
    );

    // A new name or a copy does not make the owner its writer.
    let nodes = w.f.rest(
        &w.owner,
        "GET",
        &format!("/api/files/v1/folders/{}/children", local(&after.id)),
        None,
    );
    let item = |name: &str| {
        let items = nodes.body["items"].as_array().unwrap();
        items.iter().find(|item| item["name"] == name).unwrap()["id"].clone()
    };
    let sent = item("IMG_1.xmp");
    let path = format!("/api/files/v1/nodes/{}", local(sent.as_str().unwrap()));
    for name in ["other.xmp", "IMG_1.xmp"] {
        let renamed = w.call(&w.owner, "PATCH", &path, json!({ "name": name }));
        assert_eq!(renamed.status, 200, "{}", renamed.text);
        assert_eq!(
            w.caption(after.asset).await.as_deref(),
            Some(OURS),
            "{name}"
        );
    }
    let elsewhere = w.album().await;
    w.move_sidecar(sent.as_str().unwrap(), &elsewhere).await;
    w.move_sidecar(sent.as_str().unwrap(), &after).await;
    assert_eq!(w.caption(after.asset).await.as_deref(), Some(OURS), "moved");
    let copy = w.call(
        &w.owner,
        "POST",
        &format!("/api/files/v1/nodes/{}/copy", local(&after.id)),
        json!({"parent": w.home, "name": "Copied"}),
    );
    assert_eq!(copy.status, 201, "{}", copy.text);
    let copied = w.asset_in("Copied").await;
    assert_eq!(w.caption(copied).await.as_deref(), Some(OURS), "copied");

    // Only new content from someone who may edit does.
    let editor = w.sharee(&after, "editor").await;
    let blob = w.blob(&editor, &xmp("Rewritten", false));
    let path = format!(
        "/api/files/v1/files/{}/content",
        local(sent.as_str().unwrap())
    );
    let rewritten = w.call(&editor, "PUT", &path, json!({ "blob": blob }));
    assert_eq!(rewritten.status, 200, "{}", rewritten.text);
    assert_eq!(w.caption(after.asset).await.as_deref(), Some("Rewritten"));
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn whoever_may_edit_the_folder_gets_ahead_and_a_viewer_does_not() {
    let w = World::new().await;
    let ours = xmp(OURS, true);

    let own = w.album().await;
    w.dav(&own, "IMG_1.HEIC.xmp", ours.as_bytes());
    w.dav(&own, "IMG_1.xmp", xmp("On my computer", false).as_bytes());
    assert_eq!(
        w.caption(own.asset).await.as_deref(),
        Some("On my computer")
    );

    let shared = w.album().await;
    w.dav(&shared, "IMG_1.HEIC.xmp", ours.as_bytes());
    let viewer = w.sharee(&shared, "viewer").await;
    let refused = w.create(&viewer, &shared, "IMG_1.xmp", &xmp(THEIRS, false));
    assert_eq!(refused.status, 403, "{}", refused.text);
    assert_eq!(w.caption(shared.asset).await.as_deref(), Some(OURS));
    let editor = w.sharee(&shared, "editor").await;
    let made = w.create(&editor, &shared, "IMG_1.xmp", &xmp("An editor", false));
    assert_eq!(made.status, 201, "{}", made.text);
    assert_eq!(w.caption(shared.asset).await.as_deref(), Some("An editor"));
    w.f.stop().await;
}

/// After a restore, new files start at the version floor, far above 1.
#[tokio::test(flavor = "multi_thread")]
async fn a_raised_version_floor_does_not_put_an_upload_link_ahead() {
    let w = World::new().await;
    let mut admin = sqlx::PgConnection::connect(w.f.admin_url()).await.unwrap();
    sqlx::query("SELECT setval('core.version_floor', 1700000000000000)")
        .execute(&mut admin)
        .await
        .unwrap();
    let album = w.album().await;
    w.dav(&album, "IMG_1.HEIC.xmp", xmp(OURS, true).as_bytes());
    w.submit(&album, "IMG_1.xmp", xmp(THEIRS, false).as_bytes());
    assert_eq!(w.caption(album.asset).await.as_deref(), Some(OURS));
    let version: i64 =
        sqlx::query_scalar("SELECT content_version FROM m_files.nodes WHERE name = 'IMG_1.xmp'")
            .fetch_one(&mut admin)
            .await
            .unwrap();
    assert!(version > 1, "the floor did not apply: {version}");
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_from_an_upload_link_changes_no_photo_it_did_not_bring() {
    let w = World::new().await;
    let theirs = full_xmp(THEIRS);
    let album = w.album().await;
    let before = w.details(album.asset).await;

    w.submit(&album, "IMG_1.HEIC.xmp", theirs.as_bytes());
    assert_eq!(w.details(album.asset).await, before, "sent");
    let sent = w.file(&album.id, "IMG_1.HEIC.xmp").expect("stays in Files");
    let node = format!("/api/files/v1/nodes/{}", local(&sent));

    let renamed = w.call(&w.owner, "PATCH", &node, json!({"name": "IMG_1.xmp"}));
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    assert_eq!(w.details(album.asset).await, before, "renamed");

    let other = w.album().await;
    let untouched = w.details(other.asset).await;
    for (to, expected) in [(&other, &untouched), (&album, &before)] {
        w.move_sidecar(&sent, to).await;
        assert_eq!(&w.details(to.asset).await, expected, "moved");
    }

    let copy = json!({"parent": other.id, "name": "IMG_1.HEIC.xmp"});
    let copied = w.call(&w.owner, "POST", &format!("{node}/copy"), copy);
    assert_eq!(copied.status, 201, "{}", copied.text);
    assert_eq!(w.details(other.asset).await, untouched, "copied");

    let trashed = w.f.rest(&w.owner, "DELETE", &node, None);
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    let restore = format!("/api/files/v1/trash/{}/restore", local(&sent));
    let restored = w.call(&w.owner, "POST", &restore, json!({}));
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(w.details(album.asset).await, before, "restored");

    // New content from someone who may edit counts; the old version still does not.
    w.dav(&album, "IMG_1.xmp", full_xmp("Mine").as_bytes());
    let mine = w.details(album.asset).await;
    assert_eq!(mine["description"], "Mine");
    assert_eq!(mine["rating"], 1);
    let versions = format!("/api/files/v1/files/{}/versions", local(&sent));
    for (expected, step) in [(&before, "\"link\""), (&mine, "\"owner\"")] {
        let list = w.f.rest(&w.owner, "GET", &versions, None).body;
        let headers = [
            ("If-Match", list["content_etag"].as_str().unwrap()),
            ("Idempotency-Key", step),
        ];
        let path = format!("{versions}/{}/restore", list["previous"]["version"]);
        let auth = format!("Bearer {}", w.owner);
        let swapped = w.bytes(&auth, "POST", &path, &headers, b"");
        assert_eq!(swapped.status, 200, "{}", swapped.text);
        assert_eq!(&w.details(album.asset).await, expected, "{step}");
    }

    // The file may also be there before the photo.
    let early = w.empty_album();
    w.submit(&early, "IMG_1.HEIC.xmp", theirs.as_bytes());
    w.dav(&early, "IMG_1.HEIC", &photo("Camera"));
    let asset = w.asset_in(&early.name).await;
    assert_eq!(w.details(asset).await["description"], Value::Null, "first");
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guests_picture_keeps_the_details_that_came_with_it() {
    let w = World::new().await;
    let album = w.empty_album();
    w.submit(&album, "IMG_1.HEIC", &photo("Guest"));
    w.submit(
        &album,
        "IMG_1.HEIC.xmp",
        full_xmp("From the guest").as_bytes(),
    );
    let asset = w.asset_in(&album.name).await;
    assert_eq!(w.caption(asset).await.as_deref(), Some("From the guest"));

    let copy = json!({"parent": w.home, "name": "Kept"});
    let path = format!("/api/files/v1/nodes/{}/copy", local(&album.id));
    let copied = w.call(&w.owner, "POST", &path, copy);
    assert_eq!(copied.status, 201, "{}", copied.text);
    let kept = w.asset_in("Kept").await;
    assert_eq!(w.caption(kept).await.as_deref(), Some("From the guest"));

    // Another link does not reach that picture; the owner does.
    let album = w.empty_album();
    w.submit(&album, "IMG_1.HEIC", &photo("Another guest"));
    let asset = w.asset_in(&album.name).await;
    let other = w.upload_link(&album.id);
    w.submit_with(
        &other,
        &album,
        "IMG_1.HEIC.xmp",
        full_xmp(THEIRS).as_bytes(),
    );
    assert_eq!(w.caption(asset).await, None);
    w.dav(&album, "IMG_1.xmp", xmp("The owner", false).as_bytes());
    assert_eq!(w.caption(asset).await.as_deref(), Some("The owner"));

    // Nor does a guest's picture take the file that belongs to the owner's.
    let album = w.album().await;
    w.dav(&album, "IMG_1.xmp", xmp("The owner", false).as_bytes());
    assert_eq!(w.caption(album.asset).await.as_deref(), Some("The owner"));
    w.submit(&album, "IMG_1.AVIF", &photo("Look-alike"));
    let guest = w.asset_of(&album.name, "IMG_1.AVIF").await;
    assert_eq!(w.caption(guest).await, None);
    assert_eq!(w.caption(album.asset).await.as_deref(), Some("The owner"));

    // A file that came with the guest's picture goes to the owner's once the owner rewrites it.
    let album = w.album().await;
    w.submit(&album, "IMG_1.AVIF", &photo("Beside"));
    let guest = w.asset_of(&album.name, "IMG_1.AVIF").await;
    w.submit(&album, "IMG_1.xmp", xmp(THEIRS, false).as_bytes());
    assert_eq!(w.caption(guest).await.as_deref(), Some(THEIRS));
    assert_eq!(w.caption(album.asset).await, None);
    w.dav(&album, "IMG_1.xmp", xmp("The owner", false).as_bytes());
    assert_eq!(w.caption(album.asset).await.as_deref(), Some("The owner"));
    assert_eq!(w.caption(guest).await, None);
    w.f.stop().await;
}
