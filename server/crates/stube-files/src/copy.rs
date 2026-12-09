//! Copy managed Files nodes.

use std::collections::BTreeMap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use http::{Method, StatusCode};
use serde::Deserialize;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::http::HouseholdPrincipal;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::request_body::RequestBody;
use stube_sdk::openapi::openapi::{
    Components, Content, Ref, RefOr, Required, Response as ApiResponse,
};
use stube_sdk::{
    BlobHash, ChangeKind, CoreProblem, FieldError, GlobalId, Grant, HouseholdTx, ModuleCtx,
    Principal, Problem, RouteSpec, TxScope,
};
use uuid::Uuid;

use crate::items::NodeItem;
use crate::names::Name;
use crate::tree::{AuthzView, Chain, Kind, OnConflict, Resolved};

/// A request to copy a node below a managed folder.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CopyRequest {
    /// The destination folder's global ID.
    pub parent: String,
    /// The copy's name; defaults to the source name.
    pub name: Option<String>,
    /// How to resolve a sibling name conflict.
    #[serde(default)]
    pub on_conflict: OnConflict,
}

struct CopyRow {
    id: Uuid,
    kind: String,
    parent: Option<Uuid>,
    name: String,
    origin: String,
    blob_hash: Option<Vec<u8>>,
    media_type: Option<String>,
    size: i64,
    depth: i32,
}

impl<'row> sqlx::FromRow<'row, sqlx::postgres::PgRow> for CopyRow {
    fn from_row(row: &'row sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        use sqlx::Row as _;

        Ok(Self {
            id: row.try_get("id")?,
            kind: row.try_get("kind")?,
            parent: row.try_get("parent_id")?,
            name: row.try_get("name")?,
            origin: row.try_get("origin")?,
            blob_hash: row.try_get("blob_hash")?,
            media_type: row.try_get("media_type")?,
            size: row.try_get("size")?,
            depth: row.try_get("depth")?,
        })
    }
}

struct CopyPlan {
    root_source: Uuid,
    destination_parent: Uuid,
    destination_space: Uuid,
    root_name: Name,
    rows: Vec<CopyRow>,
}

/// Copies a visible managed file or a folder of at most 500 nodes.
///
/// # Errors
///
/// `not-found` for a missing, invisible or trashed source or destination, `forbidden` when
/// the destination is view-only, `files:read-only` for external sources, destinations or
/// folder descendants, `files:name-conflict` for a taken name, and validation for a bad
/// request.
pub async fn copy(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
    request: CopyRequest,
) -> Result<(StatusCode, NodeItem), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let parent = crate::nodes::node_id(&request.parent)?;
    let plan = prepare(ctx, &mut tx, principal, id, parent, &request).await?;
    let root_id = copy_rows(ctx, &mut tx, principal, plan).await?;
    let result = crate::nodes::item_in(ctx, &mut tx, principal, root_id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, result))
}

async fn prepare(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source_id: Uuid,
    parent: Uuid,
    request: &CopyRequest,
) -> Result<CopyPlan, Problem> {
    if request.on_conflict == OnConflict::Replace {
        return Err(Problem::validation([FieldError::new(
            "/on_conflict",
            "replace applies only to uploaded file content",
        )]));
    }
    let authz = ctx.authz()?;
    let view = AuthzView { authz, principal };
    let source_chain = live_chain(tx, source_id, &view).await?;
    crate::nodes::allow(authz, tx, principal, "view", source_chain.node().object()).await?;
    if source_chain.node().parent.is_none() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let target_chain = live_chain(tx, parent, &view).await?;
    if target_chain.node().kind != Kind::Folder {
        return Err(not_a_folder());
    }
    crate::nodes::allow(authz, tx, principal, "edit", target_chain.node().object()).await?;
    if crate::mounts::external(tx, parent).await? {
        return Err(crate::mounts::read_only());
    }
    if source_chain.node().kind == Kind::Folder
        && target_chain
            .nodes()
            .iter()
            .any(|ancestor| ancestor.id == source_id)
    {
        return Err(crate::tree::cycle());
    }
    let rows = subtree(tx, source_id).await?;
    if rows.is_empty() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    if rows.iter().any(|row| row.origin == "external") {
        return Err(crate::mounts::read_only());
    }
    if rows.len() > 500 {
        return Err(Problem::module(
            "files",
            "copy-too-large",
            StatusCode::FORBIDDEN,
            "This folder requires the copy job",
        ));
    }
    let height = rows
        .iter()
        .map(|row| usize::try_from(row.depth).unwrap_or_default() + 1)
        .max()
        .unwrap_or(1);
    target_chain.check_room_below(height)?;
    let root_kind = Kind::parse(&rows[0].kind)?;
    let root_name = Name::parse(request.name.as_deref().unwrap_or(&rows[0].name), "/name")?;
    let Resolved::Free(root_name) = crate::tree::resolve_name(
        tx,
        parent,
        root_name,
        None,
        request.on_conflict,
        root_kind == Kind::File,
    )
    .await?
    else {
        return Err(Problem::internal(&UnexpectedReplace));
    };
    let destination_space: Uuid = sqlx::query_scalar(
        "SELECT space_id FROM m_files.nodes WHERE household_id = core.current_household() AND id = $1",
    )
    .bind(parent)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    Ok(CopyPlan {
        root_source: source_id,
        destination_parent: parent,
        destination_space,
        root_name,
        rows,
    })
}

async fn live_chain(
    tx: &mut HouseholdTx,
    id: Uuid,
    view: &AuthzView<'_>,
) -> Result<Chain, Problem> {
    let chain = Chain::load(tx, id)
        .await?
        .filter(Chain::is_live)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))?;
    if chain.visible(tx, view).await?.is_none() {
        return Err(Problem::core(CoreProblem::NotFound));
    }
    Ok(chain)
}

async fn copy_rows(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    plan: CopyPlan,
) -> Result<Uuid, Problem> {
    let CopyPlan {
        root_source,
        destination_parent,
        destination_space,
        root_name,
        rows,
    } = plan;
    let mut copies = BTreeMap::new();
    for row in &rows {
        let parent = match row.parent {
            Some(source_parent) if row.id != root_source => *copies
                .get(&source_parent)
                .ok_or_else(|| Problem::internal(&MissingCopiedParent))?,
            _ => destination_parent,
        };
        let name = if row.id == root_source {
            root_name.clone()
        } else {
            Name::parse(&row.name, "/name")?
        };
        let new_id = copy_node(ctx, tx, principal, destination_space, parent, row, &name).await?;
        copies.insert(row.id, new_id);
    }
    copies
        .get(&root_source)
        .copied()
        .ok_or_else(|| Problem::internal(&MissingCopiedRoot))
}

async fn copy_node(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    space: Uuid,
    parent: Uuid,
    source: &CopyRow,
    name: &Name,
) -> Result<Uuid, Problem> {
    let kind = Kind::parse(&source.kind)?;
    let id = Uuid::now_v7();
    let hash = source
        .blob_hash
        .as_deref()
        .map(|bytes| {
            <[u8; 32]>::try_from(bytes)
                .map(BlobHash::from_bytes)
                .map_err(|error| Problem::internal(&error))
        })
        .transpose()?;
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, \
         name_key, origin, blob_hash, media_type, size, created_by, modified_by) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, 'managed', $7, $8, \
         $9, $10, $10)",
    )
    .bind(id)
    .bind(kind.segment())
    .bind(space)
    .bind(parent)
    .bind(name.as_str())
    .bind(name.key())
    .bind(hash.map(|blob| blob.as_bytes().to_vec()))
    .bind(&source.media_type)
    .bind(source.size)
    .bind(principal.account_id().map(|account| account.uuid()))
    .execute(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    ctx.authz()?
        .write(
            tx,
            principal,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new(kind.type_name(), id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await?;
    if let Some(hash) = hash {
        reference_copy(ctx, tx, principal, source.id, id, hash, name).await?;
    }
    crate::events::node(
        ctx,
        tx,
        Some(principal),
        crate::events::verb(kind, crate::events::Verb::Created),
        ChangeKind::Created,
        id,
        &[],
    )
    .await?;
    Ok(id)
}

async fn reference_copy(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
    source: Uuid,
    copy: Uuid,
    hash: BlobHash,
    name: &Name,
) -> Result<(), Problem> {
    let source_gid =
        GlobalId::from_parts("files", "file", source).map_err(|error| Problem::internal(&error))?;
    let owner =
        GlobalId::from_parts("files", "file", copy).map_err(|error| Problem::internal(&error))?;
    let blobs = ctx.blobs().map_err(|error| {
        tracing::error!(%error, "the blob store is unavailable");
        Problem::core(CoreProblem::Internal)
    })?;
    blobs
        .reference(
            tx,
            principal,
            &hash,
            &owner,
            Grant::Via(&source_gid),
            Some(name.as_str()),
        )
        .await?;
    Ok(())
}

async fn subtree(tx: &mut HouseholdTx, id: Uuid) -> Result<Vec<CopyRow>, Problem> {
    sqlx::query_as(
        "WITH RECURSIVE tree AS ( \
           SELECT id, kind, parent_id, name, origin, blob_hash, media_type, size, 0 AS depth, \
                  ARRAY[id] AS path FROM m_files.nodes \
            WHERE household_id = core.current_household() AND id = $1 AND trashed_at IS NULL \
           UNION ALL \
           SELECT child.id, child.kind, child.parent_id, child.name, child.origin, \
                  child.blob_hash, child.media_type, child.size, tree.depth + 1, \
                  array_append(tree.path, child.id) FROM tree \
             JOIN m_files.nodes child ON child.household_id = core.current_household() \
               AND child.parent_id = tree.id AND child.trashed_at IS NULL \
            WHERE tree.kind = 'folder' AND tree.depth < 32) \
         SELECT id, kind, parent_id, name, origin, blob_hash, media_type, size, depth \
           FROM tree ORDER BY path LIMIT 501",
    )
    .bind(id)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

async fn copy_route(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, Problem> {
    let request: CopyRequest = serde_json::from_slice(&body)
        .map_err(|error| Problem::validation([FieldError::new("", error.to_string())]))?;
    let (status, item) = copy(&ctx, &principal, id, request).await?;
    Ok((status, Json(item)).into_response())
}

#[must_use]
/// Routes managed node copy mutations.
pub fn routes() -> Vec<RouteSpec> {
    vec![
        RouteSpec::new(
            1,
            Method::POST,
            "/nodes/{id}/copy",
            post(copy_route),
            copy_operation(),
        )
        .with_components(copy_components()),
    ]
}

fn copy_operation() -> stube_sdk::openapi::openapi::path::Operation {
    OperationBuilder::new()
        .operation_id(Some("copyNode"))
        .tag("files")
        .request_body(Some(
            RequestBody::builder()
                .description(Some(
                    "The destination folder, optional name and conflict policy",
                ))
                .required(Some(Required::True))
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesCopyRequest")))),
                )
                .build(),
        ))
        .response(
            "201",
            ApiResponse::builder()
                .description("The copied node")
                .content(
                    "application/json",
                    Content::new(Some(RefOr::Ref(Ref::from_schema_name("FilesNode")))),
                )
                .build(),
        )
        .build()
}

fn copy_components() -> Components {
    let value = serde_json::json!({
        "schemas": {
            "FilesCopyRequest": {
                "type": "object",
                "additionalProperties": false,
                "required": ["parent"],
                "properties": {
                    "parent": { "type": "string" },
                    "name": { "type": "string" },
                    "on_conflict": { "$ref": "#/components/schemas/FilesCopyConflict" }
                }
            },
            "FilesCopyConflict": {
                "type": "string",
                "enum": ["fail", "rename"]
            }
        }
    });
    serde_json::from_value(value).unwrap_or_default()
}

fn not_a_folder() -> Problem {
    Problem::module(
        "files",
        "not-a-folder",
        StatusCode::CONFLICT,
        "This item is not a folder",
    )
}

#[derive(Debug, thiserror::Error)]
#[error("replace outcome is not valid for a copy")]
struct UnexpectedReplace;

#[derive(Debug, thiserror::Error)]
#[error("copied parent was not copied before its child")]
struct MissingCopiedParent;

#[derive(Debug, thiserror::Error)]
#[error("copy root was not produced")]
struct MissingCopiedRoot;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_operation_documents_request_and_response() {
        let operation = copy_operation();
        assert!(operation.request_body.is_some());
        assert!(operation.responses.responses.contains_key("201"));
        assert!(copy_components().schemas.contains_key("FilesCopyRequest"));
    }
}
