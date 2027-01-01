//! Modules that an instance administrator installs from a release on GitHub (change
//! `module-installation`). A job fetches and checks the version that was asked for.

mod api;
pub mod command;
mod github;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use stube_db::module_packages::{self as packages, Checked, State};
use stube_db::{Db, DbError};
use stube_jobs::KindRegistry;
use stube_sdk::http_outbound::HttpOutbound;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome};
use stube_sdk::{
    BoxFuture, CORE_ID, Contributions, CoreProblem, Module, ModuleError, Problem, RegistryError,
    semver,
};
use stube_wasm::{Host, Limits, Package};
use uuid::Uuid;

pub use github::HOSTS;
use github::{Release, release};

use crate::server::{self, LoadError};
use crate::wasm_modules::AtStart;

/// The instance job that fetches and checks one version.
pub const FETCH_JOB: &str = "core.modules.fetch";

/// The job's queue, which only the server may run: a worker does not know which modules the
/// server loaded.
pub const QUEUE: &str = "core-modules";

/// How often GitHub is asked before the version fails. Even with the shortest delays between
/// them they span more than the hour after which GitHub answers again.
pub const ATTEMPTS: u32 = 5;

/// What a new module has to fit beside.
pub struct Beside {
    /// Makes the modules that this server runs.
    pub modules: Box<dyn Fn() -> Vec<Box<dyn Module>> + Send + Sync>,
    /// The IDs of modules that the operator installed and that cannot run.
    pub claimed: Vec<String>,
}

impl Beside {
    /// Whether one of these modules has `id`.
    fn has(&self, id: &str) -> bool {
        self.claimed.iter().any(|claimed| claimed == id)
            || (self.modules)()
                .iter()
                .any(|module| module.manifest().id == id)
    }
}

impl std::fmt::Debug for Beside {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Beside").finish_non_exhaustive()
    }
}

/// Why a version cannot be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Failure {
    /// GitHub gave no usable answer.
    Unreachable,
    /// GitHub wants fewer requests.
    Busy,
    /// There is no such public repository.
    NoRepository,
    /// The repository has no release of this version.
    NoRelease,
    /// The author can still change the release.
    Changeable,
    /// The release lacks one of the two files.
    NoFile,
    /// A file is larger than allowed.
    TooLarge,
    /// A file is not the one that GitHub describes.
    Digest,
    /// `module.toml` names another version.
    OtherVersion,
    /// The module's ID is not a valid one.
    Id,
    /// Versions from another repository were approved for the module.
    OtherPublisher,
    /// Another module of this server has the ID.
    Taken,
    /// The server ended while it checked the version.
    Interrupted,
    /// The operator switched off installing.
    Off,
    /// The module cannot run on this server.
    Unfit(String),
}

impl Failure {
    const fn code(&self) -> &'static str {
        match self {
            Self::Unreachable => "github-unreachable",
            Self::Busy => "github-busy",
            Self::NoRepository => "repository-not-found",
            Self::NoRelease => "release-not-found",
            Self::Changeable => "release-changeable",
            Self::NoFile => "file-missing",
            Self::TooLarge => "file-too-large",
            Self::Digest => "digest-mismatch",
            Self::OtherVersion => "version-mismatch",
            Self::Id => "id-invalid",
            Self::Taken => "id-taken",
            Self::OtherPublisher => "other-publisher",
            Self::Interrupted => "check-interrupted",
            Self::Off => "installing-off",
            Self::Unfit(_) => "cannot-run",
        }
    }

    /// For the author. It may quote their file, so it stays short, and has no NUL, which
    /// PostgreSQL does not store.
    fn detail(&self) -> Option<String> {
        match self {
            Self::Unfit(reason) => Some(reason.chars().filter(|c| *c != '\0').take(500).collect()),
            _ => None,
        }
    }

    const fn may_pass(&self) -> bool {
        matches!(self, Self::Unreachable | Self::Busy)
    }

    fn unfit(reason: impl std::fmt::Display) -> Self {
        Self::Unfit(format!("{reason:#}"))
    }
}

/// What it takes to install a module.
pub struct Installer {
    /// Fetches the releases; it should reach only [`HOSTS`].
    pub outbound: Arc<dyn HttpOutbound>,
    /// Makes the modules that each version is checked beside.
    pub beside: Arc<Beside>,
}

impl std::fmt::Debug for Installer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Installer").finish_non_exhaustive()
    }
}

struct Services {
    db: Db,
    installer: Option<Installer>,
    at_start: AtStart,
}

/// What the routes and the job work with, filled once the database is there.
#[derive(Clone, Default)]
pub struct ApiHandle(Arc<OnceLock<Services>>);

impl std::fmt::Debug for ApiHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiHandle").finish_non_exhaustive()
    }
}

impl ApiHandle {
    /// Opens the routes. Without an installer they only list and discard. `at_start` is what
    /// this process did with the approved versions.
    pub fn set(&self, db: Db, installer: Option<Installer>, at_start: AtStart) {
        let _ = self.0.set(Services {
            db,
            installer,
            at_start,
        });
    }

    fn get(&self) -> Result<&Services, Problem> {
        self.0
            .get()
            .ok_or_else(|| Problem::core(CoreProblem::NotReady))
    }
}

/// The payload of [`FETCH_JOB`].
#[derive(Debug, Serialize, Deserialize)]
pub struct Fetch {
    /// The row that was written with the request.
    pub id: Uuid,
}

/// Contributes the routes and the job.
pub fn contribute(
    handle: &ApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        let job = JobKind::new(FETCH_JOB, Arc::new(Fetcher(handle.clone())))
            .queue(QUEUE)
            .max_attempts(ATTEMPTS);
        // What a request enqueues by: this kind alone.
        let mut kinds = KindRegistry::default();
        kinds.register(CORE_ID, job.clone());
        contributions.add(job);
        for route in api::routes(&handle, kinds) {
            contributions.add(route);
        }
        Ok(())
    }
}

struct Fetcher(ApiHandle);

impl JobHandler for Fetcher {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let handle = self.0.clone();
        Box::pin(async move {
            let Ok(Fetch { id }) = serde_json::from_str(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Ok(services) = handle.get() else {
                return retry("not-ready", None);
            };
            services.run(id, &job).await.unwrap_or_else(|error| {
                tracing::warn!(%error, "keeping a module version failed");
                retry("database-error", None)
            })
        })
    }
}

fn retry(code: &'static str, after: Option<Duration>) -> JobOutcome {
    JobOutcome::Retry {
        after,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

impl Services {
    async fn run(&self, id: Uuid, job: &JobCtx) -> Result<JobOutcome, DbError> {
        let Some(asked) = packages::asked(&self.db, id).await? else {
            return Ok(JobOutcome::Done);
        };
        let failure = match (asked.state, &self.installer) {
            (State::Fetching, Some(installer)) => {
                let fetched = tokio::select! {
                    biased;
                    () = job.cancelled() => {
                        return Ok(JobOutcome::Retry {
                            after: None,
                            code: ErrorCode::CANCELLED,
                        });
                    }
                    fetched = release(&*installer.outbound, &asked.repository, &asked.version) => fetched,
                };
                match fetched {
                    Ok(release) => {
                        return self
                            .check(id, release, &asked.version, &installer.beside)
                            .await;
                    }
                    Err(failure) => failure,
                }
            }
            (State::Fetching, None) => Failure::Off,
            // Trying again could end the server again.
            (State::Checking, _) => Failure::Interrupted,
            _ => return Ok(JobOutcome::Done),
        };
        let attempt = job.attempt();
        if failure.may_pass() && attempt < ATTEMPTS {
            let minutes = 2 * 4_u64.pow(attempt.saturating_sub(1));
            return Ok(retry(failure.code(), Some(Duration::from_mins(minutes))));
        }
        self.fail(id, &failure).await
    }

    async fn check(
        &self,
        id: Uuid,
        release: Release,
        version: &str,
        beside: &Arc<Beside>,
    ) -> Result<JobOutcome, DbError> {
        // From here on the version's own code could end the server.
        if !packages::checking(&self.db, id).await? {
            return Ok(JobOutcome::Done);
        }
        let (manifest, component) = (release.manifest.clone(), release.component.clone());
        let (package, sha256) = match check(manifest, component, Arc::clone(beside)).await {
            Ok((package, _)) if package.version() != version => {
                return self.fail(id, &Failure::OtherVersion).await;
            }
            Ok(checked) => checked,
            Err(failure) => return self.fail(id, &failure).await,
        };
        let mut tx = self.db.instance_tx().await?;
        let other = packages::other_publisher(&mut tx, package.id(), release.repository_id).await?;
        tx.commit().await?;
        if other {
            return self.fail(id, &Failure::OtherPublisher).await;
        }
        let actions = match serde_json::to_value(package.offers().collect::<Vec<_>>()) {
            Ok(actions) => actions,
            Err(error) => return self.fail(id, &Failure::unfit(error)).await,
        };
        let checked = Checked {
            repository_id: release.repository_id,
            module_id: package.id(),
            module_name: package.name(),
            manifest: &release.manifest,
            component: &release.component,
            sha256,
            actions,
        };
        packages::ready(&self.db, id, &checked).await?;
        Ok(JobOutcome::Done)
    }

    async fn fail(&self, id: Uuid, failure: &Failure) -> Result<JobOutcome, DbError> {
        let detail = failure.detail();
        packages::fail(&self.db, id, failure.code(), detail.as_deref()).await?;
        Ok(JobOutcome::Done)
    }
}

/// Whether `version` is one that an administrator can ask for.
fn exact(version: &str) -> bool {
    version.len() <= 64 && semver::Version::parse(version).is_ok()
}

/// Builds the package and the `OpenAPI` document beside the other modules, as a start does.
/// Both take processor time, so neither runs where requests are answered.
async fn check(
    manifest: Bytes,
    component: Bytes,
    beside: Arc<Beside>,
) -> Result<(Package, [u8; 32]), Failure> {
    let runtime = tokio::runtime::Handle::current();
    let checked = tokio::task::spawn_blocking(move || {
        let host = Host::new(Limits::default()).map_err(Failure::unfit)?;
        let package = runtime
            .block_on(Package::from_files(&host, &manifest, &component))
            .map_err(Failure::unfit)?;
        if beside.has(package.id()) {
            return Err(Failure::Taken);
        }
        let mut modules = (beside.modules)();
        modules.push(Box::new(package.clone()));
        match server::openapi_document(modules, "0.0.0") {
            Ok(_) => Ok((package, packages::digest(&manifest, &component))),
            Err(LoadError::Registry(RegistryError::InvalidId { .. })) => Err(Failure::Id),
            Err(LoadError::Registry(RegistryError::Duplicate(_))) => Err(Failure::Taken),
            Err(error) => Err(Failure::unfit(error)),
        }
    });
    checked
        .await
        .unwrap_or_else(|error| Err(Failure::unfit(error)))
}
