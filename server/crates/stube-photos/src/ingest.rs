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
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx, Problem};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::intelligence::{Hook, PhotoIntelligence};
use crate::sidecar;

const FILE_SUBSCRIBER: &str = "photos.files";
const LIVE_FILE_SUBSCRIBER: &str = "photos.files.live";
const EXTRACT_RECOVERY_SUBSCRIBER: &str = "photos.extract.recovery.v2";
const PAIRING_RECOVERY_SUBSCRIBER: &str = "photos.sidecar.pairing.recovery.v1";
const IDENTIFY_RECOVERY_SUBSCRIBER: &str = "photos.identify.recovery.v1";
const ETAG_RECOVERY_SUBSCRIBER: &str = "photos.etag.recovery.v1";
const HEIF_SIZE_RECOVERY_SUBSCRIBER: &str = "photos.heif.size.recovery.v1";
const HEIC_DECODE_RECOVERY_SUBSCRIBER: &str = "photos.heic.decode.recovery.v2";
const TRANSPARENT_RECOVERY_SUBSCRIBER: &str = "photos.transparent.recovery.v1";
const HOME_SPACE_SUBSCRIBER: &str = "photos.space.accounts.v1";
const SPACE_HYDRATION_SUBSCRIBER: &str = "photos.space.hydration.v1";
const SPACE_HYDRATION_RESTORE_SUBSCRIBER: &str = "photos.space.hydration.restore.v1";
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

/// Contributes the Files event subscriber and the asset creation event type.
pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
    hook: &Hook,
) {
    contributions.add(EventType::new(ASSET_CREATED));
    contributions.add(EventType::new(ASSET_UPDATED));
    contributions.add(EventType::new(ASSET_DELETED));
    contributions.add(file_subscriber(Arc::clone(&context), hook.clone()));
    contributions.add(extraction_recovery_subscriber(Arc::clone(&context)));
    contributions.add(pairing_recovery_subscriber(Arc::clone(&context)));
    contributions.add(identify_recovery_subscriber(Arc::clone(&context)));
    contributions.add(etag_recovery_subscriber(Arc::clone(&context)));
    contributions.add(heif_size_recovery_subscriber(Arc::clone(&context)));
    contributions.add(heic_decode_recovery_subscriber(Arc::clone(&context)));
    contributions.add(transparent_recovery_subscriber(Arc::clone(&context)));
    contributions.add(space_hydration_subscriber(Arc::clone(&context)));
    contributions.add(home_space_subscriber(Arc::clone(&context)));
    contributions.add(space_hydration_restore_subscriber(Arc::clone(&context)));
    contributions.add(live_file_subscriber(context, hook.clone()));
}

fn file_subscriber(context: Arc<OnceLock<ModuleCtx>>, hook: Hook) -> EventSubscriber {
    EventSubscriber::new(
        FILE_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(FilesEvents(context, hook)),
    )
    .backfill()
}

/// Without `folder.deleted`: every file below a deleted folder has its own event, by ID,
/// while a stored path may belong to another folder by then.
fn live_file_subscriber(context: Arc<OnceLock<ModuleCtx>>, hook: Hook) -> EventSubscriber {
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
        ],
        Arc::new(FilesEvents(context, hook)),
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

fn pairing_recovery_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        PAIRING_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(PairingRecovery(context)),
    )
    .backfill()
}

fn identify_recovery_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        IDENTIFY_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(IdentifyRecovery(context)),
    )
    .backfill()
}

fn etag_recovery_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        ETAG_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(EtagRecovery(context)),
    )
    .backfill()
}

fn heif_size_recovery_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        HEIF_SIZE_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(HeifSizeRecovery(context)),
    )
    .backfill()
}

pub(crate) fn heic_decode_recovery_subscriber(
    context: Arc<OnceLock<ModuleCtx>>,
) -> EventSubscriber {
    EventSubscriber::new(
        HEIC_DECODE_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(HeicDecodeRecovery(context)),
    )
    .backfill()
}

pub(crate) fn transparent_recovery_subscriber(
    context: Arc<OnceLock<ModuleCtx>>,
) -> EventSubscriber {
    EventSubscriber::new(
        TRANSPARENT_RECOVERY_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(TransparentRecovery(context)),
    )
    .backfill()
}

/// Extracts again, once, each photo that failed with `unsupported-format` and has no stored
/// size. Before the size of a HEIF image was read from its container, one without EXIF pixel
/// tags ended there although the file decodes; extraction now finds the size. The lane runs
/// once per file snapshot, and a photo it queues is pending, so a second delivery finds
/// nothing to do. A photo whose container has no readable size fails again the same way.
#[derive(Debug)]
struct HeifSizeRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for HeifSizeRecovery {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let content_version = event
                .data
                .get("content_version")
                .and_then(serde_json::Value::as_i64)
                .or(event.subject_version)
                .ok_or_else(|| error_code("invalid-event"))?;
            let revived: Option<(Uuid, i64)> = sqlx::query_as(
                "UPDATE m_photos.assets SET state = 'pending' \
                 WHERE household_id = $1 AND file_id = $2 AND content_version IN ($3, $4) \
                   AND kind = 'photo' AND state = 'failed' AND error_code = 'unsupported-format' \
                   AND (width IS NULL OR height IS NULL) AND trashed_at IS NULL \
                 RETURNING id, content_version",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(content_version)
            .bind(event.subject_version)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version)) = revived {
                crate::extract::enqueue_extract(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

/// Makes the pictures again, once, of each HEIC or HEIF photo that failed with
/// `decode-failed`. Large ones failed although the file decodes, because the decoder ran out
/// of address space. Their metadata is stored already, so only the derivation runs again.
/// The lane runs once per file snapshot and stores its place together with the job, so a
/// photo that is broken fails once more and then rests. Files may label a camera file
/// `application/octet-stream`; its name decides then, as in ingest. The first version of
/// this lane left those out.
#[derive(Debug)]
struct HeicDecodeRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for HeicDecodeRecovery {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let content_version = event
                .data
                .get("content_version")
                .and_then(serde_json::Value::as_i64)
                .or(event.subject_version)
                .ok_or_else(|| error_code("invalid-event"))?;
            let revived: Option<(Uuid, i64)> = sqlx::query_as(
                "UPDATE m_photos.assets SET state = 'pending' \
                 WHERE household_id = $1 AND file_id = $2 AND content_version IN ($3, $4) \
                   AND kind = 'photo' \
                   AND (media_type IN ('image/heic', 'image/heif') \
                     OR (media_type = 'application/octet-stream' AND file_name ~* '\\.hei[cf]$')) \
                   AND state = 'failed' AND error_code = 'decode-failed' \
                   AND trashed_at IS NULL \
                 RETURNING id, content_version",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(content_version)
            .bind(event.subject_version)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version)) = revived {
                crate::derive::enqueue_derive_again(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

/// Makes the pictures again, once, of each finished photo with transparent parts whose
/// pictures have no ground under them. The photo stays ready and keeps its old pictures until
/// the new ones are stored, so nobody sees it wait, and a photo that fails keeps them for good.
#[derive(Debug)]
struct TransparentRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for TransparentRecovery {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let photo: Option<(Uuid, i64)> = sqlx::query_as(concat!(
                "SELECT id, content_version FROM m_photos.assets \
                 WHERE household_id = $1 AND file_id = $2 AND trashed_at IS NULL AND ",
                crate::derive::lacks_ground!()
            ))
            .bind(tx.household())
            .bind(event.subject.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version)) = photo {
                crate::derive::enqueue_derive_again(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

/// Queues one `photos.identify` job for each ready video without a stored etag that the
/// identify lane (`photos.identify.recovery.v1`) skips because it cannot carry a Live Photo
/// identifier, such as an MP4. The job reads one byte for the etag and writes nothing else.
#[derive(Debug)]
struct EtagRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for EtagRecovery {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let asset: Option<(Uuid, i64, String, String, String)> = sqlx::query_as(
                "SELECT id, content_version, kind, media_type, file_name \
                 FROM m_photos.assets \
                 WHERE household_id = $1 AND file_id = $2 \
                   AND kind = 'video' AND file_etag IS NULL \
                   AND state = 'ready' AND trashed_at IS NULL",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version, kind, media_type, file_name)) = asset
                && !crate::identify::eligible(&kind, &media_type, &file_name)
            {
                crate::identify::enqueue_identify(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

fn space_hydration_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        SPACE_HYDRATION_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(SpaceHydration(context)),
    )
    .backfill()
}

/// Learns the homes of the files already there, by replaying their snapshot; later changes
/// arrive through [`FilesEvents`].
fn home_space_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        HOME_SPACE_SUBSCRIBER,
        ["dev.stube.files.file.snapshot"],
        Arc::new(HomeSpaces(context)),
    )
    .backfill()
}

#[derive(Debug)]
struct HomeSpaces(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for HomeSpaces {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            record_home(ctx, tx, event).await.map_err(|problem| {
                tracing::warn!(?problem, "Photos could not record a home space");
                error_code("photos-storage")
            })
        })
    }
}

/// Records whose home the space of a Files event is, when it is one. A home stays its
/// account's, so the first record stands.
async fn record_home(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
) -> Result<(), Problem> {
    let data = |name: &str| event.data.get(name).and_then(serde_json::Value::as_str);
    let Some(account) = data("account").and_then(|id| id.parse::<GlobalId>().ok()) else {
        return Ok(());
    };
    let Some(space) = data("space").and_then(|id| Uuid::parse_str(id).ok()) else {
        return Ok(());
    };
    crate::members::remember_home(ctx, tx, account.uuid(), space).await
}

/// Live companion to `space_hydration_subscriber`: handles `file.restored` for assets
/// trashed before the backfill ran when the original snapshot is outside the retention window.
fn space_hydration_restore_subscriber(context: Arc<OnceLock<ModuleCtx>>) -> EventSubscriber {
    EventSubscriber::new(
        SPACE_HYDRATION_RESTORE_SUBSCRIBER,
        ["dev.stube.files.file.restored"],
        Arc::new(SpaceHydration(context)),
    )
}

/// Re-pairs the sidecars that earlier releases paired by other rules, one snapshot event
/// and one household transaction per sidecar (design D3, "Sidecar ownership").
#[derive(Debug)]
struct PairingRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for PairingRecovery {
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let Some(ctx) = self.0.get() else {
                return Err(error_code("not-ready"));
            };
            if !event_is_sidecar(event)
                || !ctx
                    .household_modules()
                    .is_enabled(event.household, crate::MODULE_ID)
                    .await
                    .map_err(|_| error_code("module-state"))?
            {
                return Ok(());
            }
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let space_id: Uuid = event
                .data
                .get("space")
                .and_then(serde_json::Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| error_code("invalid-event"))?;
            let stale = sidecar::recover(tx, event.subject.uuid(), space_id)
                .await
                .map_err(|error| storage_error(&error))?;
            for asset in stale {
                mark_stale_pending(ctx, tx, asset).await?;
            }
            Ok(())
        })
    }
}

/// Queues one `photos.identify` job for each ready asset whose Live Photo identifier was
/// never read, and for each ready video without a stored etag (design D3, "Live Photos").
/// It only enqueues; the job writes.
#[derive(Debug)]
struct IdentifyRecovery(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for IdentifyRecovery {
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
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let asset: Option<(Uuid, i64, String, String, String)> = sqlx::query_as(
                "SELECT id, content_version, kind, media_type, file_name \
                 FROM m_photos.assets \
                 WHERE household_id = $1 AND file_id = $2 \
                   AND (identifier_version IS NULL OR (kind = 'video' AND file_etag IS NULL)) \
                   AND state = 'ready' AND trashed_at IS NULL",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            if let Some((asset, content_version, kind, media_type, file_name)) = asset
                && crate::identify::eligible(&kind, &media_type, &file_name)
            {
                crate::identify::enqueue_identify(ctx, tx, asset, content_version).await?;
            }
            Ok(())
        })
    }
}

/// Hydrates `space_id` on legacy photo assets that were ingested before migration 0004.
///
/// Existing installs completed `photos.files` before `space_id` was introduced, so photo rows
/// can carry `NULL` `space_id`. This subscriber replays historical snapshot events for media
/// files and sets `space_id` where it is still `NULL`, then re-pairs nearby sidecars so they
/// can now match against the newly scoped asset.
#[derive(Debug)]
struct SpaceHydration(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for SpaceHydration {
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
            if event_is_sidecar(event) {
                return Ok(());
            }
            let Some(tx) = delivery.household_tx() else {
                return Err(error_code("wrong-scope"));
            };
            let space_id: Uuid = event
                .data
                .get("space")
                .and_then(serde_json::Value::as_str)
                .and_then(|s| Uuid::parse_str(s).ok())
                .ok_or_else(|| error_code("invalid-event"))?;
            let data: FileData = serde_json::from_value(event.data.clone())
                .map_err(|_| error_code("invalid-event"))?;
            let kind = media_kind(&data.media_type, &data.name);
            if kind.is_none() {
                return Ok(());
            }
            sidecar::lock_pairing(tx)
                .await
                .map_err(|error| storage_error(&error))?;
            let (folder, stem) = split_stem(&data.path);
            let hydrated: Option<Uuid> = sqlx::query_scalar(
                "UPDATE m_photos.assets SET space_id = $3 \
                 WHERE household_id = $1 AND file_id = $2 AND space_id IS NULL \
                 RETURNING id",
            )
            .bind(tx.household())
            .bind(event.subject.uuid())
            .bind(space_id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
            let Some(asset) = hydrated else {
                return Ok(());
            };
            // Only photos can own sidecars; skip sidecar re-pairing for videos.
            let mut stale = if kind == Some("photo") {
                let moves = sidecar::assign_owners(
                    tx,
                    sidecar::Scope::Media {
                        folder,
                        file_name: &data.name,
                        stem,
                        space_id,
                    },
                )
                .await
                .map_err(|error| storage_error(&error))?;
                sidecar::touched(&moves)
            } else {
                BTreeSet::new()
            };
            stale.insert(asset);
            for id in stale {
                mark_stale_pending(ctx, tx, id).await?;
            }
            Ok(())
        })
    }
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
struct FilesEvents(Arc<OnceLock<ModuleCtx>>, Hook);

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
            record_home(ctx, tx, event).await.map_err(|problem| {
                tracing::warn!(?problem, "Photos could not record a home space");
                error_code("photos-storage")
            })?;
            if event.type_ != "dev.stube.files.file.created"
                && event.type_ != "dev.stube.files.file.snapshot"
            {
                return handle_lifecycle(ctx, self.1.as_deref(), tx, &scope, event).await;
            }
            let ingested = insert_file(tx, &event.subject, event)
                .await
                .map_err(|error| {
                    tracing::warn!(%error, "Photos could not index a Files event");
                    error_code("photos-storage")
                })?;
            let Inserted {
                asset_id,
                displaced,
            } = match ingested {
                Ingested::Asset(inserted) => inserted,
                Ingested::Sidecar(reextract) => {
                    for asset in reextract {
                        requeue_extraction(ctx, tx, asset).await?;
                    }
                    return Ok(());
                }
                Ingested::Scoped(stale) => {
                    for asset in stale {
                        mark_stale_pending(ctx, tx, asset).await?;
                    }
                    return Ok(());
                }
                Ingested::Skipped => return Ok(()),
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
        // Enqueue only assets that are already pending. Hydration or pairing recovery
        // marks trashed assets pending at detection time (SA-4), so healthy ready assets
        // are not re-transcoded merely because they were restored.
        for (asset, version, pending) in changed {
            if pending {
                crate::extract::enqueue_extract(ctx, tx, asset, version).await?;
            }
        }
    }
    Ok(())
}

/// A folder trash marks the rows it trashes with its id; the restore revives only those.
async fn toggle_folder(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let path = event
        .data
        .get("path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| error_code("invalid-event"))?;
    let space = event_space(event)?;
    let trashed = event.type_ == FOLDER_TRASHED;
    let rows: Vec<(Uuid, i64, bool, bool, bool)> = sqlx::query_as(
        "UPDATE m_photos.assets SET trashed_at = CASE WHEN $3 THEN now() ELSE NULL END, \
             trashed_by_folder = CASE WHEN $3 THEN $5 ELSE NULL END, \
             revision = revision + 1, updated_at = now() \
             WHERE household_id = $1 AND space_id = $4 \
               AND (($3 AND trashed_at IS NULL \
                     AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')) \
                 OR (NOT $3 AND trashed_by_folder = $5)) \
             RETURNING id, content_version, state = 'pending', state = 'ready', \
               (motion_of IS NOT NULL OR EXISTS ( \
                  SELECT 1 FROM m_photos.assets clip \
                  WHERE clip.household_id = $1 AND clip.motion_of = m_photos.assets.id))",
    )
    .bind(tx.household())
    .bind(path)
    .bind(trashed)
    .bind(space)
    .bind(event.subject.uuid())
    .fetch_all(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    // Trashing frees a partner only for an asset in a stored pair, so only those
    // are seeds and the cost follows the number of pairs. Restoring can create
    // pairs for any ready asset, in jobs of at most 64 seeds each; a pending one
    // is seeded by derive once it is ready.
    let seeds: Vec<Uuid> = rows
        .iter()
        .filter(|(_, _, _, ready, paired)| if trashed { *paired } else { *ready })
        .map(|(asset, ..)| *asset)
        .collect();
    if trashed {
        let leaving: Vec<Uuid> = rows.iter().map(|(asset, ..)| *asset).collect();
        hand_over(ctx, tx, &leaving).await?;
    }
    let changed = rows
        .into_iter()
        .map(|(asset, version, pending, ..)| (asset, version, pending))
        .collect();
    enqueue_restored(ctx, tx, changed, trashed).await?;
    if !seeds.is_empty() {
        crate::pairing_job::enqueue_pair(ctx, tx, &seeds).await?;
    }
    Ok(())
}

/// Hides the photo of a trashed file, or shows it again; `by_folder` limits that to a photo
/// that a folder's trash hid.
pub(crate) async fn toggle_file(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file: Uuid,
    trashed: bool,
    by_folder: bool,
) -> Result<(), ErrorCode> {
    let changed: Vec<(Uuid, i64, bool)> = sqlx::query_as(
        "UPDATE m_photos.assets SET trashed_at = CASE WHEN $3 THEN now() ELSE NULL END, \
         trashed_by_folder = NULL, revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND file_id = $2 \
           AND (($3 AND trashed_at IS NULL) OR (NOT $3 AND trashed_at IS NOT NULL)) \
           AND (NOT $4 OR trashed_by_folder IS NOT NULL) \
         RETURNING id, content_version, state = 'pending'",
    )
    .bind(tx.household())
    .bind(file)
    .bind(trashed)
    .bind(by_folder)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let seeds: Vec<Uuid> = changed.iter().map(|(asset, _, _)| *asset).collect();
    if by_folder && seeds.is_empty() {
        return Ok(());
    }
    if trashed {
        hand_over(ctx, tx, &seeds).await?;
    }
    crate::search::settle_toggled(ctx, tx, file, trashed, &seeds).await?;
    enqueue_restored(ctx, tx, changed, trashed).await?;
    if !seeds.is_empty() {
        crate::pairing_job::enqueue_pair(ctx, tx, &seeds).await?;
    }
    Ok(())
}

/// Takes the mark of a folder's trash from the photo of a file that was trashed in another
/// place: that folder only had the path Photos still stored, so its restore says nothing here.
async fn forget_folder_trash(tx: &mut HouseholdTx, event: &EventEnvelope) -> Result<(), ErrorCode> {
    if !place_changed(tx, event).await? {
        return Ok(());
    }
    sqlx::query(
        "UPDATE m_photos.assets SET trashed_by_folder = NULL \
         WHERE household_id = $1 AND file_id = $2 AND trashed_by_folder IS NOT NULL",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    Ok(())
}

async fn handle_lifecycle(
    ctx: &ModuleCtx,
    hook: Option<&dyn PhotoIntelligence>,
    tx: &mut HouseholdTx,
    scope: &stube_sdk::TxScope,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    match event.type_.as_str() {
        FILE_UPDATED => update_file(ctx, tx, event).await,
        FILE_MOVED => {
            // A file moves only while it is live, so a folder's trash hid its photo by mistake:
            // another folder had the path Photos still kept for this one.
            if event.data["live"] == true {
                toggle_file(ctx, tx, event.subject.uuid(), false, true).await?;
            }
            let repeated = event.data["changed"].as_array().is_some_and(Vec::is_empty);
            if repeated && !place_changed(tx, event).await? {
                return Ok(());
            }
            update_file(ctx, tx, event).await
        }
        FILE_TRASHED => {
            forget_folder_trash(tx, event).await?;
            toggle_file(ctx, tx, event.subject.uuid(), true, false).await
        }
        FILE_RESTORED => {
            toggle_file(ctx, tx, event.subject.uuid(), false, false).await?;
            // It may come back with another name or in another folder.
            if place_changed(tx, event).await? {
                update_file(ctx, tx, event).await?;
            }
            Ok(())
        }
        FILE_DELETED => delete_file(ctx, hook, tx, scope, &event.subject).await,
        FOLDER_UPDATED | FOLDER_MOVED => move_folder(tx, event).await,
        FOLDER_TRASHED | FOLDER_RESTORED => toggle_folder(ctx, tx, event).await,
        _ => Ok(()),
    }
}

/// Whether Photos knows the file under another name, folder or space than `event` gives it. A
/// row without a space is left to the space hydration, which also reads its photo again.
async fn place_changed(tx: &mut HouseholdTx, event: &EventEnvelope) -> Result<bool, ErrorCode> {
    let data: FileData =
        serde_json::from_value(event.data.clone()).map_err(|_| error_code("invalid-event"))?;
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ( \
             SELECT folder_path, file_name AS name, space_id FROM m_photos.assets \
              WHERE household_id = $1 AND file_id = $2 \
             UNION ALL \
             SELECT folder_path, full_name, space_id FROM m_photos.sidecar_files \
              WHERE household_id = $1 AND file_id = $2) known \
           WHERE (folder_path, name) <> ($3, $4) OR space_id <> $5)",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .bind(split_stem(&data.path).0)
    .bind(&data.name)
    .bind(data.space)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| storage_error(&error))
}

#[expect(
    clippy::too_many_lines,
    reason = "One event handler keeps the content, rename and pairing consequences of an update together."
)]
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
    let name_changed = matches!(event.type_.as_str(), FILE_MOVED | FILE_RESTORED)
        || (event.type_ == FILE_UPDATED
            && changed.is_some_and(|fields| fields.iter().any(|field| field == "name")));
    if !content_changed && !name_changed {
        return Ok(());
    }
    let (folder, stem) = split_stem(&data.path);
    if content_changed {
        // New content can change the link a file came through, and with it a sidecar's owner.
        sidecar::lock_pairing(tx)
            .await
            .map_err(|error| storage_error(&error))?;
    }
    let known_sidecar: Option<i64> = sqlx::query_scalar(
        "SELECT content_version FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let hash = data
        .blake3
        .as_deref()
        .map(BlobHash::from_str)
        .transpose()
        .map_err(|_| error_code("invalid-event"))?
        .map(|hash| hash.as_bytes().to_vec());
    if content_changed {
        // Before the row takes the new content, while its twins can still be found.
        let leaving: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM m_photos.assets WHERE household_id = $1 AND file_id = $2 \
             AND trashed_at IS NULL AND content_blake3 IS DISTINCT FROM $3",
        )
        .bind(tx.household())
        .bind(event.subject.uuid())
        .bind(&hash)
        .fetch_all(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
        hand_over(ctx, tx, &leaving).await?;
    }
    // CTE captures space_id and file_name before update to detect cross-space moves and
    // renames. $10 = data.space; the third RETURNING column is true when the file moved to a
    // new space and the fourth when its name changed.
    let updated: Option<(Uuid, i64, bool, bool)> = sqlx::query_as(
        "WITH old_space AS ( \
           SELECT space_id, file_name AS old_name FROM m_photos.assets \
            WHERE household_id = $1 AND file_id = $2 \
         ) \
         UPDATE m_photos.assets SET \
           content_version = CASE WHEN $3 THEN $4 ELSE content_version END, \
           waiting_tries = CASE WHEN $3 THEN 0 ELSE waiting_tries END, \
           content_blake3 = CASE WHEN $3 THEN $5 ELSE content_blake3 END, \
           size = CASE WHEN $3 THEN $9 ELSE size END, \
           file_etag = CASE WHEN $3 THEN NULL ELSE file_etag END, \
           link_id = CASE WHEN $3 THEN $11 ELSE link_id END, \
           state = CASE WHEN $3 OR ($6 AND old_space.space_id IS DISTINCT FROM $10::uuid) \
                        THEN 'pending' ELSE state END, \
           file_name = CASE WHEN $6 THEN $7 ELSE file_name END, \
           folder_path = CASE WHEN $6 THEN $8 ELSE folder_path END, \
           space_id = CASE WHEN $6 THEN $10::uuid ELSE m_photos.assets.space_id END, \
           revision = revision + 1, updated_at = now() \
         FROM old_space \
         WHERE m_photos.assets.household_id = $1 AND m_photos.assets.file_id = $2 \
         RETURNING m_photos.assets.id, m_photos.assets.content_version, \
                   ($6 AND old_space.space_id IS DISTINCT FROM $10::uuid), \
                   m_photos.assets.file_name IS DISTINCT FROM old_space.old_name",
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
    .bind(data.space)
    .bind(data.link())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    sqlx::query(
        "UPDATE m_photos.sidecar_files SET \
         content_version = CASE WHEN $3 THEN $4 ELSE content_version END, \
         full_name = CASE WHEN $5 THEN $6 ELSE full_name END, \
         folder_path = CASE WHEN $5 THEN $7 ELSE folder_path END, \
         stem = CASE WHEN $5 THEN $8 ELSE stem END, \
         space_id = CASE WHEN $5 THEN $9::uuid ELSE space_id END, \
         by_account = CASE WHEN $3 THEN $10 ELSE by_account END, \
         link_id = CASE WHEN $3 THEN $11 ELSE link_id END \
         WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(event.subject.uuid())
    .bind(content_changed)
    .bind(data.content_version)
    .bind(name_changed)
    .bind(&data.name)
    .bind(folder)
    .bind(stem)
    .bind(data.space)
    .bind(data.by_account())
    .bind(data.link())
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    if content_changed {
        let scope = match updated {
            Some(_) => sidecar::Scope::Media {
                folder,
                file_name: &data.name,
                stem,
                space_id: data.space,
            },
            None => sidecar::Scope::Sidecar(event.subject.uuid()),
        };
        let moves = sidecar::assign_owners(tx, scope)
            .await
            .map_err(|error| storage_error(&error))?;
        let mut stale = sidecar::touched(&moves);
        if let Some((asset, content_version, ..)) = updated {
            crate::extract::enqueue_extract(ctx, tx, asset, content_version).await?;
            stale.remove(&asset);
        } else if known_sidecar.is_some_and(|version| version != data.content_version) {
            stale.extend(sidecar_owner(tx, event.subject.uuid()).await?);
        }
        for asset in stale {
            requeue_extraction(ctx, tx, asset).await?;
        }
    } else if let Some((asset, _, true, _)) = updated {
        // Cross-space move: re-extract to clear metadata imported from the former space.
        requeue_extraction(ctx, tx, asset).await?;
    }
    if let Some((asset, _, _, renamed)) = updated {
        // A rename, move or new content can end or start a pair; the plan loads the
        // stored partner itself.
        crate::pairing_job::enqueue_pair(ctx, tx, &[asset]).await?;
        if renamed {
            crate::search::sync(ctx, tx, asset).await?;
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

async fn sidecar_owner(tx: &mut HouseholdTx, file: Uuid) -> Result<Option<Uuid>, ErrorCode> {
    let owner: Option<Option<Uuid>> = sqlx::query_scalar(
        "SELECT asset_id FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(file)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    Ok(owner.flatten())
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

/// Marks an asset pending for extraction even when trashed, then enqueues an extraction
/// job only when the asset is live. Used by space hydration and pairing recovery to durably
/// record stale state on a trashed asset so that the restore path can enqueue it without
/// needing to know why re-extraction is needed.
///
/// Uses `SELECT ... FOR UPDATE` to serialize with the restore transaction: if restore and
/// this function run concurrently, the row lock prevents the read/decide/write cycle from
/// splitting across the restore commit, so one of them sees the final `trashed_at` state
/// and the other holds the lock until the first completes.
async fn mark_stale_pending(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: Uuid,
) -> Result<(), ErrorCode> {
    let current: Option<(i64, String, bool)> = sqlx::query_as(
        "SELECT content_version, state, trashed_at IS NULL FROM m_photos.assets \
         WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let Some((content_version, state, is_live)) = current else {
        return Ok(());
    };
    if state != "pending" && state != "processing" {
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
    if is_live {
        crate::extract::enqueue_extract(ctx, tx, asset, content_version).await?;
    }
    Ok(())
}

/// Folder paths are relative to a space, so two spaces of one household can share a path. Rows
/// without a space never match (fail closed): a destructive event must not widen to them.
fn event_space(event: &EventEnvelope) -> Result<Uuid, ErrorCode> {
    event
        .data
        .get("space")
        .and_then(serde_json::Value::as_str)
        .and_then(|space| Uuid::parse_str(space).ok())
        .ok_or_else(|| error_code("invalid-event"))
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
    let path = event
        .data
        .get("path")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| error_code("invalid-event"))?;
    let space = event_space(event)?;
    let Some(old) = event
        .data
        .get("old_path")
        .and_then(serde_json::Value::as_str)
    else {
        // Files sent no old path at first. Failing would hold up every later event.
        tracing::warn!(event.id = %event.id, "a Files folder event names no old path");
        return Ok(());
    };
    sqlx::query(
        "UPDATE m_photos.assets SET folder_path = $3 || substring(folder_path from length($2) + 1) \
         WHERE household_id = $1 AND space_id = $4 \
           AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')",
    )
    .bind(tx.household())
    .bind(old)
    .bind(path)
    .bind(space)
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    sqlx::query(
        "UPDATE m_photos.sidecar_files SET folder_path = $3 || substring(folder_path from length($2) + 1) \
         WHERE household_id = $1 AND space_id = $4 \
           AND (folder_path = $2 OR left(folder_path, length($2) + 1) = $2 || '/')",
    )
    .bind(tx.household())
    .bind(old)
    .bind(path)
    .bind(space)
    .execute(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    Ok(())
}

/// Deletes the photo of `file`, which Files deleted, and everything Photos keeps about it.
pub(crate) async fn delete_file(
    ctx: &ModuleCtx,
    hook: Option<&dyn PhotoIntelligence>,
    tx: &mut HouseholdTx,
    scope: &stube_sdk::TxScope,
    file: &GlobalId,
) -> Result<(), ErrorCode> {
    sidecar::lock_pairing(tx)
        .await
        .map_err(|error| storage_error(&error))?;
    // `NO KEY`: an add holding an album this hands over to may be inserting this asset.
    let asset: Option<(Uuid, i64, bool)> = sqlx::query_as(
        "SELECT id, revision, trashed_at IS NOT NULL FROM m_photos.assets \
         WHERE household_id = $1 AND file_id = $2 FOR NO KEY UPDATE",
    )
    .bind(tx.household())
    .bind(file.uuid())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    let Some((asset, revision, trashed)) = asset else {
        sqlx::query("DELETE FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2")
            .bind(tx.household())
            .bind(file.uuid())
            .execute(tx.conn())
            .await
            .map_err(|error| storage_error(&error))?;
        return Ok(());
    };
    // A trashed copy handed over when it was trashed; doing it again would undo what the
    // person has changed on the remaining copies since.
    if !trashed {
        hand_over(ctx, tx, &[asset]).await?;
    }
    sqlx::query("DELETE FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2")
        .bind(tx.household())
        .bind(file.uuid())
        .execute(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
    // The files of its sidecars stay in Files, so another photo may own them now or later.
    let orphans: Vec<Uuid> = sqlx::query_scalar(
        "SELECT file_id FROM m_photos.sidecar_files WHERE household_id = $1 AND asset_id = $2",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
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
    let mut people = Vec::new();
    if let Some(hook) = hook {
        people = hook
            .people_in(tx, asset)
            .await
            .map_err(|_| error_code("intelligence-hook"))?;
        hook.asset_deleted(tx, asset)
            .await
            .map_err(|_| error_code("intelligence-hook"))?;
    }
    let partners: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM m_photos.assets WHERE household_id = $1 AND (motion_of = $2 \
         OR id = (SELECT motion_of FROM m_photos.assets WHERE household_id = $1 AND id = $2))",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| storage_error(&error))?;
    sqlx::query("DELETE FROM m_photos.assets WHERE household_id = $1 AND id = $2")
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(|error| storage_error(&error))?;
    for sidecar in orphans {
        let moves = sidecar::assign_owners(tx, sidecar::Scope::Sidecar(sidecar))
            .await
            .map_err(|error| storage_error(&error))?;
        for owner in moves.into_iter().filter_map(|(_, owner)| owner) {
            requeue_extraction(ctx, tx, owner).await?;
        }
    }
    if !partners.is_empty() {
        // The foreign key already cleared a deleted still's clip; the survivor may pair
        // again.
        crate::search::free_clips(ctx, tx, &partners).await?;
        crate::pairing_job::enqueue_pair(ctx, tx, &partners).await?;
    }
    publish_deleted(ctx, tx, owner, file, revision).await?;
    if let Some(hook) = hook {
        hook.people_left(tx, &people)
            .await
            .map_err(|_| error_code("intelligence-hook"))?;
    }
    Ok(())
}

async fn publish_deleted(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: GlobalId,
    file: &GlobalId,
    revision: i64,
) -> Result<(), ErrorCode> {
    ctx.events()
        .map_err(|_| error_code("events-unavailable"))?
        .publish(
            tx,
            NewEvent::new(
                ASSET_DELETED,
                asset,
                serde_json::json!({"file": file}).to_string(),
            )
            .subject_version(revision + 1),
        )
        .await
        .map_err(|_| error_code("event-publish"))?;
    Ok(())
}

/// [`crate::handover::hand_over`] as a step of a Files event.
async fn hand_over(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    leaving: &[Uuid],
) -> Result<(), ErrorCode> {
    crate::handover::hand_over(ctx, tx, leaving)
        .await
        .map_err(|problem| {
            tracing::warn!(
                ?problem,
                "Photos could not hand a copy's flags and albums on"
            );
            error_code("photos-handover")
        })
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
    space: Uuid,
    /// Who wrote the content: an account or an upload link. Absent where Files does not know.
    #[serde(default)]
    written_by: Option<GlobalId>,
}

impl FileData {
    /// Whether a signed-in account wrote the content, which takes `edit`.
    fn by_account(&self) -> bool {
        self.written_by
            .as_ref()
            .is_some_and(|writer| writer.type_name() == "account")
    }

    /// The upload link the content came through; none also where the writer is unknown.
    fn link(&self) -> Option<Uuid> {
        self.written_by
            .as_ref()
            .filter(|writer| writer.type_name() == "link")
            .map(GlobalId::uuid)
    }
}

/// What one Files event changed.
enum Ingested {
    /// Nothing Photos tracks, or a media file it already knew.
    Skipped,
    /// A sidecar was stored; these assets must be extracted again.
    Sidecar(BTreeSet<Uuid>),
    /// A new asset, and the assets that lost a sidecar to it.
    Asset(Inserted),
    /// A known asset just got its `space_id`; these assets must be extracted again,
    /// the way space hydration would have.
    Scoped(BTreeSet<Uuid>),
}

struct Inserted {
    asset_id: Uuid,
    displaced: BTreeSet<Uuid>,
}

#[expect(
    clippy::too_many_lines,
    reason = "INSERT CTE, three-case conflict dispatch, and sidecar pairing are one transactional unit."
)]
async fn insert_file(
    tx: &mut HouseholdTx,
    file: &GlobalId,
    event: &EventEnvelope,
) -> Result<Ingested, sqlx::Error> {
    let mut data: FileData = serde_json::from_value(event.data.clone())
        .map_err(|error| sqlx::Error::Protocol(error.to_string()))?;
    if event.type_ == "dev.stube.files.file.snapshot"
        && let Some(version) = event.subject_version
    {
        data.content_version = version;
    }
    if is_sidecar(&data.name, &data.media_type) {
        return insert_sidecar(tx, file, &data).await.map(Ingested::Sidecar);
    }
    let Some(kind) = media_kind(&data.media_type, &data.name) else {
        return Ok(Ingested::Skipped);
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
    if kind == "photo" {
        sidecar::lock_pairing(tx).await?;
    }
    // CTE detects three cases:
    // - new row (returned id == new_id): proceed with normal asset flow.
    // - conflict, space filled (returned id != new_id, space_changed true): the asset had no
    //   space, so hydration may no longer find it; extract it again and re-pair nearby sidecars.
    // - conflict, no change (returned id != new_id, space_changed false): skip.
    let new_id = Uuid::now_v7();
    let result: Option<(Uuid, bool)> = sqlx::query_as(
        "WITH before AS ( \
           SELECT id, space_id FROM m_photos.assets WHERE household_id = $1 AND file_id = $3 \
         ), \
         upserted AS ( \
           INSERT INTO m_photos.assets AS current \
           (household_id, id, file_id, content_version, file_etag, origin, kind, media_type, \
            size, file_name, folder_path, content_blake3, state, taken_local, taken_at, \
            taken_source, space_id, link_id) \
           VALUES ($1, $2, $3, $4, NULL, $5, $6, $7, $8, $9, $10, $11, 'pending', \
                   $12, $12, 'mtime', $13, $14) \
           ON CONFLICT (household_id, file_id) DO UPDATE SET \
             space_id = CASE WHEN current.space_id IS NULL \
                             THEN EXCLUDED.space_id \
                             ELSE current.space_id END \
           RETURNING id \
         ) \
         SELECT upserted.id, \
                (before.id IS NULL OR before.space_id IS NULL) AS space_changed \
         FROM upserted LEFT JOIN before ON true",
    )
    .bind(tx.household())
    .bind(new_id)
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
    .bind(data.space)
    .bind(data.link())
    .fetch_optional(tx.conn())
    .await?;
    let Some((returned_id, space_changed)) = result else {
        return Ok(Ingested::Skipped);
    };
    if returned_id != new_id {
        if !space_changed {
            return Ok(Ingested::Skipped);
        }
        let mut stale = BTreeSet::from([returned_id]);
        if kind == "photo" {
            let moves = sidecar::assign_owners(
                tx,
                sidecar::Scope::Media {
                    folder,
                    file_name: &data.name,
                    stem,
                    space_id: data.space,
                },
            )
            .await?;
            stale.extend(sidecar::touched(&moves));
        }
        return Ok(Ingested::Scoped(stale));
    }
    let asset_id = new_id;
    let displaced = if kind == "photo" {
        let moves = sidecar::assign_owners(
            tx,
            sidecar::Scope::Media {
                folder,
                file_name: &data.name,
                stem,
                space_id: data.space,
            },
        )
        .await?;
        let mut displaced = sidecar::touched(&moves);
        displaced.remove(&asset_id);
        displaced
    } else {
        BTreeSet::new()
    };
    Ok(Ingested::Asset(Inserted {
        asset_id,
        displaced,
    }))
}

/// Stores a sidecar and returns the assets to extract again: whoever gained or lost it
/// when its owner changed, and its owner when a known sidecar arrives with a new version or
/// another kind of writer. The same sidecar in the same place returns nothing.
async fn insert_sidecar(
    tx: &mut HouseholdTx,
    file: &GlobalId,
    data: &FileData,
) -> Result<BTreeSet<Uuid>, sqlx::Error> {
    let (folder, stem) = split_stem(&data.path);
    sidecar::lock_pairing(tx).await?;
    let known: Option<(i64, bool, Option<Uuid>)> = sqlx::query_as(
        "SELECT content_version, by_account, link_id FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
    )
    .bind(tx.household())
    .bind(file.uuid())
    .fetch_optional(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO m_photos.sidecar_files \
         (household_id, file_id, content_version, folder_path, stem, full_name, \
          pairing_revision, space_id, by_account, link_id) \
         VALUES ($1, $2, $3, $4, $5, $6, 1, $7, $8, $9) \
         ON CONFLICT (household_id, file_id) DO UPDATE SET \
           content_version = EXCLUDED.content_version, folder_path = EXCLUDED.folder_path, \
           stem = EXCLUDED.stem, full_name = EXCLUDED.full_name, \
           space_id = EXCLUDED.space_id, by_account = EXCLUDED.by_account, \
           link_id = EXCLUDED.link_id",
    )
    .bind(tx.household())
    .bind(file.uuid())
    .bind(data.content_version)
    .bind(folder)
    .bind(stem)
    .bind(&data.name)
    .bind(data.space)
    .bind(data.by_account())
    .bind(data.link())
    .execute(tx.conn())
    .await?;
    let moves = sidecar::assign_owners(tx, sidecar::Scope::Sidecar(file.uuid())).await?;
    let mut reextract = sidecar::touched(&moves);
    if known.is_some_and(|known| known != (data.content_version, data.by_account(), data.link())) {
        let owner: Option<Uuid> = sqlx::query_scalar(
            "SELECT asset_id FROM m_photos.sidecar_files WHERE household_id = $1 AND file_id = $2",
        )
        .bind(tx.household())
        .bind(file.uuid())
        .fetch_one(tx.conn())
        .await?;
        reextract.extend(owner);
    }
    Ok(reextract)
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
    use std::time::Duration;

    use serde_json::json;
    use stube_sdk::GlobalId;
    use stube_sdk::authz::Authz;
    use stube_sdk::blobs::Blobs;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::events::{EventId, Events, NewEvent};
    use stube_sdk::household_modules::HouseholdModules;
    use stube_sdk::jobs::{
        EnqueueRequest, JobError, JobHandler as _, JobId, Jobs, ScheduleId, ScheduleRequest,
    };
    use stube_sdk::{
        BoxFuture, Capability, EventEnvelope, Manifest, ModuleCtx, Problem, time::OffsetDateTime,
    };
    use uuid::Uuid;

    use super::{
        FILE_DELETED, FILE_MOVED, FILE_RESTORED, FILE_TRASHED, FILE_UPDATED, FOLDER_MOVED,
        FOLDER_RESTORED, FOLDER_TRASHED, FOLDER_UPDATED, etag_recovery_subscriber, file_subscriber,
        heic_decode_recovery_subscriber, heif_size_recovery_subscriber,
        identify_recovery_subscriber, pairing_recovery_subscriber,
        space_hydration_restore_subscriber, space_hydration_subscriber,
        transparent_recovery_subscriber,
    };
    use crate::intelligence::Hook;
    use crate::test_support::{NoContent, ReferenceSet, begin, begin_event, household, migrated};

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
    pub(crate) struct TestModules(pub(crate) bool);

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

    fn test_context(enabled: bool, events: Arc<dyn Events>, jobs: Arc<JobsRecorder>) -> ModuleCtx {
        context(enabled, events, jobs, None)
    }

    /// A context that also declares `Blobs` when `blobs` is given, for handlers that
    /// release them.
    fn context(
        enabled: bool,
        events: Arc<dyn Events>,
        jobs: Arc<JobsRecorder>,
        blobs: Option<Arc<dyn Blobs>>,
    ) -> ModuleCtx {
        context_with_config(
            crate::test_support::pairing_off(),
            enabled,
            events,
            jobs,
            blobs,
        )
    }

    pub(crate) fn handler_with_search(
        enabled: bool,
        queue: Arc<crate::search::tests::Queue>,
    ) -> Arc<dyn super::EventHandler> {
        let (events, jobs) = (Arc::new(EventRecorder::default()), Arc::default());
        let ctx = context_with_search(
            crate::test_support::pairing_off(),
            enabled,
            events,
            jobs,
            None,
            queue,
            None,
        );
        handler_from_context(ctx)
    }

    pub(crate) fn handler_deleting(
        queue: Arc<crate::search::tests::Queue>,
    ) -> Arc<dyn super::EventHandler> {
        let (events, jobs) = (Arc::new(EventRecorder::default()), Arc::default());
        let blobs: Arc<dyn Blobs> = Arc::new(ReferenceSet::default());
        let config = crate::test_support::pairing_off();
        let ctx = context_with_search(config, true, events, jobs, Some(blobs), queue, None);
        handler_from_context(ctx)
    }

    /// A handler whose context also logs changes, which handing album places on needs, and
    /// that can delete.
    pub(crate) fn handler_with_albums(
        db: &stube_db::Db,
        events: Arc<EventRecorder>,
    ) -> Arc<dyn super::EventHandler> {
        let jobs = Arc::default();
        let blobs: Arc<dyn Blobs> = Arc::new(ReferenceSet::default());
        let ctx = context_with_search(
            crate::test_support::pairing_off(),
            true,
            events,
            jobs,
            Some(blobs),
            Arc::default(),
            Some(db),
        );
        handler_from_context(ctx)
    }

    fn context_with_config(
        config: serde_json::Value,
        enabled: bool,
        events: Arc<dyn Events>,
        jobs: Arc<JobsRecorder>,
        blobs: Option<Arc<dyn Blobs>>,
    ) -> ModuleCtx {
        let search = Arc::new(crate::search::tests::Queue::default());
        context_with_search(config, enabled, events, jobs, blobs, search, None)
    }

    fn context_with_search(
        config: serde_json::Value,
        enabled: bool,
        events: Arc<dyn Events>,
        jobs: Arc<JobsRecorder>,
        blobs: Option<Arc<dyn Blobs>>,
        search: Arc<crate::search::tests::Queue>,
        albums: Option<&stube_db::Db>,
    ) -> ModuleCtx {
        let capabilities: &'static [Capability] = if blobs.is_some() {
            &[
                Capability::Events,
                Capability::Authz,
                Capability::Blobs,
                Capability::Jobs,
                Capability::Search,
            ]
        } else {
            &[
                Capability::Events,
                Capability::Authz,
                Capability::Jobs,
                Capability::Search,
            ]
        };
        let mut capabilities = capabilities.to_vec();
        if albums.is_some() {
            capabilities.push(Capability::Db);
        }
        let manifest = Manifest::new("photos", "0.1.0").capabilities(capabilities.leak());
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(crate::test_support::engine()),
            "photos",
        ));
        let jobs_service: Arc<dyn Jobs> = jobs;
        let mut builder = ModuleCtxBuilder::new(&manifest, config, metrics)
            .service(Capability::Authz, authz)
            .service(Capability::Events, events)
            .service(Capability::Jobs, jobs_service)
            .search(search);
        if let Some(db) = albums {
            let source = stube_db::ModuleTxSource::new(db.clone(), "photos").unwrap();
            builder = builder
                .tx_source(Arc::new(source))
                .changes(Arc::new(crate::albums::tests::ChangesRecorder::default()));
        }
        if let Some(blobs) = blobs {
            builder = builder
                .service(Capability::Blobs, blobs)
                .content(Arc::new(NoContent));
        }
        builder
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(TestModules(enabled)))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap()
    }

    pub(crate) fn handler_from_context(ctx: ModuleCtx) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context.set(ctx).unwrap();
        file_subscriber(context, None).handler
    }

    /// The handler of live Files events as the module with `hook` contributes it.
    pub(crate) fn handler_with_hook(ctx: ModuleCtx, hook: Hook) -> Arc<dyn super::EventHandler> {
        let mut registry = stube_sdk::Registry::default();
        for capability in crate::manifest::manifest().capabilities {
            registry.provide(*capability);
        }
        let photos = crate::Photos(
            Arc::new(OnceLock::from(ctx)),
            crate::handoff::Store::default(),
            hook,
        );
        registry.register(Box::new(photos)).unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let validators = crate::test_support::unchecked_validators();
        stube_sdk::contributions::collect(&order, &validators)
            .unwrap()
            .contributions
            .get::<super::EventSubscriber>()
            .find(|(_, subscriber)| subscriber.name == super::LIVE_FILE_SUBSCRIBER)
            .map(|(_, subscriber)| Arc::clone(&subscriber.handler))
            .expect("Photos contributes its live file subscriber")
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

    /// What 2.4 asks when an owner leaves: whose home the space of a file is.
    #[tokio::test]
    async fn files_events_record_whose_home_a_space_is() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Home").await;
        let space = Uuid::now_v7();
        let account = crate::test_support::member(db, home, "member").await;
        let account = account.account_id().unwrap().uuid();
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                true,
                Arc::new(EventRecorder::default()),
                Arc::default(),
            ))
            .unwrap();
        let handler = super::home_space_subscriber(context).handler;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let mut event = file_event(
            home,
            &file,
            "text/plain",
            "managed",
            "dev.stube.files.file.snapshot",
        );
        event.data["space"] = json!(space);
        event.data["account"] = json!(format!("stube:core:account:{account}"));

        deliver(db, &*handler, &event).await;
        // A redelivery and a space that is no home add nothing.
        deliver(db, &*handler, &event).await;
        event.data["space"] = json!(Uuid::now_v7());
        event.data["account"] = serde_json::Value::Null;
        deliver(db, &*handler, &event).await;

        let mut tx = begin(db, home).await;
        let recorded: Vec<(Uuid, Uuid)> =
            sqlx::query_as("SELECT space_id, account_id FROM m_photos.home_spaces")
                .fetch_all(tx.conn())
                .await
                .unwrap();
        assert_eq!(recorded, [(space, account)]);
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
        commit(deliver_held(db, handler, event).await).await;
    }

    /// Runs `handler` on `event` and leaves the delivery transaction open.
    async fn deliver_held(
        db: &stube_db::Db,
        handler: &dyn super::EventHandler,
        event: &EventEnvelope,
    ) -> stube_sdk::DeliveryTx {
        let (tx, scope) = begin_event(db, event.household, &event.id.to_string()).await;
        let mut delivery = stube_sdk::DeliveryTx::household(tx, scope);
        handler.handle(&mut delivery, event).await.unwrap();
        delivery
    }

    /// Runs `handler` on `event` and returns the code it refuses the delivery with.
    pub(crate) async fn deliver_refused(
        db: &stube_db::Db,
        handler: &dyn super::EventHandler,
        event: &EventEnvelope,
    ) -> stube_sdk::jobs::ErrorCode {
        let (tx, scope) = begin_event(db, event.household, &event.id.to_string()).await;
        let mut delivery = stube_sdk::DeliveryTx::household(tx, scope);
        handler.handle(&mut delivery, event).await.unwrap_err()
    }

    async fn commit(delivery: stube_sdk::DeliveryTx) {
        delivery.into_household().unwrap().commit().await.unwrap();
    }

    type Delivery = tokio::task::JoinHandle<Result<(), stube_sdk::jobs::ErrorCode>>;

    /// Delivers `event` on its own connection in a task, which commits when the handler
    /// returns.
    fn spawn_deliver(
        db: &stube_db::Db,
        handler: &Arc<dyn super::EventHandler>,
        event: &EventEnvelope,
    ) -> Delivery {
        let (db, handler, event) = (db.clone(), Arc::clone(handler), event.clone());
        tokio::spawn(async move {
            let (tx, scope) = begin_event(&db, event.household, &event.id.to_string()).await;
            let mut delivery = stube_sdk::DeliveryTx::household(tx, scope);
            handler.handle(&mut delivery, &event).await?;
            commit(delivery).await;
            Ok(())
        })
    }

    /// Waits for a delivery task, so a lock cycle fails the test instead of hanging it.
    async fn finished(delivery: Delivery) {
        tokio::time::timeout(Duration::from_secs(20), delivery)
            .await
            .expect("the delivery never finished")
            .expect("the delivery task panicked")
            .expect("the handler failed");
    }

    /// Waits until a backend of this database waits for a lock whose wait event matches
    /// `wait_event` (`advisory`, `transactionid`, `tuple`; `%` matches any).
    async fn wait_for_lock_wait(db: &stube_db::Db, wait_event: &str) {
        for _ in 0..500 {
            let mut tx = db.instance_tx().await.unwrap();
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
                 AND wait_event_type = 'Lock' AND wait_event LIKE $1",
            )
            .bind(wait_event)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            if waiting > 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("no backend waited for a {wait_event} lock");
    }

    /// Events whose first `publish` parks until released, to hold a handler in the middle
    /// of its transaction.
    #[derive(Debug, Default)]
    struct GatedEvents {
        reached: tokio::sync::Notify,
        release: tokio::sync::Notify,
    }

    impl Events for GatedEvents {
        fn publish<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: NewEvent,
        ) -> BoxFuture<'a, Result<EventId, stube_sdk::events::EventError>> {
            Box::pin(async move {
                self.reached.notify_one();
                self.release.notified().await;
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
                json!({"path": "Camera", "space": Uuid::nil()}),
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
              size, file_name, folder_path, state, taken_local, taken_at, taken_source, \
              waiting_tries) \
             VALUES ($1, $2, $3, 1, 'old-etag', 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_0001.jpg', 'Camera', 'ready', now(), now(), 'file-time', 3)",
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
        let row: (String, i64, Option<String>, i64, i16) = sqlx::query_as(
            "SELECT state, content_version, file_etag, size, waiting_tries FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(row, ("pending".to_owned(), 2, None, 456, 0));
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
        assert_late_sidecar_reextracts("IMG_1.JPG.xmp").await;
    }

    #[tokio::test]
    async fn late_short_name_sidecar_reextracts_image() {
        assert_late_sidecar_reextracts("IMG_1.xmp").await;
    }

    async fn insert_pending_jpeg(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        file_id: Uuid,
    ) {
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source, space_id) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_1.JPG', 'Camera', 'pending', now(), now(), 'exif', $4)",
        )
        .bind(home)
        .bind(asset)
        .bind(file_id)
        .bind(Uuid::nil())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn assert_late_sidecar_reextracts(sidecar_name: &str) {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let sidecar = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let asset = Uuid::now_v7();
        insert_pending_jpeg(db, home, asset, file.uuid()).await;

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
        event.data["name"] = json!(sidecar_name);
        event.data["path"] = json!(format!("Camera/{sidecar_name}"));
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
    async fn a_sidecar_whose_writer_becomes_known_is_read_again() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        let [image, sidecar] =
            [(); 2].map(|()| GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap());
        let created = "dev.stube.files.file.created";
        let photo = file_event(home, &image, "image/jpeg", "managed", created);
        deliver(db, handler.as_ref(), &photo).await;
        deliver(db, handler.as_ref(), &sidecar_event(home, &sidecar)).await;

        let who = Uuid::now_v7();
        for (writer, extracted) in [("account", 1), ("account", 0), ("link", 1), ("link", 0)] {
            let before = jobs.0.lock().unwrap().len();
            let mut snapshot = sidecar_event(home, &sidecar);
            snapshot.type_ = "dev.stube.files.file.snapshot".to_owned();
            snapshot.data["written_by"] = json!(format!("stube:core:{writer}:{who}"));
            deliver(db, handler.as_ref(), &snapshot).await;
            let after = extract_jobs_since(&jobs, before).len();
            assert_eq!(after, extracted, "{writer}");
        }
    }

    fn written_by(mut event: EventEnvelope, writer: &str) -> EventEnvelope {
        event.data["written_by"] = json!(writer);
        event
    }

    /// New content for the file of `created`, as version `version`.
    fn rewritten(mut created: EventEnvelope, version: i64) -> EventEnvelope {
        created.id = EventId::new();
        created.type_ = FILE_UPDATED.to_owned();
        created.data["content_version"] = json!(version);
        created.data["changed"] = json!(["content"]);
        created
    }

    #[tokio::test]
    async fn new_content_gives_a_sidecar_to_the_photo_that_came_the_same_way() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        let [guest, owner] =
            ["link", "account"].map(|kind| format!("stube:core:{kind}:{}", Uuid::now_v7()));
        let [heic, avif, xmp] = [(); 3].map(|()| new_file());
        let mine = media_event(home, &heic, "Camera", "IMG_1.HEIC");
        let theirs = media_event(home, &avif, "Camera", "IMG_1.AVIF");
        let sidecar = xmp_event(home, &xmp, "Camera", "IMG_1.xmp");
        deliver(db, handler.as_ref(), &written_by(mine, &owner)).await;
        deliver(db, handler.as_ref(), &written_by(theirs.clone(), &guest)).await;
        deliver(db, handler.as_ref(), &written_by(sidecar.clone(), &guest)).await;
        let heic = asset_of_file(db, home, &heic).await;
        let avif = asset_of_file(db, home, &avif).await;
        assert_eq!(owner_of(db, home, &xmp).await, Some(avif), "sent");

        for (version, writer, expected) in [(2, &owner, heic), (3, &guest, avif)] {
            let before = jobs.0.lock().unwrap().len();
            let update = written_by(rewritten(sidecar.clone(), version), writer);
            deliver(db, handler.as_ref(), &update).await;
            assert_eq!(owner_of(db, home, &xmp).await, Some(expected), "{writer}");
            let extracted = sorted(extract_jobs_since(&jobs, before));
            assert_eq!(extracted, sorted(vec![heic, avif]), "{writer}");
        }

        // So does new content of the photo.
        for (version, writer, expected) in [(2, &owner, None), (3, &guest, Some(avif))] {
            let update = written_by(rewritten(theirs.clone(), version), writer);
            deliver(db, handler.as_ref(), &update).await;
            assert_eq!(owner_of(db, home, &xmp).await, expected, "{writer}");
        }
    }

    #[tokio::test]
    async fn a_guests_sidecar_beside_another_photo_belongs_to_none() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        let xmp = new_file();
        let photo = media_event(home, &new_file(), "Camera", "IMG_1.HEIC");
        deliver(db, handler.as_ref(), &photo).await;
        let before = jobs.0.lock().unwrap().len();

        let sidecar = xmp_event(home, &xmp, "Camera", "IMG_1.xmp");
        let guest = format!("stube:core:link:{}", Uuid::now_v7());
        deliver(db, handler.as_ref(), &written_by(sidecar, &guest)).await;

        assert_eq!(owner_of(db, home, &xmp).await, None);
        assert_eq!(extract_jobs_since(&jobs, before), Vec::<Uuid>::new());
    }

    #[tokio::test]
    async fn a_sidecar_outlives_the_photo_it_belonged_to() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = handler_from_context(context(
            true,
            Arc::new(EventRecorder::default()),
            jobs.clone(),
            Some(Arc::new(ReferenceSet::default())),
        ));
        let [avif, heic, jpeg, xmp] = [(); 4].map(|()| new_file());
        let guest = format!("stube:core:link:{}", Uuid::now_v7());
        let theirs = media_event(home, &avif, "Camera", "IMG_1.AVIF");
        deliver(db, handler.as_ref(), &written_by(theirs, &guest)).await;
        let sidecar = xmp_event(home, &xmp, "Camera", "IMG_1.xmp");
        deliver(db, handler.as_ref(), &sidecar).await;
        let deleted = |file| file_event(home, file, "image/jpeg", "managed", FILE_DELETED);

        deliver(db, handler.as_ref(), &deleted(&avif)).await;
        assert_eq!(owner_of(db, home, &xmp).await, None, "nobody is left");

        for (file, name) in [(&heic, "IMG_1.HEIC"), (&jpeg, "IMG_1.JPG")] {
            let event = media_event(home, file, "Camera", name);
            deliver(db, handler.as_ref(), &event).await;
        }
        let heic_asset = asset_of_file(db, home, &heic).await;
        let jpeg_asset = asset_of_file(db, home, &jpeg).await;
        assert_eq!(owner_of(db, home, &xmp).await, Some(heic_asset));

        let before = jobs.0.lock().unwrap().len();
        deliver(db, handler.as_ref(), &deleted(&heic)).await;
        assert_eq!(owner_of(db, home, &xmp).await, Some(jpeg_asset));
        assert_eq!(extract_jobs_since(&jobs, before), [jpeg_asset]);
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
        assert_eq!(
            description_of(db, home, png_asset).await.as_deref(),
            Some("belongs to exact JPEG"),
            "the PNG imports the sidecar before the JPEG displaces it"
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
        let description = description_of(db, home, png_asset).await;
        let mut tx = begin(db, home).await;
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

    fn new_file() -> GlobalId {
        GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap()
    }

    fn sorted(mut ids: Vec<Uuid>) -> Vec<Uuid> {
        ids.sort();
        ids
    }

    fn media_type_of(name: &str) -> &'static str {
        match name
            .rsplit_once('.')
            .map(|(_, extension)| extension.to_ascii_lowercase())
            .as_deref()
        {
            Some("heic") => "image/heic",
            Some("avif") => "image/avif",
            Some("png") => "image/png",
            Some("mov") => "video/quicktime",
            _ => "image/jpeg",
        }
    }

    fn media_event(
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        folder: &str,
        name: &str,
    ) -> EventEnvelope {
        let mut event = file_event(
            home,
            file,
            media_type_of(name),
            "managed",
            "dev.stube.files.file.created",
        );
        event.data["name"] = json!(name);
        event.data["path"] = json!(format!("{folder}/{name}"));
        event
    }

    fn xmp_event(
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        folder: &str,
        name: &str,
    ) -> EventEnvelope {
        let mut event = sidecar_event(home, file);
        event.data["name"] = json!(name);
        event.data["path"] = json!(format!("{folder}/{name}"));
        event
    }

    /// `event` as the backfill or a replay delivers it: a snapshot of `version`.
    fn snapshot(mut event: EventEnvelope, version: i64) -> EventEnvelope {
        event.id = EventId::new();
        event.type_ = "dev.stube.files.file.snapshot".to_owned();
        event.snapshot = true;
        event.subject_version = Some(version);
        event
    }

    async fn owner_of(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        sidecar: &GlobalId,
    ) -> Option<Uuid> {
        sidecar_state(db, home, sidecar.uuid()).await.0
    }

    /// A sidecar row's owner and pairing revision.
    async fn sidecar_state(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: Uuid,
    ) -> (Option<Uuid>, i16) {
        let mut tx = begin(db, home).await;
        let state = sqlx::query_as(
            "SELECT asset_id, pairing_revision FROM m_photos.sidecar_files \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(file)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        state
    }

    async fn description_of(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> Option<String> {
        let mut tx = begin(db, home).await;
        let description = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        description
    }

    async fn state_of(db: &stube_db::Db, home: stube_sdk::HouseholdId, asset: Uuid) -> String {
        let mut tx = begin(db, home).await;
        let state = sqlx::query_scalar(
            "SELECT state FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        state
    }

    fn arrival_orders() -> Vec<[usize; 4]> {
        let mut orders = Vec::new();
        for first in 0..4 {
            for second in 0..4 {
                for third in 0..4 {
                    for fourth in 0..4 {
                        if BTreeSet::from([first, second, third, fourth]).len() == 4 {
                            orders.push([first, second, third, fourth]);
                        }
                    }
                }
            }
        }
        orders
    }

    #[tokio::test]
    async fn short_name_ties_pick_one_owner_in_every_arrival_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));

        for (round, order) in arrival_orders().into_iter().enumerate() {
            let folder = format!("Tie{round}");
            let files = [new_file(), new_file(), new_file(), new_file()];
            let events = [
                media_event(home, &files[0], &folder, "IMG_1.JPG"),
                media_event(home, &files[1], &folder, "IMG_1.MOV"),
                media_event(home, &files[2], &folder, "IMG_1.HEIC"),
                xmp_event(home, &files[3], &folder, "IMG_1.xmp"),
            ];
            for index in order {
                deliver(db, handler.as_ref(), &events[index]).await;
            }

            let heic = asset_of_file(db, home, &files[2]).await;
            assert_eq!(
                owner_of(db, home, &files[3]).await,
                Some(heic),
                "the lowest photo name owns IMG_1.xmp and a video never does: {order:?}"
            );
        }
    }

    #[tokio::test]
    async fn replayed_files_events_cause_no_second_extraction() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler =
            handler_with_jobs(true, Arc::new(EventRecorder::default()), Arc::clone(&jobs));
        let image_event = media_event(home, &new_file(), "Camera", "IMG_1.JPG");
        let sidecar_event = xmp_event(home, &new_file(), "Camera", "IMG_1.xmp");
        deliver(db, handler.as_ref(), &image_event).await;
        deliver(db, handler.as_ref(), &sidecar_event).await;
        let settled = jobs.0.lock().unwrap().len();
        assert_eq!(settled, 2, "the new image and its late sidecar");

        for replay in [
            image_event.clone(),
            sidecar_event.clone(),
            snapshot(image_event, 1),
            snapshot(sidecar_event, 1),
        ] {
            deliver(db, handler.as_ref(), &replay).await;
        }

        assert_eq!(jobs.0.lock().unwrap().len(), settled);
    }

    #[tokio::test]
    async fn a_new_owner_displaces_the_old_one_and_both_are_extracted_again() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler =
            handler_with_jobs(true, Arc::new(EventRecorder::default()), Arc::clone(&jobs));
        let (jpeg, heic, short_sidecar, full_sidecar) =
            (new_file(), new_file(), new_file(), new_file());
        deliver(
            db,
            handler.as_ref(),
            &media_event(home, &jpeg, "Camera", "IMG_1.JPG"),
        )
        .await;
        deliver(
            db,
            handler.as_ref(),
            &xmp_event(home, &short_sidecar, "Camera", "IMG_1.xmp"),
        )
        .await;
        let jpeg_asset = asset_of_file(db, home, &jpeg).await;
        assert_eq!(owner_of(db, home, &short_sidecar).await, Some(jpeg_asset));

        let before = jobs.0.lock().unwrap().len();
        deliver(
            db,
            handler.as_ref(),
            &media_event(home, &heic, "Camera", "IMG_1.HEIC"),
        )
        .await;
        let heic_asset = asset_of_file(db, home, &heic).await;
        assert_eq!(owner_of(db, home, &short_sidecar).await, Some(heic_asset));
        assert_eq!(
            sorted(extract_jobs_since(&jobs, before)),
            sorted(vec![jpeg_asset, heic_asset]),
            "the JPEG loses IMG_1.xmp to the HEIC, which sorts first"
        );

        let before = jobs.0.lock().unwrap().len();
        deliver(
            db,
            handler.as_ref(),
            &xmp_event(home, &full_sidecar, "Camera", "IMG_1.HEIC.xmp"),
        )
        .await;
        assert_eq!(owner_of(db, home, &full_sidecar).await, Some(heic_asset));
        assert_eq!(owner_of(db, home, &short_sidecar).await, Some(heic_asset));
        assert_eq!(extract_jobs_since(&jobs, before), vec![heic_asset]);
    }

    #[tokio::test]
    async fn a_known_sidecar_upsert_extracts_only_its_owner_again() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler =
            handler_with_jobs(true, Arc::new(EventRecorder::default()), Arc::clone(&jobs));
        let (heic, jpeg, sidecar) = (new_file(), new_file(), new_file());
        deliver(
            db,
            handler.as_ref(),
            &media_event(home, &heic, "Camera", "IMG_1.HEIC"),
        )
        .await;
        deliver(
            db,
            handler.as_ref(),
            &media_event(home, &jpeg, "Camera", "IMG_1.JPG"),
        )
        .await;
        let created = xmp_event(home, &sidecar, "Camera", "IMG_1.xmp");
        deliver(db, handler.as_ref(), &created).await;
        let heic_asset = asset_of_file(db, home, &heic).await;

        let before = jobs.0.lock().unwrap().len();
        let upsert = snapshot(created.clone(), 2);
        deliver(db, handler.as_ref(), &upsert).await;
        deliver(db, handler.as_ref(), &upsert).await;
        assert_eq!(extract_jobs_since(&jobs, before), vec![heic_asset]);

        let before = jobs.0.lock().unwrap().len();
        let mut update = created;
        update.type_ = FILE_UPDATED.to_owned();
        update.data["changed"] = json!(["content"]);
        update.data["content_version"] = json!(3);
        deliver(db, handler.as_ref(), &update).await;
        deliver(db, handler.as_ref(), &update).await;
        assert_eq!(extract_jobs_since(&jobs, before), vec![heic_asset]);
    }

    fn pairing_recovery(enabled: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        pairing_recovery_subscriber(context).handler
    }

    async fn seed_asset(
        tx: &mut stube_sdk::HouseholdTx,
        home: stube_sdk::HouseholdId,
        file: Uuid,
        (folder, name): (&str, &str),
        description: Option<&str>,
    ) -> Uuid {
        let asset = Uuid::now_v7();
        let media_type = media_type_of(name);
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source, description, \
              space_id) \
             VALUES ($1, $2, $3, 1, 'managed', $4, $5, 123, $6, $7, 'ready', now(), now(), \
                     'exif', $8, $9)",
        )
        .bind(home)
        .bind(asset)
        .bind(file)
        .bind(super::media_kind(media_type, name).unwrap())
        .bind(media_type)
        .bind(name)
        .bind(folder)
        .bind(description)
        .bind(Uuid::nil())
        .execute(tx.conn())
        .await
        .unwrap();
        asset
    }

    /// A sidecar row as an older release wrote it, with no pairing revision.
    async fn seed_sidecar(
        tx: &mut stube_sdk::HouseholdTx,
        home: stube_sdk::HouseholdId,
        file: Uuid,
        (folder, name): (&str, &str),
        holder: Uuid,
    ) {
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, asset_id, \
              space_id) \
             VALUES ($1, $2, 1, $3, $4, $5, $6, $7)",
        )
        .bind(home)
        .bind(file)
        .bind(folder)
        .bind(stem)
        .bind(name)
        .bind(holder)
        .bind(Uuid::nil())
        .execute(tx.conn())
        .await
        .unwrap();
    }

    #[derive(Debug, Clone, Copy)]
    struct VideoHeld {
        heic: Uuid,
        mov: Uuid,
        sidecar: Uuid,
    }

    impl VideoHeld {
        fn new() -> Self {
            Self {
                heic: Uuid::now_v7(),
                mov: Uuid::now_v7(),
                sidecar: Uuid::now_v7(),
            }
        }
    }

    /// `IMG_1.MOV` holds `IMG_1.xmp` and still carries the caption it imported from it,
    /// as before videos were left out of sidecar pairing. Returns the HEIC and MOV assets.
    async fn seed_video_held(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        files: VideoHeld,
    ) -> (Uuid, Uuid) {
        let mut tx = begin(db, home).await;
        let heic = seed_asset(&mut tx, home, files.heic, ("Camera", "IMG_1.HEIC"), None).await;
        let mov = seed_asset(
            &mut tx,
            home,
            files.mov,
            ("Camera", "IMG_1.MOV"),
            Some("caption from the sidecar"),
        )
        .await;
        seed_sidecar(&mut tx, home, files.sidecar, ("Camera", "IMG_1.xmp"), mov).await;
        tx.commit().await.unwrap();
        (heic, mov)
    }

    fn recovery_event(home: stube_sdk::HouseholdId, sidecar: Uuid, name: &str) -> EventEnvelope {
        let file = GlobalId::from_parts("files", "file", sidecar).unwrap();
        snapshot(xmp_event(home, &file, "Camera", name), 1)
    }

    #[tokio::test]
    async fn recovery_moves_a_video_held_sidecar_to_the_photo_and_is_idempotent() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let files = VideoHeld::new();
        let (heic, mov) = seed_video_held(db, home, files).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));

        let event = recovery_event(home, files.sidecar, "IMG_1.xmp");
        deliver(db, recovery.as_ref(), &event).await;

        assert_eq!(
            sidecar_state(db, home, files.sidecar).await,
            (Some(heic), 1)
        );
        assert_eq!(
            sorted(extract_jobs_since(&jobs, 0)),
            sorted(vec![heic, mov])
        );
        assert_eq!(state_of(db, home, heic).await, "pending");
        assert_eq!(state_of(db, home, mov).await, "pending");

        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some("caption from the sidecar".to_owned());
        let sidecar = vec![(files.sidecar, stube_xmp::render(&metadata).into_bytes())];
        let photo = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            heic,
            crate::extract::tests::test_png_bytes(),
            "image/heic",
            sidecar,
        )
        .await;
        let video = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            mov,
            stube_testkit::media::movie(&stube_testkit::media::Movie::default()),
            "video/quicktime",
            vec![],
        )
        .await;
        assert!(
            matches!(photo, stube_sdk::jobs::JobOutcome::Done),
            "{photo:?}"
        );
        assert!(
            matches!(video, stube_sdk::jobs::JobOutcome::Done),
            "{video:?}"
        );
        assert_eq!(
            description_of(db, home, heic).await.as_deref(),
            Some("caption from the sidecar")
        );
        assert_eq!(description_of(db, home, mov).await, None);

        let settled = jobs.0.lock().unwrap().len();
        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(home, files.sidecar, "IMG_1.xmp"),
        )
        .await;
        assert_eq!(
            jobs.0.lock().unwrap().len(),
            settled,
            "a second run changes nothing"
        );
        assert_eq!(
            sidecar_state(db, home, files.sidecar).await,
            (Some(heic), 1)
        );
    }

    #[tokio::test]
    async fn recovery_corrects_a_png_holding_full_and_short_name_sidecars() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (full, short) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let heic = seed_asset(
            &mut tx,
            home,
            Uuid::now_v7(),
            ("Camera", "IMG_1.HEIC"),
            None,
        )
        .await;
        let png = seed_asset(
            &mut tx,
            home,
            Uuid::now_v7(),
            ("Camera", "IMG_1.PNG"),
            Some("from the wrong sidecar"),
        )
        .await;
        seed_sidecar(&mut tx, home, full, ("Camera", "IMG_1.HEIC.xmp"), png).await;
        seed_sidecar(&mut tx, home, short, ("Camera", "IMG_1.xmp"), png).await;
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));

        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(home, full, "IMG_1.HEIC.xmp"),
        )
        .await;
        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(home, short, "IMG_1.xmp"),
        )
        .await;

        assert_eq!(sidecar_state(db, home, full).await, (Some(heic), 1));
        assert_eq!(sidecar_state(db, home, short).await, (Some(heic), 1));
        let requeued: BTreeSet<Uuid> = extract_jobs_since(&jobs, 0).into_iter().collect();
        assert_eq!(requeued, BTreeSet::from([heic, png]));
    }

    #[tokio::test]
    async fn recovery_extracts_an_owner_that_does_not_change() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (short, full) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let jpeg = seed_asset(
            &mut tx,
            home,
            Uuid::now_v7(),
            ("Camera", "IMG_1.JPG"),
            Some("short"),
        )
        .await;
        seed_sidecar(&mut tx, home, short, ("Camera", "IMG_1.xmp"), jpeg).await;
        seed_sidecar(&mut tx, home, full, ("Camera", "IMG_1.JPG.xmp"), jpeg).await;
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));

        for (file, name) in [(short, "IMG_1.xmp"), (full, "IMG_1.JPG.xmp")] {
            let before = jobs.0.lock().unwrap().len();
            deliver(db, recovery.as_ref(), &recovery_event(home, file, name)).await;
            assert_eq!(
                sidecar_state(db, home, file).await,
                (Some(jpeg), 1),
                "{name}"
            );
            assert_eq!(
                extract_jobs_since(&jobs, before),
                vec![jpeg],
                "recovering {name} extracts its unchanged owner"
            );
        }

        let caption = |text: &str| {
            let mut metadata = stube_xmp::Metadata::default();
            metadata.description = Some(text.to_owned());
            stube_xmp::render(&metadata).into_bytes()
        };
        let outcome = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            jpeg,
            crate::extract::tests::test_png_bytes(),
            "image/jpeg",
            vec![(short, caption("short")), (full, caption("full"))],
        )
        .await;
        assert!(
            matches!(outcome, stube_sdk::jobs::JobOutcome::Done),
            "{outcome:?}"
        );
        assert_eq!(
            description_of(db, home, jpeg).await.as_deref(),
            Some("full"),
            "the full-name sidecar wins once the owner is extracted again"
        );

        let settled = jobs.0.lock().unwrap().len();
        for (file, name) in [(short, "IMG_1.xmp"), (full, "IMG_1.JPG.xmp")] {
            deliver(db, recovery.as_ref(), &recovery_event(home, file, name)).await;
        }
        assert_eq!(
            jobs.0.lock().unwrap().len(),
            settled,
            "a second delivery enqueues nothing"
        );
    }

    #[tokio::test]
    async fn recovery_never_crosses_households() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (a, b) = (household(db, "A").await, household(db, "B").await);
        let files = VideoHeld::new();
        let (heic_a, mov_a) = seed_video_held(db, a, files).await;
        let (_, mov_b) = seed_video_held(db, b, files).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));

        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(a, files.sidecar, "IMG_1.xmp"),
        )
        .await;

        assert_eq!(sidecar_state(db, a, files.sidecar).await, (Some(heic_a), 1));
        assert_eq!(sidecar_state(db, b, files.sidecar).await, (Some(mov_b), 0));
        assert_eq!(state_of(db, b, mov_b).await, "ready");
        assert_eq!(
            sorted(extract_jobs_since(&jobs, 0)),
            sorted(vec![heic_a, mov_a])
        );
    }

    #[tokio::test]
    async fn recovery_does_nothing_for_a_household_without_photos() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let files = VideoHeld::new();
        let (_, mov) = seed_video_held(db, home, files).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(false, Arc::clone(&jobs));

        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(home, files.sidecar, "IMG_1.xmp"),
        )
        .await;

        assert_eq!(sidecar_state(db, home, files.sidecar).await, (Some(mov), 0));
        assert!(jobs.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn parallel_photo_arrivals_leave_the_preferred_owner_in_either_commit_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));

        for (folder, first, second) in [
            ("AvifCommitsFirst", "IMG_1.AVIF", "IMG_1.HEIC"),
            ("HeicCommitsFirst", "IMG_1.HEIC", "IMG_1.AVIF"),
        ] {
            let (sidecar, first_file, second_file) = (new_file(), new_file(), new_file());
            deliver(
                db,
                handler.as_ref(),
                &xmp_event(home, &sidecar, folder, "IMG_1.xmp"),
            )
            .await;

            let held = deliver_held(
                db,
                handler.as_ref(),
                &media_event(home, &first_file, folder, first),
            )
            .await;
            let waiting = spawn_deliver(
                db,
                &handler,
                &media_event(home, &second_file, folder, second),
            );
            wait_for_lock_wait(db, "advisory").await;
            assert!(!waiting.is_finished(), "folder {folder}");
            commit(held).await;
            finished(waiting).await;

            let avif = if first == "IMG_1.AVIF" {
                &first_file
            } else {
                &second_file
            };
            assert_eq!(
                owner_of(db, home, &sidecar).await,
                Some(asset_of_file(db, home, avif).await),
                "folder {folder}: the lowest lower-cased name owns IMG_1.xmp"
            );
        }
    }

    #[tokio::test]
    async fn a_sidecar_and_a_photo_arriving_together_pair_in_either_commit_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let handler = handler(true, Arc::new(EventRecorder::default()));

        for (folder, photo_commits_first) in [("PhotoFirst", true), ("SidecarFirst", false)] {
            let (photo, sidecar) = (new_file(), new_file());
            let photo_event = media_event(home, &photo, folder, "IMG_1.JPG");
            let sidecar_event = xmp_event(home, &sidecar, folder, "IMG_1.xmp");
            let (first, second) = if photo_commits_first {
                (&photo_event, &sidecar_event)
            } else {
                (&sidecar_event, &photo_event)
            };

            let held = deliver_held(db, handler.as_ref(), first).await;
            let waiting = spawn_deliver(db, &handler, second);
            wait_for_lock_wait(db, "advisory").await;
            assert!(!waiting.is_finished(), "folder {folder}");
            commit(held).await;
            finished(waiting).await;

            assert_eq!(
                owner_of(db, home, &sidecar).await,
                Some(asset_of_file(db, home, &photo).await),
                "folder {folder}"
            );
        }
    }

    /// Transaction A pairs `IMG_1.xmp` with a new HEIC and then extracts the JPEG it took
    /// the sidecar from again; transaction D deletes that JPEG. Without a shared lock, D
    /// holds the JPEG and waits for the sidecar row while A holds the row and waits for the
    /// JPEG.
    #[tokio::test]
    async fn deleting_a_sidecars_old_owner_while_a_new_photo_takes_it_cannot_deadlock() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (jpeg_file, sidecar_file) = (new_file(), new_file());
        let mut tx = begin(db, home).await;
        let jpeg = seed_asset(
            &mut tx,
            home,
            jpeg_file.uuid(),
            ("Camera", "IMG_1.JPG"),
            None,
        )
        .await;
        seed_sidecar(
            &mut tx,
            home,
            sidecar_file.uuid(),
            ("Camera", "IMG_1.xmp"),
            jpeg,
        )
        .await;
        tx.commit().await.unwrap();
        let gate = Arc::new(GatedEvents::default());
        let arriving = handler_from_context(test_context(
            true,
            gate.clone(),
            Arc::new(JobsRecorder::default()),
        ));
        let deleting = handler_from_context(context(
            true,
            Arc::new(EventRecorder::default()),
            Arc::new(JobsRecorder::default()),
            Some(Arc::new(ReferenceSet::default())),
        ));
        let heic_file = new_file();

        let arrival = spawn_deliver(
            db,
            &arriving,
            &media_event(home, &heic_file, "Camera", "IMG_1.HEIC"),
        );
        gate.reached.notified().await;
        let deletion = spawn_deliver(
            db,
            &deleting,
            &file_event(home, &jpeg_file, "image/jpeg", "managed", FILE_DELETED),
        );
        wait_for_lock_wait(db, "%").await;
        gate.release.notify_one();
        tokio::join!(finished(arrival), finished(deletion));

        assert_eq!(
            owner_of(db, home, &sidecar_file).await,
            Some(asset_of_file(db, home, &heic_file).await),
            "the sidecar stays with the HEIC that took it"
        );
        let mut tx = begin(db, home).await;
        let remaining: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(jpeg)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(remaining, 0, "the JPEG is deleted");
    }

    #[test]
    fn pairing_recovery_has_its_own_snapshot_backfill_lane() {
        let subscriber = pairing_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.sidecar.pairing.recovery.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[test]
    fn snapshot_backfill_is_separate_from_live_file_events() {
        let context = Arc::new(OnceLock::new());
        let subscriber = file_subscriber(Arc::clone(&context), None);
        let live_subscriber = super::live_file_subscriber(context, None);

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
            ]
        );
    }

    /// Two private homes share the same relative folder path `Camera/IMG_1.JPG` but live
    /// in different Files spaces. A sidecar in space B must never pair with a photo in
    /// space A, even though their folder paths match within the same household.
    #[tokio::test]
    async fn sidecar_does_not_pair_across_spaces() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let space_a = Uuid::now_v7();
        let space_b = Uuid::now_v7();
        let handler = handler(true, Arc::new(EventRecorder::default()));

        let photo = new_file();
        let mut photo_event = media_event(home, &photo, "Camera", "IMG_1.JPG");
        photo_event.data["space"] = json!(space_a);
        deliver(db, handler.as_ref(), &photo_event).await;
        let photo_asset = asset_of_file(db, home, &photo).await;

        let sidecar = new_file();
        let mut xmp = xmp_event(home, &sidecar, "Camera", "IMG_1.xmp");
        xmp.data["space"] = json!(space_b);
        deliver(db, handler.as_ref(), &xmp).await;

        assert_eq!(
            owner_of(db, home, &sidecar).await,
            None,
            "sidecar in space_b must not pair with photo in space_a"
        );
        // Positive control: a sidecar in the SAME space pairs correctly.
        let same_sidecar = new_file();
        let mut same_xmp = xmp_event(home, &same_sidecar, "Camera", "IMG_1.xmp");
        same_xmp.data["name"] = json!("IMG_1.JPG.xmp");
        same_xmp.data["path"] = json!("Camera/IMG_1.JPG.xmp");
        same_xmp.data["space"] = json!(space_a);
        deliver(db, handler.as_ref(), &same_xmp).await;
        assert_eq!(
            owner_of(db, home, &same_sidecar).await,
            Some(photo_asset),
            "sidecar in space_a must pair with photo in space_a"
        );
    }

    /// The pairing-recovery subscriber must detach a sidecar from a cross-space holder even
    /// when no scoped replacement exists, so the previous owner re-extracts without stale XMP
    /// metadata.  When a matching photo later arrives in that space, `insert_file`'s normal
    /// `assign_owners` re-pairs it without another recovery pass.
    #[tokio::test]
    async fn recovery_detaches_cross_space_holder_even_without_replacement() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));
        let handler = handler(true, Arc::new(EventRecorder::default()));
        let space_b = Uuid::now_v7();

        // Seed legacy state: a sidecar held by a video, both in the nil space.
        let files = VideoHeld::new();
        let (_, mov) = seed_video_held(db, home, files).await;

        // Deliver recovery event with a space that has no photo yet.
        let event = {
            let f = GlobalId::from_parts("files", "file", files.sidecar).unwrap();
            let mut e = snapshot(xmp_event(home, &f, "Camera", "IMG_1.xmp"), 1);
            e.data["space"] = json!(space_b);
            e
        };
        deliver(db, recovery.as_ref(), &event).await;

        // Must detach from the video and settle immediately (pairing_revision = 1), even
        // though no space_b photo exists yet.  The previous holder must be re-extracted so
        // it no longer carries the sidecar's metadata.
        assert_eq!(
            sidecar_state(db, home, files.sidecar).await,
            (None, 1),
            "must detach from cross-space holder even with no replacement in space_b"
        );
        assert_eq!(
            extract_jobs_since(&jobs, 0),
            vec![mov],
            "detached holder must be re-extracted to clear stale metadata"
        );

        // Add a photo in space_b at the same folder and stem.  insert_file's assign_owners
        // re-pairs the already-settled sidecar without another recovery pass.
        let photo_b = new_file();
        let mut photo_b_event = media_event(home, &photo_b, "Camera", "IMG_1.JPG");
        photo_b_event.data["space"] = json!(space_b);
        deliver(db, handler.as_ref(), &photo_b_event).await;
        let photo_b_asset = asset_of_file(db, home, &photo_b).await;

        assert_eq!(
            sidecar_state(db, home, files.sidecar).await,
            (Some(photo_b_asset), 1),
            "insert_file must re-pair the settled sidecar with the new space_b photo"
        );

        // A second recovery delivery is a no-op: sidecar is already settled.
        let before = jobs.0.lock().unwrap().len();
        deliver(db, recovery.as_ref(), &event).await;
        assert_eq!(
            jobs.0.lock().unwrap().len(),
            before,
            "second recovery delivery must change nothing — sidecar already settled"
        );
    }

    /// Regression test for legacy contamination (blocker 4898002671).
    ///
    /// An existing install completed `photos.files` before `space_id` was introduced.  Photo A
    /// (NULL `space_id`) holds sidecar B and shows B's caption.  No B photo exists.  After
    /// upgrade, `PairingRecovery` for sidecar B must detach it from photo A and trigger a
    /// re-extraction that clears the stale caption.
    #[tokio::test]
    async fn legacy_cross_space_contamination_is_cleared_even_without_replacement() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (photo_file, sidecar_file) = (Uuid::now_v7(), Uuid::now_v7());
        let space_b = Uuid::now_v7();

        // Seed legacy state: photo A with NULL space_id holding sidecar B.
        let mut tx = begin(db, home).await;
        let photo_a: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_1.JPG', 'Camera', 'ready', now(), now(), 'exif') \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, asset_id) \
             VALUES ($1, $2, 1, 'Camera', 'IMG_1.JPG', 'IMG_1.JPG.xmp', $3)",
        )
        .bind(home)
        .bind(sidecar_file)
        .bind(photo_a)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Simulate that old code already extracted photo A and imported sidecar B's
        // metadata. (Old code lacked the space_id guard so it could pair across spaces.)
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET description = $3 WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(photo_a)
        .bind("from space B's sidecar")
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            description_of(db, home, photo_a).await.as_deref(),
            Some("from space B's sidecar"),
            "setup: old code left stale sidecar metadata on photo A"
        );

        // Run pairing recovery for sidecar B with space=space_b. No B photo exists.
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));
        let sf = GlobalId::from_parts("files", "file", sidecar_file).unwrap();
        let mut event = snapshot(xmp_event(home, &sf, "Camera", "IMG_1.JPG.xmp"), 1);
        event.data["space"] = json!(space_b);
        deliver(db, recovery.as_ref(), &event).await;

        // Sidecar B must be detached from photo A and settled.
        let (owner, rev) = sidecar_state(db, home, sidecar_file).await;
        assert_eq!(rev, 1, "sidecar must be settled even without a replacement");
        assert_eq!(owner, None, "sidecar must be detached from photo A");
        assert_eq!(
            extract_jobs_since(&jobs, 0),
            vec![photo_a],
            "photo A must be re-extracted to clear stale metadata"
        );

        // Re-extract photo A without sidecar B → stale metadata cleared.
        let cleared = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            photo_a,
            crate::extract::tests::test_png_bytes(),
            "image/jpeg",
            vec![],
        )
        .await;
        assert!(
            matches!(cleared, stube_sdk::jobs::JobOutcome::Done),
            "{cleared:?}"
        );
        assert_eq!(
            description_of(db, home, photo_a).await,
            None,
            "stale cross-space caption must be cleared after re-extraction without the sidecar"
        );
    }

    fn space_hydration(enabled: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        space_hydration_subscriber(context).handler
    }

    fn space_hydration_restore(
        enabled: bool,
        jobs: Arc<JobsRecorder>,
    ) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        space_hydration_restore_subscriber(context).handler
    }

    /// Regression test: a legacy photo with NULL `space_id` must have its `space_id` hydrated
    /// by the `photos.space.hydration.v1` backfill subscriber, and any sidecar already scoped
    /// to that space must be re-paired.
    #[tokio::test]
    async fn space_hydration_repairs_null_space_asset_and_re_pairs_scoped_sidecar() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (photo_file, sidecar_file) = (Uuid::now_v7(), Uuid::now_v7());
        let space_a = Uuid::now_v7();

        // Seed legacy state: photo with NULL space_id; sidecar already knows its space
        // (PairingRecovery ran first) but could not pair because the asset was unscoped.
        let mut tx = begin(db, home).await;
        let asset: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_1.JPG', 'Camera', 'pending', now(), now(), 'mtime') \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, \
              asset_id, space_id, pairing_revision) \
             VALUES ($1, $2, 1, 'Camera', 'IMG_1', 'IMG_1.xmp', NULL, $3, 1)",
        )
        .bind(home)
        .bind(sidecar_file)
        .bind(space_a)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Deliver space hydration snapshot for the photo.
        let jobs = Arc::new(JobsRecorder::default());
        let hydration = space_hydration(true, Arc::clone(&jobs));
        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut event = snapshot(media_event(home, &pf, "Camera", "IMG_1.JPG"), 1);
        event.data["space"] = json!(space_a);
        deliver(db, hydration.as_ref(), &event).await;

        // Asset's space_id must be set.
        let mut tx = begin(db, home).await;
        let space: Option<Uuid> = sqlx::query_scalar(
            "SELECT space_id FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(space, Some(space_a), "space_id must be hydrated");

        // Sidecar must now be paired to the photo.
        let sf = GlobalId::from_parts("files", "file", sidecar_file).unwrap();
        assert_eq!(
            owner_of(db, home, &sf).await,
            Some(asset),
            "sidecar must be re-paired after space hydration"
        );

        // Photo and sidecar's displaced owner must be enqueued for extraction.
        assert!(
            extract_jobs_since(&jobs, 0).contains(&asset),
            "photo must be enqueued for re-extraction after space hydration"
        );
    }

    #[test]
    fn space_hydration_has_its_own_snapshot_backfill_lane() {
        let subscriber = space_hydration_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.space.hydration.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[test]
    fn space_hydration_restore_subscriber_is_live_only() {
        let subscriber = space_hydration_restore_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.space.hydration.restore.v1");
        assert!(!subscriber.backfill, "restore hydration must be live-only");
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.restored"]);
    }

    /// SA-4 restore ordering: `SpaceHydration` sees `file.restored` first (asset still trashed),
    /// hydrates `space_id` and marks the asset pending via `mark_stale_pending`.
    /// Live handler then untrashes the same asset; `enqueue_restored` sees `state='pending'`
    /// and enqueues the extract job.
    #[tokio::test]
    async fn restore_ordering_space_hydration_first_sets_pending_on_live_restore() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "restore-order-hydration-first").await;
        let photo_file = Uuid::now_v7();
        let space_a = Uuid::now_v7();

        // Legacy ready asset that was trashed before space_id migration; space_id is NULL.
        let mut tx = begin(db, home).await;
        let asset: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, trashed_at, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_R.JPG', 'Camera', 'ready', now(), \
                     '2026-01-01', '2026-01-01T00:00:00Z', 'mtime') \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Step 1: SpaceHydration sees file.restored (asset still trashed).
        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut restore_ev = file_event(home, &pf, "image/jpeg", "managed", FILE_RESTORED);
        restore_ev.data["space"] = json!(space_a);

        let hydration_jobs = Arc::new(JobsRecorder::default());
        let hydration_handler = space_hydration_restore(true, Arc::clone(&hydration_jobs));
        deliver(db, hydration_handler.as_ref(), &restore_ev).await;

        // space_id must be hydrated; asset must remain trashed and in state 'ready'.
        let mut tx = begin(db, home).await;
        let (state, space, still_trashed): (String, Option<Uuid>, bool) = sqlx::query_as(
            "SELECT state, space_id, trashed_at IS NOT NULL FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            space,
            Some(space_a),
            "space_id must be hydrated while trashed"
        );
        assert_eq!(
            state, "pending",
            "state must be marked pending even while trashed (SA-4 mark-stale-pending)"
        );
        assert!(
            still_trashed,
            "asset must remain trashed after hydration-only step"
        );
        assert!(
            extract_jobs_since(&hydration_jobs, 0).is_empty(),
            "no extract must be enqueued for trashed asset by space hydration"
        );

        // Step 2: live file_subscriber sees file.restored → untrashes →
        // enqueue_restored → sees state='pending' → enqueues extract.
        let live_jobs = Arc::new(JobsRecorder::default());
        let live_handler = handler_with_jobs(
            true,
            Arc::new(EventRecorder::default()),
            Arc::clone(&live_jobs),
        );
        deliver(db, live_handler.as_ref(), &restore_ev).await;

        let mut tx = begin(db, home).await;
        let (final_state, final_trashed): (String, bool) = sqlx::query_as(
            "SELECT state, trashed_at IS NOT NULL FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            final_state, "pending",
            "restored ready asset must become pending for re-extraction"
        );
        assert!(!final_trashed, "asset must be untrashed after live restore");
        assert!(
            extract_jobs_since(&live_jobs, 0).contains(&asset),
            "extract must be enqueued for restored ready asset"
        );
    }

    /// SA-4 restore ordering: live handler untrashes first (asset not yet space-hydrated),
    /// then `SpaceHydration` arrives with the authoritative space and marks pending + enqueues.
    /// The live restore does NOT enqueue because the asset was `ready` at untrash time.
    #[tokio::test]
    async fn restore_ordering_live_handler_first_then_space_hydration_enqueues_extract() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "restore-order-live-first").await;
        let photo_file = Uuid::now_v7();
        let space_a = Uuid::now_v7();

        // Legacy ready asset, trashed, space_id = NULL.
        let mut tx = begin(db, home).await;
        let asset: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, trashed_at, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_S.JPG', 'Camera', 'ready', now(), \
                     '2026-01-01', '2026-01-01T00:00:00Z', 'mtime') \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut restore_ev = file_event(home, &pf, "image/jpeg", "managed", FILE_RESTORED);
        restore_ev.data["space"] = json!(space_a);
        restore_ev.data["name"] = json!("IMG_S.JPG");
        restore_ev.data["path"] = json!("Camera/IMG_S.JPG");

        // Step 1: live handler restores; asset was 'ready' so enqueue_restored does NOT enqueue.
        let live_jobs = Arc::new(JobsRecorder::default());
        let live_handler = handler_with_jobs(
            true,
            Arc::new(EventRecorder::default()),
            Arc::clone(&live_jobs),
        );
        deliver(db, live_handler.as_ref(), &restore_ev).await;

        assert!(
            extract_jobs_since(&live_jobs, 0).is_empty(),
            "healthy ready asset must not be enqueued by live restore alone"
        );

        // State is 'ready'; space_id still NULL (hydration hasn't run yet).
        let mut tx = begin(db, home).await;
        let (state, space): (String, Option<Uuid>) = sqlx::query_as(
            "SELECT state, space_id FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            state, "ready",
            "state stays 'ready' after live restore without hydration"
        );
        assert_eq!(space, None, "space_id still NULL before hydration");

        // Step 2: SpaceHydration arrives on the live asset — hydrates space_id,
        // mark_stale_pending marks pending and enqueues (asset is live).
        let hydration_jobs = Arc::new(JobsRecorder::default());
        let hydration_handler = space_hydration_restore(true, Arc::clone(&hydration_jobs));
        deliver(db, hydration_handler.as_ref(), &restore_ev).await;

        let mut tx = begin(db, home).await;
        let (final_space, final_state): (Option<Uuid>, String) = sqlx::query_as(
            "SELECT space_id, state FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            final_space,
            Some(space_a),
            "space_id must be hydrated after hydration step"
        );
        assert_eq!(
            final_state, "pending",
            "mark_stale_pending must mark live asset pending when space changes"
        );
        assert!(
            extract_jobs_since(&hydration_jobs, 0).contains(&asset),
            "extract enqueued by hydration on live-first ordering"
        );
    }

    /// Clean ready restore: a ready trashed asset whose `space_id` is already correctly set
    /// must NOT be enqueued on restore (no stale state detected).
    #[tokio::test]
    async fn clean_ready_restore_does_not_enqueue_extraction() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "clean-ready-restore").await;
        let photo_file = Uuid::now_v7();
        let space_a = Uuid::now_v7();

        // Ready trashed asset with space_id already correctly populated.
        let mut tx = begin(db, home).await;
        let _asset: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, trashed_at, taken_local, taken_at, taken_source, \
              space_id) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     'IMG_C.JPG', 'Camera', 'ready', now(), \
                     '2026-01-01', '2026-01-01T00:00:00Z', 'mtime', $4) \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .bind(space_a)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut restore_ev = file_event(home, &pf, "image/jpeg", "managed", FILE_RESTORED);
        restore_ev.data["space"] = json!(space_a);

        // Live restore — asset is ready, no stale state.
        let live_jobs = Arc::new(JobsRecorder::default());
        let live_handler = handler_with_jobs(
            true,
            Arc::new(EventRecorder::default()),
            Arc::clone(&live_jobs),
        );
        deliver(db, live_handler.as_ref(), &restore_ev).await;

        // SpaceHydration — space_id already set, WHERE space_id IS NULL guard fires, no-op.
        let hydration_jobs = Arc::new(JobsRecorder::default());
        let hydration_handler = space_hydration_restore(true, Arc::clone(&hydration_jobs));
        deliver(db, hydration_handler.as_ref(), &restore_ev).await;

        assert!(
            extract_jobs_since(&live_jobs, 0).is_empty(),
            "clean ready restore must not enqueue via live handler"
        );
        assert!(
            extract_jobs_since(&hydration_jobs, 0).is_empty(),
            "clean ready restore must not enqueue via space hydration"
        );
    }

    /// Inserts a trashed ready asset in `space_a` with stale XMP metadata and a cross-space
    /// sidecar from `space_b` attributed to it.  Returns the asset UUID.
    async fn seed_contaminated_trashed_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        photo_file: Uuid,
        sidecar_file: Uuid,
        space_a: Uuid,
        space_b: Uuid,
        file_name: &str,
    ) -> Uuid {
        let stem = file_name.rsplit_once('.').map_or(file_name, |(s, _)| s);
        let full_xmp_name = format!("{file_name}.xmp");
        let mut tx = begin(db, home).await;
        let asset: Uuid = sqlx::query_scalar(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, trashed_at, taken_local, taken_at, taken_source, \
              description, latitude, longitude, rating, space_id) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, \
                     $6, 'Camera', 'ready', now(), \
                     '2020-06-15', '2020-06-15T10:00:00Z', 'exif', \
                     'stale from cross-space sidecar', 48.85, 2.35, 4, $4) \
             RETURNING id",
        )
        .bind(home)
        .bind(Uuid::now_v7())
        .bind(photo_file)
        .bind(space_a)
        .bind(space_b)
        .bind(file_name)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, \
              asset_id, space_id, pairing_revision) \
             VALUES ($1, $2, 1, 'Camera', $3, $4, $5, $6, 0)",
        )
        .bind(home)
        .bind(sidecar_file)
        .bind(stem)
        .bind(&full_xmp_name)
        .bind(asset)
        .bind(space_b)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        asset
    }

    /// Runs extraction on `asset` without any sidecar and asserts that all stale cross-space
    /// metadata fields are cleared.
    async fn assert_stale_metadata_cleared(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) {
        let cleared = crate::extract::tests::extract_ingest_asset_with_content(
            db,
            home,
            asset,
            crate::extract::tests::test_png_bytes(),
            "image/jpeg",
            vec![],
        )
        .await;
        assert!(
            matches!(cleared, stube_sdk::jobs::JobOutcome::Done),
            "{cleared:?}"
        );
        let mut tx = begin(db, home).await;
        let (description, latitude, longitude, rating, taken_source): (
            Option<String>,
            Option<f64>,
            Option<f64>,
            Option<i16>,
            String,
        ) = sqlx::query_as(
            "SELECT description, latitude, longitude, rating, taken_source \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description, None, "stale cross-space description cleared");
        assert_eq!(latitude, None, "stale GPS latitude cleared");
        assert_eq!(longitude, None, "stale GPS longitude cleared");
        assert_eq!(rating, None, "stale XMP rating cleared");
        assert_eq!(
            taken_source, "file-time",
            "taken_source cleared to file-time"
        );
    }

    /// Regression for the critical cross-space contamination + trash + restore cycle.
    ///
    /// Setup: photo in `space_a`, trashed, state=`ready`, `space_id` already set, holds
    /// a sidecar from `space_b` that left stale description/location/rating/capture-source.
    ///
    /// Recovery-first ordering: `PairingRecovery` detaches it (no `space_a` replacement),
    /// marks the asset pending even while trashed.  The live restore then finds
    /// state=`pending` and enqueues extraction.  Actual extraction clears all stale metadata.
    #[tokio::test]
    async fn trashed_contaminated_recovery_first_clears_stale_metadata() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "contam-recovery-first").await;
        let (photo_file, sidecar_file) = (Uuid::now_v7(), Uuid::now_v7());
        let (space_a, space_b) = (Uuid::now_v7(), Uuid::now_v7());
        let asset = seed_contaminated_trashed_asset(
            db,
            home,
            photo_file,
            sidecar_file,
            space_a,
            space_b,
            "IMG_X.JPG",
        )
        .await;

        // Step 1: PairingRecovery with sidecar in space_b → detaches, marks pending.
        let recovery_jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&recovery_jobs));
        let sf = GlobalId::from_parts("files", "file", sidecar_file).unwrap();
        let mut rev_ev = snapshot(xmp_event(home, &sf, "Camera", "IMG_X.JPG.xmp"), 1);
        rev_ev.data["space"] = json!(space_b);
        deliver(db, recovery.as_ref(), &rev_ev).await;

        let (sidecar_owner, _) = sidecar_state(db, home, sidecar_file).await;
        assert_eq!(
            sidecar_owner, None,
            "sidecar detached from cross-space holder"
        );
        assert_eq!(state_of(db, home, asset).await, "pending");
        let mut tx = begin(db, home).await;
        let still_trashed: bool = sqlx::query_scalar(
            "SELECT trashed_at IS NOT NULL FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert!(
            still_trashed,
            "asset remains trashed after recovery-only step"
        );
        assert!(
            extract_jobs_since(&recovery_jobs, 0).is_empty(),
            "recovery must not enqueue extract for a trashed asset"
        );

        // Step 2: live restore → sees pending → enqueues extract.
        let restore_jobs = Arc::new(JobsRecorder::default());
        let live = handler_with_jobs(
            true,
            Arc::new(EventRecorder::default()),
            Arc::clone(&restore_jobs),
        );
        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut restore_ev = file_event(home, &pf, "image/jpeg", "managed", FILE_RESTORED);
        restore_ev.data["space"] = json!(space_a);
        deliver(db, live.as_ref(), &restore_ev).await;
        assert!(
            extract_jobs_since(&restore_jobs, 0).contains(&asset),
            "restore must enqueue extract for the pending asset"
        );

        // Step 3: actual extraction without the sidecar clears stale metadata.
        assert_stale_metadata_cleared(db, home, asset).await;
    }

    /// Restore-first ordering for the contaminated/trashed case.
    ///
    /// The live restore comes first (asset untrashed, state remains `ready`, no enqueue),
    /// then `PairingRecovery` arrives on the now-live asset: it detaches the cross-space
    /// sidecar, calls `mark_stale_pending`, marks pending and enqueues immediately.
    /// Actual extraction clears all stale metadata.
    #[tokio::test]
    async fn trashed_contaminated_restore_first_clears_stale_metadata() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "contam-restore-first").await;
        let (photo_file, sidecar_file) = (Uuid::now_v7(), Uuid::now_v7());
        let (space_a, space_b) = (Uuid::now_v7(), Uuid::now_v7());
        let asset = seed_contaminated_trashed_asset(
            db,
            home,
            photo_file,
            sidecar_file,
            space_a,
            space_b,
            "IMG_Y.JPG",
        )
        .await;

        // Step 1: live restore arrives first.  Asset was 'ready' so enqueue_restored does
        // NOT enqueue.  Asset is now live, state='ready'.
        let restore_jobs = Arc::new(JobsRecorder::default());
        let live = handler_with_jobs(
            true,
            Arc::new(EventRecorder::default()),
            Arc::clone(&restore_jobs),
        );
        let pf = GlobalId::from_parts("files", "file", photo_file).unwrap();
        let mut restore_ev = file_event(home, &pf, "image/jpeg", "managed", FILE_RESTORED);
        restore_ev.data["space"] = json!(space_a);
        deliver(db, live.as_ref(), &restore_ev).await;
        assert!(
            extract_jobs_since(&restore_jobs, 0).is_empty(),
            "healthy ready restore must not enqueue extraction"
        );
        assert_eq!(state_of(db, home, asset).await, "ready");

        // Step 2: PairingRecovery on the now-live asset.
        // mark_stale_pending sees is_live=true → marks pending AND enqueues.
        let recovery_jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&recovery_jobs));
        let sf = GlobalId::from_parts("files", "file", sidecar_file).unwrap();
        let mut rev_ev = snapshot(xmp_event(home, &sf, "Camera", "IMG_Y.JPG.xmp"), 1);
        rev_ev.data["space"] = json!(space_b);
        deliver(db, recovery.as_ref(), &rev_ev).await;

        let (sidecar_owner, _) = sidecar_state(db, home, sidecar_file).await;
        assert_eq!(
            sidecar_owner, None,
            "sidecar detached from cross-space holder"
        );
        assert_eq!(state_of(db, home, asset).await, "pending");
        assert!(
            extract_jobs_since(&recovery_jobs, 0).contains(&asset),
            "recovery must enqueue extract on live asset"
        );

        // Step 3: actual extraction without the sidecar clears stale metadata.
        assert_stale_metadata_cleared(db, home, asset).await;
    }

    async fn clear_space(db: &stube_db::Db, home: stube_sdk::HouseholdId, assets: &[Uuid]) {
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET space_id = NULL \
             WHERE household_id = $1 AND id = ANY($2)",
        )
        .bind(home)
        .bind(assets)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// The re-enable ordering: sidecar recovery and the `photos.files` snapshots reach
    /// legacy assets (no `space_id`) before the space hydration backfill does.
    #[tokio::test]
    async fn files_snapshots_before_hydration_requeue_every_legacy_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let folder = "Camera";
        let (jpg, png, heic, mov, xmp) =
            (new_file(), new_file(), new_file(), new_file(), new_file());
        let mut tx = begin(db, home).await;
        let p1 = seed_asset(&mut tx, home, jpg.uuid(), (folder, "IMG_1.JPG"), None).await;
        let p2 = seed_asset(&mut tx, home, png.uuid(), (folder, "IMG_1.png"), None).await;
        let p3 = seed_asset(&mut tx, home, heic.uuid(), (folder, "IMG_1.heic"), None).await;
        let video = seed_asset(&mut tx, home, mov.uuid(), (folder, "IMG_1.MOV"), None).await;
        seed_sidecar(&mut tx, home, xmp.uuid(), (folder, "IMG_1.xmp"), p2).await;
        tx.commit().await.unwrap();
        let assets = [p1, p2, p3, video];
        clear_space(db, home, &assets).await;

        let jobs = Arc::new(JobsRecorder::default());
        let recovery = pairing_recovery(true, Arc::clone(&jobs));
        let files = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        deliver(
            db,
            recovery.as_ref(),
            &recovery_event(home, xmp.uuid(), "IMG_1.xmp"),
        )
        .await;
        for (file, name) in [
            (&jpg, "IMG_1.JPG"),
            (&png, "IMG_1.png"),
            (&heic, "IMG_1.heic"),
            (&mov, "IMG_1.MOV"),
        ] {
            deliver(
                db,
                files.as_ref(),
                &snapshot(media_event(home, file, folder, name), 1),
            )
            .await;
        }
        deliver(
            db,
            files.as_ref(),
            &snapshot(xmp_event(home, &xmp, folder, "IMG_1.xmp"), 1),
        )
        .await;

        assert_eq!(
            owner_of(db, home, &xmp).await,
            Some(p3),
            "the lowest photo name owns IMG_1.xmp"
        );
        for asset in assets {
            assert_eq!(state_of(db, home, asset).await, "pending", "{asset}");
        }
        let queued: BTreeSet<Uuid> = extract_jobs_since(&jobs, 0).into_iter().collect();
        assert_eq!(queued, BTreeSet::from(assets));
    }

    /// More legacy assets than one backfill pass covers, with every `photos.files`
    /// snapshot delivered first: hydration then finds no `NULL` `space_id` left to fill.
    #[tokio::test]
    async fn files_snapshots_before_hydration_requeue_assets_past_the_backfill_cap() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let files = handler_with_jobs(true, Arc::new(EventRecorder::default()), jobs.clone());
        let hydration = space_hydration(true, Arc::clone(&jobs));
        let mut seeded = Vec::new();
        let mut tx = begin(db, home).await;
        for index in 0..66 {
            let file = new_file();
            let name = format!("IMG_{index}.JPG");
            let asset = seed_asset(&mut tx, home, file.uuid(), ("Camera", &name), None).await;
            seeded.push((file, name, asset));
        }
        tx.commit().await.unwrap();
        let assets: Vec<Uuid> = seeded.iter().map(|(_, _, asset)| *asset).collect();
        clear_space(db, home, &assets).await;

        for (file, name, _) in &seeded {
            let event = snapshot(media_event(home, file, "Camera", name), 1);
            deliver(db, files.as_ref(), &event).await;
            deliver(db, hydration.as_ref(), &event).await;
        }

        let queued: BTreeSet<Uuid> = extract_jobs_since(&jobs, 0).into_iter().collect();
        assert_eq!(queued, assets.into_iter().collect::<BTreeSet<_>>());
    }

    fn heif_size_recovery(enabled: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        heif_size_recovery_subscriber(context).handler
    }

    const FAILED_WITHOUT_SIZE: &str = "UPDATE m_photos.assets \
         SET state = 'failed', error_code = 'unsupported-format' \
         WHERE household_id = $1 AND id = $2";

    #[test]
    fn heif_size_recovery_has_its_own_snapshot_backfill_lane() {
        let subscriber = heif_size_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.heif.size.recovery.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[tokio::test]
    async fn heif_size_recovery_extracts_a_failed_photo_without_a_size_once() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = heif_size_recovery(true, Arc::clone(&jobs));
        let file = new_file();
        let asset = seed_ready(db, home, &file, "IMG_1.HEIC", Some(FAILED_WITHOUT_SIZE)).await;
        let event = identify_snapshot(home, &file, "IMG_1.HEIC");

        deliver(db, recovery.as_ref(), &event).await;

        assert_eq!(state_of(db, home, asset).await, "pending");
        assert_eq!(extract_jobs_since(&jobs, 0), [asset]);
        let key = jobs.0.lock().unwrap()[0].dedup_key.clone();
        assert_eq!(key.as_deref(), Some(format!("extract:{asset}:1").as_str()));

        // Delivered again, as after a crash before the delivery was recorded: nothing more.
        deliver(db, recovery.as_ref(), &event).await;

        assert_eq!(state_of(db, home, asset).await, "pending");
        assert_eq!(extract_jobs_since(&jobs, 0), [asset]);
    }

    #[tokio::test]
    async fn heif_size_recovery_leaves_every_other_photo_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = heif_size_recovery(true, Arc::clone(&jobs));
        let cases: [(&str, &str, &'static str, &str); 7] = [
            (
                "failed for another reason",
                "IMG_1.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'decode-failed' \
                 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            (
                "failed with a stored size",
                "IMG_2.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'unsupported-format', \
                 width = 640, height = 480 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            ("ready", "IMG_3.HEIC", "SELECT $1, $2", "ready"),
            (
                "pending",
                "IMG_4.HEIC",
                "UPDATE m_photos.assets SET state = 'pending' WHERE household_id = $1 AND id = $2",
                "pending",
            ),
            (
                "trashed",
                "IMG_5.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'unsupported-format', \
                 trashed_at = now() WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            (
                "a video",
                "IMG_6.MOV",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'unsupported-format' \
                 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            (
                "another version of the file",
                "IMG_7.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'unsupported-format', \
                 content_version = 5 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
        ];

        for (why, name, adjust, state) in cases {
            let file = new_file();
            let asset = seed_ready(db, home, &file, name, Some(adjust)).await;

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            assert_eq!(state_of(db, home, asset).await, state, "{why}");
        }
        assert!(jobs.0.lock().unwrap().is_empty(), "no job for any of them");
    }

    #[tokio::test]
    async fn heif_size_recovery_does_nothing_for_a_household_without_photos_or_another_one() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (home, other) = (household(db, "Home").await, household(db, "Other").await);
        let file = new_file();
        let mine = seed_ready(db, home, &file, "IMG_1.HEIC", Some(FAILED_WITHOUT_SIZE)).await;
        let theirs = seed_ready(db, other, &file, "IMG_1.HEIC", Some(FAILED_WITHOUT_SIZE)).await;
        let jobs = Arc::new(JobsRecorder::default());

        deliver(
            db,
            heif_size_recovery(false, Arc::clone(&jobs)).as_ref(),
            &identify_snapshot(home, &file, "IMG_1.HEIC"),
        )
        .await;
        assert_eq!(state_of(db, home, mine).await, "failed", "module off");

        deliver(
            db,
            heif_size_recovery(true, Arc::clone(&jobs)).as_ref(),
            &identify_snapshot(home, &file, "IMG_1.HEIC"),
        )
        .await;

        assert_eq!(state_of(db, home, mine).await, "pending");
        assert_eq!(
            state_of(db, other, theirs).await,
            "failed",
            "another household"
        );
        assert_eq!(extract_jobs_since(&jobs, 0), [mine]);
    }

    fn heic_decode_recovery(
        enabled: bool,
        jobs: Arc<JobsRecorder>,
    ) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        heic_decode_recovery_subscriber(context).handler
    }

    const FAILED_TO_DECODE: &str = "UPDATE m_photos.assets \
         SET state = 'failed', error_code = 'decode-failed' \
         WHERE household_id = $1 AND id = $2";

    /// The kind and the payload of every job in `jobs`.
    fn queued(jobs: &JobsRecorder) -> Vec<(String, serde_json::Value)> {
        jobs.0
            .lock()
            .unwrap()
            .iter()
            .map(|request| {
                (
                    request.kind.clone(),
                    serde_json::from_str(&request.payload).unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn heic_decode_recovery_has_its_own_snapshot_backfill_lane() {
        let subscriber = heic_decode_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.heic.decode.recovery.v2");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[tokio::test]
    async fn heic_decode_recovery_derives_a_failed_photo_once() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = heic_decode_recovery(true, Arc::clone(&jobs));
        let file = new_file();
        let asset = seed_ready(db, home, &file, "IMG_1.HEIC", Some(FAILED_TO_DECODE)).await;
        let event = identify_snapshot(home, &file, "IMG_1.HEIC");
        let job = (
            "photos.derive.again".to_owned(),
            json!({"asset": asset, "content_version": 1}),
        );

        deliver(db, recovery.as_ref(), &event).await;

        assert_eq!(state_of(db, home, asset).await, "pending");
        assert_eq!(queued(&jobs), std::slice::from_ref(&job));

        deliver(db, recovery.as_ref(), &event).await;

        assert_eq!(state_of(db, home, asset).await, "pending");
        assert_eq!(queued(&jobs), [job], "a second delivery");
    }

    #[tokio::test]
    async fn heic_decode_recovery_knows_a_heic_without_a_type_by_its_name() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = heic_decode_recovery(true, Arc::clone(&jobs));
        let mut again = Vec::new();

        for (name, state) in [
            ("IMG_1.HEIC", "pending"),
            ("img_2.heif", "pending"),
            ("x.png", "failed"),
            ("IMG_3.HEIC.png", "failed"),
            ("heic.jpg", "failed"),
        ] {
            let file = new_file();
            let untyped = "UPDATE m_photos.assets SET media_type = 'application/octet-stream', \
                           state = 'failed', error_code = 'decode-failed' \
                           WHERE household_id = $1 AND id = $2";
            let asset = seed_ready(db, home, &file, name, Some(untyped)).await;

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            assert_eq!(state_of(db, home, asset).await, state, "{name}");
            if state == "pending" {
                again.push((
                    "photos.derive.again".to_owned(),
                    json!({"asset": asset, "content_version": 1}),
                ));
            }
        }
        assert_eq!(queued(&jobs), again);
    }

    #[tokio::test]
    async fn heic_decode_recovery_leaves_every_other_photo_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = heic_decode_recovery(true, Arc::clone(&jobs));
        let cases: [(&str, &str, &'static str, &str); 7] = [
            ("a JPEG", "IMG_1.JPG", FAILED_TO_DECODE, "failed"),
            (
                "failed for another reason",
                "IMG_2.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'unsupported-format' \
                 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            ("ready", "IMG_3.HEIC", "SELECT $1, $2", "ready"),
            (
                "pending",
                "IMG_4.HEIC",
                "UPDATE m_photos.assets SET state = 'pending', error_code = 'decode-failed' \
                 WHERE household_id = $1 AND id = $2",
                "pending",
            ),
            (
                "trashed",
                "IMG_5.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'decode-failed', \
                 trashed_at = now() WHERE household_id = $1 AND id = $2",
                "failed",
            ),
            ("a video", "IMG_6.MOV", FAILED_TO_DECODE, "failed"),
            (
                "another version of the file",
                "IMG_7.HEIC",
                "UPDATE m_photos.assets SET state = 'failed', error_code = 'decode-failed', \
                 content_version = 5 WHERE household_id = $1 AND id = $2",
                "failed",
            ),
        ];

        for (why, name, adjust, state) in cases {
            let file = new_file();
            let asset = seed_ready(db, home, &file, name, Some(adjust)).await;

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            assert_eq!(state_of(db, home, asset).await, state, "{why}");
        }
        assert!(jobs.0.lock().unwrap().is_empty(), "no job for any of them");
    }

    /// A placeholder as the server stores it, of a picture with a line on `behind`.
    fn placeholder(behind: [u8; 4]) -> Vec<u8> {
        let pixels: Vec<u8> = (0..75)
            .flat_map(|y| [if y == 20 { [0, 0, 0, 255] } else { behind }; 100])
            .flatten()
            .collect();
        thumbhash::rgba_to_thumb_hash(100, 75, &pixels)
    }

    #[test]
    fn transparent_recovery_has_its_own_snapshot_backfill_lane() {
        let subscriber = transparent_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.transparent.recovery.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[tokio::test]
    async fn transparent_recovery_queues_only_finished_photos_without_a_ground() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let lane = |enabled| {
            let context = Arc::new(OnceLock::new());
            let events = Arc::new(EventRecorder::default());
            context
                .set(test_context(enabled, events, Arc::clone(&jobs)))
                .unwrap();
            transparent_recovery_subscriber(context).handler
        };
        let recovery = lane(true);
        let (clear, opaque) = (placeholder([0; 4]), placeholder([255; 4]));

        for (why, name, hash, also, wanted) in [
            (
                "transparent",
                "a.png",
                Some(&clear),
                "state = 'ready'",
                true,
            ),
            (
                "mounted",
                "b.png",
                Some(&clear),
                "origin = 'external'",
                true,
            ),
            ("opaque", "c.png", Some(&opaque), "state = 'ready'", false),
            (
                "without a placeholder",
                "d.png",
                None,
                "state = 'ready'",
                false,
            ),
            ("pending", "e.png", Some(&clear), "state = 'pending'", false),
            ("failed", "f.png", Some(&clear), "state = 'failed'", false),
            (
                "in the trash",
                "g.png",
                Some(&clear),
                "trashed_at = now()",
                false,
            ),
            ("a video", "h.mov", Some(&clear), "state = 'ready'", false),
        ] {
            let file = new_file();
            let asset = seed_ready(db, home, &file, name, None).await;
            let mut tx = begin(db, home).await;
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "UPDATE m_photos.assets SET thumbhash = $2, {also} WHERE id = $1"
            )))
            .bind(asset)
            .bind(hash)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            let before = untouched_columns(db, home, asset).await;
            let event = identify_snapshot(home, &file, name);

            deliver(db, lane(false).as_ref(), &event).await;
            assert!(jobs.0.lock().unwrap().is_empty(), "{why}: Photos is off");
            deliver(db, recovery.as_ref(), &event).await;

            let job = (
                "photos.derive.again".to_owned(),
                json!({"asset": asset, "content_version": 1}),
            );
            let expected: Vec<_> = wanted.then_some(job).into_iter().collect();
            assert_eq!(queued(&jobs), expected, "{why}");
            assert_eq!(untouched_columns(db, home, asset).await, before, "{why}");
            jobs.0.lock().unwrap().clear();
        }
    }

    #[tokio::test]
    async fn heic_decode_recovery_does_nothing_for_a_household_without_photos_or_another_one() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (home, other) = (household(db, "Home").await, household(db, "Other").await);
        let file = new_file();
        let mine = seed_ready(db, home, &file, "IMG_1.HEIC", Some(FAILED_TO_DECODE)).await;
        let theirs = seed_ready(db, other, &file, "IMG_1.HEIC", Some(FAILED_TO_DECODE)).await;
        let jobs = Arc::new(JobsRecorder::default());
        let event = identify_snapshot(home, &file, "IMG_1.HEIC");

        let off = heic_decode_recovery(false, Arc::clone(&jobs));
        deliver(db, off.as_ref(), &event).await;
        assert_eq!(state_of(db, home, mine).await, "failed", "module off");

        let on = heic_decode_recovery(true, Arc::clone(&jobs));
        deliver(db, on.as_ref(), &event).await;

        assert_eq!(state_of(db, home, mine).await, "pending");
        assert_eq!(
            state_of(db, other, theirs).await,
            "failed",
            "another household"
        );
        assert_eq!(queued(&jobs).len(), 1);
    }

    fn identify_recovery(enabled: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        identify_recovery_subscriber(context).handler
    }

    /// Seeds a ready asset for `file` named `name`, then runs `adjust` (SQL over the
    /// household and the asset) to put it in the state a case needs.
    async fn seed_ready(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        name: &str,
        adjust: Option<&'static str>,
    ) -> Uuid {
        let mut tx = begin(db, home).await;
        let asset = seed_asset(&mut tx, home, file.uuid(), ("Camera", name), None).await;
        if let Some(sql) = adjust {
            sqlx::query(sql)
                .bind(home)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();
        asset
    }

    /// The asset's columns the recovery lane must not touch.
    async fn untouched_columns(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> (i64, String, Option<i64>, Option<String>) {
        let mut tx = begin(db, home).await;
        let row = sqlx::query_as(
            "SELECT revision, state, identifier_version, content_identifier \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    /// The `(asset, dedup key)` of every identify job, and the number of other jobs.
    fn identify_jobs(jobs: &JobsRecorder) -> (Vec<(Uuid, String)>, usize) {
        let requests = jobs.0.lock().unwrap();
        let identify = requests
            .iter()
            .filter(|request| request.kind == "photos.identify")
            .map(|request| {
                let payload: serde_json::Value = serde_json::from_str(&request.payload).unwrap();
                (
                    serde_json::from_value(payload["asset"].clone()).unwrap(),
                    request.dedup_key.clone().unwrap(),
                )
            })
            .collect();
        let others = requests
            .iter()
            .filter(|request| request.kind != "photos.identify")
            .count();
        (identify, others)
    }

    pub(crate) fn identify_snapshot(
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        name: &str,
    ) -> EventEnvelope {
        snapshot(media_event(home, file, "Camera", name), 1)
    }

    #[test]
    fn identify_recovery_has_its_own_snapshot_backfill_lane() {
        let subscriber = identify_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.identify.recovery.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[tokio::test]
    async fn identify_recovery_enqueues_pre_marker_ready_photo_and_video() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(true, Arc::clone(&jobs));

        for name in ["IMG_1.HEIC", "IMG_1.MOV"] {
            let file = new_file();
            let asset = seed_ready(db, home, &file, name, None).await;
            let before = untouched_columns(db, home, asset).await;
            let start = jobs.0.lock().unwrap().len();

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            let requests = jobs.0.lock().unwrap()[start..].to_vec();
            assert_eq!(requests.len(), 1, "{name}");
            assert_eq!(requests[0].kind, "photos.identify", "{name}");
            assert_eq!(
                requests[0].dedup_key.as_deref(),
                Some(format!("identify:{asset}:1").as_str()),
                "{name}"
            );
            assert_eq!(untouched_columns(db, home, asset).await, before, "{name}");
        }
    }

    #[tokio::test]
    async fn identify_recovery_skips_marked_pending_trashed_and_ineligible() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(true, Arc::clone(&jobs));
        let cases: [(&str, &str, &'static str); 5] = [
            (
                "marked",
                "IMG_1.HEIC",
                "UPDATE m_photos.assets SET identifier_version = 1 \
                 WHERE household_id = $1 AND id = $2",
            ),
            (
                "pending",
                "IMG_2.HEIC",
                "UPDATE m_photos.assets SET state = 'pending' \
                 WHERE household_id = $1 AND id = $2",
            ),
            (
                "trashed",
                "IMG_3.HEIC",
                "UPDATE m_photos.assets SET trashed_at = now() \
                 WHERE household_id = $1 AND id = $2",
            ),
            ("png", "IMG_4.PNG", "SELECT $1, $2"),
            (
                "mp4",
                "IMG_5.MP4",
                "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/mp4' \
                 WHERE household_id = $1 AND id = $2",
            ),
        ];

        for (why, name, adjust) in cases {
            let file = new_file();
            seed_ready(db, home, &file, name, Some(adjust)).await;

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            assert_eq!(identify_jobs(&jobs), (Vec::new(), 0), "{why}");
        }
    }

    #[tokio::test]
    async fn identify_recovery_does_nothing_for_a_household_without_photos() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = new_file();
        seed_ready(db, home, &file, "IMG_1.HEIC", None).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(false, Arc::clone(&jobs));

        deliver(
            db,
            recovery.as_ref(),
            &identify_snapshot(home, &file, "IMG_1.HEIC"),
        )
        .await;

        assert_eq!(identify_jobs(&jobs), (Vec::new(), 0));
    }

    #[tokio::test]
    async fn identify_recovery_stays_in_its_household() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (home, other) = (household(db, "Home").await, household(db, "Other").await);
        let file = new_file();
        let mine = seed_ready(db, home, &file, "IMG_1.HEIC", None).await;
        let theirs = seed_ready(db, other, &file, "IMG_1.HEIC", None).await;
        let before = untouched_columns(db, other, theirs).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(true, Arc::clone(&jobs));

        deliver(
            db,
            recovery.as_ref(),
            &identify_snapshot(home, &file, "IMG_1.HEIC"),
        )
        .await;

        let (identify, others) = identify_jobs(&jobs);
        assert_eq!(
            identify,
            [(mine, format!("identify:{mine}:1"))],
            "only this household's asset"
        );
        assert_eq!(others, 0);
        assert_eq!(untouched_columns(db, other, theirs).await, before);
    }

    #[tokio::test]
    async fn identify_recovery_replay_enqueues_once() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = new_file();
        let asset = seed_ready(db, home, &file, "IMG_1.HEIC", None).await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(true, Arc::clone(&jobs));
        let event = identify_snapshot(home, &file, "IMG_1.HEIC");

        deliver(db, recovery.as_ref(), &event).await;
        deliver(db, recovery.as_ref(), &event).await;

        // The jobs service collapses requests with one kind and dedup key; the recorder keeps
        // them all, so the replay shows as one key.
        let (identify, _) = identify_jobs(&jobs);
        let keys: BTreeSet<_> = identify.iter().map(|(_, key)| key.clone()).collect();
        assert_eq!(keys, BTreeSet::from([format!("identify:{asset}:1")]));
        assert_eq!(untouched_columns(db, home, asset).await.1, "ready");
    }

    #[tokio::test]
    async fn identify_recovery_enqueues_ready_video_without_etag() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = identify_recovery(true, Arc::clone(&jobs));
        let cases: [(&str, &str, &'static str, bool); 3] = [
            (
                "marked video without an etag",
                "IMG_1.MOV",
                "UPDATE m_photos.assets SET identifier_version = 1, file_etag = NULL \
                 WHERE household_id = $1 AND id = $2",
                true,
            ),
            (
                "marked video with an etag",
                "IMG_2.MOV",
                "UPDATE m_photos.assets SET identifier_version = 1, file_etag = '\"e\"' \
                 WHERE household_id = $1 AND id = $2",
                false,
            ),
            (
                "marked photo without an etag",
                "IMG_3.HEIC",
                "UPDATE m_photos.assets SET identifier_version = 1, file_etag = NULL \
                 WHERE household_id = $1 AND id = $2",
                false,
            ),
        ];

        for (why, name, adjust, expected) in cases {
            let file = new_file();
            let asset = seed_ready(db, home, &file, name, Some(adjust)).await;
            let start = jobs.0.lock().unwrap().len();

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            let queued = jobs.0.lock().unwrap().len() - start;
            assert_eq!(queued, usize::from(expected), "{why}");
            if expected {
                let (identify, _) = identify_jobs(&jobs);
                assert!(identify.iter().any(|(id, _)| *id == asset), "{why}");
            }
        }
    }
    fn gated_handler(gate: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        handler_from_context(context_with_config(
            json!({"live_photos_pairing": gate}),
            true,
            Arc::new(EventRecorder::default()),
            jobs,
            Some(Arc::new(ReferenceSet::default())),
        ))
    }

    fn pair_seeds(jobs: &JobsRecorder) -> Vec<Vec<Uuid>> {
        jobs.0
            .lock()
            .unwrap()
            .iter()
            .filter(|request| request.kind == "photos.pair")
            .map(|request| {
                let payload: serde_json::Value = serde_json::from_str(&request.payload).unwrap();
                serde_json::from_value(payload["seeds"].clone()).unwrap()
            })
            .collect()
    }

    struct LivePair {
        still_file: GlobalId,
        still: Uuid,
        clip_file: GlobalId,
        clip: Uuid,
    }

    async fn seed_live_pair(db: &stube_db::Db, home: stube_sdk::HouseholdId) -> LivePair {
        let (still_file, clip_file) = (new_file(), new_file());
        let mut tx = begin(db, home).await;
        let still = seed_asset(
            &mut tx,
            home,
            still_file.uuid(),
            ("Camera", "IMG_1.HEIC"),
            None,
        )
        .await;
        let clip = seed_asset(
            &mut tx,
            home,
            clip_file.uuid(),
            ("Camera", "IMG_1.MOV"),
            None,
        )
        .await;
        sqlx::query(
            "UPDATE m_photos.assets SET motion_of = $2, file_etag = 'e', duration_ms = 2000 \
             WHERE id = $1",
        )
        .bind(clip)
        .bind(still)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        LivePair {
            still_file,
            still,
            clip_file,
            clip,
        }
    }

    fn renamed(
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        event_type: &str,
        name: &str,
        changed: serde_json::Value,
    ) -> EventEnvelope {
        let mut event = file_event(home, file, "video/quicktime", "managed", event_type);
        event.data["name"] = json!(name);
        event.data["path"] = json!(format!("Camera/{name}"));
        event.data["changed"] = changed;
        event
    }

    #[tokio::test]
    async fn file_rename_enqueues_pairing_for_the_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = renamed(
            home,
            &pair.clip_file,
            FILE_UPDATED,
            "OTHER.MOV",
            json!(["name"]),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), vec![vec![pair.clip]]);
    }

    #[tokio::test]
    async fn file_move_across_spaces_enqueues_pairing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let mut event = renamed(home, &pair.clip_file, FILE_MOVED, "IMG_1.MOV", json!([]));
        event.data["space"] = json!(Uuid::now_v7());
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), vec![vec![pair.clip]]);
    }

    #[tokio::test]
    async fn file_content_change_enqueues_pairing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let mut event = renamed(
            home,
            &pair.clip_file,
            FILE_UPDATED,
            "IMG_1.MOV",
            json!(["content"]),
        );
        event.data["content_version"] = json!(2);
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), vec![vec![pair.clip]]);
    }

    #[tokio::test]
    async fn file_trash_and_restore_enqueue_pairing_for_every_changed_asset() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        for event_type in [FILE_TRASHED, FILE_RESTORED] {
            let event = renamed(home, &pair.still_file, event_type, "IMG_1.HEIC", json!([]));
            deliver(db, handler.as_ref(), &event).await;
        }

        assert_eq!(pair_seeds(&jobs), vec![vec![pair.still], vec![pair.still]]);
    }

    #[tokio::test]
    async fn file_delete_enqueues_pairing_for_the_surviving_partner() {
        for delete_still in [true, false] {
            let test_db = migrated().await;
            let db = test_db.db();
            let home = household(db, "Photos").await;
            let pair = seed_live_pair(db, home).await;
            let jobs = Arc::new(JobsRecorder::default());
            let handler = gated_handler(true, jobs.clone());
            let (file, survivor) = if delete_still {
                (&pair.still_file, pair.clip)
            } else {
                (&pair.clip_file, pair.still)
            };

            let event = file_event(home, file, "image/heic", "managed", FILE_DELETED);
            deliver(db, handler.as_ref(), &event).await;

            assert_eq!(
                pair_seeds(&jobs),
                vec![vec![survivor]],
                "delete_still={delete_still}"
            );
        }
    }

    #[tokio::test]
    async fn deleting_a_photos_file_revokes_its_share_link() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let link = Uuid::now_v7();
        let mut tx = db.instance_tx().await.unwrap();
        sqlx::query(
            "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
             token_hash, expires_at, created_by) VALUES ($1, $2, 'photos/asset', $3, 'viewer', \
             $4, now() + interval '1 day', $1)",
        )
        .bind(link)
        .bind(home)
        .bind(pair.still)
        .bind(vec![7_u8; 32])
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let handler = gated_handler(false, Arc::new(JobsRecorder::default()));

        let event = file_event(
            home,
            &pair.still_file,
            "image/heic",
            "managed",
            FILE_DELETED,
        );
        deliver(db, handler.as_ref(), &event).await;

        let mut tx = db.instance_tx().await.unwrap();
        let revoked: bool =
            sqlx::query_scalar("SELECT revoked_at IS NOT NULL FROM core.share_links WHERE id = $1")
                .bind(link)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert!(revoked);
    }

    #[tokio::test]
    async fn file_events_enqueue_no_pairing_while_the_gate_is_off() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(false, jobs.clone());

        let rename = renamed(
            home,
            &pair.clip_file,
            FILE_UPDATED,
            "OTHER.MOV",
            json!(["name"]),
        );
        let trash = renamed(
            home,
            &pair.still_file,
            FILE_TRASHED,
            "IMG_1.HEIC",
            json!([]),
        );
        let delete = file_event(
            home,
            &pair.clip_file,
            "video/quicktime",
            "managed",
            FILE_DELETED,
        );
        for event in [rename, trash, delete] {
            deliver(db, handler.as_ref(), &event).await;
        }

        assert_eq!(pair_seeds(&jobs), Vec::<Vec<Uuid>>::new());
    }

    #[tokio::test]
    async fn file_update_without_content_or_name_change_enqueues_no_pairing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = renamed(
            home,
            &pair.clip_file,
            FILE_UPDATED,
            "IMG_1.MOV",
            json!(["tags"]),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), Vec::<Vec<Uuid>>::new());
    }

    #[tokio::test]
    async fn renaming_a_clip_out_of_its_stem_group_clears_the_stored_pair_end_to_end() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());
        let event = renamed(
            home,
            &pair.clip_file,
            FILE_UPDATED,
            "OTHER.MOV",
            json!(["name"]),
        );
        deliver(db, handler.as_ref(), &event).await;

        let payload = jobs
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|request| request.kind == "photos.pair")
            .map(|request| request.payload.clone())
            .expect("a pair job is recorded");
        let cell = crate::pairing_job::tests::context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(crate::extract::tests::JobsRecorder::default()),
        );
        let outcome = crate::pairing_job::PairJob::new(cell)
            .run(crate::pairing_job::tests::job(home), payload)
            .await;

        assert!(matches!(outcome, stube_sdk::jobs::JobOutcome::Done));
        let mut tx = begin(db, home).await;
        let stored: Option<Uuid> =
            sqlx::query_scalar("SELECT motion_of FROM m_photos.assets WHERE id = $1")
                .bind(pair.clip)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(stored, None);
    }
    fn folder_event(
        home: stube_sdk::HouseholdId,
        kind: &str,
        data: serde_json::Value,
    ) -> EventEnvelope {
        folder_event_by(home, Uuid::now_v7(), kind, data)
    }

    /// A folder event whose subject is `folder`, so a trash and its restore name one folder.
    fn folder_event_by(
        home: stube_sdk::HouseholdId,
        folder: Uuid,
        kind: &str,
        data: serde_json::Value,
    ) -> EventEnvelope {
        let folder = GlobalId::from_parts("files", "folder", folder).unwrap();
        EventEnvelope::new(
            EventId::new(),
            home,
            "files",
            kind,
            folder,
            data,
            OffsetDateTime::now_utc(),
        )
    }

    async fn seed_in_camera(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        names: &[&str],
    ) -> Vec<Uuid> {
        let mut tx = begin(db, home).await;
        let mut ids = Vec::new();
        for name in names {
            ids.push(seed_asset(&mut tx, home, new_file().uuid(), ("Camera", name), None).await);
        }
        tx.commit().await.unwrap();
        ids
    }

    #[tokio::test]
    async fn folder_trash_enqueues_pairing_only_for_paired_assets() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        seed_in_camera(db, home, &["A.JPG", "B.JPG", "C.JPG"]).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = folder_event(
            home,
            FOLDER_TRASHED,
            json!({"path": "Camera", "space": Uuid::nil()}),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), vec![sorted(vec![pair.still, pair.clip])]);
    }

    #[tokio::test]
    async fn folder_restore_enqueues_pairing_for_ready_restored_assets() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let ready = seed_in_camera(db, home, &["A.JPG", "B.JPG"]).await;
        let pending = seed_in_camera(db, home, &["P1.JPG", "P2.JPG"]).await;
        let folder = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'pending', trashed_at = now(), \
             trashed_by_folder = $2 WHERE id = ANY($1)",
        )
        .bind(&pending)
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET trashed_at = now(), trashed_by_folder = $2 \
             WHERE id = ANY($1)",
        )
        .bind([vec![pair.still, pair.clip], ready.clone()].concat())
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = folder_event_by(
            home,
            folder,
            FOLDER_RESTORED,
            json!({"path": "Camera", "space": Uuid::nil()}),
        );
        deliver(db, handler.as_ref(), &event).await;

        let expected = sorted([vec![pair.still, pair.clip], ready].concat());
        assert_eq!(pair_seeds(&jobs), vec![expected]);
    }

    #[tokio::test]
    async fn folder_restore_of_a_large_folder_chunks_pairing_jobs() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let names: Vec<String> = (0..130).map(|n| format!("P{n}.JPG")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let ids = seed_in_camera(db, home, &names).await;
        let folder = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET trashed_at = now(), trashed_by_folder = $2 \
             WHERE id = ANY($1)",
        )
        .bind(&ids)
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = folder_event_by(
            home,
            folder,
            FOLDER_RESTORED,
            json!({"path": "Camera", "space": Uuid::nil()}),
        );
        deliver(db, handler.as_ref(), &event).await;

        let sizes: Vec<usize> = pair_seeds(&jobs).iter().map(Vec::len).collect();
        assert_eq!(sizes, vec![64, 64, 2]);
    }

    #[tokio::test]
    async fn folder_move_keeps_stored_pairs_and_enqueues_no_pairing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());

        let event = folder_event(
            home,
            FOLDER_MOVED,
            json!({"old_path": "Camera", "path": "Archive/Camera", "space": Uuid::nil()}),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(pair_seeds(&jobs), Vec::<Vec<Uuid>>::new());
        let mut tx = begin(db, home).await;
        let (plan, _) = crate::pairing_plan::plan_guarded(
            &mut tx,
            &crate::test_support::engine(),
            &[pair.still, pair.clip],
        )
        .await
        .unwrap();
        assert_eq!(plan, crate::pairing_plan::Plan::default());
    }

    #[tokio::test]
    async fn folder_events_enqueue_no_pairing_while_the_gate_is_off() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(false, jobs.clone());

        for event in [
            folder_event(
                home,
                FOLDER_TRASHED,
                json!({"path": "Camera", "space": Uuid::nil()}),
            ),
            folder_event(
                home,
                FOLDER_RESTORED,
                json!({"path": "Camera", "space": Uuid::nil()}),
            ),
        ] {
            deliver(db, handler.as_ref(), &event).await;
        }

        assert_eq!(pair_seeds(&jobs), Vec::<Vec<Uuid>>::new());
    }

    #[tokio::test]
    async fn trashing_and_restoring_a_folder_unpairs_and_repairs_end_to_end() {
        use stube_sdk::jobs::JobHandler as _;
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let pair = seed_live_pair(db, home).await;
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());
        let cell = crate::pairing_job::tests::context(
            db,
            json!({"live_photos_pairing": true}),
            Arc::new(crate::extract::tests::JobsRecorder::default()),
        );
        let stored = |db: stube_db::Db| async move {
            let mut tx = begin(&db, home).await;
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT motion_of FROM m_photos.assets WHERE id = $1",
            )
            .bind(pair.clip)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        };

        let folder = Uuid::now_v7();
        for (kind, expected) in [(FOLDER_TRASHED, None), (FOLDER_RESTORED, Some(pair.still))] {
            jobs.0.lock().unwrap().clear();
            let data = json!({"path": "Camera", "space": Uuid::nil()});
            let event = folder_event_by(home, folder, kind, data);
            deliver(db, handler.as_ref(), &event).await;
            let payloads: Vec<String> = jobs
                .0
                .lock()
                .unwrap()
                .iter()
                .filter(|request| request.kind == "photos.pair")
                .map(|request| request.payload.clone())
                .collect();
            assert!(!payloads.is_empty(), "{kind}: a pair job is recorded");
            for payload in payloads {
                let outcome = crate::pairing_job::PairJob::new(cell.clone())
                    .run(crate::pairing_job::tests::job(home), payload)
                    .await;
                assert!(matches!(outcome, stube_sdk::jobs::JobOutcome::Done));
            }
            assert_eq!(stored(db.clone()).await, expected, "{kind}");
        }
    }

    struct TwoSpaces {
        space_a: Uuid,
        asset_a: Uuid,
        asset_b: Uuid,
        sidecar_a: Uuid,
        sidecar_b: Uuid,
    }

    /// One household, two spaces, the same folder path with a photo and a sidecar in each.
    async fn seed_two_spaces(db: &stube_db::Db, home: stube_sdk::HouseholdId) -> TwoSpaces {
        let (space_a, space_b) = (Uuid::now_v7(), Uuid::now_v7());
        let (file_a, file_b) = (new_file(), new_file());
        let (sidecar_a, sidecar_b) = (Uuid::now_v7(), Uuid::now_v7());
        let mut tx = begin(db, home).await;
        let mut ids = Vec::new();
        for (file, space, sidecar) in [(&file_a, space_a, sidecar_a), (&file_b, space_b, sidecar_b)]
        {
            let asset = Uuid::now_v7();
            sqlx::query(
                "INSERT INTO m_photos.assets \
                 (household_id, id, file_id, content_version, origin, kind, media_type, size, \
                  file_name, folder_path, state, taken_local, taken_at, taken_source, space_id) \
                 VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, 'IMG_1.JPG', \
                         'Trips/2024', 'ready', now(), now(), 'exif', $4)",
            )
            .bind(home)
            .bind(asset)
            .bind(file.uuid())
            .bind(space)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO m_photos.sidecar_files \
                 (household_id, file_id, content_version, folder_path, stem, full_name, \
                  asset_id, space_id) \
                 VALUES ($1, $2, 1, 'Trips/2024', 'IMG_1', 'IMG_1.xmp', $3, $4)",
            )
            .bind(home)
            .bind(sidecar)
            .bind(asset)
            .bind(space)
            .execute(tx.conn())
            .await
            .unwrap();
            ids.push(asset);
        }
        tx.commit().await.unwrap();
        TwoSpaces {
            space_a,
            asset_a: ids[0],
            asset_b: ids[1],
            sidecar_a,
            sidecar_b,
        }
    }

    fn space_folder_event(
        home: stube_sdk::HouseholdId,
        kind: &str,
        data: serde_json::Value,
    ) -> EventEnvelope {
        space_folder_event_by(home, Uuid::now_v7(), kind, data)
    }

    /// A folder event whose subject is `folder`, so a trash and its restore name one folder.
    fn space_folder_event_by(
        home: stube_sdk::HouseholdId,
        folder: Uuid,
        kind: &str,
        data: serde_json::Value,
    ) -> EventEnvelope {
        let folder = GlobalId::from_parts("files", "folder", folder).unwrap();
        EventEnvelope::new(
            EventId::new(),
            home,
            "files",
            kind,
            folder,
            data,
            OffsetDateTime::now_utc(),
        )
    }

    fn folder_handler(blobs: Arc<ReferenceSet>) -> Arc<dyn super::EventHandler> {
        handler_from_context(context(
            true,
            Arc::new(EventRecorder::default()),
            Arc::new(JobsRecorder::default()),
            Some(blobs),
        ))
    }

    /// `(trashed, folder_path)` of an asset, `None` once it is gone.
    async fn asset_state(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> Option<(bool, String)> {
        let mut tx = begin(db, home).await;
        sqlx::query_as(
            "SELECT trashed_at IS NOT NULL, folder_path FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .unwrap()
    }

    async fn sidecar_exists(db: &stube_db::Db, home: stube_sdk::HouseholdId, file: Uuid) -> bool {
        let mut tx = begin(db, home).await;
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM m_photos.sidecar_files \
             WHERE household_id = $1 AND file_id = $2)",
        )
        .bind(home)
        .bind(file)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn folder_trash_changes_only_the_events_space() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let handler = folder_handler(Arc::default());

        let event = space_folder_event(
            home,
            FOLDER_TRASHED,
            json!({"path": "Trips/2024", "space": two.space_a}),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(
            asset_state(db, home, two.asset_a).await,
            Some((true, "Trips/2024".to_owned()))
        );
        assert_eq!(
            asset_state(db, home, two.asset_b).await,
            Some((false, "Trips/2024".to_owned()))
        );
    }

    #[tokio::test]
    async fn folder_restore_changes_only_the_events_space() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let mut tx = begin(db, home).await;
        let folder = Uuid::now_v7();
        sqlx::query(
            "UPDATE m_photos.assets SET trashed_at = now(), trashed_by_folder = $2 \
             WHERE household_id = $1",
        )
        .bind(home)
        .bind(folder)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let handler = folder_handler(Arc::default());

        let event = space_folder_event_by(
            home,
            folder,
            FOLDER_RESTORED,
            json!({"path": "Trips/2024", "space": two.space_a}),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(
            asset_state(db, home, two.asset_a).await,
            Some((false, "Trips/2024".to_owned()))
        );
        assert_eq!(
            asset_state(db, home, two.asset_b).await,
            Some((true, "Trips/2024".to_owned()))
        );
    }

    #[tokio::test]
    async fn folder_move_rewrites_paths_only_in_the_events_space() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let handler = folder_handler(Arc::default());

        let event = space_folder_event(
            home,
            FOLDER_MOVED,
            json!({"old_path": "Trips/2024", "path": "Archive/2024", "space": two.space_a}),
        );
        deliver(db, handler.as_ref(), &event).await;

        assert_eq!(
            asset_state(db, home, two.asset_a).await,
            Some((false, "Archive/2024".to_owned()))
        );
        assert_eq!(
            asset_state(db, home, two.asset_b).await,
            Some((false, "Trips/2024".to_owned()))
        );
    }

    #[tokio::test]
    async fn a_folder_rename_without_its_old_path_is_passed_over() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let handler = folder_handler(Arc::default());

        for (kind, changed) in [(FOLDER_UPDATED, "name"), (FOLDER_MOVED, "parent")] {
            let data = json!({"path": "Archive", "space": two.space_a, "changed": [changed]});
            deliver(db, handler.as_ref(), &space_folder_event(home, kind, data)).await;
        }

        assert_eq!(
            asset_state(db, home, two.asset_a).await,
            Some((false, "Trips/2024".to_owned()))
        );
    }

    #[tokio::test]
    async fn folder_event_without_a_space_changes_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let handler = folder_handler(Arc::default());

        for (kind, data) in [
            (FOLDER_TRASHED, json!({"path": "Trips/2024"})),
            (FOLDER_RESTORED, json!({"path": "Trips/2024"})),
            (
                FOLDER_MOVED,
                json!({"old_path": "Trips/2024", "path": "Archive/2024"}),
            ),
            (
                FOLDER_TRASHED,
                json!({"path": "Trips/2024", "space": "not-a-uuid"}),
            ),
        ] {
            let event = space_folder_event(home, kind, data);
            let (tx, scope) = begin_event(db, home, &event.id.to_string()).await;
            let mut delivery = stube_sdk::DeliveryTx::household(tx, scope);
            let result = handler.handle(&mut delivery, &event).await;
            assert_eq!(
                result
                    .as_ref()
                    .err()
                    .map(stube_sdk::jobs::ErrorCode::as_str),
                Some("invalid-event"),
                "{kind}"
            );
            drop(delivery);
        }

        for asset in [two.asset_a, two.asset_b] {
            assert_eq!(
                asset_state(db, home, asset).await,
                Some((false, "Trips/2024".to_owned()))
            );
        }
        assert!(sidecar_exists(db, home, two.sidecar_a).await);
        assert!(sidecar_exists(db, home, two.sidecar_b).await);
    }

    #[tokio::test]
    async fn folder_events_leave_unknown_space_assets_alone() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let two = seed_two_spaces(db, home).await;
        let legacy = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', 123, 'OLD.JPG', \
                     'Trips/2024', 'ready', now(), now(), 'exif')",
        )
        .bind(home)
        .bind(legacy)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let handler = folder_handler(Arc::default());

        for (kind, data) in [
            (
                FOLDER_TRASHED,
                json!({"path": "Trips/2024", "space": two.space_a}),
            ),
            (
                FOLDER_MOVED,
                json!({"old_path": "Trips/2024", "path": "Archive/2024", "space": two.space_a}),
            ),
        ] {
            deliver(db, handler.as_ref(), &space_folder_event(home, kind, data)).await;
        }

        assert_eq!(
            asset_state(db, home, two.asset_a).await,
            Some((true, "Archive/2024".to_owned()))
        );
        assert_eq!(
            asset_state(db, home, legacy).await,
            Some((false, "Trips/2024".to_owned()))
        );
    }

    fn etag_recovery(enabled: bool, jobs: Arc<JobsRecorder>) -> Arc<dyn super::EventHandler> {
        let context = Arc::new(OnceLock::new());
        context
            .set(test_context(
                enabled,
                Arc::new(EventRecorder::default()),
                jobs,
            ))
            .unwrap();
        etag_recovery_subscriber(context).handler
    }

    const AS_MP4: &str = "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/mp4', \
         file_etag = NULL WHERE household_id = $1 AND id = $2";

    #[test]
    fn etag_recovery_lane_is_a_backfilling_snapshot_subscriber() {
        let subscriber = etag_recovery_subscriber(Arc::new(OnceLock::new()));

        assert_eq!(subscriber.name, "photos.etag.recovery.v1");
        assert!(subscriber.backfill);
        assert_eq!(subscriber.patterns, ["dev.stube.files.file.snapshot"]);
    }

    #[tokio::test]
    async fn etag_recovery_enqueues_identify_for_a_ready_mp4_without_an_etag() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = etag_recovery(true, Arc::clone(&jobs));
        let file = new_file();
        let asset = seed_ready(db, home, &file, "IMG_1.MP4", Some(AS_MP4)).await;
        let before = untouched_columns(db, home, asset).await;

        deliver(
            db,
            recovery.as_ref(),
            &identify_snapshot(home, &file, "IMG_1.MP4"),
        )
        .await;

        let (identify, others) = identify_jobs(&jobs);
        assert_eq!(
            identify.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![asset]
        );
        assert_eq!(others, 0);
        assert_eq!(untouched_columns(db, home, asset).await, before);
    }

    #[tokio::test]
    async fn etag_recovery_skips_videos_with_an_etag_pending_trashed_photos_and_quicktime() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let recovery = etag_recovery(true, Arc::clone(&jobs));
        let cases: [(&str, &str, &'static str); 6] = [
            (
                "mp4 with an etag",
                "IMG_1.MP4",
                "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/mp4', \
                 file_etag = '\"e\"' WHERE household_id = $1 AND id = $2",
            ),
            (
                "pending mp4",
                "IMG_2.MP4",
                "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/mp4', \
                 file_etag = NULL, state = 'pending' WHERE household_id = $1 AND id = $2",
            ),
            (
                "trashed mp4",
                "IMG_3.MP4",
                "UPDATE m_photos.assets SET kind = 'video', media_type = 'video/mp4', \
                 file_etag = NULL, trashed_at = now() WHERE household_id = $1 AND id = $2",
            ),
            (
                "png photo",
                "IMG_4.PNG",
                "UPDATE m_photos.assets SET file_etag = NULL WHERE household_id = $1 AND id = $2",
            ),
            (
                "quicktime stays with the identify lane",
                "IMG_5.MOV",
                "UPDATE m_photos.assets SET file_etag = NULL WHERE household_id = $1 AND id = $2",
            ),
            (
                "heic photo",
                "IMG_6.HEIC",
                "UPDATE m_photos.assets SET file_etag = NULL WHERE household_id = $1 AND id = $2",
            ),
        ];

        for (why, name, adjust) in cases {
            let file = new_file();
            seed_ready(db, home, &file, name, Some(adjust)).await;

            deliver(db, recovery.as_ref(), &identify_snapshot(home, &file, name)).await;

            assert_eq!(identify_jobs(&jobs), (Vec::new(), 0), "{why}");
        }
    }

    #[tokio::test]
    async fn folder_trash_and_restore_seed_pairing_only_in_the_events_space() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let in_a = seed_live_pair(db, home).await;
        let in_b = seed_live_pair(db, home).await;
        let space_b = Uuid::now_v7();
        let mut tx = begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET space_id = $2 WHERE id = ANY($1)")
            .bind([in_b.still, in_b.clip])
            .bind(space_b)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let handler = gated_handler(true, jobs.clone());
        let mut expected = vec![in_a.still, in_a.clip];
        expected.sort();
        let folder = Uuid::now_v7();

        for kind in [FOLDER_TRASHED, FOLDER_RESTORED] {
            jobs.0.lock().unwrap().clear();
            let data = json!({"path": "Camera", "space": Uuid::nil()});
            let event = folder_event_by(home, folder, kind, data);
            deliver(db, handler.as_ref(), &event).await;

            let mut seeds: Vec<Uuid> = pair_seeds(&jobs).into_iter().flatten().collect();
            seeds.sort();
            assert_eq!(seeds, expected, "{kind}");
        }

        let mut tx = begin(db, home).await;
        let (trashed, paired): (i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER (WHERE trashed_at IS NOT NULL), \
                    count(*) FILTER (WHERE motion_of IS NOT NULL) \
             FROM m_photos.assets WHERE space_id = $1",
        )
        .bind(space_b)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!((trashed, paired), (0, 1));
    }
}
