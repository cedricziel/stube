//! Finding a PDF or an office document by the words in it (files-search-pdf-text,
//! household-paperwork design D7). The recurring job `files.pdf-text`
//! reads each such file of a household that has no stored words yet, one at a time and in small runs,
//! through the sandbox launcher, and stores what it found in [`crate::content_text`]; the search
//! document of the file then holds those words.
//!
//! A document's text, its name and the extractor's messages never reach a log, an event, a
//! trace or an error: this module logs a count and a status word, nothing else.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures_util::StreamExt as _;
use prometheus_client::metrics::counter::Counter;
use prometheus_client::metrics::family::Family;
use stube_sandbox::{Failure, Limits, Request};
use stube_sdk::jobs::{
    ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob, typed_handler,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BlobHash, BoxFuture, ByteRange, Contributions, GlobalId, ModuleCtx, Problem};
use tokio::io::AsyncWriteExt as _;
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::content_text::{
    self, MAX_OFFICE_BYTES, MAX_PDF_BYTES, MAX_TEXT_BYTES, Pending, Status, Versions,
};
use crate::document_text;
use crate::jobs::Slot;

/// The recurring job that reads the PDFs and office documents of one household.
pub const JOB: &str = "files.pdf-text";

/// The queue the job runs on, so that it never waits behind or holds up another module's jobs.
pub const QUEUE: &str = "files-pdf";

/// The files one run reads at most.
pub const RUN_FILES: i64 = 20;

/// How long a run goes on starting files.
pub const RUN_TIME: Duration = Duration::from_secs(30);

/// How long scratch or disk pressure, or a missing sandbox, pauses the job on this server.
pub const PAUSE: Duration = Duration::from_secs(15 * 60);

/// How long a file waits after the storage could not give it, or the machine refused it three
/// times in a row, before it is read again. Files never tried go first.
pub const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);

/// How many pauses in a row on the same content send it to the back of the line.
const BUSY_LIMIT: u32 = 3;

/// The time one file may take, as wall and CPU time.
const FILE_TIME: Duration = Duration::from_secs(30);
/// The address space the extractor may use.
const FILE_MEMORY: u64 = 512 * 1024 * 1024;
/// The most bytes the extractor may write.
const OUTPUT_BYTES: u64 = 1024 * 1024;
/// The pages read; a longer PDF is found by its first part.
const PAGES: &str = "200";
/// The unreferenced rows one run removes at most.
const SWEEP_ROWS: i64 = 200;

/// The counter of finished files by status, `stube_files_pdf_text_total{status}`. It has no
/// household label.
pub type Counts = Family<Vec<(String, String)>, Counter>;

/// What one run of the job did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// How many files ended in each status.
    pub finished: Vec<Status>,
    /// Files are left over for the next run.
    pub more: bool,
    /// The run stopped because scratch or disk is short or the sandbox is unavailable.
    pub paused: bool,
    /// Rows no live file holds the hash of, removed.
    pub swept: u64,
}

/// How one run is bounded.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    /// The most files.
    pub files: i64,
    /// How long it may go on starting files.
    pub time: Duration,
    /// The version of the PDF reader it works to: rows of an older one are read again.
    pub version: i16,
    /// The same for the reader of office documents.
    pub office: i16,
    /// How long a file that could not be read waits before the next try.
    pub retry: Duration,
}

impl Budget {
    /// The bounds of a scheduled run.
    pub const RUN: Self = Self {
        files: RUN_FILES,
        time: RUN_TIME,
        version: content_text::EXTRACTOR_VERSION,
        office: content_text::OFFICE_VERSION,
        retry: RETRY_AFTER,
    };
}

/// What the extractor gave back for one file, before it is turned into a status.
#[derive(Debug, PartialEq, Eq)]
pub enum Raw {
    /// The text it wrote.
    Output(Vec<u8>),
    /// It stopped with this exit code.
    Exited(i32),
    /// It ran out of time, memory or output.
    TooBig,
    /// It was killed, or its launcher failed on this file.
    Failed,
    /// Nothing can be run now: no sandbox can start.
    Pause,
    /// Scratch is short or the launcher did not start, which may be this file's doing.
    Busy,
    /// The job was cancelled.
    Cancelled,
}

/// What a file is by its first bytes, and so which reader is given it. Names and types only say
/// which files are looked at: a copy with another name must not cost a PDF its words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A PDF.
    Pdf,
    /// A ZIP file that is an office document by its type or name.
    Office,
}

/// Reads the text of one file.
pub trait Extract: Send + Sync + fmt::Debug {
    /// Whether there is a reader for `kind`.
    fn has(&self, _kind: Kind) -> bool {
        true
    }

    /// Extracts the file at the absolute path `input`; `work` is the one directory the
    /// extractor may write to.
    fn extract<'a>(
        &'a self,
        kind: Kind,
        input: &'a Path,
        work: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Raw>;
}

/// `pdftotext` and `stube-document-text`, run through the sandbox launcher.
#[derive(Debug)]
pub struct SandboxExtract {
    runner: PathBuf,
    pdftotext: Option<PathBuf>,
    office: Option<document_text::Reader>,
    allow_weak_sandbox: bool,
}

impl SandboxExtract {
    /// The readers the configuration and the host provide, or `None` when the launcher or both
    /// programs cannot be found; files without a reader stay found by their names.
    #[must_use]
    pub fn from_config(config: &FilesConfig) -> Option<Self> {
        let runner = stube_sandbox::resolve_runner(config.sandbox_runner_path.as_deref())?;
        let pdftotext = match &config.pdftotext_path {
            Some(path) => path.canonicalize().ok(),
            None => ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
                .into_iter()
                .map(|dir| Path::new(dir).join("pdftotext"))
                .find(|path| stube_sandbox::executable_file(path)),
        }
        .filter(|path| stube_sandbox::executable_file(path));
        let office = document_text::Reader::from_config(config);
        (pdftotext.is_some() || office.is_some()).then_some(Self {
            runner,
            pdftotext,
            office,
            allow_weak_sandbox: config.allow_weak_sandbox,
        })
    }

    async fn pdf(
        &self,
        input: &Path,
        work: &Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> Result<Vec<u8>, Failure> {
        let Some(pdftotext) = &self.pdftotext else {
            return Err(Failure::Permanent("sandbox-unavailable"));
        };
        let limits = Limits {
            timeout: FILE_TIME,
            memory_bytes: FILE_MEMORY,
            output_bytes: OUTPUT_BYTES,
            allow_weak_sandbox: self.allow_weak_sandbox,
        };
        // `-raw` keeps a hyphen at the end of a line, which poppler's reading order drops
        // together with the line break, so that `Nebenkosten-` and `abrechnung` would
        // lose their parts; `clean` joins them again and keeps both forms.
        let arguments = ["-q", "-raw", "-nopgbrk", "-enc", "UTF-8", "-l", PAGES]
            .into_iter()
            .map(str::to_owned)
            .chain([input.to_string_lossy().into_owned(), "-".to_owned()])
            .collect();
        let request = Request {
            executable: pdftotext,
            stage: "pdf-text",
            input,
            output_dir: work,
            arguments,
            thumbhash_image: None,
            thumbhash_output: None,
            quiet: true,
        };
        stube_sandbox::run(&self.runner, limits, cancelled, request).await
    }
}

impl Extract for SandboxExtract {
    fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Pdf => self.pdftotext.is_some(),
            Kind::Office => self.office.is_some(),
        }
    }

    fn extract<'a>(
        &'a self,
        kind: Kind,
        input: &'a Path,
        work: &'a Path,
        cancelled: BoxFuture<'static, ()>,
    ) -> BoxFuture<'a, Raw> {
        Box::pin(async move {
            let result = match (kind, &self.office) {
                (Kind::Office, Some(reader)) => reader.read(input, work, cancelled).await,
                (Kind::Office, None) => Err(Failure::Permanent("sandbox-unavailable")),
                (Kind::Pdf, _) => self.pdf(input, work, cancelled).await,
            };
            match result {
                Ok(bytes) => Raw::Output(bytes),
                Err(Failure::Exited(code)) => Raw::Exited(code),
                Err(Failure::Permanent("timeout" | "decoder-output-limit")) => Raw::TooBig,
                Err(Failure::Permanent("sandbox-unavailable")) => Raw::Pause,
                Err(Failure::Retry("cancelled")) => Raw::Cancelled,
                // Scratch pressure, or any other retry (a launcher that did not start): the
                // machine's trouble, or the file's own, if it fills scratch by itself.
                Err(Failure::Scratch { .. } | Failure::Retry(_)) => Raw::Busy,
                Err(_) => Raw::Failed,
            }
        })
    }
}

/// The words of `raw` as stored: control characters and NUL gone (PostgreSQL refuses NUL in
/// text), white space collapsed, a word split at the end of a line joined, and the whole cut at
/// 256 KiB on a character boundary.
///
/// A word hyphenated at a line end (`Nebenkosten-` then `abrechnung`) stays findable by both
/// parts, as `Nebenkosten-abrechnung`, and by the joined word, which is added after the text
/// as long as the limit has room for it.
#[must_use]
pub fn clean(raw: &str) -> String {
    let printable: String = raw
        .chars()
        .filter(|c| c.is_whitespace() || !c.is_control())
        .collect();
    let (text, joined) = join_hyphenated(&printable);
    let mut words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    cut(&mut words, MAX_TEXT_BYTES);
    for word in joined {
        if words.len() + 1 + word.len() > MAX_TEXT_BYTES {
            break;
        }
        words.push(' ');
        words.push_str(&word);
    }
    words
}

/// `text` with every `-` at the end of a line, between a letter and a lower-case letter on the
/// next line, kept and its line break removed, and the joined words.
fn join_hyphenated(text: &str) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut joined = Vec::new();
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let line_end = line.trim_end_matches([' ', '\t', '\r']);
        let hyphenated = lines.peek().filter(|next| {
            line_end.ends_with(['-', '\u{ad}', '\u{2010}'])
                && line_end
                    .trim_end_matches(['-', '\u{ad}', '\u{2010}'])
                    .chars()
                    .next_back()
                    .is_some_and(char::is_alphabetic)
                && next
                    .trim_start()
                    .chars()
                    .next()
                    .is_some_and(char::is_lowercase)
        });
        if let Some(next) = hyphenated {
            let head = line_end.trim_end_matches(['-', '\u{ad}', '\u{2010}']);
            let start = head
                .char_indices()
                .rev()
                .take_while(|(_, c)| c.is_alphabetic())
                .last()
                .map_or(head.len(), |(index, _)| index);
            let tail: String = next
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphabetic())
                .collect();
            joined.push(format!("{}{tail}", &head[start..]));
            out.push_str(head);
            out.push('-');
            // The next line follows with no break, so the two parts stay one token pair.
        } else {
            out.push_str(line);
            if lines.peek().is_some() {
                out.push('\n');
            }
        }
    }
    joined.sort();
    joined.dedup();
    (out, joined)
}

/// Cuts `text` to at most `limit` bytes on a character boundary.
pub(crate) fn cut(text: &mut String, limit: usize) {
    if text.len() > limit {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
}

/// Whether the file at `path` mentions the name `/Encrypt`: every encrypted PDF does so in its
/// trailer, which is never itself encrypted or compressed. A file that only quotes the name is
/// taken for encrypted too.
async fn mentions_encryption(path: &Path) -> std::io::Result<bool> {
    use tokio::io::AsyncReadExt as _;

    // `/`, then seven letters that may each be written `#xx`.
    const LONGEST: usize = 1 + 7 * 3;
    let mut file = tokio::fs::File::open(path).await?;
    let mut carry: Vec<u8> = Vec::new();
    let mut buffer = vec![0_u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).await?;
        if read == 0 {
            return Ok(false);
        }
        carry.extend_from_slice(&buffer[..read]);
        if (0..carry.len()).any(|at| names_encrypt(&carry[at..])) {
            return Ok(true);
        }
        let keep = carry.len().min(LONGEST - 1);
        carry.drain(..carry.len() - keep);
    }
}

/// Whether `bytes` start with the PDF name `/Encrypt`, however its letters are spelled.
fn names_encrypt(bytes: &[u8]) -> bool {
    let Some(mut rest) = bytes.strip_prefix(b"/") else {
        return false;
    };
    for &letter in b"Encrypt" {
        rest = match rest {
            [b'#', high, low, tail @ ..] if unescaped(*high, *low) == Some(letter) => tail,
            [byte, tail @ ..] if *byte == letter => tail,
            _ => return false,
        };
    }
    true
}

fn unescaped(high: u8, low: u8) -> Option<u8> {
    let digit = |byte: u8| char::from(byte).to_digit(16);
    u8::try_from(digit(high)? * 16 + digit(low)?).ok()
}

/// What the status of one file turned out to be.
enum Outcome {
    /// Stored: its status and the number of new words (no text for any status but `text`).
    Done(Status),
    /// The file has no live holder any more or cannot be read now; nothing is stored.
    Skipped,
    /// Stop the run: no sandbox can run.
    Pause,
    /// The file could not be read from storage; it waits for another try.
    Later,
    /// Scratch or the launcher refused: stop the run, unless the same content did it before.
    Busy,
    /// Stop the run: the job was cancelled.
    Cancelled,
}

/// Reads up to `budget.files` PDFs and office documents that have no words yet, and removes words nobody holds.
///
/// # Errors
///
/// The database refuses.
pub async fn run(
    ctx: &ModuleCtx,
    scope: &TxScope,
    extract: &dyn Extract,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    counts: &Counts,
    budget: Budget,
) -> Result<Report, Problem> {
    let mut report = Report::default();
    let mut tx = ctx.begin(scope).await?;
    report.swept = content_text::sweep(&mut tx, SWEEP_ROWS).await?;
    let versions = Versions {
        pdf: extract.has(Kind::Pdf).then_some(budget.version),
        office: extract.has(Kind::Office).then_some(budget.office),
    };
    let pending = content_text::pending_at(&mut tx, budget.files + 1, versions).await?;
    tx.commit().await?;
    let limit = usize::try_from(budget.files).unwrap_or(usize::MAX);
    report.more = pending.len() > limit;
    let started = Instant::now();
    for (index, file) in pending.into_iter().take(limit).enumerate() {
        if index > 0 && started.elapsed() >= budget.time {
            report.more = true;
            break;
        }
        let outcome = read_one(ctx, scope, extract, cancelled, &file, &budget).await?;
        if !matches!(outcome, Outcome::Busy) {
            forget_busy(&file.blob_hash);
        }
        let status = match outcome {
            Outcome::Done(status) => status,
            Outcome::Later => Status::Later,
            Outcome::Skipped => continue,
            // The third pause in a row on the same content is probably its own doing (it
            // fills scratch by itself): it goes behind the others and the run goes on.
            Outcome::Busy if note_busy(&file.blob_hash) => {
                defer(ctx, scope, &file, &budget).await?;
                Status::Later
            }
            Outcome::Pause | Outcome::Busy => {
                report.paused = true;
                report.more = true;
                break;
            }
            Outcome::Cancelled => {
                report.more = true;
                break;
            }
        };
        counts
            .get_or_create(&vec![("status".to_owned(), status.as_str().to_owned())])
            .inc();
        report.finished.push(status);
    }
    Ok(report)
}

async fn read_one(
    ctx: &ModuleCtx,
    scope: &TxScope,
    extract: &dyn Extract,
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
    let (kind, status, text) = match read_text(ctx, scope, extract, cancelled, holder, file).await?
    {
        Read::Words(kind, status, text) => (kind, status, text),
        Read::Later => {
            defer(ctx, scope, file, budget).await?;
            return Ok(Outcome::Later);
        }
        Read::Pause => return Ok(Outcome::Pause),
        Read::Busy => return Ok(Outcome::Busy),
        Read::Cancelled => return Ok(Outcome::Cancelled),
    };
    let version = match kind {
        Kind::Pdf => budget.version,
        Kind::Office => budget.office,
    };
    // A file whose words cannot be stored (the database refuses them) is stored as failed, so
    // that the next run starts with another file and never with this one again.
    let status = if store_words(ctx, scope, file, status, &text, version)
        .await
        .is_ok()
    {
        status
    } else {
        store_words(ctx, scope, file, Status::Failed, "", version).await?;
        Status::Failed
    };
    Ok(Outcome::Done(status))
}

/// Has `file` read again after the budget's retry time, behind every file never tried, and
/// keeps the words an older row holds.
async fn defer(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file: &Pending,
    budget: &Budget,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    content_text::defer(&mut tx, &file.blob_hash, budget.version, budget.retry).await?;
    tx.commit().await?;
    Ok(())
}

/// How many pauses in a row each content caused, in this process.
static BUSY_STREAKS: Mutex<BTreeMap<Vec<u8>, u32>> = Mutex::new(BTreeMap::new());

/// Counts a pause on `hash`; true when it is the [`BUSY_LIMIT`]th in a row, and starts over.
pub(crate) fn note_busy(hash: &[u8]) -> bool {
    let mut streaks = BUSY_STREAKS.lock().unwrap_or_else(PoisonError::into_inner);
    let count = streaks.entry(hash.to_vec()).or_insert(0);
    *count += 1;
    if *count >= BUSY_LIMIT {
        streaks.remove(hash);
        return true;
    }
    false
}

/// Forgets the pauses on `hash`: something else happened to it.
pub(crate) fn forget_busy(hash: &[u8]) {
    BUSY_STREAKS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(hash);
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
    let had_text = content_text::has_text(&mut tx, &file.blob_hash).await?;
    content_text::store_at(&mut tx, &file.blob_hash, status, text, version).await?;
    if status == Status::Text || had_text {
        let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
        for (id, node_version) in content_text::holders(&mut tx, &file.blob_hash).await? {
            let id = GlobalId::from_parts("files", "file", id)
                .map_err(|error| Problem::internal(&error))?;
            let request = crate::search::words_index_request(&id, node_version)
                .map_err(|error| Problem::internal(&error))?;
            jobs.enqueue(&mut tx, request)
                .await
                .map_err(|error| Problem::internal(&error))?;
        }
    }
    tx.commit().await?;
    Ok(())
}

enum Read {
    /// Which reader the file was for, how reading it ended and its words.
    Words(Kind, Status, String),
    /// The storage could not give the file.
    Later,
    /// No sandbox can run.
    Pause,
    /// Scratch or the launcher refused.
    Busy,
    Cancelled,
}

/// Copies the file to scratch, checks what it is and extracts its words.
async fn read_text(
    ctx: &ModuleCtx,
    scope: &TxScope,
    extract: &dyn Extract,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    holder: Uuid,
    file: &Pending,
) -> Result<Read, Problem> {
    let hash: [u8; 32] = file
        .blob_hash
        .as_slice()
        .try_into()
        .map_err(|_| Problem::internal(&InvalidHash))?;
    let id =
        GlobalId::from_parts("files", "file", holder).map_err(|error| Problem::internal(&error))?;
    let blob = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .read(scope, &id, &BlobHash::from_bytes(hash), ByteRange::Full)
        .await;
    let Ok(blob) = blob else {
        return Ok(Read::Later);
    };
    let scratch = ctx.scratch().map_err(|error| Problem::internal(&error))?;
    let directory = format!("files-pdf-text-{}", Uuid::now_v7());
    let source = format!("{directory}/source");
    let output = format!("{directory}/output");
    let copied = copy(scratch, &source, &output, blob.body, file.office).await;
    let result = extract_copied(copied, file.office, extract, cancelled).await;
    let _ = scratch.remove(&directory).await;
    Ok(result)
}

#[derive(Debug, thiserror::Error)]
#[error("a stored blob hash must be 32 bytes")]
pub(crate) struct InvalidHash;

/// What copying one stored file to scratch gave.
pub(crate) enum Copied {
    /// The copy and the private directory its programs write to, both absolute.
    Ready(Kind, PathBuf, PathBuf),
    /// The content does not start like a file with a reader: an age-encrypted file that merely
    /// carries a `.pdf` name lands here.
    NotPdf,
    /// The file is encrypted, with or without a password to open it: no program is given it.
    Encrypted(Kind),
    /// Larger than its reader takes.
    TooBig(Kind),
    /// The storage could not give the file.
    Later,
    /// Scratch is short.
    Busy,
}

/// Copies the PDF in `body` to `source` in scratch and makes the work directory `output`.
pub(crate) async fn copy_pdf(
    scratch: &dyn stube_sdk::scratch::Scratch,
    source: &str,
    output: &str,
    body: stube_sdk::ByteStream,
) -> Copied {
    copy(scratch, source, output, body, false).await
}

/// [`copy_pdf`], also for an office document when `office` says that the file is one by its type
/// or name.
async fn copy(
    scratch: &dyn stube_sdk::scratch::Scratch,
    source: &str,
    output: &str,
    mut body: stube_sdk::ByteStream,
    office: bool,
) -> Copied {
    const MAGIC: &[u8] = b"%PDF-";
    const ZIP: &[u8] = b"PK\x03\x04";
    // Office programs put a document with a password into a container of this older format.
    const LOCKED: &[u8] = b"\xd0\xcf\x11\xe0";
    let mut head: Vec<u8> = Vec::new();
    while head.len() < MAGIC.len() {
        match body.next().await {
            Some(Ok(chunk)) => head.extend_from_slice(&chunk),
            Some(Err(_)) => return Copied::Later,
            None => break,
        }
    }
    let (kind, limit) = if head.starts_with(MAGIC) {
        (Kind::Pdf, MAX_PDF_BYTES)
    } else if office && head.starts_with(ZIP) {
        (Kind::Office, MAX_OFFICE_BYTES)
    } else if office && head.starts_with(LOCKED) {
        return Copied::Encrypted(Kind::Office);
    } else {
        return Copied::NotPdf;
    };
    if stube_sdk::scratch::validate_rel_path(source).is_err()
        || scratch.usage().used >= scratch.usage().quota
    {
        return Copied::Busy;
    }
    let Ok(mut file) = scratch.create(source).await else {
        return Copied::Busy;
    };
    let mut written = 0_u64;
    let mut chunk = Some(bytes::Bytes::from(head));
    loop {
        let Some(part) = chunk.take() else { break };
        written = written.saturating_add(u64::try_from(part.len()).unwrap_or(u64::MAX));
        if !i64::try_from(written).is_ok_and(|written| written <= limit) {
            return Copied::TooBig(kind);
        }
        if file.write_all(&part).await.is_err() {
            return Copied::Busy;
        }
        match body.next().await {
            Some(Ok(next)) => chunk = Some(next),
            Some(Err(_)) => return Copied::Later,
            None => break,
        }
    }
    if file.flush().await.is_err() {
        return Copied::Busy;
    }
    drop(file);
    if kind == Kind::Pdf {
        match mentions_encryption(&scratch.dir().join(source)).await {
            Ok(false) => {}
            Ok(true) => return Copied::Encrypted(kind),
            Err(_) => return Copied::Busy,
        }
    }
    let work = scratch.dir().join(output);
    if tokio::fs::create_dir_all(&work).await.is_err() {
        return Copied::Busy;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        if tokio::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o700))
            .await
            .is_err()
        {
            return Copied::Busy;
        }
    }
    match (
        scratch.dir().join(source).canonicalize(),
        work.canonicalize(),
    ) {
        (Ok(input), Ok(work)) => Copied::Ready(kind, input, work),
        _ => Copied::Busy,
    }
}

async fn extract_copied(
    copied: Copied,
    office: bool,
    extract: &dyn Extract,
    cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
) -> Read {
    let (kind, input, work) = match copied {
        Copied::Ready(kind, input, work) => (kind, input, work),
        // Never given to a reader and never logged.
        Copied::NotPdf => {
            // A document that turns out to be none is not looked at again as one.
            let looked = if office { Kind::Office } else { Kind::Pdf };
            return Read::Words(looked, Status::NotPdf, String::new());
        }
        Copied::Encrypted(kind) => return Read::Words(kind, Status::Protected, String::new()),
        Copied::TooBig(kind) => return Read::Words(kind, Status::TooBig, String::new()),
        Copied::Later => return Read::Later,
        Copied::Busy => return Read::Busy,
    };
    if !extract.has(kind) {
        return Read::Later;
    }
    let (status, words) = match extract.extract(kind, &input, &work, cancelled()).await {
        Raw::Output(bytes) => {
            let text = match kind {
                Kind::Pdf => Some(String::from_utf8_lossy(&bytes).into_owned()),
                Kind::Office => document_text::words(&bytes),
            };
            match text.map(|text| clean(&text)) {
                Some(words) if words.is_empty() => (Status::NoText, words),
                Some(words) => (Status::Text, words),
                None => (Status::Failed, String::new()),
            }
        }
        // The PDF forbids reading its text. The other reader says no more than that it has none.
        Raw::Exited(3) if kind == Kind::Pdf => (Status::Protected, String::new()),
        Raw::Exited(_) | Raw::Failed => (Status::Failed, String::new()),
        Raw::TooBig => (Status::TooBig, String::new()),
        Raw::Pause => return Read::Pause,
        Raw::Busy => return Read::Busy,
        Raw::Cancelled => return Read::Cancelled,
    };
    Read::Words(kind, status, words)
}

/// At most one extraction runs at a time on this server, whatever the household.
static GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);

/// Until when the job rests, after scratch or disk pressure or a missing sandbox.
static PAUSED_UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// Whether the job is resting.
fn paused() -> bool {
    PAUSED_UNTIL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some_and(|until| Instant::now() < until)
}

fn pause() {
    *PAUSED_UNTIL.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now() + PAUSE);
}

/// Whether a missing reader was already reported.
static UNAVAILABLE_REPORTED: AtomicBool = AtomicBool::new(false);

/// Adds the job and its schedule: every minute per household, where a run with nothing to
/// read is two short queries over the household's files and stored texts.
pub(crate) fn contribute(contributions: &mut Contributions, slot: &Slot, counts: &Counts) {
    contributions.add(job_kind(slot, counts));
    contributions.add(RecurringJob::new(JOB, JOB, "*/1 * * * *").per_household());
}

/// The job kind, bound to the module context slot and the counter.
fn job_kind(slot: &Slot, counts: &Counts) -> JobKind {
    let slot = Arc::clone(slot);
    let counts = counts.clone();
    JobKind::new(
        JOB,
        typed_handler(move |job, _: Empty| job_run(Arc::clone(&slot), job, counts.clone())),
    )
    .queue(QUEUE)
    .priority(-1)
    .lease(Duration::from_secs(150))
}

/// The job takes no parameters: it works on its household's files.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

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
    if paused() {
        return JobOutcome::Done;
    }
    let extract = ctx
        .config::<FilesConfig>()
        .ok()
        .and_then(|config| SandboxExtract::from_config(&config));
    let has = |kind| extract.as_ref().is_some_and(|extract| extract.has(kind));
    let (pdf, office) = (has(Kind::Pdf), has(Kind::Office));
    if (!pdf || !office) && !UNAVAILABLE_REPORTED.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            pdf,
            office,
            "document text search is off for some files: the sandbox launcher, pdftotext or stube-document-text was not found; they stay found by name"
        );
    }
    let Some(extract) = extract else {
        return JobOutcome::Done;
    };
    // One extraction at a time on the server; a run that finds the gate taken leaves its
    // files to the next run instead of waiting.
    let Ok(_permit) = GATE.try_acquire() else {
        return JobOutcome::Done;
    };
    let cancelled = || job.cancelled();
    match run(ctx, &scope, &extract, &cancelled, &counts, Budget::RUN).await {
        Ok(report) => {
            if report.paused {
                pause();
                tracing::warn!(
                    "document text search is paused for 15 minutes: scratch space or sandbox unavailable"
                );
            } else {
                tracing::debug!(
                    files = report.finished.len(),
                    more = report.more,
                    "document text run"
                );
            }
            JobOutcome::Done
        }
        Err(problem) => {
            tracing::warn!(problem = ?problem, "document text run failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("pdf-text-failed"),
            }
        }
    }
}

pub(crate) fn error_code(name: &'static str) -> ErrorCode {
    ErrorCode::new(name).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nul_and_control_characters_are_gone_and_white_space_is_collapsed() {
        let text = clean("Zaun\0pfosten\u{1}  im\t\tGarten\r\n\u{7f}\u{85}Hecke\u{c}");
        assert_eq!(text, "Zaunpfosten im Garten Hecke");
        assert!(!text.contains('\0'));
    }

    #[test]
    fn a_word_split_at_a_line_end_is_found_whole_and_by_its_parts() {
        let text = clean("Die Nebenkosten-\nabrechnung kommt im Mai.");
        assert!(text.contains("Nebenkosten-abrechnung kommt"), "{text}");
        assert!(text.ends_with("Nebenkostenabrechnung"), "{text}");
    }

    #[test]
    fn only_a_lower_case_continuation_is_joined() {
        let text = clean("Die E-\nMail kommt. Ein Satz-\nEnde");
        assert!(
            !text.contains("EMail") && !text.contains("SatzEnde"),
            "{text}"
        );
        assert!(text.contains("E- Mail"), "{text}");
    }

    #[test]
    fn the_text_is_cut_at_256_kib_on_a_character_boundary() {
        let text = clean(&"ä".repeat(200_000));
        assert!(text.len() <= MAX_TEXT_BYTES);
        assert!(text.is_char_boundary(text.len()));
        assert!(text.len() > MAX_TEXT_BYTES - 2);
    }

    #[test]
    fn a_text_of_only_white_space_is_empty() {
        assert_eq!(clean(" \n\t\u{c}\u{0} "), "");
    }

    #[test]
    fn joined_words_do_not_push_the_text_past_the_limit() {
        let filler = "wort ".repeat(MAX_TEXT_BYTES / 5);
        let text = clean(&format!("{filler}Neben-\nkosten"));
        assert!(text.len() <= MAX_TEXT_BYTES, "{}", text.len());
    }

    #[tokio::test]
    async fn the_encrypt_marker_is_found_across_a_read_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pdf");
        let mut bytes = vec![b'x'; 64 * 1024 - 3];
        bytes.extend_from_slice(b"/Encrypt 12 0 R");
        std::fs::write(&path, &bytes).unwrap();
        assert!(mentions_encryption(&path).await.unwrap());
        std::fs::write(&path, b"%PDF-1.4 plain /Encryp").unwrap();
        assert!(!mentions_encryption(&path).await.unwrap());
        let mut bytes = vec![b'x'; 64 * 1024 - 15];
        bytes.extend_from_slice(b"/#45#6e#63#72#79#70#74 12 0 R");
        std::fs::write(&path, &bytes).unwrap();
        assert!(mentions_encryption(&path).await.unwrap());
    }
}
