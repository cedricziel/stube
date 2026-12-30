//! Files snapshot and event ingestion for Music's derived library.

use serde::Deserialize;
use std::sync::Arc;
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobOutcome};
use stube_sdk::scope::{HouseholdTx, TxScope};
use stube_sdk::{BoxFuture, Contributions, GlobalId, ModuleCtx};
use uuid::Uuid;

use crate::index::IndexPayload;

const FILE_EVENT_TYPES: &[&str] = &[
    "dev.stube.files.file.created",
    "dev.stube.files.file.updated",
    "dev.stube.files.file.moved",
    "dev.stube.files.file.trashed",
    "dev.stube.files.file.restored",
    "dev.stube.files.file.deleted",
    "dev.stube.files.file.snapshot",
];
const FOLDER_EVENT_TYPES: &[&str] = &[
    "dev.stube.files.folder.moved",
    "dev.stube.files.folder.updated",
];
const FILES_MODULE_ID: &str = "files";

#[derive(Debug, Clone, Copy)]
struct FileEvent<'a> {
    event: &'a EventEnvelope,
    data: &'a FileData,
    file_id: Uuid,
    folder_id: Uuid,
    version: i64,
}

impl FileEvent<'_> {
    /// Files says again where a file is, after folder changes a subscriber could not follow.
    /// Its version is the one it had.
    fn repeats_place(&self) -> bool {
        self.event.type_ == "dev.stube.files.file.moved"
            && self.data.old_path.is_none()
            && self.data.changed.is_empty()
    }

    fn folder_path(&self) -> &str {
        (self.data.path.rsplit_once('/')).map_or("", |(folder, _)| folder)
    }
}

/// Adds the household subscriber that seeds Music's derived file rows and index jobs.
pub fn contribute(contributions: &mut Contributions) {
    // Backfill emits synthetic snapshot events; the second subscriber receives live Files events.
    contributions.add(
        EventSubscriber::new(
            "music.files",
            ["dev.stube.files.file.snapshot"],
            Arc::new(FilesHandler),
        )
        .backfill(),
    );
    // Files and folders share one lane, so a rename cannot overtake the upload before it.
    // `folder.deleted` is left out: every file below a deleted folder has its own event.
    contributions.add(EventSubscriber::new(
        "music.files-live",
        std::iter::once("dev.stube.files.file.*").chain(FOLDER_EVENT_TYPES.iter().copied()),
        Arc::new(FilesHandler),
    ));
}

#[derive(Debug)]
struct FilesHandler;

impl EventHandler for FilesHandler {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = crate::index::module_context() else {
                return Err(code("not-ready"));
            };
            handle_delivery(ctx, tx, event).await
        })
    }
}

pub(crate) async fn handle_delivery(
    ctx: &ModuleCtx,
    delivery: &mut DeliveryTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let scope = delivery
        .household_scope()
        .cloned()
        .ok_or_else(|| code("not-household"))?;
    let tx = delivery
        .household_tx()
        .ok_or_else(|| code("not-household"))?;
    if FOLDER_EVENT_TYPES.contains(&event.type_.as_str()) {
        handle_folder(ctx, tx, &scope, event).await
    } else {
        handle(ctx, tx, &scope, event).await
    }
}

const AUDIO_MIME_TYPES: &[&str] = &[
    "audio/mpeg",
    "audio/flac",
    "audio/x-flac",
    "audio/ogg",
    "audio/opus",
    "audio/vorbis",
    "application/ogg",
    "audio/mp4",
    "audio/x-m4a",
    "audio/aac",
    "audio/wav",
    "audio/x-wav",
    "audio/aiff",
    "audio/x-aiff",
    "audio/x-ape",
    "audio/wavpack",
    "audio/x-wavpack",
    "audio/x-ms-wma",
];

#[derive(Debug, Deserialize)]
struct FileData {
    id: String,
    space: Uuid,
    parent: Option<String>,
    path: String,
    name: String,
    media_type: Option<String>,
    size: i64,
    live: bool,
    #[serde(default)]
    content_version: Option<i64>,
    #[serde(default)]
    blake3: Option<String>,
    #[serde(default)]
    changed: Vec<String>,
    #[serde(default)]
    old_path: Option<String>,
    /// Who wrote the content: an account or an upload link. Absent where Files does not know.
    #[serde(default)]
    written_by: Option<GlobalId>,
    /// `managed`, or `external` for a file in a mounted folder.
    #[serde(default)]
    origin: Option<String>,
}

impl FileData {
    fn mounted(&self) -> bool {
        self.origin.as_deref() == Some("external")
    }

    /// The upload link the content came through; none also where the writer is unknown.
    fn link(&self) -> Option<Uuid> {
        self.written_by
            .as_ref()
            .filter(|writer| writer.type_name() == "link")
            .map(GlobalId::uuid)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FolderImage {
    role: &'static str,
    priority: i16,
}

/// Applies a Files file event in the delivery transaction.
///
/// The host advances the event cursor only when this transaction commits. The same
/// transaction contains the Music row, its source tuple and the index enqueue.
async fn handle(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    if scope.household() != event.household
        || event.subject.module() != FILES_MODULE_ID
        || !FILE_EVENT_TYPES.contains(&event.type_.as_str())
    {
        return Err(code("event-invalid"));
    }
    let data: FileData = serde_json::from_value(event.data.clone()).map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files event data is invalid");
        code("event-invalid")
    })?;
    let file: GlobalId = data.id.parse().map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files event ID is invalid");
        code("event-invalid")
    })?;
    let parent: GlobalId = data
        .parent
        .as_deref()
        .ok_or_else(|| code("event-invalid"))?
        .parse()
        .map_err(|error| {
            tracing::warn!(%error, event.id = %event.id, "Music Files parent ID is invalid");
            code("event-invalid")
        })?;
    if file != event.subject
        || file.module() != FILES_MODULE_ID
        || file.type_name() != "file"
        || parent.module() != FILES_MODULE_ID
        || parent.type_name() != "folder"
        || data.size < 0
    {
        return Err(code("event-invalid"));
    }
    let version = event.subject_version.ok_or_else(|| code("event-invalid"))?;
    if version < 1 {
        return Err(code("event-invalid"));
    }
    handle_file_event(
        ctx,
        tx,
        scope,
        FileEvent {
            event,
            data: &data,
            file_id: file.uuid(),
            folder_id: parent.uuid(),
            version,
        },
    )
    .await
}

async fn handle_file_event(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    file: FileEvent<'_>,
) -> Result<(), ErrorCode> {
    crate::artwork::lock_source_set(tx).await?;
    if file.event.type_ == "dev.stube.files.file.deleted" {
        return delete_file(ctx, tx, scope, file.file_id, file.version).await;
    }
    if matches!(
        file.event.type_.as_str(),
        "dev.stube.files.file.trashed" | "dev.stube.files.file.restored"
    ) {
        return handle_file_visibility(ctx, tx, scope, file).await;
    }
    if file.repeats_place() {
        if place_is_new(tx, &file).await? {
            follow_folder(ctx, tx, file).await?;
        }
        return Ok(());
    }
    if is_audio(file.data.media_type.as_deref()) {
        retire_folder_image(ctx, tx, file.event, file.file_id, file.version).await?;
        return upsert_audio(ctx, tx, scope, file).await;
    }
    if !retire_track_for_non_audio(ctx, tx, scope, file.file_id, file.version).await? {
        return Ok(());
    }
    if let Some(image) = folder_image(&file.data.name) {
        upsert_folder_image(
            ctx,
            tx,
            FolderImageEvent {
                event: file.event,
                data: file.data,
                file_id: file.file_id,
                folder_id: file.folder_id,
                version: file.version,
                image,
            },
        )
        .await?;
    } else {
        retire_folder_image(ctx, tx, file.event, file.file_id, file.version).await?;
        if file
            .data
            .media_type
            .as_deref()
            .is_some_and(is_image_media_type)
        {
            record_folder_image_tombstone(tx, file).await?;
        }
    }
    Ok(())
}

/// Whether Music has `file` at this version, as a track or as a folder image, in another
/// folder path. A version it does not have comes with its own event, which may bring content.
async fn place_is_new(tx: &mut HouseholdTx, file: &FileEvent<'_>) -> Result<bool, ErrorCode> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_music.tracks \
            WHERE household_id=core.current_household() AND file_id=$1 AND file_version=$2 \
              AND folder_path<>$3) \
         OR EXISTS (SELECT 1 FROM m_music.folder_images \
            WHERE household_id=core.current_household() AND file_id=$1 AND file_version=$2 \
              AND folder_path<>$3)",
    )
    .bind(file.file_id)
    .bind(file.version)
    .bind(file.folder_path())
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %file.event.id, "Music file place read failed");
        code("database-unavailable")
    })
}

/// Takes the folder path of a repeated place for everything in that folder at once, so that an
/// album stays whole and its cover stays with it. No file is read.
async fn follow_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file: FileEvent<'_>,
) -> Result<(), ErrorCode> {
    let mut moved = 0;
    for query in [
        "UPDATE m_music.tracks SET folder_path=$3, revision=revision+1 \
         WHERE household_id=core.current_household() AND space_id=$1 AND folder_id=$2 \
           AND folder_path<>$3",
        "UPDATE m_music.folder_images SET folder_path=$3 \
         WHERE household_id=core.current_household() AND space_id=$1 AND folder_id=$2 \
           AND folder_path<>$3",
    ] {
        moved += sqlx::query(query)
            .bind(file.data.space)
            .bind(file.folder_id)
            .bind(file.folder_path())
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, event.id = %file.event.id, "Music folder path update failed");
                code("database-unavailable")
            })?
            .rows_affected();
    }
    if moved > 0 {
        crate::assemble::enqueue_places(ctx, tx).await?;
    }
    Ok(())
}

async fn retire_track_for_non_audio(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    file_id: Uuid,
    version: i64,
) -> Result<bool, ErrorCode> {
    let Some((track_id, stored_version, _, track_revision)) = track_state(tx, file_id).await?
    else {
        return Ok(true);
    };
    if version <= stored_version {
        return Ok(false);
    }
    remove_track(ctx, tx, scope, track_id, track_revision).await?;
    Ok(true)
}

async fn handle_file_visibility(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    file: FileEvent<'_>,
) -> Result<(), ErrorCode> {
    let live = file.event.type_ == "dev.stube.files.file.restored";
    if file.data.live != live {
        return Err(code("event-invalid"));
    }
    if is_audio(file.data.media_type.as_deref()) {
        retire_folder_image(ctx, tx, file.event, file.file_id, file.version).await?;
        let existing = track_state(tx, file.file_id).await?;
        if existing.is_some_and(|(_, stored_version, _, _)| file.version <= stored_version) {
            return Ok(());
        }
        let was_trashed = existing.map(|(_, _, trashed, _)| trashed);
        let Some(track_id) = upsert_track(tx, file, false).await? else {
            return Ok(());
        };
        write_source(ctx, tx, scope, file.event, file.file_id, track_id).await?;
        if live {
            if file.data.mounted() {
                refresh_names(ctx, tx, file.file_id).await?;
            } else {
                enqueue_index(ctx, tx, file.file_id, false).await?;
            }
            crate::assemble::enqueue(ctx, tx).await?;
            let version = revision(tx, track_id).await?;
            crate::events::publish_track(ctx, tx, crate::events::TRACK_CREATED, track_id, version)
                .await?;
        } else if was_trashed == Some(false) {
            crate::assemble::enqueue(ctx, tx).await?;
            let version = revision(tx, track_id).await?;
            crate::events::publish_track(ctx, tx, crate::events::TRACK_TRASHED, track_id, version)
                .await?;
        }
    } else if let Some(image) = folder_image(&file.data.name) {
        upsert_folder_image(
            ctx,
            tx,
            FolderImageEvent {
                event: file.event,
                data: file.data,
                file_id: file.file_id,
                folder_id: file.folder_id,
                version: file.version,
                image,
            },
        )
        .await?;
    } else {
        retire_folder_image(ctx, tx, file.event, file.file_id, file.version).await?;
    }
    Ok(())
}

async fn upsert_audio(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    file: FileEvent<'_>,
) -> Result<(), ErrorCode> {
    let reparse = match file.event.type_.as_str() {
        "dev.stube.files.file.updated" => file.data.changed.iter().any(|field| field == "content"),
        "dev.stube.files.file.moved" => false,
        _ => true,
    };
    let existing = track_state(tx, file.file_id).await?;
    if existing.is_some_and(|(_, stored_version, _, _)| file.version <= stored_version) {
        return Ok(());
    }
    let was_existing = existing.is_some();
    let Some(track_id) = upsert_track(tx, file, reparse).await? else {
        return Ok(());
    };
    write_source(ctx, tx, scope, file.event, file.file_id, track_id).await?;
    if !file.data.mounted() {
        enqueue_index(ctx, tx, file.file_id, reparse).await?;
    } else if reparse || !was_existing {
        crate::mounted::enqueue(ctx, tx).await?;
    } else {
        refresh_names(ctx, tx, file.file_id).await?;
    }
    if !was_existing {
        let revision = revision(tx, track_id).await?;
        crate::events::publish_track(ctx, tx, crate::events::TRACK_CREATED, track_id, revision)
            .await?;
    } else if file.event.type_ == "dev.stube.files.file.updated"
        && file
            .data
            .changed
            .iter()
            .any(|field| field == "content" || field == "name")
    {
        let revision = revision(tx, track_id).await?;
        crate::events::publish_track(ctx, tx, crate::events::TRACK_UPDATED, track_id, revision)
            .await?;
    }
    Ok(())
}

async fn write_source(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    event: &EventEnvelope,
    file_id: Uuid,
    track_id: Uuid,
) -> Result<(), ErrorCode> {
    let tuple = TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("music/track", track_id),
        "source",
        SubjectRef::new("files/file", file_id),
    ));
    ctx.authz()
        .map_err(|error| {
            tracing::warn!(?error, event.id = %event.id, "Music authorization service unavailable");
            code("authorization-unavailable")
        })?
        .write_scoped(tx, scope, &[tuple], &[])
        .await
        .map_err(|error| {
            tracing::warn!(?error, event.id = %event.id, "Music source tuple write failed");
            code("authorization-write-failed")
        })?;
    Ok(())
}

/// What the index job does for a mounted song that keeps its content, without a job per song.
async fn refresh_names(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file_id: Uuid,
) -> Result<(), ErrorCode> {
    let refreshed = crate::index::refresh_names(ctx, tx, file_id).await;
    refreshed.map_err(|outcome| match outcome {
        JobOutcome::Retry { code, .. } | JobOutcome::Permanent { code } => code,
        _ => code("index-refresh-failed"),
    })
}

async fn enqueue_index(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file_id: Uuid,
    reparse: bool,
) -> Result<(), ErrorCode> {
    let payload = IndexPayload::new(file_id, reparse);
    let request = EnqueueRequest::typed::<IndexPayload>(&payload)
        .map_err(|error| {
            tracing::warn!(%error, %file_id, "Music index payload serialization failed");
            code("payload-invalid")
        })?
        .dedup_key(index_dedup_key(file_id, reparse));
    ctx.jobs()
        .map_err(|error| {
            tracing::warn!(?error, %file_id, "Music Jobs service unavailable");
            code("jobs-unavailable")
        })?
        .enqueue(tx, request)
        .await
        .map_err(|error| {
            tracing::warn!(?error, %file_id, "Music index enqueue failed");
            code("index-enqueue-failed")
        })?;
    Ok(())
}

fn index_dedup_key(file_id: Uuid, reparse: bool) -> String {
    if reparse {
        format!("index:{file_id}:reparse")
    } else {
        format!("index:{file_id}")
    }
}

type TrackState = (Uuid, i64, bool, i64);

async fn track_state(tx: &mut HouseholdTx, file_id: Uuid) -> Result<Option<TrackState>, ErrorCode> {
    sqlx::query_as::<_, TrackState>(
        "SELECT id, file_version, trashed_at IS NOT NULL, revision \
         FROM m_music.tracks WHERE household_id=core.current_household() AND file_id=$1 FOR UPDATE",
    )
    .bind(file_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %file_id, "Music lifecycle track lookup failed");
        code("database-unavailable")
    })
}

async fn revision(tx: &mut HouseholdTx, track_id: Uuid) -> Result<i64, ErrorCode> {
    sqlx::query_scalar(
        "SELECT revision FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(track_id)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %track_id, "Music track revision lookup failed");
        code("database-unavailable")
    })
}

/// Deletes what Music has of a file that Files deleted at `version`.
pub(crate) async fn delete_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    file_id: Uuid,
    version: i64,
) -> Result<(), ErrorCode> {
    if let Some((track_id, stored_version, _, track_revision)) = track_state(tx, file_id).await? {
        // Files deletes a trashed file at the version it was trashed with.
        if version < stored_version {
            return Ok(());
        }
        remove_track(ctx, tx, scope, track_id, track_revision).await?;
    }
    let removed = sqlx::query(
        "DELETE FROM m_music.folder_images WHERE household_id=core.current_household() \
         AND file_id=$1 AND file_version <= $2",
    )
    .bind(file_id)
    .bind(version)
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %file_id, "Music folder image delete failed");
        code("database-unavailable")
    })?;
    if removed.rows_affected() > 0 {
        crate::artwork::enqueue(ctx, tx).await?;
    }
    Ok(())
}

async fn remove_track(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    track_id: Uuid,
    track_revision: i64,
) -> Result<(), ErrorCode> {
    let event_data = crate::events::track_event_data(tx, track_id).await?;
    crate::assemble::remove_track_relations(ctx, tx, scope, track_id).await?;
    ctx.authz()
        .map_err(|error| {
            tracing::warn!(?error, %track_id, "Music authorization service unavailable");
            code("authorization-unavailable")
        })?
        .remove_object_scoped(tx, scope, &ObjectRef::new("music/track", track_id))
        .await
        .map_err(|error| {
            tracing::warn!(?error, %track_id, "Music track tuple removal failed");
            code("authorization-write-failed")
        })?;
    for query in [
        "DELETE FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1",
        "DELETE FROM m_music.annotations WHERE household_id=core.current_household() AND object_type='track' AND object_id=$1",
        "UPDATE m_music.plays SET track_id=NULL WHERE household_id=core.current_household() AND track_id=$1",
        "DELETE FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
    ] {
        sqlx::query(query)
            .bind(track_id)
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, %track_id, "Music track cleanup failed");
                code("database-unavailable")
            })?;
    }
    crate::assemble::enqueue(ctx, tx).await?;
    let removal = track_revision.saturating_add(1);
    crate::events::publish(
        ctx,
        tx,
        crate::events::TRACK_DELETED,
        event_data.0,
        event_data.1,
        removal,
    )
    .await?;
    crate::search::remove(ctx, tx, "track", track_id, removal).await
}

/// Hides or shows what Music has of a file, as the trash of Files would, without a new version:
/// any later event of the file still counts.
pub(crate) async fn toggle_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file_id: Uuid,
    trashed: bool,
) -> Result<(), ErrorCode> {
    let unavailable = |error: sqlx::Error| {
        tracing::warn!(%error, %file_id, "Music file visibility write failed");
        code("database-unavailable")
    };
    let track: Option<(Uuid, i64)> = sqlx::query_as(
        "UPDATE m_music.tracks SET trashed_at = CASE WHEN $2 THEN now() END, \
           revision = revision + 1, updated_at = now() \
         WHERE household_id = core.current_household() AND file_id = $1 \
           AND (trashed_at IS NOT NULL) <> $2 RETURNING id, revision",
    )
    .bind(file_id)
    .bind(trashed)
    .fetch_optional(tx.conn())
    .await
    .map_err(unavailable)?;
    if let Some((track_id, revision)) = track {
        let type_ = if trashed {
            crate::events::TRACK_TRASHED
        } else {
            enqueue_index(ctx, tx, file_id, false).await?;
            crate::events::TRACK_CREATED
        };
        crate::assemble::enqueue(ctx, tx).await?;
        crate::events::publish_track(ctx, tx, type_, track_id, revision).await?;
    }
    // The row of an image that became a track, or lost the name of a cover, stays hidden.
    let images = sqlx::query(
        "UPDATE m_music.folder_images i SET trashed_at = CASE WHEN $2 THEN now() END \
         WHERE household_id = core.current_household() AND file_id = $1 \
           AND (trashed_at IS NOT NULL) <> $2 \
           AND ($2 OR NOT EXISTS (SELECT 1 FROM m_music.tracks t \
                 WHERE t.household_id = i.household_id AND t.file_id = i.file_id))",
    )
    .bind(file_id)
    .bind(trashed)
    .execute(tx.conn())
    .await
    .map_err(unavailable)?;
    if images.rows_affected() > 0 {
        crate::artwork::enqueue(ctx, tx).await?;
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct FolderData {
    id: String,
    space: Uuid,
    path: String,
    /// Missing in events from before Files sent it.
    #[serde(default)]
    old_path: Option<String>,
    changed: Vec<String>,
}

async fn handle_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    if scope.household() != event.household
        || event.subject.module() != FILES_MODULE_ID
        || !FOLDER_EVENT_TYPES.contains(&event.type_.as_str())
    {
        return Err(code("event-invalid"));
    }
    crate::artwork::lock_source_set(tx).await?;
    let data: FolderData = serde_json::from_value(event.data.clone()).map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files folder event data is invalid");
        code("event-invalid")
    })?;
    let folder: GlobalId = data.id.parse().map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music Files folder ID is invalid");
        code("event-invalid")
    })?;
    let version = event.subject_version.ok_or_else(|| code("event-invalid"))?;
    if folder != event.subject || folder.type_name() != "folder" || version < 1 {
        return Err(code("event-invalid"));
    }
    if event.type_ == "dev.stube.files.folder.updated"
        && !data
            .changed
            .iter()
            .any(|field| field == "name" || field == "path")
    {
        return Ok(());
    }
    let Some(old_path) = &data.old_path else {
        // Failing would hold up every later event.
        tracing::warn!(event.id = %event.id, "a Files folder event names no old path");
        return Ok(());
    };
    rewrite_folder_prefix(ctx, tx, event, data.space, old_path, &data.path).await
}

async fn rewrite_folder_prefix(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
    space: Uuid,
    old_path: &str,
    new_path: &str,
) -> Result<(), ErrorCode> {
    let mut tracks_changed = false;
    for (index, query) in [
        "UPDATE m_music.tracks SET folder_path=$3 || substring(folder_path FROM length($2)+1), \
           revision=revision+1, updated_at=now() \
         WHERE household_id=core.current_household() AND space_id=$1 \
           AND (folder_path=$2 OR left(folder_path,length($2)+1)=$2 || '/')",
        "UPDATE m_music.folder_images SET folder_path=$3 || substring(folder_path FROM length($2)+1) \
         WHERE household_id=core.current_household() AND space_id=$1 \
           AND (folder_path=$2 OR left(folder_path,length($2)+1)=$2 || '/')",
    ]
    .into_iter()
    .enumerate()
    {
        let result = sqlx::query(query)
            .bind(space)
            .bind(old_path)
            .bind(new_path)
            .execute(tx.conn())
            .await
            .map_err(|error| {
                tracing::warn!(%error, event.id = %event.id, "Music folder path update failed");
                code("database-unavailable")
            })?;
        if index == 0 {
            tracks_changed = result.rows_affected() > 0;
        } else if result.rows_affected() > 0 {
            crate::artwork::enqueue(ctx, tx).await?;
        }
    }
    if tracks_changed {
        crate::assemble::enqueue(ctx, tx).await?;
    }
    Ok(())
}

async fn upsert_track(
    tx: &mut HouseholdTx,
    file: FileEvent<'_>,
    reparse: bool,
) -> Result<Option<Uuid>, ErrorCode> {
    let mime = file
        .data
        .media_type
        .as_deref()
        .ok_or_else(|| code("event-invalid"))?;
    let file_name = file.data.name.as_str();
    let title = title_from_name(file_name);
    let config = crate::config::MusicConfig::default();
    let sort_title = crate::normalise::sort_name(&title, &config.ignored_articles);
    let title_key = crate::normalise::key(&title);
    let folder_path = file
        .data
        .path
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder);
    let mounted = file.data.mounted();
    let row = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO m_music.tracks \
           (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
            folder_path, file_name, trashed_at, state, title, sort_title, title_key, link_id, \
            origin) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7, $8, $9, \
                 CASE WHEN $10 THEN NULL ELSE now() END, 'pending', $11, $12, $13, $15, $16) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           file_version = EXCLUDED.file_version, space_id = EXCLUDED.space_id, \
           folder_id = EXCLUDED.folder_id, size = EXCLUDED.size, mime = EXCLUDED.mime, \
           folder_path = EXCLUDED.folder_path, file_name = EXCLUDED.file_name, \
           trashed_at = EXCLUDED.trashed_at, link_id = EXCLUDED.link_id, \
           origin = COALESCE(EXCLUDED.origin, tracks.origin), \
           reread = tracks.reread OR $17, \
           tried_at = CASE WHEN $17 THEN NULL ELSE tracks.tried_at END, \
           read_attempts = CASE WHEN $17 THEN 0 ELSE tracks.read_attempts END, \
           state = CASE WHEN $14 THEN 'pending' ELSE tracks.state END, \
           error_code = CASE WHEN $14 THEN NULL ELSE tracks.error_code END, \
           tag_status = CASE WHEN $14 THEN 'none' ELSE tracks.tag_status END, \
           tag_metadata = CASE WHEN $14 AND tracks.link_id IS DISTINCT FROM EXCLUDED.link_id \
                               THEN '{}'::jsonb ELSE tracks.tag_metadata END, \
           title = CASE WHEN $14 OR tracks.tag_status = 'none' \
                          OR tracks.tag_metadata->>'_fallback_title' = 'true' \
                        THEN EXCLUDED.title ELSE tracks.title END, \
           sort_title = CASE WHEN $14 OR tracks.tag_status = 'none' \
                               OR tracks.tag_metadata->>'_fallback_title' = 'true' \
                             THEN EXCLUDED.sort_title ELSE tracks.sort_title END, \
           title_key = CASE WHEN $14 OR tracks.tag_status = 'none' \
                              OR tracks.tag_metadata->>'_fallback_title' = 'true' \
                            THEN EXCLUDED.title_key ELSE tracks.title_key END, \
           revision = tracks.revision + 1, updated_at = now() \
         WHERE tracks.file_version < EXCLUDED.file_version \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(file.file_id)
    .bind(file.version)
    .bind(file.data.space)
    .bind(file.folder_id)
    .bind(file.data.size)
    .bind(mime)
    .bind(folder_path)
    .bind(file_name)
    .bind(file.data.live)
    .bind(&title)
    .bind(sort_title)
    .bind(title_key)
    // A mounted song keeps its place in the library until it was read again.
    .bind(reparse && !mounted)
    .bind(file.data.link())
    .bind(file.data.origin.as_deref())
    .bind(reparse && mounted)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %file.event.id, "Music track snapshot write failed");
        code("database-unavailable")
    })?;
    Ok(row)
}

struct FolderImageEvent<'a> {
    event: &'a EventEnvelope,
    data: &'a FileData,
    file_id: Uuid,
    folder_id: Uuid,
    version: i64,
    image: FolderImage,
}

async fn upsert_folder_image(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file: FolderImageEvent<'_>,
) -> Result<(), ErrorCode> {
    let FolderImageEvent {
        event,
        data,
        file_id,
        folder_id,
        version,
        image,
    } = file;
    let folder_path = data.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let content_etag = managed_content_etag(data.content_version, data.blake3.as_deref());
    let written = sqlx::query(
        "INSERT INTO m_music.folder_images \
           (household_id, file_id, file_version, space_id, folder_id, folder_path, \
            role, priority, content_etag, size, trashed_at, link_id) \
         VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7, $8, $9, \
                 CASE WHEN $10 THEN NULL ELSE now() END, $11) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           file_version = EXCLUDED.file_version, space_id = EXCLUDED.space_id, \
           folder_id = EXCLUDED.folder_id, folder_path = EXCLUDED.folder_path, \
           role = EXCLUDED.role, priority = EXCLUDED.priority, \
           content_etag = EXCLUDED.content_etag, size = EXCLUDED.size, \
           trashed_at = EXCLUDED.trashed_at, link_id = EXCLUDED.link_id \
         WHERE folder_images.file_version < EXCLUDED.file_version",
    )
    .bind(file_id)
    .bind(version)
    .bind(data.space)
    .bind(folder_id)
    .bind(folder_path)
    .bind(image.role)
    .bind(image.priority)
    .bind(content_etag)
    .bind(data.size)
    .bind(data.live)
    .bind(data.link())
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music folder image snapshot write failed");
        code("database-unavailable")
    })?;
    if written.rows_affected() > 0 {
        crate::artwork::enqueue(ctx, tx).await?;
    }
    Ok(())
}

async fn retire_folder_image(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
    file_id: Uuid,
    version: i64,
) -> Result<(), ErrorCode> {
    let retired = sqlx::query(
        "UPDATE m_music.folder_images SET file_version=$2,trashed_at=COALESCE(trashed_at,now()) \
         WHERE household_id=core.current_household() AND file_id=$1 AND file_version<$2",
    )
    .bind(file_id)
    .bind(version)
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %event.id, "Music folder image retirement failed");
        code("database-unavailable")
    })?;
    if retired.rows_affected() > 0 {
        crate::artwork::enqueue(ctx, tx).await?;
    }
    Ok(())
}

async fn record_folder_image_tombstone(
    tx: &mut HouseholdTx,
    file: FileEvent<'_>,
) -> Result<(), ErrorCode> {
    let folder_path = file
        .data
        .path
        .rsplit_once('/')
        .map_or("", |(folder, _)| folder);
    sqlx::query(
        "INSERT INTO m_music.folder_images \
           (household_id,file_id,file_version,space_id,folder_id,folder_path,role,priority,content_etag,size,trashed_at) \
         VALUES (core.current_household(),$1,$2,$3,$4,$5,'album',0,$6,$7,now()) \
         ON CONFLICT (household_id,file_id) DO UPDATE SET \
           file_version=EXCLUDED.file_version,trashed_at=now() \
         WHERE folder_images.file_version < EXCLUDED.file_version",
    )
    .bind(file.file_id)
    .bind(file.version)
    .bind(file.data.space)
    .bind(file.folder_id)
    .bind(folder_path)
    .bind(managed_content_etag(
        file.data.content_version,
        file.data.blake3.as_deref(),
    ))
    .bind(file.data.size)
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, event.id = %file.event.id, "Music folder image version write failed");
        code("database-unavailable")
    })?;
    Ok(())
}

fn is_image_media_type(media_type: &str) -> bool {
    media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .starts_with("image/")
}

fn managed_content_etag(content_version: Option<i64>, hash: Option<&str>) -> Option<String> {
    let version = content_version.filter(|version| *version > 0)?;
    let hash = hash.filter(|hash| {
        hash.len() == 64
            && hash
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    })?;
    Some(format!("\"c{version}-{}\"", &hash[..16]))
}

fn is_audio(media_type: Option<&str>) -> bool {
    let Some(media_type) = media_type else {
        return false;
    };
    let mime = media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    AUDIO_MIME_TYPES.contains(&mime.as_str())
}

fn folder_image(name: &str) -> Option<FolderImage> {
    let (role, priority) = crate::artwork::classify_folder_image(name)?;
    Some(FolderImage { role, priority })
}

fn title_from_name(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(stem, _)| stem)
        .filter(|stem| !stem.is_empty())
        .unwrap_or(name)
        .to_owned()
}

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use stube_db::ModuleTxSource;
    use stube_sdk::GlobalId;
    use stube_sdk::HouseholdId;
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventId};
    use stube_sdk::scope::{TxScope, TxSource};
    use stube_sdk::snapshot::SnapshotSource;
    use uuid::Uuid;

    use crate::index::IndexPayload;
    use crate::music_test_common as common;

    const FILE_SNAPSHOT: &str = "dev.stube.files.file.snapshot";

    struct Fixture {
        db: stube_db::testing::TestDb,
        household: HouseholdId,
        file_id: Uuid,
        event: EventEnvelope,
        files: common::Files,
        world: common::World,
    }

    async fn fixture(name: &str, media_type: &str) -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music ingestion").await;
        let files = common::Files::default();
        let content = wav();
        let file = files.versioned(household, &content, "\"version-1\"");
        let file_id = file.uuid();
        let world = common::world(db.db(), &files);
        let space_id = Uuid::now_v7();
        let root_id = Uuid::now_v7();
        let mut files_tx = ModuleTxSource::new(db.db().clone(), stube_files::MODULE_ID)
            .unwrap()
            .begin(&TxScope::for_job(household, "files.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id) \
             VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
        )
        .bind(space_id)
        .bind(Uuid::now_v7())
        .bind(root_id)
        .execute(files_tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
             VALUES (core.current_household(), $1, 'folder', $2, 'root', 'root', 'managed')",
        )
        .bind(root_id)
        .bind(space_id)
        .execute(files_tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
             origin, blob_hash, media_type, size) \
             VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'managed', $6, $7, $8)",
        )
        .bind(file_id)
        .bind(space_id)
        .bind(root_id)
        .bind(name)
        .bind(stube_files::names::name_key(name))
        .bind(vec![7_u8; 32])
        .bind(media_type)
        .bind(i64::try_from(content.len()).unwrap())
        .execute(files_tx.conn())
        .await
        .unwrap();
        files_tx.commit().await.unwrap();

        let files_source = ModuleTxSource::new(db.db().clone(), stube_files::MODULE_ID).unwrap();
        let mut snapshot_tx = files_source
            .begin(&TxScope::for_job(household, "files.snapshot-test"))
            .await
            .unwrap();
        let page = stube_files::snapshot::FilesSnapshot
            .page(&world.music, &mut snapshot_tx, None, 10)
            .await
            .unwrap();
        snapshot_tx.commit().await.unwrap();
        let record = page
            .records
            .into_iter()
            .find(|record| record.subject.uuid() == file_id)
            .unwrap();
        assert_eq!(record.subject_version, Some(1));
        let event_id = EventId::new();
        let event = EventEnvelope::new(
            event_id,
            household,
            stube_files::MODULE_ID,
            FILE_SNAPSHOT,
            record.subject,
            record.data,
            record.time,
        )
        .with_subject_version(record.subject_version)
        .with_snapshot();
        Fixture {
            db,
            household,
            file_id,
            event,
            files,
            world,
        }
    }

    async fn fixture_with_production_jobs(name: &str, media_type: &str) -> Fixture {
        let mut fixture = fixture(name, media_type).await;
        fixture.world = common::world_with_jobs(
            fixture.db.db(),
            &fixture.files,
            common::production_music_jobs(),
        );
        fixture
    }

    fn wav() -> Vec<u8> {
        let mut bytes = Vec::with_capacity(48);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&40_u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&8_000_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&8_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&4_u32.to_le_bytes());
        bytes.extend_from_slice(&[0; 4]);
        bytes
    }

    async fn deliver(
        fixture: &Fixture,
        event: &EventEnvelope,
    ) -> Result<(), stube_sdk::jobs::ErrorCode> {
        let scope = TxScope::for_event(fixture.household, event.id.uuid().to_string());
        let tx = ModuleTxSource::new(fixture.db.db().clone(), crate::MODULE_ID)
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        let result = super::handle_delivery(&fixture.world.music, &mut delivery, event).await;
        if result.is_ok() {
            delivery.into_household().unwrap().commit().await.unwrap();
        }
        result
    }

    async fn deliver_via_subscriber(
        fixture: &Fixture,
        event: &EventEnvelope,
    ) -> Result<(), stube_sdk::jobs::ErrorCode> {
        crate::index::remember_context(&fixture.world.music);
        let scope = TxScope::for_event(fixture.household, event.id.uuid().to_string());
        let tx = ModuleTxSource::new(fixture.db.db().clone(), crate::MODULE_ID)
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let mut delivery = DeliveryTx::household(tx, scope);
        let result = super::FilesHandler.handle(&mut delivery, event).await;
        if result.is_ok() {
            delivery.into_household().unwrap().commit().await.unwrap();
        }
        result
    }

    fn file_event(
        fixture: &Fixture,
        type_: &str,
        version: i64,
        changes: serde_json::Value,
    ) -> EventEnvelope {
        let mut event = fixture.event.clone();
        event.id = EventId::new();
        event.type_ = type_.into();
        event.subject_version = Some(version);
        if let serde_json::Value::Object(changes) = changes {
            for (key, value) in changes {
                event.data[&key] = value;
            }
        }
        event
    }

    fn folder_event(
        fixture: &Fixture,
        type_: &str,
        id: Uuid,
        data: serde_json::Value,
    ) -> EventEnvelope {
        let subject = GlobalId::from_parts("files", "folder", id).unwrap();
        let mut event = EventEnvelope::new(
            EventId::new(),
            fixture.household,
            "files",
            type_,
            subject,
            data,
            fixture.event.time,
        );
        event.subject_version = Some(2);
        event
    }

    fn folder_data(
        fixture: &Fixture,
        folder_id: Uuid,
        path: &str,
        old_path: &str,
    ) -> serde_json::Value {
        serde_json::json!({
            "id": format!("stube:files:folder:{folder_id}"),
            "space": fixture.event.data["space"],
            "parent": fixture.event.data["parent"],
            "name": path.rsplit('/').next().unwrap_or(path),
            "path": path,
            "old_path": old_path,
            "old_parent": fixture.event.data["parent"],
            "changed": ["name", "path"],
        })
    }

    async fn set_track_folder_path(fixture: &Fixture, path: &str) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET folder_path=$2 WHERE household_id=core.current_household() AND file_id=$1")
            .bind(fixture.file_id).bind(path).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    async fn insert_track_at_path(
        fixture: &Fixture,
        id: Uuid,
        file_id: Uuid,
        space: Uuid,
        path: &str,
    ) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, folder_path, \
              file_name, state, title, sort_title, title_key) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 48, 'audio/flac', $5, \
                     'Rain.flac', 'indexed', 'Rain', 'Rain', 'rain')",
        )
        .bind(id)
        .bind(file_id)
        .bind(space)
        .bind(Uuid::now_v7())
        .bind(path)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn insert_folder_image(fixture: &Fixture, file_id: Uuid, space: Uuid, path: &str) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.folder_images \
             (household_id, file_id, file_version, space_id, folder_id, folder_path, role, priority, size) \
             VALUES (core.current_household(), $1, 1, $2, $3, $4, 'album', 0, 100)",
        )
        .bind(file_id)
        .bind(space)
        .bind(Uuid::now_v7())
        .bind(path)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed_track(fixture: &Fixture) -> Uuid {
        deliver(fixture, &fixture.event).await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.tracks WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    #[tokio::test]
    async fn snapshot_creates_pending_track() {
        let fixture = fixture("01 - Rain.flac", "audio/flac").await;

        deliver_via_subscriber(&fixture, &fixture.event)
            .await
            .unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let track = sqlx::query_as::<_, (String, String, i64)>(
            "SELECT title, state, file_version FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(track, ("01 - Rain".into(), "pending".into(), 1));
        let source = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
             WHERE household_id = core.current_household() AND object_type = 'music/track' \
               AND object_id = (SELECT id FROM m_music.tracks \
                 WHERE household_id = core.current_household() AND file_id = $1) \
               AND relation = 'source' AND subject_type = 'files/file' AND subject_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(source, "the track source tuple is committed with the track");
        tx.commit().await.unwrap();

        let file = GlobalId::from_parts("files", "file", fixture.file_id).unwrap();
        let scope = TxScope::for_job(fixture.household, "music.index");
        let content = fixture
            .world
            .music
            .content()
            .unwrap()
            .read(&scope, &file, stube_sdk::blobs::ByteRange::Full)
            .await
            .unwrap();
        assert_eq!(common::body(content).await, wav());

        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].payload.contains(&fixture.file_id.to_string()));

        let payload = serde_json::from_str(&jobs[0].payload).unwrap();
        let scope = TxScope::for_job(fixture.household, "music.index");
        let outcome = crate::index::run(&fixture.world.music, &scope, payload).await;
        assert!(matches!(outcome, stube_sdk::jobs::JobOutcome::Done));
        assert_eq!(fixture.world.jobs.of_kind("music.album-refresh").len(), 1);
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let state = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT state, error_code FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(state, ("indexed".into(), None));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn index_enqueue_failure_rolls_back_track_and_source_tuple() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        fixture.world.jobs.fail_next_enqueue();

        let result = deliver(&fixture, &fixture.event).await;

        assert!(matches!(result, Err(error) if error.as_str() == "index-enqueue-failed"));
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let track_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let tuple_exists = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM core.authz_tuples \
             WHERE household_id = core.current_household() AND object_type = 'music/track' \
               AND subject_type = 'files/file' AND subject_id = $1)",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(!track_exists);
        assert!(!tuple_exists);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn non_audio_file_is_ignored() {
        let fixture = fixture("notes.pdf", "application/pdf").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let tracks = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.tracks WHERE household_id = core.current_household()",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(tracks, 0);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn stale_version_is_noop() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let newer = fixture.event.clone().with_subject_version(Some(2));
        deliver(&fixture, &newer).await.unwrap();
        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let version = sqlx::query_scalar::<_, i64>(
            "SELECT file_version FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(version, 2);
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 1);
    }

    #[tokio::test]
    async fn stores_no_hash_mount_or_host_path() {
        let fixture = fixture("Rain.flac", "audio/flac").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_scalar::<_, serde_json::Value>(
            "SELECT to_jsonb(track) FROM m_music.tracks track \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let columns = row.as_object().unwrap();
        for forbidden in ["blake3", "blob_hash", "mount", "mount_id", "host_path"] {
            assert!(!columns.contains_key(forbidden), "persisted {forbidden}");
        }
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn snapshot_with_live_false_is_stored_trashed() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let mut event = fixture.event.clone();
        event.data["live"] = serde_json::Value::Bool(false);

        deliver(&fixture, &event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let trashed = sqlx::query_scalar::<_, bool>(
            "SELECT trashed_at IS NOT NULL FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert!(trashed);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_image_snapshot_is_recorded() {
        let fixture = fixture("cover.jpg", "image/jpeg").await;

        deliver(&fixture, &fixture.event).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let image = sqlx::query_as::<_, (String, i16, Option<String>)>(
            "SELECT role, priority, content_etag FROM m_music.folder_images \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            image,
            (
                "album".into(),
                0,
                Some(format!("\"c1-{}\"", &"07".repeat(32)[..16]))
            )
        );
        tx.commit().await.unwrap();
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
        assert_eq!(
            fixture
                .world
                .jobs
                .of_kind(crate::artwork::ARTWORK_JOB)
                .len(),
            1
        );
    }

    #[test]
    fn managed_content_etag_requires_a_valid_snapshot_hash() {
        let hash = "ab".repeat(32);
        assert_eq!(
            super::managed_content_etag(Some(7), Some(hash.as_str())),
            Some("\"c7-abababababababab\"".to_owned())
        );
        assert_eq!(super::managed_content_etag(Some(7), None), None);
        assert_eq!(
            super::managed_content_etag(Some(0), Some(hash.as_str())),
            None
        );
    }

    #[tokio::test]
    async fn newer_unrecognized_rename_retires_folder_image() {
        let fixture = fixture("cover.jpg", "image/jpeg").await;
        deliver(&fixture, &fixture.event).await.unwrap();
        let rename = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({"name":"scan.jpg", "path":"Music/scan.jpg", "changed":["name"]}),
        );

        deliver(&fixture, &rename).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (i64, bool)>(
            "SELECT file_version,trashed_at IS NOT NULL FROM m_music.folder_images \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(row, (2, true));
        assert_eq!(
            fixture
                .world
                .jobs
                .of_kind(crate::artwork::ARTWORK_JOB)
                .len(),
            2
        );
    }

    #[tokio::test]
    async fn backfill_tombstone_blocks_old_cover_replay_but_allows_newer_cover() {
        let fixture = fixture("cover.jpg", "image/jpeg").await;
        let snapshot = file_event(
            &fixture,
            FILE_SNAPSHOT,
            2,
            serde_json::json!({"name":"scan.jpg", "path":"Music/scan.jpg"}),
        );
        deliver(&fixture, &snapshot).await.unwrap();
        let stale_cover = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            1,
            serde_json::json!({"name":"cover.jpg", "path":"Music/cover.jpg"}),
        );
        deliver(&fixture, &stale_cover).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let stale_row = sqlx::query_as::<_, (i64, bool)>(
            "SELECT file_version,trashed_at IS NOT NULL FROM m_music.folder_images \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(stale_row, (2, true));

        let current_cover = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            3,
            serde_json::json!({"name":"cover.jpg", "path":"Music/cover.jpg"}),
        );
        deliver(&fixture, &current_cover).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let current_row = sqlx::query_as::<_, (i64, bool)>(
            "SELECT file_version,trashed_at IS NOT NULL FROM m_music.folder_images \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(current_row, (3, false));
    }

    #[tokio::test]
    async fn image_file_becoming_audio_retires_folder_image() {
        let fixture = fixture("cover.jpg", "image/jpeg").await;
        deliver(&fixture, &fixture.event).await.unwrap();
        let updated = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({
                "name":"Rain.wav",
                "path":"Music/Rain.wav",
                "media_type":"audio/wav",
                "changed":["content", "name"]
            }),
        );

        deliver(&fixture, &updated).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let trashed = sqlx::query_scalar::<_, bool>(
            "SELECT trashed_at IS NOT NULL FROM m_music.folder_images \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert!(trashed);
        assert_eq!(fixture.world.jobs.of_kind(crate::index::INDEX_JOB).len(), 1);
    }

    #[tokio::test]
    async fn audio_file_becoming_cover_retires_track_and_queues_refresh() {
        let fixture = fixture("Rain.wav", "audio/wav").await;
        let track_id = seed_track(&fixture).await;
        let cover = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({
                "name":"cover.png",
                "path":"Music/cover.png",
                "media_type":"image/png",
                "changed":["content", "name"]
            }),
        );

        deliver(&fixture, &cover).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let state = sqlx::query_as::<_, (bool, bool, i64, bool)>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1), \
             EXISTS (SELECT 1 FROM core.authz_tuples WHERE household_id=core.current_household() \
                     AND object_type='music/track' AND object_id=$1), \
             (SELECT file_version FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$2), \
             (SELECT trashed_at IS NULL FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$2)",
        )
        .bind(track_id)
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(state, (false, false, 2, true));
        assert_eq!(
            fixture
                .world
                .jobs
                .of_kind(crate::assemble::ALBUM_REFRESH_JOB)
                .len(),
            1
        );
        assert_eq!(
            fixture
                .world
                .jobs
                .of_kind(crate::artwork::ARTWORK_JOB)
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn stale_image_event_does_not_retire_newer_audio_track() {
        let fixture = fixture("Rain.wav", "audio/wav").await;
        let track_id = seed_track(&fixture).await;
        let newer_audio = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            3,
            serde_json::json!({"changed":["content"]}),
        );
        deliver(&fixture, &newer_audio).await.unwrap();
        let stale_cover = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({
                "name":"cover.png",
                "path":"Music/cover.png",
                "media_type":"image/png",
                "changed":["content", "name"]
            }),
        );

        deliver(&fixture, &stale_cover).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (i64, String)>(
            "SELECT file_version, mime FROM m_music.tracks \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let image_count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(row, (3, "audio/wav".into()));
        assert_eq!(image_count, 0);
    }

    #[tokio::test]
    async fn folder_event_is_rejected() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let mut event = fixture.event.clone();
        event.type_ = "dev.stube.files.folder.created".into();

        assert!(deliver(&fixture, &event).await.is_err());
        assert_eq!(fixture.world.jobs.of_kind("music.index").len(), 0);
    }

    #[tokio::test]
    async fn file_rename_updates_path_without_reparse() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let rename = file_event(
            &fixture,
            "dev.stube.files.file.updated",
            2,
            serde_json::json!({"name":"New Rain.flac", "path":"Live/New Rain.flac", "changed":["name"]}),
        );

        deliver(&fixture, &rename).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, String, String, String, i64)>(
            "SELECT id, file_name, folder_path, title, revision FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                id,
                "New Rain.flac".into(),
                "Live".into(),
                "New Rain".into(),
                1
            )
        );
        tx.commit().await.unwrap();
        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 2);
        assert!(
            !serde_json::from_str::<IndexPayload>(&jobs[1].payload)
                .unwrap()
                .reparse
        );
    }

    /// Each scan of a mounted folder announces every file, so none gets a job of its own.
    #[tokio::test]
    async fn a_detached_folder_leaves_no_song() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let mounted = |type_: &str, version, changed: &[&str]| {
            let data = serde_json::json!({"origin": "external", "changed": changed});
            file_event(&fixture, type_, version, data)
        };
        let state = async || {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query_as::<_, (String, bool, Option<String>)>(
                "SELECT state, reread, origin FROM m_music.tracks WHERE file_id = $1",
            )
            .bind(fixture.file_id)
            .fetch_optional(tx.conn())
            .await
            .unwrap()
        };
        let external = Some("external".to_owned());
        let runs = || {
            fixture
                .world
                .jobs
                .of_kind(crate::mounted::MOUNTED_JOB)
                .len()
        };

        let created = mounted("dev.stube.files.file.created", 2, &[]);
        deliver(&fixture, &created).await.unwrap();
        assert_eq!(state().await.unwrap().0, "pending");
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET state = 'indexed', reread = false, content_etag = 'e'",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // A changed song stays in the library until it was read again.
        let changed = mounted("dev.stube.files.file.updated", 3, &["content"]);
        deliver(&fixture, &changed).await.unwrap();
        assert_eq!(state().await, Some(("indexed".to_owned(), true, external)));
        assert_eq!(
            (runs(), fixture.world.jobs.of_kind("music.index").len()),
            (2, 0)
        );

        let gone = mounted("dev.stube.files.file.deleted", 4, &[]);
        deliver(&fixture, &gone).await.unwrap();
        assert_eq!(state().await, None);
    }

    /// A renamed or moved song keeps its content, so nothing waits in the queue of uploads.
    #[tokio::test]
    async fn a_moved_mounted_song_queues_no_job_and_refreshes_its_album() {
        let fixture = fixture("Rain.wav", "audio/wav").await;
        let mounted = |type_: &str, version, name: &str, path: &str, changed: &str| {
            let data = serde_json::json!({
                "origin": "external", "name": name, "path": path, "changed": [changed],
            });
            file_event(&fixture, type_, version, data)
        };
        let jobs = |kind: &str| fixture.world.jobs.of_kind(kind).len();
        let title = async || {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT state, title, tag_metadata->>'album' FROM m_music.tracks",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap()
        };

        let (created, moved) = ("dev.stube.files.file.created", "dev.stube.files.file.moved");
        let event = mounted(created, 2, "Rain.wav", "Media/Rain.wav", "content");
        deliver(&fixture, &event).await.unwrap();
        // Before it was read there is nothing to refresh.
        let event = mounted(moved, 3, "Rain.wav", "Demos/Rain.wav", "parent");
        deliver(&fixture, &event).await.unwrap();
        assert_eq!(jobs(crate::assemble::ALBUM_REFRESH_JOB), 0);
        let scope = TxScope::for_job(fixture.household, "music.mounted");
        crate::index::read_mounted(&fixture.world.music, &scope, fixture.file_id)
            .await
            .unwrap();
        let demos = Some("Demos".to_owned());
        assert_eq!(title().await, ("indexed".into(), "Rain".into(), demos));

        let event = mounted(moved, 4, "Hail.wav", "Live/Hail.wav", "parent");
        deliver(&fixture, &event).await.unwrap();

        let live = Some("Live".to_owned());
        assert_eq!(title().await, ("indexed".into(), "Hail".into(), live));
        assert_eq!(jobs(crate::assemble::ALBUM_REFRESH_JOB), 1);
        assert_eq!(jobs("music.index"), 0);
        assert_eq!(jobs(crate::mounted::MOUNTED_JOB), 1, "only the new song");
    }

    #[tokio::test]
    async fn an_uploaded_song_is_indexed_while_mounted_songs_wait() {
        let fixture = fixture("Rain.wav", "audio/wav").await;
        let waiting = fixture.files.offline(fixture.household).uuid();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
             folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
             origin) VALUES (core.current_household(), $1, $1, 1, $1, $1, 1, 'audio/wav', 'Media', \
             'a.wav', 'pending', 'a', 'a', 'a', 'external')",
        )
        .bind(waiting)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        deliver(&fixture, &fixture.event).await.unwrap();
        let scope = TxScope::for_job(fixture.household, "music.index");
        let payload = IndexPayload::new(fixture.file_id, true);
        let outcome = crate::index::run(&fixture.world.music, &scope, payload).await;

        assert_eq!(outcome, stube_sdk::jobs::JobOutcome::Done);
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let left: Vec<Uuid> =
            sqlx::query_scalar("SELECT file_id FROM m_music.tracks WHERE state = 'pending'")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(left, [waiting]);
    }

    #[tokio::test]
    async fn rescan_force_reparse_survives_an_ordinary_pending_index_job() {
        let fixture = fixture_with_production_jobs("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let moved = file_event(
            &fixture,
            "dev.stube.files.file.moved",
            2,
            serde_json::json!({"path":"Live/Rain.flac", "parent":fixture.event.data["parent"], "changed":["parent"]}),
        );
        deliver(&fixture, &moved).await.unwrap();
        let scope = TxScope::for_job(fixture.household, "music.rescan");

        assert_eq!(
            crate::library::run(
                &fixture.world.music,
                &scope,
                crate::library::RescanPayload::default(),
            )
            .await,
            stube_sdk::jobs::JobOutcome::Done
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let requests = sqlx::query_as::<_, (bool, String)>(
            "SELECT payload->>'reparse'='true', dedup_key FROM core.jobs \
             WHERE household_id=core.current_household() AND kind='music.index' \
               AND state IN ('scheduled','pending') ORDER BY payload->>'reparse'",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(
            requests
                .iter()
                .map(|(reparse, _)| *reparse)
                .collect::<Vec<_>>(),
            [false, true]
        );
        assert_ne!(requests[0].1, requests[1].1);
    }

    #[tokio::test]
    async fn move_keeps_track_id() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let new_space = Uuid::now_v7();
        let new_parent = Uuid::now_v7();
        let moved = file_event(
            &fixture,
            "dev.stube.files.file.moved",
            2,
            serde_json::json!({"space":new_space, "parent":format!("stube:files:folder:{new_parent}"), "path":"Albums/Rain.flac", "changed":["parent"]}),
        );

        deliver(&fixture, &moved).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, Uuid, String)>(
            "SELECT id, space_id, folder_path FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(row, (id, new_space, "Albums".into()));
        tx.commit().await.unwrap();
        let jobs = fixture.world.jobs.of_kind("music.index");
        assert_eq!(jobs.len(), 2);
        assert!(
            !serde_json::from_str::<IndexPayload>(&jobs[1].payload)
                .unwrap()
                .reparse
        );
    }

    /// Files repeats where a file is after folder changes Music could not follow. The rest of the
    /// folder goes with it, and nothing is read again.
    #[tokio::test]
    async fn a_repeated_place_moves_its_folder_without_reading_a_file() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let cover = Uuid::now_v7();
        let mut image = fixture.event.clone();
        image.id = EventId::new();
        image.subject = GlobalId::from_parts("files", "file", cover).unwrap();
        image.data["id"] = serde_json::json!(image.subject.to_string());
        image.data["name"] = "cover.jpg".into();
        image.data["media_type"] = "image/jpeg".into();
        image.data["path"] = "Trips/cover.jpg".into();
        deliver(&fixture, &image).await.unwrap();
        let change = serde_json::json!({"path":"Travel/Rain.flac", "changed":[]});
        let moved = file_event(&fixture, "dev.stube.files.file.moved", 1, change);
        let rows = async || {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query_as::<_, (Uuid, String, i64, i64, String)>(
                "SELECT t.id, t.folder_path, t.file_version, t.revision, i.folder_path \
                 FROM m_music.tracks t, m_music.folder_images i \
                 WHERE t.household_id = core.current_household() AND t.file_id = $1 \
                   AND i.household_id = t.household_id AND i.file_id = $2",
            )
            .bind(fixture.file_id)
            .bind(cover)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        };
        let count = |kind| fixture.world.jobs.of_kind(kind).len();
        let before = (count("music.index"), count("music.artwork"));

        deliver(&fixture, &moved).await.unwrap();
        let first = rows().await;
        let refreshes = fixture.world.jobs.of_kind("music.album-refresh");
        deliver(&fixture, &moved).await.unwrap();

        assert_eq!((first.0, first.1.as_str(), first.2), (id, "Travel", 1));
        assert_eq!(first.4, "Travel");
        assert_eq!(rows().await, first, "the same place again changes nothing");
        assert_eq!(count("music.album-refresh"), refreshes.len());
        assert!(
            refreshes
                .last()
                .unwrap()
                .payload
                .contains("\"places\":true")
        );
        assert_eq!((count("music.index"), count("music.artwork")), before);
    }

    /// A repeated place can carry the version of a change that is delivered after it.
    #[tokio::test]
    async fn a_repeated_place_takes_no_change_from_the_event_that_brings_it() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let change = serde_json::json!({"path":"Travel/Rain.flac", "changed":[]});
        let moved = file_event(&fixture, "dev.stube.files.file.moved", 2, change);
        let change = serde_json::json!({"path":"Travel/Rain.flac", "changed":["content"]});
        let updated = file_event(&fixture, "dev.stube.files.file.updated", 2, change);
        let read = || {
            let jobs = fixture.world.jobs.of_kind("music.index");
            let payload = |job: &stube_sdk::jobs::EnqueueRequest| {
                serde_json::from_str::<IndexPayload>(&job.payload).unwrap()
            };
            jobs.iter().filter(|job| payload(job).reparse).count()
        };
        let before = read();

        deliver(&fixture, &moved).await.unwrap();
        assert_eq!(read(), before);
        deliver(&fixture, &updated).await.unwrap();

        assert_eq!(read(), before + 1, "the new content is read");
    }

    /// Most repeated events of a folder find their file already right and look no further.
    #[tokio::test]
    async fn a_repeated_place_that_is_known_leaves_the_rest_of_the_folder() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let known = fixture.event.data["path"].clone();
        let mut other = fixture.event.clone();
        other.id = EventId::new();
        other.subject = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        other.data["id"] = serde_json::json!(other.subject.to_string());
        other.data["path"] = "Stale/Snow.flac".into();
        other.data["name"] = "Snow.flac".into();
        deliver(&fixture, &other).await.unwrap();
        let change = serde_json::json!({"path": known, "changed":[]});

        let moved = file_event(&fixture, "dev.stube.files.file.moved", 1, change);
        deliver(&fixture, &moved).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let path: String = sqlx::query_scalar(
            "SELECT folder_path FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(other.subject.uuid())
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(path, "Stale", "its own event corrects it");
    }

    #[tokio::test]
    async fn trash_hides_track_keeps_annotations_and_entries() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &trash).await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(
            published
                .iter()
                .map(|event| event.type_.as_str())
                .collect::<Vec<_>>(),
            [
                "dev.stube.music.track.created",
                "dev.stube.music.track.trashed"
            ]
        );
        assert_eq!(published[1].subject_version, Some(1));

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let state = sqlx::query_as::<_, (bool, bool, bool)>(
            "SELECT trashed_at IS NOT NULL, \
             EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1), \
             EXISTS (SELECT 1 FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1) \
             FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(state, (true, true, true));
        tx.commit().await.unwrap();
    }

    async fn insert_track_markers(fixture: &Fixture, track_id: Uuid) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let account = Uuid::now_v7();
        let playlist = Uuid::now_v7();
        sqlx::query("INSERT INTO m_music.annotations (household_id, account_id, object_type, object_id, starred_at) VALUES (core.current_household(), $1, 'track', $2, now())")
            .bind(account).bind(track_id).execute(tx.conn()).await.unwrap();
        sqlx::query("INSERT INTO m_music.playlists (household_id, id, owner_account_id, name) VALUES (core.current_household(), $1, $2, 'Saved')")
            .bind(playlist).bind(account).execute(tx.conn()).await.unwrap();
        sqlx::query("INSERT INTO m_music.playlist_entries (household_id, playlist_id, entry_id, position, track_id) VALUES (core.current_household(), $1, $2, 0, $3)")
            .bind(playlist).bind(Uuid::now_v7()).bind(track_id).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn restore_brings_back_same_id_and_stars() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );
        let restore = file_event(
            &fixture,
            "dev.stube.files.file.restored",
            3,
            serde_json::json!({"live":true}),
        );
        deliver(&fixture, &trash).await.unwrap();
        deliver(&fixture, &restore).await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(
            published
                .iter()
                .map(|event| event.type_.as_str())
                .collect::<Vec<_>>(),
            [
                "dev.stube.music.track.created",
                "dev.stube.music.track.trashed",
                "dev.stube.music.track.created"
            ]
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Uuid, bool, bool)>(
            "SELECT id, trashed_at IS NULL, EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1) \
             FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (id, true, true));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn trash_and_restore_each_refresh_the_albums() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let refreshes = || fixture.world.jobs.of_kind("music.album-refresh").len();
        let before = refreshes();
        for (version, verb) in [(2, "trashed"), (3, "restored")] {
            let live = serde_json::json!({"live": verb == "restored"});
            let type_ = format!("dev.stube.files.file.{verb}");
            deliver(&fixture, &file_event(&fixture, &type_, version, live))
                .await
                .unwrap();
            let expected = before + usize::try_from(version).unwrap() - 1;
            assert_eq!(refreshes(), expected, "{verb}");
        }
    }

    /// Until the new content is read, the old tags stand for it only when the same origin wrote
    /// both.
    #[tokio::test]
    async fn new_content_keeps_the_tags_of_the_same_origin_only() {
        let guest = format!("stube:core:link:{}", Uuid::now_v7());
        let account = || format!("stube:core:account:{}", Uuid::now_v7());
        let tags = serde_json::json!({"album": "Songs"});
        for (first, second, kept) in [
            (account(), account(), true),
            (guest.clone(), guest.clone(), true),
            (guest.clone(), account(), false),
            (account(), guest, false),
        ] {
            let fixture = fixture("Rain.flac", "audio/flac").await;
            let sent = serde_json::json!({"written_by": first});
            deliver(&fixture, &file_event(&fixture, FILE_SNAPSHOT, 1, sent))
                .await
                .unwrap();
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query("UPDATE m_music.tracks SET state='indexed', tag_metadata=$1 WHERE household_id=core.current_household()")
                .bind(&tags)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();

            let new = serde_json::json!({"written_by": second, "changed": ["content"]});
            let type_ = "dev.stube.files.file.updated";
            deliver(&fixture, &file_event(&fixture, type_, 2, new))
                .await
                .unwrap();

            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            let stored: (String, serde_json::Value) = sqlx::query_as(
                "SELECT state, tag_metadata FROM m_music.tracks WHERE household_id=core.current_household()",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let expected = if kept {
                tags.clone()
            } else {
                serde_json::json!({})
            };
            assert_eq!(stored, ("pending".to_owned(), expected), "{first} {second}");
        }
    }

    #[tokio::test]
    async fn trash_then_restore_out_of_order_converges() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        seed_track(&fixture).await;
        let trash = file_event(
            &fixture,
            "dev.stube.files.file.trashed",
            2,
            serde_json::json!({"live":false}),
        );
        let restore = file_event(
            &fixture,
            "dev.stube.files.file.restored",
            3,
            serde_json::json!({"live":true}),
        );
        deliver(&fixture, &restore).await.unwrap();
        deliver(&fixture, &trash).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (bool, i64)>(
            "SELECT trashed_at IS NULL, file_version FROM m_music.tracks WHERE household_id=core.current_household() AND file_id=$1",
        ).bind(fixture.file_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (true, 3));
        tx.commit().await.unwrap();
        let published = fixture.world.events.published();
        assert_eq!(published.len(), 2);
        assert_eq!(published[1].type_, "dev.stube.music.track.created");
        assert_eq!(published[1].subject_version, Some(1));
    }

    #[tokio::test]
    async fn delete_removes_track_entries_annotations_and_tuples() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        insert_track_markers(&fixture, id).await;
        let deleted = file_event(
            &fixture,
            "dev.stube.files.file.deleted",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &deleted).await.unwrap();
        assert_eq!(
            fixture.world.events.published()[1].type_,
            "dev.stube.music.track.deleted"
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let remaining = sqlx::query_as::<_, (bool, bool, bool, bool)>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1), \
             EXISTS (SELECT 1 FROM m_music.playlist_entries WHERE household_id=core.current_household() AND track_id=$1), \
             EXISTS (SELECT 1 FROM m_music.annotations WHERE household_id=core.current_household() AND object_id=$1), \
             EXISTS (SELECT 1 FROM core.authz_tuples WHERE household_id=core.current_household() AND object_type='music/track' AND object_id=$1)",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(remaining, (false, false, false, false));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn delete_keeps_play_meta_without_track() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let play_id = Uuid::now_v7();
        let account = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("INSERT INTO m_music.plays (household_id, id, account_id, track_id, played_at, meta) VALUES (core.current_household(), $1, $2, $3, now(), '{\"title\":\"Rain\"}')")
            .bind(play_id).bind(account).bind(id).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();
        let deleted = file_event(
            &fixture,
            "dev.stube.files.file.deleted",
            2,
            serde_json::json!({"live":false}),
        );

        deliver(&fixture, &deleted).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let row = sqlx::query_as::<_, (Option<Uuid>, serde_json::Value)>(
            "SELECT track_id, meta FROM m_music.plays WHERE household_id=core.current_household() AND id=$1",
        ).bind(play_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(row, (None, serde_json::json!({"title":"Rain"})));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_move_rewrites_prefix_in_space_only() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;
        let other_space = Uuid::now_v7();
        let other_id = Uuid::now_v7();
        let other_file = Uuid::now_v7();
        insert_track_at_path(&fixture, other_id, other_file, other_space, "Old/Child").await;
        let folder_id = Uuid::now_v7();
        let moved = folder_event(
            &fixture,
            "dev.stube.files.folder.moved",
            folder_id,
            folder_data(&fixture, folder_id, "New", "Old"),
        );

        deliver(&fixture, &moved).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let paths = sqlx::query_as::<_, (Uuid, String)>(
            "SELECT id, folder_path FROM m_music.tracks WHERE household_id=core.current_household() AND id=ANY($1) ORDER BY id",
        ).bind(vec![id, other_id]).fetch_all(tx.conn()).await.unwrap();
        assert!(paths.contains(&(id, "New/Child".into())));
        assert!(paths.contains(&(other_id, "Old/Child".into())));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn folder_rename_rewrites_prefix() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;
        let image_id = Uuid::now_v7();
        let space = Uuid::parse_str(fixture.event.data["space"].as_str().unwrap()).unwrap();
        insert_folder_image(&fixture, image_id, space, "Old/Child").await;
        let folder_id = Uuid::now_v7();
        let updated = folder_event(
            &fixture,
            "dev.stube.files.folder.updated",
            folder_id,
            folder_data(&fixture, folder_id, "Renamed", "Old"),
        );

        deliver(&fixture, &updated).await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let path = sqlx::query_scalar::<_, String>(
            "SELECT folder_path FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(path, "Renamed/Child");
        let image_path = sqlx::query_scalar::<_, String>(
            "SELECT folder_path FROM m_music.folder_images WHERE household_id=core.current_household() AND file_id=$1",
        ).bind(image_id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(image_path, "Renamed/Child");
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_folder_rename_without_its_old_path_is_passed_over() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        set_track_folder_path(&fixture, "Old/Child").await;

        for kind in ["updated", "moved"] {
            let folder_id = Uuid::now_v7();
            let mut data = folder_data(&fixture, folder_id, "New", "Old");
            data.as_object_mut().unwrap().remove("old_path");
            let kind = format!("dev.stube.files.folder.{kind}");
            let event = folder_event(&fixture, &kind, folder_id, data);
            deliver(&fixture, &event).await.unwrap();
        }

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let path = sqlx::query_scalar::<_, String>(
            "SELECT folder_path FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert_eq!(path, "Old/Child");
    }

    /// Files deletes a trashed file, or a mounted one, at the version it already announced.
    #[tokio::test]
    async fn delete_at_the_known_version_removes_the_track() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let id = seed_track(&fixture).await;
        let gone = serde_json::json!({"live":false});
        for kind in ["trashed", "deleted"] {
            let kind = format!("dev.stube.files.file.{kind}");
            let event = file_event(&fixture, &kind, 2, gone.clone());
            deliver(&fixture, &event).await.unwrap();
        }
        let events = fixture.world.events.published();
        let types: Vec<&str> = events.iter().map(|event| event.type_.as_str()).collect();
        assert_eq!(
            types,
            [
                "dev.stube.music.track.created",
                "dev.stube.music.track.trashed",
                "dev.stube.music.track.deleted"
            ]
        );

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let kept = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1)",
        ).bind(id).fetch_one(tx.conn()).await.unwrap();
        assert!(!kept);
    }

    async fn stored_link(fixture: &Fixture, table: &str) -> Option<Uuid> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let link = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT link_id FROM m_music.{table} WHERE household_id=core.current_household() AND file_id=$1"
        )))
        .bind(fixture.file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        link
    }

    /// The writer of a file stays with it until someone writes new content.
    #[tokio::test]
    async fn tracks_and_folder_images_keep_the_link_they_came_through() {
        let link = Uuid::now_v7();
        let guest = format!("stube:core:link:{link}");
        let owner = format!("stube:core:account:{}", Uuid::now_v7());
        for (name, mime, table) in [
            ("Rain.flac", "audio/flac", "tracks"),
            ("cover.jpg", "image/jpeg", "folder_images"),
        ] {
            let fixture = fixture(name, mime).await;
            let steps = [
                ("file.snapshot", &guest, json!({}), Some(link)),
                (
                    "file.updated",
                    &guest,
                    json!({"changed": ["name"]}),
                    Some(link),
                ),
                (
                    "file.moved",
                    &guest,
                    json!({"path": format!("New/{name}")}),
                    Some(link),
                ),
                ("file.trashed", &guest, json!({"live": false}), Some(link)),
                ("file.restored", &guest, json!({"live": true}), Some(link)),
                (
                    "file.updated",
                    &owner,
                    json!({"changed": ["content"]}),
                    None,
                ),
                (
                    "file.updated",
                    &guest,
                    json!({"changed": ["content"]}),
                    Some(link),
                ),
            ];
            for (version, (type_, writer, mut changes, expected)) in (1..).zip(steps) {
                changes["written_by"] = json!(writer);
                let type_ = format!("dev.stube.files.{type_}");
                let event = file_event(&fixture, &type_, version, changes);
                deliver(&fixture, &event).await.unwrap();
                assert_eq!(
                    stored_link(&fixture, table).await,
                    expected,
                    "{type_} {version}"
                );
            }

            let folder_id = Uuid::now_v7();
            let data = folder_data(&fixture, folder_id, "Newer", "New");
            let moved = folder_event(&fixture, "dev.stube.files.folder.moved", folder_id, data);
            deliver(&fixture, &moved).await.unwrap();
            assert_eq!(
                stored_link(&fixture, table).await,
                Some(link),
                "{table} folder move"
            );

            // The same version again changes nothing, whoever it names.
            let again = json!({"written_by": owner});
            let again = file_event(&fixture, FILE_SNAPSHOT, 7, again);
            deliver(&fixture, &again).await.unwrap();
            assert_eq!(
                stored_link(&fixture, table).await,
                Some(link),
                "{table} repeated"
            );
        }
    }

    #[tokio::test]
    async fn an_unknown_writer_is_no_link() {
        let fixture = fixture("Rain.flac", "audio/flac").await;
        let event = file_event(&fixture, FILE_SNAPSHOT, 1, json!({"written_by": null}));
        deliver(&fixture, &event).await.unwrap();
        assert_eq!(stored_link(&fixture, "tracks").await, None);
    }
}
