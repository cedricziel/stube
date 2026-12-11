use std::collections::VecDeque;
#[cfg(test)]
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};

use serde::Serialize;
use stube_sdk::BoxFuture;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, ChildStderr, ChildStdout};

use super::{DeriveFailure, OUTPUT_LIMIT};

const STDERR_CAPTURE_LIMIT: usize = 4 * 1024;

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
struct Request<'a> {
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

pub(super) struct SandboxRequest<'a> {
    pub(super) executable: &'a Path,
    pub(super) stage: &'static str,
    pub(super) input: &'a Path,
    pub(super) output_dir: &'a Path,
    pub(super) arguments: Vec<String>,
    pub(super) thumbhash_image: Option<&'a str>,
    pub(super) thumbhash_output: Option<&'a str>,
}

pub(super) fn run<'a>(
    config: &'a crate::PhotosConfig,
    job: &'a stube_sdk::jobs::JobCtx,
    request: SandboxRequest<'a>,
) -> BoxFuture<'a, Result<Vec<u8>, DeriveFailure>> {
    Box::pin(run_inner(config, job, request))
}

async fn run_inner(
    config: &crate::PhotosConfig,
    job: &stube_sdk::jobs::JobCtx,
    request: SandboxRequest<'_>,
) -> Result<Vec<u8>, DeriveFailure> {
    let SandboxRequest {
        executable,
        stage,
        input,
        output_dir,
        arguments,
        thumbhash_image,
        thumbhash_output,
    } = request;
    let runner = crate::config::resolve_sandbox_runner(config.sandbox_runner_path.as_deref())
        .ok_or(DeriveFailure::Permanent("sandbox-unavailable"))?;
    let executable = executable
        .canonicalize()
        .map_err(|_| DeriveFailure::Permanent("sandbox-unavailable"))?;
    let input = input.canonicalize().map_err(|error| {
        super::scratch_failure("input-canonicalize", super::io_error_kind(error.kind()))
    })?;
    let output_dir = output_dir.canonicalize().map_err(|error| {
        super::scratch_failure("output-canonicalize", super::io_error_kind(error.kind()))
    })?;
    let request = Request {
        executable: &executable,
        stage,
        arguments,
        input: &input,
        output_dir: &output_dir,
        thumbhash_image,
        thumbhash_output,
        memory_bytes: config.decode_memory,
        cpu_seconds: config.decode_timeout.as_secs().max(1),
        output_bytes: OUTPUT_LIMIT,
        allow_weak_sandbox: config.allow_weak_sandbox,
    };
    let encoded = serde_json::to_string(&request)
        .map_err(|_| DeriveFailure::Permanent("sandbox-unavailable"))?;
    let sanitized_path = tool_path(&executable);
    let output = Box::pin(execute(
        config,
        job,
        runner,
        encoded,
        sanitized_path,
        &output_dir,
        stage,
    ))
    .await?;
    finish_output(stage, output)
}

async fn execute(
    config: &crate::PhotosConfig,
    job: &stube_sdk::jobs::JobCtx,
    runner: PathBuf,
    encoded_request: String,
    sanitized_path: String,
    output_dir: &Path,
    stage: &'static str,
) -> Result<CapturedOutput, DeriveFailure> {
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
        .map_err(|_| DeriveFailure::Permanent("sandbox-unavailable"))?;
    let mut child = child;
    #[cfg(unix)]
    let process_group = ProcessGroupGuard(child.id().and_then(|id| i32::try_from(id).ok()));
    let stdout = child
        .stdout
        .take()
        .ok_or(DeriveFailure::Permanent("sandbox-unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or(DeriveFailure::Permanent("sandbox-unavailable"))?;
    tokio::select! {
        result = wait_with_bounded_output(&mut child, stdout, stderr) => {
            result.map_err(|_| DeriveFailure::Retry("decoder-unavailable"))
        }
        () = job.cancelled() => {
            #[cfg(unix)]
            process_group.terminate();
            let _ = child.wait().await;
            Err(DeriveFailure::Retry("cancelled"))
        }
        () = tokio::time::sleep(config.decode_timeout) => {
            #[cfg(unix)]
            process_group.terminate();
            let _ = child.wait().await;
            tracing::warn!(stage, termination = "timeout", "Photos sandbox decoder timed out");
            #[cfg(test)]
            {
                let mut stderr = std::io::stderr().lock();
                let _ = writeln!(
                    stderr,
                    "photos sandbox decoder failure: stage={stage} termination=timeout"
                );
                let _ = stderr.flush();
            }
            Err(DeriveFailure::Permanent("timeout"))
        }
    }
}

fn finish_output(stage: &'static str, output: CapturedOutput) -> Result<Vec<u8>, DeriveFailure> {
    if output.stdout_truncated || output.status.code() == Some(124) {
        tracing::warn!(
            stage,
            limit = OUTPUT_LIMIT,
            "Photos sandbox decoder output exceeded limit"
        );
        return Err(DeriveFailure::Permanent("decoder-output-limit"));
    }
    if output.status.code() == Some(123) {
        return Err(DeriveFailure::Retry("scratch-pressure"));
    }
    if output.status.success() {
        Ok(output.stdout)
    } else if output.status.code() == Some(125)
        && !output
            .stderr
            .starts_with(b"photos sandbox decoder failure:")
    {
        Err(DeriveFailure::Permanent("sandbox-unavailable"))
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
        tracing::warn!(stage, ?exit_code, ?signal, diagnostic = %diagnostic, "Photos sandbox decoder failed");
        #[cfg(test)]
        {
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
            Err(DeriveFailure::Retry("scratch-pressure"))
        } else if signal.is_some() {
            Err(DeriveFailure::Permanent("sandbox-helper-signaled"))
        } else {
            Err(DeriveFailure::Permanent("decode-failed"))
        }
    }
}

async fn wait_with_bounded_output(
    child: &mut Child,
    stdout: ChildStdout,
    stderr: ChildStderr,
) -> std::io::Result<CapturedOutput> {
    let (status, (stdout, stdout_truncated), (stderr, stderr_truncated)) = tokio::try_join!(
        child.wait(),
        read_bounded(stdout, usize::try_from(OUTPUT_LIMIT).unwrap_or(usize::MAX)),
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
