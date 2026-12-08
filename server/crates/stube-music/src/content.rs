//! Track content through the core's object content service (music design D3): a track's
//! bytes live in Files, managed or on an external mount, and Music reads them by the
//! file's global id with the caller's scope.

use http::StatusCode;
use http::header::{HeaderValue, RETRY_AFTER};
use stube_sdk::blobs::ByteRange;
use stube_sdk::content::ContentRead;
use stube_sdk::{CoreProblem, GlobalId, ModuleCtx, Problem, TxScope};

/// The problem type of an offline external mount, or a file that vanished underneath.
pub const SOURCE_UNAVAILABLE: &str = "urn:stube:problem:music:source-unavailable";

/// The problem type Files answers for a file on a mount that is offline (files design
/// D3). The comparison is exact, so a rename on Files' side would silently stop the
/// mapping below.
const FILES_MOUNT_UNAVAILABLE: &str = "urn:stube:problem:files:mount-unavailable";

/// How long a client waits before retrying a read from an unavailable source.
const RETRY_AFTER_SECONDS: &str = "30";

/// Reads `file`'s content in `range` for `scope`.
///
/// # Errors
///
/// The content service's problem: `not-found` when the file is missing, invisible or in
/// another household, `forbidden` for a scope that may not read it, and
/// [`SOURCE_UNAVAILABLE`] when Files' mount is offline.
pub async fn read(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file: &GlobalId,
    range: ByteRange,
) -> Result<ContentRead, Problem> {
    let content = ctx.content().map_err(|error| {
        tracing::error!(%error, "the content service is unavailable");
        Problem::core(CoreProblem::Internal)
    })?;
    content.read(scope, file, range).await.map_err(mapped)
}

/// `problem`, or [`SOURCE_UNAVAILABLE`] with `Retry-After` for an offline mount.
fn mapped(problem: Problem) -> Problem {
    if problem.type_uri() != FILES_MOUNT_UNAVAILABLE {
        return problem;
    }
    Problem::module(
        crate::MODULE_ID,
        "source-unavailable",
        StatusCode::SERVICE_UNAVAILABLE,
        "The source is unavailable",
    )
    .with_header(RETRY_AFTER, HeaderValue::from_static(RETRY_AFTER_SECONDS))
}
