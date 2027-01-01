//! The node shape the REST routes return (files design D7, `files-tree` spec).

use stube_sdk::openapi::ToSchema;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::serde::rfc3339;
use uuid::Uuid;

use crate::tree::{Kind, global_id};

/// One folder or file as `/api/files/v1` returns it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ToSchema)]
#[schema(as = FilesNode)]
pub struct NodeItem {
    /// The node's global ID.
    pub id: String,
    /// `folder` or `file`.
    #[schema(value_type = String)]
    pub kind: &'static str,
    /// The space the node belongs to.
    #[schema(value_type = String, format = "uuid")]
    pub space: Uuid,
    /// The parent folder's global ID; `null` when it is invisible or the node is a root.
    #[schema(required)]
    pub parent: Option<String>,
    /// The name.
    pub name: String,
    /// The size in bytes; `null` for folders.
    #[schema(required)]
    pub size: Option<i64>,
    /// The media type, when known.
    #[schema(required)]
    pub media_type: Option<String>,
    /// When the row was created.
    #[serde(with = "rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub created_at: OffsetDateTime,
    /// When the row last changed.
    #[serde(with = "rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub modified_at: OffsetDateTime,
    /// The account of the last change.
    #[schema(required, value_type = Option<String>, format = "uuid")]
    pub modified_by: Option<Uuid>,
    /// The row version (metadata `ETag`).
    pub version: i64,
    /// The content version (content `ETag`).
    pub content_version: i64,
    /// `managed` or `external`.
    #[schema(value_type = String)]
    pub origin: &'static str,
    /// The BLAKE3 hash in hex; `null` for external files.
    #[schema(required)]
    pub blake3: Option<String>,
    /// Whether the bytes are readable now (an unavailable mount is not).
    pub available: bool,
    /// What a folder holds; only a folder listing sets it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub child_count: Option<ChildCount>,
    /// Whether the words on a scan were read; only a listing and `POST /nodes/stat` set it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub scan_text: Option<crate::scan_text::Reading>,
    /// Supplier, date and amount, when a person wrote them; only a listing and
    /// `POST /nodes/stat` set it, and never for a share link.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub paperwork: Option<crate::paperwork::Paperwork>,
    /// Whether this is the top of a whole space; only a share link is told, and only when it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub whole_space: Option<bool>,
}

/// The live entries of a folder, each number stopping at 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, ToSchema)]
#[schema(as = FilesChildCount)]
pub struct ChildCount {
    /// Entries whose name does not start with a dot.
    pub shown: u32,
    /// Entries whose name starts with a dot. Left out once `shown` is at the cap: the total
    /// is "that many or more" whatever they add, and counting them reads the whole folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub hidden: Option<u32>,
}

impl ChildCount {
    /// A number this high means "this many or more".
    pub const CAP: u32 = 1000;
}

/// The columns of one node row, in the order every query selects them.
pub type NodeRow = (
    Uuid,
    String,
    Uuid,
    Option<Uuid>,
    String,
    i64,
    Option<String>,
    OffsetDateTime,
    OffsetDateTime,
    Option<Uuid>,
    i64,
    i64,
    String,
    Option<Vec<u8>>,
);

/// The `SELECT` list matching [`NodeRow`].
pub const NODE_COLUMNS: &str = "id, kind, space_id, parent_id, name, size, media_type, \
                                created_at, modified_at, modified_by, version, content_version, \
                                origin, blob_hash";

impl NodeItem {
    /// The item as `principal` may see it: a share link's bearer learns nothing about
    /// the household around what was shared, so neither the space nor who changed it.
    /// `origin` stays: a file on a mounted folder cannot be downloaded through a link. That a
    /// whole space was shared is said as well, because its name is that of everybody's own.
    /// Call it before [`Self::with_parent`], which takes away what tells the top of a space.
    #[must_use]
    pub(crate) fn shown_to(mut self, principal: &stube_sdk::Principal) -> Self {
        if principal.kind() == stube_sdk::PrincipalKind::Link {
            self.space = Uuid::nil();
            self.modified_by = None;
            self.whole_space = self.parent.is_none().then_some(true);
        }
        self
    }

    /// The item of `row`.
    ///
    /// # Errors
    ///
    /// `internal` for a `kind`, `origin` or parent hash the database should not hold.
    pub fn from_row(row: NodeRow) -> Result<Self, stube_sdk::Problem> {
        let (
            id,
            kind,
            space,
            parent,
            name,
            size,
            media_type,
            created_at,
            modified_at,
            modified_by,
            version,
            content_version,
            origin,
            blob_hash,
        ) = row;
        let kind = Kind::parse(&kind)?;
        let origin = match origin.as_str() {
            "managed" => "managed",
            "external" => "external",
            other => {
                return Err(stube_sdk::Problem::internal(&UnknownValue(
                    "origin",
                    other.to_owned(),
                )));
            }
        };
        Ok(Self {
            id: global_id(kind, id),
            kind: match kind {
                Kind::Folder => "folder",
                Kind::File => "file",
            },
            space,
            parent: parent.map(|p| global_id(Kind::Folder, p)),
            name,
            size: (kind == Kind::File).then_some(size),
            media_type,
            created_at,
            modified_at,
            modified_by,
            version,
            content_version,
            origin,
            blake3: blob_hash.as_deref().map(hex),
            available: true,
            child_count: None,
            scan_text: None,
            paperwork: None,
            whole_space: None,
        })
    }

    /// The same item with `parent` replaced, for the visible-ancestor rule (D27).
    #[must_use]
    pub fn with_parent(mut self, parent: Option<String>) -> Self {
        self.parent = parent;
        self
    }
}

/// `bytes` as lowercase hex.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;

    bytes.iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// A column value the code does not know.
#[derive(Debug, thiserror::Error)]
#[error("unknown {0} `{1}`")]
pub struct UnknownValue(&'static str, String);
