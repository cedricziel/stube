//! What a guest's files may change in a music library. Real: the uploads over `WebDAV` and an
//! upload link, copies, moves, the trash and versions in Files, their events, and the index,
//! album and artwork jobs of Music. A moved folder is in the ingest tests of `stube-music`: Files
//! does not send `old_path` yet (files task 38.1).
#![cfg(all(feature = "files", feature = "music"))]
#![expect(clippy::unwrap_used, reason = "integration setup errors fail the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use parity::{Fixture, Reply, request_bytes};
use serde_json::{Value, json};
use stube_identity::clock::SystemClock;
use stube_identity::tokens::app_passwords::{AppPasswords, NewAppPassword};
use stube_sdk::db::sqlx::{self, Connection as _, PgConnection};
use uuid::Uuid;

const SCOPES: &str = "core:read core:write files:read files:write music:read";
const DEADLINE: Duration = Duration::from_secs(60);
const OURS: i32 = 8;
const THEIRS: i32 = 9;

/// Whether Music knows every track and cover as Files has it and has no job left.
const SETTLED: &str = "SELECT NOT EXISTS (SELECT 1 FROM m_files.nodes n \
       JOIN m_files.nodes p ON p.household_id = n.household_id AND p.id = n.parent_id \
       LEFT JOIN (SELECT file_id, file_version, folder_path, trashed_at FROM m_music.tracks \
                  UNION ALL \
                  SELECT file_id, file_version, folder_path, trashed_at FROM m_music.folder_images) m \
         ON m.file_id = n.id AND m.file_version = n.version \
        AND (m.trashed_at IS NULL) = (n.trashed_at IS NULL AND p.trashed_at IS NULL) \
        AND (m.trashed_at IS NOT NULL OR m.folder_path = p.name) \
       WHERE n.name ~ '\\.(flac|png)$' AND m.file_id IS NULL) \
     AND NOT EXISTS (SELECT 1 FROM core.jobs \
       WHERE (kind LIKE 'music.%' OR kind = 'files.subtree-sync') \
       AND state::text IN ('scheduled', 'pending', 'running'))";

struct World {
    f: Fixture,
    owner: String,
    basic: String,
    home: String,
}

impl World {
    async fn new() -> Self {
        let f = Fixture::with_modules_and_env(
            vec![
                Box::new(stube_files::Files::default()),
                Box::new(stube_music::Music::default()),
            ],
            &[
                ("STUBE_MODULES__FILES__ENABLED", "true"),
                ("STUBE_MODULES__MUSIC__ENABLED", "true"),
            ],
        )
        .await;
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

    fn send(
        &self,
        auth: &str,
        method: &str,
        path: &str,
        extra: &[(&str, &str)],
        body: &[u8],
    ) -> Reply {
        let length = body.len().to_string();
        let headers: Vec<_> = [("Authorization", auth), ("Content-Length", length.as_str())]
            .iter()
            .chain(extra)
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        request_bytes(&self.f.addr, method, path, &headers, body)
    }

    /// `path` from the owner's computer, new or in place of the old content.
    fn dav(&self, path: &str, body: &[u8]) {
        let auth = format!("Basic {}", self.basic);
        let put = self.send(&auth, "PUT", &format!("/dav/files/home/{path}"), &[], body);
        assert!(matches!(put.status, 201 | 204), "{path}: {}", put.text);
    }

    fn folder(&self, name: &str) -> String {
        let folder = json!({"parent": self.home, "name": name});
        let folder = self.call("POST", "/api/files/v1/folders", folder, 201);
        folder["id"].as_str().unwrap().to_owned()
    }

    /// A new upload link's token for `folder`.
    fn link(&self, folder: &str) -> String {
        let link = json!({"object": folder, "role": "uploader"});
        let link = self.call("POST", "/api/v1/share-links", link, 201);
        let token = json!({"token": link["token"]});
        let path = "/api/v1/share-links/redeem";
        let redeemed = self.f.rest_anonymous("POST", path, Some(token));
        assert_eq!(redeemed.status, 200, "{}", redeemed.text);
        redeemed.body["access_token"].as_str().unwrap().to_owned()
    }

    /// `name` in `folder` through `link`.
    fn submit(&self, link: &str, folder: &str, name: &str, body: &[u8]) {
        let path = format!("/api/files/v1/submissions/{}?name={name}", local(folder));
        let sent = self.send(&format!("Bearer {link}"), "POST", &path, &[], body);
        assert_eq!(sent.status, 204, "{}", sent.text);
    }

    /// The global ID of the file `name` in `folder`.
    fn file(&self, folder: &str, name: &str) -> String {
        let path = format!("/api/files/v1/folders/{}/children", local(folder));
        let nodes = self.f.rest(&self.owner, "GET", &path, None);
        let items = nodes.body["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["name"] == name).unwrap();
        item["id"].as_str().unwrap().to_owned()
    }

    async fn settled(&self) -> PgConnection {
        let started = Instant::now();
        let mut admin = PgConnection::connect(self.f.admin_url()).await.unwrap();
        while !sqlx::query_scalar::<_, bool>(SETTLED)
            .fetch_one(&mut admin)
            .await
            .unwrap()
        {
            assert!(started.elapsed() < DEADLINE, "Music did not settle");
            // A picture job that meets another one waits half a minute; not here. Without that
            // pause its attempts would run out before the other one ends, so none is counted.
            sqlx::query("UPDATE core.jobs SET run_at = now(), attempt = 0 WHERE state = 'scheduled' AND kind LIKE 'music.%'")
                .execute(&mut admin)
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        admin
    }

    /// The width of the picture that the album `title` shows, in any capitals, which names the
    /// picture.
    async fn cover(&self, title: &str) -> Option<i32> {
        let mut admin = self.settled().await;
        sqlx::query_scalar(
            "SELECT w.width FROM m_music.albums a LEFT JOIN m_music.artwork w \
               ON w.household_id = a.household_id AND w.id = a.artwork_id WHERE lower(a.title) = lower($1)",
        )
        .bind(title)
        .fetch_one(&mut admin)
        .await
        .unwrap()
    }

    async fn album_id(&self, title: &str) -> Uuid {
        let mut admin = self.settled().await;
        sqlx::query_scalar("SELECT id FROM m_music.albums WHERE title = $1")
            .bind(title)
            .fetch_one(&mut admin)
            .await
            .unwrap()
    }

    /// The album `id` as the owner's app shows it, without its tracks: their number, and the rest.
    async fn album(&self, id: Uuid) -> (Value, Value) {
        self.settled().await;
        let path = format!("/api/music/v1/albums/stube:music:album:{id}");
        let read = self.f.rest(&self.owner, "GET", &path, None);
        assert_eq!(read.status, 200, "{}", read.text);
        let mut album = read.body;
        album["duration_ms"].take();
        for disc in album["discs"].as_array_mut().unwrap() {
            disc["tracks"].take();
        }
        (album["track_count"].take(), album)
    }
}

fn local(id: &str) -> &str {
    id.rsplit(':').next().unwrap()
}

fn node(id: &str) -> String {
    format!("/api/files/v1/nodes/{}", local(id))
}

fn cover(width: i32) -> Vec<u8> {
    let image = image::DynamicImage::new_rgb8(width.unsigned_abs(), 1);
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// A FLAC file with these Vorbis comments, such as `ALBUM=Songs`.
fn song(comments: &[&str]) -> Vec<u8> {
    fn length(bytes: &[u8]) -> [u8; 4] {
        u32::try_from(bytes.len()).unwrap().to_le_bytes()
    }
    let mut block = length(b"stube").to_vec();
    block.extend(b"stube");
    block.extend(u32::try_from(comments.len()).unwrap().to_le_bytes());
    for comment in comments {
        block.extend(length(comment.as_bytes()));
        block.extend(comment.as_bytes());
    }
    let mut stream_info = [0_u8; 34];
    stream_info[0..2].copy_from_slice(&4096_u16.to_be_bytes());
    stream_info[2..4].copy_from_slice(&4096_u16.to_be_bytes());
    let properties = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 0xac44;
    stream_info[10..18].copy_from_slice(&properties.to_be_bytes());
    let mut file = b"fLaC\x00\x00\x00\x22".to_vec();
    file.extend(stream_info);
    file.push(0x84);
    file.extend(&u32::try_from(block.len()).unwrap().to_be_bytes()[1..]);
    file.extend(block);
    file
}

/// One test and one server: Music keeps its context for the whole process.
#[tokio::test(flavor = "multi_thread")]
async fn files_from_an_upload_link_change_only_the_albums_they_came_with() {
    let w = World::new().await;
    a_cover_changes_no_album_it_did_not_come_with(&w).await;
    songs_and_a_cover_through_one_link_make_an_album(&w).await;
    the_owners_song_comes_back_from_the_trash(&w).await;
    a_song_joins_an_album_and_changes_nothing_else(&w).await;
    a_restored_song_is_found_again(&w).await;
    music_catches_up_with_files_changed_while_it_was_off(&w).await;
    w.f.stop().await;
}

async fn a_cover_changes_no_album_it_did_not_come_with(w: &World) {
    let folder = w.folder("Mine");
    let link = w.link(&folder);
    w.dav("Mine/song.flac", &song(&["ALBUM=Mine", "ALBUMARTIST=Band"]));
    w.dav("Mine/folder.png", &cover(OURS));
    assert_eq!(w.cover("Mine").await, Some(OURS));

    w.submit(&link, &folder, "cover.png", &cover(THEIRS));
    assert_eq!(w.cover("Mine").await, Some(OURS), "sent");
    let sent = w.file(&folder, "cover.png");

    for name in ["front.png", "cover.png"] {
        w.call("PATCH", &node(&sent), json!({ "name": name }), 200);
        assert_eq!(w.cover("Mine").await, Some(OURS), "renamed to {name}");
    }

    let other = w.folder("Other");
    w.dav(
        "Other/song.flac",
        &song(&["ALBUM=Other", "ALBUMARTIST=Band"]),
    );
    for parent in [&other, &folder] {
        w.call("PATCH", &node(&sent), json!({ "parent": parent }), 200);
        assert_eq!(w.cover("Other").await, None, "moved");
        assert_eq!(w.cover("Mine").await, Some(OURS), "moved");
    }

    let copy = json!({"parent": other, "name": "cover.png"});
    w.call("POST", &format!("{}/copy", node(&sent)), copy, 201);
    assert_eq!(w.cover("Other").await, None, "copied");

    let trashed = w.f.rest(&w.owner, "DELETE", &node(&sent), None);
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    let restore = format!("/api/files/v1/trash/{}/restore", local(&sent));
    w.call("POST", &restore, json!({}), 200);
    assert_eq!(w.cover("Mine").await, Some(OURS), "restored");

    // New content from the owner counts; the guest's version still does not.
    w.dav("Mine/cover.png", &cover(7));
    assert_eq!(w.cover("Mine").await, Some(7), "replaced");
    let versions = format!("/api/files/v1/files/{}/versions", local(&sent));
    let list = w.f.rest(&w.owner, "GET", &versions, None).body;
    let restore = format!("{versions}/{}/restore", list["previous"]["version"]);
    let headers = [
        ("If-Match", list["content_etag"].as_str().unwrap()),
        ("Idempotency-Key", "\"restore\""),
    ];
    let restored = w.send(
        &format!("Bearer {}", w.owner),
        "POST",
        &restore,
        &headers,
        b"",
    );
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(w.cover("Mine").await, Some(OURS), "version restored");
}

async fn songs_and_a_cover_through_one_link_make_an_album(w: &World) {
    let folder = w.folder("Party");
    let link = w.link(&folder);
    let party = song(&["ALBUM=Party", "ALBUMARTIST=Guests"]);
    w.submit(&link, &folder, "song.flac", &party);
    w.submit(&w.link(&folder), &folder, "cover.png", &cover(THEIRS));
    assert_eq!(w.cover("Party").await, None, "another link");
    w.submit(&link, &folder, "folder.png", &cover(6));
    assert_eq!(w.cover("Party").await, Some(6), "the same link");

    let copy = json!({"parent": w.home, "name": "Copied"});
    w.call("POST", &format!("{}/copy", node(&folder)), copy, 201);
    assert_eq!(w.cover("Party").await, Some(6), "copied");
}

/// While the owner's song is in the trash, the album is the guest's; after that it is as before.
async fn the_owners_song_comes_back_from_the_trash(w: &World) {
    let folder = w.folder("Back");
    w.dav("Back/song.flac", &song(&["ALBUM=Back", "ALBUMARTIST=Trio"]));
    w.dav("Back/folder.png", &cover(OURS));
    let inbox = w.folder("Sent back");
    let link = w.link(&inbox);
    let theirs = song(&[
        "ALBUM=BACK",
        "ALBUMARTIST=TRIO",
        "DATE=1950",
        "COMPILATION=1",
    ]);
    w.submit(&link, &inbox, "song.flac", &theirs);
    w.submit(&link, &inbox, "cover.png", &cover(THEIRS));
    assert_eq!(w.cover("Back").await, Some(OURS), "sent");
    let id = w.album_id("Back").await;
    let before = w.album(id).await;
    assert_eq!(before.1["title"], "Back");

    // A folder goes to the trash with all its files, each in an event of its own.
    let ours = w.file(&folder, "song.flac");
    for trashed in [&ours, &folder] {
        let gone = w.f.rest(&w.owner, "DELETE", &node(trashed), None);
        assert_eq!(gone.status, 204, "{}", gone.text);
        assert_eq!(w.cover("Back").await, Some(THEIRS), "{trashed} trashed");
        assert_eq!(w.album(id).await.1["title"], "BACK", "{trashed} trashed");
        let restore = format!("/api/files/v1/trash/{}/restore", local(trashed));
        w.call("POST", &restore, json!({}), 200);
        assert_eq!(w.cover("Back").await, Some(OURS), "{trashed} restored");
        assert_eq!(w.album(id).await, before, "{trashed} restored");
    }
}

async fn a_song_joins_an_album_and_changes_nothing_else(w: &World) {
    let ours = song(&[
        "ALBUM=Songs",
        "ALBUMARTIST=Duo",
        "DATE=2001",
        "TRACKNUMBER=2",
    ]);
    let theirs = song(&[
        "ALBUM=SONGS",
        "ALBUMARTIST=DUO",
        "DATE=1950",
        "TRACKNUMBER=1",
        "DISCSUBTITLE=Theirs",
        "COMPILATION=1",
    ]);
    w.folder("Songs");
    w.dav("Songs/two.flac", &ours);
    let id = w.album_id("Songs").await;
    let (_, before) = w.album(id).await;
    assert_eq!(before["title"], "Songs");

    // Another folder is enough: the tags name the album.
    let inbox = w.folder("Inbox");
    let link = w.link(&inbox);
    w.submit(&link, &inbox, "one.flac", &theirs);
    assert_eq!(w.album(id).await, (json!(2), before.clone()), "sent");
    let path = format!("/api/music/v1/albums/stube:music:album:{id}");
    let refused = w.f.rest(&link, "GET", &path, None);
    assert!(
        matches!(refused.status, 401 | 403 | 404),
        "a guest reads no album: {}",
        refused.text
    );

    let sent = w.file(&inbox, "one.flac");
    w.call("PATCH", &node(&sent), json!({"name": "0.flac"}), 200);
    assert_eq!(w.album(id).await, (json!(2), before.clone()), "renamed");
    let copy = json!({"parent": w.home, "name": "Copy"});
    w.call("POST", &format!("{}/copy", node(&inbox)), copy, 201);
    assert_eq!(w.album(id).await, (json!(3), before.clone()), "copied");
    let trashed = w.f.rest(&w.owner, "DELETE", &node(&sent), None);
    assert_eq!(trashed.status, 204, "{}", trashed.text);
    assert_eq!(w.album(id).await, (json!(2), before.clone()), "trashed");
    let restore = format!("/api/files/v1/trash/{}/restore", local(&sent));
    w.call("POST", &restore, json!({}), 200);
    assert_eq!(w.album(id).await, (json!(3), before), "restored");
}

async fn a_restored_song_is_found_again(w: &World) {
    let folder = w.folder("Found");
    w.dav("Found/comet.flac", &song(&["TITLE=comet", "ALBUM=Found"]));
    let owner = [w.owner.as_str()];
    see(w, &owner, &["comet"], &["comet"]).await;
    let file = w.file(&folder, "comet.flac");
    let gone = w.f.rest(&w.owner, "DELETE", &node(&file), None);
    assert_eq!(gone.status, 204, "{}", gone.text);
    see(w, &owner, &["comet"], &[]).await;
    let path = format!("/api/files/v1/trash/{}/restore", local(&file));
    w.call("POST", &path, json!({}), 200);
    see(w, &owner, &["comet"], &["comet"]).await;
}

async fn music_catches_up_with_files_changed_while_it_was_off(w: &World) {
    let folder = w.folder("Off");
    let names = ["deleted", "trashed", "restored", "kept"];
    for name in names {
        let title = format!("TITLE={name}");
        w.dav(&format!("Off/{name}.flac"), &song(&[&title, "ALBUM=Off"]));
    }
    let mut admin = w.settled().await;
    sqlx::query("UPDATE core.memberships SET role = 'admin' WHERE household_id = $1")
        .bind(w.f.home)
        .execute(&mut admin)
        .await
        .unwrap();
    let friend = w.f.new_member().await;
    let subject = format!("stube:core:account:{}", friend.uuid());
    let share = json!({"object": folder, "role": "viewer", "subject": subject});
    w.call("POST", "/api/v1/shares", share, 201);
    let friend = w.f.token_for(friend, "user", SCOPES, "/api");
    let both = [w.owner.as_str(), friend.as_str()];
    let [deleted, trashed, restored, _] =
        names.map(|name| w.file(&folder, &format!("{name}.flac")));
    let trash = |file: &str| {
        let gone = w.f.rest(&w.owner, "DELETE", &node(file), None);
        assert_eq!(gone.status, 204, "{}", gone.text);
    };
    let restore = |file: &str| {
        let path = format!("/api/files/v1/trash/{}/restore", local(file));
        w.call("POST", &path, json!({}), 200);
    };
    let switch = |on: bool| {
        let path = "/api/v1/household/modules/music";
        w.call("PUT", path, json!({ "enabled": on }), 200);
    };
    trash(&restored);
    see(w, &both, &names, &["deleted", "kept", "trashed"]).await;

    switch(false);
    trash(&deleted);
    trash(&trashed);
    restore(&restored);
    let path = format!("/api/files/v1/trash/{}", local(&deleted));
    let purged = w.f.rest(&w.owner, "DELETE", &path, None);
    assert!(matches!(purged.status, 202 | 204), "{}", purged.text);
    // Until the events have passed Music by.
    let started = Instant::now();
    while sqlx::query_scalar::<_, Option<bool>>(
        "SELECT bool_or(e.subject = $1 AND e.type = 'dev.stube.files.file.deleted') \
                AND bool_and(coalesce(e.position <= l.position, false)) \
         FROM core.events e JOIN core.event_lanes l USING (household_id) \
         WHERE l.subscriber = 'music.files-live' AND e.module = 'files'",
    )
    .bind(&deleted)
    .fetch_one(&mut admin)
    .await
    .unwrap()
        != Some(true)
    {
        assert!(started.elapsed() < DEADLINE, "Files did not publish");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    switch(true);
    see(w, &both, &names, &["kept", "restored"]).await;
    restore(&trashed);
    see(w, &both, &names, &["kept", "restored", "trashed"]).await;
}

/// Waits until each of `people` has just `titles` of the songs named `all`, both in their
/// library and in search.
async fn see(w: &World, people: &[&str], all: &[&str], titles: &[&str]) {
    let seen = |who: &str| {
        let list =
            w.f.rest(who, "GET", "/api/music/v1/tracks?limit=200", None)
                .body;
        let listed: Vec<&str> = (list["items"].as_array().into_iter().flatten())
            .filter_map(|track| track["title"].as_str())
            .collect();
        all.iter()
            .map(|title| {
                let path = format!("/api/v1/search?mode=lexical&type=music/track&query={title}");
                let found = w.f.rest(who, "GET", &path, None).body;
                let found = found["items"].as_array().is_some_and(|f| !f.is_empty());
                ((*title).to_owned(), listed.contains(title), found)
            })
            .collect::<Vec<_>>()
    };
    let started = Instant::now();
    for who in people {
        loop {
            let now = seen(who);
            let right = |(title, listed, found): &(String, bool, bool)| {
                let wanted = titles.contains(&title.as_str());
                (*listed, *found) == (wanted, wanted)
            };
            if now.iter().all(right) {
                break;
            }
            assert!(started.elapsed() < DEADLINE, "{now:?}, not {titles:?}");
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}
