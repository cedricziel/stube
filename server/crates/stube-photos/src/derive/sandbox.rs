//! Photos' use of the shared sandbox client: its limits come from the module's configuration
//! and its failures become derive failures.

use stube_sandbox::Failure;
use stube_sdk::BoxFuture;

use super::{DeriveFailure, OUTPUT_LIMIT};

pub(super) struct SandboxRequest<'a> {
    pub(super) executable: &'a std::path::Path,
    pub(super) stage: &'static str,
    pub(super) input: &'a std::path::Path,
    pub(super) output_dir: &'a std::path::Path,
    pub(super) arguments: Vec<String>,
    pub(super) thumbhash_image: Option<&'a str>,
    pub(super) thumbhash_output: Option<&'a str>,
}

pub(super) fn run<'a>(
    config: &'a crate::PhotosConfig,
    job: &'a stube_sdk::jobs::JobCtx,
    request: SandboxRequest<'a>,
) -> BoxFuture<'a, Result<Vec<u8>, DeriveFailure>> {
    Box::pin(async move {
        let runner = crate::config::resolve_sandbox_runner(config.sandbox_runner_path.as_deref())
            .ok_or(DeriveFailure::Permanent("sandbox-unavailable"))?;
        let limits = stube_sandbox::Limits {
            timeout: config.decode_timeout,
            memory_bytes: config.decode_memory,
            output_bytes: OUTPUT_LIMIT,
            allow_weak_sandbox: config.allow_weak_sandbox,
        };
        let SandboxRequest {
            executable,
            stage,
            input,
            output_dir,
            arguments,
            thumbhash_image,
            thumbhash_output,
        } = request;
        stube_sandbox::run(
            &runner,
            limits,
            job.cancelled(),
            stube_sandbox::Request {
                executable,
                stage,
                input,
                output_dir,
                arguments,
                thumbhash_image,
                thumbhash_output,
                quiet: false,
            },
        )
        .await
        .map_err(|failure| match failure {
            Failure::Retry(code) => DeriveFailure::Retry(code),
            Failure::Permanent(code) => DeriveFailure::Permanent(code),
            Failure::Exited(_) => DeriveFailure::Permanent("decode-failed"),
            Failure::Scratch { stage, kind } => {
                super::scratch_failure(stage, super::io_error_kind(kind))
            }
        })
    })
}
