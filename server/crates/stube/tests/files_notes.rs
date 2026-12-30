//! Notes that several people and an assistant change (notes-daily-use D5). The page of a note
//! ticks a checkbox through the upload and content routes; these are its requests. And a folder
//! of notes that comes in from another notes app and goes out as a ZIP.
#![cfg(feature = "files")]
#![expect(clippy::unwrap_used, reason = "failed fixture setup fails the test")]

#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[expect(dead_code, reason = "helpers the other test binaries use")]
#[path = "common/notes.rs"]
mod notes;
#[path = "parity/mod.rs"]
mod parity;

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read as _};
use std::time::{Duration, Instant};

use notes::{Notes, local};
use parity::{Reply, request_bytes};
use serde_json::{Value, json};
use zip::ExtraField;

impl Notes {
    fn read(&self, agent: &str, id: &str) -> (String, String) {
        let read = self.f.mcp_call(agent, "files_read", &json!({"id": id}));
        let read = read.structured();
        let text = |name: &str| read[name].as_str().unwrap().to_owned();
        (text("content"), text("content_etag"))
    }

    /// Saves `text` as the page does.
    fn tick(&self, token: &str, id: &str, etag: &str, text: &str, key: &str) -> Reply {
        let headers = [
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
        ];
        let bytes = Some(text);
        let upload = self
            .f
            .rest_with_headers(token, "POST", "/api/v1/uploads", &headers, bytes);
        assert_eq!(upload.status, 201, "{}", upload.text);
        let body = json!({"blob": upload.body["blake3"], "media_type": "text/markdown"});
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", etag.to_owned()),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        let path = format!("/api/files/v1/files/{}/content", local(&json!(id)));
        self.f
            .rest_with_headers(token, "PUT", &path, &headers, Some(&body.to_string()))
    }

    fn versions(&self, id: &str) -> usize {
        let path = format!("/api/files/v1/files/{}/versions", local(&json!(id)));
        let reply = self.f.rest(&self.user, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        reply.body["items"].as_array().unwrap().len()
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_tick_and_files_replace_keep_each_others_change() {
    let n = Notes::new().await;
    let (partner, theirs, _) = n.other().await;
    let (viewer, looks, _) = n.other().await;
    let (_, stranger, _) = n.other().await;
    let id = n.note(&n.home, "Shop.md", "- [ ] Milk\n- [ ] Eggs\n");
    n.share(&id, partner, "editor");
    n.share(&id, viewer, "viewer");
    let (_, first) = n.read(&n.agent, &id);

    // The assistant adds a line while the partner has the list open.
    let added = "- [ ] Tea\n- [ ] Milk\n- [ ] Eggs\n";
    let args = json!({"id": id, "content": added, "if_match": first, "idempotency_key": "tea"});
    let replaced = n.f.mcp_call(&n.agent, "files_replace", &args);
    assert!(!replaced.structured().is_null(), "{}", replaced.text);
    let late = n.tick(&theirs, &id, &first, "- [x] Milk\n- [ ] Eggs\n", "late");
    assert_eq!(late.status, 412, "{}", late.text);
    assert_eq!(late.body["type"], "urn:stube:problem:precondition-failed");
    assert_eq!(n.read(&n.agent, &id).0, added);

    // The page ticks the line in the newer text. A second try with the same key is the same save.
    let (_, second) = n.read(&n.agent, &id);
    let ticked = added.replace("[ ] Milk", "[x] Milk");
    let before = n.versions(&id);
    for _ in 0..2 {
        let saved = n.tick(&theirs, &id, &second, &ticked, "milk");
        assert_eq!(saved.status, 200, "{}", saved.text);
    }
    assert_eq!(n.versions(&id), before + 1);
    let (text, third) = n.read(&n.agent, &id);
    assert_eq!(text, ticked);

    // And the assistant does not write over the tick.
    let args =
        json!({"id": id, "content": "- [ ] Tea\n", "if_match": second, "idempotency_key": "old"});
    let refused = n.f.mcp_call(&n.agent, "files_replace", &args);
    assert!(
        refused.text.contains("precondition-failed"),
        "{}",
        refused.text
    );

    for (token, status, kind) in [(&looks, 403, "forbidden"), (&stranger, 404, "not-found")] {
        let denied = n.tick(token, &id, &third, "- [x] Tea\n", kind);
        assert_eq!(denied.status, status, "{}", denied.text);
        assert_eq!(denied.body["type"], format!("urn:stube:problem:{kind}"));
    }
    assert_eq!(n.read(&n.agent, &id).0, ticked);
    n.f.stop().await;
}

/// A file of the export: its path, its bytes and when it was last changed, in seconds.
type Brought = (&'static str, &'static [u8], i64);

/// `é` as a Mac may write it, in two characters.
const CAFE: &str = "Cafe\u{301}";

const EXPORT: &[Brought] = &[
    (
        "Start here.md",
        "\u{feff}# Start\r\n\r\n[Bread](Rezepte%20f\u{fc}r%20G\u{e4}ste/Br\u{f6}tchen%20s\u{fc}\u{df}.md) \
         and [[Cafe\u{301}]]  \r\n![Map](Trips/2011/Map%20of%20K\u{f6}ln.png)\r\n"
            .as_bytes(),
        1_304_244_061,
    ),
    (
        "Rezepte f\u{fc}r G\u{e4}ste/Br\u{f6}tchen s\u{fc}\u{df}.md",
        "Flour, water. #recipe\n\n[Back](../Start%20here.md)".as_bytes(),
        1_306_922_402,
    ),
    ("Rezepte f\u{fc}r G\u{e4}ste/Caf\u{e9}.md", b"Beans\n", 1_306_922_403),
    ("Trips/2011/Cologne.md", b"![[Map of K\xc3\xb6ln.png]]\n", 951_782_400),
    (
        "Trips/2011/Map of Ko\u{308}ln.png",
        b"\x89PNG\r\n\x1a\n\x00\xff\xfe not text",
        1_293_840_001,
    ),
    ("Trips/Empty.md", b"", 1_293_840_002),
    (".settings/app.json", b"{\"theme\": \"dark\"}", 1_293_840_003),
    (".settings/Template.md", b"[[Caf\xc3\xa9]]", 1_293_840_004),
];

/// The names as Stube keeps them: a letter with its sign is one character.
fn kept(path: &str) -> String {
    path.replace("o\u{308}", "\u{f6}")
        .replace(CAFE, "Caf\u{e9}")
}

/// What a ZIP holds: the time and bytes of each file, and nothing for a folder.
type Unpacked = BTreeMap<String, Option<(i64, Vec<u8>)>>;

impl Notes {
    fn send(&self, token: &str, method: &str, path: &str, body: &[u8], kind: &str) -> Reply {
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Content-Length".to_owned(), body.len().to_string()),
            ("Content-Type".to_owned(), kind.to_owned()),
        ];
        if path == "/api/v1/uploads" {
            headers.push(("Upload-Complete".to_owned(), "?1".to_owned()));
            headers.push(("Upload-Length".to_owned(), body.len().to_string()));
        }
        request_bytes(&self.f.addr, method, path, &headers, body)
    }

    /// Adds one file as the window does for a chosen folder.
    fn add(&self, token: &str, parent: &str, name: &str, bytes: &[u8], at: i64) -> Reply {
        let sent = self.send(token, "POST", "/api/v1/uploads", bytes, "text/markdown");
        assert_eq!(sent.status, 201, "{}", sent.text);
        let at = time::OffsetDateTime::from_unix_timestamp(at).unwrap();
        let at = at
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap();
        let body = json!({"parent": parent, "name": name, "blob": sent.body["blake3"],
            "on_conflict": "rename", "modified_at": at});
        let path = "/api/files/v1/files";
        let body = body.to_string();
        self.send(token, "POST", path, body.as_bytes(), "application/json")
    }

    /// The folder of that name, made when it is not there.
    fn ensure(&self, parent: &str, name: &str) -> String {
        let body = json!({"parent": parent, "name": name});
        let path = "/api/files/v1/folders";
        let made = self.f.rest(&self.user, "POST", path, Some(body));
        let id = if made.status == 409 { "existing" } else { "id" };
        made.body[id].as_str().unwrap().to_owned()
    }

    /// Uploads the export into `root`. Answers the ID and the name of each file by its path.
    fn bring(&self, root: &str, export: &[Brought]) -> HashMap<&'static str, (String, String)> {
        let mut added = HashMap::new();
        for (path, bytes, at) in export {
            let mut parts: Vec<_> = path.split('/').collect();
            let name = parts.pop().unwrap();
            let parent = parts
                .iter()
                .fold(root.to_owned(), |parent, name| self.ensure(&parent, name));
            let made = self.add(&self.user, &parent, name, bytes, *at);
            assert_eq!(made.status, 201, "{path}: {}", made.text);
            let text = |field: &str| made.body[field].as_str().unwrap().to_owned();
            added.insert(*path, (text("id"), text("name")));
        }
        added
    }

    fn archive(&self, token: &str, folder: &str) -> Reply {
        let path = format!("/api/files/v1/folders/{}/archive", local(&json!(folder)));
        self.f.rest(token, "GET", &path, None)
    }

    fn unpacked(&self, folder: &str) -> Unpacked {
        let reply = self.archive(&self.user, folder);
        assert_eq!(reply.status, 200, "{}", reply.text);
        let bytes = if reply.headers.contains_key("transfer-encoding") {
            joined(&reply.bytes)
        } else {
            reply.bytes
        };
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        (0..zip.len())
            .map(|at| {
                let mut entry = zip.by_index(at).unwrap();
                let name = entry.name().unwrap().into_owned();
                if entry.is_dir() {
                    return (name, None);
                }
                let seconds = entry.extra_data_fields().find_map(|field| match field {
                    ExtraField::ExtendedTimestamp(time) => time.mod_time(),
                    _ => None,
                });
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                (name, Some((i64::from(seconds.unwrap()), bytes)))
            })
            .collect()
    }

    /// The names of the notes with a `[[link]]` to `id`, once `count` of them were read.
    async fn linked_from(&self, id: &str, count: usize) -> Vec<Value> {
        let path = format!("/api/files/v1/files/{}/note-links", local(&json!(id)));
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let reply = self.f.rest(&self.user, "GET", &path, None);
            let items = reply.body["linked_from"].as_array().unwrap();
            if items.len() >= count || Instant::now() > deadline {
                return items.iter().map(|item| item["name"].clone()).collect();
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// How many notes a rename of `id` would change.
    fn links_here(&self, id: &str) -> Value {
        let path = format!("/api/files/v1/files/{}/note-rename", local(&json!(id)));
        let body = json!({"name": "Another.md", "dry_run": true});
        let asked = self.f.rest(&self.user, "POST", &path, Some(body));
        assert_eq!(asked.status, 200, "{}", asked.text);
        asked.body["changed"].clone()
    }
}

/// The bytes of an answer sent in chunks.
fn joined(mut raw: &[u8]) -> Vec<u8> {
    let mut all = Vec::new();
    loop {
        let end = raw.windows(2).position(|pair| pair == b"\r\n").unwrap();
        let size = usize::from_str_radix(std::str::from_utf8(&raw[..end]).unwrap(), 16).unwrap();
        if size == 0 {
            return all;
        }
        all.extend_from_slice(&raw[end + 2..end + 2 + size]);
        raw = &raw[end + 2 + size + 2..];
    }
}

fn expected(export: &[Brought], folders: &[&str]) -> Unpacked {
    let files = export
        .iter()
        .map(|(path, bytes, at)| (kept(path), Some((*at, bytes.to_vec()))));
    let folders = folders.iter().map(|path| ((*path).to_owned(), None));
    files.chain(folders).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_export_comes_in_and_goes_out_unchanged() {
    let n = Notes::new().await;
    let root = n.folder(&n.home, "My notes");
    let added = n.bring(&root, EXPORT);
    n.ensure(&n.ensure(&root, "Trips"), "Later");
    let folders = [
        ".settings/",
        "Rezepte f\u{fc}r G\u{e4}ste/",
        "Trips/",
        "Trips/2011/",
        "Trips/Later/",
    ];
    assert_eq!(n.unpacked(&root), expected(EXPORT, &folders));

    // As a notebook it lists the notes with their dates, and not the settings.
    assert_eq!(n.mark(&n.user, &root).status, 201);
    let path = format!("/api/files/v1/notebooks/{}/notes", local(&json!(root)));
    let listed = n.f.rest(&n.user, "GET", &path, None);
    let mut notes: Vec<_> = listed.body["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["kind"] == "file")
        .map(|item| {
            let at = item["modified_at"].as_str().unwrap();
            (item["name"].as_str().unwrap(), &at[..19])
        })
        .collect();
    notes.sort_unstable();
    assert_eq!(
        notes,
        [
            ("Br\u{f6}tchen s\u{fc}\u{df}.md", "2011-06-01T10:00:02"),
            ("Caf\u{e9}.md", "2011-06-01T10:00:03"),
            ("Cologne.md", "2000-02-29T00:00:00"),
            ("Empty.md", "2011-01-01T00:00:02"),
            ("Start here.md", "2011-05-01T10:01:01"),
        ]
    );

    // A link leads to its note whichever way its letters are written.
    let id = |path: &str| added[path].0.as_str();
    let cafe = id("Rezepte f\u{fc}r G\u{e4}ste/Caf\u{e9}.md");
    assert_eq!(n.linked_from(cafe, 1).await, [json!("Start here.md")]);
    let bread = id("Rezepte f\u{fc}r G\u{e4}ste/Br\u{f6}tchen s\u{fc}\u{df}.md");
    assert_eq!(n.links_here(bread), 1);
    assert_eq!(n.links_here(id("Start here.md")), 1);

    // Reading, listing and asking changed nothing.
    assert_eq!(n.unpacked(&root), expected(EXPORT, &folders));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_taken_name_gets_a_number_and_nothing_is_overwritten() {
    let n = Notes::new().await;
    let root = n.folder(&n.home, "My notes");
    let first: &[Brought] = &[
        ("Plan.md", b"One\n", 1_293_840_000),
        ("Trips/A.md", b"Lake\n", 1_293_840_001),
    ];
    n.bring(&root, first);
    // Names that differ only in case are one name, for a folder too.
    let second: &[Brought] = &[
        ("plan.md", b"Two\n", 1_293_840_002),
        ("trips/A.md", b"Lake\n", 1_293_840_003),
        ("trips/B.md", b"Sea\n", 1_293_840_004),
    ];
    let added = n.bring(&root, second);
    assert_eq!(added["plan.md"].1, "plan (1).md");
    assert_eq!(added["trips/A.md"].1, "A (1).md");
    let all: &[Brought] = &[
        first[0],
        first[1],
        ("plan (1).md", b"Two\n", 1_293_840_002),
        ("Trips/A (1).md", b"Lake\n", 1_293_840_003),
        ("Trips/B.md", b"Sea\n", 1_293_840_004),
    ];
    assert_eq!(n.unpacked(&root), expected(all, &["Trips/"]));
    n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_access_nothing_moves() {
    let n = Notes::new().await;
    let (viewer, looks, _) = n.other().await;
    let (_, stranger, _) = n.other().await;
    let root = n.folder(&n.home, "My notes");
    n.bring(&root, &EXPORT[..2]);
    n.share(&root, viewer, "viewer");
    let before = n.unpacked(&root);

    for (token, status, kind) in [(&looks, 403, "forbidden"), (&stranger, 404, "not-found")] {
        let refused = n.add(token, &root, "Mine.md", b"Mine\n", 1_293_840_000);
        assert_eq!(refused.status, status, "{}", refused.text);
        assert_eq!(refused.body["type"], format!("urn:stube:problem:{kind}"));
        let body = json!({"parent": root, "name": "Mine"});
        let refused = n.f.rest(token, "POST", "/api/files/v1/folders", Some(body));
        assert_eq!(refused.status, status, "{}", refused.text);
    }
    let refused = n.archive(&stranger, &root);
    assert_eq!(refused.status, 404);
    assert_eq!(refused.body["type"], "urn:stube:problem:not-found");
    assert_eq!(n.archive(&looks, &root).status, 200);
    assert_eq!(n.unpacked(&root), before);
    n.f.stop().await;
}

impl Notes {
    /// Uploads the export again as the window does: it asks first, and sends the bytes only of
    /// what is not there. Answers how many files were new and how many were there.
    fn bring_again(&self, root: &str, export: &[Brought]) -> (usize, usize) {
        let mut counts = (0, 0);
        for (path, bytes, at) in export {
            let mut parts: Vec<_> = path.split('/').collect();
            let name = parts.pop().unwrap();
            let parent = parts
                .iter()
                .fold(root.to_owned(), |parent, name| self.ensure(&parent, name));
            let at = time::OffsetDateTime::from_unix_timestamp(*at).unwrap();
            let at = at
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap();
            let body = json!({"parent": parent, "name": name, "modified_at": at,
                "blob": blake3::hash(bytes).to_hex().to_string(),
                "on_conflict": "rename", "skip_same": true});
            let post = || {
                let path = "/api/files/v1/files";
                self.f.rest(&self.user, "POST", path, Some(body.clone()))
            };
            let mut answer = post();
            if answer.status == 404 {
                let sent = self.send(&self.user, "POST", "/api/v1/uploads", bytes, "text/plain");
                assert_eq!(sent.status, 201, "{}", sent.text);
                answer = post();
            }
            if answer.status == 201 {
                counts.0 += 1;
            } else {
                assert_eq!(answer.status, 200, "{path}: {}", answer.text);
                counts.1 += 1;
            }
        }
        counts
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_upload_that_stopped_halfway_ends_with_every_file_once() {
    let n = Notes::new().await;
    let root = n.folder(&n.home, "My notes");
    n.bring(&root, &EXPORT[..3]);
    // The bytes of the next file arrived, and then the connection broke.
    let sent = n.send(
        &n.user,
        "POST",
        "/api/v1/uploads",
        EXPORT[3].1,
        "text/plain",
    );
    assert_eq!(sent.status, 201, "{}", sent.text);

    let all = EXPORT.len();
    assert_eq!(n.bring_again(&root, EXPORT), (all - 3, 3));
    assert_eq!(n.bring_again(&root, EXPORT), (0, all));
    let folders = [
        ".settings/",
        "Rezepte f\u{fc}r G\u{e4}ste/",
        "Trips/",
        "Trips/2011/",
    ];
    assert_eq!(n.unpacked(&root), expected(EXPORT, &folders));

    // An assistant that writes the same note again finds the one that is there.
    let write = |text: &str, key: &str| {
        let args = json!({"parent": root, "name": "Plan.md", "content": text, "skip_same": true,
            "on_conflict": "rename", "idempotency_key": key});
        let made = n.f.mcp_call(&n.agent, "files_write", &args);
        let made = made.structured();
        (
            made["id"].clone(),
            made["name"].clone(),
            made["version"].clone(),
        )
    };
    let first = write("One\n", "first");
    assert_eq!(write("One\n", "second"), first);
    assert_eq!(write("One\n", "second"), first);
    assert_eq!(write("Two\n", "third").1, "Plan (1).md");
    n.f.stop().await;
}
