//! Reading scanned PDFs (files-search-scans). The `real_` tests run the real `pdftoppm` and
//! `tesseract` through the real sandbox launcher on synthetic scans (`testdata/pdf/make.py`).

#![expect(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests fail by panicking"
)]

pub mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{
    FakeBlobs, RecordedJobs, begin, capture, context_with_services, file_with_content, folder,
    household, migrated, space,
};
use stube_files::FilesConfig;
use stube_files::content_text;
use stube_files::page_reader::{Page, ReadPage, SandboxReader};
use stube_files::scan_job::{self, Budget, Counts, Report};
use stube_files::scan_text::{self, Scanned, Status};
use stube_sdk::db::sqlx;
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, EffectiveSettings, ModuleCtx, Problem, Settings};
use tokio::sync::Semaphore;
use uuid::Uuid;

const LETTER: &[u8] = include_bytes!("../testdata/pdf/scan-letter.pdf");
const SIDEWAYS: &[u8] = include_bytes!("../testdata/pdf/scan-sideways.pdf");
const ENGLISH: &[u8] = include_bytes!("../testdata/pdf/scan-english.pdf");
const PHOTOS: &[u8] = include_bytes!("../testdata/pdf/letter-photos.pdf");
const TILTED_25: &[u8] = include_bytes!("../testdata/pdf/scan-tilted-25.pdf");
const TILTED_40: &[u8] = include_bytes!("../testdata/pdf/scan-tilted-40.pdf");

/// Reads page `page` of `pdf` in a fresh directory; returns it with that directory.
async fn read_page(reader: &SandboxReader, pdf: &[u8], page: u32) -> (Page, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.pdf");
    std::fs::write(&input, pdf).unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let never = || -> BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
    let read = reader.read(&input, &work, page, &never).await;
    (read, dir)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_row_is_held_per_household_and_hash() {
    const HASH: [u8; 32] = [7; 32];
    let db = migrated().await;
    let (a, b) = (household(db.db(), "A").await, household(db.db(), "B").await);
    let scanned = |text: &str, step| {
        Some(Scanned {
            text: text.to_owned(),
            step,
        })
    };

    let mut tx = begin(db.db(), a).await;
    let store = scan_text::store(&mut tx, &HASH, Status::Read, "Zaunpfosten", 1).await;
    assert!(store.unwrap());
    tx.commit().await.unwrap();

    // The same scan in another household has no row, and its own row changes nothing here.
    let mut tx = begin(db.db(), b).await;
    assert_eq!(scan_text::scanned(&mut tx, &HASH).await.unwrap(), None);
    let store = scan_text::store(&mut tx, &HASH, Status::Failed, "", 1).await;
    assert!(!store.unwrap(), "no words, nothing to index");
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("", 0)
    );
    tx.commit().await.unwrap();

    let mut tx = begin(db.db(), a).await;
    let same = scan_text::store(&mut tx, &HASH, Status::Read, "Zaunpfosten", 2).await;
    assert!(!same.unwrap(), "the same words are no change");
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("Zaunpfosten", 1)
    );
    let other = scan_text::store(&mut tx, &HASH, Status::Partial, "Hecke", 2).await;
    assert!(other.unwrap());
    assert_eq!(
        scan_text::scanned(&mut tx, &HASH).await.unwrap(),
        scanned("Hecke", 2)
    );
    tx.commit().await.unwrap();
}

/// Reads the pages written in the file itself, after the magic line, split by `|`. `BAD` is a
/// page that hits a limit and `GONE` a sandbox that cannot run.
#[derive(Debug, Default)]
struct Pages {
    /// The pages asked for, as their content, and past the end as `""`.
    read: Mutex<Vec<String>>,
    /// The server is shut down while it looks for a page past the limit.
    stopped_at_the_check: bool,
    /// The household's switch, turned off while a page is read.
    turns_off: Option<Arc<AtomicBool>>,
}

/// The household's `read_scans`, which a test can change.
#[derive(Debug)]
struct Switch {
    on: Arc<AtomicBool>,
    /// How often it was read, and how many of those reads may answer "on".
    reads: AtomicUsize,
    on_reads: Arc<AtomicUsize>,
}

impl Settings for Switch {
    fn effective<'a>(
        &'a self,
        _: &'a TxScope,
    ) -> BoxFuture<'a, Result<EffectiveSettings, Problem>> {
        Box::pin(async {
            let read = self.reads.fetch_add(1, Ordering::Relaxed);
            let on =
                self.on.load(Ordering::Relaxed) && read < self.on_reads.load(Ordering::Relaxed);
            Ok(EffectiveSettings {
                household: serde_json::json!({"read_scans": on}),
                account: serde_json::json!({}),
            })
        })
    }
}

fn pages_of(input: &Path) -> Vec<String> {
    let body = std::fs::read_to_string(input).unwrap();
    let body = body.trim_start_matches("%PDF-1.4\n");
    body.split('|').map(str::to_owned).collect()
}

impl ReadPage for Pages {
    fn read<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        _: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Page> {
        assert!(work.is_dir() && input.is_absolute());
        if let Some(switch) = &self.turns_off {
            switch.store(false, Ordering::Relaxed);
        }
        let text = pages_of(input).into_iter().nth(page as usize - 1);
        self.read
            .lock()
            .unwrap()
            .push(text.clone().unwrap_or_default());
        let answer = match text.as_deref() {
            None => Page::End,
            Some("BAD") => Page::Skipped,
            Some("GONE") => Page::Pause,
            Some(text) => Page::Text(text.as_bytes().to_vec()),
        };
        Box::pin(async move { answer })
    }

    fn has_page<'a>(
        &'a self,
        input: &'a Path,
        _: &'a Path,
        page: u32,
        _: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Result<bool, Page>> {
        let has = page as usize <= pages_of(input).len();
        let answer = if self.stopped_at_the_check {
            Err(Page::Cancelled)
        } else {
            Ok(has)
        };
        Box::pin(async move { answer })
    }
}

struct World {
    db: stube_db::testing::TestDb,
    home: stube_sdk::HouseholdId,
    ctx: ModuleCtx,
    jobs: Arc<RecordedJobs>,
    blobs: Arc<FakeBlobs>,
    space: Uuid,
    dir: Uuid,
    counts: Counts,
    /// The turn to read a page, one per server.
    gate: Arc<Semaphore>,
    reads_scans: Arc<AtomicBool>,
    on_reads: Arc<AtomicUsize>,
}

impl World {
    async fn new() -> Self {
        let db = migrated().await;
        let home = household(db.db(), "A").await;
        let blobs = Arc::new(FakeBlobs::default());
        let jobs = Arc::new(RecordedJobs::default());
        let reads_scans = Arc::new(AtomicBool::new(true));
        let on_reads = Arc::new(AtomicUsize::new(usize::MAX));
        let settings = Arc::new(Switch {
            on: Arc::clone(&reads_scans),
            reads: AtomicUsize::new(0),
            on_reads: Arc::clone(&on_reads),
        });
        let ctx = context_with_services(
            db.db(),
            blobs.clone(),
            serde_json::Value::Null,
            settings,
            jobs.clone(),
        );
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
            gate: Arc::new(Semaphore::new(1)),
            reads_scans,
            on_reads,
        }
    }

    /// A managed PDF of these pages that the PDF reader recorded as `status`.
    async fn file(&self, name: &str, pages: &str, status: content_text::Status) -> (Uuid, Vec<u8>) {
        let bytes = format!("%PDF-1.4\n{pages}").into_bytes();
        let mut hash = [0_u8; 32];
        hash[..16].copy_from_slice(Uuid::now_v7().as_bytes());
        let blob = self.blobs.store(hash, &bytes, Some("application/pdf"));
        (self.node(name, &blob, status).await, blob)
    }

    async fn node(&self, name: &str, hash: &[u8], status: content_text::Status) -> Uuid {
        let mut tx = begin(self.db.db(), self.home).await;
        let id = file_with_content(
            &mut tx,
            self.space,
            self.dir,
            name,
            hash,
            Some("application/pdf"),
            100,
        )
        .await;
        content_text::store(&mut tx, hash, status, "")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// A scan: a PDF without a text layer.
    async fn scan(&self, name: &str, pages: &str) -> Vec<u8> {
        self.file(name, pages, content_text::Status::NoText).await.1
    }

    async fn run(&self, reader: &dyn ReadPage, budget: Budget) -> Report {
        let cancelled = || -> BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
        let scope = TxScope::for_job(self.home, scan_job::JOB);
        scan_job::run(
            &self.ctx,
            &scope,
            Some(reader),
            &self.gate,
            &cancelled,
            &self.counts,
            budget,
        )
        .await
        .unwrap()
    }

    /// A run of a job that may not read: paused, or without the programs.
    async fn run_without_a_reader(&self) -> Report {
        let cancelled = || -> BoxFuture<'static, ()> { Box::pin(std::future::pending()) };
        self.erase_until(&cancelled).await
    }

    async fn erase_until(&self, cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync)) -> Report {
        let scope = TxScope::for_job(self.home, scan_job::JOB);
        scan_job::run(
            &self.ctx,
            &scope,
            None,
            &self.gate,
            cancelled,
            &self.counts,
            Budget::RUN,
        )
        .await
        .unwrap()
    }

    /// Stores words for every file, as if each had been read.
    async fn words_for_every_file(&self) {
        self.sql(
            "INSERT INTO m_files.scan_text \
               (household_id, blob_hash, status, reader_version, step, text) \
             SELECT household_id, blob_hash, 'read', 1, 1, 'Zaunpfosten' \
             FROM m_files.nodes WHERE kind = 'file'",
        )
        .await;
    }

    fn turn(&self, on: bool) {
        self.reads_scans.store(on, Ordering::Relaxed);
    }

    async fn step(&self, hash: &[u8]) -> i64 {
        let mut tx = begin(self.db.db(), self.home).await;
        let scanned = scan_text::scanned(&mut tx, hash).await.unwrap();
        tx.commit().await.unwrap();
        scanned.unwrap().step
    }

    async fn sql(&self, statement: &'static str) {
        let mut tx = begin(self.db.db(), self.home).await;
        sqlx::query(statement).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn stored(&self, hash: &[u8]) -> Option<(String, String)> {
        let mut tx = begin(self.db.db(), self.home).await;
        let row: Option<(String, String)> = sqlx::query_as(
            "SELECT status, text FROM m_files.scan_text \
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

fn row(status: &str, text: &str) -> (String, String) {
    (status.to_owned(), text.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_is_read_and_its_document_asked_for() {
    let w = World::new().await;
    let (id, hash) = w
        .file(
            "Zaun.pdf",
            "Der Zaun-|pfosten",
            content_text::Status::NoText,
        )
        .await;

    let report = w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(report.finished, vec![Status::Read]);
    assert_eq!(
        w.stored(&hash).await.unwrap(),
        row("read", "Der Zaun-pfosten Zaunpfosten")
    );
    let index = w.jobs.of_kind("files.index");
    assert_eq!(index.len(), 1);
    assert!(index[0].payload.contains(&id.to_string()));
    // A waiting job may read the row before these words are committed.
    assert_eq!(index[0].dedup_key, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protected_or_encrypted_file_is_never_read() {
    use content_text::Status as Pdf;

    let w = World::new().await;
    for (name, status) in [
        ("protected.pdf", Pdf::Protected),
        ("bill.pdf", Pdf::NotPdf),
        ("broken.pdf", Pdf::Failed),
        ("big.pdf", Pdf::TooBig),
        ("later.pdf", Pdf::Later),
        ("text.pdf", Pdf::Text),
    ] {
        w.file(name, "Geheim", status).await;
    }
    let reader = Pages::default();

    let report = w.run(&reader, Budget::RUN).await;

    assert_eq!(report.finished, Vec::<Status>::new());
    assert!(reader.read.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_encrypted_scan_is_never_rendered() {
    const ENCRYPTED: &[u8] = include_bytes!("../testdata/pdf/owner-scan.pdf");
    let w = World::new().await;
    // The first version of the PDF reader recorded it as a scan.
    let hash = w.blobs.store([5; 32], ENCRYPTED, Some("application/pdf"));
    w.node("Vertrag.pdf", &hash, content_text::Status::NoText)
        .await;
    let reader = Pages::default();

    w.run(&reader, Budget::RUN).await;

    assert!(reader.read.lock().unwrap().is_empty());
    assert_eq!(w.stored(&hash).await, Some(row("protected", "")));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_scan_in_a_trashed_folder_is_not_read_and_loses_its_text() {
    let w = World::new().await;
    let old = w.scan("alt.pdf", "Zaunpfosten").await;
    w.run(&Pages::default(), Budget::RUN).await;
    let new = w.scan("neu.pdf", "Hecke").await;
    // Two levels up: the files' own folder keeps no mark.
    let mut tx = begin(w.db.db(), w.home).await;
    let inner = folder(&mut tx, w.space, w.dir, "Innen").await;
    sqlx::query("UPDATE m_files.nodes SET parent_id = $1 WHERE kind = 'file'")
        .bind(inner)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    w.sql("UPDATE m_files.nodes SET trashed_at = now() WHERE name = 'Belege'")
        .await;
    let reader = Pages::default();

    let report = w.run(&reader, Budget::RUN).await;

    assert_eq!(report.swept, 1);
    assert_eq!(w.stored(&old).await, None);
    assert_eq!(w.stored(&new).await, None);
    assert!(reader.read.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_scans_are_worked_off_newest_first() {
    let w = World::new().await;
    for name in ["mittel", "neu", "alt"] {
        w.scan(&format!("{name}.pdf"), name).await;
    }
    w.sql("UPDATE m_files.nodes SET modified_at = now() + interval '1 day' WHERE name = 'neu.pdf'")
        .await;
    w.sql("UPDATE m_files.nodes SET modified_at = now() - interval '1 day' WHERE name = 'alt.pdf'")
        .await;
    let reader = Pages::default();
    // No time to start a second file.
    let one = Budget {
        time: Duration::ZERO,
        ..Budget::RUN
    };

    for left in [true, true, false] {
        assert_eq!(w.run(&reader, one).await.more, left);
    }

    let mut read = reader.read.lock().unwrap().clone();
    read.retain(|page| !page.is_empty());
    assert_eq!(read, ["neu", "mittel", "alt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_past_the_limit_end_as_partial() {
    let w = World::new().await;
    let pages = |count| {
        (1..=count)
            .map(|n| format!("wort{n}"))
            .collect::<Vec<_>>()
            .join("|")
    };
    let long = w.scan("lang.pdf", &pages(40)).await;
    let full = w.scan("genau.pdf", &pages(30)).await;
    let reader = Pages::default();

    w.run(&reader, Budget::RUN).await;

    let (status, text) = w.stored(&long).await.unwrap();
    assert_eq!(status, "partial");
    assert!(text.ends_with("wort30"), "{text}");
    assert_eq!(w.stored(&full).await.unwrap().0, "read");
    assert!(!reader.read.lock().unwrap().contains(&"wort31".to_owned()));

    // Nor is a file worked on past its time; what was read so far is kept.
    let slow = w.scan("zeit.pdf", "erste|zweite").await;
    let budget = Budget {
        file_time: Duration::ZERO,
        ..Budget::RUN
    };
    w.run(&reader, budget).await;
    assert_eq!(w.stored(&slow).await.unwrap(), row("partial", "erste"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_shutdown_while_looking_past_the_limit_stores_nothing() {
    let w = World::new().await;
    let long = w.scan("lang.pdf", "eins|zwei").await;
    let reader = Pages {
        stopped_at_the_check: true,
        ..Pages::default()
    };
    // At the page limit, and at the time limit.
    for budget in [
        Budget {
            pages: 2,
            ..Budget::RUN
        },
        Budget {
            file_time: Duration::ZERO,
            ..Budget::RUN
        },
    ] {
        let report = w.run(&reader, budget).await;

        assert!(report.more);
        assert_eq!(report.finished, Vec::<Status>::new());
        assert_eq!(w.stored(&long).await, None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_household_with_nothing_to_read_takes_no_turn() {
    let mut w = World::new().await;
    // Somebody else has the turn and keeps it.
    w.gate = Arc::new(Semaphore::new(0));

    let report = tokio::time::timeout(
        Duration::from_secs(5),
        w.run(&Pages::default(), Budget::RUN),
    )
    .await
    .expect("nothing to read, nothing to wait for");

    assert!(!report.more);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_waited_too_long_for_its_turn_leaves_the_file() {
    let mut w = World::new().await;
    w.gate = Arc::new(Semaphore::new(0));
    let hash = w.scan("a.pdf", "Zaunpfosten").await;
    let budget = Budget {
        wait: Duration::from_millis(50),
        ..Budget::RUN
    };

    let report = w.run(&Pages::default(), budget).await;

    assert!(report.more && !report.paused);
    assert_eq!(w.stored(&hash).await, None);
}

/// Lets somebody else ask for the turn while page 1 is read, and writes down who did what.
#[derive(Debug)]
struct Waiting {
    pages: Pages,
    gate: Arc<Semaphore>,
    log: Arc<Mutex<Vec<String>>>,
}

impl ReadPage for Waiting {
    fn read<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Page> {
        Box::pin(async move {
            assert_eq!(self.gate.available_permits(), 0, "a page is read in turn");
            self.log.lock().unwrap().push(format!("page {page}"));
            if page == 1 {
                let (gate, log) = (self.gate.clone(), self.log.clone());
                tokio::spawn(async move {
                    let _turn = gate.acquire().await.unwrap();
                    log.lock().unwrap().push("another household".to_owned());
                });
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            self.pages.read(input, work, page, cancelled).await
        })
    }

    fn has_page<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Result<bool, Page>> {
        self.pages.has_page(input, work, page, cancelled)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn another_household_gets_its_turn_between_two_pages() {
    let w = World::new().await;
    w.scan("a.pdf", "eins|zwei").await;
    let reader = Waiting {
        pages: Pages::default(),
        gate: w.gate.clone(),
        log: Arc::default(),
    };

    w.run(&reader, Budget::RUN).await;

    let log = reader.log.lock().unwrap().clone();
    assert_eq!(log[..3], ["page 1", "another household", "page 2"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn waiting_for_a_turn_does_not_count_towards_the_time_of_a_file() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "eins|zwei").await;
    let turn = w.gate.clone().acquire_owned().await.unwrap();
    let release = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(1500)).await;
        drop(turn);
    });
    let budget = Budget {
        file_time: Duration::from_secs(1),
        ..Budget::RUN
    };

    w.run(&Pages::default(), budget).await;

    release.await.unwrap();
    assert_eq!(w.stored(&hash).await, Some(row("read", "eins zwei")));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_run_at_a_time_reads_the_scans_of_a_household() {
    let w = World::new().await;
    w.scan("a.pdf", "Zaunpfosten").await;
    let turn = w.gate.clone().acquire_owned().await.unwrap();
    let reader = Pages::default();
    let second = async {
        tokio::time::sleep(Duration::from_millis(500)).await;
        // The next minute's run, while the first still waits for its turn.
        let report = w.run(&reader, Budget::RUN).await;
        drop(turn);
        report
    };

    let (first, second) = tokio::join!(w.run(&reader, Budget::RUN), second);

    assert_eq!(first.finished, vec![Status::Read]);
    assert_eq!(second.finished, Vec::<Status>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_bad_page_does_not_lose_the_others() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "Zaunpfosten|BAD|Hecke").await;

    w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(
        w.stored(&hash).await.unwrap(),
        row("partial", "Zaunpfosten Hecke")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_scan_is_not_read_again() {
    let w = World::new().await;
    let bad = w.scan("kaputt.pdf", "BAD|BAD").await;
    let blank = w.scan("leer.pdf", " ").await;
    let reader = Pages::default();

    w.run(&reader, Budget::RUN).await;
    let reads = reader.read.lock().unwrap().len();
    let again = w.run(&reader, Budget::RUN).await;

    assert_eq!(w.stored(&bad).await.unwrap(), row("failed", ""));
    assert_eq!(w.stored(&blank).await.unwrap(), row("no-words", ""));
    assert_eq!(again.finished, Vec::<Status>::new());
    assert_eq!(reader.read.lock().unwrap().len(), reads);
    assert_eq!(w.jobs.of_kind("files.index").len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_storage_cannot_give_is_tried_later() {
    let w = World::new().await;
    let hash = [9_u8; 32];
    w.node("weg.pdf", &hash, content_text::Status::NoText).await;
    let reader = Pages::default();

    let first = w.run(&reader, Budget::RUN).await;
    let second = w.run(&reader, Budget::RUN).await;

    assert_eq!(first.finished, vec![Status::Later]);
    assert_eq!(second.finished, Vec::<Status>::new(), "not before its time");
    assert_eq!(w.stored(&hash).await.unwrap(), row("later", ""));
    w.sql("UPDATE m_files.scan_text SET retry_after = now() - interval '1 second'")
        .await;
    w.blobs
        .store(hash, b"%PDF-1.4\nZaunpfosten", Some("application/pdf"));
    assert_eq!(
        w.run(&reader, Budget::RUN).await.finished,
        vec![Status::Read]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sandbox_that_is_gone_pauses_the_run_and_stores_nothing() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "Zaunpfosten|GONE").await;

    let report = w.run(&Pages::default(), Budget::RUN).await;

    assert!(report.paused && report.more);
    assert_eq!(w.stored(&hash).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_raised_version_keeps_the_old_words_meanwhile() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "Zaunpfosten").await;
    w.run(&Pages::default(), Budget::RUN).await;
    let raised = Budget {
        version: scan_text::READER_VERSION + 1,
        ..Budget::RUN
    };
    let mut blob = [0_u8; 32];
    blob.copy_from_slice(&hash);

    // The new reader cannot run yet: the old words stay.
    w.blobs
        .store(blob, b"%PDF-1.4\nGONE", Some("application/pdf"));
    w.run(&Pages::default(), raised).await;
    assert_eq!(w.stored(&hash).await.unwrap(), row("read", "Zaunpfosten"));

    w.blobs
        .store(blob, b"%PDF-1.4\nHecke", Some("application/pdf"));
    w.run(&Pages::default(), raised).await;
    assert_eq!(w.stored(&hash).await.unwrap(), row("read", "Hecke"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_scan_loses_its_text() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "Zaunpfosten").await;
    w.run(&Pages::default(), Budget::RUN).await;
    w.sql("UPDATE m_files.nodes SET trashed_at = now() WHERE name = 'a.pdf'")
        .await;

    let report = w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(report.swept, 1);
    assert_eq!(w.stored(&hash).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_read_while_the_setting_is_off() {
    let w = World::new().await;
    w.turn(false);
    let hash = w.scan("a.pdf", "Zaunpfosten").await;
    let reader = Pages::default();

    let report = w.run(&reader, Budget::RUN).await;

    assert_eq!(report.finished, Vec::<Status>::new());
    assert!(reader.read.lock().unwrap().is_empty());
    assert_eq!(w.stored(&hash).await, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_it_off_erases_the_text() {
    let w = World::new().await;
    let words = w.scan("a.pdf", "Zaunpfosten").await;
    let blank = w.scan("leer.pdf", " ").await;
    w.run(&Pages::default(), Budget::RUN).await;
    let read_at_step = w.step(&words).await;
    let asked = w.jobs.of_kind("files.index").len();
    w.turn(false);

    // Erasing needs neither the programs nor a sandbox.
    let report = w.run_without_a_reader().await;

    assert_eq!(report.erased, 2);
    assert_eq!(w.stored(&words).await.unwrap(), row("off", ""));
    assert_eq!(w.stored(&blank).await.unwrap(), row("off", ""));
    assert_eq!(w.step(&words).await, read_at_step + 1);
    assert_eq!(w.step(&blank).await, 0, "no words were taken away");
    assert_eq!(w.jobs.of_kind("files.index").len(), asked + 1);
    assert_eq!(w.count("off"), 2);
    assert_eq!(w.run_without_a_reader().await.erased, 0);

    w.turn(true);
    w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(w.stored(&words).await.unwrap(), row("read", "Zaunpfosten"));
    assert_eq!(w.step(&words).await, read_at_step + 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_run_erases_every_batch() {
    let w = World::new().await;
    for n in 0..401 {
        w.scan(&format!("{n}.pdf"), "x").await;
    }
    w.words_for_every_file().await;
    w.turn(false);

    let report = w.run_without_a_reader().await;

    assert_eq!((report.erased, report.more), (401, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn erasing_stops_between_batches_when_the_job_is_cancelled() {
    let w = World::new().await;
    for n in 0..201 {
        w.scan(&format!("{n}.pdf"), "x").await;
    }
    w.words_for_every_file().await;
    w.turn(false);
    // Not yet cancelled before the first batch, cancelled before the second.
    let asked = AtomicUsize::new(0);
    let cancelled = || -> BoxFuture<'static, ()> {
        if asked.fetch_add(1, Ordering::Relaxed) == 0 {
            Box::pin(std::future::pending())
        } else {
            Box::pin(std::future::ready(()))
        }
    };

    let first = w.erase_until(&cancelled).await;
    let second = w.run_without_a_reader().await;

    assert_eq!((first.erased, first.more), (200, true));
    assert_eq!((second.erased, second.more), (1, false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_result_that_arrives_after_the_switch_is_not_kept() {
    let w = World::new().await;
    let first = w.scan("a.pdf", "Zaunpfosten").await;
    let second = w.scan("b.pdf", "Zaunpfosten").await;
    let reader = Pages {
        turns_off: Some(Arc::clone(&w.reads_scans)),
        ..Pages::default()
    };

    let report = w.run(&reader, Budget::RUN).await;

    assert_eq!(report.finished, Vec::<Status>::new());
    assert_eq!(
        (w.stored(&first).await, w.stored(&second).await),
        (None, None)
    );
    let pages = reader.read.lock().unwrap().clone();
    assert_eq!(
        pages.iter().filter(|page| !page.is_empty()).count(),
        1,
        "no further file is read"
    );
    assert_eq!(w.jobs.of_kind("files.index").len(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_switch_that_lands_while_a_result_is_stored_erases_it_at_once() {
    let w = World::new().await;
    let hash = w.scan("a.pdf", "Zaunpfosten").await;
    // On when the run starts and just before it stores, off right after.
    w.on_reads.store(2, Ordering::Relaxed);

    let report = w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(report.erased, 1);
    assert_eq!(w.stored(&hash).await, Some(row("off", "")));
    assert_eq!(w.step(&hash).await, 2);
    assert_eq!(w.jobs.of_kind("files.index").len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_counter_counts_scans_by_outcome() {
    let w = World::new().await;
    w.scan("a.pdf", "Zaunpfosten").await;
    w.scan("b.pdf", "BAD").await;
    w.scan("c.pdf", "Hecke|BAD").await;

    w.run(&Pages::default(), Budget::RUN).await;

    assert_eq!(
        [w.count("read"), w.count("failed"), w.count("partial")],
        [1, 1, 1]
    );
}

#[tokio::test]
async fn nothing_of_the_page_reaches_the_log() {
    let mut config = FilesConfig::default();
    config.sandbox_runner_path =
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-launcher.sh"));
    config.pdftoppm_path = Some("/bin/sh".into());
    config.tesseract_path = Some("/bin/sh".into());
    let reader = SandboxReader::from_config(&config).unwrap();
    let (log, _guard) = capture();
    let (page, _dir) = read_page(&reader, LETTER, 1).await;
    assert_eq!(page, Page::Skipped);
    let log = log.text();
    assert!(log.contains("page-text"), "the failure is logged: {log}");
    assert!(
        !log.contains("Zaunpfosten") && !log.contains("4711"),
        "{log}"
    );
}

#[tokio::test]
async fn a_shutdown_during_the_check_is_not_an_answer() {
    let mut config = FilesConfig::default();
    config.sandbox_runner_path =
        Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake-launcher.sh"));
    config.pdftoppm_path = Some("/bin/sh".into());
    config.tesseract_path = Some("/bin/sh".into());
    let reader = SandboxReader::from_config(&config).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("source.pdf");
    std::fs::write(&input, LETTER).unwrap();
    let shut_down = || -> BoxFuture<'static, ()> { Box::pin(std::future::ready(())) };

    let has = reader.has_page(&input, dir.path(), 31, &shut_down).await;

    assert_eq!(has, Err(Page::Cancelled));
}

// The tests below need a Linux kernel with Landlock, `stube-photos-sandbox` (point
// `STUBE_PHOTOS_SANDBOX` at it), poppler and Tesseract with German data: the server image's
// packages. `deploy/tests/decoder_tests.sh` runs them.

fn real() -> SandboxReader {
    let mut config = FilesConfig::default();
    config.pdftoppm_path = std::env::var_os("STUBE_TEST_PDFTOPPM").map(Into::into);
    config.tesseract_path = std::env::var_os("STUBE_TEST_TESSERACT").map(Into::into);
    SandboxReader::from_config(&config)
        .expect("the sandbox launcher, pdftoppm and tesseract are installed")
}

/// The words of page 1 of `pdf`.
async fn words(pdf: &[u8]) -> String {
    let (page, _dir) = read_page(&real(), pdf, 1).await;
    let Page::Text(text) = page else {
        panic!("the page was not read: {page:?}");
    };
    String::from_utf8(text).unwrap()
}

fn assert_has(text: &str, words: &[&str]) {
    for word in words {
        assert!(text.contains(word), "{word} missing in {text}");
    }
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_scanned_page_gives_its_printed_word() {
    assert_has(
        &words(LETTER).await,
        &["Zaunpfosten", "überweisen", "Zählernummer", "Grüßen"],
    );
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_sideways_page_is_read() {
    assert_has(&words(SIDEWAYS).await, &["Zaunpfosten", "überweisen"]);
}

/// The longer words of `text`, as printed; figures are left out.
fn printed_words(text: &str) -> std::collections::BTreeSet<String> {
    text.split(|c: char| !c.is_alphabetic())
        .filter(|word| word.chars().count() > 3)
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_crooked_page_gives_the_words_of_the_straight_one() {
    let straight = printed_words(&words(LETTER).await);
    for (degrees, pdf) in [("2.5", TILTED_25), ("-4", TILTED_40)] {
        let crooked = printed_words(&words(pdf).await);
        let lost: Vec<_> = straight.difference(&crooked).collect();
        assert!(lost.is_empty(), "{degrees} degrees: {lost:?} missing");
    }
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_an_english_page_is_read() {
    assert_has(
        &words(ENGLISH).await,
        &["orchard", "allotment", "contribution"],
    );
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_page_past_the_end_is_the_end() {
    let (page, _dir) = read_page(&real(), LETTER, 2).await;
    assert_eq!(page, Page::End);
}

/// A one-page PDF of `side` points square whose only content is a grey image of `pixels`
/// square pixels, stored as `data`, with `filter` naming how it is encoded.
fn scan_of(side: u32, pixels: u32, filter: &str, data: &[u8]) -> Vec<u8> {
    let content = format!("q {side} 0 0 {side} 0 0 cm /Im1 Do Q");
    let mut out = b"%PDF-1.4\n".to_vec();
    let objects: [Vec<u8>; 5] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {side} {side}] /Contents 4 0 R \
             /Resources << /XObject << /Im1 5 0 R >> >> >>"
        )
        .into_bytes(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        )
        .into_bytes(),
        [
            format!(
                "<< /Type /XObject /Subtype /Image /Width {pixels} /Height {pixels} \
                 /ColorSpace /DeviceGray /BitsPerComponent 8 {filter}\
                 /Length {} >>\nstream\n",
                data.len()
            )
            .as_bytes(),
            data,
            b"\nendstream",
        ]
        .concat(),
    ];
    let mut offsets = Vec::new();
    for (n, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(b"xref\n0 6\n0000000000 65535 f \n");
    for offset in offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );
    out
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_huge_page_is_bounded() {
    // 200 inches square with 400 million pixels, in 6 MB (run length: 128 equal bytes in 2).
    let mut data = [129_u8, 0xff].repeat(20_000 * 20_000 / 128);
    data.push(128); // end of data
    let pdf = scan_of(14_400, 20_000, "/Filter /RunLengthDecode ", &data);
    let started = Instant::now();
    let (page, dir) = read_page(&real(), &pdf, 1).await;
    assert!(matches!(page, Page::Text(_) | Page::Skipped), "{page:?}");
    assert!(started.elapsed() < Duration::from_secs(85));
    let bitmap = std::fs::metadata(dir.path().join("work/page.pgm")).map_or(0, |m| m.len());
    assert!(bitmap <= 3508 * 3508 + 32, "{bitmap}");
}

#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_a_noise_page_is_stopped_or_empty() {
    let mut state = 4711_u64;
    let data: Vec<u8> = std::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()[0]
    })
    .take(1500 * 1500)
    .collect();
    let (page, _dir) = read_page(&real(), &scan_of(595, 1500, "", &data), 1).await;
    match page {
        Page::Skipped => {}
        Page::Text(text) => {
            let text = String::from_utf8_lossy(&text);
            assert!(text.len() < 2_000, "{text}");
        }
        other => panic!("{other:?}"),
    }
}

/// Files makes this PDF from photographs of the letter (`web/src/letter-pdf.ts`).
#[tokio::test]
#[ignore = "needs Linux with Landlock, poppler, tesseract and the sandbox launcher"]
async fn real_photographed_pages_give_their_words() {
    let printed = printed_words(&words(LETTER).await);
    for (number, page) in [(1, "straight"), (2, "shaded"), (3, "skewed")] {
        let (read, _dir) = read_page(&real(), PHOTOS, number).await;
        let Page::Text(text) = read else {
            panic!("the {page} page was not read: {read:?}");
        };
        let read = printed_words(&String::from_utf8(text).unwrap());
        let lost: Vec<_> = printed.difference(&read).collect();
        assert!(lost.is_empty(), "{page}: {lost:?} missing");
    }
}
