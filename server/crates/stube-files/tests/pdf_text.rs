//! Reading the words of PDFs (files-search-pdf-text) and of office documents
//! (household-paperwork group 5): statuses, bounded runs, edits, deletes,
//! raised versions and what never reaches a log. The extractor is a fake that decides by the
//! content of the file; the real `pdftotext` runs in the ignored tests at the end.

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    reason = "tests fail by panicking, and the measurement is the ignored test's output"
)]

pub mod common;

use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{
    FakeBlobs, begin, capture, context_with_recorders, file_with_content, folder, household,
    migrated, space,
};
use stube_files::content_text::{self, Status};
use stube_files::pdf_text::{self, Budget, Counts, Extract, Kind, Raw};
use stube_sdk::db::sqlx;
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, ModuleCtx};
use uuid::Uuid;

/// Decides the answer from the first words of the file it is given.
#[derive(Debug, Default)]
struct Fake {
    calls: AtomicUsize,
    /// The one reader that is not installed.
    without: Option<Kind>,
}

impl Extract for Fake {
    fn has(&self, kind: Kind) -> bool {
        self.without != Some(kind)
    }

    fn extract<'a>(
        &'a self,
        kind: Kind,
        input: &'a std::path::Path,
        work: &'a std::path::Path,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Raw> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let bytes = std::fs::read(input).expect("the extractor is given a readable file");
        assert!(work.is_dir() && input.is_absolute());
        let body = String::from_utf8_lossy(&bytes).into_owned();
        let answer = if body.contains("SCAN") {
            Raw::Output(b" \n\t ".to_vec())
        } else if body.contains("PASSWORD") {
            Raw::Exited(3)
        } else if body.contains("USERPW") {
            Raw::Exited(1)
        } else if body.contains("HOSTILE") {
            Raw::TooBig
        } else if body.contains("BUSY") {
            Raw::Busy
        } else if body.contains("PAUSE") {
            Raw::Pause
        } else if body.contains("NUL") {
            Raw::Output(b"Zaun\0pfosten im Garten".to_vec())
        } else if body.contains("BROKEN") {
            Raw::Exited(99)
        } else if kind == Kind::Office {
            let blocks = serde_json::json!([{"kind": "paragraph", "text": &body[4..]}]);
            let answer = serde_json::json!({"blocks": blocks, "truncated": false});
            Raw::Output(answer.to_string().into_bytes())
        } else {
            Raw::Output(body.trim_start_matches("%PDF-1.4\n").as_bytes().to_vec())
        };
        Box::pin(async move { answer })
    }
}

struct World {
    db: stube_db::testing::TestDb,
    home: stube_sdk::HouseholdId,
    ctx: ModuleCtx,
    jobs: Arc<common::RecordedJobs>,
    blobs: Arc<FakeBlobs>,
    space: Uuid,
    dir: Uuid,
    counts: Counts,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let blobs = Arc::new(FakeBlobs::default());
        let (ctx, _, jobs) =
            context_with_recorders(db.db(), blobs.clone(), serde_json::Value::Null);
        let mut tx = begin(db.db(), home).await;
        let (space, root) = space(&mut tx).await;
        let dir = folder(&mut tx, space, root, "Belege").await;
        tx.commit().await.unwrap();
        Self {
            db,
            home,
            ctx,
            jobs,
            blobs,
            space,
            dir,
            counts: Counts::default(),
        }
    }

    fn scope(&self) -> TxScope {
        TxScope::for_job(self.home, "files.pdf-text")
    }

    /// A managed PDF whose content is `body`, after the magic bytes.
    async fn pdf(&self, name: &str, body: &str) -> (Uuid, Vec<u8>) {
        self.file(name, format!("%PDF-1.4\n{body}").as_bytes())
            .await
    }

    /// A managed DOCX letter that holds `body`.
    async fn letter(&self, name: &str, body: &str) -> (Uuid, Vec<u8>) {
        let bytes = format!("PK\u{3}\u{4}{body}");
        self.typed(name, bytes.as_bytes(), "application/octet-stream")
            .await
    }

    async fn file(&self, name: &str, bytes: &[u8]) -> (Uuid, Vec<u8>) {
        self.typed(name, bytes, "application/pdf").await
    }

    async fn typed(&self, name: &str, bytes: &[u8], media: &str) -> (Uuid, Vec<u8>) {
        let mut hash = [0_u8; 32];
        hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
        let blob = self.blobs.store(hash, bytes, Some(media));
        let mut tx = begin(self.db.db(), self.home).await;
        let id = file_with_content(
            &mut tx,
            self.space,
            self.dir,
            name,
            &blob,
            Some(media),
            i64::try_from(bytes.len()).unwrap(),
        )
        .await;
        tx.commit().await.unwrap();
        (id, blob)
    }

    /// Another file with the content `hash`.
    async fn copy(&self, name: &str, hash: &[u8], media: &str) {
        let mut tx = begin(self.db.db(), self.home).await;
        file_with_content(&mut tx, self.space, self.dir, name, hash, Some(media), 20).await;
        tx.commit().await.unwrap();
    }

    async fn run(&self, extract: &dyn Extract, budget: Budget) -> pdf_text::Report {
        let cancelled = || -> BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
        pdf_text::run(
            &self.ctx,
            &self.scope(),
            extract,
            &cancelled,
            &self.counts,
            budget,
        )
        .await
        .unwrap()
    }

    async fn stored(&self, hash: &[u8]) -> Option<(String, String)> {
        let mut tx = begin(self.db.db(), self.home).await;
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT status, text FROM m_files.content_text \
             WHERE household_id = core.current_household() AND blob_hash = $1",
        )
        .bind(hash)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    fn count(&self, status: &str) -> u64 {
        self.counts
            .get_or_create(&vec![("status".to_owned(), status.to_owned())])
            .get()
    }
}

fn budget(files: i64) -> Budget {
    Budget {
        files,
        time: Duration::from_secs(60),
        version: content_text::EXTRACTOR_VERSION,
        office: content_text::OFFICE_VERSION,
        retry: Duration::from_secs(3600),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_pdf_gives_its_words() {
    let w = World::new().await;
    let (id, hash) = w
        .pdf("Zaun.pdf", "Der Zaunpfosten im Garten wurde ersetzt.")
        .await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(report.finished, vec![Status::Text]);
    let (status, text) = w.stored(&hash).await.unwrap();
    assert_eq!(
        (status.as_str(), text.as_str()),
        ("text", "Der Zaunpfosten im Garten wurde ersetzt.")
    );
    let index = w.jobs.of_kind("files.index");
    assert_eq!(
        index.len(),
        1,
        "the file's document is rebuilt with its words"
    );
    assert!(index[0].payload.contains(&id.to_string()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_is_no_text() {
    let w = World::new().await;
    let (_, hash) = w.pdf("Scan.pdf", "SCAN").await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(report.finished, vec![Status::NoText]);
    assert_eq!(
        w.stored(&hash).await.unwrap(),
        ("no-text".to_owned(), String::new())
    );
    assert!(
        w.jobs.of_kind("files.index").is_empty(),
        "nothing new to index"
    );
    // Not retried: a second run finds nothing to do.
    assert_eq!(
        w.run(&Fake::default(), budget(20)).await.finished,
        Vec::<Status>::new()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protected_pdf_is_protected() {
    let w = World::new().await;
    let (_, forbidden) = w.pdf("Gesperrt.pdf", "PASSWORD").await;
    let (_, user_password) = w.pdf("Passwort.pdf", "USERPW /Encrypt 12 0 R").await;
    let (_, damaged) = w.pdf("Kaputt.pdf", "USERPW and no marker").await;
    let (_, odd) = w.pdf("Anders.pdf", "BROKEN").await;

    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(w.stored(&forbidden).await.unwrap().0, "protected");
    assert_eq!(w.stored(&user_password).await.unwrap().0, "protected");
    assert_eq!(w.stored(&damaged).await.unwrap().0, "failed");
    assert_eq!(w.stored(&odd).await.unwrap().0, "failed");
}

#[tokio::test]
async fn a_file_that_is_not_a_pdf_is_not_read_and_not_logged() {
    let w = World::new().await;
    let (_, hash) = w
        .file(
            "Rechnung.pdf",
            b"age-encryption.org/v1\n-> X25519 AAAA\nciphertext",
        )
        .await;
    let fake = Fake::default();
    let (log, _guard) = capture();

    let report = w.run(&fake, budget(20)).await;

    assert_eq!(report.finished, vec![Status::NotPdf]);
    assert_eq!(
        fake.calls.load(Ordering::SeqCst),
        0,
        "the extractor never saw it"
    );
    assert_eq!(w.stored(&hash).await.unwrap().0, "not-pdf");
    assert!(
        !log.text().contains("stube_files"),
        "not a line, not a failure: {}",
        log.text()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hostile_pdf_is_stopped() {
    let w = World::new().await;
    let (_, hostile) = w.pdf("Bombe.pdf", "HOSTILE").await;
    let (_, fine) = w.pdf("Fein.pdf", "Hecke").await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(w.stored(&hostile).await.unwrap().0, "too-big");
    assert_eq!(w.stored(&fine).await.unwrap().0, "text", "the run went on");
    assert!(!report.paused);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_text_with_nul_is_stored_without_it() {
    let w = World::new().await;
    let (_, hash) = w.pdf("Nul.pdf", "NUL").await;

    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(
        w.stored(&hash).await.unwrap(),
        ("text".to_owned(), "Zaunpfosten im Garten".to_owned())
    );
}

#[tokio::test]
async fn nothing_of_the_document_reaches_the_log() {
    let w = World::new().await;
    w.pdf(
        "Kaution-Mietvertrag.pdf",
        "Kaution Tulpenzwiebel Zaunpfosten",
    )
    .await;
    w.pdf("Gesperrt-Steuer.pdf", "PASSWORD").await;
    w.pdf("Bombe-Konto.pdf", "HOSTILE").await;
    w.letter("Mietvertrag.docx", "Kaution Tulpenzwiebel").await;
    w.letter("Gesperrt.odt", "PASSWORD").await;
    w.letter("Steuer.docx", "HOSTILE").await;
    w.typed("Konto.docx", b"Zaunpfosten", "text/plain").await;
    let (log, _guard) = capture();

    w.run(&Fake::default(), budget(20)).await;

    let text = log.text();
    for secret in [
        "Kaution",
        "Tulpenzwiebel",
        "Zaunpfosten",
        "Mietvertrag",
        "Steuer",
        "Konto",
        "Gesperrt",
    ] {
        assert!(!text.contains(secret), "{secret} reached the log: {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_takes_at_most_twenty_files() {
    let w = World::new().await;
    for n in 0..25 {
        w.pdf(&format!("{n}.pdf"), &format!("Wort{n}")).await;
    }

    let report = w.run(&Fake::default(), Budget::RUN).await;

    assert_eq!(report.finished.len(), 20);
    assert!(report.more);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_backlog_is_worked_off_over_several_runs() {
    let w = World::new().await;
    for n in 0..45 {
        w.pdf(&format!("{n}.pdf"), &format!("Wort{n}")).await;
    }
    let mut runs = 0;
    loop {
        runs += 1;
        let report = w.run(&Fake::default(), Budget::RUN).await;
        if !report.more {
            break;
        }
    }
    assert_eq!(runs, 3);
    assert_eq!(w.count("text"), 45);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_cannot_be_read_does_not_hold_back_the_others() {
    let w = World::new().await;
    for n in 0..30 {
        w.pdf(&format!("{n}.pdf"), &format!("Wort{n}")).await;
    }
    // The newest file, first in line, has no blob any more.
    let bad = Uuid::now_v7();
    let mut tx = begin(w.db.db(), w.home).await;
    let hash = vec![0xee; 32];
    file_with_content(
        &mut tx,
        w.space,
        w.dir,
        "weg.pdf",
        &hash,
        Some("application/pdf"),
        99,
    )
    .await;
    sqlx::query(
        "UPDATE m_files.nodes SET modified_at = now() + interval '1 day' WHERE name = 'weg.pdf'",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let _ = bad;

    w.run(&Fake::default(), Budget::RUN).await;
    let second = w.run(&Fake::default(), Budget::RUN).await;

    assert_eq!(
        w.stored(&hash).await.unwrap().0,
        "later",
        "not a terminal status: the storage may only be away"
    );
    assert!(
        !second.more,
        "the other files were reached on the second run"
    );
    assert_eq!(w.count("text"), 30);
}

/// A managed PDF at the head of the line whose blob the store does not have (yet).
async fn pdf_without_blob(w: &World, name: &str) -> Vec<u8> {
    let hash = vec![0xab; 32];
    let mut tx = begin(w.db.db(), w.home).await;
    file_with_content(
        &mut tx,
        w.space,
        w.dir,
        name,
        &hash,
        Some("application/pdf"),
        99,
    )
    .await;
    sqlx::query("UPDATE m_files.nodes SET modified_at = now() + interval '1 day' WHERE name = $1")
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    hash
}

#[tokio::test(flavor = "multi_thread")]
async fn a_storage_that_is_away_for_a_while_loses_no_file_for_good() {
    let w = World::new().await;
    for n in 0..3 {
        w.pdf(&format!("{n}.pdf"), &format!("Wort{n}")).await;
    }
    let hash = pdf_without_blob(&w, "weg.pdf").await;

    // The storage fails for the first file; the others are read in the same run.
    let first = w.run(&Fake::default(), budget(20)).await;
    assert_eq!(first.finished.len(), 4);
    assert!(first.finished.contains(&Status::Later) && !first.paused);
    assert_eq!(w.stored(&hash).await.unwrap().0, "later");
    assert_eq!(w.count("text"), 3);

    // Not tried again before its time.
    let second = w.run(&Fake::default(), budget(20)).await;
    assert_eq!(second.finished, Vec::<Status>::new());
    assert!(!second.more);

    // The storage is back and the time has come: the file is read like any other.
    let mut tx = begin(w.db.db(), w.home).await;
    sqlx::query("UPDATE m_files.content_text SET retry_after = now() - interval '1 second'")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut blob = [0_u8; 32];
    blob.copy_from_slice(&hash);
    w.blobs.store(
        blob,
        b"%PDF-1.4\nSpaeter Zaunpfosten",
        Some("application/pdf"),
    );
    let third = w.run(&Fake::default(), budget(20)).await;
    assert_eq!(third.finished, vec![Status::Text]);
    assert_eq!(
        w.stored(&hash).await.unwrap(),
        ("text".to_owned(), "Spaeter Zaunpfosten".to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_keeps_the_launcher_busy_goes_behind_the_others_after_three_pauses() {
    let w = World::new().await;
    w.pdf("Danach.pdf", "Hecke").await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let (_, busy) = w.pdf("Zuerst.pdf", "BUSY").await;

    for _ in 0..2 {
        let report = w.run(&Fake::default(), budget(20)).await;
        assert!(report.paused && report.finished.is_empty());
        assert_eq!(w.stored(&busy).await, None, "tried again, not given up");
    }
    // The third time on the same file: it waits, and the run goes on with the next one.
    let third = w.run(&Fake::default(), budget(20)).await;
    assert!(!third.paused);
    assert_eq!(third.finished, vec![Status::Later, Status::Text]);
    assert_eq!(w.stored(&busy).await.unwrap().0, "later");

    let fourth = w.run(&Fake::default(), budget(20)).await;
    assert_eq!(fourth.finished, Vec::<Status>::new());
    assert!(!fourth.more, "the file waits for its time");
}

/// An extractor that reads every file fine.
#[derive(Debug)]
struct Fine;

impl Extract for Fine {
    fn extract<'a>(
        &'a self,
        _: Kind,
        _: &'a std::path::Path,
        _: &'a std::path::Path,
        _: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Raw> {
        Box::pin(async { Raw::Output(b"Wort".to_vec()) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_read_that_goes_through_starts_the_count_again() {
    let w = World::new().await;
    let (_, busy) = w.pdf("Zuerst.pdf", "BUSY").await;
    for _ in 0..2 {
        assert!(w.run(&Fake::default(), budget(20)).await.paused);
    }
    // The same content was read fine in between.
    assert_eq!(w.run(&Fine, budget(20)).await.finished, vec![Status::Text]);
    assert_eq!(w.stored(&busy).await.unwrap().0, "text");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_edit_replaces_the_words_and_a_rename_keeps_them() {
    let w = World::new().await;
    let (id, old_hash) = w.pdf("Brief.pdf", "alter Zaunpfosten").await;
    w.run(&Fake::default(), budget(20)).await;

    // A rename keeps the content and so its words, with nothing to read again.
    let mut tx = begin(w.db.db(), w.home).await;
    sqlx::query(
        "UPDATE m_files.nodes SET name = 'Brief 2.pdf', name_key = 'brief 2.pdf' WHERE id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        w.run(&Fake::default(), budget(20)).await.finished,
        Vec::<Status>::new()
    );
    assert_eq!(w.stored(&old_hash).await.unwrap().1, "alter Zaunpfosten");

    // An edit has new content: it is read, and the old words are swept in the same run.
    let mut hash = [0_u8; 32];
    hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
    let new_hash = w
        .blobs
        .store(hash, b"%PDF-1.4\nneue Hecke", Some("application/pdf"));
    let mut tx = begin(w.db.db(), w.home).await;
    sqlx::query("UPDATE m_files.nodes SET blob_hash = $2, version = version + 1 WHERE id = $1")
        .bind(id)
        .bind(&new_hash)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(report.swept, 1);
    assert_eq!(w.stored(&old_hash).await, None, "the old words are gone");
    assert_eq!(w.stored(&new_hash).await.unwrap().1, "neue Hecke");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delete_removes_the_document_and_sweeps_the_text() {
    let w = World::new().await;
    let (id, hash) = w.pdf("Weg.pdf", "Zaunpfosten").await;
    w.run(&Fake::default(), budget(20)).await;
    assert!(w.stored(&hash).await.is_some());

    let mut tx = begin(w.db.db(), w.home).await;
    sqlx::query("DELETE FROM m_files.nodes WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(report.swept, 1);
    assert_eq!(w.stored(&hash).await, None);
}

const OWNER_OPEN: &[u8] = include_bytes!("../testdata/pdf/owner-open.pdf");
const OWNER_NOCOPY: &[u8] = include_bytes!("../testdata/pdf/owner-nocopy.pdf");
const USER_PASSWORD: &[u8] = include_bytes!("../testdata/pdf/protected.pdf");

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_pdf_is_never_given_to_the_extractor() {
    let w = World::new().await;
    let mut hashes = Vec::new();
    for (name, bytes) in [
        ("Offen.pdf", OWNER_OPEN),
        ("Nicht-kopieren.pdf", OWNER_NOCOPY),
        ("Passwort.pdf", USER_PASSWORD),
        // The key spelled with a character escape means the same to poppler.
        ("Getarnt.pdf", b"%PDF-1.4\ntrailer << /Encr#79pt 5 0 R >>"),
    ] {
        hashes.push((name, w.file(name, bytes).await.1));
    }
    let extract = Fake::default();

    w.run(&extract, budget(20)).await;

    for (name, hash) in hashes {
        assert_eq!(
            w.stored(&hash).await,
            Some(("protected".to_owned(), String::new())),
            "{name}"
        );
    }
    assert_eq!(extract.calls.load(Ordering::SeqCst), 0);
    assert_eq!(w.jobs.of_kind("files.index").len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn words_read_from_an_encrypted_file_before_are_taken_out() {
    let w = World::new().await;
    let (_, hash) = w.file("Offen.pdf", OWNER_OPEN).await;
    // What the first version of the reader stored.
    let mut tx = begin(w.db.db(), w.home).await;
    content_text::store_at(&mut tx, &hash, Status::Text, "Kaution", 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(
        w.stored(&hash).await,
        Some(("protected".to_owned(), String::new()))
    );
    assert_eq!(w.jobs.of_kind("files.index").len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn new_words_are_not_dropped_as_a_duplicate_of_a_waiting_index_job() {
    let w = World::new().await;
    w.pdf("Alt.pdf", "Zaunpfosten").await;

    w.run(&Fake::default(), budget(20)).await;

    let index = w.jobs.of_kind("files.index");
    assert_eq!(index.len(), 1);
    // A waiting job may read the row before these words are committed.
    assert_eq!(index[0].dedup_key, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pdf_in_a_trashed_folder_is_not_read_and_loses_its_text() {
    let w = World::new().await;
    let (_, old) = w.pdf("Alt.pdf", "Zaunpfosten").await;
    w.run(&Fake::default(), budget(20)).await;
    let (_, new) = w.pdf("Neu.pdf", "Hecke").await;
    trash_the_folder_above(&w).await;
    let extract = Fake::default();

    let report = w.run(&extract, budget(20)).await;

    assert_eq!(report.swept, 1);
    assert_eq!(w.stored(&old).await, None);
    assert_eq!(w.stored(&new).await, None);
    assert_eq!(extract.calls.load(Ordering::SeqCst), 0);
}

/// Moves the files into a folder below `Belege` and trashes `Belege`, two levels up.
async fn trash_the_folder_above(w: &World) {
    let mut tx = begin(w.db.db(), w.home).await;
    let inner = folder(&mut tx, w.space, w.dir, "Innen").await;
    sqlx::query("UPDATE m_files.nodes SET parent_id = $1 WHERE kind = 'file'")
        .bind(inner)
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("UPDATE m_files.nodes SET trashed_at = now() WHERE id = $1")
        .bind(w.dir)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raised_version_re_extracts_keeping_the_old_text_meanwhile() {
    let w = World::new().await;
    let (_, hash) = w.pdf("Alt.pdf", "Zaunpfosten").await;
    w.run(&Fake::default(), budget(20)).await;

    let next = Budget {
        version: content_text::EXTRACTOR_VERSION + 1,
        ..budget(20)
    };
    // Until the new text arrives the old words stay in the row.
    assert_eq!(w.stored(&hash).await.unwrap().1, "Zaunpfosten");
    let report = w.run(&Fake::default(), next).await;

    assert_eq!(report.finished, vec![Status::Text]);
    let mut tx = begin(w.db.db(), w.home).await;
    let stored = content_text::text(&mut tx, &hash).await.unwrap().unwrap();
    assert_eq!(
        stored.extractor_version,
        content_text::EXTRACTOR_VERSION + 1
    );
    assert_eq!(
        w.run(&Fake::default(), next).await.finished,
        Vec::<Status>::new()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn scratch_pressure_pauses_the_job_and_not_an_upload() {
    let w = World::new().await;
    // Newest first: the file that pauses is the first one the run reaches.
    w.pdf("Danach.pdf", "Hecke").await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let (_, first) = w.pdf("Zuerst.pdf", "PAUSE").await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert!(report.paused && report.more);
    assert!(
        report.finished.is_empty(),
        "the run stopped at the first file"
    );
    assert_eq!(
        w.stored(&first).await,
        None,
        "no status: it is tried again later"
    );
    // An upload does not touch scratch: the blob store takes a file while the job rests.
    let (_, uploaded) = w.pdf("Neu.pdf", "Neu").await;
    assert_eq!(w.stored(&uploaded).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_counter_counts_scans_by_status() {
    let w = World::new().await;
    w.pdf("a.pdf", "Hecke").await;
    w.pdf("b.pdf", "SCAN").await;
    w.pdf("c.pdf", "SCAN").await;
    w.pdf("d.pdf", "PASSWORD").await;

    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(
        (
            w.count("text"),
            w.count("no-text"),
            w.count("protected"),
            w.count("failed")
        ),
        (1, 2, 1, 0)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn another_households_copy_of_the_same_file_is_read_by_that_household() {
    let w = World::new().await;
    let (_, hash) = w.pdf("Mein.pdf", "Zaunpfosten").await;
    let other = household(w.db.db(), "B").await;
    let mut tx = begin(w.db.db(), other).await;
    let (space, root) = space(&mut tx).await;
    file_with_content(
        &mut tx,
        space,
        root,
        "Dein.pdf",
        &hash,
        Some("application/pdf"),
        20,
    )
    .await;
    tx.commit().await.unwrap();

    w.run(&Fake::default(), budget(20)).await;

    let cancelled = || -> BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
    let before = Fake::default();
    let scope = TxScope::for_job(other, "files.pdf-text");
    assert_eq!(
        w.stored(&hash).await.unwrap().0,
        "text",
        "household A has its row"
    );
    let mut tx = begin(w.db.db(), other).await;
    assert!(
        content_text::text(&mut tx, &hash).await.unwrap().is_none(),
        "B has none of A's"
    );
    tx.commit().await.unwrap();
    let report = pdf_text::run(&w.ctx, &scope, &before, &cancelled, &w.counts, budget(20))
        .await
        .unwrap();
    assert_eq!(
        report.finished,
        vec![Status::Text],
        "B read its own copy itself"
    );
    assert_eq!(before.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_office_document_gives_its_words() {
    let w = World::new().await;
    let (id, hash) = w.letter("Vertrag.docx", "Der Zaunpfosten im Garten").await;
    let (_, pdf) = w.pdf("Rechnung.pdf", "Hecke").await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(report.finished, vec![Status::Text, Status::Text]);
    assert_eq!(
        w.stored(&hash).await.unwrap(),
        ("text".to_owned(), "Der Zaunpfosten im Garten".to_owned())
    );
    assert_eq!(w.stored(&pdf).await.unwrap().1, "Hecke");
    let index = w.jobs.of_kind("files.index");
    assert!(
        index
            .iter()
            .any(|job| job.payload.contains(&id.to_string()))
    );
    // Read once.
    assert_eq!(w.run(&Fake::default(), budget(20)).await.finished, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protected_or_broken_one_keeps_its_name() {
    let w = World::new().await;
    let docx = "application/octet-stream";
    // With a password, office programs write the older container.
    let locked = b"\xd0\xcf\x11\xe0\xa1\xb1\x1a\xe1 EncryptedPackage";
    let (_, locked) = w.typed("Geheim.docx", locked, docx).await;
    let (_, other) = w.typed("Text.docx", b"age-encryption.org/v1", docx).await;
    let given = Fake::default();
    w.run(&given, budget(20)).await;
    assert_eq!(w.stored(&locked).await.unwrap().0, "protected");
    assert_eq!(w.stored(&other).await.unwrap().0, "not-pdf");
    assert_eq!(given.calls.load(Ordering::SeqCst), 0, "no reader saw them");

    let (_, broken) = w.letter("Kaputt.docx", "PASSWORD").await;
    let (_, empty) = w.letter("Leer.docx", " ").await;
    let (_, fine) = w.letter("Fein.docx", "Hecke").await;
    let report = w.run(&Fake::default(), budget(20)).await;
    assert_eq!(report.finished.len(), 3);
    // The reader does not say why a file has no text.
    assert_eq!(w.stored(&broken).await.unwrap().0, "failed");
    assert_eq!(w.stored(&empty).await.unwrap().0, "no-text");
    assert_eq!(w.stored(&fine).await.unwrap().0, "text");
    assert_eq!(w.jobs.of_kind("files.index").len(), 1);
    assert_eq!(w.run(&Fake::default(), budget(20)).await.finished, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_zip_bomb_stops_at_the_limit() {
    let w = World::new().await;
    let (_, fine) = w.letter("Fein.docx", "Hecke").await;
    let (_, bomb) = w.letter("Bombe.docx", "HOSTILE").await;

    let report = w.run(&Fake::default(), budget(20)).await;

    assert_eq!(w.stored(&bomb).await.unwrap().0, "too-big");
    assert_eq!(w.stored(&fine).await.unwrap().0, "text", "the run went on");
    assert!(!report.paused);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_better_reader_reads_office_documents_again_and_no_pdf() {
    let w = World::new().await;
    let (_, letter) = w.letter("Vertrag.docx", "Zaunpfosten").await;
    let (_, pdf) = w.pdf("Rechnung.pdf", "Hecke").await;
    w.run(&Fake::default(), budget(20)).await;
    let calls = async |next: Budget| {
        let fake = Fake::default();
        w.run(&fake, next).await;
        fake.calls.load(Ordering::SeqCst)
    };
    let version = async |hash: &[u8]| {
        let mut tx = begin(w.db.db(), w.home).await;
        let stored = content_text::text(&mut tx, hash).await.unwrap().unwrap();
        stored.extractor_version
    };

    let office = Budget {
        office: content_text::OFFICE_VERSION + 1,
        ..budget(20)
    };
    assert_eq!(calls(office).await, 1);
    assert_eq!(version(&letter).await, content_text::OFFICE_VERSION + 1);
    assert_eq!(version(&pdf).await, content_text::EXTRACTOR_VERSION);
    assert_eq!(calls(office).await, 0);

    let both = Budget {
        version: content_text::EXTRACTOR_VERSION + 1,
        ..office
    };
    assert_eq!(calls(both).await, 1);
    assert_eq!(version(&letter).await, content_text::OFFICE_VERSION + 1);
    assert_eq!(version(&pdf).await, content_text::EXTRACTOR_VERSION + 1);
}

/// Anyone who can view a PDF can store a copy of it under another name, and both share a row.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_named_as_a_letter_takes_no_words_from_a_pdf() {
    let w = World::new().await;
    let (_, pdf) = w.pdf("Rechnung.pdf", "Zaunpfosten").await;
    w.copy("Rechnung.docx", &pdf, "application/octet-stream")
        .await;

    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(w.stored(&pdf).await.unwrap().1, "Zaunpfosten");
    assert_eq!(w.run(&Fake::default(), budget(20)).await.finished, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_letter_first_stored_as_a_pdf_is_read_under_its_right_name() {
    let w = World::new().await;
    let (_, hash) = w.file("Brief.pdf", b"PK\x03\x04Zaunpfosten").await;
    w.run(&Fake::default(), budget(20)).await;
    assert_eq!(w.stored(&hash).await.unwrap().0, "not-pdf");

    w.copy("Brief.docx", &hash, "application/octet-stream")
        .await;
    w.run(&Fake::default(), budget(20)).await;

    assert_eq!(w.stored(&hash).await.unwrap().1, "Zaunpfosten");
    assert_eq!(w.run(&Fake::default(), budget(20)).await.finished, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_reader_leaves_its_files_and_reads_the_others() {
    for (without, read) in [(Kind::Pdf, "Vertrag.docx"), (Kind::Office, "Rechnung.pdf")] {
        let w = World::new().await;
        let files = [
            ("Vertrag.docx", w.letter("Vertrag.docx", "Zaun").await.1),
            ("Rechnung.pdf", w.pdf("Rechnung.pdf", "Hecke").await.1),
        ];
        let fake = Fake {
            without: Some(without),
            ..Fake::default()
        };
        assert_eq!(w.run(&fake, budget(20)).await.finished, [Status::Text]);
        for (name, hash) in files {
            assert_eq!(w.stored(&hash).await.is_some(), name == read, "{name}");
        }
    }
}

// The tests below run the real `pdftotext` through the real sandbox launcher, so they need a
// Linux kernel with Landlock, poppler and `stube-photos-sandbox` (point `STUBE_PHOTOS_SANDBOX`
// at it). Run them in the server image: `cargo test -p stube-files --test pdf_text -- --ignored`.

fn real() -> pdf_text::SandboxExtract {
    pdf_text::SandboxExtract::from_config(&stube_files::FilesConfig::default())
        .expect("the sandbox launcher and pdftotext are installed")
}

/// Reads `pdf` with the real extractor and returns its status and words.
async fn read_real(pdf: &[u8]) -> (String, String) {
    let w = World::new().await;
    let (_, hash) = w.file("Datei.pdf", pdf).await;
    w.run(&real(), budget(20)).await;
    w.stored(&hash).await.expect("the file was read")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_a_text_pdf_gives_its_words() {
    let (status, text) = read_real(include_bytes!("../testdata/pdf/text.pdf")).await;
    assert_eq!(status, "text");
    assert_eq!(
        text,
        "Rechnung Nr. 4711 Der Zaunpfosten im Garten wurde ersetzt. Betrag 120 Euro"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_umlauts_in_a_font_that_is_not_embedded() {
    let (status, text) = read_real(include_bytes!("../testdata/pdf/umlauts.pdf")).await;
    assert_eq!(status, "text");
    for word in ["Grüße", "Köln", "Änderung", "Prüfung", "Übung", "Öl"] {
        assert!(text.contains(word), "{word} missing in {text}");
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_a_word_split_at_a_line_end_is_found_whole_and_by_its_parts() {
    let (status, text) = read_real(include_bytes!("../testdata/pdf/hyphen.pdf")).await;
    assert_eq!(status, "text");
    assert!(
        text.contains("Nebenkosten-abrechnung kommt im Mai."),
        "{text}"
    );
    assert!(text.contains("Nebenkostenabrechnung"), "{text}");
    assert!(
        text.contains("E- Mail"),
        "an upper-case continuation is not joined: {text}"
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_a_scan_is_no_text_and_a_protected_pdf_is_protected() {
    assert_eq!(
        read_real(include_bytes!("../testdata/pdf/scan.pdf")).await,
        ("no-text".to_owned(), String::new())
    );
    assert_eq!(
        read_real(include_bytes!("../testdata/pdf/protected.pdf")).await,
        ("protected".to_owned(), String::new())
    );
}

/// A PDF whose text layer is `lines` lines of `line`, 90 lines to a page.
fn flood(lines: usize, line: &str) -> Vec<u8> {
    flood_with(lines, |_| line.to_owned())
}

/// Like [`flood`], with line `n` given by `line`.
fn flood_with(lines: usize, line: impl Fn(usize) -> String) -> Vec<u8> {
    const PER_PAGE: usize = 90;
    let pages = lines.div_ceil(PER_PAGE).max(1);
    // Objects: 1 catalog, 2 pages, 3 font, then a page and its content per page.
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            (0..pages)
                .map(|n| format!("{} 0 R", 4 + 2 * n))
                .collect::<Vec<_>>()
                .join(" ")
        ),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    for page in 0..pages {
        let count = PER_PAGE.min(lines - page * PER_PAGE);
        let mut content = String::from("BT /F1 8 Tf 8 TL 20 780 Td\n");
        for n in 0..count {
            let _ = writeln!(content, "({}) Tj T*", line(page * PER_PAGE + n));
        }
        content.push_str("ET");
        objects.push(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents ".to_owned()
                + &format!(
                    "{} 0 R /Resources << /Font << /F1 3 0 R >> >> >>",
                    5 + 2 * page
                ),
        );
        objects.push(format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ));
    }
    let mut out = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = writeln!(out, "{} 0 obj\n{body}\nendobj", n + 1);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for offset in offsets {
        let _ = writeln!(out, "{offset:010} 00000 n ");
    }
    let _ = writeln!(
        out,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF",
        objects.len() + 1
    );
    out.into_bytes()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_a_long_text_is_cut_and_a_flood_is_stopped() {
    // About 400 KiB of text: stored, cut at 256 KiB.
    let (status, text) = read_real(&flood(4_800, &"Zaunpfosten Hecke ".repeat(5))).await;
    assert_eq!(status, "text");
    assert!(
        text.len() <= 256 * 1024 && text.len() > 250 * 1024,
        "{}",
        text.len()
    );
    // More than the 1 MiB the extractor may write: stopped, and the file keeps its name words.
    let (status, text) = read_real(&flood(13_000, &"Zaunpfosten Hecke ".repeat(5))).await;
    assert_eq!((status.as_str(), text.as_str()), ("too-big", ""));
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Linux with Landlock, pdftotext and the sandbox launcher; run with --ignored"]
async fn real_a_hundred_pdfs_are_read_and_measured() {
    let w = World::new().await;
    let started = std::time::Instant::now();
    for n in 0..100 {
        // Five pages of German-looking prose each, different words in every file.
        let words = [
            "Nebenkostenabrechnung",
            "Zaunpfosten",
            "Hecke",
            "Garten",
            "Rechnung",
            "Betrag",
            "Euro",
            "Versicherung",
            "Heizung",
            "Wasser",
            "Strom",
            "Mietvertrag",
            "Kuendigung",
            "Vermieter",
            "Zahlung",
            "Frist",
            "Termin",
            "Handwerker",
            "Angebot",
            "Garantie",
            "Wartung",
            "Dach",
            "Fenster",
            "Schornstein",
            "Gutachten",
            "Steuer",
            "Bescheid",
            "Antrag",
            "Nachweis",
            "und",
            "der",
            "die",
            "das",
            "fuer",
            "nach",
            "bitte",
            "innerhalb",
            "von",
            "dreissig",
            "Tagen",
        ];
        let line = |row: usize| {
            let mut state = (n * 100_003 + row * 7_919 + 1) as u64;
            (0..11)
                .map(|_| {
                    state = state
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    words[(state >> 33) as usize % words.len()]
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        w.file(&format!("{n}.pdf"), &flood_with(450, line)).await;
    }
    let made = started.elapsed();
    let started = std::time::Instant::now();
    let extract = real();
    let mut runs = 0;
    while w.run(&extract, Budget::RUN).await.more {
        runs += 1;
    }
    let took = started.elapsed();
    let mut tx = begin(w.db.db(), w.home).await;
    let (rows, text_bytes, table_bytes): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(sum(octet_length(text)), 0)::bigint, \
                pg_total_relation_size('m_files.content_text') \
         FROM m_files.content_text WHERE household_id = core.current_household()",
    )
    .fetch_one(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    println!(
        "MEASURED files=100 runs={} read_time={took:?} per_file={:?} rows={rows} text_bytes={text_bytes} table_bytes={table_bytes} (fixtures built in {made:?})",
        runs + 1,
        took / 100
    );
    assert_eq!(rows, 100);
    assert_eq!(w.count("text"), 100);
}
