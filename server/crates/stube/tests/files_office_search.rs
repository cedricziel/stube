//! Finding a letter or another office document by its words, through the whole server (household-paperwork
//! group 5): upload, the job that reads it, the index and the search. A script stands in for
//! the sandbox launcher and gives back the words the file holds. The `real_` test runs the real
//! reader in the real launcher.
#![cfg(all(feature = "files", unix))]
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions fail loudly on setup errors"
)]

#[path = "common/files_search.rs"]
#[expect(
    dead_code,
    reason = "these tests read real uploads and store no words by hand"
)]
mod files_search;
#[path = "common/inprocess.rs"]
mod inprocess;
#[path = "common/net.rs"]
mod net;
#[path = "parity/mod.rs"]
mod parity;

use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::time::{Duration, Instant};

use files_search::{SCOPES, SENTENCE, find, member_token, none, root_of, share, wait_for_hit};
use parity::{Fixture, request_bytes};
use serde_json::{Value, json};
use stube_sdk::HouseholdId;
use stube_sdk::db::sqlx;
use uuid::Uuid;

/// Every stand-in letter starts like a ZIP file; the words follow the first four bytes.
const LAUNCHER: &str = r#"#!/bin/sh
export LC_ALL=C
read -r content <../source
case "$content" in
*BROKEN*) exit 3 ;;
esac
printf '{"blocks":[{"kind":"paragraph","text":"%s"}],"truncated":false}' "${content#????}"
"#;

struct World {
    f: Fixture,
    _dir: tempfile::TempDir,
    owner: String,
    root: String,
}

impl World {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let launcher = dir.path().join("launcher");
        std::fs::write(&launcher, LAUNCHER).unwrap();
        std::fs::set_permissions(&launcher, std::fs::Permissions::from_mode(0o755)).unwrap();
        let reader = [("STUBE_MODULES__FILES__DOCUMENT_TEXT_PATH", "/bin/cat")];
        Self::start(dir, &launcher, &reader).await
    }

    async fn start(dir: tempfile::TempDir, launcher: &Path, env: &[(&str, &str)]) -> Self {
        let mut env = env.to_vec();
        let launcher = launcher.to_str().unwrap();
        env.push(("STUBE_MODULES__FILES__SANDBOX_RUNNER_PATH", launcher));
        let files = Box::new(stube_files::Files::default());
        let f = Fixture::with_modules_and_env(vec![files], &env).await;
        stop_scheduled_reading(&f).await;
        let owner = f.token("user", SCOPES, "/api", f.home);
        let root = root_of(&f, &owner);
        Self {
            f,
            _dir: dir,
            owner,
            root,
        }
    }

    fn blob(&self, token: &str, content: &[u8]) -> Value {
        let headers = [
            ("Authorization", format!("Bearer {token}")),
            ("Content-Length", content.len().to_string()),
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", content.len().to_string()),
            ("Content-Type", "application/octet-stream".to_owned()),
        ];
        let headers = headers.map(|(name, value)| (name.to_owned(), value));
        let upload = request_bytes(&self.f.addr, "POST", "/api/v1/uploads", &headers, content);
        assert_eq!(upload.status, 201, "{}", upload.text);
        upload.body["blake3"].clone()
    }

    fn create(&self, token: &str, path: &str, body: Value) -> Uuid {
        let key = Uuid::now_v7().to_string();
        let reply = self
            .f
            .rest_with_idempotency(token, "POST", path, Some(body), &key);
        assert_eq!(reply.status, 201, "{}", reply.text);
        let id = reply.body["id"].as_str().unwrap();
        Uuid::parse_str(id.rsplit(':').next().unwrap()).unwrap()
    }

    fn file(&self, name: &str, content: &[u8]) -> Uuid {
        let blob = self.blob(&self.owner, content);
        let body = json!({"parent": self.root, "name": name, "blob": blob});
        self.create(&self.owner, "/api/files/v1/files", body)
    }

    fn letter(&self, name: &str, words: &str) -> Uuid {
        self.file(name, &letter(words))
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> parity::Reply {
        let reply = self.f.rest(&self.owner, method, path, body);
        assert!((200..300).contains(&reply.status), "{path} {}", reply.text);
        reply
    }

    /// Runs the reading job until `token` finds file `id` by `word`. A run that meets another
    /// test's run leaves its files to the next one, so it is asked for again.
    async fn read_until_found(&self, token: &str, word: &str, id: Uuid) -> Value {
        let want = format!("stube:files:file:{id}");
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            read(&self.f, self.f.home).await;
            for _ in 0..10 {
                let hits = find(&self.f, token, word);
                if let Some(hit) = hits.into_iter().find(|hit| hit["id"] == want) {
                    return hit;
                }
                assert!(Instant::now() < deadline, "no hit for {word}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }

    /// Nothing of a letter is in what `token` gets for `word`: no hit, sentence, facet or count.
    fn finds_nothing(&self, token: &str, word: &str) {
        let path = format!("/api/v1/search?query={word}");
        let reply = self.f.rest(token, "GET", &path, None);
        assert_eq!(reply.status, 200, "{}", reply.text);
        assert_eq!(reply.body["items"], json!([]));
        for hint in ["Vertrag", "ersetzt", "docx", "files/file"] {
            assert!(!reply.text.contains(hint), "{hint} in {}", reply.text);
        }
    }

    async fn until_nothing_is_found(&self, word: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while find(&self.f, &self.owner, word) != none() {
            assert!(Instant::now() < deadline, "{word} is still found");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}

fn letter(words: &str) -> Vec<u8> {
    format!("PK\u{3}\u{4}{words}\n").into_bytes()
}

/// Turns off the schedule of the job that reads documents: each full minute it reads the files of
/// every household, also in the middle of a test. A run that it started before is over when this
/// returns, so from then on only [`read`] has documents read.
async fn stop_scheduled_reading(f: &Fixture) {
    let mut tx = f.db().instance_tx().await.unwrap();
    let stopped =
        sqlx::query("UPDATE core.job_schedules SET enabled = false WHERE kind = 'files.pdf-text'")
            .execute(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(stopped.rows_affected(), 1, "one schedule reads documents");
    jobs_done(f, &["files.pdf-text"]).await;
}

/// Waits until no job of these kinds waits or runs, in any household.
async fn jobs_done(f: &Fixture, kinds: &[&str]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let mut tx = f.db().instance_tx().await.unwrap();
        let open: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.jobs \
             WHERE kind = ANY($1) AND state IN ('scheduled', 'pending', 'running')",
        )
        .bind(kinds)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if open == 0 {
            return;
        }
        assert!(Instant::now() < deadline, "{open} of {kinds:?} stay");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Asks for one run of the job that reads documents, as its schedule would each minute.
async fn read(f: &Fixture, home: HouseholdId) {
    let mut tx = f.db().instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs (id, household_id, queue, kind, module, payload, state) \
         VALUES ($1, $2, 'files-pdf', 'files.pdf-text', 'files', '{}'::jsonb, 'pending')",
    )
    .bind(Uuid::now_v7())
    .bind(home)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query("SELECT pg_notify('core_jobs', 'files-pdf')")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_and_a_sharee_find_it_and_a_third_member_does_not() {
    let w = World::new().await;
    let (sharee, third) = (w.f.new_member().await, w.f.new_member().await);
    let id = w.letter("Vertrag.docx", SENTENCE);
    share(&w.f, w.f.account, id, sharee, true).await;

    let hit = w.read_until_found(&w.owner, "Zaunpfosten", id).await;
    assert!(hit["snippet"].as_str().unwrap().contains("Zaunpfosten"));
    let sharee = (member_token(&w.f, sharee), sharee);
    let seen = wait_for_hit(&w.f, &sharee.0, "Zaunpfosten", id).await;
    assert_eq!(seen["snippet"], hit["snippet"]);
    // Only the owner's path starts in their own space.
    assert_eq!(hit["in_own_space"], true);
    assert_eq!(seen.get("in_own_space"), None);
    w.finds_nothing(&member_token(&w.f, third), "Zaunpfosten");

    // The core checks `view` when the query runs: no reindex in between.
    share(&w.f, w.f.account, id, sharee.1, false).await;
    w.finds_nothing(&sharee.0, "Zaunpfosten");
    wait_for_hit(&w.f, &w.owner, "Zaunpfosten", id).await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_households_copy_of_the_same_letter_is_not_found() {
    let w = World::new().await;
    w.f.join_other().await;
    let theirs = w.f.token("user", SCOPES, "/api", w.f.other);
    let mine = w.letter("Vertrag.docx", SENTENCE);
    let blob = w.blob(&theirs, &letter(SENTENCE));
    let body = json!({"parent": root_of(&w.f, &theirs), "name": "Gleich.docx", "blob": blob});
    let copy = w.create(&theirs, "/api/files/v1/files", body);
    wait_for_hit(&w.f, &theirs, "Gleich", copy).await;

    w.read_until_found(&w.owner, "Zaunpfosten", mine).await;
    jobs_done(&w.f, &["files.index", "core.search-index"]).await;

    // Nobody read their copy: nothing of this household's reading helps them.
    assert_eq!(find(&w.f, &theirs, "Zaunpfosten"), none());
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rest_and_mcp_find_the_same_document() {
    let w = World::new().await;
    let id = w.letter("Vertrag.odt", SENTENCE);
    let rest = w.read_until_found(&w.owner, "Zaunpfosten", id).await;

    let agent = w.f.token("agent", "core:read files:read", "/mcp", w.f.home);
    let query = json!({"query": "Zaunpfosten"});
    let mcp = w.f.mcp_call(&agent, "core_search", &query);
    let items = mcp.structured()["items"].as_array().unwrap().clone();
    assert_eq!(items.len(), 1, "{}", mcp.text);
    for field in ["id", "title", "subtitle", "snippet"] {
        assert_eq!(items[0][field], rest[field], "{field}");
    }
    assert_eq!(items[0]["in_own_space"], true);

    let other = w.f.new_member().await;
    w.f.approve_account(other).await;
    let other =
        w.f.token_for(other, "agent", "core:read files:read", "/mcp");
    let mcp = w.f.mcp_call(&other, "core_search", &query);
    assert_eq!(mcp.structured()["items"], json!([]), "{}", mcp.text);
    assert!(!mcp.text.contains("Vertrag"), "{}", mcp.text);
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_replaces_the_words() {
    let w = World::new().await;
    let id = w.letter("Vertrag.docx", SENTENCE);
    w.read_until_found(&w.owner, "Zaunpfosten", id).await;

    let content = format!("/api/files/v1/files/{id}/content");
    let etag = w.call("GET", &content, None).headers["etag"].clone();
    let blob = w.blob(&w.owner, &letter("Die Dachrinne wurde gereinigt."));
    let replaced = w.f.rest_with_headers(
        &w.owner,
        "PUT",
        &content,
        &[
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", etag),
        ],
        Some(&json!({"blob": blob}).to_string()),
    );
    assert_eq!(replaced.status, 200, "{}", replaced.text);
    w.until_nothing_is_found("Zaunpfosten").await;
    w.read_until_found(&w.owner, "Dachrinne", id).await;
    assert_eq!(find(&w.f, &w.owner, "Zaunpfosten"), none());

    // A move and a new name keep the words; the trash takes them out of search.
    let folder = json!({"parent": w.root, "name": "Haus"});
    let folder = w.create(&w.owner, "/api/files/v1/folders", folder);
    let node = format!("/api/files/v1/nodes/{id}");
    let moved = json!({"parent": format!("stube:files:folder:{folder}"), "name": "Rinne.docx"});
    w.call("PATCH", &node, Some(moved));
    wait_for_hit(&w.f, &w.owner, "Rinne", id).await;
    wait_for_hit(&w.f, &w.owner, "Dachrinne", id).await;
    w.call("DELETE", &node, None);
    w.until_nothing_is_found("Dachrinne").await;
    w.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_letter_that_cannot_be_read_does_not_hold_up_the_others() {
    let w = World::new().await;
    let good = w.letter("Vertrag.docx", SENTENCE);
    // Newer, so it is read first.
    let bad = w.letter("Kaputt.docx", "BROKEN");
    w.read_until_found(&w.owner, "Zaunpfosten", good).await;
    wait_for_hit(&w.f, &w.owner, "Kaputt", bad).await;
    w.f.stop().await;
}

/// A letter as an office program packs it: `words` in one paragraph, then `padding` spaces.
fn odt(words: &str, padding: usize) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("content.xml", options).unwrap();
    write!(
        zip,
        r#"<office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text><text:p>{words}</text:p>"#
    )
    .unwrap();
    let block = vec![b' '; 1024 * 1024];
    for _ in 0..padding / block.len() {
        zip.write_all(&block).unwrap();
    }
    zip.write_all(b"</office:text></office:body></office:document-content>")
        .unwrap();
    zip.finish().unwrap().into_inner()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, the sandbox launcher and stube-document-text beside it"]
async fn real_letters_are_found_and_a_zip_bomb_is_stopped() {
    let launcher = std::env::var("STUBE_PHOTOS_SANDBOX").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let w = World::start(dir, Path::new(&launcher), &[]).await;
    let letter = w.file("Vertrag.odt", &odt(SENTENCE, 0));
    // Unpacks to four times what the reader takes.
    let bomb = w.file("Bombe.odt", &odt("Dachrinne", 256 * 1024 * 1024));
    let broken = w.file("Kaputt.docx", b"PK\x03\x04 not a document");

    let hit = w.read_until_found(&w.owner, "Zaunpfosten", letter).await;
    assert!(hit["snippet"].as_str().unwrap().contains("Garten"));
    // Cut at its limit, it keeps the words before that.
    w.read_until_found(&w.owner, "Dachrinne", bomb).await;
    wait_for_hit(&w.f, &w.owner, "Kaputt", broken).await;
    w.f.stop().await;
}
