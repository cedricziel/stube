//! External mount scanning (files design D14, tasks 26.1 to 26.3): the `files.mount-scan`
//! job that reconciles one attachment's rows with the host directory, the
//! `files.mount-periodic` job that enqueues due scans, and the rescan route.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as UrlPath, State};
use axum::routing::post;
use http::{Method, StatusCode};
use rustix::fs::{AtFlags, Dir, FileType, Stat, fstat, statat};
use rustix::io::Errno;
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobId, JobKind, JobOutcome, JobPayload};
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::{Components, Content, Ref, Response as ApiResponse};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    ChangeKind, CoreProblem, FieldError, GlobalId, ModuleCtx, Principal, Problem, RouteSpec,
};
use uuid::Uuid;

use crate::events::{
    self, FILE_CREATED, FILE_MOVED, FILE_UPDATED, FOLDER_CREATED, FOLDER_MOVED, MOUNT_UPDATED, Verb,
};
use crate::external::{ExternalFs, Identity};
use crate::file_id::{self, FileId};
use crate::missing::{self, ByPath, Missing};
use crate::names::name_key;
use crate::offered::Offered;
use crate::tree::{Kind, global_id, lock_nodes};

/// The module id, which every problem type and event type belongs to.
const MODULE: &str = crate::MODULE_ID;

/// The job kind that reconciles one attachment with the disk.
pub const SCAN_JOB: &str = "files.mount-scan";

/// The recurring job kind that enqueues scans whose interval elapsed.
pub const PERIODIC_JOB: &str = "files.mount-periodic";

/// The most node rows one scan transaction writes: one less than the limit, because the
/// batch also marks its parent directory seen.
const BATCH: usize = 499;

/// The jobs a scan runs.
#[must_use]
pub fn job_kinds() -> Vec<JobKind> {
    let mut scan = JobKind::typed(scan_job).lease(Duration::from_secs(300));
    // A targeted scan that arrives while another attempt runs retries until that
    // attempt's lease lapses or it finishes.
    scan.max_attempts = 30;
    vec![
        scan,
        JobKind::typed(periodic_job).lease(Duration::from_secs(60)),
    ]
}

/// The module context the host filled at startup, read by the job handlers, which get no
/// context of their own.
static CONTEXT: OnceLock<ModuleCtx> = OnceLock::new();

/// Hands the job handlers `ctx`; the first call wins, as one process hosts one instance.
pub fn install(ctx: &ModuleCtx) {
    let _ = CONTEXT.set(ctx.clone());
}

/// One scan request: the attachment, and the directory to rescan instead of all of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanPayload {
    /// The attachment's module-local UUID.
    pub mount: Uuid,
    /// A mount-relative directory, or `None` for the whole mount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<String>,
    /// The removal count an admin confirmed, so this run may delete past the guard.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_removals: Option<u64>,
    /// An admin accepted the root's new identity, so an empty root is allowed once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accept_new_root: Option<bool>,
}

impl ScanPayload {
    /// The whole mount `mount`.
    #[must_use]
    pub const fn mount(mount: Uuid) -> Self {
        Self {
            mount,
            dir: None,
            confirm_removals: None,
            accept_new_root: None,
        }
    }

    /// The full scan of `mount` after an admin accepted its root.
    #[must_use]
    pub const fn accepted(mount: Uuid) -> Self {
        Self {
            mount,
            dir: None,
            confirm_removals: None,
            accept_new_root: Some(true),
        }
    }

    /// The full scan of `mount` an admin confirmed `removals` for.
    #[must_use]
    pub const fn confirmed(mount: Uuid, removals: u64) -> Self {
        Self {
            mount,
            dir: None,
            confirm_removals: Some(removals),
            accept_new_root: None,
        }
    }

    /// One directory `dir` of `mount`, as a watcher reports it. The mount root (`""`) is a
    /// full scan, so it shares the periodic scan's deduplication.
    #[must_use]
    pub fn mount_dir(mount: Uuid, dir: &str) -> Self {
        Self {
            mount,
            dir: (!dir.is_empty()).then(|| dir.to_owned()),
            confirm_removals: None,
            accept_new_root: None,
        }
    }

    /// The same request, carrying a held directory scope forward.
    #[must_use]
    pub fn with_dir(mut self, dir: Option<String>) -> Self {
        self.dir = dir;
        self
    }

    /// The same request, carrying an accepted empty root forward.
    #[must_use]
    pub fn with_accept(mut self, accept: bool) -> Self {
        self.accept_new_root = if accept { Some(true) } else { None };
        self
    }

    /// The enqueue request, deduplicated per attachment and scope; a directory named `*`
    /// must not share the full scan's key.
    #[must_use]
    pub fn request(&self) -> EnqueueRequest {
        let scope = match (
            self.accept_new_root,
            self.confirm_removals,
            self.dir.as_deref(),
        ) {
            (Some(true), _, _) => "accepted".to_owned(),
            (_, Some(removals), _) => format!("confirm:{removals}"),
            (_, None, Some(dir)) => format!("dir:{dir}"),
            (_, None, None) => "full".to_owned(),
        };
        EnqueueRequest::new(
            SCAN_JOB,
            serde_json::json!({
                "mount": self.mount,
                "dir": self.dir,
                "confirm_removals": self.confirm_removals,
                "accept_new_root": self.accept_new_root,
            })
            .to_string(),
        )
        .dedup_key(format!("scan:{}:{scope}", self.mount))
    }
}

impl JobPayload for ScanPayload {
    const KIND: &'static str = SCAN_JOB;
}

/// What the periodic job enqueues: nothing, one job per household.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodicPayload {}

impl JobPayload for PeriodicPayload {
    const KIND: &'static str = PERIODIC_JOB;
}

/// What one scan did, stored as the attachment's `last_scan`.
#[derive(
    Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, stube_sdk::openapi::ToSchema,
)]
#[schema(as = MountScan)]
pub struct Report {
    /// New rows.
    pub created: u64,
    /// Rows whose content changed.
    pub updated: u64,
    /// Rows whose inode appeared at a new path.
    pub moved: u64,
    /// Rows whose entry is gone.
    pub deleted: u64,
    /// Symlinks skipped.
    pub skipped_symlinks: u64,
    /// FIFOs, sockets and device nodes skipped.
    pub skipped_special: u64,
    /// Directories on another filesystem skipped.
    pub skipped_other_filesystems: u64,
    /// Entries whose name is not valid UTF-8 skipped.
    pub skipped_invalid_names: u64,
    /// Entries below the tree's depth limit skipped.
    pub skipped_too_deep: u64,
}

/// The `files.mount-scan` handler.
async fn scan_job(job: JobCtx, payload: ScanPayload) -> JobOutcome {
    let Some(ctx) = CONTEXT.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("not-household"),
        };
    };
    match scan_attempt(
        ctx,
        &scope,
        payload.mount,
        payload.dir.as_deref(),
        None,
        payload.confirm_removals,
        payload.accept_new_root == Some(true),
    )
    .await
    {
        Ok(report) => {
            tracing::debug!(mount = %payload.mount, ?report, "scan finished");
            JobOutcome::Done
        }
        Err(problem) => {
            if problem.type_uri() == "urn:stube:problem:files:scan-superseded" {
                // A newer attempt owns the mount. Retry this job's own scope under a fresh
                // generation: the newer attempt may not have covered it.
                return JobOutcome::Retry {
                    after: Some(Duration::from_secs(30)),
                    code: error_code("scan-superseded"),
                };
            }
            if problem.type_uri() == "urn:stube:problem:files:scan-busy" {
                return JobOutcome::Retry {
                    after: Some(Duration::from_secs(60)),
                    code: error_code("scan-busy"),
                };
            }
            tracing::warn!(mount = %payload.mount, problem = ?problem, "scan failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("scan-failed"),
            }
        }
    }
}

/// Marks `mount` `ready` again after a failed attempt, unless another attempt or a state
/// change took it over.
async fn release(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    // Fenced on the attempt's generation: a newer attempt that took over an expired lease
    // keeps its state and lease.
    sqlx::query(
        "UPDATE m_files.mounts SET state = 'ready', scan_lease_until = NULL \
         WHERE household_id = core.current_household() AND id = $1 \
           AND state = 'scanning' AND scan_generation = $2",
    )
    .bind(mount)
    .bind(generation)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(())
}

/// The columns the rescan decision reads.
type MountRow = (
    String,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    String,
    Option<String>,
    bool,
);

/// The answer of an accepted rescan.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct RescanAccepted {
    /// The scan job the attachment runs. It cannot be looked up; the mount shows the state.
    pub job: String,
}

/// Enqueues the full scan of `mount` after an admin accepted its root.
async fn enqueue_accepted(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    mount: Uuid,
) -> Result<JobId, Problem> {
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(tx, ScanPayload::accepted(mount).request())
        .await
        .map_err(JobError::into_problem)
}

/// Enqueues the full scan of `mount` that an admin confirmed `removals` for.
async fn enqueue_confirmed(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    mount: Uuid,
    removals: u64,
    scope: Option<String>,
    accept: bool,
) -> Result<JobId, Problem> {
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(
            tx,
            ScanPayload::confirmed(mount, removals)
                .with_dir(scope)
                .with_accept(accept)
                .request(),
        )
        .await
        .map_err(JobError::into_problem)
}

/// Enqueues a full scan of `mount`, deduplicated against a scan that is already waiting.
///
/// # Errors
///
/// `500 internal` when the jobs service is missing or fails.
pub(crate) async fn enqueue_scan(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    mount: Uuid,
) -> Result<JobId, Problem> {
    ctx.jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(tx, ScanPayload::mount(mount).request())
        .await
        .map_err(JobError::into_problem)
}

/// `POST /mounts/{id}/scan`: queues a full scan of an attachment (files design D14).
///
/// # Errors
///
/// `forbidden` without `core/household#manage`, `not-found` for an attachment this
/// household does not have or one that is `detaching`, `409 files:mount-not-ready` for an
/// `unavailable` attachment whose root is not back or a `removal_held` one, `internal` when the jobs service or the
/// database fails.
#[expect(
    clippy::too_many_lines,
    reason = "the rescan decision reads as one ladder: confirmation, root acceptance, plain rescan"
)]
pub async fn rescan(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    request: &RescanRequest,
) -> Result<RescanAccepted, Problem> {
    crate::mounts::require_manage(ctx, principal).await?;
    let mount =
        crate::mounts::mount_uuid(id).ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let scope = TxScope::from_principal(principal)?;
    // Before the transaction, which would hold a connection while this takes another.
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(&scope).await?;
    // (state, held_removals, root_dev, root_ino)
    let row: Option<MountRow> = sqlx::query_as(
        "SELECT state, held_removals, root_dev, root_ino, config_id, held_scope, \
                root_accepted \
           FROM m_files.mounts \
          WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((state, held, root_dev, root_ino, config_id, held_scope, root_accepted)) = row else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if let Some(removals) = request.confirm_removals {
        // A confirmed count is applied by a full scan that skips the guard.
        if state != "removal_held" || held != i64::try_from(removals).ok() {
            return Err(Problem::module(
                "files",
                "removal-count-changed",
                StatusCode::CONFLICT,
                "The held removal count changed",
            ));
        }
        let updated = sqlx::query(
            "UPDATE m_files.mounts SET state = 'ready', held_removals = NULL, \
               held_scope = NULL, scan_lease_until = NULL \
             WHERE household_id = core.current_household() AND id = $1 \
               AND state = 'removal_held' AND held_removals = $2",
        )
        .bind(mount)
        .bind(i64::try_from(removals).unwrap_or(i64::MAX))
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?
        .rows_affected();
        if updated == 0 {
            return Err(Problem::module(
                "files",
                "removal-count-changed",
                StatusCode::CONFLICT,
                "The held removal count changed",
            ));
        }
        let job = enqueue_confirmed(
            ctx,
            &mut tx,
            mount,
            removals,
            held_scope.clone(),
            root_accepted,
        )
        .await?;
        tx.commit().await?;
        return Ok(RescanAccepted {
            job: job.to_string(),
        });
    }
    match state.as_str() {
        "detaching" => return Err(Problem::core(CoreProblem::NotFound)),
        "unavailable" if request.accept_new_root == Some(true) => {
            // A household removed from the allow list cannot accept its way back in.
            let spec = offered
                .allowed(scope.household(), &config_id)
                .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
            let root = crate::root_look::read_root(ctx, spec)
                .await
                .map_err(|_| not_ready())?;
            let (dev, ino) = root.identity;
            let updated = sqlx::query(
                "UPDATE m_files.mounts SET state = 'ready', root_dev = $2, root_ino = $3, \
                   root_accepted = true, unavailable_since = NULL, \
                   scan_lease_until = NULL \
                 WHERE household_id = core.current_household() AND id = $1 \
                   AND state = 'unavailable'",
            )
            .bind(mount)
            .bind(dev)
            .bind(ino)
            .execute(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?
            .rows_affected();
            if updated == 0 {
                return Err(not_ready());
            }
            let job = enqueue_accepted(ctx, &mut tx, mount).await?;
            tx.commit().await?;
            return Ok(RescanAccepted {
                job: job.to_string(),
            });
        }
        "unavailable" => {
            // The root may be back before the recovery check looks again.
            let Some(spec) = offered.allowed(scope.household(), &config_id) else {
                return Err(not_ready());
            };
            let stored = root_dev.zip(root_ino);
            let Some(job) = crate::mounts::revive(ctx, &mut tx, mount, spec, stored).await? else {
                return Err(not_ready());
            };
            tx.commit().await?;
            return Ok(RescanAccepted {
                job: job.to_string(),
            });
        }
        "removal_held" => return Err(not_ready()),
        _ => {}
    }
    let job = enqueue_scan(ctx, &mut tx, mount).await?;
    tx.commit().await?;
    Ok(RescanAccepted {
        job: job.to_string(),
    })
}

/// A mount whose state keeps a scan from starting.
fn not_ready() -> Problem {
    Problem::module(
        "files",
        "mount-not-ready",
        StatusCode::CONFLICT,
        "This mount is not ready to scan",
    )
}

/// `POST /mounts/{id}/scan`.
#[derive(Debug, Default, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RescanRequest {
    /// Accept the root's new (device, inode) after the dataset was recreated; the scan
    /// then also accepts a root that is empty.
    #[serde(default)]
    pub accept_new_root: Option<bool>,
    /// Confirm the exact removal count an earlier scan held.
    #[serde(default)]
    pub confirm_removals: Option<u64>,
}

async fn rescan_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    UrlPath(id): UrlPath<String>,
    body: Bytes,
) -> Result<(StatusCode, Json<RescanAccepted>), Problem> {
    // A bodyless request (even with a JSON content type) is the default rescan.
    let request = if body.is_empty() {
        RescanRequest::default()
    } else {
        serde_json::from_slice::<RescanRequest>(&body)
            .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(rescan(&ctx, &principal, &id, &request).await?),
    ))
}

/// The rescan route of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let accepted = described("The scan job the attachment will run", "RescanAccepted");
    let mut request = stube_sdk::openapi::openapi::request_body::RequestBody::new();
    request.required = Some(stube_sdk::openapi::openapi::Required::False);
    request.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name("RescanRequest"))).into(),
    );
    let op = OperationBuilder::new()
        .operation_id(Some("rescanMount"))
        .tag("files")
        .request_body(Some(request))
        .response("202", accepted)
        .response(
            "400",
            problem_response("The body is not a valid rescan request"),
        )
        .response(
            "409",
            problem_response(
                "The attachment is not ready to scan, or the held removal count changed;                  fetch the attachment again",
            ),
        )
        .build();
    vec![
        RouteSpec::new(1, Method::POST, "/mounts/{id}/scan", post(rescan_route), op)
            .with_components(rescan_components()),
    ]
}

/// A problem response for `description`.
pub(crate) fn problem_response(description: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/problem+json".to_owned(),
        Content::new(Some(Ref::from_schema_name("Problem"))).into(),
    );
    response
}

/// A JSON response naming `name`.
fn described(description: &str, name: &str) -> ApiResponse {
    let mut response = ApiResponse::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

/// The schemas the rescan operation references.
fn rescan_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("RescanAccepted".to_owned(), RescanAccepted::schema());
    components
        .schemas
        .insert("RescanRequest".to_owned(), RescanRequest::schema());
    components
}

/// The `files.mount-periodic` handler.
async fn periodic_job(job: JobCtx, _: PeriodicPayload) -> JobOutcome {
    let Some(ctx) = CONTEXT.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("not-household"),
        };
    };
    match periodic(ctx, &scope).await {
        Ok(_) => JobOutcome::Done,
        Err(problem) => {
            tracing::warn!(problem = ?problem, "periodic scan failed");
            JobOutcome::Retry {
                after: None,
                code: error_code("periodic-failed"),
            }
        }
    }
}

/// A fixed error code for `slug`; the constants above are valid.
fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

/// One attachment as a scan reads it.
struct Attachment {
    config_id: String,
    folder_id: Uuid,
    space_id: Uuid,
    /// Path from the space root to the mount folder, for space-relative event paths.
    space_path: String,
    /// The mount folder's depth, so the walk stays within the tree's limit.
    depth: usize,
}

/// Reconciles the attachment `mount` with its host directory, starting at `dir` (`None`
/// scans the whole mount).
///
/// # Errors
///
/// `not-found` for an attachment this household does not have, `files:mount-unavailable`
/// when the directory cannot be read, `internal` on a database failure.
pub async fn scan_attachment(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    dir: Option<&str>,
) -> Result<Report, Problem> {
    scan_attempt(ctx, scope, mount, dir, None, None, false).await
}

/// Runs one attempt under the generation the caller supplies, without taking the lease.
/// Only the lease-overlap test uses it: it plays an attempt whose lease a newer one took
/// over, so the write fence must refuse everything it does.
/// Runs one attempt as the admin-confirmed removal run, for the guard tests.
#[doc(hidden)]
pub async fn scan_confirmed(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    removals: u64,
) -> Result<Report, Problem> {
    scan_attempt(ctx, scope, mount, None, None, Some(removals), false).await
}

#[doc(hidden)]
pub async fn scan_with_generation(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    dir: Option<&str>,
    generation: i64,
) -> Result<Report, Problem> {
    scan_attempt(ctx, scope, mount, dir, Some(generation), None, false).await
}

#[expect(
    clippy::too_many_lines,
    reason = "the scan's phases read in one place: permissions, walk, reconciliation, settle"
)]
async fn scan_attempt(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    dir: Option<&str>,
    given: Option<i64>,
    confirmed: Option<u64>,
    accepted: bool,
) -> Result<Report, Problem> {
    let mut start = dir.map(relative_dir).transpose()?.unwrap_or_default();
    if !start.is_empty() && !known(ctx, scope, mount, &start).await? {
        start.clear();
    }
    let attachment = read_attachment(ctx, scope, mount).await?;
    let offered = Offered::read(ctx).await?;
    let mount_config = offered
        .allowed(scope.household(), &attachment.config_id)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let full = start.is_empty();
    // Every attempt walks with its own generation: rows a stopped attempt committed stay
    // matched by path (so no second `created` event), while a row whose entry vanished
    // before the retry is no longer "seen" and is deleted by this attempt.
    let generation = match given {
        Some(generation) => generation,
        None => start_scan(ctx, scope, mount, full).await?,
    };
    // A walk checks the root first: a missing, empty or replaced root means the dataset
    // went away, and nothing may be deleted on that evidence (D14). A failed check must
    // not leave the lease behind.
    let usable = if full {
        root_usable(ctx, scope, mount, mount_config, accepted).await
    } else {
        root_identity_ok(ctx, scope, mount, mount_config).await
    };
    let found = match usable {
        Ok(Some(found)) => found,
        Ok(None) => {
            if let Err(error) = mark_unavailable(ctx, scope, mount, generation).await {
                let _ = release(ctx, scope, mount, generation).await;
                return Err(error);
            }
            return Ok(Report::default());
        }
        Err(error) => {
            let _ = release(ctx, scope, mount, generation).await;
            return Err(error);
        }
    };
    // A walk that fails must not leave the attachment `scanning` for good: hand it
    // back to the schedule, which re-enqueues it once its interval elapsed (a
    // scheduled retry is deduplicated against that).
    let outcome: Result<Report, Problem> = async {
        // The guard divides by the index as it was before this attempt added anything.
        let baseline: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_files.nodes \
             WHERE household_id = core.current_household() AND mount_id = $1 \
               AND origin = 'external' AND ext_path <> ''",
        )
        .bind(mount)
        .fetch_one(ctx.begin(scope).await?.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let budget = crate::tree::MAX_DEPTH.saturating_sub(attachment.depth);
        let (entries, counters) = {
            let (ctx, spec, start) = (ctx.clone(), mount_config.clone(), start.clone());
            tokio::task::spawn_blocking(move || {
                // Names the mount in each line below, which know only the folder in it.
                let _span = tracing::warn_span!("mount-scan", %mount).entered();
                // The root that passed the checks above, and no other.
                let root = Identity::from_stored(found);
                let disk = ExternalFs::of_mount(&ctx, &spec, root)
                    .map_err(|error| unreadable("", &error))?;
                walk(&disk, &start, budget)
            })
            .await
            .map_err(|error| Problem::internal(&error))??
        };
        let mut rows = rows(ctx, scope, mount, &start).await?;
        let batch = Batch {
            mount,
            mount_gid: mount_id(mount),
            config_id: attachment.config_id,
            space_id: attachment.space_id,
            space_path: attachment.space_path,
            generation,
            silent: Mutex::new(BTreeMap::new()),
        };
        // A path whose host entry changed kind cannot be updated in place: drop the old row
        // (and a replaced folder's descendants, deepest first) before inserting the entry.
        let replaced: Vec<String> = entries
            .iter()
            .filter(|entry| {
                rows.get(&entry.rel)
                    .is_some_and(|row| row.kind != entry.kind)
            })
            .map(|entry| entry.rel.clone())
            .collect();
        let mut deleted_by_replacement = 0;
        for path in replaced {
            deleted_by_replacement += remove_subtree(ctx, scope, &batch, &path).await?;
            let prefix = format!("{path}/");
            rows.retain(|existing, _| existing != &path && !existing.starts_with(&prefix));
        }
        let walked: BTreeSet<String> = entries.iter().map(|entry| entry.rel.clone()).collect();
        let rows_view = Rows::new(&rows, &walked);
        let missing = crate::missing::by_path(ctx, scope, mount, &start).await?;

        let mut dirs: BTreeMap<String, Uuid> =
            BTreeMap::from([(String::new(), attachment.folder_id)]);
        for (path, row) in &rows {
            if row.kind == Kind::Folder {
                dirs.insert(path.clone(), row.id);
            }
        }
        for entry in entries.iter().filter(|entry| entry.kind == Kind::Folder) {
            // A folder that only moved keeps its committed id, so its children's inserts use
            // the row the move commits, and one that was missing gets its id back; only a
            // genuinely new folder gets a fresh id.
            let id = rows_view
                .candidate(entry)
                .map(|row| row.id)
                .or_else(|| Some(missing.get(&entry.place())?.id))
                .unwrap_or_else(Uuid::now_v7);
            dirs.entry(entry.rel.clone()).or_insert(id);
        }
        let mut report = Report {
            skipped_symlinks: counters.symlinks,
            skipped_special: counters.special,
            skipped_other_filesystems: counters.other_filesystems,
            skipped_invalid_names: counters.invalid_names,
            skipped_too_deep: counters.too_deep,
            deleted: deleted_by_replacement,
            ..Report::default()
        };
        let view = View {
            rows: &rows_view,
            dirs: &dirs,
            missing: &missing,
        };
        let mut by_parent: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
        for entry in &entries {
            by_parent
                .entry(parent_of(&entry.rel).to_owned())
                .or_default()
                .push(entry);
        }
        for (parent_rel, children) in by_parent {
            // The parent is committed by an earlier iteration: the walk is breadth-first.
            let Some(&parent_id) = dirs.get(&parent_rel) else {
                continue;
            };
            for chunk in children.chunks(BATCH) {
                write_children(ctx, scope, &batch, parent_id, chunk, &view, &mut report).await?;
            }
        }
        // A scan that would delete much of the mount waits for an admin; a confirmed run
        // may delete exactly the count that was held.
        let below = (!full).then_some(start.as_str());
        if hold_removals(ctx, scope, mount, generation, below, baseline, confirmed).await? {
            return Ok(report);
        }
        report.deleted +=
            remove_unseen(ctx, scope, &batch, (!full).then_some(start.as_str())).await?;
        finish(ctx, scope, mount, generation, &report, full).await?;
        Ok(report)
    }
    .await;
    if outcome.is_err()
        && let Err(error) = release(ctx, scope, mount, generation).await
    {
        tracing::warn!(mount = %mount, problem = ?error, "releasing a failed scan failed");
    }
    outcome
}

/// Enqueues a scan of every `ready` attachment whose `scan_interval` elapsed; returns how
/// many were due. A mount that is `scanning` already has a scan, and `unavailable`,
/// `removal_held` and `detaching` ones are refused by [`rescan`].
///
/// # Errors
///
/// `internal` when the job service or the database fails.
pub async fn periodic(ctx: &ModuleCtx, scope: &TxScope) -> Result<u64, Problem> {
    let seen_disarms = crate::watch::disarms(scope.household());
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<(Uuid, String, Option<time::OffsetDateTime>)> = sqlx::query_as(
        "SELECT id, config_id, last_scan_at FROM m_files.mounts \
         WHERE household_id = core.current_household() AND state = 'ready'",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let now = time::OffsetDateTime::now_utc();
    let intervals: BTreeMap<&str, Duration> = offered
        .iter()
        .map(|(id, mount)| (id.as_str(), mount.scan_interval))
        .collect();
    let jobs = ctx.jobs().map_err(|error| Problem::internal(&error))?;
    let mut due_count = 0;
    let mut full_queued: Vec<Uuid> = Vec::new();
    for (mount, config_id, last_scan_at) in rows {
        // One budget for every scan this tick queues, watched or scheduled.
        if usize::try_from(due_count).unwrap_or(usize::MAX) >= crate::watch::MAX_SCANS {
            break;
        }
        let Some(interval) = intervals.get(config_id.as_str()) else {
            continue;
        };
        let due = last_scan_at.is_none_or(|at| {
            u64::try_from((now - at).whole_seconds()).unwrap_or_default() >= interval.as_secs()
        });
        if !due {
            continue;
        }
        jobs.enqueue(&mut tx, ScanPayload::mount(mount).request())
            .await
            .map_err(JobError::into_problem)?;
        full_queued.push(mount);
        due_count += 1;
    }
    // Every tick is also the watcher's safety net: an attachment whose watcher could not
    // start (or was never armed on this process) is armed here.
    crate::watch::arm(ctx, &mut tx, &offered, seen_disarms).await?;
    // Watchers only record directories; a module cannot mint the scope a household's job
    // queue needs, so this household-scoped tick turns them into targeted scans (27.1).
    let watched: Vec<(Uuid, String, u64)> = crate::watch::pending(scope.household())
        .into_iter()
        .filter(|(mount, _, _)| !full_queued.contains(mount))
        .take(
            crate::watch::MAX_SCANS
                .saturating_sub(usize::try_from(due_count).unwrap_or(usize::MAX)),
        )
        .collect();
    for (mount, dir, _) in &watched {
        jobs.enqueue(&mut tx, ScanPayload::mount_dir(*mount, dir).request())
            .await
            .map_err(JobError::into_problem)?;
        due_count += 1;
    }
    tx.commit().await?;
    crate::watch::forget(scope.household(), &watched);
    Ok(due_count)
}

/// Reads the attachment `mount` without changing it.
async fn read_attachment(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
) -> Result<Attachment, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let row: Option<(String, Uuid, Uuid)> = sqlx::query_as(
        "SELECT m.config_id, m.folder_id, n.space_id \
         FROM m_files.mounts m JOIN m_files.nodes n \
           ON n.household_id = m.household_id AND n.id = m.folder_id \
         WHERE m.household_id = core.current_household() AND m.id = $1",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some((config_id, folder_id, space_id)) = row else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    let chain = crate::tree::Chain::load(&mut tx, folder_id)
        .await?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let depth = chain.depth();
    let space_path = chain
        .nodes()
        .iter()
        .take(chain.nodes().len().saturating_sub(1))
        .map(|node| node.name.as_str())
        .rev()
        .collect::<Vec<_>>()
        .join("/");
    tx.commit().await?;
    Ok(Attachment {
        config_id,
        folder_id,
        space_id,
        space_path,
        depth,
    })
}

/// Starts an attempt with the next generation and marks the mount `scanning`; only a
/// full attempt owns the stored report.
///
/// # Errors
///
/// `not-found` for an attachment this household does not have, `internal` otherwise.
async fn start_scan(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    full: bool,
) -> Result<i64, Problem> {
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(scope).await?;
    // The increment happens in the row, so two attempts starting together get distinct
    // generations instead of both taking the value they read.
    let generation: Option<i64> = sqlx::query_scalar(
        "UPDATE m_files.mounts SET state = 'scanning', \
           scan_generation = scan_generation + 1, \
           scan_lease_until = now() + interval '10 minutes' \
         WHERE household_id = core.current_household() AND id = $1 \
           AND state NOT IN ('unavailable', 'removal_held', 'detaching') \
           AND (scan_lease_until IS NULL OR scan_lease_until < now()) \
           AND EXISTS (SELECT 1 FROM unnest($2::text[]) allowed(value) \
             WHERE value = '*' OR value = core.current_household()::text) \
         RETURNING scan_generation",
    )
    .bind(mount)
    .bind({
        let mount_row: Option<String> = sqlx::query_scalar(
            "SELECT config_id FROM m_files.mounts WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .fetch_optional(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        let Some(config_id) = mount_row else {
            return Err(Problem::core(CoreProblem::NotFound));
        };
        if offered.get(&config_id).is_none() {
            return Err(Problem::core(CoreProblem::NotFound));
        }
        offered.households(&config_id)
    })
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(generation) = generation else {
        tx.rollback().await?;
        return Err(refusal(ctx, scope, mount).await);
    };
    if full {
        sqlx::query(
            "UPDATE m_files.mounts SET last_scan = \
               jsonb_build_object('generation', $2, 'partial', true) \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(mount)
        .bind(generation)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    }
    tx.commit().await?;
    Ok(generation)
}

/// Why `start_scan` could not take `mount`: another attempt holds its lease, or the
/// attachment is unknown or in a state no scan may start from.
async fn refusal(ctx: &ModuleCtx, scope: &TxScope, mount: Uuid) -> Problem {
    let mut tx = match ctx.begin(scope).await {
        Ok(tx) => tx,
        Err(error) => return error,
    };
    let row: Option<(String, Option<time::OffsetDateTime>)> = sqlx::query_as(
        "SELECT state, scan_lease_until FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .ok()
    .flatten();
    let _ = tx.rollback().await;
    match row {
        Some((_, Some(until))) if until > time::OffsetDateTime::now_utc() => Problem::module(
            "files",
            "scan-busy",
            StatusCode::CONFLICT,
            "A scan of this mount is already running",
        ),
        _ => Problem::core(CoreProblem::NotFound),
    }
}

/// Whether `generation` still owns `mount`'s scan.
async fn owns(tx: &mut HouseholdTx, mount: Uuid, generation: i64) -> Result<bool, Problem> {
    // The row lock is held to the transaction's commit, so a takeover (`start_scan`)
    // cannot slip between this check and the batch's writes.
    let row: Option<(i64, String)> = sqlx::query_as(
        "SELECT scan_generation, state FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(row.is_some_and(|(owns, state)| owns == generation && state == "scanning"))
}

/// The failure of a scan whose generation a newer attempt took over.
fn superseded() -> Problem {
    Problem::module(
        "files",
        "scan-superseded",
        StatusCode::CONFLICT,
        "A newer scan took over this mount",
    )
}

/// Returns `superseded` once the attempt's generation no longer owns the mount, so a stale
/// attempt cannot write or delete rows another attempt is reconciling.
async fn fence(tx: &mut HouseholdTx, batch: &Batch) -> Result<(), Problem> {
    if owns(tx, batch.mount, batch.generation).await? {
        Ok(())
    } else {
        Err(superseded())
    }
}

/// Takes the mount row's lock the way a fenced batch does, and hands back the open
/// transaction so the overlap test can hold it while a takeover starts.
#[doc(hidden)]
pub async fn hold_fence_for_test(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
) -> Result<HouseholdTx, Problem> {
    let mut tx = ctx.begin(scope).await?;
    if !owns(&mut tx, mount, generation).await? {
        tx.rollback().await?;
        return Err(superseded());
    }
    Ok(tx)
}

/// Whether `mount`'s root is still the dataset the attachment was made against: it is
/// there, it is the recorded directory, and it is not empty while rows exist (D14).
async fn root_usable(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    config: &crate::config::MountConfig,
    accepted: bool,
) -> Result<Option<FileId>, Problem> {
    let Ok(root) = crate::root_look::read_root(ctx, config).await else {
        return Ok(None);
    };
    let mut tx = ctx.begin(scope).await?;
    let stored: Option<(Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT root_dev, root_ino FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND origin = 'external' AND ext_path <> ''",
    )
    .bind(mount)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let found = root.identity;
    if let Some((Some(dev), Some(ino))) = stored {
        if !file_id::matches((dev, ino), found) {
            tx.rollback().await?;
            return Ok(None);
        }
        if (dev, ino) != found {
            record_root(&mut tx, mount, (dev, ino), found).await?;
        }
    }
    tx.commit().await?;
    // The admin accepted the root they found, empty or not.
    Ok((accepted || !root.empty || rows == 0).then_some(found))
}

/// Replaces the root's numbers `cut`, which an earlier version cut, with the exact ones.
async fn record_root(
    tx: &mut HouseholdTx,
    mount: Uuid,
    cut: FileId,
    found: FileId,
) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.mounts SET root_dev = $4, root_ino = $5 \
         WHERE household_id = core.current_household() AND id = $1 \
           AND root_dev = $2 AND root_ino = $3",
    )
    .bind(mount)
    .bind(cut.0)
    .bind(cut.1)
    .bind(found.0)
    .bind(found.1)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Whether `mount`'s root is still the recorded directory, ignoring the empty rule: a
/// targeted scan must not reconcile a replaced root (D14).
async fn root_identity_ok(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    config: &crate::config::MountConfig,
) -> Result<Option<FileId>, Problem> {
    let Ok(root) = crate::root_look::read_root(ctx, config).await else {
        return Ok(None);
    };
    let mut tx = ctx.begin(scope).await?;
    let stored: Option<(Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT root_dev, root_ino FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    let Some((Some(dev), Some(ino))) = stored else {
        return Ok(Some(root.identity));
    };
    Ok(file_id::matches((dev, ino), root.identity).then_some(root.identity))
}

/// Marks `mount` `unavailable` for this attempt, keeping every row (D14).
async fn mark_unavailable(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let updated = sqlx::query(
        "UPDATE m_files.mounts SET state = 'unavailable', \
           unavailable_since = coalesce(unavailable_since, now()), scan_lease_until = NULL \
         WHERE household_id = core.current_household() AND id = $1 \
           AND state = 'scanning' AND scan_generation = $2",
    )
    .bind(mount)
    .bind(generation)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .rows_affected();
    if updated > 0 {
        let data = serde_json::json!({"id": mount_id(mount), "state": "unavailable"});
        ctx.events()
            .map_err(|error| Problem::internal(&error))?
            .publish(
                &mut tx,
                NewEvent::new(MOUNT_UPDATED, mount_object(mount)?, data.to_string()),
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    tx.commit().await?;
    Ok(())
}

/// Holds a full scan's removals when it would delete more than 25 % and more than 100
/// rows; `true` when the removals are held (D14).
async fn hold_removals(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
    below: Option<&str>,
    baseline: i64,
    confirmed: Option<u64>,
) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let candidates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM m_files.nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND origin = 'external' AND ext_path <> '' \
           AND ($3::text IS NULL OR left(ext_path, length($3) + 1) = $3 || '/') \
           AND (ext_seen_scan IS NULL OR ext_seen_scan < $2)",
    )
    .bind(mount)
    .bind(generation)
    .bind(below)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let hold = match confirmed {
        // A confirmed run may delete exactly what was held; anything else is held again.
        Some(confirmed) => i64::try_from(confirmed).ok() != Some(candidates),
        None => candidates > 100 && candidates * 4 > baseline,
    };
    if !hold {
        tx.rollback().await?;
        return Ok(false);
    }
    tx.rollback().await?;
    mark_removal_held(ctx, scope, mount, generation, candidates, below).await?;
    Ok(true)
}

/// Marks `mount` `removal_held` with `count` removals for this attempt.
async fn mark_removal_held(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
    count: i64,
    held_scope: Option<&str>,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let updated = sqlx::query(
        "UPDATE m_files.mounts SET state = 'removal_held', held_removals = $3, \
           held_scope = $4, scan_lease_until = NULL \
         WHERE household_id = core.current_household() AND id = $1 \
           AND state = 'scanning' AND scan_generation = $2",
    )
    .bind(mount)
    .bind(generation)
    .bind(count)
    .bind(held_scope)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?
    .rows_affected();
    if updated > 0 {
        let data = serde_json::json!({
            "id": mount_id(mount),
            "state": "removal_held",
            "held_removals": count,
        });
        ctx.events()
            .map_err(|error| Problem::internal(&error))?
            .publish(
                &mut tx,
                NewEvent::new(MOUNT_UPDATED, mount_object(mount)?, data.to_string()),
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    tx.commit().await?;
    Ok(())
}

/// Whether `rel` is a mount-relative directory a scan may start at.
fn relative_dir(dir: &str) -> Result<String, Problem> {
    let path = Path::new(dir);
    if dir.is_empty()
        || dir.starts_with('/')
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(Problem::validation([FieldError::new(
            "/dir",
            "must be a relative path without `.` or `..`",
        )]));
    }
    Ok(dir.to_owned())
}

/// The error a directory the scan cannot read answers.
fn unreadable(dir: &str, error: &dyn std::fmt::Debug) -> Problem {
    tracing::warn!(dir, ?error, "mount directory unreadable");
    Problem::module(
        MODULE,
        "mount-unavailable",
        StatusCode::SERVICE_UNAVAILABLE,
        "The mount cannot be read",
    )
}

/// Walks `disk` from `start`, never following symlinks, and returns parents before their
/// children.
fn walk(
    disk: &ExternalFs,
    start: &str,
    max_depth: usize,
) -> Result<(Vec<Entry>, Counters), Problem> {
    let mut queue = VecDeque::from([(start.to_owned(), None)]);
    let mut entries = Vec::new();
    let mut counters = Counters::default();
    let mut elsewhere = BTreeSet::new();
    while let Some((dir, expected)) = queue.pop_front() {
        let Some(found) = list(disk, &dir, expected, max_depth, &mut counters)? else {
            if expected.is_none() {
                return Err(unreadable(&dir, &"another filesystem"));
            }
            counters.other_filesystems += 1;
            elsewhere.insert(dir);
            continue;
        };
        for entry in &found {
            if entry.kind == Kind::Folder {
                queue.push_back((entry.rel.clone(), Some((entry.dev, entry.ino))));
            }
        }
        entries.extend(found);
    }
    entries.retain(|entry| !elsewhere.contains(&entry.rel));
    Ok((entries, counters))
}

/// The entries of the folder `dir`, by name; `None` when another filesystem is mounted on
/// it. It lists the folder it opened, which must be the one its parent's listing named
/// (`expected`): one that was swapped since, also for a link, fails the scan, which then
/// removes nothing.
fn list(
    disk: &ExternalFs,
    dir: &str,
    expected: Option<FileId>,
    max_depth: usize,
    counters: &mut Counters,
) -> Result<Option<Vec<Entry>>, Problem> {
    let failed = |error: Errno| unreadable(dir, &error);
    let Some(folder) = disk.folder(dir).map_err(|error| unreadable(dir, &error))? else {
        return Ok(None);
    };
    let opened = file_id::of_stat(&fstat(&folder).map_err(failed)?);
    if expected.is_some_and(|expected| expected != opened) {
        return Err(unreadable(dir, &"replaced during the scan"));
    }
    let mut found = Vec::new();
    for entry in Dir::read_from(&folder).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        let name = entry.file_name();
        if matches!(name.to_bytes(), b"." | b"..") {
            continue;
        }
        let Ok(text) = name.to_str() else {
            counters.invalid_names += 1;
            continue;
        };
        let stat = statat(&folder, name, AtFlags::SYMLINK_NOFOLLOW).map_err(failed)?;
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::Directory => Kind::Folder,
            FileType::RegularFile => Kind::File,
            FileType::Symlink => {
                counters.symlinks += 1;
                continue;
            }
            _ => {
                counters.special += 1;
                continue;
            }
        };
        let entry = Entry::new(dir, text.to_owned(), kind, &stat);
        if kind == Kind::Folder && disk.leaves(entry.dev) {
            counters.other_filesystems += 1;
        } else if components(&entry.rel) > max_depth {
            counters.too_deep += 1;
        } else {
            found.push(entry);
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Some(found))
}

/// The walk's skip counts.
#[derive(Debug, Default)]
struct Counters {
    symlinks: u64,
    special: u64,
    other_filesystems: u64,
    invalid_names: u64,
    too_deep: u64,
}

/// One host entry of a scan.
struct Entry {
    /// The mount-relative path, `/`-joined.
    rel: String,
    name: String,
    kind: Kind,
    size: i64,
    dev: i64,
    ino: i64,
    mtime_ns: i64,
}

impl Entry {
    fn new(dir: &str, name: String, kind: Kind, stat: &Stat) -> Self {
        let rel = if dir.is_empty() {
            name.clone()
        } else {
            format!("{dir}/{name}")
        };
        let size = if kind == Kind::File { stat.st_size } else { 0 };
        let (dev, ino) = file_id::of_stat(stat);
        Self {
            rel,
            name,
            kind,
            size,
            dev,
            ino,
            mtime_ns: nanoseconds(
                stat.st_mtime,
                i64::try_from(stat.st_mtime_nsec).unwrap_or_default(),
            ),
        }
    }
}

impl Entry {
    /// What a missing item is found again by.
    fn place(&self) -> (String, &'static str) {
        (self.rel.clone(), self.kind.segment())
    }
}

/// The number of path components of a mount-relative path.
fn components(rel: &str) -> usize {
    rel.split('/').count()
}

/// Whether the attachment `mount` has an external folder row at `path`; a file row there
/// means a targeted scan must reconcile the whole mount instead.
async fn known(ctx: &ModuleCtx, scope: &TxScope, mount: Uuid, path: &str) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let found: Option<bool> = sqlx::query_scalar(
        "SELECT true FROM m_files.nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 AND ext_path = $2 \
           AND kind = 'folder'",
    )
    .bind(mount)
    .bind(path)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(found.is_some_and(|found| found))
}

/// The mount-relative parent of `rel`, `""` at the root.
fn parent_of(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// One external row a scan compares against.
struct Row {
    id: Uuid,
    kind: Kind,
    path: String,
    parent_id: Option<Uuid>,
    dev: i64,
    ino: i64,
    mtime_ns: i64,
    size: i64,
    content_version: i64,
    version: i64,
}

/// `(ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size,
/// content_version, version)`.
type RowTuple = (
    String,
    Uuid,
    String,
    Option<Uuid>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    i64,
    i64,
    i64,
);

/// `(ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size,
/// content_version, version)`.
type DeleteTuple = (
    String,
    Uuid,
    String,
    Option<Uuid>,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    i64,
    i64,
    i64,
);

/// The rows the scan compares against.
struct Rows<'a> {
    by_path: &'a BTreeMap<String, Row>,
    walked: &'a BTreeSet<String>,
    by_inode: BTreeMap<(i64, i64), Vec<&'a Row>>,
    claimed: Mutex<BTreeSet<Uuid>>,
}

impl<'a> Rows<'a> {
    fn new(by_path: &'a BTreeMap<String, Row>, walked: &'a BTreeSet<String>) -> Self {
        let mut by_inode: BTreeMap<(i64, i64), Vec<&'a Row>> = BTreeMap::new();
        for row in by_path.values() {
            by_inode.entry((row.dev, row.ino)).or_default().push(row);
        }
        Self {
            by_path,
            walked,
            by_inode,
            claimed: Mutex::new(BTreeSet::new()),
        }
    }

    /// The row `entry` continues, if its filesystem identity is unchanged: same kind,
    /// device, inode, size and modification time, and its old path is gone.
    fn candidate(&self, entry: &Entry) -> Option<&'a Row> {
        if entry.ino == 0 {
            return None;
        }
        self.by_inode
            .get(&(entry.dev, entry.ino))?
            .iter()
            .copied()
            .find(|row| {
                row.kind == entry.kind
                    && (row.kind == Kind::Folder
                        || (row.size == entry.size && row.mtime_ns == entry.mtime_ns))
                    && !self.walked.contains(&row.path)
            })
    }

    /// Whether `id` is still free as a move candidate; the first claim wins.
    fn claim(&self, id: Uuid) -> bool {
        self.claimed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id)
    }
}

/// What one batch reads: the rows, the paths the walk saw, the folder ids and what is missing.
struct View<'a> {
    rows: &'a Rows<'a>,
    dirs: &'a BTreeMap<String, Uuid>,
    missing: &'a ByPath,
}

/// What every batch of one scan writes.
struct Batch {
    mount: Uuid,
    mount_gid: String,
    config_id: String,
    space_id: Uuid,
    space_path: String,
    generation: i64,
    /// Descendants a folder move already reconciled by prefix, by their new path.
    silent: Mutex<BTreeMap<String, Uuid>>,
}

async fn rows(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    start: &str,
) -> Result<BTreeMap<String, Row>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<RowTuple> = sqlx::query_as(
        "SELECT ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size, \
               content_version, version FROM m_files.nodes \
             WHERE household_id = core.current_household() AND mount_id = $1 \
               AND origin = 'external' \
               AND ($2 = '' OR ext_path = $2 OR left(ext_path, length($2) + 1) = $2 || '/')",
    )
    .bind(mount)
    .bind(start)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    rows.into_iter()
        .map(
            |(path, id, kind, parent_id, dev, ino, mtime_ns, size, content_version, version)| {
                Ok((
                    path.clone(),
                    Row {
                        id,
                        kind: Kind::parse(&kind)?,
                        path,
                        parent_id,
                        dev: dev.unwrap_or_default(),
                        ino: ino.unwrap_or_default(),
                        mtime_ns: mtime_ns.unwrap_or_default(),
                        size,
                        content_version,
                        version,
                    },
                ))
            },
        )
        .collect()
}

/// Reconciles one directory's children with the rows and publishes their events.
async fn write_children(
    ctx: &ModuleCtx,
    scope: &TxScope,
    batch: &Batch,
    parent_id: Uuid,
    children: &[&Entry],
    view: &View<'_>,
    report: &mut Report,
) -> Result<(), Problem> {
    // The server admin may have withdrawn the folder while the scan ran.
    if crate::mounts::allowed_spec(ctx, scope.household(), &batch.config_id)
        .await?
        .is_none()
    {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let mut tx = ctx.begin(scope).await?;
    if let Err(error) = fence(&mut tx, batch).await {
        tx.rollback().await?;
        return Err(error);
    }
    // Who moves the attached folder holds its row and waits for the permissions. This batch
    // changes permissions too, and the row at its end.
    lock_nodes(&mut tx, &[parent_id]).await?;
    let mut changes = Vec::new();
    for entry in children {
        if batch
            .silent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains_key(&entry.rel)
        {
            continue;
        }
        let row = view.rows.by_path.get(&entry.rel);
        match row {
            Some(row) => {
                if changed(row, entry) {
                    update_content(ctx, &mut tx, entry, row, batch).await?;
                    report.updated += 1;
                    changes.push((gid(entry.kind, row.id)?, ChangeKind::Updated));
                } else {
                    touch(&mut tx, entry, row.id, batch.generation).await?;
                }
            }
            None => {
                // The same inode at a path the walk no longer saw: the entry moved.
                if let Some(row) = moved(view.rows, entry) {
                    if entry.kind == Kind::Folder {
                        // Reconcile children first. If this batch is interrupted, the
                        // still-old folder path lets the next scan resume the prefix move.
                        reconcile_folder_descendants(ctx, scope, batch, &row.path, &entry.rel)
                            .await?;
                    }
                    move_row(ctx, &mut tx, scope, entry, row, parent_id, batch).await?;
                    report.moved += 1;
                    changes.push((gid(entry.kind, row.id)?, ChangeKind::Updated));
                } else if let Some(missing) = view.missing.get(&entry.place()) {
                    restore(ctx, &mut tx, scope, batch, entry, parent_id, missing).await?;
                    report.created += 1;
                    changes.push((gid(entry.kind, missing.id)?, ChangeKind::Created));
                } else {
                    let id = view
                        .dirs
                        .get(&entry.rel)
                        .copied()
                        .unwrap_or_else(Uuid::now_v7);
                    insert(ctx, &mut tx, scope, batch, entry, parent_id, id).await?;
                    report.created += 1;
                    changes.push((gid(entry.kind, id)?, ChangeKind::Created));
                }
            }
        }
    }
    mark_seen(&mut tx, parent_id, batch.generation).await?;
    if !changes.is_empty() {
        let root = crate::changes::root_of(&mut tx, batch.space_id).await?;
        for page in changes.chunks(crate::changes::MAX_PER_TRANSACTION) {
            crate::changes::record(ctx, &mut tx, root, page).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

/// Rewrites a moved folder's descendants in bounded transactions without child events.
async fn reconcile_folder_descendants(
    ctx: &ModuleCtx,
    scope: &TxScope,
    batch: &Batch,
    old: &str,
    new: &str,
) -> Result<(), Problem> {
    loop {
        let mut tx = ctx.begin(scope).await?;
        // No fence here: this runs inside `write_children`'s transaction, which already
        // holds the mount row lock; taking it again in this nested transaction would
        // deadlock against the caller.
        let rows: Vec<(String, Uuid)> = sqlx::query_as(
            "WITH descendants AS ( \
               SELECT id, ext_path FROM m_files.nodes \
               WHERE household_id = core.current_household() AND mount_id = $1 \
                 AND left(ext_path, length($2) + 1) = $2 || '/' \
                 AND ext_seen_scan IS DISTINCT FROM $4 \
               ORDER BY ext_path LIMIT $5 FOR UPDATE \
             ), updated AS ( \
               UPDATE m_files.nodes n SET \
                 ext_path = $3 || substr(d.ext_path, length($2) + 1), ext_seen_scan = $4 \
               FROM descendants d WHERE n.household_id = core.current_household() \
                 AND n.id = d.id RETURNING n.ext_path, n.id \
             ) SELECT ext_path, id FROM updated",
        )
        .bind(batch.mount)
        .bind(old)
        .bind(new)
        .bind(batch.generation)
        .bind(i64::try_from(BATCH).unwrap_or(499))
        .fetch_all(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
        tx.commit().await?;
        if rows.is_empty() {
            return Ok(());
        }
        batch
            .silent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(rows);
    }
}

/// Whether a file's content differs from its row. Numbers an earlier version cut are no
/// difference: [`touch`] then records the exact ones.
fn changed(row: &Row, entry: &Entry) -> bool {
    entry.kind == Kind::File
        && (row.size != entry.size
            || row.mtime_ns != entry.mtime_ns
            || !file_id::matches((row.dev, row.ino), (entry.dev, entry.ino)))
}

/// The row whose inode appears at `entry`'s path, when its old path is gone.
fn moved<'a>(rows: &Rows<'a>, entry: &Entry) -> Option<&'a Row> {
    let row = rows.candidate(entry)?;
    rows.claim(row.id).then_some(row)
}

/// Inserts the row of `entry` and publishes its `created` event.
async fn insert(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    batch: &Batch,
    entry: &Entry,
    parent_id: Uuid,
    id: Uuid,
) -> Result<(), Problem> {
    let media_type = (entry.kind == Kind::File).then(|| media_type(&entry.name));
    let (version, content_version): (i64, i64) = sqlx::query_as(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
           origin, mount_id, ext_path, ext_dev, ext_ino, ext_mtime_ns, ext_seen_scan, size, \
           media_type) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, 'external', $7, $8, $9, \
           $10, $11, $12, $13, $14) RETURNING version, content_version",
    )
    .bind(id)
    .bind(entry.kind.segment())
    .bind(batch.space_id)
    .bind(parent_id)
    .bind(&entry.name)
    .bind(name_key(&entry.name))
    .bind(batch.mount)
    .bind(&entry.rel)
    .bind(entry.dev)
    .bind(entry.ino)
    .bind(entry.mtime_ns)
    .bind(batch.generation)
    .bind(entry.size)
    .bind(&media_type)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    ctx.authz()?
        .write_scoped(
            tx,
            scope,
            &[TupleWrite::permanent(TupleKey::new(
                object(entry.kind, id),
                "parent",
                SubjectRef::new("files/folder", parent_id),
            ))],
            &[],
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    let verb = match entry.kind {
        Kind::File => FILE_CREATED,
        Kind::Folder => FOLDER_CREATED,
    };
    let payload = data(batch, entry, id, &entry.rel, parent_id, content_version);
    publish(ctx, tx, verb, entry.kind, id, version, &payload).await
}

/// Brings a missing item back with its id and publishes `restored`, then `updated` if the
/// disk has other content than before.
async fn restore(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    batch: &Batch,
    entry: &Entry,
    parent_id: Uuid,
    missing: &Missing,
) -> Result<(), Problem> {
    let id = missing.id;
    let row = Row {
        id,
        kind: entry.kind,
        path: entry.rel.clone(),
        parent_id: Some(parent_id),
        dev: missing.ext_dev,
        ino: missing.ext_ino,
        mtime_ns: missing.ext_mtime_ns,
        size: missing.size,
        content_version: missing.content_version,
        version: missing::restore(tx, id, batch.space_id, parent_id, &entry.name).await?,
    };
    if missing.parent_id != parent_id {
        let parent = |folder| {
            TupleKey::new(
                object(entry.kind, id),
                "parent",
                SubjectRef::new("files/folder", folder),
            )
        };
        ctx.authz()?
            .write_scoped(
                tx,
                scope,
                &[TupleWrite::permanent(parent(parent_id))],
                &[parent(missing.parent_id)],
            )
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    let payload = data(batch, entry, id, &entry.rel, parent_id, row.content_version);
    let verb = events::verb(entry.kind, Verb::Restored);
    publish(ctx, tx, verb, entry.kind, id, row.version, &payload).await?;
    if changed(&row, entry) {
        update_content(ctx, tx, entry, &row, batch).await
    } else {
        touch(tx, entry, id, batch.generation).await
    }
}

/// Bumps a file's `content_version` after it changed on the host.
async fn update_content(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    entry: &Entry,
    row: &Row,
    batch: &Batch,
) -> Result<(), Problem> {
    let (version, content_version): (i64, i64) = sqlx::query_as(
        "UPDATE m_files.nodes SET content_version = core.next_version(content_version), \
           version = core.next_version(version), \
           size = $2, ext_dev = $3, ext_ino = $4, ext_mtime_ns = $5, ext_seen_scan = $6, \
           media_type = $7, \
           modified_at = now() \
         WHERE household_id = core.current_household() AND id = $1 \
         RETURNING version, content_version",
    )
    .bind(row.id)
    .bind(entry.size)
    .bind(entry.dev)
    .bind(entry.ino)
    .bind(entry.mtime_ns)
    .bind(batch.generation)
    .bind(media_type(&entry.name))
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut payload = data(
        batch,
        entry,
        row.id,
        &entry.rel,
        row.parent_id.unwrap_or_default(),
        content_version,
    );
    payload["changed"] = serde_json::json!(["content"]);
    publish(ctx, tx, FILE_UPDATED, entry.kind, row.id, version, &payload).await
}

/// Records the entry's size, inode and mtime without a content change.
async fn touch(
    tx: &mut HouseholdTx,
    entry: &Entry,
    id: Uuid,
    generation: i64,
) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.nodes SET ext_dev = $2, ext_ino = $3, ext_mtime_ns = $4, size = $5, \
           ext_seen_scan = greatest(coalesce(ext_seen_scan, $6), $6) \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .bind(entry.dev)
    .bind(entry.ino)
    .bind(entry.mtime_ns)
    .bind(entry.size)
    .bind(generation)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Moves `row` to `entry`'s path and publishes `moved`.
async fn move_row(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    entry: &Entry,
    row: &Row,
    parent_id: Uuid,
    batch: &Batch,
) -> Result<(), Problem> {
    let media_type = (entry.kind == Kind::File).then(|| media_type(&entry.name));
    let version: i64 = sqlx::query_scalar(
        "UPDATE m_files.nodes SET ext_path = $2, parent_id = $3, name = $4, name_key = $5, \
           ext_dev = $6, ext_ino = $7, ext_mtime_ns = $8, size = $9, ext_seen_scan = $10, \
           media_type = $11, version = core.next_version(version), modified_at = now() \
         WHERE household_id = core.current_household() AND id = $1 \
         RETURNING version",
    )
    .bind(row.id)
    .bind(&entry.rel)
    .bind(parent_id)
    .bind(&entry.name)
    .bind(name_key(&entry.name))
    .bind(entry.dev)
    .bind(entry.ino)
    .bind(entry.mtime_ns)
    .bind(entry.size)
    .bind(batch.generation)
    .bind(&media_type)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let add = [TupleWrite::permanent(TupleKey::new(
        object(entry.kind, row.id),
        "parent",
        SubjectRef::new("files/folder", parent_id),
    ))];
    let remove = [TupleKey::new(
        object(entry.kind, row.id),
        "parent",
        SubjectRef::new("files/folder", row.parent_id.unwrap_or(batch.space_id)),
    )];
    let (add, remove): (&[TupleWrite], &[TupleKey]) = if row.parent_id == Some(parent_id) {
        (&[], &[])
    } else {
        (&add, &remove)
    };
    ctx.authz()?
        .write_scoped(tx, scope, add, remove)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let verb = match entry.kind {
        Kind::File => FILE_MOVED,
        Kind::Folder => FOLDER_MOVED,
    };
    let mut payload = data(
        batch,
        entry,
        row.id,
        &entry.rel,
        parent_id,
        row.content_version,
    );
    let old_path = space_relative_path(&batch.space_path, &row.path);
    payload["from"] = serde_json::json!(old_path);
    payload["old_path"] = serde_json::json!(old_path);
    payload["old_parent"] = serde_json::json!(format!(
        "stube:files:folder:{}",
        row.parent_id.unwrap_or_default()
    ));
    publish(ctx, tx, verb, entry.kind, row.id, version, &payload).await
}

/// Takes `row` out of the tree, as missing, and publishes `trashed`. Its permissions stay: it
/// may come back.
async fn remove_row(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    row: &Row,
    batch: &Batch,
) -> Result<(), Problem> {
    let version = missing::hide(tx, row.id).await?;
    let entry = Entry {
        rel: row.path.clone(),
        name: row.path.rsplit('/').next().unwrap_or_default().to_owned(),
        kind: row.kind,
        size: row.size,
        dev: row.dev,
        ino: row.ino,
        mtime_ns: row.mtime_ns,
    };
    let mut payload = data(
        batch,
        &entry,
        row.id,
        &row.path,
        row.parent_id.unwrap_or_default(),
        row.content_version,
    );
    payload["live"] = serde_json::json!(false);
    let verb = events::verb(row.kind, Verb::Trashed);
    publish(ctx, tx, verb, row.kind, row.id, version, &payload).await
}

/// Takes out the rows the walk did not see: all external rows for a full scan, the walked
/// directory's rows for a targeted one, deepest first.
async fn remove_unseen(
    ctx: &ModuleCtx,
    scope: &TxScope,
    batch: &Batch,
    below: Option<&str>,
) -> Result<u64, Problem> {
    let (query, how) = match below {
        Some(prefix) => (
            "SELECT ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size, \
               content_version, version FROM m_files.nodes \
              WHERE household_id = core.current_household() AND mount_id = $1 \
                AND origin = 'external' AND ext_path <> $2 \
                AND left(ext_path, length($2) + 1) = $2 || '/' \
                AND (ext_seen_scan IS NULL OR ext_seen_scan < $3) \
              ORDER BY length(ext_path) DESC, ext_path DESC LIMIT $4",
            DeleteScope::UnseenBelow(prefix),
        ),
        None => (
            "SELECT ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size, \
               content_version, version FROM m_files.nodes \
              WHERE household_id = core.current_household() AND mount_id = $1 \
                AND origin = 'external' AND ext_path <> '' \
                AND (ext_seen_scan IS NULL OR ext_seen_scan < $2) \
              ORDER BY length(ext_path) DESC, ext_path DESC LIMIT $3",
            DeleteScope::Unseen,
        ),
    };
    delete_rows(ctx, scope, batch, query, how).await
}

/// Takes out `path`'s rows and those below it, deepest first; a replaced folder's
/// descendants must go before the folder or the parent foreign key refuses.
async fn remove_subtree(
    ctx: &ModuleCtx,
    scope: &TxScope,
    batch: &Batch,
    path: &str,
) -> Result<u64, Problem> {
    delete_rows(
        ctx,
        scope,
        batch,
        "SELECT ext_path, id, kind, parent_id, ext_dev, ext_ino, ext_mtime_ns, size, \
           content_version, version FROM m_files.nodes \
          WHERE household_id = core.current_household() AND mount_id = $1 \
            AND origin = 'external' \
            AND (ext_path = $2 OR left(ext_path, length($2) + 1) = $2 || '/') \
          ORDER BY length(ext_path) DESC, ext_path DESC LIMIT $3",
        DeleteScope::Subtree(path),
    )
    .await
}

/// What [`delete_rows`] deletes.
#[derive(Clone, Copy)]
enum DeleteScope<'a> {
    /// Every row the generation did not stamp.
    Unseen,
    /// The rows below a walked directory the generation did not stamp.
    UnseenBelow(&'a str),
    /// A path and everything below it, whatever the generation.
    Subtree(&'a str),
}

/// Takes out the rows `query` selects, at most [`BATCH`] per transaction, with their
/// `trashed` events and change records. `query` binds the mount, then the scope
/// value, then the generation for `UnseenBelow`, then the limit.
async fn delete_rows(
    ctx: &ModuleCtx,
    scope: &TxScope,
    batch: &Batch,
    query: &'static str,
    how: DeleteScope<'_>,
) -> Result<u64, Problem> {
    let mut deleted = 0;
    loop {
        let mut tx = ctx.begin(scope).await?;
        if let Err(error) = fence(&mut tx, batch).await {
            tx.rollback().await?;
            return Err(error);
        }
        let request = sqlx::query_as::<_, DeleteTuple>(query).bind(batch.mount);
        let request = match how {
            DeleteScope::Unseen => request.bind(batch.generation),
            DeleteScope::UnseenBelow(prefix) => request.bind(prefix).bind(batch.generation),
            DeleteScope::Subtree(path) => request.bind(path),
        };
        let rows: Vec<DeleteTuple> = request
            .bind(i64::try_from(BATCH).unwrap_or(499))
            .fetch_all(tx.conn())
            .await
            .map_err(|error| Problem::internal(&error))?;
        if rows.is_empty() {
            tx.commit().await?;
            return Ok(deleted);
        }
        let mut changes = Vec::new();
        for (path, id, kind, parent_id, dev, ino, mtime_ns, size, content_version, version) in rows
        {
            let kind = Kind::parse(&kind)?;
            let row = Row {
                id,
                kind,
                path,
                parent_id,
                dev: dev.unwrap_or_default(),
                ino: ino.unwrap_or_default(),
                mtime_ns: mtime_ns.unwrap_or_default(),
                size,
                content_version,
                version,
            };
            remove_row(ctx, &mut tx, &row, batch).await?;
            changes.push((gid(kind, id)?, ChangeKind::Destroyed));
            deleted += 1;
        }
        let root = crate::changes::root_of(&mut tx, batch.space_id).await?;
        for page in changes.chunks(crate::changes::MAX_PER_TRANSACTION) {
            crate::changes::record(ctx, &mut tx, root, page).await?;
        }
        tx.commit().await?;
    }
}

/// Settles the attachment after a walk: `ready`, the report as `last_scan`, and
/// `mount.updated`.
async fn finish(
    ctx: &ModuleCtx,
    scope: &TxScope,
    mount: Uuid,
    generation: i64,
    report: &Report,
    full: bool,
) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let mut scan = serde_json::to_value(report).map_err(|error| Problem::internal(&error))?;
    if let Some(scan) = scan.as_object_mut() {
        scan.insert("generation".to_owned(), generation.into());
        scan.insert("partial".to_owned(), false.into());
    }
    let stored = serde_json::to_string(&scan).map_err(|error| Problem::internal(&error))?;
    // `scan_interval` schedules full scans, so a targeted scan only clears the state.
    let updated = if full {
        sqlx::query(
            "UPDATE m_files.mounts SET state = 'ready', scan_lease_until = NULL, \
               last_scan_at = now(), last_scan = $2::jsonb \
             WHERE household_id = core.current_household() AND id = $1 \
               AND scan_generation = $3 AND state = 'scanning'",
        )
        .bind(mount)
        .bind(&stored)
        .bind(generation)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?
        .rows_affected()
    } else {
        sqlx::query(
            "UPDATE m_files.mounts SET state = 'ready', scan_lease_until = NULL \
             WHERE household_id = core.current_household() AND id = $1 \
               AND scan_generation = $2 AND state = 'scanning'",
        )
        .bind(mount)
        .bind(generation)
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?
        .rows_affected()
    };
    if updated == 0 {
        tx.commit().await?;
        return Ok(());
    }
    let data = serde_json::json!({"id": mount_id(mount), "state": "ready", "scan": scan});
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(
            &mut tx,
            NewEvent::new(MOUNT_UPDATED, mount_object(mount)?, data.to_string()),
        )
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(())
}

/// Marks the row `id` seen in `generation`.
async fn mark_seen(tx: &mut HouseholdTx, id: Uuid, generation: i64) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE m_files.nodes SET ext_seen_scan = $2 \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .bind(generation)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// The `created`/`moved`/`deleted` data of an external node (files-sync requirement).
fn data(
    batch: &Batch,
    entry: &Entry,
    id: Uuid,
    path: &str,
    parent_id: Uuid,
    content_version: i64,
) -> serde_json::Value {
    let path = space_relative_path(&batch.space_path, path);
    serde_json::json!({
        "id": global_id(entry.kind, id),
        "space": batch.space_id,
        "parent": format!("stube:files:folder:{parent_id}"),
        "name": entry.name,
        "path": path,
        "media_type": (entry.kind == Kind::File).then(|| media_type(&entry.name)),
        "size": entry.size,
        "modified_at": time::OffsetDateTime::from_unix_timestamp_nanos(
            i128::from(entry.mtime_ns)
        ).ok().and_then(|at| at.format(&time::format_description::well_known::Rfc3339).ok()),
        "origin": "external",
        "blake3": serde_json::Value::Null,
        "mount": batch.mount_gid,
        "content_version": content_version,
        "live": true,
        "changed": [],
    })
}

fn space_relative_path(prefix: &str, path: &str) -> String {
    match (prefix.is_empty(), path.is_empty()) {
        (true, _) => path.to_owned(),
        (_, true) => prefix.to_owned(),
        _ => format!("{prefix}/{path}"),
    }
}

/// Publishes `type_` about the node and returns.
async fn publish(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    kind: Kind,
    id: Uuid,
    version: i64,
    payload: &serde_json::Value,
) -> Result<(), Problem> {
    let mut event = NewEvent::new(type_, gid(kind, id)?, payload.to_string());
    if version > 0 {
        event = event.subject_version(version);
    }
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(tx, event)
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// The object reference of an external node.
fn object(kind: Kind, id: Uuid) -> ObjectRef {
    ObjectRef::new(kind.type_name(), id)
}

/// `stube:files:<kind>:<uuid>` parsed.
fn gid(kind: Kind, id: Uuid) -> Result<GlobalId, Problem> {
    global_id(kind, id)
        .parse()
        .map_err(|error| Problem::internal(&error))
}

/// `stube:files:mount:<uuid>`.
fn mount_id(mount: Uuid) -> String {
    format!("stube:files:mount:{mount}")
}

/// `stube:files:mount:<uuid>` parsed.
fn mount_object(mount: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts(MODULE, "mount", mount).map_err(|error| Problem::internal(&error))
}

/// The media type of a file from its name; an unknown extension is `octet-stream`.
fn media_type(name: &str) -> String {
    mime_guess::from_path(name)
        .first_or_octet_stream()
        .to_string()
}

const fn nanoseconds(seconds: i64, rest: i64) -> i64 {
    seconds.saturating_mul(1_000_000_000).saturating_add(rest)
}

pub(crate) fn modified_ns(metadata: &std::fs::Metadata) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        nanoseconds(metadata.mtime(), metadata.mtime_nsec())
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `media/album/song.txt` on an opened mount, and `outside/secret.txt` beside it.
    fn disk() -> (tempfile::TempDir, std::path::PathBuf, ExternalFs) {
        let dir = tempfile::tempdir().unwrap();
        let top = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(top.join("media/album")).unwrap();
        std::fs::create_dir(top.join("outside")).unwrap();
        std::fs::write(top.join("media/album/song.txt"), b"song").unwrap();
        std::fs::write(top.join("outside/secret.txt"), b"secret").unwrap();
        let disk = ExternalFs::open(&top.join("media"), None, true).unwrap();
        (dir, top, disk)
    }

    #[test]
    fn a_folder_swapped_for_a_link_during_a_scan_lists_nothing_outside() {
        let (_dir, top, disk) = disk();
        let mut counters = Counters::default();
        let found = list(&disk, "", None, 32, &mut counters).unwrap().unwrap();
        let album = &found[0];
        assert_eq!(album.rel, "album");

        std::fs::rename(top.join("media/album"), top.join("media/old")).unwrap();
        std::os::unix::fs::symlink(top.join("outside"), top.join("media/album")).unwrap();

        let expected = Some((album.dev, album.ino));
        assert!(list(&disk, "album", expected, 32, &mut counters).is_err());
        assert!(list(&disk, "album", None, 32, &mut counters).is_err());
    }

    #[test]
    fn a_folder_swapped_for_another_during_a_scan_is_not_listed() {
        let (_dir, top, disk) = disk();
        let mut counters = Counters::default();
        let found = list(&disk, "", None, 32, &mut counters).unwrap().unwrap();
        let expected = Some((found[0].dev, found[0].ino));

        std::fs::rename(top.join("media/album"), top.join("media/old")).unwrap();
        std::fs::rename(top.join("outside"), top.join("media/album")).unwrap();

        assert!(list(&disk, "album", expected, 32, &mut counters).is_err());
    }

    /// The scan stays in the root it opened when another folder takes its place.
    #[test]
    fn a_root_swapped_during_a_scan_is_not_left() {
        let (_dir, top, disk) = disk();
        std::fs::rename(top.join("media"), top.join("old")).unwrap();
        std::os::unix::fs::symlink(top.join("outside"), top.join("media")).unwrap();
        let (entries, _) = walk(&disk, "", 32).unwrap();
        let found: Vec<&str> = entries.iter().map(|entry| entry.rel.as_str()).collect();
        assert_eq!(found, ["album", "album/song.txt"]);
    }

    #[test]
    fn a_number_cut_by_an_earlier_version_is_no_change() {
        let (dev, ino) = file_id::stored(7, u64::MAX - 5);
        let entry = Entry {
            rel: "song.txt".to_owned(),
            name: "song.txt".to_owned(),
            kind: Kind::File,
            size: 4,
            dev,
            ino,
            mtime_ns: 1,
        };
        let row = |ino, mtime_ns| Row {
            path: "song.txt".to_owned(),
            id: Uuid::nil(),
            kind: Kind::File,
            parent_id: None,
            dev: 7,
            ino,
            mtime_ns,
            size: 4,
            content_version: 1,
            version: 1,
        };
        assert!(!changed(&row(i64::MAX, 1), &entry));
        assert!(!changed(&row(ino, 1), &entry));
        // Another file, and the same one after a write.
        assert!(changed(&row(ino - 1, 1), &entry));
        assert!(changed(&row(i64::MAX, 2), &entry));
    }
}
