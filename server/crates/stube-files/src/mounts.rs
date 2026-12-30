//! External mounts (files design D14, tasks 25.1 and 25.2): the configured mounts an
//! instance admin offers a household, attaching one as a folder in managed space, and
//! showing attachments. Nothing here reads or writes the host tree; the scan job does
//! that once jobs-and-events wires the module job runtime.
//!
//! No response ever carries a host path: configured mounts are identified by their
//! configuration key and attachments by their global IDs.

use std::collections::BTreeMap;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::routing::{delete, get, patch, post, put};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::mcp::ToolReplay;
use stube_sdk::openapi::openapi::header::Header;
use stube_sdk::openapi::openapi::path::{OperationBuilder, Parameter, ParameterIn};
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::schema::{ObjectBuilder, Schema, Type};
use stube_sdk::openapi::openapi::{Components, Content, Ref, Required};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{
    BoxFuture, ChangeKind, CoreProblem, ETag, FieldError, GlobalId, HouseholdId, IfMatch,
    InstanceAuditEntry, InstanceSettingsSchema, ModuleCtx, Principal, Problem, RouteSpec,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::{FilesConfig, MountConfig, Presence};
use crate::events::{self, Verb};
use crate::names::Name;
use crate::offered::{
    MAX_ADDED, MAX_LABEL, MAX_PATH, Offered, Withheld, added, admin_lists, effective_households,
    spec, withheld,
};
use crate::root_look::read_root;
use crate::tree::{Chain, Kind, OnConflict, Resolved, global_id, lock_nodes, resolve_name};

/// The module id, which every problem type and relation belongs to.
const MODULE: &str = crate::MODULE_ID;

/// A configured mount the household may attach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct AvailableMount {
    /// The configuration key, never the host path.
    pub config_id: String,
    /// A label safe to show: what the server admin named an added folder, else the
    /// configuration key.
    pub label: String,
    /// Whether the household already attached it.
    pub attached: bool,
}

/// The body of the mount listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct Mounts<T> {
    /// The items.
    pub items: Vec<T>,
}

/// Why an attachment is `unavailable`, or its last scan incomplete, as far as the server
/// can tell; clients say what a person can do about each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MountProblem {
    /// The server admin no longer offers the mount to this household.
    NotAllowed,
    /// There is no directory at the configured place.
    Missing,
    /// The directory cannot be read, or does not answer.
    Unreadable,
    /// The directory is empty although entries were found in it before.
    Empty,
    /// Another directory is in the place of the attached one.
    Replaced,
    /// The directory overlaps a folder the server keeps its own data in, so it is never
    /// opened. A server admin has to name another one.
    ServerFolder,
    /// The last full scan did not finish.
    ScanFailed,
}

/// An attachment as household admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct MountItem {
    /// `stube:files:mount:<uuid>`.
    pub id: String,
    /// The configuration key.
    pub config_id: String,
    /// `stube:files:folder:<uuid>`, the folder that represents the mount.
    pub folder: String,
    /// `scanning`, `ready`, `unavailable`, `removal_held` or `detaching`.
    pub state: String,
    /// Removals a scan holds back until an admin confirms this exact count.
    pub held_removals: Option<i64>,
    /// Whether the root came back as another disk.
    pub root_changed: bool,
    /// When the mount was last scanned fully.
    pub last_scan_at: Option<String>,
    /// What keeps the mount from working; null while nothing does.
    pub problem: Option<MountProblem>,
    /// The files and folders found in it so far.
    pub entries: i64,
    /// What the last full scan did; null before the first and while one runs.
    pub last_scan: Option<crate::scan::Report>,
    /// Whether apps such as Music may read the files in the background.
    pub background_reading: bool,
}

/// The body of `PATCH /mounts/{id}`.
#[derive(Debug, Clone, Copy, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ChangeMount {
    /// Whether apps such as Music may read the files in the background. Off stops them at the
    /// next read; what they found stays.
    pub background_reading: bool,
}

/// The body of `POST /mounts`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AttachRequest {
    /// The configuration key of the mount.
    pub config_id: String,
    /// The folder the mount folder is created in.
    pub parent: String,
    /// The mount folder's name.
    pub name: String,
}

/// `403 files:read-only`: an external subtree never takes a write.
#[must_use]
pub(crate) fn read_only() -> Problem {
    Problem::module(
        MODULE,
        "read-only",
        StatusCode::FORBIDDEN,
        "External mounts are read-only",
    )
}

/// `409 files:already-attached`.
fn already_attached() -> Problem {
    Problem::module(
        MODULE,
        "already-attached",
        StatusCode::CONFLICT,
        "This household already attached the mount",
    )
}

/// Whether node `id` is an external entry below a mount folder (`ext_path` not empty);
/// the mount folder itself has an empty path and stays manageable.
///
/// # Errors
///
/// `internal` on a database error.
pub(crate) async fn external_entry(tx: &mut HouseholdTx, id: Uuid) -> Result<bool, Problem> {
    let entry: Option<bool> = sqlx::query_scalar(
        "SELECT origin = 'external' AND ext_path <> '' FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(entry.unwrap_or(false))
}

/// Whether node `id` is external at all, the mount folder included.
///
/// # Errors
///
/// `internal` on a database error.
pub(crate) async fn external(tx: &mut HouseholdTx, id: Uuid) -> Result<bool, Problem> {
    let external: Option<bool> = sqlx::query_scalar(
        "SELECT origin = 'external' FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(external.unwrap_or(false))
}

/// [`managed_household`] for callers that only need the check.
///
/// # Errors
///
/// `forbidden` without `core/household#manage`.
pub(crate) async fn require_manage(ctx: &ModuleCtx, principal: &Principal) -> Result<(), Problem> {
    managed_household(ctx, principal).await.map(drop)
}

/// The UUID of a `stube:files:mount:<uuid>` attachment ID, in its canonical spelling only:
/// the question before a tool call names the mount of no other one.
pub(crate) fn mount_uuid(id: &str) -> Option<Uuid> {
    let id: GlobalId = id.parse().ok()?;
    (id.module() == crate::MODULE_ID && id.type_name() == "mount").then(|| id.uuid())
}

/// The household `principal`'s token is bound to, once `core/household#manage` holds;
/// `forbidden` otherwise.
async fn managed_household(ctx: &ModuleCtx, principal: &Principal) -> Result<HouseholdId, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let household = scope.household();
    let mut tx = ctx.begin(&scope).await?;
    let manage = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            "manage",
            &ObjectRef::new("core/household", household.uuid()),
        )
        .await?;
    tx.rollback().await?;
    if manage {
        Ok(household)
    } else {
        Err(Problem::core(CoreProblem::Forbidden))
    }
}

/// The configured mounts, with whether the household may attach them and already did.
///
/// # Errors
///
/// `forbidden` without `manage`, `household-required`, or `internal`.
pub async fn available(
    ctx: &ModuleCtx,
    principal: &Principal,
) -> Result<Vec<AvailableMount>, Problem> {
    let household = managed_household(ctx, principal).await?;
    let offered = Offered::read(ctx).await?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let attached = attached_ids(&mut tx).await?;
    tx.rollback().await?;
    Ok(offered
        .iter()
        .filter(|(config_id, _)| offered.allowed(household, config_id).is_some())
        .map(|(config_id, mount)| AvailableMount {
            config_id: config_id.clone(),
            label: mount.label.clone().unwrap_or_else(|| config_id.clone()),
            attached: attached.iter().any(|id| id == config_id),
        })
        .collect())
}

/// The mount `config_id`, if there is one that `household` may use.
pub(crate) async fn allowed_spec(
    ctx: &ModuleCtx,
    household: HouseholdId,
    config_id: &str,
) -> Result<Option<MountConfig>, Problem> {
    let offered = Offered::read(ctx).await?;
    Ok(offered.allowed(household, config_id).cloned())
}

/// Whether the households `households` names admit `household`: `["*"]`, or its UUID.
#[must_use]
pub fn allows(household: HouseholdId, households: &[String]) -> bool {
    households
        .iter()
        .any(|entry| entry == "*" || entry.parse::<Uuid>().is_ok_and(|id| id == household.uuid()))
}

/// The index of the first entry of `households` that is neither `*` alone nor a
/// lowercase hyphenated household UUID.
fn invalid_household(households: &[String]) -> Option<usize> {
    if households == ["*"] {
        return None;
    }
    households.iter().position(|entry| {
        !entry
            .parse::<Uuid>()
            .is_ok_and(|id| id.hyphenated().to_string() == *entry)
    })
}

/// The instance settings document of Files: the folders a server admin added, and the
/// households they allow per mount, on top of the configuration (files design D25).
#[must_use]
pub fn instance_settings_schema() -> InstanceSettingsSchema {
    InstanceSettingsSchema::new(serde_json::json!({
        "type": "object",
        "properties": {
            "added": {
                "type": "object",
                "default": {},
                "maxProperties": MAX_ADDED,
                "propertyNames": {"pattern": "^added-[0-9a-f]{16}$"},
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "root": {"type": "string", "pattern": "^[a-z0-9][a-z0-9-]{0,23}$"},
                        "path": {"type": "string", "minLength": 1, "maxLength": MAX_PATH},
                        "label": {"type": "string", "minLength": 1, "maxLength": MAX_LABEL},
                        "restore": {"type": "string"}
                    },
                    "required": ["root", "path", "label"],
                    "additionalProperties": false
                }
            },
            "mounts": {
                "type": "object",
                "default": {},
                "propertyNames": {"pattern": "^[a-z0-9][a-z0-9-]{0,23}$"},
                "additionalProperties": {
                    "oneOf": [
                        {"const": ["*"]},
                        {
                            "type": "array",
                            "items": {
                                "type": "string",
                                "pattern": "^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$"
                            },
                            "uniqueItems": true
                        }
                    ]
                }
            }
        },
        "additionalProperties": false
    }))
}

/// A configured mount as an instance admin sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct AdminMount {
    /// The configuration key.
    pub id: String,
    /// The host path; only instance admins see it. Below its top folder when the settings
    /// file no longer names that.
    pub path: String,
    /// Whether the mount is read-only, which it always is.
    pub read_only: bool,
    /// The households the configuration allows.
    pub configured_households: Vec<String>,
    /// The households an instance admin added.
    pub admin_households: Vec<String>,
    /// Configured and admin-set together; `["*"]` admits everyone.
    pub effective_households: Vec<String>,
    /// `present`, `missing` or `unreadable`, as the configured path was when the module
    /// started; an added folder's is as it is now.
    pub state_at_startup: String,
    /// Whether the folder overlaps one the server keeps its own data in, so that it is
    /// never opened and stays unavailable for every household.
    pub overlaps_server_folders: bool,
    /// What people read: the name given to an added folder, else the configuration key.
    pub label: String,
    /// Where a folder that was added in the app lies; null for one of the settings file.
    pub added: Option<AdminAdded>,
}

/// What only a folder added in the app has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct AdminAdded {
    /// The top folder's id in the settings file.
    pub root: String,
    /// The folder's path below it.
    pub path: String,
    /// Why no household can use it now; null while they can.
    pub withheld: Option<Withheld>,
}

/// The body of `GET /api/v1/admin/files/mounts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, stube_sdk::openapi::ToSchema)]
pub struct AdminMounts {
    /// The mounts of the settings file, then the added ones.
    pub items: Vec<AdminMount>,
}

/// Every configured mount with the households it allows.
///
/// # Errors
///
/// `not-ready` before the core provided instance settings, `internal` when its store fails.
pub async fn admin_list(ctx: &ModuleCtx) -> Result<(ETag, AdminMounts), Problem> {
    let config = config(ctx)?;
    let stored = ctx.instance_settings()?.current().await?;
    let added = added(&stored.value);
    let ids = config.external_mounts.keys();
    let ids = ids.chain(
        added
            .keys()
            .filter(|id| !config.external_mounts.contains_key(*id)),
    );
    let items = ids.map(|id| admin_mount_of(ctx, id, &stored.value));
    let items = futures_util::future::try_join_all(items).await?;
    let mounts = AdminMounts {
        items: items.into_iter().flatten().collect(),
    };
    Ok((stored.version, mounts))
}

/// The mount `id` as the instance settings `document` and the settings file have it.
pub(crate) async fn admin_mount_of(
    ctx: &ModuleCtx,
    id: &str,
    document: &Value,
) -> Result<Option<AdminMount>, Problem> {
    let config = config(ctx)?;
    let admin = admin_lists(document).remove(id);
    if let Some(mount) = config.external_mounts.get(id) {
        return Ok(Some(admin_mount(ctx, id, mount, admin.as_ref()).await));
    }
    let Some(folder) = added(document).remove(id) else {
        return Ok(None);
    };
    let restore = ctx.instance_settings()?.last_restore().await?;
    let withheld = withheld(&config, &folder, restore.as_deref());
    let spec = spec(&config, &folder);
    let look = match &spec {
        Some(spec) => read_root(ctx, spec).await.err(),
        None => Some(MountProblem::Missing),
    };
    let path = spec.map_or_else(|| PathBuf::from(&folder.path), |spec| spec.path);
    Ok(Some(AdminMount {
        id: id.to_owned(),
        path: path.to_string_lossy().into_owned(),
        read_only: true,
        configured_households: Vec::new(),
        effective_households: effective_households(&[], admin.as_ref()),
        admin_households: admin.unwrap_or_default(),
        state_at_startup: presence(look).as_str().to_owned(),
        overlaps_server_folders: look == Some(MountProblem::ServerFolder),
        label: folder.label,
        added: Some(AdminAdded {
            root: folder.root,
            path: folder.path,
            withheld,
        }),
    }))
}

/// What was at each configured path when the module started. The admin listing reports the
/// state startup validation saw, so a dataset mounted afterwards does not hide that it was
/// missing then (files design D25).
static PRESENCE: Mutex<BTreeMap<PathBuf, Presence>> = Mutex::new(BTreeMap::new());

/// Records what startup found at each configured path.
pub fn record_presence(paths: BTreeMap<PathBuf, Presence>) {
    let mut presence = PRESENCE.lock().unwrap_or_else(PoisonError::into_inner);
    presence.extend(paths);
}

/// What [`record_presence`] last recorded for `path`.
fn at_startup(path: &FsPath) -> Option<Presence> {
    let presence = PRESENCE.lock().unwrap_or_else(PoisonError::into_inner);
    presence.get(path).copied()
}

/// What a look at a mount's root says about its path.
const fn presence(problem: Option<MountProblem>) -> Presence {
    match problem {
        Some(MountProblem::Missing) => Presence::Missing,
        Some(MountProblem::Unreadable) => Presence::Unreadable,
        _ => Presence::Present,
    }
}

/// Whether the folder of `mount` overlaps one the server keeps its own data in.
pub(crate) async fn overlaps(ctx: &ModuleCtx, mount: &MountConfig) -> bool {
    read_root(ctx, mount).await == Err(MountProblem::ServerFolder)
}

/// [`AdminMount`] of the configured `mount`.
async fn admin_mount(
    ctx: &ModuleCtx,
    id: &str,
    mount: &MountConfig,
    admin: Option<&Vec<String>>,
) -> AdminMount {
    let look = read_root(ctx, mount).await.err();
    // Not recorded in a context built without a startup.
    let state = at_startup(&mount.path).unwrap_or_else(|| presence(look));
    AdminMount {
        id: id.to_owned(),
        path: mount.path.to_string_lossy().into_owned(),
        read_only: mount.read_only,
        configured_households: mount.households.clone(),
        admin_households: admin.cloned().unwrap_or_default(),
        effective_households: effective_households(&mount.households, admin),
        state_at_startup: state.as_str().to_owned(),
        overlaps_server_folders: look == Some(MountProblem::ServerFolder),
        label: id.to_owned(),
        added: None,
    }
}

/// What the server's audit log says about a changed list of households.
#[derive(Debug, Serialize)]
struct HouseholdsSet<'a> {
    households: &'a [String],
}

/// Replaces the admin-set households of the configured mount `id`; a full-state set, as
/// the route has no `Idempotency-Key` (files design D25).
///
/// # Errors
///
/// `not-found` for an unknown mount, `validation` pointing at `/households` for a bad
/// list, `forbidden` without `instance:admin` (also at the gateway), `precondition-failed`
/// when the settings changed since the version in `if_match`, or `internal`.
pub async fn admin_set_households(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    households: &[String],
    if_match: &IfMatch,
) -> Result<(ETag, AdminMount), Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let current = ctx.instance_settings()?.current().await?;
    if !config(ctx)?.external_mounts.contains_key(id) && !added(&current.value).contains_key(id) {
        return Err(not_found());
    }
    if let Some(index) = invalid_household(households) {
        return Err(Problem::validation([FieldError::new(
            format!("/households/{index}"),
            "must be `*` alone or a lowercase hyphenated household UUID",
        )]));
    }
    // One merge patch in the store's transaction: a concurrent change to another mount's
    // list is never lost to a stale read.
    let stored = ctx
        .instance_settings()?
        .change(
            principal,
            &serde_json::json!({"mounts": {id: households}}),
            if_match,
            &InstanceAuditEntry::new("mount.households", id, &HouseholdsSet { households })?,
        )
        .await?;
    let mount = admin_mount_of(ctx, id, &stored.value).await?;
    Ok((stored.version, mount.ok_or_else(not_found)?))
}

/// The payload of `files.mount-recover`; the recurring job carries none.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoverAttachments {}

impl JobPayload for RecoverAttachments {
    const KIND: &'static str = "files.mount-recover";
}

/// The `files.mount-recover` job kind: re-reads the households an admin allows and marks
/// the attachments of removed households `unavailable` (files design D25, task 36.3).
#[must_use]
pub fn recover_kind() -> JobKind {
    JobKind::typed(move |job: JobCtx, RecoverAttachments {}| {
        async move {
            let Some(ctx) = crate::jobs::module_context() else {
                // The module has not started yet; the next attempt will find it.
                return JobOutcome::Retry {
                    after: Some(Duration::from_secs(30)),
                    code: ErrorCode::new("not-started").unwrap_or(ErrorCode::PANICKED),
                };
            };
            let Some(scope) = job.scope() else {
                // A per-household schedule always has one.
                return JobOutcome::Done;
            };
            match recover_attachments(ctx, &scope).await {
                Ok(_) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(
                        module = MODULE,
                        kind = job.kind(),
                        problem = ?problem,
                        "re-reading the mount households failed"
                    );
                    JobOutcome::Retry {
                        after: None,
                        code: ErrorCode::new("recover-failed").unwrap_or(ErrorCode::PANICKED),
                    }
                }
            }
        }
    })
}

/// The five-minute schedule of [`RecoverAttachments`], one job per household.
#[must_use]
pub fn recover_schedule() -> RecurringJob {
    RecurringJob::new(
        RecoverAttachments::KIND,
        RecoverAttachments::KIND,
        "*/5 * * * *",
    )
    .per_household()
}

/// Marks every attachment of `scope`'s household `unavailable` whose configured mount no
/// longer allows it, as the instance admin removed it from the admin list; returns how
/// many rows changed. Attachments created less than five seconds before the pass read the
/// settings are left to the next pass, so a grant this pass has not seen yet is never
/// undone by it; rows are never deleted (files design D25).
///
/// # Errors
///
/// `forbidden` when instance settings are unavailable, `validation` never, or `internal`
/// on a database failure.
pub async fn recover_attachments(ctx: &ModuleCtx, scope: &TxScope) -> Result<usize, Problem> {
    let household = scope.household();
    // The cutoff is fixed before the settings are read, so a slow connection or a cache
    // that is almost five seconds old cannot widen it: only an attachment created more
    // than five seconds before this pass read the settings may be revoked. A grant this
    // pass cannot see yet therefore never undoes the attachment it allowed.
    let cutoff = OffsetDateTime::now_utc() - time::Duration::seconds(5);
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(scope).await?;
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id, config_id FROM m_files.mounts \
         WHERE household_id = core.current_household() AND state IN ('scanning', 'ready') \
           AND created_at < $1",
    )
    .bind(cutoff)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let mut changed = 0;
    for (id, config_id) in rows {
        if offered.allowed(household, &config_id).is_some() {
            continue;
        }
        let updated = sqlx::query(
            "UPDATE m_files.mounts SET state = 'unavailable', unavailable_since = now() \
             WHERE household_id = core.current_household() AND id = $1 \
               AND state IN ('scanning', 'ready')",
        )
        .bind(id)
        .execute(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        changed += usize::try_from(updated.rows_affected()).unwrap_or_default();
    }
    // A root that comes back with the identity it was attached with re-enables the
    // attachment and starts a full scan; a different identity waits for an admin (D14).
    let unavailable: Vec<(Uuid, String, Option<i64>, Option<i64>)> = sqlx::query_as(
        "SELECT id, config_id, root_dev, root_ino FROM m_files.mounts \
         WHERE household_id = core.current_household() AND state = 'unavailable' \
           AND created_at < $1",
    )
    .bind(cutoff)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    for (id, config_id, root_dev, root_ino) in unavailable {
        let Some(spec) = offered.allowed(household, &config_id) else {
            continue;
        };
        let stored = root_dev.zip(root_ino);
        if revive(ctx, &mut tx, id, spec, stored).await?.is_some() {
            changed += 1;
        }
    }
    tx.commit().await?;
    Ok(changed)
}

/// Makes the `unavailable` attachment `id` ready again and queues a full scan, when its
/// root is back: readable, with the identity in `stored` (a root absent at attach has none
/// and is adopted), and not empty where entries were known. `None` leaves it as it is; an
/// admin decides about another root (D14).
///
/// # Errors
///
/// `internal` when the database or the jobs service fails.
pub(crate) async fn revive(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
    spec: &MountConfig,
    stored: Option<(i64, i64)>,
) -> Result<Option<stube_sdk::jobs::JobId>, Problem> {
    let Ok(root) = read_root(ctx, spec).await else {
        return Ok(None);
    };
    if stored.is_some_and(|stored| !crate::file_id::matches(stored, root.identity)) {
        return Ok(None);
    }
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_files.nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
           AND origin = 'external' AND ext_path <> '')",
    )
    .bind(id)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if root.empty && known {
        return Ok(None);
    }
    let updated = sqlx::query(
        "UPDATE m_files.mounts SET state = 'ready', unavailable_since = NULL, \
           root_dev = $2, root_ino = $3, scan_lease_until = NULL, \
           scan_generation = scan_generation + 1 \
         WHERE household_id = core.current_household() AND id = $1 \
           AND state = 'unavailable'",
    )
    .bind(id)
    .bind(root.identity.0)
    .bind(root.identity.1)
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if updated.rows_affected() == 0 {
        return Ok(None);
    }
    crate::scan::enqueue_scan(ctx, tx, id).await.map(Some)
}

/// The configuration keys the household attached.
async fn attached_ids(tx: &mut HouseholdTx) -> Result<Vec<String>, Problem> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT config_id FROM m_files.mounts \
         WHERE household_id = core.current_household() ORDER BY config_id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(ids)
}

/// The context's `[modules.files]` section.
fn config(ctx: &ModuleCtx) -> Result<FilesConfig, Problem> {
    ctx.config::<FilesConfig>()
        .map_err(|e| Problem::internal(&e))
}

/// `GET /mounts/available`.
async fn available_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<Mounts<AvailableMount>>, Problem> {
    Ok(Json(Mounts {
        items: available(&ctx, &principal).await?,
    }))
}

/// Attaches the configured mount `request.config_id` as a folder below `request.parent`.
///
/// # Errors
///
/// `forbidden` without `manage` or `edit` on the parent (or for a share-link principal),
/// `not-found` for an unknown, foreign or disallowed mount, a folder that is not a
/// folder, or an invisible parent, `validation` for a bad body or name, `409
/// files:already-attached` for a second attachment, `409 files:name-conflict`, `409
/// files:too-deep`, or `internal`.
pub async fn attach(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: AttachRequest,
) -> Result<MountItem, Problem> {
    attach_once(ctx, principal, request, None).await
}

/// [`attach`], keeping the result for a repeated tool call.
pub(crate) async fn attach_once(
    ctx: &ModuleCtx,
    principal: &Principal,
    request: AttachRequest,
    replay: Option<&ToolReplay>,
) -> Result<MountItem, Problem> {
    let household = managed_household(ctx, principal).await?;
    let config_id = request.config_id.trim().to_owned();
    let mount = allowed_spec(ctx, household, &config_id)
        .await?
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let parent = crate::nodes::node_id(&request.parent)?;
    let name = Name::parse(&request.name, "/name")?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = attach_in(ctx, &mut tx, principal, parent, name, &config_id, &mount).await?;
    keep(&mut tx, replay, &item).await?;
    tx.commit().await?;
    // Armed after the commit: a rollback must not leave a watcher on a root no attachment
    // points at. A failure here must not fail the request — the attachment and its first
    // scan are already committed, and a 5xx would make the retry answer `already-attached`.
    if let Err(error) = crate::watch::arm_household(ctx, &scope).await {
        tracing::warn!(problem = %error.type_uri(), "arming the mount watchers after attach failed");
    }
    Ok(item)
}

/// Stores `result` in `tx` for the call that `replay` may repeat.
async fn keep(
    tx: &mut HouseholdTx,
    replay: Option<&ToolReplay>,
    result: &impl Serialize,
) -> Result<(), Problem> {
    let Some(replay) = replay else {
        return Ok(());
    };
    let value = serde_json::to_value(result).map_err(|error| Problem::internal(&error))?;
    replay.complete(tx, &value).await
}

/// [`attach`] in `tx`.
async fn attach_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: Name,
    config_id: &str,
    mount: &MountConfig,
) -> Result<MountItem, Problem> {
    let Some(chain) = Chain::load(tx, parent).await? else {
        return Err(Problem::core(CoreProblem::NotFound));
    };
    if !chain.is_live() || chain.node().kind != Kind::Folder {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    ctx.authz()?
        .access(tx, principal, "edit", &chain.node().object())
        .await?
        .require()?;
    chain.check_room_below(1)?;
    if external(tx, parent).await? {
        return Err(read_only());
    }
    if attached_ids(tx).await?.iter().any(|id| id == config_id) {
        return Err(already_attached());
    }
    // The configured path is the only place the host tree is consulted, and only for the
    // root's identity; a missing disk still attaches, `unavailable`.
    let (identity, problem) = match read_root(ctx, mount).await {
        Ok(root) => (Some(root.identity), None),
        Err(problem) => (None, Some(problem)),
    };
    let state = if problem.is_none() {
        "scanning"
    } else {
        "unavailable"
    };
    let Resolved::Free(name) =
        resolve_name(tx, parent, name, None, OnConflict::Fail, false).await?
    else {
        return Err(Problem::internal(&UnresolvedName));
    };
    let mount_id = Uuid::now_v7();
    let folder_id = Uuid::now_v7();
    let attachment = Attachment {
        parent,
        name: &name,
        config_id,
        mount_id,
        folder_id,
        identity,
        state,
    };
    insert_node_and_mount(tx, principal, &attachment).await?;
    write_tuples(ctx, tx, principal, parent, folder_id, mount_id).await?;
    attached(ctx, tx, principal, folder_id, mount_id, state).await?;
    // D14: attaching starts a scan; a root that is not there yet attaches `unavailable`
    // and waits for the recovery check to find it before the first scan.
    if state == "scanning" {
        crate::scan::enqueue_scan(ctx, tx, mount_id).await?;
    }
    Ok(MountItem {
        id: global_id_mount(mount_id),
        config_id: config_id.to_owned(),
        folder: global_id(Kind::Folder, folder_id),
        state: state.to_owned(),
        held_removals: None,
        root_changed: false,
        last_scan_at: None,
        problem,
        entries: 0,
        last_scan: None,
        background_reading: true,
    })
}

/// Publishes the mount folder's `created` event and the mount's, and records the folder in
/// its space's changes (files design D10).
async fn attached(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    folder_id: Uuid,
    mount_id: Uuid,
    state: &str,
) -> Result<(), Problem> {
    events::node(
        ctx,
        tx,
        Some(principal),
        events::FOLDER_CREATED,
        ChangeKind::Created,
        folder_id,
        &[],
    )
    .await?;
    events::mount(ctx, tx, events::MOUNT_CREATED, mount_id, folder_id, state).await
}

/// What an attach writes: the mount folder's fields and the mount's.
struct Attachment<'a> {
    parent: Uuid,
    name: &'a Name,
    config_id: &'a str,
    mount_id: Uuid,
    folder_id: Uuid,
    identity: Option<(i64, i64)>,
    state: &'a str,
}

/// The mount folder node and the mount row.
async fn insert_node_and_mount(
    tx: &mut HouseholdTx,
    principal: &Principal,
    attachment: &Attachment<'_>,
) -> Result<(), Problem> {
    let Attachment {
        parent,
        name,
        config_id,
        mount_id,
        folder_id,
        identity,
        state,
    } = *attachment;
    let space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(parent)
    .fetch_one(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
           origin, mount_id, ext_path, created_by) \
         VALUES (core.current_household(), $1, 'folder', $2, $3, $4, $5, 'external', $6, '', $7)",
    )
    .bind(folder_id)
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(mount_id)
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let (root_dev, root_ino) = identity.unzip();
    sqlx::query(
        "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, \
           root_dev, root_ino, created_by) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(mount_id)
    .bind(config_id)
    .bind(folder_id)
    .bind(state)
    .bind(root_dev)
    .bind(root_ino)
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|error| match &error {
        // A concurrent attach of the same configured mount won the unique index.
        sqlx::Error::Database(error) if error.is_unique_violation() => already_attached(),
        _ => Problem::internal(&error),
    })?;
    Ok(())
}

/// The job kind that deletes a detached attachment's rows.
pub const DETACH_KIND: &str = "files.mount-detach";

/// What a `files.mount-detach` run deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DetachPayload {
    /// The attachment to remove.
    pub mount: Uuid,
}

impl JobPayload for DetachPayload {
    const KIND: &'static str = DETACH_KIND;
}

/// The answer of an accepted detach.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub struct DetachAccepted {
    /// The job that deletes the attachment's rows.
    pub job: String,
}

/// `DELETE /mounts/{id}`: detaches an attachment and queues the deletion of its rows.
///
/// # Errors
///
/// `forbidden` without `core/household#manage`, `not-found` for an attachment this
/// household does not have, `internal` when the jobs service or the database fails.
pub async fn detach(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
) -> Result<DetachAccepted, Problem> {
    detach_once(ctx, principal, id, None).await
}

/// [`detach`], keeping the result for a repeated tool call.
pub(crate) async fn detach_once(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    replay: Option<&ToolReplay>,
) -> Result<DetachAccepted, Problem> {
    require_manage(ctx, principal).await?;
    let mount = mount_uuid(id).ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let state: Option<(String,)> = sqlx::query_as(
        "SELECT state FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if state.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    sqlx::query(
        "UPDATE m_files.mounts SET state = 'detaching', scan_lease_until = NULL \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(mount)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let payload = serde_json::to_string(&DetachPayload { mount })
        .map_err(|error| Problem::internal(&error))?;
    let job = ctx
        .jobs()
        .map_err(|error| Problem::internal(&error))?
        .enqueue(
            &mut tx,
            EnqueueRequest::new(DETACH_KIND, payload).dedup_key(format!("mount-detach:{mount}")),
        )
        .await
        .map_err(JobError::into_problem)?;
    let accepted = DetachAccepted {
        job: job.to_string(),
    };
    keep(&mut tx, replay, &accepted).await?;
    tx.commit().await?;
    Ok(accepted)
}

/// `DELETE /mounts/{id}`.
async fn detach_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    headers: http::HeaderMap,
) -> Result<(StatusCode, Json<DetachAccepted>), Problem> {
    // Detach is queued work whose retry must find the same job, so the design requires
    // the key instead of best-effort replay (D14).
    if !headers.contains_key("idempotency-key") {
        return Err(Problem::validation([FieldError::new(
            "/Idempotency-Key",
            "is required to detach",
        )]));
    }
    Ok((
        StatusCode::ACCEPTED,
        Json(detach(&ctx, &principal, &id).await?),
    ))
}

/// Deletes up to 500 rows of a detaching attachment, deepest first, with their `deleted`
/// events and tuples; on the last batch it removes the mount and publishes
/// `mount.deleted`. Returns `true` when nothing is left. The host directory is never
/// touched (D14).
///
/// # Errors
///
/// The failures of the transaction, the events service, authorization or the database.
pub async fn detach_step(ctx: &ModuleCtx, scope: &TxScope, mount: Uuid) -> Result<bool, Problem> {
    let mut tx = ctx.begin(scope).await?;
    // The mount row is the per-attachment mutex: a second worker waits here and sees the
    // row gone once the first committed its final batch.
    let state: Option<(String,)> = sqlx::query_as(
        "SELECT state FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if state.is_none() {
        tx.commit().await?;
        return Ok(true);
    }
    // First, while the mount's folder still says where they were.
    if crate::missing::delete_batch(ctx, &mut tx, scope, mount, None).await? > 0 {
        tx.commit().await?;
        return Ok(false);
    }
    let rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(
        "SELECT id, kind, space_id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND mount_id = $1 \
         ORDER BY length(ext_path) DESC, id LIMIT 500",
    )
    .bind(mount)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if rows.is_empty() {
        remove_mount(ctx, &mut tx, mount).await?;
        tx.commit().await?;
        return Ok(true);
    }
    let ids: Vec<Uuid> = rows.iter().map(|(id, ..)| *id).collect();
    lock_nodes(&mut tx, &ids).await?;
    let authz = ctx.authz()?;
    let mut changes: BTreeMap<Uuid, Vec<(GlobalId, ChangeKind)>> = BTreeMap::new();
    for (id, kind, space) in rows {
        let kind = Kind::parse(&kind)?;
        let data = events::NodeData::load(&mut tx, id).await?;
        events::publish(
            ctx,
            &mut tx,
            None,
            &data,
            events::verb(kind, Verb::Deleted),
            &[],
        )
        .await?;
        authz
            .remove_object_scoped(&mut tx, scope, &ObjectRef::new(kind.type_name(), id))
            .await?;
        changes.entry(space).or_default().push((
            GlobalId::from_parts(crate::MODULE_ID, kind.segment(), id)
                .map_err(|error| Problem::internal(&error))?,
            ChangeKind::Destroyed,
        ));
    }
    sqlx::query(
        "DELETE FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)",
    )
    .bind(&ids)
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let mut by_collection: BTreeMap<Uuid, Vec<(GlobalId, ChangeKind)>> = BTreeMap::new();
    for (space, entries) in changes {
        let root = crate::changes::root_of(&mut tx, space).await?;
        by_collection.entry(root).or_default().extend(entries);
    }
    for (root, entries) in by_collection {
        crate::changes::record(ctx, &mut tx, root, &entries).await?;
    }
    tx.commit().await?;
    Ok(false)
}

/// Deletes the row of an attachment that has no nodes left and publishes `mount.deleted`.
async fn remove_mount(ctx: &ModuleCtx, tx: &mut HouseholdTx, mount: Uuid) -> Result<(), Problem> {
    let folder: Option<Uuid> = sqlx::query_scalar(
        "DELETE FROM m_files.mounts \
         WHERE household_id = core.current_household() AND id = $1 RETURNING folder_id",
    )
    .bind(mount)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let Some(folder) = folder else {
        return Ok(());
    };
    events::mount(ctx, tx, events::MOUNT_DELETED, mount, folder, "deleted").await
}

/// Runs `files.mount-detach` jobs.
#[derive(Debug)]
pub struct DetachJob;

impl JobHandler for DetachJob {
    fn run(&self, ctx: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<DetachPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(scope) = ctx.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::new("not-household").unwrap_or(ErrorCode::PANICKED),
                };
            };
            let Some(module) = crate::jobs::module_context() else {
                return retry("not-ready");
            };
            let mut cancelled = std::pin::pin!(ctx.cancelled());
            loop {
                tokio::select! {
                    () = &mut cancelled => {
                        return JobOutcome::Retry { after: None, code: ErrorCode::CANCELLED };
                    }
                    step = detach_step(module, &scope, payload.mount) => match step {
                        Ok(true) => return JobOutcome::Done,
                        Ok(false) => {}
                        Err(error) => {
                            tracing::warn!(?error, mount = %payload.mount, "detach failed");
                            return retry("detach-failed");
                        }
                    },
                }
            }
        })
    }
}

/// A failure worth another attempt.
fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED),
    }
}

/// The mount folder's `parent` tuple and the mount's `folder` relation.
async fn write_tuples(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    folder_id: Uuid,
    mount_id: Uuid,
) -> Result<(), Problem> {
    ctx.authz()?
        .write(
            tx,
            principal,
            &[
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/folder", folder_id),
                    "parent",
                    SubjectRef::new("files/folder", parent),
                )),
                TupleWrite::permanent(TupleKey::new(
                    ObjectRef::new("files/mount", mount_id),
                    "folder",
                    SubjectRef::new("files/folder", folder_id),
                )),
            ],
            &[],
        )
        .await?;
    Ok(())
}

/// Raised when name resolution answers something other than a free name.
struct UnresolvedName;

impl std::fmt::Display for UnresolvedName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("name resolution answered no free name")
    }
}

impl std::fmt::Debug for UnresolvedName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UnresolvedName")
    }
}

impl std::error::Error for UnresolvedName {}

/// `stube:files:mount:<uuid>`.
fn global_id_mount(id: Uuid) -> String {
    format!("stube:files:mount:{id}")
}

/// The household's attachments.
///
/// # Errors
///
/// `forbidden` without `manage`, `household-required`, or `internal`.
pub async fn list(ctx: &ModuleCtx, principal: &Principal) -> Result<Vec<MountItem>, Problem> {
    managed_household(ctx, principal).await?;
    items(ctx, principal, None).await
}

/// The household's attachments, or only the one with the UUID `only`.
async fn items(
    ctx: &ModuleCtx,
    principal: &Principal,
    only: Option<Uuid>,
) -> Result<Vec<MountItem>, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let offered = Offered::read(ctx).await?;
    let mut tx = ctx.begin(&scope).await?;
    let rows: Vec<MountRow> = sqlx::query_as(
        "SELECT id, config_id, folder_id, state, held_removals, last_scan_at, \
                root_dev, root_ino, last_scan::text, \
                (SELECT count(*) FROM m_files.nodes n \
                  WHERE n.household_id = m.household_id AND n.mount_id = m.id \
                    AND n.origin = 'external' AND n.ext_path <> ''), background_reading \
           FROM m_files.mounts m WHERE household_id = core.current_household() \
            AND ($1::uuid IS NULL OR id = $1) \
          ORDER BY created_at, id",
    )
    .bind(only)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.rollback().await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let spec = offered.allowed(scope.household(), &row.1);
        items.push(mount_item(ctx, spec, row).await);
    }
    Ok(items)
}

/// One attachment row, with its last scan as JSON text and how many entries it holds.
type MountRow = (
    Uuid,
    String,
    Uuid,
    String,
    Option<i64>,
    Option<OffsetDateTime>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    i64,
    bool,
);

/// [`MountRow`] as the API shows it; `spec` is its configured mount while the household may
/// use it.
async fn mount_item(ctx: &ModuleCtx, spec: Option<&MountConfig>, row: MountRow) -> MountItem {
    let (
        id,
        config_id,
        folder_id,
        state,
        held_removals,
        last_scan_at,
        root_dev,
        root_ino,
        last_scan,
        entries,
        background_reading,
    ) = row;
    let scan: Option<Value> = last_scan.and_then(|text| serde_json::from_str(&text).ok());
    let finished = scan
        .as_ref()
        .is_some_and(|scan| scan["partial"] == Value::Bool(false));
    let mut root_changed = false;
    let problem = match (state.as_str(), spec) {
        ("unavailable", None) => Some(MountProblem::NotAllowed),
        ("unavailable", Some(spec)) => match read_root(ctx, spec).await {
            Err(problem) => Some(problem),
            Ok(root) => {
                root_changed = root_dev
                    .zip(root_ino)
                    .is_some_and(|stored| !crate::file_id::matches(stored, root.identity));
                // An unmounted disk leaves an empty directory with another identity:
                // "empty" is what a person can act on.
                if root.empty && entries > 0 {
                    Some(MountProblem::Empty)
                } else {
                    root_changed.then_some(MountProblem::Replaced)
                }
            }
        },
        ("ready", _) if scan.is_some() && !finished => Some(MountProblem::ScanFailed),
        _ => None,
    };
    MountItem {
        id: global_id_mount(id),
        config_id,
        folder: global_id(Kind::Folder, folder_id),
        state,
        held_removals,
        root_changed,
        last_scan_at: last_scan_at.map(|at| {
            at.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()
        }),
        problem,
        entries,
        last_scan: scan
            .filter(|_| finished)
            .and_then(|scan| serde_json::from_value(scan).ok()),
        background_reading,
    }
}

/// Switches reading in the background for one attachment on or off.
///
/// # Errors
///
/// `forbidden` without `core/household#manage`, `not-found` for an attachment this household
/// does not have, or `internal`.
pub async fn change(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: &str,
    change: ChangeMount,
) -> Result<MountItem, Problem> {
    require_manage(ctx, principal).await?;
    let not_found = || Problem::core(CoreProblem::NotFound);
    let mount = mount_uuid(id).ok_or_else(not_found)?;
    let mut tx = ctx.begin(&TxScope::from_principal(principal)?).await?;
    let changed: Option<(Uuid, String)> = sqlx::query_as(
        "UPDATE m_files.mounts SET background_reading = $2 \
         WHERE household_id = core.current_household() AND id = $1 AND background_reading <> $2 \
         RETURNING folder_id, state",
    )
    .bind(mount)
    .bind(change.background_reading)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if let Some((folder, state)) = changed {
        let on = change.background_reading;
        events::mount_switched(ctx, &mut tx, mount, folder, &state, on).await?;
    }
    tx.commit().await?;
    (items(ctx, principal, Some(mount)).await?.pop()).ok_or_else(not_found)
}

/// One attachment.
///
/// # Errors
///
/// `forbidden` without `manage`, `not-found` for an unknown attachment, or `internal`.
pub async fn show(ctx: &ModuleCtx, principal: &Principal, id: &str) -> Result<MountItem, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let uuid = mount_uuid(id).ok_or_else(not_found)?;
    managed_household(ctx, principal).await?;
    items(ctx, principal, Some(uuid))
        .await?
        .pop()
        .ok_or_else(not_found)
}

/// `POST /mounts`.
async fn attach_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<MountItem>), Problem> {
    let request: AttachRequest = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok((
        StatusCode::CREATED,
        Json(attach(&ctx, &principal, request).await?),
    ))
}

/// `GET /mounts`.
async fn list_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<Json<Mounts<MountItem>>, Problem> {
    Ok(Json(Mounts {
        items: list(&ctx, &principal).await?,
    }))
}

/// `GET /mounts/{id}`.
async fn get_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<Json<MountItem>, Problem> {
    Ok(Json(show(&ctx, &principal, &id).await?))
}

/// `PATCH /mounts/{id}`.
async fn change_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<String>,
    body: axum::body::Bytes,
) -> Result<Json<MountItem>, Problem> {
    let request: ChangeMount = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([FieldError::new("", e.to_string())]))?;
    Ok(Json(change(&ctx, &principal, &id, request).await?))
}

/// The body of `PUT /admin/files/mounts/{id}/households`.
#[derive(Debug, Deserialize, stube_sdk::openapi::ToSchema)]
pub struct HouseholdList {
    /// Household UUIDs, `["*"]` for everyone, or `[]` for the configured list alone.
    pub households: Vec<String>,
}

/// Parses a [`HouseholdList`] body, pointing at the member that is wrong.
fn parse_households(body: &[u8]) -> Result<Vec<String>, Problem> {
    let invalid =
        |pointer: String, detail: &str| Problem::validation([FieldError::new(pointer, detail)]);
    let value: Value =
        serde_json::from_slice(body).map_err(|error| invalid(String::new(), &error.to_string()))?;
    let Value::Object(mut members) = value else {
        return Err(invalid(String::new(), "must be an object"));
    };
    if let Some(key) = members.keys().find(|key| key.as_str() != "households") {
        return Err(invalid(
            format!("/{key}"),
            "is not a member of this request",
        ));
    }
    let Some(value) = members.remove("households") else {
        return Err(invalid("/households".to_owned(), "is required"));
    };
    let Value::Array(items) = value else {
        return Err(invalid("/households".to_owned(), "must be an array"));
    };
    let mut households: Vec<String> = Vec::with_capacity(items.len());
    for (index, item) in items.into_iter().enumerate() {
        let Value::String(entry) = item else {
            return Err(invalid(format!("/households/{index}"), "must be a string"));
        };
        if households.contains(&entry) {
            return Err(invalid(format!("/households/{index}"), "is listed twice"));
        }
        households.push(entry);
    }
    if let Some(index) = invalid_household(&households) {
        return Err(invalid(
            format!("/households/{index}"),
            "must be `*` alone or a lowercase hyphenated household UUID",
        ));
    }
    Ok(households)
}

/// The attach operation.
fn attach_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("attachMount"))
        .tag("files")
        .request_body(Some(json_body("AttachMount")))
        .response("201", described("The new attachment", "MountItem"))
        .response(
            "409",
            crate::scan::problem_response(
                "The household attached the mount already, or the name is taken",
            ),
        )
        .build()
}

/// The operation of `PATCH /mounts/{id}`.
fn change_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("changeMount"))
        .tag("files")
        .request_body(Some(json_body("ChangeMount")))
        .response("200", described("The changed attachment", "MountItem"))
        .response("404", Response::new("No such attachment"))
        .build()
}

/// The schemas the attachment operations reference.
fn mount_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    for (name, schema) in [
        ("AttachMount", AttachRequest::schema()),
        ("ChangeMount", ChangeMount::schema()),
        ("AvailableMount", AvailableMount::schema()),
        ("AvailableMounts", Mounts::<AvailableMount>::schema()),
        ("AttachedMounts", Mounts::<MountItem>::schema()),
        ("MountItem", MountItem::schema()),
        ("MountProblem", MountProblem::schema()),
        ("MountScan", crate::scan::Report::schema()),
    ] {
        components.schemas.insert(name.to_owned(), schema);
    }
    components
}

/// The detach operation.
fn detach_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("detachMount"))
        .tag("files")
        .response(
            "202",
            described(
                "The job that deletes the attachment's rows",
                "DetachAccepted",
            ),
        )
        .response("404", Response::new("No such attachment"))
        .build()
}

/// The schemas the detach operation references.
fn detach_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("DetachAccepted".to_owned(), DetachAccepted::schema());
    components
}

/// `GET /api/v1/admin/files/mounts`.
async fn admin_list_route(
    State(ctx): State<ModuleCtx>,
) -> Result<(ETag, Json<AdminMounts>), Problem> {
    let (version, mounts) = admin_list(&ctx).await?;
    Ok((version, Json(mounts)))
}

/// `PUT /api/v1/admin/files/mounts/{id}/households`.
async fn admin_households_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<String>,
    if_match: IfMatch,
    body: axum::body::Bytes,
) -> Result<(ETag, Json<AdminMount>), Problem> {
    let households = parse_households(&body)?;
    let (version, mount) =
        admin_set_households(&ctx, &principal, &id, &households, &if_match).await?;
    Ok((version, Json(mount)))
}

/// The mount routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str, status: &str, description: &str, schema: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .response(status, described(description, schema))
            .build()
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts/available",
            get(available_route),
            op(
                "listAvailableMounts",
                "200",
                "The mounts this household may attach",
                "AvailableMounts",
            ),
        )
        .with_components(mount_components()),
        RouteSpec::new(
            1,
            Method::POST,
            "/mounts",
            post(attach_route),
            attach_operation(),
        )
        .with_components(mount_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts",
            get(list_route),
            op(
                "listMounts",
                "200",
                "The household's attachments",
                "AttachedMounts",
            ),
        )
        .with_components(mount_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts/{id}",
            get(get_route),
            op("getMount", "200", "The attachment", "MountItem"),
        )
        .with_components(mount_components()),
        RouteSpec::new(
            1,
            Method::PATCH,
            "/mounts/{id}",
            patch(change_route),
            change_operation(),
        )
        .with_components(mount_components()),
        RouteSpec::new(
            1,
            Method::DELETE,
            "/mounts/{id}",
            delete(detach_route),
            detach_operation(),
        )
        .with_components(detach_components()),
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts",
            get(admin_list_route),
            admin_list_operation(),
        )
        .with_instance_admin()
        .with_components(admin_components()),
        RouteSpec::new(
            1,
            Method::PUT,
            "/mounts/{id}/households",
            put(admin_households_route),
            admin_set_operation(),
        )
        .with_instance_admin()
        .with_components(admin_components()),
    ]
}

/// `GET /api/v1/admin/files/mounts`.
fn admin_list_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("listAdminMounts"))
        .tag("admin")
        .response(
            "200",
            versioned(
                "Every configured mount with its configured, admin-set and effective households",
                "AdminMounts",
            ),
        )
        .build()
}

/// `PUT /api/v1/admin/files/mounts/{id}/households`.
fn admin_set_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("setAdminMountHouseholds"))
        .tag("admin")
        .parameter(mount_parameter())
        .parameter(version_parameter())
        .request_body(Some(json_body("HouseholdList")))
        .response(
            "200",
            versioned("The mount with its new admin-set households", "AdminMount"),
        )
        .response("412", changed_since())
        .build()
}

/// The `{id}` path parameter of the admin routes: a mount's configuration key.
pub(crate) fn mount_parameter() -> Parameter {
    let mut parameter = Parameter::new("id");
    parameter.parameter_in = ParameterIn::Path;
    parameter.required = Required::True;
    parameter.description = Some("The mount's id".to_owned());
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    parameter
}

/// The optional `If-Match` header of a change by a server admin.
pub(crate) fn version_parameter() -> Parameter {
    let mut parameter = Parameter::new("If-Match");
    parameter.parameter_in = ParameterIn::Header;
    parameter.required = Required::False;
    parameter.description = Some("The `ETag` the mounts were read with".to_owned());
    parameter.schema =
        Some(Schema::Object(ObjectBuilder::new().schema_type(Type::String).build()).into());
    parameter
}

/// The answer to a change with an old [`version_parameter`].
pub(crate) fn changed_since() -> Response {
    Response::new("The mounts changed since they were read")
}

/// A required JSON request body with the schema `name`.
pub(crate) fn json_body(name: &str) -> RequestBody {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    body
}

/// Like [`described`], with the version a [`version_parameter`] names.
pub(crate) fn versioned(description: &str, name: &str) -> Response {
    let mut response = described(description, name);
    let version = Schema::Object(ObjectBuilder::new().schema_type(Type::String).build());
    response
        .headers
        .insert("ETag".to_owned(), Header::new(version).into());
    response
}

/// A JSON response carrying the schema `name`.
pub(crate) fn described(description: &str, name: &str) -> Response {
    let mut response = Response::new(description);
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name(name))).into(),
    );
    response
}

/// The schemas the admin operations reference.
pub(crate) fn admin_components() -> Components {
    use stube_sdk::openapi::PartialSchema as _;

    let mut components = Components::new();
    components
        .schemas
        .insert("AdminMount".to_owned(), AdminMount::schema());
    components
        .schemas
        .insert("AdminMounts".to_owned(), AdminMounts::schema());
    components
        .schemas
        .insert("HouseholdList".to_owned(), HouseholdList::schema());
    components
        .schemas
        .insert("AdminAdded".to_owned(), AdminAdded::schema());
    components
        .schemas
        .insert("Withheld".to_owned(), Withheld::schema());
    components
}
