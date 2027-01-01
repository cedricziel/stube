//! `/api/v1/admin/module-packages`: which modules an instance administrator asked for.
//!
//! `ParityExemption` for MCP: a token of an assistant never carries `instance:admin`, so no
//! assistant can install code. `ParityExemption` names a tool without a route, so it cannot
//! record this.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Extension, Path};
use axum::http::{Method, StatusCode};
use axum::routing::{delete, get, post};
use serde::{Deserialize, Serialize};
use stube_db::InstanceTx;
use stube_db::module_packages::{self, Approval, Discarded, Entry, State, Stopped};
use stube_gateway::IdempotencyCompletion;
use stube_jobs::{KindRegistry, enqueue_instance};
use stube_sdk::jobs::EnqueueRequest;
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required, Response};
use stube_sdk::{
    CoreProblem, FieldError, Principal, Problem, RouteMeta, RouteSpec, StoredResponse, semver,
};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ApiHandle, FETCH_JOB, Failure, Fetch, Services};
use crate::household_jobs::{described, id_parameter, problem_response, require_instance_admin};
use crate::wasm_modules::LeftOut;

/// Versions that were never approved, at once. Each can hold a file of 16 MiB.
const WAITING: i64 = 5;

/// Asks for one version of a module.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ModulePackageRequest {
    /// The public repository on GitHub, as `owner/name` or its address.
    repository: String,
    /// The exact version, such as `1.2.0`.
    version: String,
}

/// Approves the version that was shown.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ModulePackageApproval {
    /// The version's `sha256` as it was shown.
    sha256: String,
}

/// What one action of a module can do.
#[derive(Debug, Serialize, Deserialize, stube_sdk::openapi::ToSchema)]
pub(super) struct ModulePackageAction {
    /// The action's name.
    action: String,
    /// Its title.
    title: String,
    /// What assistants are told about it.
    description: String,
    /// What it does to records: `read`, `write` or `delete`.
    effect: String,
    /// Whether an assistant asks the member before every call.
    asks: bool,
}

/// One version of a module that somebody asked for.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub(super) struct ModulePackage {
    /// The version's UUID on this server.
    id: String,
    /// The repository, as `owner/name`.
    repository: String,
    /// The version.
    version: String,
    /// `fetching`, `checking`, `failed`, `ready`, `approved` or `retired`.
    #[schema(value_type = String)]
    state: State,
    /// Why it failed.
    failure: Option<String>,
    /// What does not fit, for the module's author.
    failure_detail: Option<String>,
    /// The module's ID, once it was checked.
    module_id: Option<String>,
    /// The module's name, once it was checked.
    module_name: Option<String>,
    /// The SHA-256 over both files in hexadecimal, once they were checked.
    sha256: Option<String>,
    /// What the module can do; empty until it was checked.
    actions: Vec<ModulePackageAction>,
    /// Whether a household chose to use a module with this ID or not, before any version of it
    /// was approved here. The first approval turns the module off there, and the module can
    /// then use the records that are kept under its ID.
    used_before: bool,
    /// Whether it is the version of its module that was approved last, also if it was stopped
    /// since. Only this one is kept when another version is approved.
    last_approved: bool,
    /// Whether the server runs it now.
    running: bool,
    /// Why an approved version does not run: `restart-needed`, `installing-off`, `disabled`,
    /// `damaged`, `replaced-by-folder`, `folder-unreadable` or `cannot-run`.
    not_running: Option<&'static str>,
    /// When somebody asked for it.
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    requested_at: OffsetDateTime,
}

/// The versions of modules on this server, newest first.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub(super) struct ModulePackages {
    /// The versions.
    items: Vec<ModulePackage>,
}

impl ModulePackage {
    fn of(entry: Entry, services: &Services) -> Result<Self, Problem> {
        let at_start = &services.at_start;
        let running = at_start.running.contains_key(&entry.id);
        let not_running = (entry.state == State::Approved && !running).then(|| {
            match at_start.left_out.get(&entry.id) {
                Some(LeftOut::Damaged) => "damaged",
                Some(LeftOut::Folder) => "replaced-by-folder",
                Some(LeftOut::FolderUnread) => "folder-unreadable",
                Some(LeftOut::Disabled) => "disabled",
                Some(LeftOut::Unfit) => "cannot-run",
                None if services.installer.is_none() => "installing-off",
                None => "restart-needed",
            }
        });
        let (state, failure) = if entry.abandoned {
            (State::Failed, Some(Failure::Interrupted.code().to_owned()))
        } else {
            (entry.state, entry.failure)
        };
        let actions = entry
            .actions
            .map_or_else(|| Ok(Vec::new()), serde_json::from_value);
        Ok(Self {
            id: entry.id.to_string(),
            repository: entry.repository,
            version: entry.version,
            state,
            failure,
            failure_detail: entry.failure_detail,
            module_id: entry.module_id,
            module_name: entry.module_name,
            sha256: entry.sha256,
            actions: actions.map_err(internal)?,
            used_before: entry.used_before,
            last_approved: entry.last_approved,
            running,
            not_running,
            requested_at: entry.requested_at,
        })
    }
}

fn internal(error: impl std::error::Error + 'static) -> Problem {
    Problem::internal(&error)
}

/// The versions, newest first; only `id` if it is given.
async fn packages(
    services: &Services,
    tx: &mut InstanceTx,
    id: Option<Uuid>,
) -> Result<Vec<ModulePackage>, Problem> {
    let entries = module_packages::list(tx, id).await.map_err(internal)?;
    entries
        .into_iter()
        .map(|entry| ModulePackage::of(entry, services))
        .collect()
}

fn invalid(field: &'static str, reason: &'static str) -> Problem {
    Problem::validation([FieldError::new(field, reason)])
}

/// `owner/name` of a repository on GitHub.
fn repository(given: &str) -> Option<&str> {
    let path = given.strip_prefix("https://github.com/").unwrap_or(given);
    let path = path.strip_suffix('/').unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let part = |part: &str, longest: usize, more: &[u8]| {
        (1..=longest).contains(&part.len())
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || more.contains(&byte))
    };
    // A dot of its own would leave the path of the repository.
    (part(owner, 39, b"-") && part(name, 100, b"-_.") && !matches!(name, "." | ".."))
        .then_some(path)
}

/// Another change can lift each of these, so a repeat asks again.
fn conflict(detail: impl Into<String>) -> Problem {
    Problem::core(CoreProblem::Conflict)
        .with_detail(detail)
        .not_replayable()
}

async fn list(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<ModulePackages>, Problem> {
    require_instance_admin(&principal)?;
    let services = handle.get()?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let items = packages(services, &mut tx, None).await?;
    tx.commit().await.map_err(internal)?;
    Ok(Json(ModulePackages { items }))
}

async fn request(
    Extension((handle, kinds)): Extension<(ApiHandle, Arc<KindRegistry>)>,
    principal: Principal,
    completion: Option<Extension<IdempotencyCompletion>>,
    stube_sdk::http::Json(asked): stube_sdk::http::Json<ModulePackageRequest>,
) -> Result<(StatusCode, Json<ModulePackage>), Problem> {
    require_instance_admin(&principal)?;
    let services: &Services = handle.get()?;
    if services.installer.is_none() {
        return Err(switched_off());
    }
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let repository = repository(&asked.repository).ok_or_else(|| {
        invalid(
            "/repository",
            "must be `owner/name` of a repository on GitHub",
        )
    })?;
    let exact = asked.version.len() <= 64 && semver::Version::parse(&asked.version).is_ok();
    if !exact {
        return Err(invalid(
            "/version",
            "must be one exact version, such as 1.2.0",
        ));
    }
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let waiting = module_packages::lock_and_count_waiting(&mut tx)
        .await
        .map_err(internal)?;
    if waiting >= WAITING {
        return Err(conflict(format!(
            "{WAITING} versions were never approved. Discard one first."
        )));
    }
    let id = Uuid::now_v7();
    let payload = serde_json::to_string(&Fetch { id }).map_err(internal)?;
    let job = enqueue_instance(&mut tx, &kinds, EnqueueRequest::new(FETCH_JOB, payload))
        .await
        .map_err(internal)?;
    module_packages::request(&mut tx, id, repository, &asked.version, job.uuid(), account)
        .await
        .map_err(internal)?;
    answer(services, tx, id, StatusCode::ACCEPTED, completion).await
}

/// Ends `tx` and answers with the version, in the same transaction also to a repeat.
async fn answer(
    services: &Services,
    mut tx: InstanceTx,
    id: Uuid,
    status: StatusCode,
    completion: Option<Extension<IdempotencyCompletion>>,
) -> Result<(StatusCode, Json<ModulePackage>), Problem> {
    let item = packages(services, &mut tx, Some(id))
        .await?
        .pop()
        .ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    if let Some(Extension(completion)) = completion {
        let stored = StoredResponse {
            status: status.as_u16(),
            headers: vec![("content-type".to_owned(), "application/json".to_owned())],
            body: serde_json::to_vec(&item).map_err(internal)?.into(),
        };
        completion.complete(tx.conn(), &stored).await?;
    }
    tx.commit().await.map_err(internal)?;
    Ok((status, Json(item)))
}

async fn approve(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
    completion: Option<Extension<IdempotencyCompletion>>,
    stube_sdk::http::Json(shown): stube_sdk::http::Json<ModulePackageApproval>,
) -> Result<(StatusCode, Json<ModulePackage>), Problem> {
    require_instance_admin(&principal)?;
    let services: &Services = handle.get()?;
    let installer = services.installer.as_ref().ok_or_else(switched_off)?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let approval = module_packages::approve(&mut tx, id, &shown.sha256, account)
        .await
        .map_err(internal)?;
    match approval {
        Approval::Done => {}
        Approval::Unknown => return Err(Problem::core(CoreProblem::NotFound)),
        Approval::Changed => {
            return Err(conflict(
                "This version is not ready, or it is not the one that was shown.",
            ));
        }
        Approval::OtherPublisher => {
            return Err(conflict(
                "Versions from another repository were approved for this module.",
            ));
        }
    }
    let approved = packages(services, &mut tx, Some(id)).await?.pop();
    let module = approved.and_then(|package| package.module_id);
    // The operator can have added one since the check.
    if module.is_none_or(|module| installer.beside.has(&module)) {
        return Err(conflict("Another module on this server has this ID."));
    }
    answer(services, tx, id, StatusCode::OK, completion).await
}

/// Works with installing off too: it only takes something away.
async fn stop(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    require_instance_admin(&principal)?;
    let account = principal
        .account_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let mut tx = handle.get()?.db.instance_tx().await.map_err(internal)?;
    match module_packages::stop(&mut tx, id, account)
        .await
        .map_err(internal)?
    {
        Stopped::Done => {}
        Stopped::Unknown => return Err(Problem::core(CoreProblem::NotFound)),
        Stopped::NotApproved => return Err(conflict("This version is not approved.")),
    }
    tx.commit().await.map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

fn switched_off() -> Problem {
    conflict("The operator switched off installing modules.")
}

async fn discard(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, Problem> {
    require_instance_admin(&principal)?;
    let mut tx = handle.get()?.db.instance_tx().await.map_err(internal)?;
    match module_packages::discard(&mut tx, id)
        .await
        .map_err(internal)?
    {
        Discarded::Done => {}
        Discarded::Unknown => return Err(Problem::core(CoreProblem::NotFound)),
        Discarded::Approved => {
            return Err(conflict("This version was approved, so it stays."));
        }
    }
    tx.commit().await.map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The routes, which enqueue by `kinds`.
pub(super) fn routes(handle: &ApiHandle, kinds: KindRegistry) -> [RouteSpec; 5] {
    let mut components = Components::new();
    for (name, schema) in [
        ("ModulePackageRequest", ModulePackageRequest::schema()),
        ("ModulePackageApproval", ModulePackageApproval::schema()),
        ("ModulePackageAction", ModulePackageAction::schema()),
        ("ModulePackage", ModulePackage::schema()),
        ("ModulePackages", ModulePackages::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    let body = |schema: &str| {
        let mut body = RequestBody::new();
        body.required = Some(Required::True);
        body.content.insert(
            "application/json".to_owned(),
            Content::new(Some(Ref::from_schema_name(schema))).into(),
        );
        Some(body)
    };
    let operation = |name: &str| {
        OperationBuilder::new()
            .operation_id(Some(name))
            .tag("admin")
            .response("403", problem_response("Not a server admin"))
    };
    let route = |method: Method, path: &'static str, handler, operation: OperationBuilder| {
        RouteSpec::new(1, method.clone(), path, handler, operation.build())
            .with_meta(RouteMeta::rest(&method))
            .with_instance_admin()
            .with_components(components.clone())
    };
    [
        route(
            Method::GET,
            "/module-packages",
            get(list).layer(Extension(handle.clone())),
            operation("coreAdminListModulePackages").response(
                "200",
                described("The versions, newest first", "ModulePackages"),
            ),
        ),
        route(
            Method::POST,
            "/module-packages",
            post(request).layer(Extension((handle.clone(), Arc::new(kinds)))),
            operation("coreAdminRequestModulePackage")
                .request_body(body("ModulePackageRequest"))
                .response(
                    "202",
                    described("The version, which is fetched now", "ModulePackage"),
                )
                .response("400", problem_response("Not an exact version on GitHub"))
                .response(
                    "409",
                    problem_response("Too many versions wait, or installing is off"),
                ),
        ),
        route(
            Method::POST,
            "/module-packages/{id}/approval",
            post(approve).layer(Extension(handle.clone())),
            operation("coreAdminApproveModulePackage")
                .parameter(id_parameter("The version's UUID"))
                .request_body(body("ModulePackageApproval"))
                .response(
                    "200",
                    described("The version, which runs after a restart", "ModulePackage"),
                )
                .response("404", problem_response("No such version"))
                .response(
                    "409",
                    problem_response(
                        "Not the version that was shown, or its ID belongs to another module",
                    ),
                ),
        ),
        route(
            Method::DELETE,
            "/module-packages/{id}/approval",
            delete(stop).layer(Extension(handle.clone())),
            operation("coreAdminStopModulePackage")
                .parameter(id_parameter("The version's UUID"))
                .response(
                    "204",
                    Response::new("The version does not run after a restart; records stay"),
                )
                .response("404", problem_response("No such version"))
                .response("409", problem_response("The version is not approved")),
        ),
        route(
            Method::DELETE,
            "/module-packages/{id}",
            delete(discard).layer(Extension(handle.clone())),
            operation("coreAdminDiscardModulePackage")
                .parameter(id_parameter("The version's UUID"))
                .response("204", Response::new("The version and its files are gone"))
                .response("404", problem_response("No such version"))
                .response("409", problem_response("The version was approved")),
        ),
    ]
}
