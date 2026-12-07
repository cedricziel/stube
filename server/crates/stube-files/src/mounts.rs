//! External mounts (files design D14, tasks 25.1 and 25.2): the configured mounts an
//! instance admin offers a household, attaching one as a folder in managed space, and
//! showing attachments. Nothing here reads or writes the host tree; the scan job does
//! that once jobs-and-events wires the module job runtime.
//!
//! No response ever carries a host path: configured mounts are identified by their
//! configuration key and attachments by their global IDs.

use axum::Json;
use axum::extract::{Path, State};
use axum::routing::{get, post};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{CoreProblem, HouseholdId, ModuleCtx, Principal, Problem, RouteSpec};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::config::FilesConfig;
use crate::names::Name;
use crate::tree::{Chain, Kind, OnConflict, Resolved, global_id, resolve_name};

/// The module id, which every problem type and relation belongs to.
const MODULE: &str = crate::MODULE_ID;

/// A configured mount the household may attach.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AvailableMount {
    /// The configuration key, never the host path.
    pub config_id: String,
    /// A label safe to show: the configuration key.
    pub label: String,
    /// Whether the household already attached it.
    pub attached: bool,
}

/// The body of the mount listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mounts<T> {
    /// The items.
    pub items: Vec<T>,
}

/// An attachment as household admins see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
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
}

/// The body of `POST /mounts`.
#[derive(Debug, Deserialize)]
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
    let config = config(ctx)?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let attached = attached_ids(&mut tx).await?;
    tx.rollback().await?;
    Ok(config
        .external_mounts
        .iter()
        .filter(|(_, mount)| allowed(household, mount))
        .map(|(config_id, _)| AvailableMount {
            config_id: config_id.clone(),
            label: config_id.clone(),
            attached: attached.iter().any(|id| id == config_id),
        })
        .collect())
}

/// Whether `household` may attach the configured mount.
fn allowed(household: HouseholdId, mount: &crate::config::MountConfig) -> bool {
    mount
        .households
        .iter()
        .any(|entry| entry == "*" || entry.parse::<Uuid>().is_ok_and(|id| id == household.uuid()))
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
    let household = managed_household(ctx, principal).await?;
    let config_id = request.config_id.trim().to_owned();
    let mount = config(ctx)?
        .external_mounts
        .get(&config_id)
        .filter(|mount| allowed(household, mount))
        .cloned()
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    let parent = crate::nodes::node_id(&request.parent)?;
    let name = Name::parse(&request.name, "/name")?;
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let item = attach_in(ctx, &mut tx, principal, parent, name, &config_id, &mount).await?;
    tx.commit().await?;
    Ok(item)
}

/// [`attach`] in `tx`.
async fn attach_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    name: Name,
    config_id: &str,
    mount: &crate::config::MountConfig,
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
    let identity = root_identity(mount);
    let state = if identity.is_some() {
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
    Ok(MountItem {
        id: global_id_mount(mount_id),
        config_id: config_id.to_owned(),
        folder: global_id(Kind::Folder, folder_id),
        state: state.to_owned(),
        held_removals: None,
        root_changed: false,
        last_scan_at: None,
    })
}

/// The root's `(device, inode)` as the configured path reports it, if it exists.
fn root_identity(mount: &crate::config::MountConfig) -> Option<(u64, u64)> {
    let metadata = std::fs::metadata(&mount.path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        Some((metadata.dev(), metadata.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        Some((0, 0))
    }
}

/// What an attach writes: the mount folder's fields and the mount's.
struct Attachment<'a> {
    parent: Uuid,
    name: &'a Name,
    config_id: &'a str,
    mount_id: Uuid,
    folder_id: Uuid,
    identity: Option<(u64, u64)>,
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
    .bind(root_dev.and_then(|dev| i64::try_from(dev).ok()))
    .bind(root_ino.and_then(|ino| i64::try_from(ino).ok()))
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
    let scope = TxScope::from_principal(principal)?;
    managed_household(ctx, principal).await?;
    let mut tx = ctx.begin(&scope).await?;
    let rows: Vec<MountRow> = sqlx::query_as(
        "SELECT id, config_id, folder_id, state, held_removals, last_scan_at \
           FROM m_files.mounts WHERE household_id = core.current_household() \
          ORDER BY created_at, id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.rollback().await?;
    Ok(rows.into_iter().map(mount_item).collect())
}

/// One attachment row.
type MountRow = (
    Uuid,
    String,
    Uuid,
    String,
    Option<i64>,
    Option<OffsetDateTime>,
);

/// [`MountRow`] as the API shows it.
fn mount_item(row: MountRow) -> MountItem {
    let (id, config_id, folder_id, state, held_removals, last_scan_at) = row;
    MountItem {
        id: global_id_mount(id),
        config_id,
        folder: global_id(Kind::Folder, folder_id),
        state,
        held_removals,
        root_changed: false,
        last_scan_at: last_scan_at.map(|at| {
            at.format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default()
        }),
    }
}

/// One attachment.
///
/// # Errors
///
/// `forbidden` without `manage`, `not-found` for an unknown attachment, or `internal`.
pub async fn show(ctx: &ModuleCtx, principal: &Principal, id: &str) -> Result<MountItem, Problem> {
    let not_found = || Problem::core(CoreProblem::NotFound);
    let uuid = id
        .strip_prefix("stube:files:mount:")
        .and_then(|raw| Uuid::parse_str(raw).ok())
        .ok_or_else(not_found)?;
    let scope = TxScope::from_principal(principal)?;
    managed_household(ctx, principal).await?;
    let mut tx = ctx.begin(&scope).await?;
    let row: Option<MountRow> = sqlx::query_as(
        "SELECT id, config_id, folder_id, state, held_removals, last_scan_at \
           FROM m_files.mounts \
          WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(uuid)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    tx.rollback().await?;
    row.map(mount_item).ok_or_else(not_found)
}

/// `POST /mounts`.
async fn attach_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    body: axum::body::Bytes,
) -> Result<(StatusCode, Json<MountItem>), Problem> {
    let request: AttachRequest = serde_json::from_slice(&body)
        .map_err(|e| Problem::validation([stube_sdk::FieldError::new("", e.to_string())]))?;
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

/// The mount routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let op = |id: &str| {
        OperationBuilder::new()
            .operation_id(Some(id))
            .tag("files")
            .build()
    };
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts/available",
            get(available_route),
            op("listAvailableMounts"),
        ),
        RouteSpec::new(
            1,
            Method::POST,
            "/mounts",
            post(attach_route),
            op("attachMount"),
        ),
        RouteSpec::new(1, Method::GET, "/mounts", get(list_route), op("listMounts")),
        RouteSpec::new(
            1,
            Method::GET,
            "/mounts/{id}",
            get(get_route),
            op("getMount"),
        ),
    ]
}
