//! Streamed folder archives (Files design D7).

use std::collections::{HashSet, VecDeque};
use std::io;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::get;
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use percent_encoding::{AsciiSet, CONTROLS, percent_encode};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::language::Language;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::{
    Content, ObjectBuilder, Response as ApiResponse, ResponsesBuilder, Schema, SchemaFormat, Type,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    BlobHash, ByteRange, ByteStream, CoreProblem, ModuleCtx, Principal, PrincipalKind, Problem,
    RouteMeta, RouteSpec,
};
use stube_zip_stream::Writer as ArchiveWriter;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::download::{content_disposition, owner_of, safety};
use crate::external;
use crate::names::Name;
use crate::spaces::HOME_ROOT;
use crate::tree::{Chain, Kind};

const PAGE_SIZE: i64 = 500;
const VIEW: &str = "view";
const ZIP_NAME_ESCAPE: &AsciiSet = &CONTROLS.add(b'/').add(b'\\');

type ArchiveRow = (
    Uuid,
    String,
    String,
    String,
    Option<Vec<u8>>,
    OffsetDateTime,
    String,
);

struct ArchiveNode {
    id: Uuid,
    kind: Kind,
    name: String,
    name_key: String,
    origin: String,
    blob_hash: Option<Vec<u8>>,
    modified_at: OffsetDateTime,
}

struct PendingNode {
    node: ArchiveNode,
    visible: bool,
}

struct FolderPage {
    id: Uuid,
    path: String,
    after: Option<(String, Uuid)>,
    pending: VecDeque<PendingNode>,
    finished: bool,
}

impl FolderPage {
    fn new(id: Uuid, path: String) -> Self {
        Self {
            id,
            path,
            after: None,
            pending: VecDeque::new(),
            finished: false,
        }
    }
}

/// `GET /folders/{id}/archive`.
pub(crate) async fn archive_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
    asked: HeaderMap,
) -> Result<Response, Problem> {
    let (name, whole_space) = visible_folder(&ctx, &principal, id).await?;
    // To a guest, "Home" is their own.
    let name = if whole_space && name == HOME_ROOT && principal.kind() == PrincipalKind::Link {
        if Language::asked_for(&asked).is_german() {
            "Geteilte Dateien".to_owned()
        } else {
            "Shared files".to_owned()
        }
    } else {
        name
    };
    let task_ctx = ctx.clone();
    let task_principal = principal.clone();
    let body = Body::from_stream(stube_zip_stream::stream(move |writer| async move {
        write_archive(&task_ctx, &task_principal, id, writer)
            .await
            .map_err(|_| {
                tracing::warn!("folder archive stream failed");
                io::Error::other("archive generation failed")
            })
    }));
    let mut response = Response::new(body);
    *response.status_mut() = StatusCode::OK;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    headers.insert(
        CONTENT_DISPOSITION,
        content_disposition(false, "application/zip", &format!("{name}.zip")),
    );
    safety(headers);
    Ok(response)
}

/// The name of folder `id` and whether it is the top of a space.
async fn visible_folder(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<(String, bool), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let Some(chain) = Chain::load(&mut tx, id)
        .await?
        .filter(|chain| chain.is_live() && chain.node().kind == Kind::Folder)
    else {
        return Err(not_found());
    };
    let visible = ctx
        .authz()?
        .check(
            &mut tx,
            principal,
            VIEW,
            &ObjectRef::new("files/folder", id),
        )
        .await?;
    tx.rollback().await?;
    if visible {
        let folder = chain.node();
        Ok((folder.name.clone(), folder.parent.is_none()))
    } else {
        Err(not_found())
    }
}

async fn write_archive(
    ctx: &ModuleCtx,
    principal: &Principal,
    root: Uuid,
    mut zip: ArchiveWriter,
) -> Result<(), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut skipped = Vec::new();
    let mut archive_entries = HashSet::new();
    let mut folders = vec![FolderPage::new(root, String::new())];
    while !folders.is_empty() {
        let index = folders.len() - 1;
        if folders[index].pending.is_empty() {
            if folders[index].finished {
                folders.pop();
                continue;
            }
            let page = child_page(
                ctx,
                principal,
                folders[index].id,
                folders[index].after.as_ref(),
            )
            .await?;
            if page.is_empty() {
                folders[index].finished = true;
                continue;
            }
            let Some(last) = page.last() else {
                continue;
            };
            folders[index].after = Some((last.node.name_key.clone(), last.node.id));
            folders[index].pending.extend(page);
        }

        let Some(pending) = folders[index].pending.pop_front() else {
            continue;
        };
        let parent_path = folders[index].path.clone();
        let node = pending.node;
        match node.kind {
            Kind::Folder => {
                let path = if pending.visible {
                    if let Some(path) = child_path(&parent_path, &node.name, &node.origin) {
                        let entry_path = format!("{path}/");
                        stube_zip_stream::write_empty(&mut zip, &entry_path, node.modified_at)
                            .await
                            .map_err(|error| Problem::internal(&error))?;
                        archive_entries.insert(entry_path);
                        path
                    } else if node.origin == "managed" {
                        return Err(internal("managed folder has an invalid archive name"));
                    } else {
                        parent_path
                    }
                } else {
                    parent_path
                };
                folders.push(FolderPage::new(node.id, path));
            }
            Kind::File if pending.visible => {
                let Some(path) = child_path(&parent_path, &node.name, &node.origin) else {
                    if node.origin == "external" {
                        skipped.push(skipped_path(&parent_path, &node.name));
                        continue;
                    }
                    return Err(internal("managed file has an invalid archive name"));
                };
                if node.origin == "managed" {
                    archive_entries.insert(path.clone());
                    write_file(&mut zip, ctx, &scope, node, &path).await?;
                    continue;
                }
                // Escaping can give two names on a disk the same path in the archive.
                if !archive_entries.contains(&path)
                    && write_mounted(&mut zip, ctx, principal, &scope, node.id, &path).await?
                {
                    archive_entries.insert(path);
                } else {
                    skipped.push(path);
                }
            }
            Kind::File => {}
        }
    }

    if !skipped.is_empty() {
        let content = format!("{}\n", skipped.join("\n"));
        let report_path = stube_zip_stream::skipped_report_path(&archive_entries)
            .ok_or_else(|| internal("archive has no available skipped-report name"))?;
        stube_zip_stream::write_text(&mut zip, &report_path, OffsetDateTime::now_utc(), &content)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    stube_zip_stream::finish(zip)
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(())
}

async fn child_page(
    ctx: &ModuleCtx,
    principal: &Principal,
    parent: Uuid,
    after: Option<&(String, Uuid)>,
) -> Result<Vec<PendingNode>, Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut tx = ctx.begin(&scope).await?;
    let rows: Vec<ArchiveRow> = if let Some((name_key, id)) = after {
        sqlx::query_as(
            "SELECT id, kind, name, origin, blob_hash, modified_at, name_key \
             FROM m_files.nodes WHERE household_id = core.current_household() \
               AND parent_id = $1 AND trashed_at IS NULL \
               AND (name_key, id) > ($2, $3) \
             ORDER BY name_key, id LIMIT $4",
        )
        .bind(parent)
        .bind(name_key)
        .bind(id)
        .bind(PAGE_SIZE)
        .fetch_all(tx.conn())
        .await
    } else {
        sqlx::query_as(
            "SELECT id, kind, name, origin, blob_hash, modified_at, name_key \
             FROM m_files.nodes WHERE household_id = core.current_household() \
               AND parent_id = $1 AND trashed_at IS NULL \
             ORDER BY name_key, id LIMIT $2",
        )
        .bind(parent)
        .bind(PAGE_SIZE)
        .fetch_all(tx.conn())
        .await
    }
    .map_err(|error| Problem::internal(&error))?;

    let nodes: Vec<ArchiveNode> = rows
        .into_iter()
        .map(
            |(id, kind, name, origin, blob_hash, modified_at, name_key)| {
                Ok(ArchiveNode {
                    id,
                    kind: Kind::parse(&kind)?,
                    name,
                    name_key,
                    origin,
                    blob_hash,
                    modified_at,
                })
            },
        )
        .collect::<Result<_, Problem>>()?;
    let objects: Vec<ObjectRef> = nodes
        .iter()
        .map(|node| ObjectRef::new(node.kind.type_name(), node.id))
        .collect();
    let visible = ctx
        .authz()?
        .check_batch(&mut tx, principal, VIEW, &objects)
        .await?;
    tx.rollback().await?;
    Ok(nodes
        .into_iter()
        .zip(visible)
        .map(|(node, visible)| PendingNode { node, visible })
        .collect())
}

async fn write_file(
    zip: &mut ArchiveWriter,
    ctx: &ModuleCtx,
    scope: &TxScope,
    node: ArchiveNode,
    path: &str,
) -> Result<(), Problem> {
    let hash_bytes = node
        .blob_hash
        .ok_or_else(|| internal("managed file has no blob hash"))?;
    let hash: [u8; 32] = hash_bytes
        .try_into()
        .map_err(|_| internal("managed file has an invalid blob hash"))?;
    let hash = BlobHash::from_bytes(hash);
    let owner = owner_of(node.id)?;
    let read = ctx
        .blobs()
        .map_err(|error| Problem::internal(&error))?
        .read(scope, &owner, &hash, ByteRange::Full)
        .await
        .map_err(Problem::from)?;
    let length = read.range.end - read.range.start;
    stube_zip_stream::write_body(zip, path, node.modified_at, length, read.body)
        .await
        .map_err(|error| Problem::internal(&error))
}

/// The mounted file `id` with its first bytes read, or `None` when it is left out: a share
/// link reads none, and a file may be gone or its disk away.
async fn open_mounted(
    ctx: &ModuleCtx,
    principal: &Principal,
    scope: &TxScope,
    id: Uuid,
) -> Result<Option<Mounted>, Problem> {
    if principal.kind() == PrincipalKind::Link {
        return Ok(None);
    }
    let read = async {
        let opened = external::open(ctx, scope, id).await?;
        let (size, modified_at) = (opened.size(), opened.modified_at());
        let (_, body) = opened.read(ByteRange::Full).await?;
        Ok::<_, Problem>(Mounted {
            size,
            modified_at,
            body,
        })
    };
    match read.await {
        Ok(mounted) => Ok(Some(mounted)),
        Err(problem) => match problem.status() {
            StatusCode::NOT_FOUND | StatusCode::SERVICE_UNAVAILABLE => Ok(None),
            _ => Err(problem),
        },
    }
}

/// Writes the mounted file `id`, or answers `false` when [`open_mounted`] leaves it out.
async fn write_mounted(
    zip: &mut ArchiveWriter,
    ctx: &ModuleCtx,
    principal: &Principal,
    scope: &TxScope,
    id: Uuid,
    path: &str,
) -> Result<bool, Problem> {
    let Some(file) = open_mounted(ctx, principal, scope, id).await? else {
        return Ok(false);
    };
    stube_zip_stream::write_body(zip, path, file.modified_at, file.size, file.body)
        .await
        .map_err(|error| Problem::internal(&error))?;
    Ok(true)
}

/// A file of a mounted folder on its way into the archive.
struct Mounted {
    size: u64,
    modified_at: OffsetDateTime,
    body: ByteStream,
}

fn child_path(parent: &str, name: &str, origin: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    let component = if name == "." {
        "%2E".to_owned()
    } else if name == ".." {
        "%2E%2E".to_owned()
    } else if origin == "managed" {
        Name::parse(name, "/name").ok()?;
        name.to_owned()
    } else {
        percent_encode(name.as_bytes(), ZIP_NAME_ESCAPE).to_string()
    };
    Some(if parent.is_empty() {
        component
    } else {
        format!("{parent}/{component}")
    })
}

fn skipped_path(parent: &str, name: &str) -> String {
    let escaped: String = name.chars().flat_map(char::escape_default).collect();
    if parent.is_empty() {
        escaped
    } else {
        format!("{parent}/{escaped}")
    }
}

fn not_found() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn internal(message: &'static str) -> Problem {
    Problem::internal(&io::Error::other(message))
}

/// The folder archive routes of `/api/files/v1`.
#[must_use]
pub fn routes() -> Vec<RouteSpec> {
    let operation = OperationBuilder::new()
        .operation_id(Some("archiveFolder"))
        .tag("files")
        .responses(
            ResponsesBuilder::new().response(
                "200",
                ApiResponse::builder()
                    .description("A streamed ZIP archive")
                    .content(
                        "application/zip",
                        Content::new(Some(Schema::Object(
                            ObjectBuilder::new()
                                .schema_type(Type::String)
                                .format(Some(SchemaFormat::Custom("binary".to_owned())))
                                .build(),
                        ))),
                    )
                    .build(),
            ),
        )
        .build();
    let meta = RouteMeta::rest(&Method::GET).streaming();
    vec![
        RouteSpec::new(
            1,
            Method::GET,
            "/folders/{id}/archive",
            get(archive_route),
            operation,
        )
        .with_meta(meta),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_preserves_utf8_and_percent_in_managed_names() {
        assert_eq!(
            child_path("parent", "café 100%.txt", "managed"),
            Some("parent/café 100%.txt".to_owned())
        );
    }

    #[test]
    fn archive_escapes_external_path_separators() {
        assert_eq!(
            child_path("parent", "external/name", "external"),
            Some("parent/external%2Fname".to_owned())
        );
    }
}
