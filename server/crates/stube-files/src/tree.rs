//! Tree primitives (files design D4, D5 and D27): the ancestor chain, liveness, depth, the
//! visible path and sibling name conflicts.
//!
//! # Lock order
//!
//! Two transactions that lock the same rows in another order wait for each other until the
//! database ends one of them, and a person sees an error. Every write to managed files takes
//! its locks in this order:
//!
//! 1. folders, from the space's root down, by ID where they are equally deep,
//! 2. the files in them that it changes, by ID when there are several,
//! 3. permissions, when it changes any,
//! 4. stored contents by hash, all in one call of [`stube_sdk::Blobs::lock`] before the first
//!    is attached or released, then the storage counters, which those calls lock,
//! 5. the space's list of changes, last.
//!
//! A write that starts with a file must not lock its folder afterwards. The foreign key does
//! that unseen: a second update of a row in one transaction checks the key again and locks the
//! folder. Such a write updates the row once.
//!
//! `lock_nodes` locks any set of files and folders like this.
//!
//! The scan of an attached folder locks that folder first, but not the entries in it (issue
//! #2764).

use std::collections::HashMap;
use std::collections::HashSet;

use http::StatusCode;
use stube_sdk::authz::{Authz, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::openapi::ToSchema;
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{BoxFuture, CoreProblem, Principal, Problem};
use uuid::Uuid;

use crate::names::{MAX_NAME_BYTES, Name, name_key};

/// The deepest a node may sit below its space root (the root is at depth 0).
///
/// Authorization's inherited-access walk stops after 32 steps (authorization design,
/// `permission-checks`: "Evaluation depth is limited"), so a deeper node could never
/// reach the grant on its space root through its parent chain. The tree stops where the
/// walk does.
pub const MAX_DEPTH: usize = 32;

/// The most ` (n)` suffixes `rename` tries.
const MAX_RENAMES: u32 = 1000;

/// `ids` in the lock order of this module: folders from the root down, then files.
pub(crate) async fn lock_order(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Vec<Uuid>, Problem> {
    sqlx::query_scalar(
        "WITH RECURSIVE up AS ( \
           SELECT id, parent_id, 0 AS depth FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = ANY($1) \
           UNION ALL \
           SELECT u.id, n.parent_id, u.depth + 1 FROM up u JOIN m_files.nodes n \
             ON n.household_id = core.current_household() AND n.id = u.parent_id \
            WHERE u.depth < $2) \
         SELECT n.id FROM m_files.nodes n \
           JOIN (SELECT id, max(depth) AS depth FROM up GROUP BY id) d ON d.id = n.id \
          WHERE n.household_id = core.current_household() \
          ORDER BY n.kind = 'file', CASE WHEN n.kind = 'file' THEN 0 ELSE d.depth END, n.id",
    )
    .bind(ids)
    .bind(i64::try_from(MAX_DEPTH + 1).unwrap_or(i64::MAX))
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// Locks the rows of `ids` in [`lock_order`] and answers how many are still there.
pub(crate) async fn lock_nodes(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<usize, Problem> {
    let ids = lock_order(tx, ids).await?;
    sqlx::query(
        "SELECT FROM unnest($1::uuid[]) WITH ORDINALITY o (id, place) \
           JOIN m_files.nodes n ON n.household_id = core.current_household() AND n.id = o.id \
          ORDER BY o.place FOR UPDATE OF n",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map(|rows| rows.len())
    .map_err(|error| Problem::internal(&error))
}

/// Whether a node is a folder or a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A folder.
    Folder,
    /// A file.
    File,
}

impl Kind {
    pub(crate) fn parse(kind: &str) -> Result<Self, Problem> {
        match kind {
            "folder" => Ok(Self::Folder),
            "file" => Ok(Self::File),
            _ => Err(Problem::internal(&UnknownKind(kind.to_owned()))),
        }
    }

    /// The authorization type, e.g. `files/folder`.
    #[must_use]
    pub const fn type_name(self) -> &'static str {
        match self {
            Self::Folder => "files/folder",
            Self::File => "files/file",
        }
    }

    /// The `<type>` segment of the node's global ID.
    #[must_use]
    pub const fn segment(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::File => "file",
        }
    }
}

/// A `kind` column value this code does not know.
#[derive(Debug, thiserror::Error)]
#[error("unknown node kind `{0}`")]
struct UnknownKind(String);

/// One node of an ancestor chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ancestor {
    /// The node id.
    pub id: Uuid,
    /// Folder or file.
    pub kind: Kind,
    /// The node's name.
    pub name: String,
    /// Its parent; `None` for a space root, and for the highest visible ancestor of a
    /// [`VisiblePath`] when the caller cannot see what is above it.
    pub parent: Option<Uuid>,
    /// Whether the node itself is in the trash.
    pub trashed: bool,
}

impl Ancestor {
    /// The node's authorization object.
    #[must_use]
    pub fn object(&self) -> ObjectRef {
        ObjectRef::new(self.kind.type_name(), self.id)
    }

    /// The node's global ID, `stube:files:<folder|file>:<uuid>`.
    #[must_use]
    pub fn global_id(&self) -> String {
        global_id(self.kind, self.id)
    }
}

/// `stube:files:<folder|file>:<id>`.
#[must_use]
pub fn global_id(kind: Kind, id: Uuid) -> String {
    format!("stube:files:{}:{id}", kind.segment())
}

/// A node and its ancestors up to the space root, node first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chain(Vec<Ancestor>);

impl Chain {
    /// Reads the chain of `node` with one recursive query; `None` when the node does not
    /// exist in the transaction's household.
    ///
    /// # Errors
    ///
    /// `internal` on a database error, `files:too-deep` when the chain is deeper than
    /// [`MAX_DEPTH`] (which no write allows).
    pub async fn load(tx: &mut HouseholdTx, node: Uuid) -> Result<Option<Self>, Problem> {
        Ok(Self::load_many(tx, &[node]).await?.remove(&node))
    }

    /// The chains of `nodes`, by node, read with one recursive query; a node that does not
    /// exist in the transaction's household has none.
    ///
    /// # Errors
    ///
    /// As [`Chain::load`], for any of them.
    pub async fn load_many(
        tx: &mut HouseholdTx,
        nodes: &[Uuid],
    ) -> Result<HashMap<Uuid, Self>, Problem> {
        // One row beyond the limit tells a too-deep chain from a full one, and the limit
        // stops the walk even if a cycle were ever written.
        let rows: Vec<(Uuid, Uuid, String, String, Option<Uuid>, bool)> = sqlx::query_as(
            "WITH RECURSIVE chain AS ( \
               SELECT id AS origin, id, kind, name, parent_id, \
                 trashed_at IS NOT NULL AS trashed, 0 AS depth \
               FROM m_files.nodes \
               WHERE household_id = core.current_household() AND id = ANY($1) \
               UNION ALL \
               SELECT c.origin, n.id, n.kind, n.name, n.parent_id, \
                 n.trashed_at IS NOT NULL, c.depth + 1 \
               FROM chain c JOIN m_files.nodes n \
                 ON n.household_id = core.current_household() AND n.id = c.parent_id \
               WHERE c.depth <= $2) \
             SELECT origin, id, kind, name, parent_id, trashed FROM chain \
             ORDER BY origin, depth",
        )
        .bind(nodes)
        .bind(i32::try_from(MAX_DEPTH).unwrap_or(i32::MAX))
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let mut chains: HashMap<Uuid, Self> = HashMap::new();
        for (origin, id, kind, name, parent, trashed) in rows {
            let chain = chains.entry(origin).or_insert_with(|| Self(Vec::new()));
            if chain.0.len() > MAX_DEPTH {
                return Err(too_deep());
            }
            chain.0.push(Ancestor {
                id,
                kind: Kind::parse(&kind)?,
                name,
                parent,
                trashed,
            });
        }
        Ok(chains)
    }

    /// The node itself.
    #[must_use]
    pub fn node(&self) -> &Ancestor {
        &self.0[0]
    }

    /// The node first, the space root last.
    #[must_use]
    pub fn nodes(&self) -> &[Ancestor] {
        &self.0
    }

    /// How far below its space root the node sits.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.0.len() - 1
    }

    /// Whether neither the node nor an ancestor is in the trash.
    #[must_use]
    pub fn is_live(&self) -> bool {
        !self.0.iter().any(|a| a.trashed)
    }

    /// Checks that a node of `height` levels (1 for a file or an empty folder) fits below
    /// this node.
    ///
    /// # Errors
    ///
    /// `409 files:too-deep`.
    pub fn check_room_below(&self, height: usize) -> Result<(), Problem> {
        if self.depth() + height > MAX_DEPTH {
            return Err(too_deep());
        }
        Ok(())
    }

    /// The suffix of the chain that `principal` may see (D27): the node and its consecutive
    /// visible ancestors, up to the highest one. `None` when the node itself is invisible.
    ///
    /// # Errors
    ///
    /// The authorization check failed.
    pub async fn visible(
        &self,
        tx: &mut HouseholdTx,
        view: &dyn ViewCheck,
    ) -> Result<Option<VisiblePath>, Problem> {
        let objects: Vec<ObjectRef> = self.0.iter().map(Ancestor::object).collect();
        let visible = view.can_view(tx, &objects).await?;
        let shown = visible.iter().take_while(|v| **v).count();
        if shown == 0 {
            return Ok(None);
        }
        let mut nodes = self.0[..shown].to_vec();
        nodes.reverse();
        let cut = shown < self.0.len();
        if cut {
            // The ancestor above the cut point is invisible, so its id must not travel on.
            if let Some(highest) = nodes.first_mut() {
                highest.parent = None;
            }
        }
        Ok(Some(VisiblePath { nodes, cut }))
    }
}

/// The part of a node's path a principal may see, highest visible ancestor first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisiblePath {
    /// Visible ancestors and the node, outermost first; the node is last (never empty).
    nodes: Vec<Ancestor>,
    /// Whether invisible ancestors were cut off above the first node.
    cut: bool,
}

impl VisiblePath {
    /// Visible ancestors and the node, outermost first; the node is last.
    #[must_use]
    pub fn nodes(&self) -> &[Ancestor] {
        &self.nodes
    }

    /// Whether invisible ancestors were cut off above the first node.
    #[must_use]
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// The node's parent if the principal may see it; `None` for invisible parents and
    /// space roots alike.
    #[must_use]
    pub fn parent(&self) -> Option<&Ancestor> {
        self.nodes.len().checked_sub(2).map(|i| &self.nodes[i])
    }

    /// The visible location of the node, e.g. `Trips / 2026`, with `… / ` in front when
    /// ancestors were cut, for resolver subtitles and trash listings. The space root's name
    /// is not part of it (the space is named by the caller).
    #[must_use]
    pub fn location(&self) -> String {
        let above = self.nodes.split_last().map_or(&[][..], |(_, above)| above);
        // A complete path starts at the space root, whose own name does not belong here; a
        // cut path starts at the highest visible ancestor, whose name does.
        let skip = usize::from(!self.cut);
        let names: Vec<&str> = above.iter().skip(skip).map(|a| a.name.as_str()).collect();
        let path = names.join(" / ");
        match (self.cut, path.is_empty()) {
            (true, true) => "…".to_owned(),
            (true, false) => format!("… / {path}"),
            (false, _) => path,
        }
    }
}

/// Which of a list of nodes the caller may view, in order. [`AuthzView`] answers it with
/// `Authz::check_batch(view)`.
pub trait ViewCheck: Send + Sync {
    /// One flag per object.
    fn can_view<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, Problem>>;
}

/// [`ViewCheck`] for one principal through the core's authorization.
#[derive(Clone, Copy)]
pub struct AuthzView<'a> {
    /// The authorization service.
    pub authz: &'a dyn Authz,
    /// The caller.
    pub principal: &'a Principal,
}

impl std::fmt::Debug for AuthzView<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthzView").finish_non_exhaustive()
    }
}

impl ViewCheck for AuthzView<'_> {
    fn can_view<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        objects: &'a [ObjectRef],
    ) -> BoxFuture<'a, Result<Vec<bool>, Problem>> {
        Box::pin(async move {
            Ok(self
                .authz
                .check_batch(tx, self.principal, "view", objects)
                .await?)
        })
    }
}

/// What to do when a live sibling has the requested name.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Deserialize, ToSchema)]
#[schema(as = FilesOnConflict)]
#[serde(rename_all = "snake_case")]
pub enum OnConflict {
    /// Refuse with `409 files:name-conflict`.
    #[default]
    Fail,
    /// Append ` (n)` before the extension, smallest free n.
    Rename,
    /// Give the existing file new content (file creation only).
    Replace,
}

/// The outcome of [`resolve_name`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// The name (as requested or renamed) is free.
    Free(Name),
    /// `replace`: write into this existing file.
    Replace(Uuid),
}

/// Applies `on_conflict` to `name` below `parent`, after locking the parent row so that
/// concurrent writers into the same folder take turns. `replace` applies only to files
/// (`for_file`) and an existing file; otherwise a conflict fails. `rename` appends ` (n)`
/// before a file's extension, or at the end of a folder's name, shortening the stem so
/// the result stays within 255 bytes.
///
/// `excluding` is the node being renamed: its own row never counts as a conflict, so a
/// rename that only changes case (or normalization) resolves to the requested name. The
/// caller must already hold `edit` on `parent`: the conflict reports the sibling's global
/// ID, which the caller may only learn with that permission.
///
/// # Errors
///
/// `404 not-found` for an invisible or missing `parent`, `409 files:name-conflict` with
/// extension `existing`, or `internal`.
pub async fn resolve_name(
    tx: &mut HouseholdTx,
    parent: Uuid,
    name: Name,
    excluding: Option<Uuid>,
    on_conflict: OnConflict,
    for_file: bool,
) -> Result<Resolved, Problem> {
    // The row lock serializes sibling inserts: the foreign key's `FOR KEY SHARE` blocks
    // against it. No row means the parent is gone (or invisible), which is a 404.
    let locked: Option<(Uuid,)> = sqlx::query_as(
        "SELECT id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = $1 FOR UPDATE",
    )
    .bind(parent)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    if locked.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    let Some((existing, kind)) = sibling(tx, parent, name.key(), excluding).await? else {
        return Ok(Resolved::Free(name));
    };
    let conflict = || name_conflict(kind, existing);
    match on_conflict {
        OnConflict::Replace if for_file && kind == Kind::File => Ok(Resolved::Replace(existing)),
        OnConflict::Fail | OnConflict::Replace => Err(conflict()),
        OnConflict::Rename => {
            // The widest suffix is ` (MAX_RENAMES)`; a stem must keep at least one byte,
            // so a name whose extension leaves no room is renamed as a whole.
            let widest = format!(" ({MAX_RENAMES})").len();
            let (stem, extension) = match (for_file, split_extension(name.as_str())) {
                (true, (stem, extension))
                    if MAX_NAME_BYTES.saturating_sub(extension.len() + widest) >= 1 =>
                {
                    (stem, extension)
                }
                _ => (name.as_str(), ""),
            };
            let candidate = |n: u32| suffixed(stem, extension, &n.to_string());
            // Every candidate's stem starts with the shortest one's.
            let shortest = truncate(
                stem,
                MAX_NAME_BYTES.saturating_sub(extension.len() + widest),
            );
            let taken: HashSet<String> = sqlx::query_scalar(
                "SELECT name_key FROM m_files.nodes \
                 WHERE household_id = core.current_household() AND parent_id = $1 \
                   AND trashed_at IS NULL AND (origin = 'managed' OR ext_path = '') \
                   AND ($3::uuid IS NULL OR id <> $3) \
                   AND starts_with(name_key, $2) AND strpos(name_key, ' (') > 0",
            )
            .bind(parent)
            .bind(name_key(shortest))
            .bind(excluding)
            .fetch_all(tx.conn())
            .await
            .map_err(|e| Problem::internal(&e))?
            .into_iter()
            .collect();
            (1..=MAX_RENAMES)
                .filter_map(candidate)
                .find(|candidate| !taken.contains(candidate.key()))
                .map(Resolved::Free)
                .ok_or_else(conflict)
        }
    }
}

/// `stem (label)extension`, the stem cut so that the whole name fits.
fn suffixed(stem: &str, extension: &str, label: &str) -> Option<Name> {
    let suffix = format!(" ({label}){extension}");
    let stem = truncate(stem, MAX_NAME_BYTES.saturating_sub(suffix.len()));
    Name::parse(&format!("{stem}{suffix}"), "/name").ok()
}

/// A file name with a random label, for when the numbered ones have run out.
pub(crate) fn randomly_named(name: &Name) -> Option<Name> {
    let random = Uuid::now_v7().simple().to_string();
    let label = &random[random.len() - 8..];
    let (stem, extension) = split_extension(name.as_str());
    // As in `resolve_name`: an extension that leaves no room is part of the stem.
    if MAX_NAME_BYTES.saturating_sub(extension.len() + " ()".len() + label.len()) >= 1 {
        suffixed(stem, extension, label)
    } else {
        suffixed(name.as_str(), "", label)
    }
}

/// The longest prefix of `text` of at most `max` bytes that ends on a character boundary.
fn truncate(text: &str, max: usize) -> &str {
    let end = (0..=max.min(text.len()))
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0);
    &text[..end]
}

/// The live sibling below `parent` with `key`, if any; `excluding` is never returned.
async fn sibling(
    tx: &mut HouseholdTx,
    parent: Uuid,
    key: &str,
    excluding: Option<Uuid>,
) -> Result<Option<(Uuid, Kind)>, Problem> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, kind FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 AND name_key = $2 \
           AND trashed_at IS NULL AND (origin = 'managed' OR ext_path = '') \
           AND ($3::uuid IS NULL OR id <> $3)",
    )
    .bind(parent)
    .bind(key)
    .bind(excluding)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(|(id, kind)| Ok((id, Kind::parse(&kind)?)))
        .transpose()
}

/// `name` split before its extension: `a.tar.gz` → (`a.tar`, `.gz`); `.bashrc` and `a`
/// have none.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 => name.split_at(dot),
        _ => (name, ""),
    }
}

/// `409 files:name-conflict` naming the existing sibling.
#[must_use]
pub fn name_conflict(kind: Kind, existing: Uuid) -> Problem {
    Problem::module(
        "files",
        "name-conflict",
        StatusCode::CONFLICT,
        "An item with this name already exists here",
    )
    .with_extension("existing", global_id(kind, existing))
}

/// `409 files:cycle`: a move would put a node below itself.
#[must_use]
pub fn cycle() -> Problem {
    Problem::module(
        "files",
        "cycle",
        StatusCode::CONFLICT,
        "A folder cannot be moved below itself",
    )
}

fn too_deep() -> Problem {
    Problem::module(
        "files",
        "too-deep",
        StatusCode::CONFLICT,
        "Folders may be nested at most 64 levels deep",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_split_keeps_dotfiles_whole() {
        assert_eq!(split_extension("IMG_1.jpg"), ("IMG_1", ".jpg"));
        assert_eq!(split_extension("a.tar.gz"), ("a.tar", ".gz"));
        assert_eq!(split_extension(".bashrc"), (".bashrc", ""));
        assert_eq!(split_extension("README"), ("README", ""));
    }

    fn ancestor(name: &str, parent: bool) -> Ancestor {
        Ancestor {
            id: Uuid::now_v7(),
            kind: Kind::Folder,
            name: name.to_owned(),
            parent: parent.then(Uuid::now_v7),
            trashed: false,
        }
    }

    #[test]
    fn location_marks_cut_ancestors() {
        let path = |names: &[(&str, bool)], cut| VisiblePath {
            nodes: names.iter().map(|(n, p)| ancestor(n, *p)).collect(),
            cut,
        };
        assert_eq!(
            path(&[("", false), ("A", true), ("x", true)], false).location(),
            "A"
        );
        assert_eq!(
            path(&[("2026", true), ("x", true)], true).location(),
            "… / 2026"
        );
        assert_eq!(path(&[("x", true)], true).location(), "…");
        assert!(path(&[("x", true)], true).parent().is_none());
    }
}
