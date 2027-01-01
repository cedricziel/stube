//! Object resolvers (files task 16.1, design D17): files, folders and mounts as the
//! shell, search and activity render them.

use std::collections::{BTreeMap, HashMap, HashSet};

use stube_sdk::authz::{MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    AccountId, Actor, BoxFuture, CoreProblem, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary,
    Problem, SharedSpace, TxScope,
};
use uuid::Uuid;

use crate::items::{NODE_COLUMNS, NodeRow};
use crate::spaces::home_owner;
use crate::tree::{Chain, Kind};

/// The resolver for `files/file`.
#[derive(Debug, Default, Clone, Copy)]
pub struct FileResolver;

/// The resolver for `files/folder`.
#[derive(Debug, Default, Clone, Copy)]
pub struct FolderResolver;

/// The resolver for `files/mount`.
#[derive(Debug, Default, Clone, Copy)]
pub struct MountResolver;

impl ObjectResolver for FileResolver {
    fn object_type(&self) -> &'static str {
        "files/file"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_nodes(ctx, scope, ids, Kind::File))
    }
}

impl ObjectResolver for FolderResolver {
    fn object_type(&self) -> &'static str {
        "files/folder"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_nodes(ctx, scope, ids, Kind::Folder))
    }
}

impl ObjectResolver for MountResolver {
    fn object_type(&self) -> &'static str {
        "files/mount"
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_mounts(ctx, scope, ids))
    }
}

/// The summaries of `ids` of `kind`; a trashed node (or one below a trashed folder) is
/// left out, so the core reports it as not found.
async fn resolve_nodes(
    ctx: &ModuleCtx,
    scope: &TxScope,
    ids: &[GlobalId],
    kind: Kind,
) -> Result<Vec<ObjectSummary>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let uuids: Vec<Uuid> = ids.iter().map(GlobalId::uuid).collect();
    let by_others = by_others(&mut tx, scope, &uuids).await?;
    let sql = format!(
        "SELECT {NODE_COLUMNS} FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1)"
    );
    let rows: HashMap<Uuid, NodeRow> = sqlx::query_as::<_, NodeRow>(sqlx::AssertSqlSafe(sql))
        .bind(&uuids)
        .fetch_all(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?
        .into_iter()
        .map(|node| (node.0, node))
        .collect();
    let chains = live_chains(&mut tx, &uuids).await?;
    let mut paths = paths(ctx, &mut tx, scope, &chains).await?;
    let mut summaries = Vec::with_capacity(ids.len());
    for id in ids {
        let Some(node) = rows.get(&id.uuid()) else {
            continue;
        };
        if node.1 != kind.segment() || !chains.contains_key(&id.uuid()) {
            continue;
        }
        let path = paths.remove(&id.uuid());
        summaries.push(
            summary(kind, id.uuid(), &node.4, node.6.as_deref(), node.8, path)?
                .with_by_others(by_others.contains(&id.uuid())),
        );
    }
    tx.commit().await?;
    Ok(summaries)
}

/// The chains of the `nodes` that exist and are not in the trash.
async fn live_chains(
    tx: &mut stube_sdk::HouseholdTx,
    nodes: &[Uuid],
) -> Result<HashMap<Uuid, Chain>, Problem> {
    let mut chains = Chain::load_many(tx, nodes).await?;
    chains.retain(|_, chain| chain.is_live());
    Ok(chains)
}

/// Which of `ids` somebody other than the caller added or last changed. A managed node
/// without a creator came from someone without an account, such as through a file request;
/// nobody knows who named a node on a mount.
pub(crate) async fn by_others(
    tx: &mut stube_sdk::HouseholdTx,
    scope: &TxScope,
    ids: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let Actor::Principal(principal) = scope.actor() else {
        return Ok(HashSet::new());
    };
    let Some(account) = principal.account_id() else {
        return Ok(HashSet::new());
    };
    let found: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_files.nodes \
         WHERE household_id = core.current_household() AND id = ANY($1) \
           AND origin = 'managed' AND (created_by IS DISTINCT FROM $2 OR modified_by <> $2)",
    )
    .bind(ids)
    .bind(account.uuid())
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    Ok(found.into_iter().collect())
}

/// The summaries of mount `ids`, each rendered through its folder.
async fn resolve_mounts(
    ctx: &ModuleCtx,
    scope: &TxScope,
    ids: &[GlobalId],
) -> Result<Vec<ObjectSummary>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let mounts: Vec<(Uuid, Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT m.id, m.folder_id, n.name, n.modified_at FROM m_files.mounts m \
         JOIN m_files.nodes n \
           ON n.household_id = m.household_id AND n.id = m.folder_id \
         WHERE m.household_id = core.current_household() AND m.id = ANY($1)",
    )
    .bind(ids.iter().map(GlobalId::uuid).collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let folders: Vec<Uuid> = mounts.iter().map(|mount| mount.1).collect();
    let chains = live_chains(&mut tx, &folders).await?;
    let paths = paths(ctx, &mut tx, scope, &chains).await?;
    let mut summaries = Vec::with_capacity(ids.len());
    for id in ids {
        let Some((_, folder, name, modified_at)) = mounts.iter().find(|m| m.0 == id.uuid()) else {
            continue;
        };
        if !chains.contains_key(folder) {
            continue;
        }
        let mut summary = ObjectSummary::new(
            id.clone(),
            "files/mount",
            name.clone(),
            "folder",
            *modified_at,
            "/files/mounts",
        );
        if let Some(path) = paths.get(folder) {
            summary = path.clone().onto(summary);
        }
        summaries.push(summary);
    }
    tx.commit().await?;
    Ok(summaries)
}

/// The summary of one node.
fn summary(
    kind: Kind,
    id: Uuid,
    name: &str,
    media_type: Option<&str>,
    modified_at: OffsetDateTime,
    path: Option<Path>,
) -> Result<ObjectSummary, Problem> {
    let id = GlobalId::from_parts(crate::MODULE_ID, kind.segment(), id)
        .map_err(|_| Problem::core(CoreProblem::Internal))?;
    let deep_link = format!("/files/{}/{id}", kind.segment());
    let mut summary = ObjectSummary::new(
        id,
        kind.type_name(),
        name,
        icon_for(kind, media_type),
        modified_at,
        deep_link,
    );
    if let Some(path) = path {
        summary = path.onto(summary);
    }
    if let Some(media_type) = media_type {
        summary = summary.with_mime(media_type);
    }
    Ok(summary)
}

/// Where a node lies, as far up as the caller may view.
#[derive(Clone)]
enum Path {
    /// In the caller's own space, a shared one or a folder that was shared.
    Line {
        line: String,
        /// Whether it starts in the caller's own space.
        own: bool,
    },
    /// In somebody else's own space.
    Shared(SharedSpace),
}

impl Path {
    fn onto(self, summary: ObjectSummary) -> ObjectSummary {
        match self {
            Self::Line { line, own } => summary.with_subtitle(line).with_in_own_space(own),
            Self::Shared(space) => summary.with_shared_space(space),
        }
    }
}

/// Where each node of `chains` lies, as far up as the caller may view: the space, then the
/// folders down to the node's parent, such as `Home › Contracts › Flat` (D27). A space root
/// names its space, and somebody else's own space stays a [`SharedSpace`] for the host to
/// name. A node with nothing viewable above it has no entry. One permission check answers for
/// all chains together.
async fn paths(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    scope: &TxScope,
    chains: &HashMap<Uuid, Chain>,
) -> Result<HashMap<Uuid, Path>, Problem> {
    let Actor::Principal(principal) = scope.actor() else {
        return Ok(HashMap::new());
    };
    let above = |chain: &Chain| usize::from(chain.depth() > 0);
    let folders: BTreeMap<Uuid, ObjectRef> = chains
        .values()
        .flat_map(|chain| &chain.nodes()[above(chain)..])
        .map(|folder| (folder.id, folder.object()))
        .collect();
    let (ids, objects): (Vec<Uuid>, Vec<ObjectRef>) = folders.into_iter().unzip();
    let mut visible = HashSet::new();
    for (ids, objects) in ids.chunks(MAX_BATCH).zip(objects.chunks(MAX_BATCH)) {
        let flags = ctx
            .authz()?
            .check_batch(tx, principal, "view", objects)
            .await?;
        visible.extend(
            ids.iter()
                .zip(flags)
                .filter_map(|(id, ok)| ok.then_some(*id)),
        );
    }
    // A space root's own name is not what the space is called.
    let spaces: Vec<(Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT root_id, kind, name, account_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND root_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let me = home_owner(principal);
    let own: HashSet<Uuid> = spaces
        .iter()
        .filter(|(_, kind, _, account)| kind == "home" && me.is_some() && *account == me)
        .map(|(root, ..)| *root)
        .collect();
    let others: HashMap<Uuid, Option<AccountId>> = spaces
        .iter()
        .filter(|(root, kind, ..)| kind == "home" && !own.contains(root))
        .map(|(root, .., account)| (*root, account.and_then(|id| AccountId::from_uuid(id).ok())))
        .collect();
    let spaces: HashMap<Uuid, String> = spaces
        .into_iter()
        .map(|(root, kind, name, _)| match kind.as_str() {
            "home" => (root, "Home".to_owned()),
            _ => (root, name),
        })
        .collect();
    Ok(chains
        .iter()
        .filter_map(|(node, chain)| {
            let shown: Vec<_> = chain.nodes()[above(chain)..]
                .iter()
                .take_while(|folder| visible.contains(&folder.id))
                .collect();
            let first = shown.last()?;
            if let Some(owner) = others.get(&first.id) {
                let space = if first.id == *node {
                    SharedSpace::itself(*owner)
                } else {
                    let below = shown[..shown.len() - 1].iter().rev();
                    SharedSpace::new(*owner, below.map(|folder| folder.name.clone()).collect())
                };
                return Some((*node, Path::Shared(space)));
            }
            let names: Vec<&str> = shown
                .iter()
                .rev()
                .map(|folder| spaces.get(&folder.id).unwrap_or(&folder.name).as_str())
                .collect();
            let path = Path::Line {
                line: names.join(" › "),
                own: own.contains(&first.id),
            };
            Some((*node, path))
        })
        .collect())
}

/// The shared icon set name for a node's kind and media type, as `iconOf` in `web/src/format.ts`.
fn icon_for(kind: Kind, media_type: Option<&str>) -> &'static str {
    match kind {
        Kind::Folder => "folder",
        Kind::File => match media_type.unwrap_or_default() {
            mime if mime.starts_with("image/") => "photos",
            mime if mime.starts_with("audio/") => "music",
            mime if mime.starts_with("video/") => "video",
            "application/pdf" => "file-pdf",
            mime if mime.starts_with("text/")
                || matches!(mime, "application/json" | "application/xml") =>
            {
                "file-text"
            }
            "application/gzip"
            | "application/vnd.rar"
            | "application/x-7z-compressed"
            | "application/x-bzip2"
            | "application/x-gzip"
            | "application/x-rar-compressed"
            | "application/x-tar"
            | "application/x-xz"
            | "application/zip"
            | "application/zstd" => "archive",
            _ => "file",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_common_type_has_its_icon() {
        for (media_type, icon) in [
            (Some("application/pdf"), "file-pdf"),
            (Some("text/markdown"), "file-text"),
            (Some("image/heic"), "photos"),
            (Some("audio/mpeg"), "music"),
            (Some("video/mp4"), "video"),
            (Some("application/zip"), "archive"),
            (Some("application/vnd.oasis.opendocument.text"), "file"),
            (None, "file"),
        ] {
            assert_eq!(icon_for(Kind::File, media_type), icon, "{media_type:?}");
            assert!(stube_sdk::icons::contains(icon), "{icon}");
        }
    }
}
