//! The client of the restricted launcher (`stube-photos-sandbox`) that runs a decoder over an
//! untrusted file: one request in, bounded output out. The launcher confines the decoder
//! (Landlock, seccomp, resource limits, a killed process group on timeout) and refuses to run
//! when the kernel cannot enforce that, unless a developer allows the weak mode.
//!
//! Modules use this crate to start a decoder; none of them parses an untrusted file in its
//! own process.

pub mod output;

use std::collections::VecDeque;
use std::future::Future;
#[cfg(test)]
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdout};

const STDERR_CAPTURE_LIMIT: usize = 4 * 1024;

/// Why a run produced no output. The codes are stable job error codes.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// Worth trying again later.
    Retry(&'static str),
    /// The same request would fail again.
    Permanent(&'static str),
    /// The decoder exited with this nonzero code and was not killed by a signal; the caller
    /// knows its decoder's codes.
    Exited(i32),
    /// A path the caller handed over could not be resolved: a scratch problem of `stage`.
    Scratch {
        /// The step that failed.
        stage: &'static str,
        /// What the operating system said.
        kind: std::io::ErrorKind,
    },
}

/// What one run may use.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The wall-clock time after which the process group is killed; also the CPU limit.
    pub timeout: Duration,
    /// The address-space limit of the decoder.
    pub memory_bytes: u64,
    /// The most bytes the decoder may write to its output.
    pub output_bytes: u64,
    /// Run without OS confinement when the kernel cannot enforce it (development only).
    pub allow_weak_sandbox: bool,
}

/// One decoder run.
#[derive(Debug)]
pub struct Request<'a> {
    /// The decoder program.
    pub executable: &'a Path,
    /// The launcher's name for the kind of work.
    pub stage: &'static str,
    /// The untrusted file, read-only for the decoder.
    pub input: &'a Path,
    /// The one directory the decoder may write to.
    pub output_dir: &'a Path,
    /// The decoder's arguments.
    pub arguments: Vec<String>,
    /// A file in `output_dir` the launcher turns into a thumbhash, with its output name.
    pub thumbhash_image: Option<&'a str>,
    /// See `thumbhash_image`.
    pub thumbhash_output: Option<&'a str>,
    /// The file is private: no message of the decoder reaches the log, only the stage and the
    /// exit code.
    pub quiet: bool,
}

#[cfg(unix)]
struct ProcessGroupGuard(Option<i32>);

#[cfg(unix)]
impl ProcessGroupGuard {
    fn terminate(&self) {
        if let Some(group) = self.0 {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(group),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
}

#[cfg(unix)]
impl Drop for ProcessGroupGuard {
    fn drop(&mut self) {
        self.terminate();
    }
}

struct CapturedOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stdout_truncated: bool,
    stderr: Vec<u8>,
    stderr_truncated: bool,
}

#[derive(Debug, Serialize)]
struct Wire<'a> {
    executable: &'a Path,
    stage: &'a str,
    arguments: Vec<String>,
    input: &'a Path,
    output_dir: &'a Path,
    thumbhash_image: Option<&'a str>,
    thumbhash_output: Option<&'a str>,
    memory_bytes: u64,
    cpu_seconds: u64,
    output_bytes: u64,
    allow_weak_sandbox: bool,
}

/// Runs `request` through the launcher at `runner` and returns what the decoder wrote to its
/// standard output, at most `limits.output_bytes`. `cancelled` ends the run early.
///
/// # Errors
///
/// A [`Failure`]: the launcher or the kernel cannot confine the decoder, the run timed out,
/// was cancelled or produced too much, or the decoder failed.
pub async fn run(
    runner: &Path,
    limits: Limits,
    cancelled: impl Future<Output = ()>,
    request: Request<'_>,
) -> Result<Vec<u8>, Failure> {
    let Request {
        executable,
        stage,
        input,
        output_dir,
        arguments,
        thumbhash_image,
        thumbhash_output,
        quiet,
    } = request;
    let executable = executable
        .canonicalize()
        .map_err(|_| Failure::Permanent("sandbox-unavailable"))?;
    let input = input.canonicalize().map_err(|error| Failure::Scratch {
        stage: "input-canonicalize",
        kind: error.kind(),
    })?;
    let output_dir = output_dir
        .canonicalize()
        .map_err(|error| Failure::Scratch {
            stage: "output-canonicalize",
            kind: error.kind(),
        })?;
    let wire = Wire {
        executable: &executable,
        stage,
        arguments,
        input: &input,
        output_dir: &output_dir,
        thumbhash_image,
        thumbhash_output,
        memory_bytes: limits.memory_bytes,
        cpu_seconds: limits.timeout.as_secs().max(1),
        output_bytes: limits.output_bytes,
        allow_weak_sandbox: limits.allow_weak_sandbox,
    };
    let encoded =
        serde_json::to_string(&wire).map_err(|_| Failure::Permanent("sandbox-unavailable"))?;
    let sanitized_path = tool_path(&executable);
    let output = Box::pin(execute(
        runner,
        limits,
        cancelled,
        encoded,
        sanitized_path,
        &output_dir,
        stage,
    ))
    .await?;
    finish_output(stage, limits.output_bytes, quiet, output)
}

async fn execute(
    runner: &Path,
    limits: Limits,
    cancelled: impl Future<Output = ()>,
    encoded_request: String,
    sanitized_path: String,
    output_dir: &Path,
    stage: &'static str,
) -> Result<CapturedOutput, Failure> {
    let mut command = tokio::process::Command::new(runner);
    command
        .arg(encoded_request)
        .env_clear()
        .env("PATH", sanitized_path)
        .env("LANG", "C.UTF-8")
        .env("TMPDIR", output_dir)
        .env("VIPS_BLOCK_UNTRUSTED", "1")
        .current_dir(output_dir)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let child = command
        .spawn()
        .map_err(|_| Failure::Permanent("sandbox-unavailable"))?;
    let mut child = child;
    #[cfg(unix)]
    let process_group = ProcessGroupGuard(child.id().and_then(|id| i32::try_from(id).ok()));
    let stdout = child
        .stdout
        .take()
        .ok_or(Failure::Permanent("sandbox-unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or(Failure::Permanent("sandbox-unavailable"))?;
    let limit = usize::try_from(limits.output_bytes).unwrap_or(usize::MAX);
    tokio::select! {
        result = wait_with_bounded_output(&mut child, stdout, stderr, limit) => {
            result.map_err(|_| Failure::Retry("decoder-unavailable"))
        }
        () = cancelled => {
            #[cfg(unix)]
            process_group.terminate();
            let _ = child.wait().await;
            Err(Failure::Retry("cancelled"))
        }
        () = tokio::time::sleep(limits.timeout) => {
            #[cfg(unix)]
            process_group.terminate();
            let _ = child.wait().await;
            tracing::warn!(stage, termination = "timeout", "sandbox decoder timed out");
            #[cfg(test)]
            {
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(
                    stderr,
                    "photos sandbox decoder failure: stage={stage} termination=timeout"
                );
                let _ = stderr.flush();
            }
            Err(Failure::Permanent("timeout"))
        }
    }
}

fn finish_output(
    stage: &'static str,
    output_limit: u64,
    quiet: bool,
    output: CapturedOutput,
) -> Result<Vec<u8>, Failure> {
    if output.stdout_truncated || output.status.code() == Some(124) {
        tracing::warn!(
            stage,
            limit = output_limit,
            "sandbox decoder output exceeded limit"
        );
        return Err(Failure::Permanent("decoder-output-limit"));
    }
    if output.status.code() == Some(123) {
        return Err(Failure::Retry("scratch-pressure"));
    }
    if output.status.success() {
        Ok(output.stdout)
    } else if output.status.code() == Some(125)
        && !output
            .stderr
            .starts_with(b"photos sandbox decoder failure:")
    {
        Err(Failure::Permanent("sandbox-unavailable"))
    } else {
        let exit_code = output.status.code();
        #[cfg(unix)]
        let signal = {
            use std::os::unix::process::ExitStatusExt as _;
            output.status.signal()
        };
        #[cfg(not(unix))]
        let signal: Option<i32> = None;
        let diagnostic = sanitize_helper_stderr(&output.stderr, output.stderr_truncated);
        if quiet {
            tracing::warn!(stage, ?exit_code, ?signal, "sandbox decoder failed");
        } else {
            tracing::warn!(stage, ?exit_code, ?signal, diagnostic = %diagnostic, "sandbox decoder failed");
        }
        #[cfg(test)]
        if !quiet {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(
                stderr,
                "photos sandbox failure: stage={stage} exit_code={exit_code:?} signal={signal:?} stderr={diagnostic}"
            );
            let _ = stderr.flush();
        }
        if diagnostic.contains("No space left on device")
            || diagnostic.contains("Disk quota exceeded")
            || diagnostic.contains("ENOSPC")
            || diagnostic.contains("EDQUOT")
        {
            Err(Failure::Retry("scratch-pressure"))
        } else if signal.is_some() {
            Err(Failure::Permanent("sandbox-helper-signaled"))
        } else {
            Err(exit_code.map_or(Failure::Permanent("decode-failed"), Failure::Exited))
        }
    }
}

async fn wait_with_bounded_output(
    child: &mut Child,
    stdout: ChildStdout,
    stderr: ChildStderr,
    output_limit: usize,
) -> std::io::Result<CapturedOutput> {
    let (status, (stdout, stdout_truncated), (stderr, stderr_truncated)) = tokio::try_join!(
        child.wait(),
        read_bounded(stdout, output_limit),
        read_bounded_tail(stderr, STDERR_CAPTURE_LIMIT),
    )?;
    Ok(CapturedOutput {
        status,
        stdout,
        stdout_truncated,
        stderr,
        stderr_truncated,
    })
}

async fn read_bounded<R>(mut reader: R, limit: usize) -> std::io::Result<(Vec<u8>, bool)>
where
    R: AsyncRead + Unpin,
{
    let mut output = Vec::with_capacity(limit.min(8192));
    let mut buffer = [0; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        let remaining = limit.saturating_sub(output.len());
        let retained = read.min(remaining);
        output.extend_from_slice(&buffer[..retained]);
        truncated |= retained < read;
    }
    Ok((output, truncated))
}

async fn read_bounded_tail<R>(mut reader: R, limit: usize) -> std::io::Result<(Vec<u8>, bool)>
where
    R: AsyncRead + Unpin,
{
    let mut output = VecDeque::with_capacity(limit);
    let mut buffer = [0; 8192];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer).await?;
        if read == 0 {
            break;
        }
        if limit == 0 {
            truncated = true;
            continue;
        }
        truncated |= read > limit.saturating_sub(output.len());
        for byte in &buffer[..read] {
            if output.len() == limit {
                output.pop_front();
            }
            output.push_back(*byte);
        }
    }
    Ok((output.into_iter().collect(), truncated))
}

fn sanitize_helper_stderr(stderr: &[u8], truncated: bool) -> String {
    let sanitized = String::from_utf8_lossy(stderr)
        .split_whitespace()
        .map(|part| if part.contains('/') { "[path]" } else { part })
        .collect::<Vec<_>>()
        .join(" ");
    let mut diagnostic = tail_chars(&sanitized, 400);
    if truncated {
        diagnostic.push_str(" [truncated]");
    }
    diagnostic
}

fn tail_chars(text: &str, limit: usize) -> String {
    text.chars()
        .rev()
        .take(limit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

fn tool_path(executable: &Path) -> String {
    let mut paths = Vec::new();
    if let Some(parent) = executable.parent() {
        paths.push(parent.to_path_buf());
        if parent.file_name().is_some_and(|name| name == "bin")
            && let Some(prefix) = parent.parent()
        {
            paths.push(prefix.join("bin"));
        }
    }
    paths.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    std::env::join_paths(paths).map_or_else(
        |_| "/usr/bin:/bin".to_owned(),
        |value| value.to_string_lossy().into_owned(),
    )
}

/// Finds the launcher: `configured`, else `STUBE_PHOTOS_SANDBOX`, else `stube-photos-sandbox`
/// beside the running executable (or one directory above it).
#[must_use]
pub fn resolve_runner(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured {
        return path
            .canonicalize()
            .ok()
            .filter(|path| executable_file(path));
    }
    if let Some(path) = std::env::var_os("STUBE_PHOTOS_SANDBOX") {
        return PathBuf::from(path)
            .canonicalize()
            .ok()
            .filter(|path| executable_file(path));
    }
    let executable = std::env::current_exe().ok()?;
    let parent = executable.parent()?;
    let candidates = [
        parent.join("stube-photos-sandbox"),
        parent
            .parent()
            .map(|path| path.join("stube-photos-sandbox"))
            .unwrap_or_default(),
    ];
    candidates
        .into_iter()
        .find(|path| executable_file(path))?
        .canonicalize()
        .ok()
        .filter(|path| executable_file(path))
}

/// Whether `path` names a file this process may execute.
#[must_use]
pub fn executable_file(path: &Path) -> bool {
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && executable(&metadata))
}

/// Whether `metadata` describes a file this process may execute.
#[must_use]
pub fn executable(metadata: &std::fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{read_bounded, read_bounded_tail};
    use tokio::io::AsyncWriteExt as _;

    #[tokio::test]
    async fn bounded_capture_caps_retained_bytes_and_drains_remaining_output()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut writer, reader) = tokio::io::duplex(16);
        let writer = tokio::spawn(async move {
            writer.write_all(b"0123456789").await?;
            Ok::<_, std::io::Error>(())
        });

        let (bytes, truncated) = read_bounded(reader, 4).await?;
        writer.await??;

        assert_eq!(bytes, b"0123");
        assert!(truncated);
        Ok(())
    }

    #[tokio::test]
    async fn bounded_tail_capture_keeps_recent_output_and_drains_prefix()
    -> Result<(), Box<dyn std::error::Error>> {
        let (mut writer, reader) = tokio::io::duplex(16);
        let writer = tokio::spawn(async move {
            writer.write_all(b"0123456789").await?;
            Ok::<_, std::io::Error>(())
        });

        let (bytes, truncated) = read_bounded_tail(reader, 4).await?;
        writer.await??;

        assert_eq!(bytes, b"6789");
        assert!(truncated);
        Ok(())
    }
}

#[cfg(all(test, unix))]
#[expect(clippy::unwrap_used, reason = "test setup errors fail the test")]
mod run_tests {
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Duration;

    use super::{Failure, Limits, Request, run};

    const LIMITS: Limits = Limits {
        timeout: Duration::from_secs(10),
        memory_bytes: 1 << 20,
        output_bytes: 16,
        allow_weak_sandbox: true,
    };

    /// A launcher that ignores its request and runs `script`.
    fn runner(dir: &std::path::Path, script: &str) -> std::path::PathBuf {
        let path = dir.join("runner");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    async fn try_run(
        script: &str,
        limits: Limits,
        cancelled: impl Future<Output = ()>,
    ) -> Result<Vec<u8>, Failure> {
        let dir = tempfile::tempdir().unwrap();
        let runner = runner(dir.path(), script);
        let input = dir.path().join("input");
        std::fs::write(&input, b"x").unwrap();
        run(
            &runner,
            limits,
            cancelled,
            Request {
                executable: std::path::Path::new("/bin/sh"),
                stage: "test",
                input: &input,
                output_dir: dir.path(),
                arguments: Vec::new(),
                thumbhash_image: None,
                thumbhash_output: None,
                quiet: false,
            },
        )
        .await
    }

    #[tokio::test]
    async fn the_standard_output_of_the_decoder_is_returned() {
        let out = try_run("printf hello", LIMITS, std::future::pending()).await;
        assert_eq!(out, Ok(b"hello".to_vec()));
    }

    #[tokio::test]
    async fn output_beyond_the_limit_is_refused() {
        let out = try_run("printf 0123456789abcdefXYZ", LIMITS, std::future::pending()).await;
        assert_eq!(out, Err(Failure::Permanent("decoder-output-limit")));
    }

    #[tokio::test]
    async fn a_decoder_that_outlives_its_time_is_killed() {
        let limits = Limits {
            timeout: Duration::from_millis(200),
            ..LIMITS
        };
        let out = try_run("sleep 30", limits, std::future::pending()).await;
        assert_eq!(out, Err(Failure::Permanent("timeout")));
    }

    #[tokio::test]
    async fn a_cancelled_run_is_retried_later() {
        let out = try_run("sleep 30", LIMITS, std::future::ready(())).await;
        assert_eq!(out, Err(Failure::Retry("cancelled")));
    }

    #[tokio::test]
    async fn an_input_that_is_gone_is_a_scratch_failure() {
        let dir = tempfile::tempdir().unwrap();
        let runner = runner(dir.path(), "printf x");
        let out = run(
            &runner,
            LIMITS,
            std::future::pending(),
            Request {
                executable: std::path::Path::new("/bin/sh"),
                stage: "test",
                input: &dir.path().join("missing"),
                output_dir: dir.path(),
                arguments: Vec::new(),
                thumbhash_image: None,
                thumbhash_output: None,
                quiet: false,
            },
        )
        .await;
        assert_eq!(
            out,
            Err(Failure::Scratch {
                stage: "input-canonicalize",
                kind: std::io::ErrorKind::NotFound
            })
        );
    }

    /// What the tracing events of `future` wrote, in one string.
    #[derive(Clone, Default)]
    struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Log {
        type Writer = Self;

        fn make_writer(&'a self) -> Self {
            self.clone()
        }
    }

    const FAILING_DECODER: &str =
        "echo 'photos sandbox decoder failure: detail=Mietvertrag Kaution 4711' >&2; exit 1";

    async fn logged(script: &str, quiet: bool) -> (Result<Vec<u8>, Failure>, String) {
        let log = Log::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let dir = tempfile::tempdir().unwrap();
        let runner = runner(dir.path(), script);
        let input = dir.path().join("input");
        std::fs::write(&input, b"x").unwrap();
        let out = run(
            &runner,
            LIMITS,
            std::future::pending(),
            Request {
                executable: std::path::Path::new("/bin/sh"),
                stage: "test",
                input: &input,
                output_dir: dir.path(),
                arguments: Vec::new(),
                thumbhash_image: None,
                thumbhash_output: None,
                quiet,
            },
        )
        .await;
        let text = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        (out, text)
    }

    #[tokio::test]
    async fn a_loud_run_logs_the_decoders_messages() {
        let (_, log) = logged(FAILING_DECODER, false).await;
        assert!(log.contains("Kaution"), "{log}");
    }

    #[tokio::test]
    async fn a_quiet_run_logs_nothing_of_the_decoders_messages() {
        let (out, log) = logged(FAILING_DECODER, true).await;
        assert_eq!(out, Err(Failure::Exited(1)));
        assert!(!log.contains("Kaution") && !log.contains("4711"), "{log}");
        assert!(!log.contains("Mietvertrag"), "{log}");
    }

    #[tokio::test]
    async fn a_failing_decoders_exit_code_is_reported() {
        let (out, _) = logged("exit 3", true).await;
        assert_eq!(out, Err(Failure::Exited(3)));
    }
}
