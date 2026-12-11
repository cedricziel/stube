use std::path::{Path, PathBuf};

use serde::Serialize;

use super::{DeriveFailure, OUTPUT_LIMIT};

#[derive(Debug, Serialize)]
struct Request<'a> {
    executable: &'a Path,
    stage: &'a str,
    arguments: Vec<String>,
    input: &'a Path,
    output_dir: &'a Path,
    thumbhash_image: Option<&'a Path>,
    thumbhash_output: Option<&'a Path>,
    memory_bytes: u64,
    cpu_seconds: u64,
    output_bytes: u64,
    allow_weak_sandbox: bool,
}

pub(super) async fn run(
    config: &crate::PhotosConfig,
    executable: &Path,
    stage: &'static str,
    input: &Path,
    output_dir: &Path,
    arguments: Vec<String>,
    thumbhash_image: Option<&Path>,
    thumbhash_output: Option<&Path>,
) -> Result<Vec<u8>, DeriveFailure> {
    let runner = runner_path(config)
        .and_then(|path| path.canonicalize().ok())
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
    let mut command = tokio::process::Command::new(runner);
    command
        .arg(encoded)
        .env_clear()
        .env("PATH", sanitized_path)
        .env("LANG", "C.UTF-8")
        .env("TMPDIR", &output_dir)
        .env("VIPS_BLOCK_UNTRUSTED", "1")
        .current_dir(&output_dir)
        .kill_on_drop(true);
    #[cfg(unix)]
    command.process_group(0);
    let child = command
        .spawn()
        .map_err(|_| DeriveFailure::Permanent("sandbox-unavailable"))?;
    let process_group = child.id().and_then(|id| i32::try_from(id).ok());
    let output = tokio::select! {
        result = child.wait_with_output() => {
            result.map_err(|_| DeriveFailure::Retry("decoder-unavailable"))?
        }
        () = tokio::time::sleep(config.decode_timeout) => {
            #[cfg(unix)]
            if let Some(group) = process_group {
                let _ = nix::sys::signal::killpg(
                    nix::unistd::Pid::from_raw(group),
                    nix::sys::signal::Signal::SIGKILL,
                );
            }
            tracing::warn!(stage, termination = "timeout", "Photos sandbox decoder timed out");
            #[cfg(test)]
            eprintln!("photos sandbox decoder failure: stage={stage} termination=timeout");
            return Err(DeriveFailure::Permanent("timeout"));
        }
    };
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
        let diagnostic = sanitize_helper_stderr(&output.stderr);
        tracing::warn!(stage, ?exit_code, ?signal, diagnostic = %diagnostic, "Photos sandbox decoder failed");
        #[cfg(test)]
        eprintln!(
            "photos sandbox failure: stage={stage} exit_code={exit_code:?} signal={signal:?} stderr={diagnostic}"
        );
        Err(DeriveFailure::Permanent("decode-failed"))
    }
}

fn sanitize_helper_stderr(stderr: &[u8]) -> String {
    String::from_utf8_lossy(stderr)
        .split_whitespace()
        .map(|part| if part.contains('/') { "[path]" } else { part })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(400)
        .collect()
}

fn runner_path(config: &crate::PhotosConfig) -> Option<PathBuf> {
    let configured = config
        .sandbox_runner_path
        .clone()
        .or_else(|| std::env::var_os("STUBE_PHOTOS_SANDBOX").map(PathBuf::from));
    if let Some(path) = configured {
        return path.is_file().then_some(path);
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
    candidates.into_iter().find(|path| path.is_file())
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
    std::env::join_paths(paths)
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "/usr/bin:/bin".to_owned())
}
