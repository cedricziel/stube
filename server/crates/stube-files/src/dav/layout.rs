//! Resolving a `/dav/files/` path to the resource it names (files design D13).

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::{HouseholdTx, ModuleCtx, Principal, Problem};
use uuid::Uuid;

use crate::items::{NODE_COLUMNS, NodeItem, NodeRow};
use crate::names::name_key;
use crate::spaces::{self, Space, SpaceKind};
use crate::tree::{Chain, Kind};

use super::encode;

/// One resource a path names, with the children a `Depth: 1` answer lists.
#[derive(Debug, Clone)]
pub(super) struct Resource {
    /// The href, `/dav/files/…`, percent-encoded; collections end with `/`.
    pub href: String,
    /// The display name; empty for the `/dav/files/` root.
    pub name: String,
    /// The node; `None` for the root and the `spaces` collection, which only exist in
    /// this layout.
    pub node: Option<NodeItem>,
    /// The visible children, empty unless the caller asked for depth 1.
    pub children: Vec<Child>,
}

impl Resource {
    /// Whether the resource is a collection.
    pub(super) fn is_collection(&self) -> bool {
        self.node.as_ref().is_none_or(|node| node.kind == "folder")
    }
}

/// One child of a collection.
#[derive(Debug, Clone)]
pub(super) struct Child {
    /// The child's href; collections end with `/`.
    pub href: String,
    /// The child's node; `None` for the synthetic `spaces` collection.
    pub node: Option<NodeItem>,
    /// Whether the child is a collection.
    pub collection: bool,
    /// The display name.
    pub name: String,
}

/// Resolves `segments` for `principal` in `tx`; `None` when nothing of that path is
/// visible to them. `with_children` lists the children (only a depth-1 request needs
/// them).
///
/// # Errors
///
/// `internal` on a database or authorization failure.
pub(super) async fn resolve(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    segments: &[String],
    with_children: bool,
) -> Result<Option<Resource>, Problem> {
    // The listing creates the caller's home when it is missing (design D13).
    let spaces = spaces::list_in(ctx, tx, principal).await?;
    if segments.is_empty() {
        // The root lists the two collections every client sees: the caller's home and
        // the household's spaces.
        let mut children = Vec::new();
        if with_children {
            children.push(Child {
                href: "/dav/files/home/".to_owned(),
                node: home_root(tx, &spaces).await?,
                collection: true,
                name: "home".to_owned(),
            });
            children.push(Child {
                href: "/dav/files/spaces/".to_owned(),
                node: None,
                collection: true,
                name: "spaces".to_owned(),
            });
        }
        return Ok(Some(Resource {
            href: "/dav/files/".to_owned(),
            name: String::new(),
            node: None,
            children,
        }));
    }
    let (space, rest, href) = match segments[0].as_str() {
        "home" => {
            let Some(home) = spaces.iter().find(|space| space.kind == SpaceKind::Home) else {
                return Ok(None);
            };
            (home.clone(), &segments[1..], "/dav/files/home".to_owned())
        }
        "spaces" => match segments.get(1) {
            None => {
                return Ok(Some(Resource {
                    href: "/dav/files/spaces/".to_owned(),
                    name: "spaces".to_owned(),
                    node: None,
                    children: if with_children {
                        shared_spaces(tx, &spaces).await?
                    } else {
                        Vec::new()
                    },
                }));
            }
            Some(name) => {
                // Space names match case-insensitively, like managed siblings, and the
                // href uses the stored spelling.
                let wanted = name_key(name);
                let Some(space) = spaces.iter().find(|space| {
                    space
                        .name
                        .as_deref()
                        .is_some_and(|stored| name_key(stored) == wanted)
                }) else {
                    return Ok(None);
                };
                let stored = space.name.clone().unwrap_or_else(|| name.clone());
                (
                    space.clone(),
                    &segments[2..],
                    format!("/dav/files/spaces/{}", encode(&stored)),
                )
            }
        },
        _ => return Ok(None),
    };
    walk(ctx, tx, principal, &space, rest, href, with_children).await
}

/// The caller's home root node, for the root listing.
async fn home_root(tx: &mut HouseholdTx, spaces: &[Space]) -> Result<Option<NodeItem>, Problem> {
    let Some(root) = spaces
        .iter()
        .find(|space| space.kind == SpaceKind::Home)
        .and_then(root_of)
    else {
        return Ok(None);
    };
    Ok(Some(item(tx, root).await?))
}

/// The roots of the shared spaces and handed-over homes, for the `spaces` collection.
async fn shared_spaces(tx: &mut HouseholdTx, spaces: &[Space]) -> Result<Vec<Child>, Problem> {
    let mut children = Vec::new();
    for space in spaces.iter().filter(|space| space.kind != SpaceKind::Home) {
        let Some(name) = space.name.clone() else {
            continue;
        };
        let Some(root) = root_of(space) else {
            continue;
        };
        children.push(Child {
            href: format!("/dav/files/spaces/{}/", encode(&name)),
            node: Some(item(tx, root).await?),
            collection: true,
            name,
        });
    }
    Ok(children)
}

/// The root folder id of `space`.
fn root_of(space: &Space) -> Option<Uuid> {
    Uuid::parse_str(space.root.rsplit(':').next()?).ok()
}

/// Walks `rest` from the root of `space`, checking `view` on every step.
async fn walk(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    space: &Space,
    rest: &[String],
    href: String,
    with_children: bool,
) -> Result<Option<Resource>, Problem> {
    let Some(mut id) = root_of(space) else {
        return Ok(None);
    };
    let mut href = href;
    for segment in rest {
        let Some((child, kind)) = child_by_name(tx, id, segment).await? else {
            return Ok(None);
        };
        if !visible(ctx, tx, principal, kind, child).await? {
            return Ok(None);
        }
        id = child;
        href = format!("{href}/{}", encode(segment));
    }
    let Some(chain) = Chain::load(tx, id).await? else {
        return Ok(None);
    };
    if !chain.is_live() || !visible(ctx, tx, principal, chain.node().kind, id).await? {
        return Ok(None);
    }
    let item = item(tx, id).await?;
    let name = item.name.clone();
    let collection = item.kind == "folder";
    let children = if collection && with_children {
        children_of(ctx, tx, principal, id, &href).await?
    } else {
        Vec::new()
    };
    // A collection's href ends with `/` (RFC 4918 §8.3); the children above hang below
    // the form without it.
    let href = if collection { format!("{href}/") } else { href };
    Ok(Some(Resource {
        href,
        name,
        node: Some(item),
        children,
    }))
}

/// The child of `parent` named `name` and its kind. External rows keep the host's exact
/// names and may differ only in case, so they match exactly; managed siblings match
/// case-insensitively, as their unique key does.
async fn child_by_name(
    tx: &mut HouseholdTx,
    parent: Uuid,
    name: &str,
) -> Result<Option<(Uuid, Kind)>, Problem> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, kind FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 \
           AND trashed_at IS NULL \
           AND (name = $2 OR (origin = 'managed' AND name_key = $3)) \
         ORDER BY (name = $2) DESC LIMIT 1",
    )
    .bind(parent)
    .bind(name)
    .bind(name_key(name))
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    row.map(|(id, kind)| Kind::parse(&kind).map(|kind| (id, kind)))
        .transpose()
}

/// The visible children of folder `parent`.
async fn children_of(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    parent: Uuid,
    href: &str,
) -> Result<Vec<Child>, Problem> {
    let rows: Vec<NodeRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND parent_id = $1 AND trashed_at IS NULL \
         ORDER BY name_key, id"
    )))
    .bind(parent)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        items.push(NodeItem::from_row(row)?);
    }
    let objects: Vec<ObjectRef> = items
        .iter()
        .filter_map(|item| {
            let kind = kind_of(item)?;
            Some(ObjectRef::new(
                kind.type_name(),
                Uuid::parse_str(item.id.rsplit(':').next()?).ok()?,
            ))
        })
        .collect();
    // Reaching `parent` needed `view` on it, and Files grants children their parent's
    // access, but a share may grant a child alone, so the batch check stays; a folder
    // may hold more children than one batch covers.
    let authz = ctx.authz()?;
    let mut shown = Vec::with_capacity(objects.len());
    for page in objects.chunks(stube_sdk::authz::MAX_BATCH) {
        shown.extend(authz.check_batch(tx, principal, "view", page).await?);
    }
    Ok(items
        .into_iter()
        .zip(shown)
        .filter(|(_, shown)| *shown)
        .map(|(item, _)| {
            let path = format!("{href}/{}", encode(&item.name));
            let collection = item.kind == "folder";
            Child {
                href: if collection { format!("{path}/") } else { path },
                collection,
                name: item.name.clone(),
                node: Some(item),
            }
        })
        .collect())
}

/// Whether `principal` may `view` the node.
async fn visible(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    kind: Kind,
    id: Uuid,
) -> Result<bool, Problem> {
    Ok(ctx
        .authz()?
        .check(tx, principal, "view", &ObjectRef::new(kind.type_name(), id))
        .await?)
}

/// The node item of `id`.
async fn item(tx: &mut HouseholdTx, id: Uuid) -> Result<NodeItem, Problem> {
    NodeItem::from_row(crate::nodes::row(tx, id).await?)
}

/// The kind of `item`.
pub(super) fn kind_of(item: &NodeItem) -> Option<Kind> {
    match item.kind {
        "folder" => Some(Kind::Folder),
        "file" => Some(Kind::File),
        _ => None,
    }
}
