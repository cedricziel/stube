//! Files event ingestion (photos design D3).

use std::collections::BTreeSet;
use std::str::FromStr;
use std::sync::{Arc, OnceLock};

use serde::Deserialize;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::blobs::BlobHash;
use stube_sdk::db::sqlx;
use stube_sdk::events::{
    DeliveryTx, EventEnvelope, EventHandler, EventSubscriber, EventType, NewEvent,
};
use stube_sdk::jobs::ErrorCode;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

const FILE_SUBSCRIBER: &str = "photos.files";
const LIVE_FILE_SUBSCRIBER: &str = "photos.files.live";
const EXTRACT_RECOVERY_SUBSCRIBER: &str = "photos.extract.recovery.v2";
const ASSET_CREATED: &str = "dev.stube.photos.asset.created";
const ASSET_UPDATED: &str = "dev.stube.photos.asset.updated";
const ASSET_DELETED: &str = "dev.stube.photos.asset.deleted";

const FILE_UPDATED: &str = "dev.stube.files.file.updated";
const FILE_MOVED: &str = "dev.stube.files.file.moved";
const FILE_TRASHED: &str = "dev.stube.files.file.trashed";
const FILE_RESTORED: &str = "dev.stube.files.file.restored";
const FILE_DELETED: &str = "dev.stube.files.file.deleted";
const FOLDER_UPDATED: &str = "dev.stube.files.folder.updated";
const FOLDER_MOVED: &str = "dev.stube.files.folder.moved";
const FOLDER_TRASHED: &str = "dev.stube.files.folder.trashed";
const FOLDER_RESTORED: &str = "dev.stube.files.folder.restored";
const FOLDER_DELETED: &str = "dev.stube.files.folder.deleted";

/// Contributes the Files event subscriber and the asset creation event type.
pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(EventType::new(ASSET_CREATED));
    contributions.add(EventType::new(ASSET_UPDATED));
    contributions.add(EventType::new(ASSET_DELETED));
    contributions.add(file_subscriber(Arc::clone(&context)));
    contributions.add(extraction_recovery_subscriber(Arc::clone(&context)));
    contributions.add(live_file_subscriber(context));
}

fn file_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        FILE_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(FilesEvents(context)),
    )
    .backfill()
}

fn live_file_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        LIVE_FILE_SUBSCRIBER,
        [
            "dev.stube.files.file.created",
            FILE_UPDATED,
            FILE_MOVED,
            FILE_TRASHED,
            FILE_RESTORED,
            FILE_DELETED,
            FOLDER_UPDATED,
            FOLDER_MOVED,
            FOLDER_TRASHED,
            FOLDER_RESTORED,
            FOLDER_DELETED,
        ],
        Arc::new(FilesEvents(context)),
    )
}

fn extraction_recovery_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        EXTRACT_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(ExtractionRecovery(context)),
    )
    .backfill()
}

#[derive(Debug)]
struct ExtractionRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for ExtractionRecovery {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = self.0.get() else {
                return Err(error_code("not-ready"));
            };
            if !ctx
                .household_modules()
                .is_enabled(event.household, crate::MODULE_ID)
                .await
                .map_err(|_| error_code("module-state"))?
            {
                return Ok(());
            }
            if delivery.household_scope().is_none() {
                return Err(error_code("wrong-scope"));
            }
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let content_version = event
                .data
                .get("content_version")
                .and_then(serde_json::Value::as_i64)
                .or(event.subject_version)
                .ok_or_else(|| error_code("invalid-event"))?;
            sqlx::query(
                "UPDATE m_photos.assets AS a SET state = 'pending' \
                 WHERE household_id = $1 AND file_id = $2 AND content_version IN ($3, $4) \
                   AND kind = 'video' AND media_type IN ('video/mp4','video/quicktime','video/3gpp') \
                   AND taken_source = 'container' AND taken_at = '1904-01-01 00:00:00+00' \
                   AND taken_local = '1904-01-01' AND NOT tz_known \
                   AND state <> 'pending' AND trashed_at IS NULL \
                   AND NOT EXISTS (SELECT 1 FROM m_photos.asset_overrides o \
                       WHERE o.household_id = a.household_id AND o.asset_id = a.id \
                         AND o.taken_local IS NOT NULL)",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(content_version)
            .bind(event.subject_version)
            .execute(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            let asset: Option<(Uuid, i64)> = sqlx::query_as(
                "SELECT id, content_version FROM m_photos.assets WHERE household_id = $1 AND file_id = $2 \
                 AND content_version IN ($3, $4) AND state = 'pending' AND trashed_at IS NULL",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(content_version)
            .bind(event.subject_version)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version)) = asset {
                crate::extract::enqueue_extract(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

#[derive(Debug)]
struct FilesEvents(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for FilesEvents {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = self.0.get() else {
                return Err(error_code("not-ready"));
            };
            if !ctx
                .household_modules()
                .is_enabled(event.household, crate::MODULE_ID)
                .await
                .map_err(|_| error_code("module-state"))?
            {
                return Ok(());
            }
            let Some(scope) = delivery.household_scope().cloned() else {
                return Err(error_code("wrong-scope"));
            };
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            if event.type_ != "dev.stube.files.file.created"
                && event.type_ != "dev.stube.files.file.snapshot"
            {
                return handle_lifecycle(ctx, tx, &scope, event).await;
            }
            let Some(Inserted {
                asset_id,
                displaced,
            }) = insert_file(tx, &event.subject, event)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "Photos could not index a Files event");
                    error_code("photos-storage")
                })?
            else {
                if event_is_sidecar(event) {
                    reextract_sidecar_asset(ctx, tx, event).await?;
                }
                return Ok(());
            };
            let tuple = TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("photos/asset", asset_id),
                "source",
                SubjectRef::new("files/file", event.subject.uuid()),
            ));
            ctx.authz()
                .map_err(|_| error_code("authorization"))?
                .write_scoped(tx, &scope, &[tuple], &[])
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "Photos could not write an asset source tuple");
                    error_code("authorization")
                })?;
            let subject = GlobalId::from_parts("photos", "asset", asset_id)
                .map_err(|_| error_code("invalid-id"))?;
            let data = serde_json::json!({"file_id": event.subject}).to_string();
            ctx.events()
                .map_err(|_| error_code("events-unavailable"))?
                .publish(
                    tx,
                    NewEvent::new(ASSET_CREATED, subject, data).subject_version(1),
                )
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "Photos could not publish asset.created");
                    error_code("event-publish")
                })?;
            let content_version: i64 = sqlx::query_scalar(
                "SELECT content_version FROM m_photos.assets \
                 WHERE household_id = $1 AND id = $2",
            )
            .bind(tx.household())
            .bind(asset_id)
            .fetch_one(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            crate::extract::enqueue_extract(ctx, tx, asset_id, content_version).await?;
            for asset in displaced {
                requeue_extraction(ctx, tx, asset).await?;
            }
            Ok(())
        })
    }
}

async fn enqueue_restored(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    changed: Vec<(Uuid, i64, bool)>,
    trashed: bool,
) -> Result<(), ErrorCode> {
    if !trashed {
        for (asset, version, pending) in changed {
            if pending {
                crate::extract::enqueue_extract(ctx, tx, asset, version).await?;
            }
        }
    }
    Ok(())
}

async fn handle_lifecycle(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &stube_sdk::TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    match event.type_.as_str() {
        FILE_UPDATED | FILE_MOVED => update_file(ctx, tx, event).await,
        FILE_TRASHED | FILE_RESTORED => {
            let trashed = event.type_ == FILE_TRASHED;
            let changed: Vec<(Uuid, i64, bool)> = sqlx::query_as(
                "UPDATE m_photos.assets SET trashed_at = CASE WHEN $3 THEN now() ELSE NULL END, \
                 revision = revision + 1, updated_at = now() \
                 WHERE household_id = $1 AND file_id = $2 \
                   AND (($3 AND trashed_at IS NULL) OR (NOT $3 AND trashed_at IS NOT NULL)) \
                 RETURNING id, content_version, state = 'pending'",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(trashed)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            enqueue_restored(ctx, tx, changed, trashed).await
        }
        FILE_DELETED => delete_file(ctx, tx, scope, event).await,
        FOLDER_UPDATED | FOLDER_MOVED => move_folder(tx, event).await,
        FOLDER_TRASHED | FOLDER_RESTORED => {
            let path = event
                .data
                .get("path")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| error_code("invalid-event"))?;
            let trashed = event.type_ == FOLDER_TRASHED;
            let changed: Vec<(Uuid, i64, bool)> = sqlx::query_as(
                "UPDATE m_photos.assets SET trashed_at = CASE WHEN $3 THEN now() ELSE NULL END, \
                 revision = revision + 1, updated_at = now() \
                 WHERE household_id = $1 AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/') \
                   AND (($3 AND trashed_at IS NULL) OR (NOT $3 AND trashed_at IS NOT NULL)) \
                 RETURNING id, content_version, state = 'pending'",
            )
            .bind(tx.household())
            .bind(path)
            .bind(trashed)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            enqueue_restored(ctx, tx, changed, trashed).await
        }
        FOLDER_DELETED => {
            let path = event
                .data
                .get("path")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(|| error_code("invalid-event"))?;
            let files: Vec<Uuid> = sqlx::query_scalar(
                "SELECT file_id FROM m_photos.assets WHERE household_id = $1 \
                 AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/') ORDER BY id",
            )
            .bind(tx.household())
            .bind(path)
            .fetch_all(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            for file in files {
                let subject = GlobalId::from_parts("files", "file", file)
                    .map_err(|_| error_code("invalid-id"))?;
                let mut child = event.clone();
                child.subject = subject;
                delete_file(ctx, tx, scope, &child).await?;
            }
            sqlx::query("DELETE FROM m_photos.sidecar_files WHERE household_id = $1 AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')")
                .bind(tx.household()).bind(path).execute(tx.conn()).await.map_err(|error| storage_error(&error))?;
            Ok(())
        }
        _ => Ok(()),
    }
}

async fn update_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let data: FileData =
        serde_json::from_value(event.data.clone()).map_err(|_| error_code("invalid-event"))?;
    let changed = event
        .data
        .get("changed")
        .and_then(serde_json::Value::as_array);
    let content_changed = event.type_ == FILE_UPDATED
        && changed.is_some_and(|fields| fields.iter().any(|field| field == "content"));
    let name_changed = event.type_ == FILE_MOVED
        || (event.type_ == FILE_UPDATED
            && changed.is_some_and(|fields| fields.iter().any(|field| field == "name")));
    if !content_changed && !name_changed {
        return Ok(());
    }
    let (folder, _) = split_stem(&data.path);
    let hash = data
        .blake3
        .as_deref()
        .map(BlobHash::from_str)
        .transpose()
        .map_err(|_| error_code("invalid-event"))?
        .map(|hash| hash.as_bytes().to_vec());
    let updated: Option<(Uuid, i64)> = sqlx::query_as(
        "UPDATE m_photos.assets SET \
         content_version = CASE WHEN $3 THEN $4 ELSE content_version END, \
         content_blake3 = CASE WHEN $3 THEN $5 ELSE content_blake3 END, \
         size = CASE WHEN $3 THEN $9 ELSE size END, \
         file_etag = CASE WHEN $3 THEN NULL ELSE file_etag END, \
         state = CASE WHEN $3 THEN 'pending' ELSE state END, \
         file_name = CASE WHEN $6 THEN $7 ELSE file_name END, \
         folder_path = CASE WHEN $6 THEN $8 ELSE folder_path END, \
         revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND file_id = $2 RETURNING id, content_version",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .bind(content_changed)
    .bind(data.content_version)
    .bind(hash)
    .bind(name_changed)
    .bind(&data.name)
    .bind(folder)
    .bind(data.size)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    sqlx::query(
        "UPDATE m_photos.sidecar_files SET content_version = CASE WHEN $3 THEN $4 ELSE content_version END, \
         full_name = CASE WHEN $5 THEN $6 ELSE full_name END, folder_path = CASE WHEN $5 THEN $7 ELSE folder_path END, \
         stem = CASE WHEN $5 THEN $8 ELSE stem END WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .bind(content_changed)
    .bind(data.content_version)
    .bind(name_changed)
    .bind(&data.name)
    .bind(folder)
    .bind(split_stem(&data.path).1)
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    if content_changed {
        if let Some((asset, content_version)) = updated {
            crate::extract::enqueue_extract(ctx, tx, asset, content_version).await?;
        } else if event_is_sidecar(event) {
            reextract_sidecar_asset(ctx, tx, event).await?;
        }
    }
    Ok(())
}

fn event_is_sidecar(event: &EventEnvelope) -> bool {
    event
        .data
        .get("name")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|name| {
            name.to_ascii_lowercase().ends_with(".xmp")
                || event
                    .data
                    .get("media_type")
                    .and_then(serde_json::Value::as_str)
                    == Some("application/rdf+xml")
        })
}

async fn reextract_sidecar_asset(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let paired: Option<Uuid> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?
    .flatten();
    match paired {
        Some(asset) => requeue_extraction(ctx, tx, asset).await,
        None => Ok(()),
    }
}

async fn requeue_extraction(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: Uuid,
) -> Result<(), ErrorCode> {
    let current: Option<(i64, String)> = sqlx::query_as(
        "SELECT content_version, state FROM m_photos.assets \
         WHERE household_id = $1 AND id = $2 AND trashed_at IS NULL",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let Some((content_version, state)) = current else {
        return Ok(());
    };
    if state != "pending" {
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'pending', revision = revision + 1, \
             updated_at = now() WHERE household_id = $1 AND id = $2",
        )
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
    }
    crate::extract::enqueue_extract(ctx, tx, asset, content_version).await
}

async fn move_folder(tx: &mut HouseholdTx, event: &EventEnvelope) -> Result<(), ErrorCode> {
    let changed = event
        .data
        .get("changed")
        .and_then(serde_json::Value::as_array);
    if event.type_ == FOLDER_UPDATED
        && !changed.is_some_and(|fields| {
            fields
                .iter()
                .any(|field| field == "name" || field == "path")
        })
    {
        return Ok(());
    }
    let old = event
        .data
        .get("old_path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| error_code("invalid-event"))?;
    let path = event
        .data
        .get("path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| error_code("invalid-event"))?;
    sqlx::query(
        "UPDATE m_photos.assets SET folder_path = $3 || substring(folder_path from length($2) + 1) \
         WHERE household_id = $1 AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')",
    )
    .bind(tx.household())
    .bind(old)
    .bind(path)
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    sqlx::query(
        "UPDATE m_photos.sidecar_files SET folder_path = $3 || substring(folder_path from length($2) + 1) \
         WHERE household_id = $1 AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')",
    )
    .bind(tx.household())
    .bind(old)
    .bind(path)
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    Ok(())
}

async fn delete_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &stube_sdk::TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let asset: Option<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, revision FROM m_photos.assets WHERE household_id = $1 AND file_id = $2 FOR UPDATE",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let Some((asset, revision)) = asset else {
        sqlx::query("DELETE FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2")
            .bind(tx.household())
            .bind(event.subject.uuid())
            .execute(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
        return Ok(());
    };
    sqlx::query("DELETE FROM m_photos.sidecar_files WHERE household_id = $1 AND (file_id = $2 OR asset_id = $3)")
        .bind(tx.household())
        .bind(event.subject.uuid())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
    let owner =
        GlobalId::from_parts("photos", "asset", asset).map_err(|_| error_code("invalid-id"))?;
    ctx.authz()
        .map_err(|_| error_code("authorization"))?
        .remove_object_scoped(tx, scope, &ObjectRef::new("photos/asset", asset))
        .await
        .map_err(|_| error_code("authorization"))?;
    ctx.blobs()
        .map_err(|_| error_code("blobs-unavailable"))?
        .release(tx, &owner, None)
        .await
        .map_err(|_| error_code("blob-release"))?;
    sqlx::query("DELETE FROM m_photos.assets WHERE household_id = $1 AND id = $2")
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
    ctx.events()
        .map_err(|_| error_code("events-unavailable"))?
        .publish(
            tx,
            NewEvent::new(
                ASSET_DELETED,
                owner,
                serde_json::json!({"file": event.subject}).to_string(),
            )
            .subject_version(revision + 1),
        )
        .await
        .map_err(|_| error_code("event-publish"))?;
    Ok(())
}

fn storage_error(error: &sqlx::Error) -> ErrorCode {
    tracing::warn!(%error, "Photos could not apply a Files lifecycle event");
    error_code("photos-storage")
}

fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[derive(Debug, Deserialize)]
struct FileData {
    name: String,
    path: String,
    media_type: String,
    size: i64,
    origin: String,
    blake3: Option<String>,
    content_version: i64,
    modified_at: String,
}

struct Inserted {
    asset_id: Uuid,
    displaced: Vec<Uuid>,
}

async fn insert_file(
    tx: &mut HouseholdTx,
    file: &GlobalId,
    event: &EventEnvelope,
) -> Result<Option<Inserted>, sqlx::Error> {
    let mut data: FileData = serde_json::from_value(event.data.clone())
        .map_err(|error| sqlx::Error::Protocol(error.to_string()))?;
    if event.type_ == "dev.stube.files.file.snapshot"
        && let Some(version) = event.subject_version
    {
        data.content_version = version;
    }
    if is_sidecar(&data.name, &data.media_type) {
        insert_sidecar(tx, file, &data).await?;
        return Ok(None);
    }
    let Some(kind) = media_kind(&data.media_type, &data.name) else {
        return Ok(None);
    };
    let hash = if data.origin == "managed" {
        data.blake3
            .as_deref()
            .map(BlobHash::from_str)
            .transpose()
            .map_err(|error| sqlx::Error::Protocol(error.to_string()))?
            .map(|hash| hash.as_bytes().to_vec())
    } else {
        None
    };
    let (folder, stem) = split_stem(&data.path);
    let modified_at = time::OffsetDateTime::parse(&data.modified_at, &Rfc3339)
        .map_err(|error| sqlx::Error::Protocol(error.to_string()))?;
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO m_photos.assets AS current \
         (household_id, id, file_id, content_version, file_etag, origin, kind, media_type, size, \
          file_name, folder_path, content_blake3, state, taken_local, taken_at, taken_source) \
         VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8, $9, $10, $11, 'pending', \
          $12, $12, 'mtime') \
         ON CONFLICT (household_id, file_id) DO NOTHING \
         RETURNING id",
    )
    .bind(tx.household())
    .bind(Uuid::now_v7())
    .bind(file.uuid())
    .bind(data.content_version)
    .bind(&data.origin)
    .bind(kind)
    .bind(&data.media_type)
    .bind(data.size)
    .bind(&data.name)
    .bind(folder)
    .bind(hash)
    .bind(modified_at)
    .fetch_optional(tx.conn())
    .await?;
    let Some(asset_id) = inserted else {
        return Ok(None);
    };
    let displaced = if kind == "photo" {
        pair_sidecars(tx, folder, asset_id, stem, &data.name).await?
    } else {
        Vec::new()
    };
    Ok(Some(Inserted {
        asset_id,
        displaced,
    }))
}

async fn insert_sidecar(
    tx: &mut HouseholdTx,
    file: &GlobalId,
    data: &FileData,
) -> Result<(), sqlx::Error> {
    let (folder, stem) = split_stem(&data.path);
    let asset_id: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.assets WHERE household_id = $1 AND folder_path = $2 \
         AND kind = 'photo' \
         AND (lower(file_name) = lower($3) \
              OR lower(regexp_replace(file_name, '\\.[^.]*$', '')) = lower($4)) \
         ORDER BY (lower(file_name) = lower($3)) DESC, id LIMIT 1",
    )
    .bind(tx.household())
    .bind(folder)
    .bind(stem)
    .bind(stem)
    .fetch_optional(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO m_photos.sidecar_files \
         (household_id, file_id, content_version, folder_path, stem, full_name, asset_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           content_version = EXCLUDED.content_version, folder_path = EXCLUDED.folder_path, \
           stem = EXCLUDED.stem, full_name = EXCLUDED.full_name, asset_id = EXCLUDED.asset_id",
    )
    .bind(tx.household())
    .bind(file.uuid())
    .bind(data.content_version)
    .bind(folder)
    .bind(stem)
    .bind(&data.name)
    .bind(asset_id)
    .execute(tx.conn())
    .await?;
    Ok(())
}

async fn pair_sidecars(
    tx: &mut HouseholdTx,
    folder: &str,
    asset_id: Uuid,
    stem: &str,
    name: &str,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let previous: Vec<Option<Uuid>> = sqlx::query_scalar(
        "UPDATE m_photos.sidecar_files AS s SET asset_id = $3 \
         FROM (SELECT file_id, asset_id FROM m_photos.sidecar_files \
               WHERE household_id = $1 AND folder_path = $2 \
                 AND (lower(full_name) = lower($5 || '.xmp') \
                      OR (asset_id IS NULL AND lower(stem) = lower($4)))) AS old \
         WHERE s.household_id = $1 AND s.file_id = old.file_id \
         RETURNING old.asset_id",
    )
    .bind(tx.household())
    .bind(folder)
    .bind(asset_id)
    .bind(stem)
    .bind(name)
    .fetch_all(tx.conn())
    .await?;
    let displaced: BTreeSet<Uuid> = previous
        .into_iter()
        .flatten()
        .filter(|previous| *previous != asset_id)
        .collect();
    Ok(displaced.into_iter().collect())
}

fn is_sidecar(name: &str, media_type: &str) -> bool {
    media_type == "application/rdf+xml" || name.to_ascii_lowercase().ends_with(".xmp")
}

fn split_stem(path: &str) -> (&str, &str) {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    (folder, stem)
}

pub(super) fn media_kind(media_type: &str, name: &str) -> Option<&'static str> {
    let kind = match media_type {
        "image/jpeg"
        | "image/png"
        | "image/webp"
        | "image/avif"
        | "image/heic"
        | "image/heif"
        | "image/gif"
        | "image/tiff"
        | "image/x-adobe-dng"
        | "image/x-canon-cr2"
        | "image/x-canon-cr3"
        | "image/x-nikon-nef"
        | "image/x-sony-arw"
        | "image/x-fuji-raf"
        | "image/x-olympus-orf"
        | "image/x-panasonic-rw2" => "photo",
        "video/mp4" | "video/quicktime" | "video/x-matroska" | "video/webm" | "video/3gpp"
        | "video/x-msvideo" => "video",
        "application/octet-stream" => return extension_kind(name),
        _ => return None,
    };
    Some(kind)
}

fn extension_kind(name: &str) -> Option<&'static str> {
    let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "avif" | "heic" | "heif" | "gif" | "tif" | "tiff"
        | "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" => Some("photo"),
        "mp4" | "mov" | "mkv" | "webm" | "3gp" | "avi" => Some("video"),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::sync::{Arc, Mutex, OnceLock};

    use serde_json::json;
    use stube_sdk::GlobalId;
    use stube_sdk::authz::Authz;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::{EventId, Events, NewEvent};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest};
    use stube_sdk::{
        BoxFuture, Capability, EventEnvelope, Manifest, ModuleCtx, Problem, time::OffsetDateTime,
    };
    use uuid::Uuid;

    use super::{
        FILE_DELETED, FILE_MOVED, FILE_RESTORED, FILE_TRASHED, FILE_UPDATED, FOLDER_DELETED,
        FOLDER_MOVED, FOLDER_RESTORED, FOLDER_TRASHED, FOLDER_UPDATED, file_subscriber,
    };
    use crate::test_support::{begin, begin_event, household, migrated};

    #[derive(Debug, Default)]
    pub(crate) struct EventRecorder(pub(crate) Mutex<Vec<NewEvent>>);

    #[derive(Debug, Default)]
    pub(crate) struct JobsRecorder(pub(crate) Mutex<Vec<EnqueueRequest>>);

    impl Jobs for JobsRecorder {
        fn enqueue<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            request: EnqueueRequest,
        ) -> BoxFuture<'a, Result<JobId, JobError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(request);
                Ok(JobId::new())
            })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: JobId,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }

        fn upsert_schedule<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: ScheduleRequest,
        ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
            Box::pin(async { Ok(ScheduleId::new()) })
        }

        fn delete_schedule<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a str,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    impl Events for EventRecorder {
        fn publish<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            event: NewEvent,
        ) -> BoxFuture<'a, Result<EventId, stube_sdk::events::EventError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(event);
                Ok(EventId::new())
            })
        }

        fn lanes_passed<'a>(
            &'a self,
            _: &'a stube_sdk::TxScope,
            _: EventId,
        ) -> BoxFuture<'a, Result<bool, stube_sdk::events::EventError>> {
            Box::pin(async { Ok(true) })
        }
    }

    #[derive(Debug, Clone, Copy)]
    struct TestModules(bool);

    impl HouseholdModules for TestModules {
        fn is_enabled<'a>(
            &'a self,
            _: stube_sdk::HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            let enabled = self.0;
            Box::pin(async move { Ok(enabled) })
        }

        fn enabled_set(
            &self,
            _: stube_sdk::HouseholdId,
        ) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(BTreeSet::new()) })
        }
    }

    pub(crate) fn handler(
        enabled: bool,
        events: Arc<EventRecorder>,
    ) -> Arc<dyn super::EventHandler> {
        handler_with_jobs(enabled, events, Arc::new(JobsRecorder::default()))
    }

    fn handler_with_jobs(
        enabled: bool,
        events: Arc<EventRecorder>,
        jobs: Arc<JobsRecorder>,
    ) -> Arc<dyn super::EventHandler> {
        handler_from_context(test_context(enabled, events, jobs))
    }

    fn test_context(
        enabled: bool,
        events: Arc<EventRecorder>,
        jobs: Arc<JobsRecorder>,
    ) -> ModuleCtx {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Events,
            Capability::Authz,
            Capability::Jobs,
        ]);
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(crate::test_support::engine()),
            "photos",
        ));
        let events_service: Arc<dyn Events> = events;
        let jobs_service: Arc<dyn Jobs> = jobs;
        ModuleCtxBuilder::new(&manifest, serde_json::Value::Null, metrics)
            .service(Capability::Authz, authz)
            .service(Capability::Events, events_service)
            .service(Capability::Jobs, jobs_service)
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(TestModules(enabled)))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap()
    }

    pub(crate) fn handler_from_context(ctx: ModuleCtx) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context.set(ctx).unwrap();
        file_subscriber(context).handler
    }

    pub(crate) fn file_event(
        household: stube_sdk::HouseholdId,
        file: &GlobalId,
        media_type: &str,
        origin: &str,
        event_type: &str,
    ) -> EventEnvelope {
        EventEnvelope::new(
            EventId::new(),
            household,
            "files",
            event_type,
            file.clone(),
            json!({
                "id": file,
                "space": Uuid::nil(),
                "parent": Uuid::nil(),
                "name": "IMG_0001.jpg",
                "path": "Camera/IMG_0001.jpg",
                "media_type": media_type,
                "size": 123,
                "modified_at": "2026-01-02T03:04:05Z",
                "origin": origin,
                "blake3": if origin == "managed" { Some("0000000000000000000000000000000000000000000000000000000000000000") } else { None },
                "content_version": 1,
                "live": false,
                "changed": []
            }),
            OffsetDateTime::now_utc(),
        )
    }

    fn sidecar_event(household: stube_sdk::HouseholdId, file: &GlobalId) -> EventEnvelope {
        EventEnvelope::new(
            EventId::new(),
            household,
            "files",
            "dev.stube.files.file.created",
            file.clone(),
            json!({
                "id": file,
                "space": Uuid::nil(),
                "parent": Uuid::nil(),
                "name": "IMG_0001.xmp",
                "path": "Camera/IMG_0001.xmp",
                "media_type": "application/rdf+xml",
                "size": 80,
                "modified_at": "2026-01-02T03:04:05Z",
                "origin": "managed",
                "blake3": null,
                "content_version": 1,
                "live": false,
                "changed": []
            }),
            OffsetDateTime::now_utc(),
        )
    }

    pub(crate) async fn deliver(
        db: &stube_db::Db,
        handler: &dyn super::EventHandler,
        event: &EventEnvelope,
    ) {
        let (tx, scope) = begin_event(db, event.household, &event.id.to_string()).await;
        let mut delivery = stube_sdk::DeliveryTx::household(tx, scope);
        handler.handle(&mut delivery, event).await.unwrap();
        delivery.into_household().unwrap().commit().await.unwrap();
    }

    #[tokio::test]
    async fn created_event_makes_pending_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let recorder = Arc::new(EventRecorder::default());
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, recorder.clone(), jobs.clone());
        let event = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;

        let row: (String, String, String, String, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT state, kind, file_name, folder_path, content_blake3 \
             FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            (
                row.0.as_str(),
                row.1.as_str(),
                row.2.as_str(),
                row.3.as_str()
            ),
            ("pending", "photo", "IMG_0001.jpg", "Camera")
        );
        assert_eq!(row.4, Some(vec![0; 32]));
        let source_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples WHERE household_id = $1 \
             AND object_type = 'photos/asset' AND relation = 'source' AND subject_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(source_count, 1);
        tx.commit().await.unwrap();
        let created = recorder.0.lock().unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].type_, super::ASSET_CREATED);
        let requests = jobs.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, "photos.extract");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&requests[0].payload).unwrap(),
            json!({"asset": created[0].subject.uuid(), "content_version": 1})
        );
    }

    #[tokio::test]
    async fn restore_requeues_extraction_for_a_pending_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let handler =
            handler_with_jobs(true, Arc::new(EventRecorder::default()), Arc::clone(&jobs));
        let created = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );
        deliver(db, handler.as_ref(), &created).await;

        let trashed = file_event(home, &file, "image/jpeg", "managed", FILE_TRASHED);
        deliver(db, handler.as_ref(), &trashed).await;
        let restored = file_event(home, &file, "image/jpeg", "managed", FILE_RESTORED);
        deliver(db, handler.as_ref(), &restored).await;

        let folder = GlobalId::from_parts("files", "folder", Uuid::now_v7()).unwrap();
        for kind in [FOLDER_TRASHED, FOLDER_RESTORED] {
            let folder_event = EventEnvelope::new(
                EventId::new(),
                home,
                "files",
                kind,
                folder.clone(),
                json!({"path": "Camera"}),
                OffsetDateTime::now_utc(),
            );
            deliver(db, handler.as_ref(), &folder_event).await;
        }
        deliver(db, handler.as_ref(), &restored).await;

        let requests = jobs.0.lock().unwrap();
        assert_eq!(requests.len(), 3);
        assert_eq!(requests[2].dedup_key, requests[1].dedup_key);
        assert_eq!(requests[0].kind, "photos.extract");
        assert_eq!(requests[1].kind, "photos.extract");
        assert_eq!(requests[0].dedup_key, requests[1].dedup_key);
    }

    #[tokio::test]
    async fn content_update_requeues_extraction_for_new_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let asset = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, file_etag, origin, kind, media_type, \
              size, file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'old-etag', 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_0001.jpg', 'Camera', 'ready', now(), now(), 'file-time')",
        )
        .bind(home)
        .bind(asset)
        .bind(file.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let events = Arc::new(EventRecorder::default());
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, events, jobs.clone());
        let mut event = file_event(home, &file, "image/jpeg", "managed", FILE_UPDATED);
        event.data["changed"] = json!(["content"]);
        event.data["content_version"] = json!(2);
        event.data["size"] = json!(456);
        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (String, i64, Option<String>, i64) = sqlx::query_as(
            "SELECT state, content_version, file_etag, size FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(row, ("pending".to_owned(), 2, None, 456));
        let requests = jobs.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, "photos.extract");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&requests[0].payload).unwrap(),
            json!({"asset": asset, "content_version": 2})
        );
    }

    #[tokio::test]
    async fn late_sidecar_reextracts_image() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let asset = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_1.JPG', 'Camera', 'pending', now(), now(), 'exif')",
        )
        .bind(home)
        .bind(asset)
        .bind(file.uuid())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let initial_extraction =
            crate::extract::tests::extract_ingest_asset(db, home, asset, sidecar.uuid()).await;
        let mut tx = begin(db, home).await;
        let initial: (String, Option<i16>, Option<String>) = sqlx::query_as(
            "SELECT to_char(taken_local, 'YYYY-MM-DD HH24:MI:SS'), tz_offset_min, taken_source \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let events = Arc::new(EventRecorder::default());
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, events, jobs.clone());
        let mut event = sidecar_event(home, &sidecar);
        event.data["name"] = json!("IMG_1.JPG.xmp");
        event.data["path"] = json!("Camera/IMG_1.JPG.xmp");
        deliver(db, handler.as_ref(), &event).await;

        let extraction =
            crate::extract::tests::extract_ingest_asset(db, home, asset, sidecar.uuid()).await;

        let mut tx = begin(db, home).await;
        let row: (String, Option<Uuid>, Option<String>, Option<i16>, Option<String>) = sqlx::query_as(
            "SELECT a.state, s.asset_id, \
                    to_char(a.taken_local, 'YYYY-MM-DD HH24:MI:SS'), a.tz_offset_min, a.taken_source \
             FROM m_photos.assets a \
             LEFT JOIN m_photos.sidecar_files s ON s.household_id = a.household_id \
               AND s.file_id = $3 WHERE a.household_id = $1 AND a.id = $2",
        )
        .bind(home)
        .bind(asset)
        .bind(sidecar.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let requests = jobs.0.lock().unwrap();
        let payload = requests
            .first()
            .and_then(|request| serde_json::from_str::<serde_json::Value>(&request.payload).ok());
        assert_eq!(
            (
                extraction,
                initial_extraction,
                (initial.0.as_str(), initial.1, initial.2.as_deref()),
                (
                    row.0.as_str(),
                    row.1,
                    row.2.as_deref(),
                    row.3,
                    row.4.as_deref(),
                ),
                (
                    requests.len(),
                    requests.first().map(|request| request.kind.as_str()),
                    payload,
                ),
            ),
            (
                stube_sdk::jobs::JobOutcome::Done,
                stube_sdk::jobs::JobOutcome::Done,
                ("2019-01-01 00:00:00", Some(120_i16), Some("exif")),
                (
                    "pending",
                    Some(asset),
                    Some("2014-05-05 14:00:00"),
                    Some(60_i16),
                    Some("sidecar"),
                ),
                (
                    1,
                    Some("photos.extract"),
                    Some(json!({"asset": asset, "content_version": 1})),
                ),
            ),
            "late sidecar pairing, extraction metadata, and re-extraction request must all be correct"
        );
    }

    #[tokio::test]
    async fn snapshot_backfill_indexes_existing_files() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let mut event = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.snapshot",
        );
        event = event.with_snapshot().with_subject_version(Some(7));

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let version: i64 = sqlx::query_scalar(
            "SELECT content_version FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(version, 7);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn snapshot_recovers_zero_movie_time() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let event = file_event(
            home,
            &file,
            "video/quicktime",
            "managed",
            "dev.stube.files.file.snapshot",
        )
        .with_snapshot();
        let events = Arc::new(EventRecorder::default());
        deliver(db, handler(true, events.clone()).as_ref(), &event).await;
        let event = event.with_subject_version(Some(7));
        let mut tx = begin(db, home).await;
        let asset: Uuid = sqlx::query_scalar(
            "UPDATE m_photos.assets SET state = 'ready', taken_source = 'container', \
             taken_at = '1904-01-01 00:00:00+00', taken_local = '1904-01-01' \
             WHERE file_id = $1 RETURNING id",
        )
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.asset_overrides \
            (household_id, asset_id, taken_local, updated_by) VALUES ($1,$2,'1980-01-01',$3)",
        )
        .bind(home)
        .bind(asset)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let jobs = Arc::new(JobsRecorder::default());
        let ctx = Arc::new(OnceLock::from(test_context(true, events, jobs.clone())));
        let recovery = super::extraction_recovery_subscriber(ctx).handler;
        deliver(db, recovery.as_ref(), &event).await;
        assert!(jobs.0.lock().unwrap().is_empty());

        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.asset_overrides SET taken_local = NULL WHERE asset_id = $1")
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        deliver(db, recovery.as_ref(), &event).await;
        assert_eq!(jobs.0.lock().unwrap().len(), 1);
        let mut tx = begin(db, home).await;
        let state: String = sqlx::query_scalar("SELECT state FROM m_photos.assets WHERE id = $1")
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(state, "pending");
    }

    #[tokio::test]
    async fn redelivery_is_idempotent() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let recorder = Arc::new(EventRecorder::default());
        let handler = handler(true, recorder.clone());
        let event = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;
        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(count, 1);
        tx.commit().await.unwrap();
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn non_media_ignored() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let recorder = Arc::new(EventRecorder::default());
        let handler = handler(true, recorder.clone());
        let event = file_event(
            home,
            &file,
            "application/pdf",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_photos.assets WHERE household_id = $1")
                .bind(home)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(count, 0);
        tx.commit().await.unwrap();
        assert!(recorder.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn external_file_indexed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let event = file_event(
            home,
            &file,
            "image/jpeg",
            "external",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let row: (String, Option<Vec<u8>>) = sqlx::query_as(
            "SELECT origin, content_blake3 FROM m_photos.assets \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(row.0, "external");
        assert_eq!(row.1, None);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn disabled_module_creates_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let recorder = Arc::new(EventRecorder::default());
        let handler = handler(false, recorder.clone());
        let event = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM m_photos.assets WHERE household_id = $1")
                .bind(home)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(count, 0);
        tx.commit().await.unwrap();
        assert!(recorder.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn no_owner_tuple_written() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let event = file_event(
            home,
            &file,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &event).await;

        let mut tx = begin(db, home).await;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM core.authz_tuples WHERE household_id = $1 \
             AND object_type = 'photos/asset' AND relation = 'owner'",
        )
        .bind(home)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(count, 0);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn sidecar_pairs_when_image_is_already_indexed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let image = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let image_event = file_event(
            home,
            &image,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );

        deliver(db, handler.as_ref(), &image_event).await;
        deliver(db, handler.as_ref(), &sidecar_event(home, &sidecar)).await;

        let mut tx = begin(db, home).await;
        let paired: Option<Uuid> = sqlx::query_scalar(
            "SELECT asset_id FROM m_photos.sidecar_files \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(sidecar.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(paired.is_some());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn sidecar_pairs_when_image_arrives_later() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let image = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));

        let mut sidecar_event = sidecar_event(home, &sidecar);
        sidecar_event.data["name"] = json!("IMG_0001.jpg.xmp");
        sidecar_event.data["path"] = json!("Camera/IMG_0001.jpg.xmp");
        deliver(db, handler.as_ref(), &sidecar_event).await;
        let image_event = file_event(
            home,
            &image,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );
        deliver(db, handler.as_ref(), &image_event).await;

        let mut tx = begin(db, home).await;
        let paired: Option<Uuid> = sqlx::query_scalar(
            "SELECT asset_id FROM m_photos.sidecar_files \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(sidecar.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(paired.is_some());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn sidecar_does_not_pair_across_image_extensions() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let image = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let mut image_event = file_event(
            home,
            &image,
            "image/png",
            "managed",
            "dev.stube.files.file.created",
        );
        image_event.data["name"] = json!("IMG_1.PNG");
        image_event.data["path"] = json!("Camera/IMG_1.PNG");
        deliver(db, handler.as_ref(), &image_event).await;

        let mut sidecar_event = sidecar_event(home, &sidecar);
        sidecar_event.data["name"] = json!("IMG_1.JPG.xmp");
        sidecar_event.data["path"] = json!("Camera/IMG_1.JPG.xmp");
        deliver(db, handler.as_ref(), &sidecar_event).await;

        let mut tx = begin(db, home).await;
        let paired: Option<Uuid> = sqlx::query_scalar(
            "SELECT asset_id FROM m_photos.sidecar_files \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(sidecar.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(paired.is_none());
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn full_filename_sidecar_prefers_jpeg_over_same_stem_png_in_any_arrival_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));

        for (folder, sidecar_first) in [("SidecarFirst", true), ("ImagesFirst", false)] {
            let jpeg = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
            let png = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
            let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
            let mut jpeg_event = file_event(
                home,
                &jpeg,
                "image/jpeg",
                "managed",
                "dev.stube.files.file.created",
            );
            jpeg_event.data["name"] = json!("IMG_1.JPG");
            jpeg_event.data["path"] = json!(format!("{folder}/IMG_1.JPG"));
            let mut png_event = file_event(
                home,
                &png,
                "image/png",
                "managed",
                "dev.stube.files.file.created",
            );
            png_event.data["name"] = json!("IMG_1.JPG.PNG");
            png_event.data["path"] = json!(format!("{folder}/IMG_1.JPG.PNG"));
            let mut sidecar_event = sidecar_event(home, &sidecar);
            sidecar_event.data["name"] = json!("IMG_1.JPG.xmp");
            sidecar_event.data["path"] = json!(format!("{folder}/IMG_1.JPG.xmp"));

            if sidecar_first {
                deliver(db, handler.as_ref(), &sidecar_event).await;
                deliver(db, handler.as_ref(), &jpeg_event).await;
                deliver(db, handler.as_ref(), &png_event).await;
            } else {
                deliver(db, handler.as_ref(), &png_event).await;
                deliver(db, handler.as_ref(), &jpeg_event).await;
                deliver(db, handler.as_ref(), &sidecar_event).await;
            }

            let mut tx = begin(db, home).await;
            let paired: Option<Uuid> = sqlx::query_scalar(
                "SELECT asset_id FROM m_photos.sidecar_files \
                 WHERE household_id = $1 AND file_id = $2",
            )
            .bind(home)
            .bind(sidecar.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            let expected: Uuid = sqlx::query_scalar(
                "SELECT id FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
            )
            .bind(home)
            .bind(jpeg.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            assert_eq!(paired, Some(expected), "folder {folder}");
            tx.commit().await.unwrap();
        }
    }

    async fn asset_of_file(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
    ) -> Uuid {
        let mut tx = begin(db, home).await;
        let asset = sqlx::query_scalar(
            "SELECT id FROM m_photos.assets WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        asset
    }

    fn extract_jobs_since(jobs: &JobsRecorder, from: usize) -> Vec<Uuid> {
        jobs.0.lock().unwrap()[from..]
            .iter()
            .filter(|request| request.kind == "photos.extract")
            .map(|request| {
                let payload: serde_json::Value = serde_json::from_str(&request.payload).unwrap();
                serde_json::from_value(payload["asset"].clone()).unwrap()
            })
            .collect()
    }

    #[tokio::test]
    async fn displaced_png_reextracts_without_the_sidecar_metadata() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        let jpeg = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let png = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let mut sidecar_event = sidecar_event(home, &sidecar);
        sidecar_event.data["name"] = json!("IMG_1.JPG.xmp");
        sidecar_event.data["path"] = json!("Displaced/IMG_1.JPG.xmp");
        deliver(db, handler.as_ref(), &sidecar_event).await;

        let mut png_event = file_event(
            home,
            &png,
            "image/png",
            "managed",
            "dev.stube.files.file.created",
        );
        png_event.data["name"] = json!("IMG_1.JPG.PNG");
        png_event.data["path"] = json!("Displaced/IMG_1.JPG.PNG");
        deliver(db, handler.as_ref(), &png_event).await;
        let png_asset = asset_of_file(db, home, &png).await;

        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some("belongs to exact JPEG".to_owned());
        let png_bytes = crate::extract::tests::test_png_bytes();
        let initial = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            png_asset,
            png_bytes.clone(),
            "image/png",
            vec![(sidecar.uuid(), stube_xmp::render(&metadata).into_bytes())],
        )
        .await;
        assert!(
            matches!(initial, stube_sdk::jobs::JobOutcome::Done),
            "{initial:?}"
        );

        let mut jpeg_event = file_event(
            home,
            &jpeg,
            "image/jpeg",
            "managed",
            "dev.stube.files.file.created",
        );
        jpeg_event.data["name"] = json!("IMG_1.JPG");
        jpeg_event.data["path"] = json!("Displaced/IMG_1.JPG");
        let enqueued_before = jobs.0.lock().unwrap().len();
        deliver(db, handler.as_ref(), &jpeg_event).await;
        let jpeg_asset = asset_of_file(db, home, &jpeg).await;
        let mut extracted = extract_jobs_since(&jobs, enqueued_before);
        extracted.sort();
        let mut expected = vec![png_asset, jpeg_asset];
        expected.sort();
        assert_eq!(extracted, expected);

        let displaced = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            png_asset,
            png_bytes,
            "image/png",
            vec![],
        )
        .await;
        assert!(
            matches!(displaced, stube_sdk::jobs::JobOutcome::Done),
            "{displaced:?}"
        );
        let mut tx = begin(db, home).await;
        let description: Option<String> = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(png_asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let paired_asset: Option<Uuid> = sqlx::query_scalar(
            "SELECT asset_id FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(sidecar.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description, None);
        assert_eq!(paired_asset, Some(jpeg_asset));
    }

    #[tokio::test]
    async fn video_sidecar_stays_unpaired_in_any_arrival_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));

        for (folder, sidecar_first) in [("SidecarFirst", true), ("VideoFirst", false)] {
            let video = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
            let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
            let mut video_event = file_event(
                home,
                &video,
                "video/mp4",
                "managed",
                "dev.stube.files.file.created",
            );
            video_event.data["name"] = json!("clip.mp4");
            video_event.data["path"] = json!(format!("{folder}/clip.mp4"));
            let mut sidecar_event = sidecar_event(home, &sidecar);
            sidecar_event.data["name"] = json!("clip.mp4.xmp");
            sidecar_event.data["path"] = json!(format!("{folder}/clip.mp4.xmp"));

            if sidecar_first {
                deliver(db, handler.as_ref(), &sidecar_event).await;
                deliver(db, handler.as_ref(), &video_event).await;
            } else {
                deliver(db, handler.as_ref(), &video_event).await;
                deliver(db, handler.as_ref(), &sidecar_event).await;
            }

            let mut tx = begin(db, home).await;
            let paired: Option<Uuid> = sqlx::query_scalar(
                "SELECT asset_id FROM m_photos.sidecar_files \
                 WHERE household_id = $1 AND file_id = $2",
            )
            .bind(home)
            .bind(sidecar.uuid())
            .fetch_one(tx.conn())
            .await
            .unwrap();
            assert!(paired.is_none(), "folder {folder}");
            tx.commit().await.unwrap();
        }
    }

    #[test]
    fn snapshot_backfill_is_separate_from_live_file_events() {
        let context = Arc::new(OnceLock::new());
        let subscriber = file_subscriber(Arc::clone(&context));
        let live_subscriber = super::live_file_subscriber(context);

        assert_eq!(subscriber.name, "photos.files");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
        assert_eq!(live_subscriber.name, "photos.files.live");
        assert!(!live_subscriber.backfill);
        assert_eq!(
            live_subscriber.patterns,
            [
                "dev.stube.files.file.created",
                FILE_UPDATED,
                FILE_MOVED,
                FILE_TRASHED,
                FILE_RESTORED,
                FILE_DELETED,
                FOLDER_UPDATED,
                FOLDER_MOVED,
                FOLDER_TRASHED,
                FOLDER_RESTORED,
                FOLDER_DELETED,
            ]
        );
    }
}
