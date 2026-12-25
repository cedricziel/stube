//! Object resolvers (files task 16.1, design D17): files, folders and mounts as the
//! shell, search and activity render them.

use std::collections::HashSet;

use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    Actor, BoxFuture, CoreProblem, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary, Problem,
    TxScope,
};
use uuid::Uuid;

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
    let by_others = by_others(&mut tx, scope, ids).await?;
    let mut summaries = Vec::with_capacity(ids.len());
    for id in ids {
        let Ok(node) = crate::nodes::row(&mut tx, id.uuid()).await else {
            continue;
        };
        if node.1 != kind.segment() {
            continue;
        }
        let live = Chain::load(&mut tx, id.uuid())
            .await?
            .is_some_and(|chain| chain.is_live());
        if !live {
            continue;
        }
        let space = space_name(ctx, &mut tx, node.2, scope).await?;
        summaries.push(
            summary(kind, id.uuid(), &node.4, node.6.as_deref(), node.8, space)?
                .with_by_others(by_others.contains(&id.uuid())),
        );
    }
    tx.commit().await?;
    Ok(summaries)
}

/// Which of `ids` somebody other than the caller added or last changed. A managed node
/// without a creator came from someone without an account, such as through a file request;
/// nobody knows who named a node on a mount.
async fn by_others(
    tx: &mut stube_sdk::HouseholdTx,
    scope: &TxScope,
    ids: &[GlobalId],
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
    .bind(ids.iter().map(GlobalId::uuid).collect::<Vec<_>>())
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
    let mut summaries = Vec::with_capacity(ids.len());
    for id in ids {
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT folder_id, config_id FROM m_files.mounts \
             WHERE household_id = core.current_household() AND id = $1",
        )
        .bind(id.uuid())
        .fetch_optional(tx.conn())
        .await
        .map_err(|e| Problem::internal(&e))?;
        let Some((folder, config_id)) = row else {
            continue;
        };
        let Ok(node) = crate::nodes::row(&mut tx, folder).await else {
            continue;
        };
        let live = Chain::load(&mut tx, folder)
            .await?
            .is_some_and(|chain| chain.is_live());
        if !live {
            continue;
        }
        let space = space_name(ctx, &mut tx, node.2, scope).await?;
        summaries.push(
            ObjectSummary::new(
                id.clone(),
                "files/mount",
                node.4.clone(),
                "folder",
                node.8,
                "/files/mounts",
            )
            .with_subtitle(space.unwrap_or(config_id)),
        );
    }
    tx.commit().await?;
    let _ = (ctx, scope);
    Ok(summaries)
}

/// The summary of one node.
fn summary(
    kind: Kind,
    id: Uuid,
    name: &str,
    media_type: Option<&str>,
    modified_at: OffsetDateTime,
    space: Option<String>,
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
    if let Some(space) = space {
        summary = summary.with_subtitle(space);
    }
    if let Some(media_type) = media_type {
        summary = summary.with_mime(media_type);
    }
    Ok(summary)
}

/// The space's display name; a home space renders as "Home".
async fn space_name(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    space: Uuid,
    scope: &TxScope,
) -> Result<Option<String>, Problem> {
    let Actor::Principal(principal) = scope.actor() else {
        return Ok(None);
    };
    let row: Option<(String, String, Uuid)> = sqlx::query_as(
        "SELECT kind, name, root_id FROM m_files.spaces \
         WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(space)
    .fetch_optional(tx.conn())
    .await
    .map_err(|e| Problem::internal(&e))?;
    let Some((kind, name, root)) = row else {
        return Ok(None);
    };
    let visible = ctx
        .authz()?
        .check(tx, principal, "view", &ObjectRef::new("files/folder", root))
        .await?;
    Ok(visible.then(|| {
        if kind == "home" {
            "Home".to_owned()
        } else {
            name
        }
    }))
}

/// The shared icon set name for a node's kind and media type.
fn icon_for(kind: Kind, media_type: Option<&str>) -> &'static str {
    match kind {
        Kind::Folder => "folder",
        Kind::File => match media_type.unwrap_or_default() {
            mime if mime.starts_with("image/") => "photos",
            mime if mime.starts_with("audio/") || mime.starts_with("video/") => "music",
            mime if mime.starts_with("text/")
                || matches!(
                    mime,
                    "application/json" | "application/pdf" | "application/xml"
                ) =>
            {
                "file-text"
            }
            _ => "file",
        },
    }
}
