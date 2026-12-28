//! Reading the printed words of one page of a scanned PDF (files-search-scans): `pdftoppm`
//! renders the page to a grey bitmap and `tesseract` reads that bitmap, each in the sandbox
//! launcher with its own limits. Tesseract never opens the PDF.
//!
//! Both runs are quiet: no text and no message of the programs reaches a log.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use stube_sandbox::{Failure, Limits, Request};
use stube_sdk::BoxFuture;
use tokio::io::AsyncReadExt as _;

use crate::config::FilesConfig;

/// The time one page may take to render, as wall and CPU time.
const RENDER_TIME: Duration = Duration::from_secs(20);
/// The time reading one rendered page may take, as wall and CPU time.
const READ_TIME: Duration = Duration::from_secs(60);
/// The address space each program may use.
const PAGE_MEMORY: u64 = 512 * 1024 * 1024;
/// The longest side of the bitmap: A4 at 300 dpi, whatever page size the file claims.
const LONGEST_SIDE: &str = "3508";
/// The most bytes the bitmap may have: a square page of that side, with its header.
const BITMAP_BYTES: u64 = 16 * 1024 * 1024;
/// The most bytes of text one page may give.
const PAGE_TEXT_BYTES: u64 = 1024 * 1024;
/// How `pdftoppm` ends when the document has no such page.
const PAST_THE_END: i32 = 99;

/// What reading one page gave.
#[derive(Debug, PartialEq, Eq)]
pub enum Page {
    /// The words Tesseract wrote, not yet cleaned.
    Text(Vec<u8>),
    /// The document has no such page.
    End,
    /// A program hit a limit or failed on this page.
    Skipped,
    /// Nothing can be run now: no sandbox can start.
    Pause,
    /// Scratch is short or the launcher did not start.
    Busy,
    /// The job was cancelled.
    Cancelled,
}

/// Reads one page of a scanned PDF.
pub trait ReadPage: Send + Sync + fmt::Debug {
    /// Reads page `page`, counted from 1, of the PDF at the absolute path `input`; `work` is
    /// the one directory the programs may write to.
    fn read<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Page>;

    /// Whether the PDF has page `page`, without reading it. `Err` says why it cannot tell and
    /// the run has to stop: [`Page::Pause`], [`Page::Busy`] or [`Page::Cancelled`].
    fn has_page<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Result<bool, Page>>;
}

/// `pdftoppm` and `tesseract`, run through the sandbox launcher.
#[derive(Debug)]
pub struct SandboxReader {
    runner: PathBuf,
    pdftoppm: PathBuf,
    tesseract: PathBuf,
    allow_weak_sandbox: bool,
}

impl SandboxReader {
    /// The reader the configuration and the host provide, or `None` when the launcher,
    /// `pdftoppm` or `tesseract` cannot be found; scans then stay found by their names.
    #[must_use]
    pub fn from_config(config: &FilesConfig) -> Option<Self> {
        let program = |configured: Option<&Path>, name: &str| {
            match configured {
                Some(path) => path.canonicalize().ok(),
                None => ["/usr/bin", "/usr/local/bin", "/opt/homebrew/bin"]
                    .into_iter()
                    .map(|dir| Path::new(dir).join(name))
                    .find(|path| stube_sandbox::executable_file(path)),
            }
            .filter(|path| stube_sandbox::executable_file(path))
        };
        Some(Self {
            runner: stube_sandbox::resolve_runner(config.sandbox_runner_path.as_deref())?,
            pdftoppm: program(config.pdftoppm_path.as_deref(), "pdftoppm")?,
            tesseract: program(config.tesseract_path.as_deref(), "tesseract")?,
            allow_weak_sandbox: config.allow_weak_sandbox,
        })
    }

    async fn run(
        &self,
        time: Duration,
        output_bytes: u64,
        cancelled: BoxFuture<'static, ()>,
        request: Request<'_>,
    ) -> Result<Vec<u8>, Failure> {
        let limits = Limits {
            timeout: time,
            memory_bytes: PAGE_MEMORY,
            output_bytes,
            allow_weak_sandbox: self.allow_weak_sandbox,
        };
        stube_sandbox::run(&self.runner, limits, cancelled, request).await
    }

    /// Renders page `page` to `work/page.pgm`.
    async fn render(
        &self,
        input: &Path,
        work: &Path,
        page: u32,
        cancelled: BoxFuture<'static, ()>,
    ) -> Result<Vec<u8>, Failure> {
        // The bitmap of the page before must never be read as this one.
        let _ = tokio::fs::remove_file(work.join("page.pgm")).await;
        let number = page.to_string();
        let mut arguments = [
            "-q",
            "-gray",
            "-scale-to",
            LONGEST_SIDE,
            "-f",
            &number,
            "-l",
            &number,
            "-singlefile",
        ]
        .map(str::to_owned)
        .to_vec();
        arguments.push(input.to_string_lossy().into_owned());
        arguments.push(work.join("page").to_string_lossy().into_owned());
        self.run(
            RENDER_TIME,
            BITMAP_BYTES,
            cancelled,
            quiet(&self.pdftoppm, "page-image", input, work, arguments),
        )
        .await
    }

    async fn render_and_read(
        &self,
        input: &Path,
        work: &Path,
        page: u32,
        cancelled: &(dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> Page {
        let bitmap = work.join("page.pgm");
        let text_dir = work.join("text");
        if tokio::fs::create_dir_all(&text_dir).await.is_err() {
            return Page::Busy;
        }
        match self.render(input, work, page, cancelled()).await {
            Ok(_) => {}
            Err(Failure::Exited(PAST_THE_END)) => return Page::End,
            Err(failure) => return failed(&failure),
        }
        if !is_bitmap(&bitmap).await {
            return Page::Skipped;
        }
        let mut arguments = vec![bitmap.to_string_lossy().into_owned()];
        arguments.extend(["stdout", "-l", "deu", "--psm", "1", "--dpi", "300"].map(str::to_owned));
        let read = self
            .run(
                READ_TIME,
                PAGE_TEXT_BYTES,
                cancelled(),
                quiet(&self.tesseract, "page-text", &bitmap, &text_dir, arguments),
            )
            .await;
        match read {
            Ok(text) => Page::Text(text),
            Err(failure) => failed(&failure),
        }
    }
}

impl ReadPage for SandboxReader {
    fn read<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Page> {
        Box::pin(self.render_and_read(input, work, page, cancelled))
    }

    fn has_page<'a>(
        &'a self,
        input: &'a Path,
        work: &'a Path,
        page: u32,
        cancelled: &'a (dyn Fn() -> BoxFuture<'static, ()> + Sync),
    ) -> BoxFuture<'a, Result<bool, Page>> {
        Box::pin(async move {
            match self.render(input, work, page, cancelled()).await {
                Ok(_) => Ok(true),
                Err(Failure::Exited(PAST_THE_END)) => Ok(false),
                Err(failure) => match failed(&failure) {
                    // The page is there and cannot be rendered.
                    Page::Skipped => Ok(true),
                    stop => Err(stop),
                },
            }
        })
    }
}

/// A launcher request of which no message of the program is logged.
fn quiet<'a>(
    executable: &'a Path,
    stage: &'static str,
    input: &'a Path,
    output_dir: &'a Path,
    arguments: Vec<String>,
) -> Request<'a> {
    Request {
        executable,
        stage,
        input,
        output_dir,
        arguments,
        thumbhash_image: None,
        thumbhash_output: None,
        quiet: true,
    }
}

/// What a failed run means for the page.
fn failed(failure: &Failure) -> Page {
    match failure {
        Failure::Permanent("sandbox-unavailable") => Page::Pause,
        Failure::Retry("cancelled") => Page::Cancelled,
        // Scratch pressure, or a launcher that did not start.
        Failure::Scratch { .. } | Failure::Retry(_) => Page::Busy,
        Failure::Exited(_) | Failure::Permanent(_) => Page::Skipped,
    }
}

/// Whether `path` holds a binary grey bitmap, the only thing Tesseract is given.
async fn is_bitmap(path: &Path) -> bool {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return false;
    };
    let mut head = [0; 3];
    file.read_exact(&mut head).await.is_ok() && head == *b"P5\n"
}
