//! Events (files design D10): every mutating transaction publishes one event per node it
//! changed, so server-side subscribers (Photos, Music) follow the tree without polling.
//! None of them is client-visible: their data holds full paths, which a member who can see
//! one nested node must not learn, so clients follow `StateChange` and `/changes` instead.

use serde_json::{Map, Value};
use stube_sdk::db::sqlx;
use stube_sdk::events::{EventEnvelope, EventType, NewEvent};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{ChangeKind, CoreProblem, GlobalId, HouseholdTx, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::items::hex;
use crate::tree::{Chain, Kind};

/// The event a new file publishes.
pub const FILE_CREATED: &str = "dev.stube.files.file.created";
/// The event a rename or content change of a file publishes.
pub const FILE_UPDATED: &str = "dev.stube.files.file.updated";
/// The event a file's new parent (or space) publishes.
pub const FILE_MOVED: &str = "dev.stube.files.file.moved";
/// The event a file moved to the trash publishes.
pub const FILE_TRASHED: &str = "dev.stube.files.file.trashed";
/// The event a restored file publishes.
pub const FILE_RESTORED: &str = "dev.stube.files.file.restored";
/// The event a permanently deleted file publishes.
pub const FILE_DELETED: &str = "dev.stube.files.file.deleted";
/// The event a new folder publishes.
pub const FOLDER_CREATED: &str = "dev.stube.files.folder.created";
/// The event a renamed folder publishes.
pub const FOLDER_UPDATED: &str = "dev.stube.files.folder.updated";
/// The event a folder's new parent publishes.
pub const FOLDER_MOVED: &str = "dev.stube.files.folder.moved";
/// The event a folder moved to the trash publishes.
pub const FOLDER_TRASHED: &str = "dev.stube.files.folder.trashed";
/// The event a restored folder publishes.
pub const FOLDER_RESTORED: &str = "dev.stube.files.folder.restored";
/// The event a permanently deleted folder publishes.
pub const FOLDER_DELETED: &str = "dev.stube.files.folder.deleted";
/// The event an attached mount publishes.
pub const MOUNT_CREATED: &str = "dev.stube.files.mount.created";
/// The event a mount's state or scan result publishes.
pub const MOUNT_UPDATED: &str = "dev.stube.files.mount.updated";
/// The event a detached mount publishes.
pub const MOUNT_DELETED: &str = "dev.stube.files.mount.deleted";

/// Every event type Files publishes; all are server-only (`design D10`).
#[must_use]
pub fn event_types() -> Vec<EventType> {
    [
        FILE_CREATED,
        FILE_UPDATED,
        FILE_MOVED,
        FILE_TRASHED,
        FILE_RESTORED,
        FILE_DELETED,
        FOLDER_CREATED,
        FOLDER_UPDATED,
        FOLDER_MOVED,
        FOLDER_TRASHED,
        FOLDER_RESTORED,
        FOLDER_DELETED,
        MOUNT_CREATED,
        MOUNT_UPDATED,
        MOUNT_DELETED,
    ]
    .into_iter()
    .map(EventType::new)
    .collect()
}

/// The event a node's kind publishes for `verb`.
#[must_use]
pub const fn verb(kind: Kind, verb: Verb) -> &'static str {
    match (kind, verb) {
        (Kind::File, Verb::Created) => FILE_CREATED,
        (Kind::File, Verb::Updated) => FILE_UPDATED,
        (Kind::File, Verb::Moved) => FILE_MOVED,
        (Kind::File, Verb::Trashed) => FILE_TRASHED,
        (Kind::File, Verb::Restored) => FILE_RESTORED,
        (Kind::File, Verb::Deleted) => FILE_DELETED,
        (Kind::Folder, Verb::Created) => FOLDER_CREATED,
        (Kind::Folder, Verb::Updated) => FOLDER_UPDATED,
        (Kind::Folder, Verb::Moved) => FOLDER_MOVED,
        (Kind::Folder, Verb::Trashed) => FOLDER_TRASHED,
        (Kind::Folder, Verb::Restored) => FOLDER_RESTORED,
        (Kind::Folder, Verb::Deleted) => FOLDER_DELETED,
    }
}

/// What happened to a node, for [`verb`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verb {
    /// It appeared.
    Created,
    /// Its name, content or media type changed.
    Updated,
    /// Its parent or space changed.
    Moved,
    /// It went to the trash.
    Trashed,
    /// It left the trash.
    Restored,
    /// It was deleted permanently.
    Deleted,
}

/// One node as the event data (and a snapshot record) describes it (files design D10).
#[derive(Debug, Clone, PartialEq)]
pub struct NodeData {
    /// The node's id.
    pub id: Uuid,
    /// Folder or file.
    pub kind: Kind,
    /// The space root, whose collection the event names.
    pub root: Uuid,
    /// The space.
    pub space: Uuid,
    /// The account whose home the space is; `None` for any other space.
    pub account: Option<Uuid>,
    /// The parent folder; `None` for a space root.
    pub parent: Option<Uuid>,
    /// The name.
    pub name: String,
    /// The path from the space root, e.g. `Photos/Pixel 9/IMG_0042.HEIC` (D10).
    pub path: String,
    /// The size in bytes; zero for folders.
    pub size: i64,
    /// The media type, when known.
    pub media_type: Option<String>,
    /// When the content last changed.
    pub modified_at: OffsetDateTime,
    /// `managed` or `external`.
    pub origin: String,
    /// The BLAKE3 in hex; `null` for external files and folders.
    pub blake3: Option<String>,
    /// The mount, for external nodes.
    pub mount: Option<Uuid>,
    /// The content version.
    pub content_version: i64,
    /// The row version, the event's `subjectversion`.
    pub version: i64,
    /// Whether the node and every ancestor are outside the trash.
    pub live: bool,
    /// Who wrote the content, as a global ID: an account or an upload link. `None` where
    /// that is unknown.
    pub written_by: Option<String>,
    /// Where the node was before the rename or move the event is about.
    pub old: Option<OldPlace>,
}

/// The place a renamed or moved node had before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OldPlace {
    /// The path from the root of the space the node was in.
    pub path: String,
    /// The former parent folder, when it changed.
    pub parent: Option<Uuid>,
}

impl NodeData {
    /// Reads the node `id` of the transaction's household.
    ///
    /// # Errors
    ///
    /// `404 not-found` for a row this household does not have, `internal` on a database
    /// failure.
    pub async fn load(tx: &mut HouseholdTx, id: Uuid) -> Result<Self, Problem> {
        let Some(chain) = Chain::load(tx, id).await? else {
            return Err(Problem::core(CoreProblem::NotFound));
        };
        let root = chain
            .nodes()
            .last()
            .ok_or_else(|| Problem::internal(&NoRoot))?
            .id;
        let row: Row = sqlx::query_as(
            "SELECT kind, space_id, parent_id, name, size, media_type, modified_at, origin, \
                    blob_hash, mount_id, content_version, version, \
                    (SELECT s.account_id FROM m_files.spaces s \
                      WHERE s.household_id = n.household_id AND s.id = n.space_id \
                        AND s.kind = 'home'), \
                    written_by \
               FROM m_files.nodes n \
              WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let path = path_of(&chain);
        Self::from_parts(id, root, chain.is_live(), path, row)
    }

    /// The node built from a row of a query that already computed `path` and `live`.
    fn from_parts(
        id: Uuid,
        root: Uuid,
        live: bool,
        path: String,
        row: Row,
    ) -> Result<Self, Problem> {
        let (
            kind,
            space,
            parent,
            name,
            size,
            media_type,
            modified_at,
            origin,
            blob_hash,
            mount,
            content_version,
            version,
            account,
            written_by,
        ) = row;
        Ok(Self {
            id,
            kind: Kind::parse(&kind)?,
            root,
            space,
            account,
            parent,
            name,
            path,
            size,
            media_type,
            modified_at,
            origin,
            blake3: blob_hash.as_deref().map(hex),
            mount,
            content_version,
            version,
            live,
            written_by,
            old: None,
        })
    }

    /// The node's global ID, `stube:files:<folder|file>:<uuid>`.
    ///
    /// # Errors
    ///
    /// `500 internal` for a UUID the global ID type refuses.
    pub fn global(&self) -> Result<GlobalId, Problem> {
        GlobalId::from_parts(crate::MODULE_ID, self.kind.segment(), self.id)
            .map_err(|e| Problem::internal(&e))
    }

    /// The event data of `changed` (files design D10): file records carry content fields,
    /// folder records do not.
    #[must_use]
    pub fn data(&self, changed: &[&str]) -> Value {
        let mut data = Map::new();
        data.insert(
            "id".to_owned(),
            Value::String(crate::tree::global_id(self.kind, self.id)),
        );
        data.insert("space".to_owned(), Value::String(self.space.to_string()));
        data.insert(
            "account".to_owned(),
            self.account.map_or(Value::Null, |account| {
                Value::String(format!("stube:core:account:{account}"))
            }),
        );
        data.insert(
            "parent".to_owned(),
            self.parent.map_or(Value::Null, |parent| {
                Value::String(crate::tree::global_id(Kind::Folder, parent))
            }),
        );
        data.insert("name".to_owned(), Value::String(self.name.clone()));
        data.insert("path".to_owned(), Value::String(self.path.clone()));
        data.insert("origin".to_owned(), Value::String(self.origin.clone()));
        data.insert(
            "mount".to_owned(),
            self.mount.map_or(Value::Null, |mount| {
                Value::String(format!("stube:files:mount:{mount}"))
            }),
        );
        data.insert("live".to_owned(), Value::Bool(self.live));
        if let Some(old) = &self.old {
            data.insert("old_path".to_owned(), Value::String(old.path.clone()));
            if let Some(parent) = old.parent {
                data.insert(
                    "old_parent".to_owned(),
                    Value::String(crate::tree::global_id(Kind::Folder, parent)),
                );
            }
        }
        if self.kind == Kind::File {
            data.insert(
                "media_type".to_owned(),
                self.media_type.clone().map_or(Value::Null, Value::String),
            );
            data.insert("size".to_owned(), Value::from(self.size));
            data.insert(
                "modified_at".to_owned(),
                Value::String(
                    self.modified_at
                        .format(&time::format_description::well_known::Rfc3339)
                        .unwrap_or_default(),
                ),
            );
            data.insert(
                "blake3".to_owned(),
                self.blake3.clone().map_or(Value::Null, Value::String),
            );
            data.insert(
                "content_version".to_owned(),
                Value::from(self.content_version),
            );
            data.insert(
                "written_by".to_owned(),
                self.written_by.clone().map_or(Value::Null, Value::String),
            );
        }
        data.insert(
            "changed".to_owned(),
            Value::Array(
                changed
                    .iter()
                    .map(|changed| Value::from(*changed))
                    .collect(),
            ),
        );
        Value::Object(data)
    }
}

/// The columns [`NodeData`] needs, in one tuple.
type Row = (
    String,
    Uuid,
    Option<Uuid>,
    String,
    i64,
    Option<String>,
    OffsetDateTime,
    String,
    Option<Vec<u8>>,
    Option<Uuid>,
    i64,
    i64,
    Option<Uuid>,
    Option<String>,
);

/// The account whose home `space` is, if it is one.
///
/// # Errors
///
/// `internal` on a database failure.
pub(crate) async fn home_account(
    tx: &mut HouseholdTx,
    space: Uuid,
) -> Result<Option<Uuid>, Problem> {
    let account: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT account_id FROM m_files.spaces \
          WHERE household_id = core.current_household() AND id = $1 AND kind = 'home'",
    )
    .bind(space)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(account.flatten())
}

/// Whether `event` only repeats where a file is, as [`crate::place_recovery`] publishes it. A
/// move names what changed or where the file was.
pub(crate) fn repeats_place(event: &EventEnvelope) -> bool {
    event.type_ == FILE_MOVED
        && event.data.get("old_path").is_none()
        && event.data["changed"].as_array().is_some_and(Vec::is_empty)
}

/// A node whose chain has no root, which the schema forbids.
#[derive(Debug, thiserror::Error)]
#[error("a node's ancestor chain has no space root")]
struct NoRoot;

/// The space-relative path of `chain`'s node: its ancestors below the space root, then its
/// name (files design D10). The space root's own name is not part of it.
pub(crate) fn path_of(chain: &Chain) -> String {
    let nodes = chain.nodes();
    // Node first, root last: neither the node nor the root belongs to its ancestors.
    let above = nodes
        .get(1..nodes.len().saturating_sub(1))
        .unwrap_or_default();
    let mut names: Vec<&str> = above.iter().map(|node| node.name.as_str()).collect();
    names.reverse();
    names.push(chain.node().name.as_str());
    names.join("/")
}

/// Records `id` in its space's changes with `change` and publishes `type_` about it, in
/// the caller's transaction. The change goes first, so the event's state covers it (D10,
/// D11).
///
/// # Errors
///
/// As [`NodeData::load`], plus `internal` when the change log, the events service or the
/// transaction fails.
pub async fn node(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: Option<&Principal>,
    type_: &str,
    change: ChangeKind,
    id: Uuid,
    changed: &[&str],
) -> Result<(), Problem> {
    let data = NodeData::load(tx, id).await?;
    crate::changes::record(ctx, tx, data.root, &[(data.global()?, change)]).await?;
    publish(ctx, tx, principal, &data, type_, changed).await
}

/// Publishes `type_` about `data` in its own space's collection (files design D10).
///
/// # Errors
///
/// As [`publish_in`].
pub async fn publish(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: Option<&Principal>,
    data: &NodeData,
    type_: &str,
    changed: &[&str],
) -> Result<(), Problem> {
    publish_in(ctx, tx, principal, data, type_, changed, data.root).await
}

/// Publishes `type_` about `data`, naming `collection`'s space root and its state. A
/// request names both so the SSE hub can send `StateChange`; a job has no principal to
/// seal a state for and names none.
///
/// # Errors
///
/// `internal` when the events service is missing or fails, or the change service fails.
pub async fn publish_in(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: Option<&Principal>,
    data: &NodeData,
    type_: &str,
    changed: &[&str],
    collection: Uuid,
) -> Result<(), Problem> {
    let mut event = NewEvent::new(type_, data.global()?, data.data(changed).to_string())
        .subject_version(data.version);
    if let Some(principal) = principal {
        let collection = crate::changes::collection(collection);
        let state = crate::changes::service(ctx)?
            .state(tx, principal, &collection)
            .await?;
        event = event.collection(collection, state.as_str());
    }
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(tx, event)
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

/// Publishes a mount event, `type_` about the mount `id` of the attached folder `folder`.
///
/// # Errors
///
/// `internal` when the events service is missing or fails.
pub async fn mount(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    id: Uuid,
    folder: Uuid,
    state: &str,
) -> Result<(), Problem> {
    let data = mount_data(id, folder, state);
    publish_mount(ctx, tx, type_, id, &data).await
}

/// Publishes `mount.updated` for a switch that is now `background_reading`, so that modules
/// which read in the background do not wait for their schedule.
///
/// # Errors
///
/// The core's failure to record the event.
pub(crate) async fn mount_switched(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
    folder: Uuid,
    state: &str,
    background_reading: bool,
) -> Result<(), Problem> {
    let mut data = mount_data(id, folder, state);
    data["background_reading"] = background_reading.into();
    publish_mount(ctx, tx, MOUNT_UPDATED, id, &data).await
}

fn mount_data(id: Uuid, folder: Uuid, state: &str) -> Value {
    serde_json::json!({
        "id": format!("stube:files:mount:{id}"),
        "folder": crate::tree::global_id(Kind::Folder, folder),
        "state": state,
    })
}

async fn publish_mount(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    type_: &str,
    id: Uuid,
    data: &Value,
) -> Result<(), Problem> {
    let subject = GlobalId::from_parts(crate::MODULE_ID, "mount", id)
        .map_err(|error| Problem::internal(&error))?;
    ctx.events()
        .map_err(|error| Problem::internal(&error))?
        .publish(tx, NewEvent::new(type_, subject, data.to_string()))
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}
