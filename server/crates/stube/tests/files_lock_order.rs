//! Writes that meet at the same note wait for each other in one order ("Lock order" in
//! `stube-files/src/tree.rs`), so the database never has to end one of them.
//!
//! Each test holds one write at a fixed point with a slow trigger or a held row and starts
//! the other one then.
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

use std::time::Duration;

use notes::{Notes, local};
use parity::Reply;
use serde_json::{Value, json};

/// Longer than the server's own limit, so that its answer counts.
const PATIENCE: Duration = Duration::from_secs(40);

const PAUSE: &str = "CREATE FUNCTION m_files.pause() RETURNS trigger LANGUAGE plpgsql AS \
    $$ BEGIN PERFORM pg_sleep(4); RETURN NEW; END $$";
/// While the new content is written.
const AT_CONTENT: &str = "CREATE TRIGGER pause BEFORE UPDATE OF blob_hash ON m_files.nodes \
    FOR EACH ROW WHEN (OLD.name = 'Trip.md' AND OLD.blob_hash IS DISTINCT FROM NEW.blob_hash) \
    EXECUTE FUNCTION m_files.pause()";
/// Returns once another connection to this database is in its pause.
const PAUSED: &str = "DO $$ BEGIN FOR i IN 1..1000 LOOP \
    PERFORM pg_stat_clear_snapshot(); \
    IF EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() \
               AND pid <> pg_backend_pid() AND wait_event = 'PgSleep') THEN RETURN; END IF; \
    PERFORM pg_sleep(0.02); END LOOP; RAISE 'nothing paused'; END $$";
/// Fails when PostgreSQL has ended a transaction with SQLSTATE 40P01, `deadlock_detected`.
/// Only in addition to what the two requests answer: a connection reports its counts up to a
/// second after the transaction.
const NO_DEADLOCK: &str = "DO $$ BEGIN PERFORM pg_sleep(2); \
    IF (SELECT deadlocks FROM pg_stat_database WHERE datname = current_database()) > 0 \
    THEN RAISE 'SQLSTATE 40P01: deadlock detected'; END IF; END $$";
/// Holds the notebook's row for a while, as another write would.
const HOLD_BOOK: &str = "DO $$ BEGIN \
    PERFORM id FROM m_files.nodes WHERE name = 'Notes' AND kind = 'folder' FOR UPDATE; \
    PERFORM pg_sleep(4); END $$";
/// Returns once one more connection waits for a row.
const ONE_WAITS: &str = "DO $$ BEGIN FOR i IN 1..150 LOOP \
    PERFORM pg_stat_clear_snapshot(); \
    IF EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() \
               AND wait_event_type = 'Lock') THEN RETURN; END IF; \
    PERFORM pg_sleep(0.02); END LOOP; RAISE 'nothing waits'; END $$";

struct Book {
    n: Notes,
    list: String,
    trip: String,
    other: String,
}

impl Book {
    /// `Trip.md` and `Other.md` link to `List.md`, and the links are known.
    async fn new() -> Self {
        let n = Notes::new().await;
        let book = n.folder(&n.home, "Notes");
        n.mark(&n.user, &book);
        let list = n.note(&book, "List.md", "Shoes");
        let trip = n.note(&book, "Trip.md", "[[List]]");
        let other = n.note(&book, "Other.md", "Also [[List]]");
        let book = Self {
            n,
            list,
            trip,
            other,
        };
        let counted = book.rename(json!({"name": "Shoes", "dry_run": true}));
        assert_eq!(counted.body["changed"], 2, "{}", counted.text);
        book
    }

    fn rename(&self, body: Value) -> Reply {
        let id = json!(self.list);
        let path = format!("/api/files/v1/files/{}/note-rename", local(&id));
        let n = &self.n;
        n.f.rest_within(PATIENCE, &n.user, "POST", &path, Some(body))
    }

    fn read(&self, id: &str) -> (String, String) {
        let read = self
            .n
            .f
            .mcp_call(&self.n.agent, "files_read", &json!({"id": id}));
        let text = |field: &str| read.structured()[field].as_str().unwrap().to_owned();
        (text("content"), text("content_etag"))
    }

    fn assistant_saves(&self, text: &str) -> Reply {
        let args = json!({"id": self.trip, "content": text, "if_match": self.read(&self.trip).1,
            "idempotency_key": text});
        self.n.f.mcp_call(&self.n.agent, "files_replace", &args)
    }

    /// Saves `text` in `Other.md`, which was read as `etag`, like the web and the apps do.
    fn person_saves(&self, text: &str, etag: String, key: &str) -> Reply {
        let n = &self.n;
        let headers = [
            ("Upload-Complete", "?1".to_owned()),
            ("Upload-Length", text.len().to_string()),
        ];
        let sent =
            n.f.rest_with_headers(&n.user, "POST", "/api/v1/uploads", &headers, Some(text));
        assert_eq!(sent.status, 201, "{}", sent.text);
        let body = json!({"blob": sent.body["blake3"], "media_type": "text/markdown"});
        let headers = [
            ("Content-Type", "application/json".to_owned()),
            ("If-Match", etag),
            ("Idempotency-Key", format!("\"{key}\"")),
        ];
        let path = format!("/api/files/v1/files/{}/content", local(&json!(self.other)));
        n.f.rest_with_headers(&n.user, "PUT", &path, &headers, Some(&body.to_string()))
    }

    /// Runs `first` until it pauses at the content of `Trip.md`, then `second`.
    async fn meet(
        &self,
        first: impl FnOnce() -> Reply + Send,
        second: impl FnOnce() -> Reply,
    ) -> (Reply, Reply) {
        self.n.f.admin_sql(&[PAUSE, AT_CONTENT]).await;
        tokio::task::block_in_place(|| {
            std::thread::scope(|scope| {
                let first = scope.spawn(first);
                tokio::runtime::Handle::current().block_on(self.n.f.admin_sql(&[PAUSED]));
                let second = second();
                (first.join().unwrap(), second)
            })
        })
    }

    /// Runs `first` until it pauses, then the rename of `List.md`.
    async fn rename_during(&self, first: impl FnOnce() -> Reply + Send) -> (Reply, Reply) {
        let rename = || self.rename(json!({"name": "Shoes"}));
        let (saved, renamed) = self.meet(first, rename).await;
        assert_eq!(renamed.status, 200, "{}", renamed.text);
        (saved, renamed)
    }

    /// Both changes are there: the new name in the links, and `text` as it was saved.
    fn both_are_kept(&self, renamed: &Reply, text: &str) {
        assert_eq!(self.read(&self.other).0, "Also [[Shoes]]");
        // Saved before the rename wrote it: the save stays, and the answer says so.
        let link = match renamed.body["changed"].as_i64() {
            Some(2) => "[[Shoes]]",
            _ => "[[List]]",
        };
        assert_eq!(self.read(&self.trip).0, format!("{link}{text}"));
        let counts = |field: &str| renamed.body[field].as_i64().unwrap();
        assert_eq!(counts("changed") + counts("not_changed"), 2);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_assistant_saves_during_a_rename() {
    let book = Book::new().await;
    let save = || book.assistant_saves("[[List]] by the assistant");
    let (saved, renamed) = book.rename_during(save).await;
    assert_eq!(saved.structured()["name"], "Trip.md", "{}", saved.text);
    book.both_are_kept(&renamed, " by the assistant");
    book.n.f.admin_sql(&[NO_DEADLOCK]).await;
    book.n.f.stop().await;
}

/// The rename has written `Trip.md` and still has to write `Other.md` when that is saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_saves_while_a_rename_writes() {
    let book = Book::new().await;
    let etag = book.read(&book.other).1;
    let rename = || book.rename(json!({"name": "Shoes"}));
    let save = || book.person_saves("Also [[List]] by hand", etag, "first");
    let (renamed, saved) = book.meet(rename, save).await;
    assert_eq!(renamed.status, 200, "{}", renamed.text);
    // The rename came first, so the save is told that the note changed, as after any other
    // change. Saved again from the new text, both are there.
    assert_eq!(saved.status, 412, "{}", saved.text);
    let (text, etag) = book.read(&book.other);
    assert_eq!(text, "Also [[Shoes]]");
    let saved = book.person_saves(&format!("{text} by hand"), etag, "second");
    assert_eq!(saved.status, 200, "{}", saved.text);
    assert_eq!(book.read(&book.other).0, "Also [[Shoes]] by hand");
    assert_eq!(book.read(&book.trip).0, "[[Shoes]]");
    book.n.f.admin_sql(&[NO_DEADLOCK]).await;
    book.n.f.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_earlier_version_comes_back_during_a_rename() {
    let book = Book::new().await;
    let saved = book.assistant_saves("[[List]] later");
    assert_eq!(saved.structured()["name"], "Trip.md", "{}", saved.text);
    let counted = book.rename(json!({"name": "Shoes", "dry_run": true}));
    assert_eq!(counted.body["changed"], 2, "{}", counted.text);
    let restore = || {
        let n = &book.n;
        let path = format!("/api/files/v1/files/{}/versions", local(&json!(book.trip)));
        let kept = n.f.rest(&n.user, "GET", &path, None);
        let version = kept.body["items"][0]["version"].as_i64().unwrap();
        let headers = [("If-Match", book.read(&book.trip).1)];
        let path = format!("{path}/{version}/restore");
        n.f.rest_with_headers(&n.user, "POST", &path, &headers, None)
    };
    let (restored, renamed) = book.rename_during(restore).await;
    assert_eq!(restored.status, 200, "{}", restored.text);
    book.both_are_kept(&renamed, "");
    book.n.f.admin_sql(&[NO_DEADLOCK]).await;
    book.n.f.stop().await;
}

/// Both want the notebook and the note. The second press on Delete comes too late.
#[tokio::test(flavor = "multi_thread")]
async fn a_note_comes_back_while_it_is_deleted_again() {
    let book = Book::new().await;
    let n = &book.n;
    let id = json!(book.trip);
    n.trash(&book.trip);
    let (deleted, restored) = tokio::task::block_in_place(|| {
        let now = tokio::runtime::Handle::current();
        std::thread::scope(|scope| {
            scope.spawn(|| now.block_on(n.f.admin_sql(&[HOLD_BOOK])));
            now.block_on(n.f.admin_sql(&[PAUSED]));
            let delete = scope.spawn(|| {
                let path = format!("/api/files/v1/nodes/{}", local(&id));
                n.f.rest_within(PATIENCE, &n.user, "DELETE", &path, None)
            });
            now.block_on(n.f.admin_sql(&[ONE_WAITS]));
            let path = format!("/api/files/v1/trash/{}/restore", local(&id));
            let restored =
                n.f.rest_within(PATIENCE, &n.user, "POST", &path, Some(json!({})));
            (delete.join().unwrap(), restored)
        })
    });
    assert_eq!(deleted.status, 404, "{}", deleted.text);
    assert_eq!(restored.status, 200, "{}", restored.text);
    assert_eq!(book.read(&book.trip).0, "[[List]]");
    n.f.admin_sql(&[NO_DEADLOCK]).await;
    book.n.f.stop().await;
}
