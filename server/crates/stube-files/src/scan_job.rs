//! Finding a scanned PDF by its printed words (files-search-scans). The recurring job
//! `files.scan-text` takes the PDFs the PDF reader recorded as `no-text`, newest first, reads
//! them page by page through the sandbox launcher and stores what it found in
//! [`crate::scan_text`]; the search document of the file then holds those words. For a
//! household that turned reading off it erases them instead.
//!
//! A scan's words, its name and the programs' messages never reach a log, an event, a trace
//! or an error: this module logs a count and a status word, nothing else.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use stube_sdk::jobs::{JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob, typed_handler};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    BlobHash, BoxFuture, ByteRange, Contributions, GlobalId, HouseholdId, HouseholdTx, ModuleCtx,
    Problem,
};
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::content_text::{self, Pending};
use crate::jobs::Slot;
use crate::page_reader::{Page, ReadPage, SandboxReader};
use crate::pdf_text::{self, Copied, PAUSE, RETRY_AFTER, error_code, forget_busy, note_busy};
use crate::scan_text::{self, READER_VERSION, Status};

/// The recurring job that reads the scans of one household.
pub const JOB: &str = "files.scan-text";

/// The queue the job runs on: a long scan never holds up the text of a PDF or another module.
pub const QUEUE: &str = "files-scan";

/// How long a run goes on starting files.
pub const RUN_TIME: Duration = Duration::from_secs(45);

/// The pages read of one scan; a longer one is found by its first part.
pub const MAX_PAGES: u32 = 30;

/// How long one file is worked on, apart from finishing the page it is on.
pub const FILE_TIME: Duration = Duration::from_secs(5 * 60);

/// How long a run waits for its turn to read a page before it leaves the file to a later run.
pub const TURN_WAIT: Duration = Duration::from_secs(5 * 60);

/// The files one run looks at; [`RUN_TIME`] ends a run long before.
const RUN_FILES: i64 = 100;
/// The unreferenced rows one run removes at most.
const SWEEP_ROWS: i64 = 200;
/// The rows one run erases at most after reading was turned off.
const ERASE_ROWS: i64 = 200;

/// The counter of finished scans by status, `stube_files_scan_text_total{status}`. It has no
/// household label.
pub type Counts = Family<Vec<(String, String)>, Counter>;

/// What one run of the job did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// How many files ended in each status.
    pub finished: Vec<Status>,
    /// Files are left over for the next run.
    pub more: bool,
    /// The run stopped because scratch is short or the sandbox is unavailable.
    pub paused: bool,
    /// Rows no live file holds the hash of, removed.
    pub swept: u64,
    /// Rows erased because the household turned reading off.
    pub erased: u64,
}

/// How one run is bounded.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// How long it may go on starting files.
    pub time: Duration,
    /// The pages read of one file.
    pub pages: u32,
    /// How long one file is worked on.
    pub file_time: Duration,
    /// The reader version it works to: rows of an older one are read again.
    pub version: i16,
    /// How long a file that could not be read waits before the next try.
    pub retry: Duration,
    /// How long it waits for its turn to read a page.
    pub wait: Duration,
}

impl Budget {
    /// The bounds of a scheduled run.
    pub const RUN: Self = Self {
        time: RUN_TIME,
        pages: MAX_PAGES,
        file_time: FILE_TIME,
        version: READER_VERSION,
        retry: RETRY_AFTER,
        wait: TURN_WAIT,
    };
}

/// How reading one file ended.
enum Outcome {
    /// Its pages were read: what to store.
    Words(Status, String),
    /// The file has no live holder any more; nothing is stored.
    Skipped,
    /// The file could not be read from storage; it waits for another try.
    Later,
    /// Stop the run: no sandbox can run.
    Pause,
    /// Scratch or the launcher refused: stop the run, unless the same content did it before.
    Busy,
    /// Stop the run: the job was cancelled.
    Cancelled,
    /// Stop the run: the turn to read a page did not come.
    NoTurn,
}

/// Removes words nobody holds. Then, for a household that turned reading off, erases the rest;
/// otherwise reads scans that have no words yet, unless there is no `reader` to do it with.
/// `gate` gives the turn to read one page; the run takes it page by page, so that a household
/// with nothing to read never holds it and another household's scan goes on between two
/// pages. A second run of a household that is being read reads nothing.
///
/// # Errors
///
/// The database or the settings service refuses.
pub async fn run(
    ctx: &ModuleCtx,
    scope: &TxScope,
    reader: Option<&dyn ReadPage>,
    gate: &Semaphore,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    counts: &Counts,
    budget: Budget,
) -> Result<Report, Problem> {
    let mut report = Report::default();
    let mut tx = ctx.begin(scope).await?;
    report.swept = scan_text::sweep(&mut tx, SWEEP_ROWS).await?;
    tx.commit().await?;
    if !crate::settings::read_scans(ctx, scope).await? {
        erase_all(ctx, scope, cancelled, counts, &mut report).await?;
        return Ok(report);
    }
    let Some(reader) = reader else {
        return Ok(report);
    };
    let Some(_reading) = Reading::start(scope.household()) else {
        report.more = true;
        return Ok(report);
    };
    let mut tx = ctx.begin(scope).await?;
    let pending = scan_text::pending(&mut tx, RUN_FILES + 1, budget.version).await?;
    tx.commit().await?;
    let limit = usize::try_from(RUN_FILES).unwrap_or(usize::MAX);
    report.more = pending.len() > limit;
    let started = Instant::now();
    for (index, file) in pending.into_iter().take(limit).enumerate() {
        if index > 0 && started.elapsed() >= budget.time {
            report.more = true;
            break;
        }
        let outcome = read_one(ctx, scope, reader, gate, cancelled, &file, &budget).await?;
        if !matches!(outcome, Outcome::Busy) {
            forget_busy(&file.blob_hash);
        }
        // Reading may have been turned off meanwhile: keep nothing, and leave the rest.
        if !crate::settings::read_scans(ctx, scope).await? {
            report.more = true;
            break;
        }
        let status = match outcome {
            Outcome::Words(status, text) => {
                store(ctx, scope, &file, status, &text, budget.version).await?
            }
            Outcome::Later => {
                defer(ctx, scope, &file, &budget).await?;
                Status::Later
            }
            Outcome::Skipped => continue,
            // The third pause in a row on the same content is probably its own doing.
            Outcome::Busy if note_busy(&file.blob_hash) => {
                defer(ctx, scope, &file, &budget).await?;
                Status::Later
            }
            Outcome::Pause | Outcome::Busy => {
                report.paused = true;
                report.more = true;
                break;
            }
            Outcome::Cancelled | Outcome::NoTurn => {
                report.more = true;
                break;
            }
        };
        counter(counts, status).inc();
        report.finished.push(status);
        // The switch may have landed while the result was stored, after the check above:
        // those words go at once.
        if !crate::settings::read_scans(ctx, scope).await? {
            erase_all(ctx, scope, cancelled, counts, &mut report).await?;
            break;
        }
    }
    Ok(report)
}

fn counter(counts: &Counts, status: Status) -> Counter {
    counts
        .get_or_create(&vec![("status".to_owned(), status.as_str().to_owned())])
        .clone()
}

/// Erases the stored words of a household that turned reading off, a batch per transaction,
/// until none are left. A cancelled job stops between batches and leaves the rest to the next
/// run.
async fn erase_all(
    ctx: &ModuleCtx,
    scope: &TxScope,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    counts: &Counts,
    report: &mut Report,
) -> Result<(), Problem> {
    loop {
        if cancelled().now_or_never().is_some() {
            report.more = true;
            return Ok(());
        }
        let erased = erase(ctx, scope, counts).await?;
        report.erased += erased;
        if erased < ERASE_ROWS.unsigned_abs() {
            return Ok(());
        }
    }
}

/// Erases a batch of stored words and has the index job take them out of search, in one
/// transaction.
async fn erase(ctx: &ModuleCtx, scope: &TxScope, counts: &Counts) -> Result<u64, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let rows = scan_text::erase(&mut tx, ERASE_ROWS).await?;
    for (hash, _) in rows.iter().filter(|(_, held)| *held) {
        ask_for_documents(ctx, &mut tx, hash).await?;
    }
    tx.commit().await?;
    let erased = rows.len() as u64;
    if erased > 0 {
        counter(counts, Status::Off).inc_by(erased);
    }
    Ok(erased)
}

/// Has the index job look at the files that hold `hash`.
async fn ask_for_documents(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    hash: &[u8],
) -> Result<(), Problem> {
    let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    for (id, node_version) in content_text::holders(tx, hash).await? {
        let id =
            GlobalId::from_parts("files", "file", id).map_err(|error| Problem::internal(&error))?;
        let request = crate::search::words_index_request(&id, node_version)
            .map_err(|error| Problem::internal(&error))?;
        jobs.enqueue(tx, request)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    Ok(())
}

/// Copies one file to scratch and reads its pages.
async fn read_one(
    ctx: &ModuleCtx,
    scope: &TxScope,
    reader: &dyn ReadPage,
    gate: &Semaphore,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    file: &Pending,
    budget: &Budget,
) -> Result<Outcome, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let holders = content_text::holders(&mut tx, &file.blob_hash).await?;
    tx.commit().await?;
    let Some((holder, _)) = holders.first().copied() else {
        return Ok(Outcome::Skipped);
    };
    let hash: [u8; 32] = file
        .blob_hash
        .as_slice()
        .try_into()
        .map_err(|_| Problem::internal(&pdf_text::InvalidHash))?;
    let id =
        GlobalId::from_parts("files", "file", holder).map_err(|error| Problem::internal(&error))?;
    let blob = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .read(scope, &id, &BlobHash::from_bytes(hash), ByteRange::Full)
        .await;
    let Ok(blob) = blob else {
        return Ok(Outcome::Later);
    };
    let scratch = ctx.scratch().map_err(|error| Problem::internal(&error))?;
    let directory = format!("files-scan-text-{}", Uuid::now_v7());
    let source = format!("{directory}/source.pdf");
    let output = format!("{directory}/output");
    let outcome = match pdf_text::copy_pdf(scratch, &source, &output, blob.body).await {
        Copied::Ready(_, input, work) => {
            read_pages(reader, gate, &input, &work, cancelled, budget).await
        }
        // The PDF reader saw a PDF of a readable size in this very content.
        Copied::NotPdf | Copied::TooBig(_) => Outcome::Words(Status::Failed, String::new()),
        // The first version of the PDF reader recorded some encrypted files as scans.
        Copied::Encrypted(_) => Outcome::Words(Status::Protected, String::new()),
        Copied::Later => Outcome::Later,
        Copied::Busy => Outcome::Busy,
    };
    let _ = scratch.remove(&directory).await;
    Ok(outcome)
}

/// The turn to read one page, handed out in the order asked for.
async fn turn<'a>(
    gate: &'a Semaphore,
    wait: Duration,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
) -> Result<SemaphorePermit<'a>, Outcome> {
    tokio::select! {
        biased;
        () = cancelled() => Err(Outcome::Cancelled),
        turn = tokio::time::timeout(wait, gate.acquire()) => match turn {
            Ok(Ok(turn)) => Ok(turn),
            _ => Err(Outcome::NoTurn),
        },
    }
}

/// Why the run stops when it cannot tell whether there is another page.
fn stopped(why: &Page) -> Outcome {
    match why {
        Page::Pause => Outcome::Pause,
        Page::Busy => Outcome::Busy,
        _ => Outcome::Cancelled,
    }
}

/// Reads the pages of the PDF at `input`, one at a time, within the budget. The time of a
/// file is what its pages took, not the waiting for a turn.
async fn read_pages(
    reader: &dyn ReadPage,
    gate: &Semaphore,
    input: &Path,
    work: &Path,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    budget: &Budget,
) -> Outcome {
    let mut worked = Duration::ZERO;
    let mut text = String::new();
    let mut pages_read = 0;
    let mut complete = true;
    for page in 1..=budget.pages {
        let _turn = match turn(gate, budget.wait, cancelled).await {
            Ok(turn) => turn,
            Err(stop) => return stop,
        };
        let began = Instant::now();
        if page > 1 && worked >= budget.file_time {
            match reader.has_page(input, work, page, cancelled).await {
                Ok(more) => complete = !more,
                Err(why) => return stopped(&why),
            }
            break;
        }
        match reader.read(input, work, page, cancelled).await {
            Page::Text(words) => {
                pages_read += 1;
                text.push_str(&String::from_utf8_lossy(&words));
                text.push('\n');
            }
            Page::End => break,
            Page::Skipped => complete = false,
            Page::Pause => return Outcome::Pause,
            Page::Busy => return Outcome::Busy,
            Page::Cancelled => return Outcome::Cancelled,
        }
        if page == budget.pages {
            match reader.has_page(input, work, page + 1, cancelled).await {
                Ok(more) => complete &= !more,
                Err(why) => return stopped(&why),
            }
        }
        worked += began.elapsed();
    }
    if pages_read == 0 {
        return Outcome::Words(Status::Failed, String::new());
    }
    let words = pdf_text::clean(&text);
    let status = match (words.is_empty(), complete) {
        (true, _) => Status::NoWords,
        (false, true) => Status::Read,
        (false, false) => Status::Partial,
    };
    Outcome::Words(status, words)
}

/// Stores what was read; a file whose words the database refuses is stored as failed, so
/// that the next run starts with another file.
async fn store(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file: &Pending,
    status: Status,
    text: &str,
    version: i16,
) -> Result<Status, Problem> {
    if store_words(ctx, scope, file, status, text, version)
        .await
        .is_ok()
    {
        return Ok(status);
    }
    store_words(ctx, scope, file, Status::Failed, "", version).await?;
    Ok(Status::Failed)
}

/// Stores the outcome of one file and has the index job look at the files that hold it, in
/// one transaction.
async fn store_words(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file: &Pending,
    status: Status,
    text: &str,
    version: i16,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    if scan_text::store(&mut tx, &file.blob_hash, status, text, version).await? {
        ask_for_documents(ctx, &mut tx, &file.blob_hash).await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn defer(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file: &Pending,
    budget: &Budget,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    scan_text::defer(&mut tx, &file.blob_hash, budget.version, budget.retry).await?;
    tx.commit().await?;
    Ok(())
}

/// At most one page is read at a time on this server, whatever the household, apart from the
/// PDF reader's own gate.
static GATE: Semaphore = Semaphore::const_new(1);

/// The households a run is reading the scans of.
static READING: Mutex<BTreeSet<HouseholdId>> = Mutex::new(BTreeSet::new());

/// Marks a household as being read for as long as it lives.
struct Reading(HouseholdId);

impl Reading {
    fn start(household: HouseholdId) -> Option<Self> {
        let added = READING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(household);
        added.then(|| Self(household))
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        READING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
    }
}

/// Until when the job rests, after scratch pressure or a missing sandbox.
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the missing reader was already reported.
static UNAVAILABLE_REPORTED: AtomicBool = AtomicBool::new(false);

/// The reader, unless the job rests or the programs are not there.
fn available_reader(ctx: &ModuleCtx) -> Option<SandboxReader> {
    let paused = PAUSED_UNTIL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|until| Instant::now() < until);
    if paused {
        return None;
    }
    let reader = ctx
        .config::<FilesConfig>()
        .ok()
        .and_then(|config| SandboxReader::from_config(&config));
    if reader.is_none() && !UNAVAILABLE_REPORTED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "Reading scans is unavailable: the sandbox launcher, pdftoppm or tesseract was not found; scans stay found by name"
        );
    }
    reader
}

/// Adds the job and its schedule: every minute per household.
pub(crate) fn contribute(contributions: &mut Contributions, slot: &Slot, counts: &Counts) {
    let slot = Arc::clone(slot);
    let counts = counts.clone();
    contributions.add(
        JobKind::new(
            JOB,
            typed_handler(move |job, _: Empty| job_run(Arc::clone(&slot), job, counts.clone())),
        )
        .queue(QUEUE)
        .priority(-1)
        .lease(Duration::from_secs(150)),
    );
    contributions.add(RecurringJob::new(JOB, JOB, "*/1 * * * *").per_household());
}

/// The job takes no parameters: it works on its household's scans.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

impl JobPayload for Empty {
    const KIND: &'static str = JOB;
}

async fn job_run(slot: Slot, job: JobCtx, counts: Counts) -> JobOutcome {
    let Some(ctx) = slot.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("wrong-scope"),
        };
    };
    // Without a reader the run still sweeps and erases.
    let reader = available_reader(ctx);
    let reader = reader.as_ref().map(|reader| {
        let reader: &dyn ReadPage = reader;
        reader
    });
    let cancelled = || job.cancelled();
    match run(ctx, &scope, reader, &GATE, &cancelled, &counts, Budget::RUN).await {
        Ok(report) => {
            if report.paused {
                *PAUSED_UNTIL.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Instant::now() + PAUSE);
                tracing::warn!(
                    "Reading scans is paused for 15 minutes: scratch space or sandbox unavailable"
                );
            } else {
                tracing::debug!(
                    files = report.finished.len(),
                    more = report.more,
                    "scan run"
                );
            }
            JobOutcome::Done
        }
        Err(problem) => {
            tracing::warn!(problem = ?problem, "Reading scans failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("scan-text-failed"),
            }
        }
    }
}
