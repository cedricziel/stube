//! A server admin adds, renames, confirms and removes folders inside the top folders of
//! the settings file (manage-mounts D6). Paths are for server admins only: a household
//! reads the label.

use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::routing::{delete, get, post, put};
use http::header::CACHE_CONTROL;
use http::{HeaderName, Method, StatusCode};
use rustix::fs::{Dir, FileType};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Required};
use stube_sdk::{
    CoreProblem, ETag, FieldError, IfMatch, InstanceAuditEntry, InstanceDocument, ModuleCtx,
    Principal, Problem, RouteSpec,
};
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::config::{FilesConfig, MountConfig};
use crate::external::ExternalFs;
use crate::mounts::{
    AdminMount, MountProblem, admin_components, changed_since, described, json_body,
    mount_parameter, version_parameter, versioned,
};
use crate::offered::{self, Added};
use crate::root_look::read_root;

/// How long a disk may take to list one folder.
const PATIENCE: Duration = Duration::from_secs(2);
/// The most folders one listing shows.
const MAX_FOLDERS: usize = 1000;
/// The most names one listing reads, folders or not.
const MAX_NAMES: usize = 50_000;

/// A top folder of the settings file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct MountRoot {
    /// Its id in the settings file.
    pub id: String,
    /// Its host path; only server admins see it.
    pub path: String,
}

/// The body of `GET /api/v1/admin/files/mount-roots`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct MountRoots {
    /// The top folders.
    pub items: Vec<MountRoot>,
}

/// A folder of the server's disks that can be added or looked into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct HostFolder {
    /// Its name.
    pub name: String,
    /// Its path below the top folder.
    pub path: String,
}

/// The body of `GET /api/v1/admin/files/mount-roots/{root}/folders`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct HostFolders {
    /// The folders, by name.
    pub items: Vec<HostFolder>,
    /// Whether there are more than the listing shows.
    pub more: bool,
}

/// The body of `POST /api/v1/admin/files/mounts`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AddFolder {
    /// The top folder's id.
    pub root: String,
    /// The folder's path below the top folder.
    pub path: String,
    /// What people read.
    pub label: String,
}

/// The body of `PUT /api/v1/admin/files/mounts/{id}`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RenameFolder {
    /// What people read.
    pub label: String,
}

/// What the server's audit log says about an added folder.
#[derive(Debug, Serialize)]
struct Folder<'a> {
    root: &'a str,
    path: &'a str,
    label: &'a str,
}

impl<'a> From<&'a Added> for Folder<'a> {
    fn from(folder: &'a Added) -> Self {
        Self {
            root: &folder.root,
            path: &folder.path,
            label: &folder.label,
        }
    }
}

fn invalid(pointer: &str, detail: impl Into<String>) -> Problem {
    Problem::validation([FieldError::new(pointer, detail)])
}

fn conflict(slug: &'static str, title: &'static str) -> Problem {
    Problem::module(crate::MODULE_ID, slug, StatusCode::CONFLICT, title)
}

fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn config(ctx: &ModuleCtx) -> Result<FilesConfig, Problem> {
    ctx.config().map_err(|error| Problem::internal(&error))
}

/// The label as it is stored.
fn label(text: &str) -> Result<String, Problem> {
    let text = text.trim();
    if text.is_empty() {
        return Err(invalid("/label", "must not be empty"));
    }
    if text.chars().count() > offered::MAX_LABEL {
        return Err(invalid("/label", "must have at most 80 characters"));
    }
    if text.chars().any(char::is_control) {
        return Err(invalid("/label", "must be one line of text"));
    }
    Ok(text.to_owned())
}

/// The top folders of the settings file.
///
/// # Errors
///
/// `internal` when the settings cannot be read.
pub fn roots(ctx: &ModuleCtx) -> Result<MountRoots, Problem> {
    let config = config(ctx)?;
    let items = config.mount_roots.iter().map(|(id, top)| MountRoot {
        id: id.clone(),
        path: top.path.to_string_lossy().into_owned(),
    });
    Ok(MountRoots {
        items: items.collect(),
    })
}

/// The folders directly in `path` of the top folder `root`, the top folder itself for
/// `""`. Left out are hidden ones, links, other filesystems, those the server cannot read
/// and those that overlap the server's own.
///
/// # Errors
///
/// `not-found` for an unknown top folder or a folder that cannot be opened there,
/// `validation` for a path that is none, `503 files:mount-unavailable` when the disk does
/// not answer.
pub async fn folders(ctx: &ModuleCtx, root: &str, path: &str) -> Result<HostFolders, Problem> {
    /// A disk that hangs keeps its thread, so few are given out.
    static LISTING: Semaphore = Semaphore::const_new(2);

    let config = config(ctx)?;
    let top = config.mount_roots.get(root).ok_or_else(not_found)?;
    if !path.is_empty() {
        offered::relative(path).map_err(|detail| invalid("/path", detail))?;
    }
    let (ctx, top, path) = (ctx.clone(), top.path.clone(), path.to_owned());
    let until = Instant::now() + PATIENCE;
    let work = async {
        let turn = LISTING.acquire().await.ok()?;
        tokio::task::spawn_blocking(move || {
            let _turn = turn;
            let disk = ExternalFs::open(&top, None, true).ok()?;
            list(&disk, &path, until, |folder| {
                ctx.overlaps_server_folders(folder)
            })
        })
        .await
        .ok()
    };
    tokio::time::timeout(PATIENCE, work)
        .await
        .ok()
        .flatten()
        .ok_or_else(crate::external::unavailable)?
        .ok_or_else(not_found)
}

/// [`folders`] on the disk; `None` when `path` cannot be opened or is the server's own.
fn list(
    disk: &ExternalFs,
    path: &str,
    until: Instant,
    overlaps: impl Fn(&std::fs::File) -> bool,
) -> Option<HostFolders> {
    let open = |rel: &str| Some(std::fs::File::from(disk.folder(rel).ok()??));
    let folder = open(path)?;
    if !path.is_empty() && overlaps(&folder) {
        return None;
    }
    let mut names = Vec::new();
    let mut more = false;
    for (read, entry) in Dir::read_from(&folder).ok()?.enumerate() {
        if read >= MAX_NAMES || Instant::now() >= until {
            more = true;
            break;
        }
        let entry = entry.ok()?;
        // A filesystem that does not tell the type is asked by opening it.
        if !matches!(entry.file_type(), FileType::Directory | FileType::Unknown) {
            continue;
        }
        if let Ok(name) = entry.file_name().to_str()
            && !name.starts_with('.')
        {
            names.push(name.to_owned());
        }
    }
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    let mut items = Vec::new();
    for name in names {
        if items.len() >= MAX_FOLDERS || Instant::now() >= until {
            more = true;
            break;
        }
        let path = if path.is_empty() {
            name.clone()
        } else {
            format!("{path}/{name}")
        };
        if offered::relative(&path).is_ok() && open(&path).is_some_and(|folder| !overlaps(&folder))
        {
            items.push(HostFolder { name, path });
        }
    }
    Some(HostFolders { items, more })
}

/// Adds the folder `request`; no household may use it yet.
///
/// # Errors
///
/// `validation` pointing at what a person has to change, `409 files:folder-added` when it
/// was added before, `409 files:too-many-folders`, or `internal`.
pub async fn add(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: &AddFolder,
) -> Result<(ETag, AdminMount), Problem> {
    let config = config(ctx)?;
    let settings = ctx.instance_settings()?;
    if !config.mount_roots.contains_key(&request.root) {
        return Err(invalid("/root", "is not a top folder of the settings file"));
    }
    let folder = Added {
        root: request.root.clone(),
        path: offered::relative(&request.path)
            .map_err(|detail| invalid("/path", detail))?
            .to_owned(),
        label: label(&request.label)?,
        restore: settings.last_restore().await?,
    };
    let spec = offered::spec(&config, &folder).ok_or_else(not_found)?;
    usable(ctx, &spec).await?;
    let id = format!("added-{}", &Uuid::now_v7().simple().to_string()[16..]);
    let entry = InstanceAuditEntry::new("mount.added", &id, &Folder::from(&folder))?;
    let patch = json!({offered::ADDED: {&id: &folder}});
    // The limit and the double rest on what was read, so another admin's change in
    // between starts over.
    let mut tries = 0;
    let stored = loop {
        let current = settings.current().await?;
        let others = offered::added(&current.value);
        if others.len() >= offered::MAX_ADDED {
            return Err(conflict(
                "too-many-folders",
                "At most 50 folders can be added",
            ));
        }
        let same = |other: &Added| other.root == folder.root && other.path == folder.path;
        if others.values().any(same) {
            return Err(conflict("folder-added", "This folder was added already"));
        }
        let read = IfMatch::from(current.version);
        match settings.change(principal, &patch, &read, &entry).await {
            Err(problem) if changed_meanwhile(&problem) && tries < 5 => tries += 1,
            stored => break stored?,
        }
    };
    answer(ctx, &id, stored).await
}

fn changed_meanwhile(problem: &Problem) -> bool {
    problem.type_uri() == CoreProblem::PreconditionFailed.type_uri()
}

/// Whether the folder can be mounted now. This informs the person; each use checks again.
async fn usable(ctx: &ModuleCtx, spec: &MountConfig) -> Result<(), Problem> {
    match read_root(ctx, spec).await {
        Ok(_) => Ok(()),
        Err(MountProblem::ServerFolder) => Err(invalid(
            "/path",
            "overlaps the folders Stube keeps its own data in",
        )),
        Err(MountProblem::Unreadable) => Err(crate::external::unavailable()),
        Err(_) => Err(invalid(
            "/path",
            "is not a folder on the top folder's disk that Stube can read without following a link",
        )),
    }
}

/// Gives the added folder `id` another label.
///
/// # Errors
///
/// `not-found`, `409 files:folder-configured` for one of the settings file, `validation`,
/// `precondition-failed`, or `internal`.
pub async fn rename(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    request: &RenameFolder,
    if_match: &IfMatch,
) -> Result<(ETag, AdminMount), Problem> {
    let (_, mut folder) = find(ctx, id).await?;
    folder.label = label(&request.label)?;
    let entry = InstanceAuditEntry::new("mount.renamed", id, &Folder::from(&folder))?;
    let patch = json!({offered::ADDED: {id: {"label": folder.label}}});
    let stored = change(ctx, principal, id, &patch, if_match, &entry).await?;
    answer(ctx, id, stored).await
}

/// Vouches for the path of the added folder `id` after a restore of the database.
///
/// # Errors
///
/// `not-found`, `409 files:folder-configured`, `validation` when the folder cannot be
/// mounted now, `precondition-failed`, or `internal`.
pub async fn confirm(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    if_match: &IfMatch,
) -> Result<(ETag, AdminMount), Problem> {
    let (config, folder) = find(ctx, id).await?;
    let spec = offered::spec(&config, &folder)
        .ok_or_else(|| invalid("/root", "is no longer a top folder of the settings file"))?;
    usable(ctx, &spec).await?;
    let restore = ctx.instance_settings()?.last_restore().await?;
    let entry = InstanceAuditEntry::new("mount.confirmed", id, &Folder::from(&folder))?;
    let patch = json!({offered::ADDED: {id: {"restore": restore}}});
    let stored = change(ctx, principal, id, &patch, if_match, &entry).await?;
    answer(ctx, id, stored).await
}

/// Stops offering the added folder `id`. Nothing on the disk changes, and what households
/// attached stays until they detach it, unavailable.
///
/// # Errors
///
/// `not-found`, `409 files:folder-configured`, `precondition-failed`, or `internal`.
pub async fn remove(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    if_match: &IfMatch,
) -> Result<(), Problem> {
    let (_, folder) = find(ctx, id).await?;
    let entry = InstanceAuditEntry::new("mount.removed", id, &Folder::from(&folder))?;
    let patch = json!({offered::ADDED: {id: null}, "mounts": {id: null}});
    change(ctx, principal, id, &patch, if_match, &entry).await?;
    Ok(())
}

/// The added folder `id` as stored now.
async fn find(ctx: &ModuleCtx, id: &str) -> Result<(FilesConfig, Added), Problem> {
    let config = config(ctx)?;
    if config.external_mounts.contains_key(id) {
        return Err(conflict(
            "folder-configured",
            "This folder is set in the settings file; change it there",
        ));
    }
    let stored = ctx.instance_settings()?.current().await?;
    let folder = offered::added(&stored.value).remove(id);
    Ok((config, folder.ok_or_else(not_found)?))
}

/// Applies `patch` to the added folder `id`, which must still be there: a merge patch
/// would bring half of a removed one back.
async fn change(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    patch: &Value,
    if_match: &IfMatch,
    entry: &InstanceAuditEntry,
) -> Result<InstanceDocument, Problem> {
    let settings = ctx.instance_settings()?;
    let mut tries = 0;
    loop {
        let current = settings.current().await?;
        if_match.check(&current.version)?;
        if !offered::added(&current.value).contains_key(id) {
            return Err(not_found());
        }
        let read = IfMatch::from(current.version);
        match settings.change(principal, patch, &read, entry).await {
            Err(problem) if changed_meanwhile(&problem) && tries < 5 => tries += 1,
            stored => return stored,
        }
    }
}

async fn answer(
    ctx: &ModuleCtx,
    id: &str,
    stored: InstanceDocument,
) -> Result<(ETag, AdminMount), Problem> {
    let mount = crate::mounts::admin_mount_of(ctx, id, &stored.value).await?;
    Ok((stored.version, mount.ok_or_else(not_found)?))
}

/// A path of the server never stays in a cache.
const NO_STORE: [(HeaderName, &str); 1] = [(CACHE_CONTROL, "no-store")];

type Answered = Result<(ETag, [(HeaderName, &'static str); 1], Json<AdminMount>), Problem>;

fn body<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T, Problem> {
    serde_json::from_slice(bytes).map_err(|error| invalid("", error.to_string()))
}

/// `GET /mount-roots`.
async fn roots_route(
    State(ctx): State<ModuleCtx>,
) -> Result<([(HeaderName, &'static str); 1], Json<MountRoots>), Problem> {
    Ok((NO_STORE, Json(roots(&ctx)?)))
}

/// The query of `GET /mount-roots/{root}/folders`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Within {
    #[serde(default)]
    path: String,
}

/// `GET /mount-roots/{root}/folders`.
async fn folders_route(
    State(ctx): State<ModuleCtx>,
    Path(root): Path<String>,
    Query(within): Query<Within>,
) -> Result<([(HeaderName, &'static str); 1], Json<HostFolders>), Problem> {
    let found = folders(&ctx, &root, &within.path).await?;
    Ok((NO_STORE, Json(found)))
}

/// `POST /mounts`.
async fn add_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    bytes: axum::body::Bytes,
) -> Result<(StatusCode, ETag, Json<AdminMount>), Problem> {
    let (version, mount) = add(&ctx, &principal, &body(&bytes)?).await?;
    Ok((StatusCode::CREATED, version, Json(mount)))
}

/// `PUT /mounts/{id}`.
async fn rename_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<String>,
    if_match: IfMatch,
    bytes: axum::body::Bytes,
) -> Answered {
    let (version, mount) = rename(&ctx, &principal, &id, &body(&bytes)?, &if_match).await?;
    Ok((version, NO_STORE, Json(mount)))
}

/// `POST /mounts/{id}/confirm`.
async fn confirm_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<String>,
    if_match: IfMatch,
) -> Answered {
    let (version, mount) = confirm(&ctx, &principal, &id, &if_match).await?;
    Ok((version, NO_STORE, Json(mount)))
}

/// `DELETE /mounts/{id}`.
async fn remove_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<String>,
    if_match: IfMatch,
) -> Result<StatusCode, Problem> {
    remove(&ctx, &principal, &id, &if_match).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The routes under `/api/v1/admin/files`. None has an MCP tool: MCP tokens never carry
/// `instance:admin`, as for the other admin routes of the module.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str| OperationBuilder::new().operation_id(Some(id)).tag("admin");
    let configured = || Response::new("The settings file sets this folder");
    let routes = vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/mount-roots",
            get(roots_route),
            op("listMountRoots")
                .response("200", described("The top folders", "MountRoots"))
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::GET,
            "/mount-roots/{root}/folders",
            get(folders_route),
            op("listMountRootFolders")
                .parameter(text(ParameterIn::Path, "root", "The top folder's id"))
                .parameter(text(
                    ParameterIn::Query,
                    "path",
                    "The folder to look into, below the top folder; the top folder itself without it",
                ))
                .response("200", described("The folders directly in it", "HostFolders"))
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/mounts",
            post(add_route),
            op("addAdminMount")
                .request_body(Some(json_body("AddFolder")))
                .response("201", versioned("The added folder", "AdminMount"))
                .response(
                    "409",
                    Response::new("The folder was added already, or 50 folders are added"),
                )
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::PUT,
            "/mounts/{id}",
            put(rename_route),
            op("renameAdminMount")
                .parameter(mount_parameter())
                .parameter(version_parameter())
                .request_body(Some(json_body("RenameFolder")))
                .response("200", versioned("The renamed folder", "AdminMount"))
                .response("409", configured())
                .response("412", changed_since())
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/mounts/{id}/confirm",
            post(confirm_route),
            op("confirmAdminMount")
                .parameter(mount_parameter())
                .parameter(version_parameter())
                .response("200", versioned("The confirmed folder", "AdminMount"))
                .response("409", configured())
                .response("412", changed_since())
                .build(),
        ),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/mounts/{id}",
            delete(remove_route),
            op("removeAdminMount")
                .parameter(mount_parameter())
                .parameter(version_parameter())
                .response("204", Response::new("The folder is no longer offered"))
                .response("409", configured())
                .response("412", changed_since())
                .build(),
        ),
    ];
    routes
        .into_iter()
        .map(|route| route.with_instance_admin().with_components(components()))
        .collect()
}

fn text(place: ParameterIn, name: &str, description: &str) -> Parameter {
    let mut parameter = Parameter::new(name);
    if matches!(place, ParameterIn::Query) {
        parameter.required = Required::False;
    } else {
        parameter.required = Required::True;
    }
    parameter.parameter_in = place;
    parameter.description = Some(description.to_owned());
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    parameter
}

fn components() -> Components {
    let mut components = admin_components();
    for (name, schema) in [
        ("MountRoot", MountRoot::schema()),
        ("MountRoots", MountRoots::schema()),
        ("HostFolder", HostFolder::schema()),
        ("HostFolders", HostFolders::schema()),
        ("AddFolder", AddFolder::schema()),
        ("RenameFolder", RenameFolder::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}
