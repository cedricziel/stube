//! Streamed folder archives (Files design D7).

use std::collections::{HashSet, VecDeque};
use std::io;

use async_zip::base::write::ZipFileWriter as BaseZipFileWriter;
use async_zip::{Compression, ZipDateTimeBuilder, ZipEntryBuilder};
use axum::body::Body;
use axum::extract::{Path, State};
use axum::response::Response;
use axum::routing::get;
use bytes::Bytes;
use futures_lite::io::AsyncWriteExt;
use futures_util::{Stream, StreamExt};
use http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use http::{HeaderValue, Method, StatusCode};
use percent_encoding::{AsciiSet, CONTROLS, percent_encode};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::{
    Content, ObjectBuilder, Response as ApiResponse, ResponsesBuilder, Schema, SchemaFormat, Type,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{
    BlobHash, ByteRange, CoreProblem, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
};
use time::{OffsetDateTime, UtcOffset};
use tokio::io::AsyncReadExt;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::download::{content_disposition, owner_of, safety};
use crate::names::Name;
use crate::tree::{Chain, Kind};

type ArchiveWriter = async_zip::tokio::write::ZipFileWriter<tokio::io::DuplexStream>;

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

struct ProducerGuard(JoinHandle<()>);

impl Drop for ProducerGuard {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// `GET /folders/{id}/archive`.
async fn archive_route(
    State(ctx): State<ModuleCtx>,
    principal: Principal,
    Path(id): Path<Uuid>,
) -> Result<Response, Problem> {
    let name = visible_folder(&ctx, &principal, id).await?;
    let (writer, reader) = tokio::io::duplex(64 * 1024);
    let (done_tx, done_rx) = oneshot::channel();
    let task_ctx = ctx.clone();
    let task_principal = principal.clone();
    let task = tokio::spawn(async move {
        let result = write_archive(&task_ctx, &task_principal, id, writer)
            .await
            .map_err(|_| {
                tracing::warn!("folder archive stream failed");
                io::Error::other("archive generation failed")
            });
        let _ = done_tx.send(result);
    });
    let body = Body::from_stream(archive_stream(reader, done_rx, ProducerGuard(task)));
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

fn archive_stream(
    reader: tokio::io::DuplexStream,
    done: oneshot::Receiver<Result<(), io::Error>>,
    producer: ProducerGuard,
) -> impl Stream<Item = Result<Bytes, io::Error>> + Send + 'static {
    futures_util::stream::try_unfold(
        (reader, Some(done), producer),
        |(mut reader, mut done, producer)| async move {
            let mut buffer = vec![0; 64 * 1024];
            match reader.read(&mut buffer).await {
                Ok(0) => {
                    done.take()
                        .ok_or_else(|| io::Error::other("archive stream ended unexpectedly"))?
                        .await
                        .map_err(|_| io::Error::other("archive generation stopped"))??;
                    Ok(None)
                }
                Ok(length) => Ok(Some((
                    Bytes::copy_from_slice(&buffer[..length]),
                    (reader, done, producer),
                ))),
                Err(error) => Err(error),
            }
        },
    )
}

async fn visible_folder(
    ctx: &ModuleCtx,
    principal: &Principal,
    id: Uuid,
) -> Result<String, Problem> {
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
        Ok(chain.node().name.clone())
    } else {
        Err(not_found())
    }
}

async fn write_archive(
    ctx: &ModuleCtx,
    principal: &Principal,
    root: Uuid,
    output: tokio::io::DuplexStream,
) -> Result<(), Problem> {
    let scope = TxScope::from_principal(principal)?;
    let mut zip = BaseZipFileWriter::with_tokio(output);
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
                        write_empty_entry(&mut zip, &entry_path, node.modified_at).await?;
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
                if node.origin != "managed" {
                    skipped.push(path);
                    continue;
                }
                archive_entries.insert(path.clone());
                write_file(&mut zip, ctx, &scope, node, &path).await?;
            }
            Kind::File => {}
        }
    }

    if !skipped.is_empty() {
        let content = format!("{}\n", skipped.join("\n"));
        let report_path = skipped_report_path(&archive_entries)
            .ok_or_else(|| internal("archive has no available skipped-report name"))?;
        let mut entry = zip
            .write_entry_stream(zip_entry(&report_path, OffsetDateTime::now_utc()))
            .await
            .map_err(|error| Problem::internal(&error))?;
        entry
            .write_all(content.as_bytes())
            .await
            .map_err(|error| Problem::internal(&error))?;
        entry
            .close()
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    zip.close()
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
    let mut entry = zip
        .write_entry_stream(zip_entry(path, node.modified_at))
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut body = read.body;
    while let Some(chunk) = body.next().await {
        entry
            .write_all(&chunk.map_err(|error| Problem::internal(&error))?)
            .await
            .map_err(|error| Problem::internal(&error))?;
    }
    entry
        .close()
        .await
        .map_err(|error| Problem::internal(&error))
}

async fn write_empty_entry(
    zip: &mut ArchiveWriter,
    path: &str,
    modified_at: OffsetDateTime,
) -> Result<(), Problem> {
    let entry = zip
        .write_entry_stream(zip_entry(path, modified_at))
        .await
        .map_err(|error| Problem::internal(&error))?;
    entry
        .close()
        .await
        .map_err(|error| Problem::internal(&error))
}

fn zip_entry(path: &str, modified_at: OffsetDateTime) -> ZipEntryBuilder {
    let at = modified_at.to_offset(UtcOffset::UTC);
    let date = ZipDateTimeBuilder::new()
        .year(at.year().clamp(1980, 2107))
        .month(at.month() as u32)
        .day(u32::from(at.day()))
        .hour(u32::from(at.hour()))
        .minute(u32::from(at.minute()))
        .second(u32::from(at.second()))
        .build();
    ZipEntryBuilder::new(path.to_owned().into(), Compression::Stored).last_modification_date(date)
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

fn skipped_report_path(existing: &HashSet<String>) -> Option<String> {
    const BASE: &str = "_stube-skipped.txt";
    if !existing.contains(BASE) && !existing.contains(&format!("{BASE}/")) {
        return Some(BASE.to_owned());
    }
    let mut suffix = 1_u64;
    loop {
        let candidate = format!("_stube-skipped-{suffix}.txt");
        if !existing.contains(&candidate) && !existing.contains(&format!("{candidate}/")) {
            return Some(candidate);
        }
        suffix = suffix.checked_add(1)?;
    }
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

    #[tokio::test]
    async fn streamed_zip64_descriptor_contains_actual_eight_byte_sizes() {
        let (writer, mut reader) = tokio::io::duplex(64 * 1024);
        let producer = tokio::spawn(async move {
            let mut zip = BaseZipFileWriter::with_tokio(writer);
            let mut entry = zip
                .write_entry_stream(zip_entry("note.txt", OffsetDateTime::now_utc()))
                .await
                .unwrap();
            entry.write_all(b"archive bytes").await.unwrap();
            entry.close().await.unwrap();
            zip.close().await.unwrap();
        });
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await.unwrap();
        producer.await.unwrap();

        let name_length = usize::from(u16::from_le_bytes(bytes[26..28].try_into().unwrap()));
        let extra_length = usize::from(u16::from_le_bytes(bytes[28..30].try_into().unwrap()));
        let data_start = 30 + name_length + extra_length;
        let data_end = data_start + b"archive bytes".len();
        assert_eq!(&bytes[data_end..data_end + 4], b"PK\x07\x08");
        assert_eq!(
            u64::from_le_bytes(bytes[data_end + 8..data_end + 16].try_into().unwrap()),
            13
        );
        assert_eq!(
            u64::from_le_bytes(bytes[data_end + 16..data_end + 24].try_into().unwrap()),
            13
        );
    }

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

    #[test]
    fn archive_report_avoids_existing_directory_name() {
        let existing = HashSet::from(["_stube-skipped.txt/".to_owned()]);
        assert_eq!(
            skipped_report_path(&existing),
            Some("_stube-skipped-1.txt".to_owned())
        );
    }
}
