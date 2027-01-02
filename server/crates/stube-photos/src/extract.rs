use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Arc, OnceLock};

use serde::{Deserialize, Serialize};
use std::time::Duration;
use stube_sdk::blobs::ByteRange;
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Contributions, ModuleCtx};
use time::{PrimitiveDateTime, UtcOffset};
use uuid::Uuid;

use crate::derive::DerivePayload;
use crate::mounted::Lease;

const EXTRACT_KIND: &str = "photos.extract";
pub(crate) const HEADER_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const HEADER_LIMIT: usize = crate::meta::HEADER_BYTES;

/// The sidecar an asset imports, as `(file_id, content_version)`: the one named
/// `<file name>.xmp` first, then the lowest file id. Beside one that only fills gaps, those
/// without that mark that an account wrote come before all others; what came through an
/// upload link never gets ahead that way, and counts only for a photo from the same link. `$1` is the household and `$2` the asset. A macro
/// so the read and the write guards, also those of the derive job, splice in the same text.
macro_rules! effective_sidecar {
    () => {
        "SELECT sidecar.file_id, sidecar.content_version \
         FROM m_photos.sidecar_files AS sidecar \
         JOIN m_photos.assets AS asset \
           ON asset.household_id = sidecar.household_id AND asset.id = sidecar.asset_id \
         WHERE sidecar.household_id = $1 AND sidecar.asset_id = $2 \
           AND asset.kind = 'photo' AND sidecar.folder_path = asset.folder_path \
           AND sidecar.space_id = asset.space_id AND sidecar.space_id IS NOT NULL \
           AND (sidecar.link_id IS NULL OR sidecar.link_id = asset.link_id) \
         ORDER BY (sidecar.by_account \
                   AND sidecar.supplement_version IS DISTINCT FROM sidecar.content_version \
                   AND bool_or(sidecar.supplement_version = sidecar.content_version) OVER ()) \
                  IS TRUE DESC, \
                  (lower(sidecar.full_name) = lower(asset.file_name || '.xmp')) DESC, \
                  sidecar.file_id \
         LIMIT 1"
    };
}
pub(crate) use effective_sidecar;

/// A sidecar's file id and content version.
type SidecarIdentity = (Uuid, i64);

/// The effective sidecar of an asset as one extraction saw it.
pub(crate) struct SidecarRead {
    /// What the XMP held; `None` when there is no sidecar or it does not parse.
    metadata: Option<stube_xmp::Metadata>,
    /// Which sidecar it was, even when it does not parse; `None` when none is paired.
    identity: Option<SidecarIdentity>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct ExtractPayload {
    asset: Uuid,
    content_version: i64,
}

impl JobPayload for ExtractPayload {
    const KIND: &'static str = EXTRACT_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(EXTRACT_KIND, Arc::new(ExtractJob(context)))
            .queue("photos")
            .lease(Duration::from_secs(120))
            .max_attempts(8),
    );
}

/// Queues the extraction of an asset, or wakes the run that reads mounted folders.
pub(crate) async fn enqueue_extract(
    ctx: &ModuleCtx,
    tx: &mut stube_sdk::HouseholdTx,
    asset: Uuid,
    content_version: i64,
) -> Result<(), ErrorCode> {
    let mounted: Option<bool> = sqlx::query_scalar(
        "SELECT origin = 'external' FROM m_photos.assets WHERE household_id = $1 AND id = $2",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| error_code("photos-storage"))?;
    if mounted == Some(true) {
        return crate::mounted::enqueue(ctx, tx).await;
    }
    let request = EnqueueRequest::typed(&ExtractPayload {
        asset,
        content_version,
    })
    .map_err(|_| error_code("extract-payload"))?
    .dedup_key(format!("extract:{asset}:{content_version}"));
    ctx.jobs()
        .map_err(|_| error_code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map(|_| ())
        .map_err(|_| error_code("extract-enqueue"))
}

pub(crate) struct ExtractJob(Arc<OnceLock<ModuleCtx>>);

impl ExtractJob {
    #[cfg(test)]
    fn new(context: Arc<OnceLock<ModuleCtx>>) -> Self {
        Self(context)
    }
}

impl JobHandler for ExtractJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<ExtractPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return JobOutcome::Retry {
                    after: None,
                    code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED),
                };
            };
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::new("wrong-scope").unwrap_or(ErrorCode::PANICKED),
                };
            };
            match extract(
                ctx,
                Lease::own(&job),
                scope,
                payload.asset,
                payload.content_version,
                None,
            )
            .await
            {
                Ok(_) => JobOutcome::Done,
                Err(outcome) => outcome,
            }
        })
    }
}

#[derive(Debug)]
struct AssetRow {
    file_id: Uuid,
    file_name: String,
    kind: String,
    content_version: i64,
    file_etag: Option<String>,
}

/// Extracts one asset. The metadata write is dropped, and the job completes, when the
/// asset's effective sidecar is no longer the one this attempt read. If the asset is
/// still pending at this content version, the attempt enqueues a fresh extraction itself,
/// because not every change of the pairing enqueues one. `sidecar_read` stands in for the
/// sidecar the attempt read, so tests can run the write with an observation that has
/// since gone stale. Returns what is to be derived, which a mounted photo has no job for.
#[expect(
    clippy::too_many_lines,
    reason = "Keep the extraction's read, metadata write, events, and lease completion visible as one pipeline."
)]
pub(crate) async fn extract(
    ctx: &ModuleCtx,
    lease: Lease<'_>,
    scope: TxScope,
    asset: Uuid,
    expected_version: i64,
    sidecar_read: Option<SidecarRead>,
) -> Result<Option<DerivePayload>, JobOutcome> {
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let row = sqlx::query_as::<_, (Uuid, String, String, i64, Option<String>)>(
        "UPDATE m_photos.assets SET tried_at = now() WHERE household_id = $1 AND id = $2 \
         AND content_version = $3 AND state = 'pending' AND trashed_at IS NULL \
         AND origin = $4 \
         RETURNING file_id, file_name, kind, content_version, file_etag",
    )
    .bind(tx.household())
    .bind(asset)
    .bind(expected_version)
    .bind(lease.origin())
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| retry("database"))?;
    let Some((file_id, file_name, kind, content_version, file_etag)) = row else {
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| retry("lease-lost"))?;
        tx.commit().await.map_err(|_| retry("database"))?;
        return Ok(None);
    };
    let row = AssetRow {
        file_id,
        file_name,
        kind,
        content_version,
        file_etag,
    };
    tx.commit().await.map_err(|_| retry("database"))?;

    let file = stube_sdk::GlobalId::from_parts("files", "file", row.file_id)
        .map_err(|_| permanent("invalid-file-id"))?;
    let content = ctx.content().map_err(|_| retry("content-unavailable"))?;
    let read = content
        .read(
            &scope,
            &file,
            ByteRange::Bounded {
                first: 0,
                last: HEADER_BYTES.saturating_sub(1),
            },
        )
        .await
        .map_err(|problem| {
            if problem.status().is_server_error() {
                retry("source-unavailable")
            } else {
                permanent("source-missing")
            }
        })?;
    if row
        .file_etag
        .as_deref()
        .is_some_and(|etag| etag != read.meta.etag)
    {
        return Err(retry("source-changed"));
    }
    let etag = read.meta.etag.clone();
    let source_size = read.meta.size;
    let original = collect(read.body, HEADER_LIMIT)
        .await
        .map_err(|_| retry("source-unavailable"))?;

    let parsed = if row.kind == "video" {
        crate::meta::exif::parse(&original).ok()
    } else {
        read_exif(content, &scope, &file, &etag, source_size, &original).await?
    };
    let video = if row.kind == "video" {
        let tail = read_video_tail(content, &scope, &file, &etag, source_size).await?;
        parse_video(&original, &tail, source_size)
    } else {
        None
    };
    let embedded_xmp = embedded_xmp(asset, &original);
    let SidecarRead {
        metadata: sidecar,
        identity: observed,
    } = if let Some(read) = sidecar_read {
        read
    } else {
        load_sidecar(ctx, &scope, asset).await?
    };
    let mut tx = ctx.begin(&scope).await.map_err(|_| retry("database"))?;
    let overrides = load_overrides(&mut tx, asset)
        .await
        .map_err(|_| retry("database"))?;
    let xmp_meta = embedded_xmp.as_ref();
    let resolved = crate::meta::precedence::resolve(&crate::meta::precedence::Sources {
        overrides: overrides.as_ref(),
        sidecar: sidecar.as_ref(),
        embedded: xmp_meta,
        exif: parsed.as_ref(),
        video: video.as_ref(),
        file_name: &row.file_name,
        file_time: read.meta.modified_at.to_offset(UtcOffset::UTC),
    });
    let raster_dimensions = if row.kind == "photo" {
        // A HEIF container says the size it displays (its own rotation included, which
        // libvips applies while decoding); any other raster says its stored size, which an
        // EXIF orientation of 5 to 8 turns.
        stube_image_size::heif::display_size(&original).or_else(|| {
            stube_image_size::raster_size(&original).map(|(width, height)| {
                if resolved
                    .orientation
                    .is_some_and(|orientation| (5..=8).contains(&orientation))
                {
                    (height, width)
                } else {
                    (width, height)
                }
            })
        })
    } else {
        None
    };
    crate::sidecar::lock_pairing(&mut tx)
        .await
        .map_err(|_| retry("database"))?;
    let place = resolved
        .geo
        .map_or_default(|geo| crate::place::find(geo.latitude, geo.longitude));
    let revision: Option<i64> = sqlx::query_scalar(concat!(
        "UPDATE m_photos.assets SET file_etag = $3, taken_local = $4, taken_at = $5, \
         tz_offset_min = $6, tz_known = $7, taken_source = $8, latitude = $9, longitude = $10, \
         altitude = $11, width = $12, height = $13, orientation = $14, duration_ms = $15, description = $16, \
         camera_make = $17, camera_model = $18, lens = $19, f_number = $20, exposure_s = $21, \
         iso = $22, focal_mm = $23, rating = $24, content_identifier = $28, identifier_version = $25, \
         place_city = $29, place_region = $30, place_country = $31, place_geoname = $32, place_version = $33, exif_version = $34, revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $25 \
           AND state = 'pending' AND trashed_at IS NULL \
           AND (SELECT effective.file_id FROM (", effective_sidecar!(), ") AS effective) \
               IS NOT DISTINCT FROM $26 \
           AND (SELECT effective.content_version FROM (", effective_sidecar!(), ") AS effective) \
               IS NOT DISTINCT FROM $27 \
         RETURNING revision"),
    )
    .bind(tx.household())
    .bind(asset)
    .bind(&etag)
    .bind(resolved.taken.local)
    .bind(resolved.taken.instant())
    .bind(resolved.taken.offset.map(UtcOffset::whole_minutes))
    .bind(resolved.taken.tz_known())
    .bind(resolved.taken.source.as_str())
    .bind(resolved.geo.map(|geo| geo.latitude))
    .bind(resolved.geo.map(|geo| geo.longitude))
    .bind(resolved.geo.and_then(|geo| geo.altitude).and_then(to_f32))
    .bind(
        resolved
            .width
            .and_then(|value| i32::try_from(value).ok())
            .or_else(|| raster_dimensions.and_then(|(width, _)| i32::try_from(width).ok())),
    )
    .bind(
        resolved
            .height
            .and_then(|value| i32::try_from(value).ok())
            .or_else(|| raster_dimensions.and_then(|(_, height)| i32::try_from(height).ok())),
    )
    .bind(
        resolved
            .orientation
            .map(i16::try_from)
            .transpose()
            .ok()
            .flatten(),
    )
    .bind(
        video
            .as_ref()
            .and_then(|meta| meta.duration_ms)
            .and_then(|value| i32::try_from(value).ok()),
    )
    .bind(resolved.description)
    .bind(parsed.as_ref().and_then(|meta| meta.make.as_deref()))
    .bind(parsed.as_ref().and_then(|meta| meta.model.as_deref()))
    .bind(parsed.as_ref().and_then(|meta| meta.lens.as_deref()))
    .bind(
        parsed
            .as_ref()
            .and_then(|meta| meta.f_number)
            .and_then(to_f32),
    )
    .bind(
        parsed
            .as_ref()
            .and_then(|meta| meta.exposure_s)
            .and_then(to_f32),
    )
    .bind(
        parsed
            .as_ref()
            .and_then(|meta| meta.iso)
            .and_then(|value| i32::try_from(value).ok()),
    )
    .bind(
        parsed
            .as_ref()
            .and_then(|meta| meta.focal_mm)
            .and_then(to_f32),
    )
    .bind(
        sidecar
            .as_ref()
            .and_then(|metadata| metadata.rating)
            .or_else(|| embedded_xmp.as_ref().and_then(|metadata| metadata.rating))
            .map(i16::from),
    )
    .bind(expected_version)
    .bind(observed.map(|(file, _)| file))
    .bind(observed.map(|(_, version)| version))
    .bind(
        parsed
            .as_ref()
            .and_then(|meta| meta.content_identifier.as_deref())
            .or_else(|| {
                video
                    .as_ref()
                    .and_then(|meta| meta.content_identifier.as_deref())
            }),
    )
    .bind(place.city)
    .bind(place.region)
    .bind(place.country)
    .bind(place.geoname)
    .bind(crate::place::VERSION)
    .bind(crate::reread::VERSION)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| retry("database"))?;
    let Some(revision) = revision else {
        let still_pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2 AND content_version = $3 \
               AND state = 'pending' AND trashed_at IS NULL)",
        )
        .bind(tx.household())
        .bind(asset)
        .bind(expected_version)
        .fetch_one(tx.conn())
        .await
        .map_err(|_| retry("database"))?;
        if still_pending {
            enqueue_extract(ctx, &mut tx, asset, expected_version)
                .await
                .map_err(|_| retry("extract-enqueue"))?;
        }
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| retry("lease-lost"))?;
        tx.commit().await.map_err(|_| retry("database"))?;
        return Ok(None);
    };
    let derive = DerivePayload {
        asset,
        content_version: row.content_version,
        sidecar_file_id: observed.map(|(file, _)| file),
        sidecar_content_version: observed.map(|(_, version)| version),
    };
    if !lease.mounted {
        let request = EnqueueRequest::typed(&derive)
            .map_err(|_| retry("derive-payload"))?
            .dedup_key(format!(
                "derive:{asset}:{}:{etag}:{}:{}",
                row.content_version,
                observed.map_or_default(|(f, _)| f.to_string()),
                observed.map_or(0, |(_, v)| v),
            ));
        ctx.jobs()
            .map_err(|_| retry("jobs-unavailable"))?
            .enqueue(&mut tx, request)
            .await
            .map_err(|_| retry("derive-enqueue"))?;
    }
    let subject = stube_sdk::GlobalId::from_parts("photos", "asset", asset)
        .map_err(|_| permanent("invalid-asset-id"))?;
    ctx.events()
        .map_err(|_| retry("events-unavailable"))?
        .publish(
            &mut tx,
            NewEvent::new(
                "dev.stube.photos.asset.updated",
                subject,
                serde_json::json!({"revision": revision, "change": "metadata"}).to_string(),
            )
            .subject_version(revision),
        )
        .await
        .map_err(|_| retry("event-publish"))?;
    lease
        .complete_in(&mut tx)
        .await
        .map_err(|_| retry("lease-lost"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    Ok(Some(derive))
}

pub(crate) async fn collect(
    mut stream: stube_sdk::blobs::ByteStream,
    limit: usize,
) -> Result<Vec<u8>, io::Error> {
    use futures_util::StreamExt as _;

    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk?;
        if bytes.len().saturating_add(chunk.len()) > limit {
            bytes.extend_from_slice(&chunk[..limit.saturating_sub(bytes.len())]);
            break;
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// The EXIF of an image of `source_size` bytes that begins with `head`. A HEIF image may keep it
/// after the picture: then exactly the bytes its container names are read too. `etag` is the head
/// read's, and another version restarts the job.
pub(crate) async fn read_exif(
    content: &dyn stube_sdk::content::Content,
    scope: &TxScope,
    file: &stube_sdk::GlobalId,
    etag: &str,
    source_size: u64,
    head: &[u8],
) -> Result<Option<crate::meta::exif::ExifMeta>, JobOutcome> {
    if let Ok(meta) = crate::meta::exif::parse(head) {
        return Ok(Some(meta));
    }
    let Some(place) = crate::meta::exif::beyond(head).filter(|place| place.end <= source_size)
    else {
        return Ok(None);
    };
    let range = ByteRange::Bounded {
        first: place.start,
        last: place.end - 1,
    };
    let item = read_more(content, scope, file, etag, range).await?;
    Ok(crate::meta::exif::parse_item(&item))
}

/// The last [`HEADER_BYTES`] of a video of `source_size` bytes, where an MP4 may keep its
/// `moov`; empty when the head already covers the file. `etag` is the head read's, and a
/// tail of another version restarts the job.
pub(crate) async fn read_video_tail(
    content: &dyn stube_sdk::content::Content,
    scope: &TxScope,
    file: &stube_sdk::GlobalId,
    etag: &str,
    source_size: u64,
) -> Result<Vec<u8>, JobOutcome> {
    if source_size <= HEADER_BYTES {
        return Ok(Vec::new());
    }
    let range = ByteRange::Bounded {
        first: source_size.saturating_sub(HEADER_BYTES),
        last: source_size.saturating_sub(1),
    };
    read_more(content, scope, file, etag, range).await
}

/// At most [`HEADER_LIMIT`] bytes of `range`, of the version of `file` that `etag` names.
async fn read_more(
    content: &dyn stube_sdk::content::Content,
    scope: &TxScope,
    file: &stube_sdk::GlobalId,
    etag: &str,
    range: ByteRange,
) -> Result<Vec<u8>, JobOutcome> {
    let read = content.read(scope, file, range).await.map_err(|problem| {
        if problem.status().is_server_error() {
            retry("source-unavailable")
        } else {
            retry("source-changed")
        }
    })?;
    if read.meta.etag != etag {
        return Err(retry("source-changed"));
    }
    collect(read.body, HEADER_LIMIT)
        .await
        .map_err(|_| retry("source-unavailable"))
}

/// A video's metadata from its head and tail.
pub(crate) fn parse_video(
    head: &[u8],
    tail: &[u8],
    size: u64,
) -> Option<crate::meta::video::VideoMeta> {
    crate::meta::video::parse(RangedMedia {
        head,
        tail,
        size,
        position: 0,
    })
    .ok()
}

/// A bounded view of a media file: its first and last 4 MiB with a sparse gap.
/// Container parsers seek over media payloads to reach metadata near EOF.
struct RangedMedia<'a> {
    head: &'a [u8],
    tail: &'a [u8],
    size: u64,
    position: u64,
}

impl Read for RangedMedia<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() || self.position >= self.size {
            return Ok(0);
        }
        let tail_len = u64::try_from(self.tail.len()).unwrap_or(u64::MAX);
        let head_len = u64::try_from(self.head.len()).unwrap_or(u64::MAX);
        let tail_start = self.size.saturating_sub(tail_len);
        if self.position < head_len {
            let start = usize::try_from(self.position).map_err(io::Error::other)?;
            let count = buffer.len().min(self.head.len() - start);
            buffer[..count].copy_from_slice(&self.head[start..start + count]);
            self.position += u64::try_from(count).unwrap_or(u64::MAX);
            return Ok(count);
        }
        if self.position >= tail_start {
            let start = usize::try_from(self.position - tail_start).map_err(io::Error::other)?;
            let count = buffer.len().min(self.tail.len() - start);
            buffer[..count].copy_from_slice(&self.tail[start..start + count]);
            self.position += u64::try_from(count).unwrap_or(u64::MAX);
            return Ok(count);
        }
        let gap_end = tail_start.min(self.size);
        let count = buffer
            .len()
            .min(usize::try_from(gap_end - self.position).unwrap_or(usize::MAX));
        buffer[..count].fill(0);
        self.position += u64::try_from(count).unwrap_or(u64::MAX);
        Ok(count)
    }
}

impl Seek for RangedMedia<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let (base, offset) = match from {
            SeekFrom::Start(position) => {
                self.position = position;
                return Ok(position);
            }
            SeekFrom::Current(offset) => (i128::from(self.position), i128::from(offset)),
            SeekFrom::End(offset) => (i128::from(self.size), i128::from(offset)),
        };
        let position = base
            .checked_add(offset)
            .filter(|position| *position >= 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before start"))?;
        self.position = u64::try_from(position)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        Ok(self.position)
    }
}

/// What the member set by hand on `asset`.
pub(crate) async fn load_overrides(
    tx: &mut stube_sdk::HouseholdTx,
    asset: Uuid,
) -> Result<Option<crate::meta::precedence::Overrides>, sqlx::Error> {
    let override_row = sqlx::query_as::<
        _,
        (
            Option<String>,
            Option<PrimitiveDateTime>,
            Option<i16>,
            Option<f64>,
            Option<f64>,
            bool,
        ),
    >(
        "SELECT description, taken_local, tz_offset_min, latitude, longitude, location_cleared \
         FROM m_photos.asset_overrides WHERE household_id = $1 AND asset_id = $2",
    )
    .bind(tx.household())
    .bind(asset)
    .fetch_optional(tx.conn())
    .await?;
    Ok(override_row.map(
        |(description, taken_local, tz_offset_min, latitude, longitude, location_cleared)| {
            crate::meta::precedence::Overrides {
                description,
                taken_local,
                tz_offset_min,
                location: latitude.zip(longitude).and_then(|(latitude, longitude)| {
                    crate::meta::Geo::checked(latitude, longitude, None)
                }),
                location_cleared,
            }
        },
    ))
}

/// The effective sidecar. A file with the supplement mark is remembered as such, which may
/// put another one before it; that one is read then.
async fn load_sidecar(
    ctx: &ModuleCtx,
    scope: &TxScope,
    asset: Uuid,
) -> Result<SidecarRead, JobOutcome> {
    loop {
        let read = read_sidecar(ctx, scope, asset).await?;
        let (Some((file, version)), Some(true)) = (
            read.identity,
            read.metadata.as_ref().map(|metadata| metadata.supplement),
        ) else {
            return Ok(read);
        };
        let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
        crate::sidecar::lock_pairing(&mut tx)
            .await
            .map_err(|_| retry("database"))?;
        let marked = sqlx::query(
            "UPDATE m_photos.sidecar_files SET supplement_version = content_version \
             WHERE household_id = $1 AND file_id = $2 AND content_version = $3 \
               AND supplement_version IS DISTINCT FROM content_version",
        )
        .bind(tx.household())
        .bind(file)
        .bind(version)
        .execute(tx.conn())
        .await
        .map_err(|_| retry("database"))?
        .rows_affected();
        tx.commit().await.map_err(|_| retry("database"))?;
        if marked == 0 {
            return Ok(read);
        }
    }
}

async fn read_sidecar(
    ctx: &ModuleCtx,
    scope: &TxScope,
    asset: Uuid,
) -> Result<SidecarRead, JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|_| retry("database"))?;
    let identity: Option<SidecarIdentity> = sqlx::query_as(effective_sidecar!())
        .bind(tx.household())
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| retry("database"))?;
    tx.commit().await.map_err(|_| retry("database"))?;
    let Some((file_id, _)) = identity else {
        return Ok(SidecarRead {
            metadata: None,
            identity: None,
        });
    };
    let file = stube_sdk::GlobalId::from_parts("files", "file", file_id)
        .map_err(|_| permanent("invalid-sidecar-id"))?;
    let read = ctx
        .content()
        .map_err(|_| retry("content-unavailable"))?
        .read(
            scope,
            &file,
            ByteRange::Bounded {
                first: 0,
                last: 1 << 20,
            },
        )
        .await
        .map_err(|problem| {
            if problem.status().is_server_error() {
                retry("sidecar-unavailable")
            } else {
                retry("sidecar-missing")
            }
        })?;
    let bytes = collect(read.body, 1 << 20)
        .await
        .map_err(|_| retry("sidecar-unavailable"))?;
    Ok(SidecarRead {
        metadata: stube_xmp::parse(&bytes).ok(),
        identity,
    })
}

/// What the XMP packet inside a file states. One that cannot be read counts as none; the
/// log says so without a word from the file.
fn embedded_xmp(asset: Uuid, bytes: &[u8]) -> Option<stube_xmp::Metadata> {
    stube_xmp::embedded(bytes)?
        .inspect_err(|error| {
            tracing::warn!(%asset, reason = error.kind(), "embedded XMP not read");
        })
        .ok()
}

pub(crate) fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

pub(crate) fn permanent(code: &'static str) -> JobOutcome {
    JobOutcome::Permanent {
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

pub(crate) fn to_f32(value: f64) -> Option<f32> {
    if value.is_finite() && value.abs() <= f64::from(f32::MAX) {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "The finite, in-range check above bounds the database's f32 conversion."
        )]
        let value = value as f32;
        Some(value)
    } else {
        None
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;
    use std::io::Cursor;
    use std::path::Path;
    use std::sync::{Arc, Mutex, OnceLock};

    use bytes::Bytes;
    use futures_util::StreamExt;
    use image::{ImageFormat, RgbImage};
    use serde_json::json;
    use stube_db::ModuleTxSource;
    use stube_sdk::Principal;
    use stube_sdk::blobs::{
        BlobError, BlobHash, BlobMeta, BlobRead, Blobs, ByteRange, ByteStream, Grant, PutReceipt,
    };
    use stube_sdk::content::{Content, ContentMeta, ContentRead};
    use stube_sdk::contributions::collect;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{EventId, Events, NewEvent};
    use stube_sdk::jobs::{
        EnqueueRequest, JobCtx, JobError, JobHandler, JobId, JobOutcome, Jobs, ScheduleId,
        ScheduleRequest,
    };
    use stube_sdk::scope::{HouseholdTx, TxScope};
    use stube_sdk::scratch::{Scratch, ScratchError, ScratchFile, ScratchUsage};
    use stube_sdk::{
        BoxFuture, Capability, GlobalId, Manifest, Module as _, ModuleCtx, Problem, TxSource,
    };
    use time::{OffsetDateTime, PrimitiveDateTime};
    use uuid::Uuid;

    use super::{ExtractJob, ExtractPayload, HEADER_BYTES, JobKind, RangedMedia, embedded_xmp};
    use crate::mounted::Lease;
    use crate::test_support::{household, migrated};

    #[test]
    fn derive_job_kind_is_contributed() {
        let manifest = crate::manifest::manifest();
        let mut registry = stube_sdk::Registry::default();
        for capability in manifest.capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos::default()))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let validators = crate::test_support::unchecked_validators();
        let collected = collect(&order, &validators).unwrap();

        assert!(
            collected
                .contributions
                .get::<JobKind>()
                .any(|(_, kind)| kind.kind == "photos.derive")
        );
        let (_, again) = collected
            .contributions
            .get::<JobKind>()
            .find(|(_, kind)| kind.kind == "photos.derive.again")
            .expect("the recovery's kind is contributed");
        assert_eq!((again.queue.as_ref(), again.priority), ("photos", -1));
    }

    // The tests below run the real decoders through the real sandbox launcher, so they need
    // a Linux kernel with Landlock, the server image's libvips and ffmpeg, and a PostgreSQL with
    // pgvector. Nothing runs them by default. To repeat them in a container of the server image:
    //
    //   1. Build the test binary and the launcher in a `rust:<stable version>-trixie` container
    //      with the repository mounted read-only and `CARGO_TARGET_DIR` (and `CARGO_HOME`)
    //      pointing at writable folders:
    //      `cargo test --locked -p stube-photos --lib --no-run` and
    //      `cargo build --locked -p stube-photos-sandbox`; copy both out of the target folder.
    //   2. Start `pgvector/pgvector:pg16` on a Docker network and note its admin URL.
    //   3. Run the test binary in `ghcr.io/cedricziel/stube:edge` (entrypoint overridden, user
    //      10001) on that network with `STUBE_TEST_DATABASE_URL=<admin URL>`,
    //      `STUBE_PHOTOS_SANDBOX=<path of the launcher>`, passing `--include-ignored derive_worker`
    //      to the test binary itself (no `--` before it).
    //
    // Remove the containers, volumes and network afterwards.
    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_persists_decodable_thumbnail_for_pending_photo() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let original = include_bytes!("../testdata/derive-worker.jpg").to_vec();
        let (asset, _) = insert_asset(
            db,
            home,
            Some("etag-v1"),
            "application/octet-stream",
            "IMG_1.jpg",
            original.len(),
        )
        .await;
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET width = 32, height = 24 WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let ctx = context_with_blobs(
            db,
            original,
            Arc::new(JobsRecorder::default()),
            Arc::new(EventRecorder::default()),
            Arc::new(MemoryBlobs::default()),
        );
        let derive_handler = registered_derive_handler(ctx.clone());
        let outcome = derive_handler
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.derive",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                serde_json::to_string(&json!({"asset": asset, "content_version": 1})).unwrap(),
            )
            .await;
        assert_eq!(
            outcome,
            JobOutcome::Done,
            "pending photo derivation must finish"
        );

        assert_pending_photo_thumbnail(&ctx, db, home, asset).await;
        assert_failed_photo_retries(&derive_handler, db, home, asset).await;
    }

    /// Delivers the file's snapshot to the recovery of failed HEIC photos and runs the job it
    /// queues, if any, on `content`.
    async fn recover_heic(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        content: &[u8],
    ) -> (ModuleCtx, Option<JobOutcome>) {
        let jobs = Arc::new(JobsRecorder::default());
        let ctx = context_with_blobs(
            db,
            content.to_vec(),
            Arc::clone(&jobs),
            Arc::new(EventRecorder::default()),
            Arc::new(MemoryBlobs::default()),
        );
        let module = Arc::new(OnceLock::new());
        module.set(ctx.clone()).unwrap();
        let recovery = crate::ingest::heic_decode_recovery_subscriber(module).handler;
        let event = crate::ingest::tests::identify_snapshot(home, file, "IMG_1.HEIC");
        crate::ingest::tests::deliver(db, recovery.as_ref(), &event).await;
        let Some(job) = jobs.0.lock().unwrap().pop() else {
            return (ctx, None);
        };
        assert_eq!(job.kind, "photos.derive.again");
        let control = Arc::new(JobControl);
        let job_ctx = JobCtx::new(JobId::new(), &job.kind, Some(home), 1, control);
        let handler = registered_derive_handler(ctx.clone());
        let outcome = handler.run(job_ctx, job.payload).await;
        (ctx, Some(outcome))
    }

    /// A HEIC photo of 7008 by 4672 pixels, stored as `media_type`, that failed to decode.
    async fn insert_failed_heic(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        media_type: &str,
        size: usize,
    ) -> (Uuid, GlobalId) {
        let (asset, file) =
            insert_asset(db, home, Some("etag-v1"), media_type, "IMG_1.HEIC", size).await;
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET width = 7008, height = 4672, state = 'failed', \
             error_code = 'decode-failed' WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (asset, file)
    }

    const TILES: &[u8] = include_bytes!("../../stube-thumbnails/testdata/tiles.heic");

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_gives_a_failed_heic_its_preview_after_the_recovery() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for media_type in ["image/heic", "application/octet-stream"] {
            let (asset, file) = insert_failed_heic(db, home, media_type, TILES.len()).await;

            let (ctx, outcome) = recover_heic(db, home, &file, TILES).await;

            assert_eq!(outcome, Some(JobOutcome::Done), "{media_type}");
            assert_pending_photo_thumbnail(&ctx, db, home, asset).await;
            let (_, again) = recover_heic(db, home, &file, TILES).await;
            assert_eq!(again, None, "a second delivery of {media_type}");
        }
    }

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_fails_a_broken_heic_once_more_after_the_recovery() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        // Some decoders draw what they can of a picture that ends early; without the boxes
        // after the file type there is none.
        let mut broken = TILES.to_vec();
        broken[28..].fill(0);
        let (asset, file) = insert_failed_heic(db, home, "image/heic", broken.len()).await;

        let (_, outcome) = recover_heic(db, home, &file, &broken).await;

        let Some(JobOutcome::Permanent { code }) = outcome else {
            panic!("a broken photo fails for good: {outcome:?}");
        };
        assert_eq!(code.as_str(), "decode-failed");
        let mut tx = crate::test_support::begin(db, home).await;
        let state: (String, Option<String>) = sqlx::query_as(
            "SELECT state, error_code FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            state,
            ("failed".to_owned(), Some("decode-failed".to_owned()))
        );
    }

    /// `jpeg` with everything a camera and a person write into a photo, each value holding
    /// `SECRET`: description, camera, author and position in EXIF, then XMP and a comment.
    fn with_private_metadata(jpeg: &[u8]) -> Vec<u8> {
        let texts: [(u16, &str); 4] = [
            (0x010E, "SECRETCAPTION\0"),
            (0x010F, "SECRETMAKE\0"),
            (0x0110, "SECRETCAMERA\0"),
            (0x013B, "SECRETAUTHOR\0"),
        ];
        let entry = |tag: u16, kind: u16, count: u32, value: u32| {
            [
                &tag.to_le_bytes()[..],
                &kind.to_le_bytes(),
                &count.to_le_bytes(),
                &value.to_le_bytes(),
            ]
            .concat()
        };
        // The header, then IFD0 with its entries, its texts and the GPS directory.
        let entries = texts.len() + 1;
        let mut at = u32::try_from(8 + 2 + entries * 12 + 4).unwrap();
        let mut tiff = b"II*\0\x08\0\0\0".to_vec();
        tiff.extend(u16::try_from(entries).unwrap().to_le_bytes());
        for (tag, text) in texts {
            let length = u32::try_from(text.len()).unwrap();
            tiff.extend(entry(tag, 2, length, at));
            at += length;
        }
        tiff.extend(entry(0x8825, 4, 1, at));
        tiff.extend(0_u32.to_le_bytes());
        for (_, text) in texts {
            tiff.extend(text.as_bytes());
        }
        tiff.extend(2_u16.to_le_bytes());
        tiff.extend(entry(1, 2, 2, u32::from(b'N')));
        tiff.extend(entry(2, 5, 3, at + 2 + 2 * 12 + 4));
        tiff.extend(0_u32.to_le_bytes());
        for degrees in [48_u32, 8, 12] {
            tiff.extend(degrees.to_le_bytes());
            tiff.extend(1_u32.to_le_bytes());
        }
        let segment = |marker: u8, body: &[u8]| {
            let length = u16::try_from(body.len() + 2).unwrap();
            [&[0xFF, marker][..], &length.to_be_bytes(), body].concat()
        };
        let mut out = jpeg[..2].to_vec();
        out.extend(segment(0xE1, &[&b"Exif\0\0"[..], &tiff].concat()));
        out.extend(segment(
            0xE1,
            b"http://ns.adobe.com/xap/1.0/\0<x:xmpmeta>SECRETXMP</x:xmpmeta>",
        ));
        out.extend(segment(0xFE, b"SECRETCOMMENT"));
        out.extend(&jpeg[2..]);
        out
    }

    /// Which of the marks of [`with_private_metadata`] `bytes` hold, and whether an EXIF or XMP
    /// block is there at all, which is where the position would be.
    fn private_marks(bytes: &[u8]) -> Vec<&'static str> {
        [
            "SECRETCAPTION",
            "SECRETMAKE",
            "SECRETCAMERA",
            "SECRETAUTHOR",
            "SECRETXMP",
            "SECRETCOMMENT",
            "Exif",
            "EXIF",
            "xmpmeta",
        ]
        .into_iter()
        .filter(|mark| {
            bytes
                .windows(mark.len())
                .any(|window| window == mark.as_bytes())
        })
        .collect()
    }

    /// What a share link serves is a derivative and nothing else, so none of them may hold
    /// anything the original says about the photo.
    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_leaves_no_private_metadata_in_any_derivative() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        // Larger than a thumbnail, so thumbnail and preview are two pictures and two blobs.
        let picture = RgbImage::from_fn(640, 480, |x, y| {
            image::Rgb([x, y, x + y].map(|value| value.to_le_bytes()[0]))
        });
        let mut jpeg = Vec::new();
        picture
            .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
            .unwrap();
        let original = with_private_metadata(&jpeg);
        // The control: the marks are in the original, and the search for them finds them.
        assert_eq!(
            private_marks(&original),
            [
                "SECRETCAPTION",
                "SECRETMAKE",
                "SECRETCAMERA",
                "SECRETAUTHOR",
                "SECRETXMP",
                "SECRETCOMMENT",
                "Exif",
                "xmpmeta",
            ]
        );
        let (asset, _) = insert_asset(
            db,
            home,
            Some("etag-v1"),
            "image/jpeg",
            "IMG_1.jpg",
            original.len(),
        )
        .await;
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET width = 640, height = 480 WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let blobs = Arc::new(MemoryBlobs::default());
        // Every format a derivative can be stored in.
        let mut config = crate::test_support::pairing_off();
        config["derivatives"] = json!({"extra_formats": ["avif", "webp", "jpeg"]});
        let ctx = context_with_config(
            config,
            db,
            Arc::new(FixtureContent {
                bytes: original,
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            }),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            Arc::new(JobsRecorder::default()),
            Arc::new(EventRecorder::default()),
            Arc::<MemoryBlobs>::clone(&blobs),
        );
        let job = JobCtx::new(
            JobId::new(),
            "photos.derive",
            Some(home),
            1,
            Arc::new(JobControl),
        );
        let payload = json!({"asset": asset, "content_version": 1}).to_string();

        let outcome = registered_derive_handler(ctx).run(job, payload).await;

        assert_eq!(outcome, JobOutcome::Done);
        let stored: Vec<_> = blobs.0.lock().unwrap().values().cloned().collect();
        // A thumbnail and a preview, each as WebP, JPEG and AVIF.
        assert_eq!(stored.len(), 6);
        for bytes in &stored {
            let kind = bytes.get(..12).unwrap_or_default();
            assert_eq!(private_marks(bytes), [""; 0], "{kind:?}");
        }
        // By its first bytes: libvips strips a JPEG's JFIF block with the rest.
        let count = |at: usize, mark: &[u8]| {
            stored
                .iter()
                .filter(|bytes| bytes.get(at..at + mark.len()) == Some(mark))
                .count()
        };
        assert_eq!(
            (
                count(8, b"WEBP"),
                count(0, &[0xFF, 0xD8, 0xFF]),
                count(4, b"ftypavif")
            ),
            (2, 2, 2)
        );
    }

    /// A PNG of 640 by 480 pixels with a grid of thin lines, or one filled with `behind`.
    fn drawing(line: [u8; 4], behind: [u8; 4]) -> Vec<u8> {
        let picture = image::RgbaImage::from_fn(640, 480, |x, y| {
            let drawn = x % 64 >= 62 || y % 48 >= 46;
            image::Rgba(if drawn { line } else { behind })
        });
        let mut png = Vec::new();
        picture
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        png
    }

    /// A photo of 640 by 480 pixels that waits for its pictures, and what its job runs in.
    async fn pending_png(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        png: Vec<u8>,
        config: serde_json::Value,
    ) -> (
        Uuid,
        GlobalId,
        ModuleCtx,
        Arc<MemoryBlobs>,
        Arc<JobsRecorder>,
    ) {
        let (asset, file) = insert_asset(
            db,
            home,
            Some("etag-v1"),
            "image/png",
            "Plan.png",
            png.len(),
        )
        .await;
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET width = 640, height = 480 WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let blobs = Arc::new(MemoryBlobs::default());
        let jobs = Arc::new(JobsRecorder::default());
        let ctx = context_with_config(
            config,
            db,
            Arc::new(FixtureContent {
                bytes: png,
                etag: "etag-v1".to_owned(),
                media_type: "image/png".to_owned(),
                offline: false,
                sidecars: vec![],
            }),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            Arc::clone(&jobs),
            Arc::new(EventRecorder::default()),
            Arc::<MemoryBlobs>::clone(&blobs),
        );
        (asset, file, ctx, blobs, jobs)
    }

    async fn run_derive(
        ctx: &ModuleCtx,
        home: stube_sdk::HouseholdId,
        kind: &str,
        payload: String,
    ) -> JobOutcome {
        let job = JobCtx::new(JobId::new(), kind, Some(home), 1, Arc::new(JobControl));
        registered_derive_handler(ctx.clone())
            .run(job, payload)
            .await
    }

    /// Every picture made of `png`, in every format, and the photo's placeholder.
    async fn derive_png(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        png: Vec<u8>,
    ) -> (Vec<Bytes>, Vec<u8>) {
        let mut config = crate::test_support::pairing_off();
        config["derivatives"] = json!({"extra_formats": ["avif", "webp", "jpeg"]});
        let (asset, _, ctx, blobs, _) = pending_png(db, home, png, config).await;
        let payload = json!({"asset": asset, "content_version": 1}).to_string();
        let outcome = run_derive(&ctx, home, "photos.derive", payload).await;
        assert_eq!(outcome, JobOutcome::Done);
        let mut tx = crate::test_support::begin(db, home).await;
        let placeholder: Vec<u8> = sqlx::query_scalar(
            "SELECT thumbhash FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let stored = blobs.0.lock().unwrap().values().cloned().collect();
        (stored, placeholder)
    }

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_puts_one_ground_under_every_picture_of_a_drawing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (black, white) = ([0, 0, 0, 255], [255, 255, 255, 255]);
        for (name, line, behind, ground) in [
            ("dark lines", black, [0; 4], 255_u8),
            ("light lines", white, [0; 4], 0),
            (
                "opaque, with an alpha channel",
                black,
                [90, 90, 90, 255],
                90,
            ),
        ] {
            let (stored, placeholder) = derive_png(db, home, drawing(line, behind)).await;

            // A thumbnail and a preview, each as WebP, JPEG and AVIF.
            assert_eq!(stored.len(), 6, "{name}");
            let mut seen = 0;
            for bytes in &stored {
                if bytes.get(4..12) == Some(b"ftypavif") {
                    let alpha = b"auxiliary:alpha";
                    let has_alpha = bytes.windows(alpha.len()).any(|part| part == alpha);
                    // An opaque photo keeps the channel it came with.
                    assert_eq!(has_alpha, behind[3] == 255, "{name}: the AVIF");
                    continue;
                }
                let picture = image::load_from_memory(bytes).unwrap();
                assert!(!picture.color().has_alpha(), "{name}");
                // The middle of the first field of the grid.
                let (x, y) = (picture.width() / 20, picture.height() / 20);
                let image::Rgb(found) = *picture.to_rgb8().get_pixel(x, y);
                assert!(
                    found.iter().all(|value| value.abs_diff(ground) <= 6),
                    "{name}: {found:?}"
                );
                seen += 1;
            }
            assert_eq!(seen, 4, "{name}");
            assert_eq!(
                placeholder[2] & 0x80,
                0,
                "{name}: the placeholder is opaque"
            );
        }
    }

    /// What people see of a photo: state, revision, placeholder and the hash of each picture.
    type Seen = (String, i64, Vec<u8>, Vec<String>);

    async fn seen(db: &stube_db::Db, home: stube_sdk::HouseholdId, asset: Uuid) -> Seen {
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query_as(
            "SELECT state, revision, thumbhash, ARRAY(SELECT blob_hash FROM m_photos.derivatives d \
               WHERE d.household_id = a.household_id AND d.asset_id = a.id ORDER BY variant) \
             FROM m_photos.assets a WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    /// Finishes the photo as a server did before transparent parts got a ground.
    async fn finish_without_ground(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> Seen {
        let clear: Vec<u8> = (0..75)
            .flat_map(|y| [if y == 20 { [0, 0, 0, 255] } else { [0; 4] }; 100])
            .flatten()
            .collect();
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'ready', thumbhash = $3 \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .bind(thumbhash::rgba_to_thumb_hash(100, 75, &clear))
        .execute(tx.conn())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.derivatives \
             (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
             VALUES ($1, $2, 'thumb', 'webp', repeat('a', 64), 512, 384, 9), \
                    ($1, $2, 'preview', 'jpeg', repeat('b', 64), 640, 480, 9)",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        seen(db, home, asset).await
    }

    /// Delivers the file's snapshot to the lane for transparent photos, and the job it queued.
    async fn remake_job(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file: &GlobalId,
        ctx: &ModuleCtx,
        jobs: &JobsRecorder,
    ) -> Option<EnqueueRequest> {
        let module = Arc::new(OnceLock::new());
        module.set(ctx.clone()).unwrap();
        let lane = crate::ingest::transparent_recovery_subscriber(module).handler;
        let event = crate::ingest::tests::identify_snapshot(home, file, "Plan.png");
        crate::ingest::tests::deliver(db, lane.as_ref(), &event).await;
        jobs.0.lock().unwrap().pop()
    }

    #[tokio::test]
    async fn a_photo_whose_pictures_cannot_be_made_again_keeps_the_old_ones() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let png = drawing([0, 0, 0, 255], [0; 4]);
        let mut config = crate::test_support::pairing_off();
        config["vips_path"] = json!("/nowhere/vips");
        let (asset, file, ctx, _, jobs) = pending_png(db, home, png, config).await;
        let before = finish_without_ground(db, home, asset).await;

        let job = remake_job(db, home, &file, &ctx, &jobs).await.unwrap();
        assert_eq!(seen(db, home, asset).await, before, "while it waits");
        let outcome = run_derive(&ctx, home, &job.kind, job.payload).await;

        let JobOutcome::Permanent { code } = outcome else {
            panic!("it is not tried again: {outcome:?}");
        };
        assert_eq!(code.as_str(), "unsupported-format");
        assert_eq!(seen(db, home, asset).await, before);
        assert!(jobs.0.lock().unwrap().is_empty(), "no further job");
    }

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_makes_the_pictures_of_a_transparent_photo_again_once() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for line in [[0, 0, 0, 255], [255; 4]] {
            let config = crate::test_support::pairing_off();
            let png = drawing(line, [0; 4]);
            let (asset, file, ctx, _, jobs) = pending_png(db, home, png, config).await;
            let before = finish_without_ground(db, home, asset).await;

            let job = remake_job(db, home, &file, &ctx, &jobs).await.unwrap();
            assert_eq!(seen(db, home, asset).await, before, "while it waits");
            let outcome = run_derive(&ctx, home, &job.kind, job.payload).await;

            assert_eq!(outcome, JobOutcome::Done);
            let (state, revision, placeholder, pictures) = seen(db, home, asset).await;
            assert_eq!((state.as_str(), revision), ("ready", before.1 + 1));
            assert_eq!(placeholder[2] & 0x80, 0, "the placeholder is opaque");
            assert_eq!(pictures.len(), 2);
            assert!(pictures.iter().all(|hash| !before.3.contains(hash)));
            // Making them queued the search for a Live Photo's film.
            jobs.0.lock().unwrap().clear();
            let again = remake_job(db, home, &file, &ctx, &jobs).await;
            assert!(again.is_none(), "a second delivery");
        }
    }

    async fn assert_pending_photo_thumbnail(
        ctx: &ModuleCtx,
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) {
        let scope = TxScope::for_job(home, "photos.test");
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let state: String = sqlx::query_scalar(
            "SELECT state FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let thumbnail: (String, i32, i32, i64, String) = sqlx::query_as(
            "SELECT format, width, height, bytes, blob_hash FROM m_photos.derivatives \
             WHERE household_id = $1 AND asset_id = $2 AND variant = 'thumb'",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(state, "ready");
        assert_eq!(thumbnail.0, "webp");
        assert!(thumbnail.1 > 0 && thumbnail.2 > 0);
        assert!(thumbnail.3 > 0);

        let owner = GlobalId::from_parts("photos", "asset", asset).unwrap();
        let hash = thumbnail.4.parse::<BlobHash>().unwrap();
        let read = ctx
            .blobs()
            .unwrap()
            .read(&scope, &owner, &hash, ByteRange::Full)
            .await
            .unwrap();
        let mut body = Vec::new();
        let mut stream = read.body;
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.unwrap());
        }
        let decoded = image::load_from_memory(&body).expect("stored thumbnail decodes");
        assert_eq!(
            Some((decoded.width(), decoded.height())),
            expected_dimensions(thumbnail.1, thumbnail.2)
        );
    }

    async fn assert_failed_photo_retries(
        derive_handler: &Arc<dyn JobHandler>,
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) {
        let scope = TxScope::for_job(home, "photos.test");
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET state = 'failed', error_code = 'decode-failed' \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let retried = derive_handler
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.derive",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                serde_json::to_string(&json!({"asset": asset, "content_version": 1})).unwrap(),
            )
            .await;
        assert_eq!(
            retried,
            JobOutcome::Done,
            "a failed asset retry is processed"
        );
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let state: String = sqlx::query_scalar(
            "SELECT state FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(state, "ready");
    }

    #[tokio::test]
    #[ignore = "requires the disposable Linux media toolchain; run with --include-ignored"]
    async fn derive_worker_persists_decodable_thumbnail_for_pending_video() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, original) = pending_video_asset(db, home).await;
        let ctx = context_with_content(
            db,
            FixtureContent {
                bytes: original,
                etag: "etag-v1".to_owned(),
                media_type: "video/mp4".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            Arc::new(JobsRecorder::default()),
            Arc::new(EventRecorder::default()),
            Arc::new(MemoryBlobs::default()),
        );
        let outcome = registered_derive_handler(ctx.clone())
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.derive",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                serde_json::to_string(&json!({"asset": asset, "content_version": 1})).unwrap(),
            )
            .await;
        assert_eq!(
            outcome,
            JobOutcome::Done,
            "pending video derivation must finish"
        );

        let scope = TxScope::for_job(home, "photos.test");
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let state: String = sqlx::query_scalar(
            "SELECT state FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        let preview: (String, i32, i32, i64, String) = sqlx::query_as(
            "SELECT format, width, height, bytes, blob_hash FROM m_photos.derivatives \
             WHERE household_id = $1 AND asset_id = $2 AND variant = 'preview'",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(state, "ready");
        assert_eq!(preview.0, "jpeg");
        assert_eq!((preview.1, preview.2), (64, 48));
        assert!(preview.3 > 0);

        let owner = GlobalId::from_parts("photos", "asset", asset).unwrap();
        let hash = preview.4.parse::<BlobHash>().unwrap();
        let read = ctx
            .blobs()
            .unwrap()
            .read(&scope, &owner, &hash, ByteRange::Full)
            .await
            .unwrap();
        let mut body = Vec::new();
        let mut stream = read.body;
        while let Some(chunk) = stream.next().await {
            body.extend_from_slice(&chunk.unwrap());
        }
        let decoded = image::load_from_memory(&body).expect("stored video preview decodes");
        assert_eq!(
            Some((decoded.width(), decoded.height())),
            expected_dimensions(preview.1, preview.2)
        );
    }

    /// A film of one second, 65 by 49 pixels.
    pub(crate) async fn test_film_bytes() -> Vec<u8> {
        use tokio::process::Command;

        let media_dir = tempfile::tempdir().unwrap();
        let video_path = media_dir.path().join("fixture.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-nostdin",
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=65x49:duration=1",
                "-an",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv444p",
                "-movflags",
                "+faststart",
                "-y",
            ])
            .arg(&video_path)
            .status()
            .await
            .expect("ffmpeg is available in the media validation environment");
        assert!(status.success(), "ffmpeg must create the video fixture");
        tokio::fs::read(&video_path).await.unwrap()
    }

    async fn pending_video_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
    ) -> (Uuid, Vec<u8>) {
        let original = test_film_bytes().await;
        let (asset, _) = insert_asset(
            db,
            home,
            Some("etag-v1"),
            "video/mp4",
            "VID_1.mp4",
            original.len(),
        )
        .await;
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.assets SET kind = 'video', width = 65, height = 49, duration_ms = 1000 \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (asset, original)
    }

    fn expected_dimensions(width: i32, height: i32) -> Option<(u32, u32)> {
        Some((u32::try_from(width).ok()?, u32::try_from(height).ok()?))
    }

    /// A context whose decoder programs are all `tool`.
    fn worker_context(
        db: &stube_db::Db,
        tool: &str,
        content: Vec<u8>,
        jobs: Arc<JobsRecorder>,
    ) -> ModuleCtx {
        context_with_config(
            json!({
                "live_photos_pairing": false,
                "vips_path": tool,
                "ffmpeg_path": tool,
                "ffprobe_path": tool,
                "sandbox_runner_path": tool,
            }),
            db,
            Arc::new(FixtureContent {
                bytes: content,
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            }),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            jobs,
            Arc::new(EventRecorder::default()),
            Arc::new(MemoryBlobs::default()),
        )
    }

    #[tokio::test]
    async fn a_separate_worker_reads_a_new_photo() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let original = exif_jpeg();
        let etag = Some("etag-v1");
        let (asset, _) = insert_asset(db, home, etag, "image/jpeg", "a.jpg", original.len()).await;
        let photos = crate::Photos::default();
        let program = std::env::current_exe().unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let ctx = worker_context(db, program.to_str().unwrap(), original, Arc::clone(&jobs));

        // A worker never calls `start`.
        photos.worker_context_ready(ctx).unwrap();

        let handler = ExtractJob(photos.0.clone());
        let job = JobCtx::new(
            JobId::new(),
            "photos.extract",
            Some(home),
            1,
            Arc::new(JobControl),
        );
        let payload = json!({"asset": asset, "content_version": 1}).to_string();
        assert_eq!(handler.run(job, payload).await, JobOutcome::Done);
        let queued: Vec<_> = jobs
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|j| j.kind.clone())
            .collect();
        assert!(
            queued.iter().any(|kind| kind == "photos.derive"),
            "{queued:?}"
        );
    }

    #[tokio::test]
    async fn a_worker_without_a_decoder_refuses_to_start() {
        let test_db = migrated().await;
        let ctx = worker_context(test_db.db(), "/no/such/program", Vec::new(), Arc::default());

        let refused = crate::Photos::default().worker_context_ready(ctx);

        // Without this, every new photo would be marked as one that cannot be decoded.
        assert!(refused.unwrap_err().0.contains("modules.photos.vips_path"));
    }

    pub(crate) fn extract_handler(ctx: ModuleCtx) -> ExtractJob {
        let context = Arc::new(OnceLock::new());
        context.set(ctx).unwrap();
        ExtractJob::new(context)
    }

    fn registered_derive_handler(ctx: ModuleCtx) -> Arc<dyn JobHandler> {
        derive_handler_with(ctx, None)
    }

    pub(crate) fn derive_handler_with(
        ctx: ModuleCtx,
        hook: crate::intelligence::Hook,
    ) -> Arc<dyn JobHandler> {
        let module_context = Arc::new(OnceLock::new());
        module_context.set(ctx).unwrap();
        let manifest = crate::manifest::manifest();
        let mut registry = stube_sdk::Registry::default();
        for capability in manifest.capabilities {
            registry.provide(*capability);
        }
        registry
            .register(Box::new(crate::Photos(
                module_context,
                crate::handoff::Store::default(),
                hook,
            )))
            .unwrap();
        let order = registry
            .resolve(&stube_sdk::ModulesConfig::default())
            .unwrap();
        let validators = crate::test_support::unchecked_validators();
        let contributions = collect(&order, &validators).unwrap();
        contributions
            .contributions
            .get::<JobKind>()
            .find(|(_, kind)| kind.kind == "photos.derive")
            .map(|(_, kind)| kind.handler.clone())
            .expect("Photos contributes the derivative worker")
    }

    #[test]
    fn ranged_video_reader_reaches_a_tail_moov_without_media_payload() {
        let mut spec = stube_testkit::media::Movie::default();
        spec.filler = 5 * 1024 * 1024;
        spec.duration = 30_000;
        let bytes = stube_testkit::media::movie(&spec);
        let size = u64::try_from(bytes.len()).unwrap();
        let head_len = usize::try_from(HEADER_BYTES).unwrap();
        let tail_start = usize::try_from(size - HEADER_BYTES).unwrap();
        let meta = crate::meta::video::parse(RangedMedia {
            head: &bytes[..head_len],
            tail: &bytes[tail_start..],
            size,
            position: 0,
        })
        .unwrap();

        assert_eq!(meta.duration_ms, Some(30_000));
    }

    #[derive(Debug)]
    pub(crate) struct FixtureContent {
        bytes: Vec<u8>,
        etag: String,
        media_type: String,
        offline: bool,
        sidecars: Vec<(Uuid, Vec<u8>)>,
    }

    impl Content for FixtureContent {
        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            file: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                if self.offline {
                    return Err(Problem::core(stube_sdk::CoreProblem::NotReady));
                }
                let (bytes, media_type) = self
                    .sidecars
                    .iter()
                    .find(|(id, _)| *id == file.uuid())
                    .map_or((&self.bytes, self.media_type.clone()), |(_, bytes)| {
                        (bytes, "application/rdf+xml".to_owned())
                    });
                let selected = range.resolve(bytes.len() as u64).unwrap();
                let range = usize::try_from(selected.start)
                    .and_then(|start| usize::try_from(selected.end).map(|end| start..end))
                    .map_err(|error| Problem::internal(&error))?;
                let body = Bytes::copy_from_slice(&bytes[range.clone()]);
                let meta = ContentMeta::new(
                    bytes.len() as u64,
                    Some(media_type),
                    self.etag.clone(),
                    time::macros::datetime!(2026-03-04 05:06 UTC),
                );
                let range = range.start as u64..range.end as u64;
                let stream: ByteStream =
                    futures_util::stream::once(async move { Ok(body) }).boxed();
                Ok(ContentRead::new(meta, range, stream))
            })
        }

        fn read_for<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::NotFound)) })
        }
    }

    #[derive(Debug, Default)]
    pub(crate) struct JobsRecorder(pub(crate) Mutex<Vec<EnqueueRequest>>);

    #[derive(Debug)]
    struct UnusedBlobs;

    #[derive(Debug, Default)]
    /// What is stored, the room a job is told of, and whether writes are refused.
    pub(crate) struct MemoryBlobs(
        Mutex<HashMap<BlobHash, Bytes>>,
        pub(crate) Mutex<Option<u64>>,
        pub(crate) Mutex<bool>,
    );

    /// A directory, and how much of its gigabyte is said to be in use.
    #[derive(Debug)]
    pub(crate) struct TestScratch(tempfile::TempDir, pub(crate) Mutex<u64>);

    impl TestScratch {
        pub(crate) fn new() -> Self {
            Self(tempfile::tempdir().unwrap(), Mutex::new(0))
        }
    }

    impl Scratch for TestScratch {
        fn dir(&self) -> &Path {
            self.0.path()
        }

        fn create<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<ScratchFile, ScratchError>> {
            Box::pin(async move {
                stube_sdk::scratch::validate_rel_path(rel)?;
                let path = self.0.path().join(rel);
                if let Some(parent) = path.parent() {
                    tokio::fs::create_dir_all(parent).await?;
                }
                let file = tokio::fs::File::create(path).await?;
                Ok(ScratchFile::new(
                    file,
                    Arc::new(std::sync::atomic::AtomicU64::new(0)),
                    1 << 30,
                ))
            })
        }

        fn remove<'a>(&'a self, rel: &'a str) -> BoxFuture<'a, Result<(), ScratchError>> {
            Box::pin(async move {
                stube_sdk::scratch::validate_rel_path(rel)?;
                match tokio::fs::remove_file(self.0.path().join(rel)).await {
                    Ok(()) => Ok(()),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(ScratchError::Io(error)),
                }
            })
        }

        fn usage(&self) -> ScratchUsage {
            ScratchUsage::new(*self.1.lock().unwrap(), 1 << 30)
        }
    }

    impl Blobs for MemoryBlobs {
        fn space<'a>(
            &'a self,
            _: &'a TxScope,
        ) -> BoxFuture<'a, Result<Option<stube_sdk::blobs::StorageSpace>, BlobError>> {
            let room = *self.1.lock().unwrap();
            Box::pin(
                async move { Ok(room.map(|room| stube_sdk::blobs::StorageSpace::new(0, room))) },
            )
        }

        fn put<'a>(
            &'a self,
            scope: &'a TxScope,
            mut body: ByteStream,
            expect: Option<BlobHash>,
            media_type: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
            Box::pin(async move {
                if *self.2.lock().unwrap() {
                    return Err(BlobError::Backend("away".to_owned()));
                }
                let mut collected = Vec::new();
                while let Some(chunk) = body.next().await {
                    let chunk = chunk.map_err(|error| BlobError::Backend(error.to_string()))?;
                    collected.extend_from_slice(&chunk);
                }
                let bytes = Bytes::from(collected);
                let hash = BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes());
                if expect.is_some_and(|expected| expected != hash) {
                    return Err(BlobError::DigestMismatch);
                }
                let meta = BlobMeta::new(
                    hash,
                    bytes.len() as u64,
                    [0; 32],
                    media_type.map(str::to_owned),
                    OffsetDateTime::now_utc(),
                );
                self.0.lock().unwrap().insert(hash, bytes);
                let receipt = PutReceipt::mint(hash, scope.household(), "photos");
                Ok((meta, receipt))
            })
        }

        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            hash: &'a BlobHash,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
            Box::pin(async move {
                let bytes = self
                    .0
                    .lock()
                    .unwrap()
                    .get(hash)
                    .cloned()
                    .ok_or(BlobError::NotFound)?;
                let size = u64::try_from(bytes.len()).map_err(|_| BlobError::Corrupted)?;
                let selected = range
                    .resolve(size)
                    .ok_or(BlobError::RangeNotSatisfiable { size })?;
                let start = usize::try_from(selected.start).map_err(|_| BlobError::Corrupted)?;
                let end = usize::try_from(selected.end).map_err(|_| BlobError::Corrupted)?;
                let body = bytes.slice(start..end);
                let stream: ByteStream =
                    futures_util::stream::once(async move { Ok(body) }).boxed();
                Ok(BlobRead::new(
                    BlobMeta::new(
                        *hash,
                        bytes.len() as u64,
                        [0; 32],
                        Some("image/webp".to_owned()),
                        OffsetDateTime::UNIX_EPOCH,
                    ),
                    selected,
                    stream,
                ))
            })
        }

        fn reference<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a BlobHash,
            _: &'a GlobalId,
            _: Grant<'a>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn release<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a GlobalId,
            _: Option<&'a BlobHash>,
        ) -> BoxFuture<'a, Result<u64, BlobError>> {
            Box::pin(async { Ok(0) })
        }

        fn reference_scoped<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            scope: &'a TxScope,
            hash: &'a BlobHash,
            _: &'a GlobalId,
            receipt: &'a PutReceipt,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), BlobError>> {
            Box::pin(async move {
                if receipt.hash() == hash
                    && receipt.household() == scope.household()
                    && receipt.module() == "photos"
                {
                    Ok(())
                } else {
                    Err(BlobError::NotFound)
                }
            })
        }
    }

    impl Blobs for UnusedBlobs {
        fn put<'a>(
            &'a self,
            _: &'a TxScope,
            _: ByteStream,
            _: Option<BlobHash>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: &'a BlobHash,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn reference<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a Principal,
            _: &'a BlobHash,
            _: &'a GlobalId,
            _: Grant<'a>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(), BlobError>> {
            Box::pin(async { Err(BlobError::NotFound) })
        }

        fn release<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a GlobalId,
            _: Option<&'a BlobHash>,
        ) -> BoxFuture<'a, Result<u64, BlobError>> {
            Box::pin(async { Ok(0) })
        }
    }

    impl Jobs for JobsRecorder {
        fn enqueue<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            request: EnqueueRequest,
        ) -> BoxFuture<'a, Result<JobId, JobError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(request);
                Ok(JobId::new())
            })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: JobId,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }

        fn upsert_schedule<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: ScheduleRequest,
        ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
            Box::pin(async { Ok(ScheduleId::new()) })
        }

        fn delete_schedule<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: &'a str,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[derive(Debug, Default)]
    pub(crate) struct EventRecorder(pub(crate) Mutex<Vec<NewEvent>>);

    impl Events for EventRecorder {
        fn publish<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            event: NewEvent,
        ) -> BoxFuture<'a, Result<EventId, stube_sdk::events::EventError>> {
            Box::pin(async move {
                self.0.lock().unwrap().push(event);
                Ok(EventId::new())
            })
        }

        fn lanes_passed<'a>(
            &'a self,
            _: &'a TxScope,
            _: EventId,
        ) -> BoxFuture<'a, Result<bool, stube_sdk::events::EventError>> {
            Box::pin(async { Ok(true) })
        }
    }

    #[derive(Debug)]
    pub(crate) struct JobControl;

    impl stube_sdk::jobs::JobControl for JobControl {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(std::future::pending())
        }

        fn complete_in<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn cancellation_probe_returns_false_for_an_active_job() {
        let job = JobCtx::new(JobId::new(), "photos.derive", None, 1, Arc::new(JobControl));

        assert!(!crate::derive::cancellation_requested(&job));
    }

    struct CancelledJobControl;

    impl stube_sdk::jobs::JobControl for CancelledJobControl {
        fn cancelled(&self) -> BoxFuture<'static, ()> {
            Box::pin(async {})
        }

        fn complete_in<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
        ) -> BoxFuture<'a, Result<(), JobError>> {
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn cancellation_probe_returns_true_for_a_cancelled_job() {
        let job = JobCtx::new(
            JobId::new(),
            "photos.derive",
            None,
            1,
            Arc::new(CancelledJobControl),
        );

        assert!(crate::derive::cancellation_requested(&job));
    }

    fn context(
        db: &stube_db::Db,
        content: Vec<u8>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
    ) -> ModuleCtx {
        context_with_blobs(db, content, jobs, events, Arc::new(UnusedBlobs))
    }

    fn context_with_blobs(
        db: &stube_db::Db,
        content: Vec<u8>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        blobs: Arc<dyn Blobs>,
    ) -> ModuleCtx {
        context_with_content(
            db,
            FixtureContent {
                bytes: content,
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            jobs,
            events,
            blobs,
        )
    }

    fn context_with_content(
        db: &stube_db::Db,
        content: FixtureContent,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        blobs: Arc<dyn Blobs>,
    ) -> ModuleCtx {
        context_with_services(
            db,
            Arc::new(content),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            jobs,
            events,
            blobs,
        )
    }

    pub(crate) fn context_with_services(
        db: &stube_db::Db,
        content: Arc<dyn Content>,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        blobs: Arc<dyn Blobs>,
    ) -> ModuleCtx {
        context_with_config(
            crate::test_support::pairing_off(),
            db,
            content,
            modules,
            jobs,
            events,
            blobs,
        )
    }

    /// Household settings as stored by an admin.
    pub(crate) struct StoredSettings(pub(crate) Mutex<serde_json::Value>);

    impl stube_sdk::settings::Settings for StoredSettings {
        fn effective<'a>(
            &'a self,
            _: &'a TxScope,
        ) -> BoxFuture<'a, Result<stube_sdk::settings::EffectiveSettings, Problem>> {
            let schema = crate::settings::schema();
            let compiled = stube_sdk::CompiledSettings::compile("photos", &schema).unwrap();
            let household = compiled
                .household()
                .effective(Some(&self.0.lock().unwrap()));
            Box::pin(async move {
                Ok(stube_sdk::settings::EffectiveSettings {
                    household,
                    account: json!({}),
                })
            })
        }
    }

    /// A context on a host with the household's stored `settings`, or with no settings
    /// service.
    pub(crate) fn intelligence_context(
        db: &stube_db::Db,
        content: Vec<u8>,
        blobs: Arc<dyn Blobs>,
        settings: Option<serde_json::Value>,
    ) -> ModuleCtx {
        let config = crate::test_support::pairing_off();
        let (jobs, search) = (Arc::default(), Arc::default());
        let settings = settings.map(|settings| Arc::new(StoredSettings(Mutex::new(settings))));
        configured_context(
            config,
            db,
            content,
            blobs,
            settings,
            (jobs, Arc::default()),
            search,
        )
    }

    /// [`intelligence_context`] with `config` for the module, and `jobs` and `search` to note
    /// what is queued.
    pub(crate) fn configured_context(
        config: serde_json::Value,
        db: &stube_db::Db,
        content: Vec<u8>,
        blobs: Arc<dyn Blobs>,
        settings: Option<Arc<StoredSettings>>,
        (jobs, events): (Arc<JobsRecorder>, Arc<EventRecorder>),
        search: Arc<crate::search::tests::Queue>,
    ) -> ModuleCtx {
        let builder = context_builder(
            config,
            db,
            Arc::new(FixtureContent {
                bytes: content,
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            }),
            Arc::new(stube_testkit::fakes::AllModulesOn),
            jobs,
            events,
            blobs,
        )
        .search(search);
        match settings {
            Some(settings) => builder.settings(settings),
            None => builder,
        }
        .build()
        .unwrap()
    }

    fn context_with_config(
        config: serde_json::Value,
        db: &stube_db::Db,
        content: Arc<dyn Content>,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        blobs: Arc<dyn Blobs>,
    ) -> ModuleCtx {
        let ctx = context_builder(config, db, content, modules, jobs, events, blobs)
            .build()
            .unwrap();
        assert!(
            ctx.scratch().is_ok(),
            "Photos test manifest declares and registers scratch"
        );
        ctx
    }

    fn sealed_cursors() -> stube_gateway::SealedCursors {
        let (keys, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
        stube_gateway::SealedCursors::new(Arc::new(stube_db::sealer::PgSealer::new(keys)))
    }

    pub(crate) fn context_builder(
        config: serde_json::Value,
        db: &stube_db::Db,
        content: Arc<dyn Content>,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
        jobs: Arc<JobsRecorder>,
        events: Arc<EventRecorder>,
        blobs: Arc<dyn Blobs>,
    ) -> ModuleCtxBuilder {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Jobs,
            Capability::Events,
            Capability::Scratch,
            Capability::Search,
            Capability::Authz,
        ]);
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let jobs_service: Arc<dyn Jobs> = jobs;
        let events_service: Arc<dyn Events> = events;
        let scratch_service: Arc<dyn Scratch> = Arc::new(TestScratch::new());
        ModuleCtxBuilder::new(&manifest, config, metrics)
            .tx_source(Arc::new(ModuleTxSource::new(db.clone(), "photos").unwrap()))
            .service(Capability::Blobs, blobs)
            .service(Capability::Jobs, jobs_service)
            .service(Capability::Events, events_service)
            .service::<dyn stube_sdk::authz::Authz>(
                Capability::Authz,
                Arc::new(crate::test_support::engine()),
            )
            .service::<dyn Scratch>(Capability::Scratch, scratch_service)
            .search(Arc::new(crate::search::tests::Queue::default()))
            .content(content)
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(modules)
            .cursors(Arc::new(sealed_cursors()))
    }

    pub(crate) fn exif_jpeg() -> Vec<u8> {
        exif_jpeg_with_datetime("2026:07:04 10:15:00")
    }

    fn exif_jpeg_2019() -> Vec<u8> {
        exif_jpeg_with_datetime("2019:01:01 00:00:00")
    }

    fn exif_jpeg_with_datetime(datetime: &str) -> Vec<u8> {
        use stube_testkit::media::{TiffValue, jpeg_with_exif, tiff};

        let ifd0 = vec![
            (
                stube_testkit::media::tag::MAKE,
                TiffValue::Ascii("Google".to_owned()),
            ),
            (
                stube_testkit::media::tag::MODEL,
                TiffValue::Ascii("Pixel 8".to_owned()),
            ),
        ];
        let exif = vec![
            (
                stube_testkit::media::tag::DATE_TIME_ORIGINAL,
                TiffValue::Ascii(datetime.to_owned()),
            ),
            (
                stube_testkit::media::tag::OFFSET_TIME_ORIGINAL,
                TiffValue::Ascii("+02:00".to_owned()),
            ),
            (
                stube_testkit::media::tag::EXIF_IMAGE_WIDTH,
                TiffValue::Long(4032),
            ),
            (
                stube_testkit::media::tag::EXIF_IMAGE_HEIGHT,
                TiffValue::Long(3024),
            ),
        ];
        jpeg_with_exif(&tiff(ifd0, exif, Vec::new()))
    }

    pub(crate) async fn insert_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        file_etag: Option<&str>,
        media_type: &str,
        file_name: &str,
        size: usize,
    ) -> (Uuid, GlobalId) {
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let asset = Uuid::now_v7();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, file_etag, origin, kind, media_type, \
              size, file_name, folder_path, state, taken_local, taken_at, tz_known, taken_source, \
              space_id) \
             VALUES ($1, $2, $3, 1, $4, 'managed', $10, $5, $6, \
                     $7, 'Camera', 'pending', $8, $9, false, 'file-time', $11)",
        )
        .bind(home)
        .bind(asset)
        .bind(file.uuid())
        .bind(file_etag)
        .bind(media_type)
        .bind(i64::try_from(size).unwrap())
        .bind(file_name)
        .bind(PrimitiveDateTime::new(
            time::Date::from_calendar_date(2026, time::Month::January, 2).unwrap(),
            time::Time::from_hms(3, 4, 5).unwrap(),
        ))
        .bind(OffsetDateTime::UNIX_EPOCH)
        .bind(crate::ingest::media_kind(media_type, file_name).unwrap())
        .bind(Uuid::nil())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (asset, file)
    }

    async fn run_job(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        content: FixtureContent,
        jobs: Arc<JobsRecorder>,
    ) -> JobOutcome {
        let ctx = context_with_content(
            db,
            content,
            jobs,
            Arc::new(EventRecorder::default()),
            Arc::new(UnusedBlobs),
        );
        let module_context = Arc::new(OnceLock::new());
        module_context.set(ctx).unwrap();
        ExtractJob::new(module_context)
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.extract",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                serde_json::to_string(&ExtractPayload {
                    asset,
                    content_version: 1,
                })
                .unwrap(),
            )
            .await
    }

    /// The first step that reads mounted photos has to find every one that was passed over.
    #[tokio::test]
    async fn photos_leaves_no_failed_job_and_no_mark_for_a_mounted_file() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, None, "image/heic", "IMG_1.HEIC", TILES.len()).await;
        let row = "SELECT to_jsonb(a)::text FROM m_photos.assets a WHERE id = $1";
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query("UPDATE m_photos.assets SET origin = 'external' WHERE id = $1")
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
        let before: String = sqlx::query_scalar(row)
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let jobs = Arc::new(JobsRecorder::default());
        let content = FixtureContent {
            bytes: TILES.to_vec(),
            etag: "etag-v1".to_owned(),
            media_type: "image/heic".to_owned(),
            offline: false,
            sidecars: Vec::new(),
        };

        let extracted = run_job(db, home, asset, content, Arc::clone(&jobs)).await;
        let ctx = context_with_blobs(
            db,
            TILES.to_vec(),
            Arc::clone(&jobs),
            Arc::new(EventRecorder::default()),
            Arc::new(MemoryBlobs::default()),
        );
        let derived = registered_derive_handler(ctx)
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.derive",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                json!({ "asset": asset, "content_version": 1 }).to_string(),
            )
            .await;

        assert_eq!([extracted, derived], [JobOutcome::Done, JobOutcome::Done]);
        assert!(jobs.0.lock().unwrap().is_empty());
        let mut tx = crate::test_support::begin(db, home).await;
        let after: String = sqlx::query_scalar(row)
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        assert_eq!(after, before);
    }

    pub(crate) async fn extract_ingest_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        sidecar_file: Uuid,
    ) -> JobOutcome {
        let mut metadata = stube_xmp::Metadata::default();
        metadata.date_time_original = Some(stube_xmp::Timestamp {
            local: time::macros::datetime!(2014-05-05 14:00:00),
            offset: Some(time::UtcOffset::from_hms(1, 0, 0).unwrap()),
        });
        run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: exif_jpeg_2019(),
                etag: "ingest-reextract".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![(sidecar_file, stube_xmp::render(&metadata).into_bytes())],
            },
            Arc::new(JobsRecorder::default()),
        )
        .await
    }

    pub(crate) async fn extract_ingest_asset_with_content(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        bytes: Vec<u8>,
        media_type: &str,
        sidecars: Vec<(Uuid, Vec<u8>)>,
    ) -> JobOutcome {
        run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes,
                etag: "ingest-reextract".to_owned(),
                media_type: media_type.to_owned(),
                offline: false,
                sidecars,
            },
            Arc::new(JobsRecorder::default()),
        )
        .await
    }

    pub(crate) fn test_png_bytes() -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(RgbImage::new(13, 9))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        bytes.into_inner()
    }

    #[tokio::test]
    async fn legacy_video_sidecar_association_does_not_import_xmp() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let mut movie = stube_testkit::media::Movie::default();
        movie.creation = 0;
        let bytes = stube_testkit::media::movie(&movie);
        let (asset, _) = insert_asset(db, home, None, "video/mp4", "clip.mp4", bytes.len()).await;
        let sidecar = Uuid::now_v7();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, asset_id) \
             VALUES ($1, $2, 1, 'Camera', 'clip.mp4', 'clip.mp4.xmp', $3)",
        )
        .bind(home)
        .bind(sidecar)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some("legacy video XMP".to_owned());
        let outcome = extract_ingest_asset_with_content(
            db,
            home,
            asset,
            bytes,
            "video/mp4",
            vec![(sidecar, stube_xmp::render(&metadata).into_bytes())],
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");

        let mut tx = crate::test_support::begin(db, home).await;
        let description: Option<String> = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description, None);
    }

    fn caption(text: &str) -> stube_xmp::Metadata {
        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some(text.to_owned());
        metadata
    }

    /// Pairs the sidecar `file` named `name` at `version` with `asset`.
    async fn pair_sidecar(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        file: Uuid,
        (name, version): (&str, i64),
    ) {
        // Use Uuid::nil() as the space_id to match insert_asset's default.  This ensures
        // the effective_sidecar! guard (`sidecar.space_id = asset.space_id IS NOT NULL`)
        // actually fires for positive-branch tests instead of silently falling through NULL.
        pair_sidecar_in_space(db, home, asset, file, (name, version), Uuid::nil()).await;
    }

    async fn pair_sidecar_in_space(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        file: Uuid,
        (name, version): (&str, i64),
        space_id: Uuid,
    ) {
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, \
              asset_id, space_id, pairing_revision, by_account) \
             VALUES ($1, $2, $3, 'Camera', $4, $5, $6, $7, 1, true)",
        )
        .bind(home)
        .bind(file)
        .bind(version)
        .bind(stem)
        .bind(name)
        .bind(asset)
        .bind(space_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Runs one extraction attempt of `asset`, with `sidecar_read` standing in for what it
    /// read of the sidecar when given, and returns its outcome and the jobs it enqueued.
    async fn run_extract(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        sidecars: Vec<(Uuid, Vec<u8>)>,
        sidecar_read: Option<super::SidecarRead>,
    ) -> (JobOutcome, Vec<EnqueueRequest>) {
        let jobs = Arc::new(JobsRecorder::default());
        let ctx = context_with_content(
            db,
            FixtureContent {
                bytes: exif_jpeg(),
                etag: "etag-sidecar".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars,
            },
            Arc::clone(&jobs),
            Arc::new(EventRecorder::default()),
            Arc::new(UnusedBlobs),
        );
        let job = JobCtx::new(
            JobId::new(),
            "photos.extract",
            Some(home),
            1,
            Arc::new(JobControl),
        );
        let scope = job.scope().unwrap();
        let outcome =
            match super::extract(&ctx, Lease::own(&job), scope, asset, 1, sidecar_read).await {
                Ok(_) => JobOutcome::Done,
                Err(outcome) => outcome,
            };
        let enqueued = jobs.0.lock().unwrap().clone();
        (outcome, enqueued)
    }

    fn kinds(jobs: &[EnqueueRequest]) -> Vec<&str> {
        jobs.iter().map(|job| job.kind.as_str()).collect()
    }

    /// Whether `jobs` is exactly one `photos.extract` of `asset` at content version 1,
    /// deduplicated against any other such job.
    fn is_one_extraction_of(jobs: &[EnqueueRequest], asset: Uuid) -> bool {
        let payload = serde_json::to_string(&ExtractPayload {
            asset,
            content_version: 1,
        })
        .unwrap();
        matches!(
            jobs,
            [job] if job.kind == "photos.extract"
                && job.payload == payload
                && job.dedup_key.as_deref() == Some(format!("extract:{asset}:1").as_str())
        )
    }

    async fn revision_and_description(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> (i64, Option<String>) {
        let mut tx = crate::test_support::begin(db, home).await;
        let row = sqlx::query_as(
            "SELECT revision, description FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        row
    }

    struct SidecarCase {
        name: &'static str,
        /// The sidecars paired with the asset when the attempt writes: file, name, version.
        paired: Vec<(Uuid, &'static str, i64)>,
        /// What the attempt read earlier; `None` lets it read the sidecar itself.
        read: Option<super::SidecarRead>,
        writes: bool,
    }

    #[tokio::test]
    async fn extraction_writes_only_while_its_sidecar_observation_is_current() {
        let test_db = migrated().await;
        let db = test_db.db();
        let (old, new) = (Uuid::now_v7(), Uuid::now_v7());
        let read = |identity| super::SidecarRead {
            metadata: Some(caption("stale")),
            identity,
        };
        let cases = [
            SidecarCase {
                name: "another sidecar owns the asset now",
                paired: vec![(new, "IMG_1.JPG.xmp", 1)],
                read: Some(read(Some((old, 1)))),
                writes: false,
            },
            SidecarCase {
                name: "the same sidecar has a newer version",
                paired: vec![(old, "IMG_1.xmp", 2)],
                read: Some(read(Some((old, 1)))),
                writes: false,
            },
            SidecarCase {
                name: "a sidecar was paired after the attempt found none",
                paired: vec![(old, "IMG_1.xmp", 1)],
                read: Some(read(None)),
                writes: false,
            },
            SidecarCase {
                name: "the sidecar is gone",
                paired: vec![],
                read: Some(read(Some((old, 1)))),
                writes: false,
            },
            SidecarCase {
                name: "the same sidecar at the same version",
                paired: vec![(old, "IMG_1.xmp", 1)],
                read: None,
                writes: true,
            },
            SidecarCase {
                name: "no sidecar before and after",
                paired: vec![],
                read: None,
                writes: true,
            },
        ];

        for case in cases {
            let home = household(db, case.name).await;
            let (asset, _) =
                insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
            for (file, name, version) in case.paired {
                pair_sidecar(db, home, asset, file, (name, version)).await;
            }
            let (revision, _) = revision_and_description(db, home, asset).await;
            let served = vec![
                (old, stube_xmp::render(&caption("current")).into_bytes()),
                (new, stube_xmp::render(&caption("current")).into_bytes()),
            ];

            let (outcome, enqueued) = run_extract(db, home, asset, served, case.read).await;

            assert!(
                matches!(outcome, JobOutcome::Done),
                "{}: {outcome:?}",
                case.name
            );
            let (after, description) = revision_and_description(db, home, asset).await;
            if case.writes {
                assert_eq!(
                    (after, kinds(&enqueued)),
                    (revision + 1, vec!["photos.derive"]),
                    "{}",
                    case.name
                );
            } else {
                assert_eq!(
                    (after, description),
                    (revision, None),
                    "{}: the job completes without a write",
                    case.name
                );
                assert!(
                    is_one_extraction_of(&enqueued, asset),
                    "{}: it enqueues a fresh extraction and no derive job: {enqueued:?}",
                    case.name
                );
            }
        }
    }

    #[tokio::test]
    async fn the_newer_extraction_writes_what_the_dropped_attempt_would_not() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (old, new) = (Uuid::now_v7(), Uuid::now_v7());
        let (asset, _) =
            insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
        pair_sidecar(db, home, asset, new, ("IMG_1.JPG.xmp", 1)).await;
        let served = vec![(new, stube_xmp::render(&caption("fresh")).into_bytes())];

        let stale = super::SidecarRead {
            metadata: Some(caption("stale")),
            identity: Some((old, 1)),
        };
        let (outcome, _) = run_extract(db, home, asset, served.clone(), Some(stale)).await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");
        assert_eq!(revision_and_description(db, home, asset).await.1, None);

        let (outcome, enqueued) = run_extract(db, home, asset, served, None).await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");
        assert_eq!(
            revision_and_description(db, home, asset).await.1.as_deref(),
            Some("fresh")
        );
        assert_eq!(kinds(&enqueued), ["photos.derive"]);
    }

    #[tokio::test]
    async fn a_dropped_extraction_enqueues_the_one_that_reads_the_current_sidecar() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let old = Uuid::now_v7();
        let (asset, _) =
            insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
        let (revision, _) = revision_and_description(db, home, asset).await;
        let observed_before_the_sidecar_was_deleted = super::SidecarRead {
            metadata: Some(caption("stale")),
            identity: Some((old, 1)),
        };

        let (outcome, enqueued) = run_extract(
            db,
            home,
            asset,
            vec![],
            Some(observed_before_the_sidecar_was_deleted),
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");
        assert_eq!(revision_and_description(db, home, asset).await.0, revision);
        assert!(is_one_extraction_of(&enqueued, asset), "{enqueued:?}");

        let (outcome, enqueued) = run_extract(db, home, asset, vec![], None).await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");
        assert_eq!(
            revision_and_description(db, home, asset).await,
            (revision + 1, None),
            "the fresh attempt writes metadata without the deleted sidecar's caption"
        );
        assert_eq!(kinds(&enqueued), ["photos.derive"]);
    }

    #[tokio::test]
    async fn an_extraction_of_an_asset_that_moved_on_writes_nothing_and_enqueues_nothing() {
        let test_db = migrated().await;
        let db = test_db.db();
        let cases = [
            (
                "its content version moved",
                "UPDATE m_photos.assets SET content_version = 2 \
                 WHERE household_id = $1 AND id = $2",
            ),
            (
                "it was trashed",
                "UPDATE m_photos.assets SET trashed_at = now() \
                 WHERE household_id = $1 AND id = $2",
            ),
            (
                "it is no longer pending",
                "UPDATE m_photos.assets SET state = 'ready' \
                 WHERE household_id = $1 AND id = $2",
            ),
        ];
        for (name, sql) in cases {
            let home = household(db, name).await;
            let (asset, _) =
                insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
            let mut tx = crate::test_support::begin(db, home).await;
            sqlx::query(sql)
                .bind(home)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let (revision, _) = revision_and_description(db, home, asset).await;
            let stale = super::SidecarRead {
                metadata: Some(caption("stale")),
                identity: Some((Uuid::now_v7(), 1)),
            };

            let (outcome, enqueued) = run_extract(db, home, asset, vec![], Some(stale)).await;

            assert!(matches!(outcome, JobOutcome::Done), "{name}: {outcome:?}");
            assert_eq!(
                revision_and_description(db, home, asset).await,
                (revision, None),
                "{name}"
            );
            assert!(enqueued.is_empty(), "{name}: {enqueued:?}");
        }
    }

    #[tokio::test]
    async fn extraction_prefers_full_filename_sidecar_over_lower_id_short_name() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
        let short_sidecar = Uuid::parse_str("018f0000-0000-7000-8000-000000000001").unwrap();
        let full_sidecar = Uuid::parse_str("018f0000-0000-7000-8000-000000000002").unwrap();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        for (file_id, stem, full_name) in [
            (short_sidecar, "IMG_1", "IMG_1.xmp"),
            (full_sidecar, "IMG_1.JPG", "IMG_1.JPG.xmp"),
        ] {
            sqlx::query(
                "INSERT INTO m_photos.sidecar_files \
                 (household_id, file_id, content_version, folder_path, stem, full_name, asset_id, \
                  space_id) \
                 VALUES ($1, $2, 1, 'Camera', $3, $4, $5, $6)",
            )
            .bind(home)
            .bind(file_id)
            .bind(stem)
            .bind(full_name)
            .bind(asset)
            .bind(Uuid::nil())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let mut short_metadata = stube_xmp::Metadata::default();
        short_metadata.description = Some("Short filename sidecar".to_owned());
        let mut full_metadata = stube_xmp::Metadata::default();
        full_metadata.description = Some("Full filename sidecar".to_owned());
        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: exif_jpeg(),
                etag: "etag-sidecar".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![
                    (
                        short_sidecar,
                        stube_xmp::render(&short_metadata).into_bytes(),
                    ),
                    (full_sidecar, stube_xmp::render(&full_metadata).into_bytes()),
                ],
            },
            Arc::new(JobsRecorder::default()),
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");

        let mut tx = crate::test_support::begin(db, home).await;
        let description: Option<String> = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(description.as_deref(), Some("Full filename sidecar"));
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_supplement_fills_only_what_the_photo_lacks() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
        let file = Uuid::now_v7();
        pair_sidecar(db, home, asset, file, ("IMG_1.JPG.xmp", 1)).await;
        let xmp = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:exif="http://ns.adobe.com/exif/1.0/" xmlns:stube="https://stube.dev/ns/1.0/"><stube:supplement>True</stube:supplement><exif:DateTimeOriginal>1999-01-01T00:00:00Z</exif:DateTimeOriginal><dc:description><rdf:Alt><rdf:li xml:lang="x-default">From the export</rdf:li></rdf:Alt></dc:description></rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: exif_jpeg(),
                etag: "etag-sidecar".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![(file, xmp.to_vec())],
            },
            Arc::new(JobsRecorder::default()),
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");

        let mut tx = crate::test_support::begin(db, home).await;
        let (description, source): (Option<String>, String) = sqlx::query_as(
            "SELECT description, taken_source FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(description.as_deref(), Some("From the export"));
        assert_eq!(source, "exif");
        tx.commit().await.unwrap();
    }

    /// A caption that only fills gaps, as an import writes it.
    fn supplement(text: &str) -> Vec<u8> {
        format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
             <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
             <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
             xmlns:stube=\"https://stube.dev/ns/1.0/\"><stube:supplement>True</stube:supplement>\
             <dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{text}</rdf:li></rdf:Alt>\
             </dc:description></rdf:Description></rdf:RDF></x:xmpmeta>"
        )
        .into_bytes()
    }

    #[tokio::test]
    async fn an_editors_sidecar_wins_over_a_supplement_in_either_order() {
        let test_db = migrated().await;
        let db = test_db.db();
        let editor = || stube_xmp::render(&caption("From the editor")).into_bytes();
        let ours = || supplement("From the export");
        let (full, short) = ("IMG_1.JPG.xmp", "IMG_1.xmp");
        // The sidecars in the order they arrive, and the caption after each.
        let cases = [
            [
                (full, ours(), "From the export"),
                (short, editor(), "From the editor"),
            ],
            [
                (short, editor(), "From the editor"),
                (full, ours(), "From the editor"),
            ],
            [
                (short, ours(), "From the export"),
                (full, editor(), "From the editor"),
            ],
            [
                (full, editor(), "From the editor"),
                (short, ours(), "From the editor"),
            ],
        ];
        for (index, arrivals) in cases.into_iter().enumerate() {
            let home = household(db, "Photos").await;
            let (asset, _) =
                insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
            let mut served = Vec::new();
            for (name, xmp, expected) in arrivals {
                let file = Uuid::now_v7();
                pair_sidecar(db, home, asset, file, (name, 1)).await;
                served.push((file, xmp));
                let (outcome, enqueued) = run_extract(db, home, asset, served.clone(), None).await;
                assert!(matches!(outcome, JobOutcome::Done), "{index}: {outcome:?}");
                assert_eq!(kinds(&enqueued), ["photos.derive"], "{index}: {name}");
                assert_eq!(
                    revision_and_description(db, home, asset).await.1.as_deref(),
                    Some(expected),
                    "{index}: after {name}"
                );
            }
        }
    }

    #[tokio::test]
    async fn an_unknown_writer_keeps_the_order_by_name() {
        let test_db = migrated().await;
        let db = test_db.db();
        for (index, (ours, theirs, expected)) in [
            ("IMG_1.JPG.xmp", "IMG_1.xmp", "Export"),
            ("IMG_1.xmp", "IMG_1.JPG.xmp", "Unknown"),
        ]
        .into_iter()
        .enumerate()
        {
            let home = household(db, "Photos").await;
            let (asset, _) =
                insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
            let (first, second) = (Uuid::now_v7(), Uuid::now_v7());
            pair_sidecar(db, home, asset, first, (ours, 1)).await;
            pair_sidecar(db, home, asset, second, (theirs, 1)).await;
            let mut tx = crate::test_support::begin(db, home).await;
            sqlx::query("UPDATE m_photos.sidecar_files SET by_account = false WHERE file_id = $1")
                .bind(second)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let unknown = stube_xmp::render(&caption("Unknown")).into_bytes();
            let served = vec![(first, supplement("Export")), (second, unknown)];
            run_extract(db, home, asset, served, None).await;
            assert_eq!(
                revision_and_description(db, home, asset).await.1.as_deref(),
                Some(expected),
                "{index}"
            );
        }
    }

    #[tokio::test]
    async fn a_supplement_that_an_editor_rewrote_counts_as_the_editors() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, Some("etag-sidecar"), "image/jpeg", "IMG_1.JPG", 1).await;
        let (full, short) = (Uuid::now_v7(), Uuid::now_v7());
        pair_sidecar(db, home, asset, full, ("IMG_1.JPG.xmp", 1)).await;
        pair_sidecar(db, home, asset, short, ("IMG_1.xmp", 1)).await;
        let other = stube_xmp::render(&caption("Short")).into_bytes();
        let served = vec![(full, supplement("Export")), (short, other.clone())];
        run_extract(db, home, asset, served, None).await;
        assert_eq!(
            revision_and_description(db, home, asset).await.1.as_deref(),
            Some("Short")
        );

        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query("UPDATE m_photos.sidecar_files SET content_version = 2 WHERE file_id = $1")
            .bind(full)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let rewritten = stube_xmp::render(&caption("Full")).into_bytes();
        run_extract(
            db,
            home,
            asset,
            vec![(full, rewritten), (short, other)],
            None,
        )
        .await;
        assert_eq!(
            revision_and_description(db, home, asset).await.1.as_deref(),
            Some("Full"),
            "the full name comes first again"
        );
    }

    const LIVE_IDENTIFIER: &str = "6B5A1F3C-2D4E-4A7B-9C8D-0E1F2A3B4C5D";

    fn live_photo_jpeg(identifier: &str) -> Vec<u8> {
        use stube_testkit::media::{TiffValue, jpeg_with_exif, tag, tiff};

        let mut note = b"Apple iOS\0\0\x01MM\0\x01\0\x11\0\x02".to_vec();
        note.extend_from_slice(&37_u32.to_be_bytes());
        note.extend_from_slice(&28_u32.to_be_bytes());
        note.extend_from_slice(identifier.as_bytes());
        note.push(0);
        jpeg_with_exif(&tiff(
            vec![],
            vec![(tag::MAKER_NOTE, TiffValue::Undefined(note))],
            vec![],
        ))
    }

    fn live_video_mov(identifier: &str) -> Vec<u8> {
        let mut spec = stube_testkit::media::Movie::default();
        spec.brand = "qt  ";
        spec.content_identifier = Some(identifier);
        stube_testkit::media::movie(&spec)
    }

    #[tokio::test]
    async fn content_identifier_is_stored_and_cleared_on_reextraction() {
        let identifier = LIVE_IDENTIFIER;
        let live_photo = live_photo_jpeg(identifier);
        let live_video = live_video_mov(identifier);
        let plain_video = stube_testkit::media::movie(&stube_testkit::media::Movie::default());

        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for (media_type, name, live, plain) in [
            ("image/jpeg", "IMG_1.jpg", live_photo, exif_jpeg()),
            ("video/quicktime", "IMG_1.mov", live_video, plain_video),
        ] {
            let (asset, _) = insert_asset(
                db,
                home,
                None,
                media_type,
                name,
                live.len().max(plain.len()),
            )
            .await;
            for (bytes, expected) in [(live, Some(identifier)), (plain, None)] {
                let content = FixtureContent {
                    bytes,
                    etag: "etag-live".to_owned(),
                    media_type: media_type.to_owned(),
                    offline: false,
                    sidecars: Vec::new(),
                };
                let outcome =
                    run_job(db, home, asset, content, Arc::new(JobsRecorder::default())).await;
                assert!(matches!(outcome, JobOutcome::Done), "{name}");
                let mut tx = crate::test_support::begin(db, home).await;
                let stored: Option<String> = sqlx::query_scalar(
                    "SELECT content_identifier FROM m_photos.assets \
                     WHERE household_id = $1 AND id = $2",
                )
                .bind(home)
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
                sqlx::query(
                    "UPDATE m_photos.assets SET state = 'pending' \
                     WHERE household_id = $1 AND id = $2",
                )
                .bind(home)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
                tx.commit().await.unwrap();
                assert_eq!(stored.as_deref(), expected, "{name}");
            }
        }
    }

    type Round = (
        Option<(f64, f64)>,
        bool,
        Option<&'static str>,
        Option<&'static str>,
    );

    #[tokio::test]
    async fn the_place_follows_the_location_and_is_cleared_with_it() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_7.jpg", 1).await;
        let account = Uuid::now_v7();
        let content = || FixtureContent {
            bytes: exif_jpeg(),
            etag: "etag-place".to_owned(),
            media_type: "image/jpeg".to_owned(),
            offline: false,
            sidecars: Vec::new(),
        };
        // (latitude, longitude, location cleared) the member gave the photo, and the place
        // each extraction must leave.
        let rounds: [Round; 4] = [
            (None, false, None, None),
            (Some((48.1374, 11.5755)), false, Some("Munich"), Some("DE")),
            (Some((41.9028, 12.4964)), false, Some("Rome"), Some("IT")),
            (None, true, None, None),
        ];
        for (location, cleared, city, country) in rounds {
            let mut tx = crate::test_support::begin(db, home).await;
            sqlx::query(
                "INSERT INTO m_photos.asset_overrides \
                 (household_id, asset_id, latitude, longitude, location_cleared, updated_by) \
                 VALUES ($1, $2, $3, $4, $5, $6) \
                 ON CONFLICT (household_id, asset_id) DO UPDATE SET latitude = $3, longitude = $4, \
                 location_cleared = $5",
            )
            .bind(home)
            .bind(asset)
            .bind(location.map(|l| l.0))
            .bind(location.map(|l| l.1))
            .bind(cleared)
            .bind(account)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "UPDATE m_photos.assets SET state = 'pending' WHERE household_id = $1 AND id = $2",
            )
            .bind(home)
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            let outcome = run_job(
                db,
                home,
                asset,
                content(),
                Arc::new(JobsRecorder::default()),
            )
            .await;

            assert!(matches!(outcome, JobOutcome::Done));
            let mut tx = crate::test_support::begin(db, home).await;
            let stored: (Option<f64>, Option<String>, Option<String>, i16) = sqlx::query_as(
                "SELECT latitude, place_city, place_country, place_version \
                 FROM m_photos.assets WHERE household_id = $1 AND id = $2",
            )
            .bind(home)
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(stored.0.is_some(), location.is_some(), "{location:?}");
            assert_eq!(
                (stored.1.as_deref(), stored.2.as_deref(), stored.3),
                (city, country, crate::place::VERSION),
                "{location:?}"
            );
        }
    }

    #[tokio::test]
    async fn sets_metadata_and_enqueues_derive() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let asset = Uuid::now_v7();
        let original = exif_jpeg();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, origin, kind, media_type, size, \
              file_name, folder_path, state, taken_local, taken_at, tz_known, taken_source) \
             VALUES ($1, $2, $3, 1, 'managed', 'photo', 'image/jpeg', $4, \
                     'IMG_0001.jpg', 'Camera', 'pending', $5, $6, false, 'file-time')",
        )
        .bind(home)
        .bind(asset)
        .bind(file.uuid())
        .bind(i64::try_from(original.len()).unwrap())
        .bind(PrimitiveDateTime::new(
            time::Date::from_calendar_date(2026, time::Month::January, 2).unwrap(),
            time::Time::from_hms(3, 4, 5).unwrap(),
        ))
        .bind(OffsetDateTime::UNIX_EPOCH)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let jobs = Arc::new(JobsRecorder::default());
        let events = Arc::new(EventRecorder::default());
        let ctx = context(db, original, jobs.clone(), events);
        let job = JobCtx::new(
            JobId::new(),
            "photos.extract",
            Some(home),
            1,
            Arc::new(JobControl),
        );
        let payload = ExtractPayload {
            asset,
            content_version: 1,
        };
        let context = Arc::new(OnceLock::new());
        context.set(ctx).unwrap();
        let outcome = ExtractJob::new(context)
            .run(job, serde_json::to_string(&payload).unwrap())
            .await;
        assert!(matches!(outcome, JobOutcome::Done));

        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let row: (
            String,
            Option<i32>,
            Option<i32>,
            Option<String>,
            Option<i16>,
            i16,
        ) = sqlx::query_as(
            "SELECT taken_source, width, height, camera_make, tz_offset_min, exif_version \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            row,
            (
                "exif".to_owned(),
                Some(4032),
                Some(3024),
                Some("Google".to_owned()),
                Some(120),
                crate::reread::VERSION
            )
        );

        let requests = jobs.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, "photos.derive");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&requests[0].payload).unwrap(),
            json!({"asset": asset, "content_version": 1})
        );
    }

    #[tokio::test]
    async fn extraction_falls_back_to_files_mtime() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let mut movie = stube_testkit::media::Movie::default();
        movie.creation = 0;
        let bytes = stube_testkit::media::movie(&movie);
        let (asset, _) =
            insert_asset(db, home, None, "video/quicktime", "clip.mov", bytes.len()).await;
        let content = FixtureContent {
            bytes,
            etag: "v1".into(),
            media_type: "video/quicktime".into(),
            offline: false,
            sidecars: vec![],
        };
        let outcome = run_job(db, home, asset, content, Arc::new(JobsRecorder::default())).await;
        assert!(matches!(outcome, JobOutcome::Done));
        let mut tx = crate::test_support::begin(db, home).await;
        let result: (String, OffsetDateTime) =
            sqlx::query_as("SELECT taken_source, taken_at FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        assert_eq!(
            result,
            (
                "file-time".into(),
                time::macros::datetime!(2026-03-04 05:06 UTC)
            )
        );
    }

    #[tokio::test]
    async fn offline_mount_retries() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 12).await;
        let jobs = Arc::new(JobsRecorder::default());
        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: b"offline".to_vec(),
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: true,
                sidecars: vec![],
            },
            jobs.clone(),
        )
        .await;

        assert!(matches!(
            outcome,
            JobOutcome::Retry { ref code, .. } if code.as_str() == "source-unavailable"
        ));
        assert!(jobs.0.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn changed_etag_restarts() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, Some("old-etag"), "image/jpeg", "IMG_1.jpg", 12).await;
        let jobs = Arc::new(JobsRecorder::default());
        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: exif_jpeg(),
                etag: "new-etag".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            jobs.clone(),
        )
        .await;

        assert!(matches!(
            outcome,
            JobOutcome::Retry { ref code, .. } if code.as_str() == "source-changed"
        ));
        assert!(jobs.0.lock().unwrap().is_empty());
    }

    /// A JPEG whose XMP packet says `caption` and is followed by `rest` bytes of picture.
    fn captioned_jpeg(caption: &str, rest: usize) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8, 0xff, 0xe1];
        bytes.extend_from_slice(b"\x04\x00http://ns.adobe.com/xap/1.0/\0");
        bytes.extend_from_slice(stube_xmp::render(&self::caption(caption)).as_bytes());
        bytes.extend_from_slice(b"\xff\xda");
        bytes.extend((0..rest).map(|at| u8::try_from(at * 37 % 251).unwrap()));
        bytes
    }

    #[tokio::test]
    async fn the_caption_in_a_small_and_in_a_large_picture_is_kept() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for rest in [0, 59_000, 2_900_000] {
            let bytes = captioned_jpeg("Lake at dawn", rest);
            let (asset, _) =
                insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", bytes.len()).await;
            let outcome = run_job(
                db,
                home,
                asset,
                FixtureContent {
                    bytes,
                    etag: "etag-v1".to_owned(),
                    media_type: "image/jpeg".to_owned(),
                    offline: false,
                    sidecars: vec![],
                },
                Arc::new(JobsRecorder::default()),
            )
            .await;

            assert!(matches!(outcome, JobOutcome::Done), "{rest}");
            let mut tx = ModuleTxSource::new(db.clone(), "photos")
                .unwrap()
                .begin(&TxScope::for_job(home, "photos.test"))
                .await
                .unwrap();
            let description: Option<String> = sqlx::query_scalar(
                "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
            )
            .bind(home)
            .bind(asset)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            assert_eq!(description.as_deref(), Some("Lake at dawn"), "{rest}");
        }
    }

    #[tokio::test]
    async fn oversized_xmp_truncated_not_failed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let mut xmp = stube_xmp::Metadata::default();
        xmp.description = Some("x".repeat(stube_xmp::MAX_PACKET_BYTES + 128));
        let packet = stube_xmp::render(&xmp).into_bytes();
        let (asset, _) =
            insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", packet.len()).await;
        let jobs = Arc::new(JobsRecorder::default());
        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes: packet,
                etag: "etag-v1".to_owned(),
                media_type: "image/jpeg".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            jobs,
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let description: String = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description.len(), stube_xmp::MAX_STRING_BYTES);
    }

    #[tokio::test]
    async fn png_without_exif_persists_raster_dimensions_for_derivation() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(RgbImage::new(13, 9))
            .write_to(&mut bytes, ImageFormat::Png)
            .unwrap();
        let bytes = bytes.into_inner();
        let (asset, _) = insert_asset(
            db,
            home,
            Some("png-etag"),
            "application/octet-stream",
            "no-exif.png",
            bytes.len(),
        )
        .await;
        let jobs = Arc::new(JobsRecorder::default());

        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes,
                etag: "png-etag".to_owned(),
                media_type: "application/octet-stream".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            jobs,
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let dimensions: (Option<i32>, Option<i32>) = sqlx::query_as(
            "SELECT width, height FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(dimensions, (Some(13), Some(9)));
    }

    /// A HEIC written by another tool, 640 by 480 with no EXIF pixel size, run through the
    /// extract job; the stored size, or `None` for both when the file gave none.
    async fn extracted_size(bytes: Vec<u8>) -> (Option<i32>, Option<i32>) {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(
            db,
            home,
            Some("heic-etag"),
            "image/heic",
            "IMG_0900.HEIC",
            bytes.len(),
        )
        .await;

        let outcome = run_job(
            db,
            home,
            asset,
            FixtureContent {
                bytes,
                etag: "heic-etag".to_owned(),
                media_type: "image/heic".to_owned(),
                offline: false,
                sidecars: vec![],
            },
            Arc::new(JobsRecorder::default()),
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let size = sqlx::query_as(
            "SELECT width, height FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        size
    }

    const HEIC_WITHOUT_SIZE: &[u8] = include_bytes!("../testdata/no-exif-size.heic");

    #[tokio::test]
    async fn heic_without_an_exif_size_gets_its_size_from_the_container() {
        assert_eq!(
            extracted_size(HEIC_WITHOUT_SIZE.to_vec()).await,
            (Some(640), Some(480))
        );
    }

    #[tokio::test]
    async fn a_rotated_heic_is_stored_as_it_is_displayed() {
        let mut bytes = HEIC_WITHOUT_SIZE.to_vec();
        let at = bytes
            .windows(4)
            .position(|window| window == b"irot")
            .unwrap()
            + 4;
        bytes[at] = 1;

        assert_eq!(extracted_size(bytes).await, (Some(480), Some(640)));
    }

    #[tokio::test]
    async fn a_heic_with_broken_boxes_has_no_size_and_extraction_still_ends() {
        let mut cut = HEIC_WITHOUT_SIZE.to_vec();
        cut.truncate(0x140);
        let mut damaged = HEIC_WITHOUT_SIZE.to_vec();
        let at = damaged
            .windows(4)
            .position(|window| window == b"iprp")
            .unwrap()
            - 4;
        damaged[at..at + 4].copy_from_slice(&[0xff; 4]);

        for bytes in [cut, damaged] {
            assert_eq!(extracted_size(bytes).await, (None, None));
        }
    }

    #[test]
    fn mwg_regions_are_parsed_for_hook() {
        let packet = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
          xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
          <rdf:Description xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/"
            xmlns:stDim="http://ns.adobe.com/xmp/sType/Dimensions#"
            xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#">
            <mwg-rs:Regions rdf:parseType="Resource">
              <mwg-rs:AppliedToDimensions stDim:w="100" stDim:h="100" stDim:unit="pixel"/>
              <mwg-rs:RegionList><rdf:Bag><rdf:li rdf:parseType="Resource">
                <mwg-rs:Type>Face</mwg-rs:Type><mwg-rs:Name>Alice</mwg-rs:Name>
                <mwg-rs:Area stArea:x="0.5" stArea:y="0.4" stArea:w="0.1" stArea:h="0.12" stArea:unit="normalized"/>
              </rdf:li></rdf:Bag></mwg-rs:RegionList>
            </mwg-rs:Regions>
          </rdf:Description></rdf:RDF></x:xmpmeta>"#;

        let regions = embedded_xmp(Uuid::nil(), packet).unwrap().regions;

        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].name.as_deref(), Some("Alice"));
    }

    #[test]
    fn embedded_only_resolution_keeps_named_faces() {
        let packet = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF
          xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
          <rdf:Description xmlns:mwg-rs="http://www.metadataworkinggroup.com/schemas/regions/"
            xmlns:stDim="http://ns.adobe.com/xmp/sType/Dimensions#"
            xmlns:stArea="http://ns.adobe.com/xmp/sType/Area#">
            <mwg-rs:Regions rdf:parseType="Resource">
              <mwg-rs:AppliedToDimensions stDim:w="100" stDim:h="100" stDim:unit="pixel"/>
              <mwg-rs:RegionList><rdf:Bag>
                <rdf:li rdf:parseType="Resource">
                  <mwg-rs:Type>Face</mwg-rs:Type><mwg-rs:Name>Alice</mwg-rs:Name>
                  <mwg-rs:Area stArea:x="0.5" stArea:y="0.4" stArea:w="0.1" stArea:h="0.12" stArea:unit="normalized"/>
                </rdf:li>
                <rdf:li rdf:parseType="Resource">
                  <mwg-rs:Type>Face</mwg-rs:Type>
                  <mwg-rs:Area stArea:x="0.2" stArea:y="0.2" stArea:w="0.1" stArea:h="0.1" stArea:unit="normalized"/>
                </rdf:li>
              </rdf:Bag></mwg-rs:RegionList>
            </mwg-rs:Regions>
          </rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let embedded = embedded_xmp(Uuid::nil(), packet).unwrap();
        assert_eq!(embedded.regions.len(), 2);

        let resolved = crate::meta::precedence::resolve(&crate::meta::precedence::Sources {
            embedded: Some(&embedded),
            ..crate::meta::precedence::Sources::default()
        });

        assert_eq!(resolved.named_regions.len(), 1);
        assert_eq!(resolved.named_regions[0].name, "Alice");
        assert_eq!(resolved.named_regions[0].area.x, 0.5);
    }

    /// A sidecar with `space_id = NULL` (unknown legacy scope) must never be loaded,
    /// even when it is paired with the asset and all other conditions match.
    #[tokio::test]
    async fn extraction_ignores_null_scope_sidecar() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.JPG", 1).await;
        let sidecar = Uuid::now_v7();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, asset_id) \
             VALUES ($1, $2, 1, 'Camera', 'IMG_1', 'IMG_1.JPG.xmp', $3)",
        )
        .bind(home)
        .bind(sidecar)
        .bind(asset)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some("null scope xmp".to_owned());
        let outcome = extract_ingest_asset_with_content(
            db,
            home,
            asset,
            exif_jpeg_2019(),
            "image/jpeg",
            vec![(sidecar, stube_xmp::render(&metadata).into_bytes())],
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");

        let mut tx = crate::test_support::begin(db, home).await;
        let description: Option<String> = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description, None, "null-scope sidecar must not be loaded");
    }

    /// A sidecar whose `space_id` differs from the asset's `space_id` must never be
    /// loaded, even when it is paired via `asset_id`. This prevents cross-space metadata
    /// leakage when the pairing row is stale (e.g. from before the space fix).
    #[tokio::test]
    async fn extraction_ignores_cross_space_sidecar() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_2.JPG", 1).await;
        let other_space = Uuid::now_v7();
        let sidecar = Uuid::now_v7();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, asset_id, \
              space_id) \
             VALUES ($1, $2, 1, 'Camera', 'IMG_2', 'IMG_2.JPG.xmp', $3, $4)",
        )
        .bind(home)
        .bind(sidecar)
        .bind(asset)
        .bind(other_space)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut metadata = stube_xmp::Metadata::default();
        metadata.description = Some("cross space xmp".to_owned());
        let outcome = extract_ingest_asset_with_content(
            db,
            home,
            asset,
            exif_jpeg_2019(),
            "image/jpeg",
            vec![(sidecar, stube_xmp::render(&metadata).into_bytes())],
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done), "{outcome:?}");

        let mut tx = crate::test_support::begin(db, home).await;
        let description: Option<String> = sqlx::query_scalar(
            "SELECT description FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(description, None, "cross-space sidecar must not be loaded");
    }

    /// What [`super::read_exif`] finds in a photo of `bytes`, and what it read after the head.
    async fn exif_of(bytes: Vec<u8>) -> (Option<String>, Vec<ByteRange>) {
        let head = bytes[..bytes.len().min(super::HEADER_LIMIT)].to_vec();
        let size = bytes.len() as u64;
        let reads = Arc::new(Mutex::new(Vec::new()));
        let content = Recording {
            inner: fixture(bytes, "image/heic"),
            reads: reads.clone(),
        };
        let scope = TxScope::for_job(stube_sdk::HouseholdId::new(), "photos.test");
        let file = GlobalId::from_parts("files", "file", Uuid::now_v7()).unwrap();
        let found = super::read_exif(&content, &scope, &file, "etag-v1", size, &head)
            .await
            .unwrap();
        let taken = found.map(|meta| {
            assert_eq!((meta.width, meta.height), (None, None));
            meta.taken.unwrap().local.to_string()
        });
        let reads = reads.lock().unwrap().clone();
        (taken, reads)
    }

    /// A HEIC whose camera data, from 2025, has this much picture before and after it.
    fn heic_amid(before: usize, after: usize) -> Vec<u8> {
        stube_testkit::media::heic_with_exif_item_amid(&exif_item(), before, after)
    }

    fn exif_item() -> Vec<u8> {
        let sample = &include_bytes!("../testdata/exif-without-marker.heic")[..];
        let tiff = stube_image_size::heif::exif(sample).unwrap();
        [&[0; 4], tiff].concat()
    }

    #[tokio::test]
    async fn camera_data_behind_the_picture_is_read_where_the_container_says() {
        let length = exif_item().len() as u64;
        // At the end, in the middle, and across the end of what is read first.
        for (before, after) in [
            (6 << 20, 0),
            (5 << 20, 5 << 20),
            (super::HEADER_LIMIT - 200, 1 << 20),
        ] {
            let file = heic_amid(before, after);
            let first = (file.len() - after) as u64 - length;

            let (taken, reads) = exif_of(file).await;

            assert_eq!(taken.as_deref(), Some("2025-07-14 15:16:17.0"), "{before}");
            let last = first + length - 1;
            assert_eq!(reads, [ByteRange::Bounded { first, last }], "{before}");
        }
    }

    #[tokio::test]
    async fn nothing_more_is_read_of_a_photo_that_names_no_place_behind_the_picture() {
        // Found at once; cut off in the middle of the camera data; larger than what is read of
        // an image; no HEIF image; camera data that no reader understands.
        let mut short = heic_amid(6 << 20, 0);
        short.truncate(short.len() - 1);
        let huge = stube_testkit::media::heic_with_exif_item_amid(
            &vec![0; super::HEADER_LIMIT + 1],
            5 << 20,
            0,
        );
        for (file, found) in [
            (heic_amid(0, 6 << 20), true),
            (short, false),
            (huge, false),
            (vec![0xff; 6 << 20], false),
            (
                stube_testkit::media::heic_with_exif_item(b"\0\0\0\0no"),
                false,
            ),
        ] {
            let (taken, reads) = exif_of(file).await;

            assert_eq!(taken.is_some(), found);
            assert_eq!(reads, []);
        }
    }

    #[tokio::test]
    async fn a_large_heic_with_its_camera_data_at_the_end_gets_its_date() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let file = heic_amid(6 << 20, 0);
        let (asset, _) = insert_asset(db, home, None, "image/heic", "large.heic", file.len()).await;

        let jobs = Arc::new(JobsRecorder::default());
        let outcome = run_job(db, home, asset, fixture(file, "image/heic"), jobs).await;

        assert!(matches!(
            outcome,
            JobOutcome::Done | JobOutcome::Permanent { .. }
        ));
        let mut tx = crate::test_support::begin(db, home).await;
        let (source, model): (String, Option<String>) =
            sqlx::query_as("SELECT taken_source, camera_model FROM m_photos.assets WHERE id = $1")
                .bind(asset)
                .fetch_one(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            (source.as_str(), model.as_deref()),
            ("exif", Some("Camera 7"))
        );
    }

    /// Content that records every read, to prove what a job did not open.
    struct Recording {
        inner: FixtureContent,
        reads: Arc<Mutex<Vec<ByteRange>>>,
    }

    impl Content for Recording {
        fn read<'a>(
            &'a self,
            scope: &'a TxScope,
            file: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            self.reads.lock().unwrap().push(range);
            self.inner.read(scope, file, range)
        }

        fn read_for<'a>(
            &'a self,
            scope: &'a TxScope,
            object: &'a GlobalId,
            via: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            self.inner.read_for(scope, object, via, range)
        }
    }

    struct NoModules;

    impl stube_sdk::household_modules::HouseholdModules for NoModules {
        fn is_enabled<'a>(
            &'a self,
            _: stube_sdk::HouseholdId,
            _: &'a str,
        ) -> BoxFuture<'a, Result<bool, Problem>> {
            Box::pin(async { Ok(false) })
        }

        fn enabled_set(
            &self,
            _: stube_sdk::HouseholdId,
        ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
            Box::pin(async { Ok(std::collections::BTreeSet::new()) })
        }
    }

    struct Identified {
        identifier: Option<String>,
        version: Option<i64>,
        revision: i64,
        state: String,
    }

    async fn identified(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> Identified {
        let mut tx = crate::test_support::begin(db, home).await;
        let (identifier, version, revision, state) = sqlx::query_as(
            "SELECT content_identifier, identifier_version, revision, state \
             FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        Identified {
            identifier,
            version,
            revision,
            state,
        }
    }

    async fn update_asset(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        set: &'static str,
    ) {
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query(set)
            .bind(home)
            .bind(asset)
            .execute(tx.conn())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    const MAKE_READY: &str = "UPDATE m_photos.assets SET state = 'ready' \
         WHERE household_id = $1 AND id = $2";

    struct IdentifyRun {
        outcome: JobOutcome,
        reads: usize,
        ranges: Vec<ByteRange>,
        jobs: usize,
        kinds: Vec<String>,
        events: usize,
    }

    async fn run_identify(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        content_version: i64,
        content: FixtureContent,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
    ) -> IdentifyRun {
        run_identify_with(
            crate::test_support::pairing_off(),
            db,
            home,
            asset,
            content_version,
            content,
            modules,
        )
        .await
    }

    async fn run_identify_with(
        config: serde_json::Value,
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        content_version: i64,
        content: FixtureContent,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
    ) -> IdentifyRun {
        let reads = Arc::new(Mutex::new(Vec::new()));
        let jobs = Arc::new(JobsRecorder::default());
        let events = Arc::new(EventRecorder::default());
        let ctx = context_with_config(
            config,
            db,
            Arc::new(Recording {
                inner: content,
                reads: reads.clone(),
            }),
            modules,
            jobs.clone(),
            events.clone(),
            Arc::new(UnusedBlobs),
        );
        let module_context = Arc::new(OnceLock::new());
        module_context.set(ctx).unwrap();
        let outcome = crate::identify::IdentifyJob::new(module_context)
            .run(
                JobCtx::new(
                    JobId::new(),
                    "photos.identify",
                    Some(home),
                    1,
                    Arc::new(JobControl),
                ),
                json!({"asset": asset, "content_version": content_version}).to_string(),
            )
            .await;
        let ranges = reads.lock().unwrap().clone();
        let kinds: Vec<String> = jobs
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.kind.clone())
            .collect();
        IdentifyRun {
            outcome,
            reads: ranges.len(),
            ranges,
            jobs: kinds.len(),
            kinds,
            events: events.0.lock().unwrap().len(),
        }
    }

    fn fixture(bytes: Vec<u8>, media_type: &str) -> FixtureContent {
        FixtureContent {
            bytes,
            etag: "etag-v1".to_owned(),
            media_type: media_type.to_owned(),
            offline: false,
            sidecars: Vec::new(),
        }
    }

    fn all_modules() -> Arc<dyn stube_sdk::household_modules::HouseholdModules> {
        Arc::new(stube_testkit::fakes::AllModulesOn)
    }

    #[tokio::test]
    async fn identify_reads_photo_and_video_identifiers_without_derivation() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for (media_type, name, bytes) in [
            ("image/jpeg", "IMG_1.jpg", live_photo_jpeg(LIVE_IDENTIFIER)),
            (
                "video/quicktime",
                "IMG_1.mov",
                live_video_mov(LIVE_IDENTIFIER),
            ),
        ] {
            let (asset, _) = insert_asset(db, home, None, media_type, name, bytes.len()).await;
            update_asset(db, home, asset, MAKE_READY).await;
            let before = identified(db, home, asset).await;

            let run = run_identify(
                db,
                home,
                asset,
                1,
                fixture(bytes, media_type),
                all_modules(),
            )
            .await;

            assert!(matches!(run.outcome, JobOutcome::Done), "{name}");
            let after = identified(db, home, asset).await;
            assert_eq!(after.identifier.as_deref(), Some(LIVE_IDENTIFIER), "{name}");
            assert_eq!(after.version, Some(1), "{name}");
            assert_eq!(after.revision, before.revision, "{name}");
            assert_eq!(after.state, "ready", "{name}");
            assert_eq!(
                (run.jobs, run.events),
                (0, 0),
                "{name}: no derive, no event"
            );
        }
    }

    async fn identify_pair_kinds(gate: bool) -> Vec<String> {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let size = live_photo_jpeg(LIVE_IDENTIFIER).len();
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", size).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify_with(
            json!({"live_photos_pairing": gate}),
            db,
            home,
            asset,
            1,
            fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        run.kinds
    }

    #[tokio::test]
    async fn identify_enqueues_pairing_for_a_ready_asset_it_updated() {
        assert_eq!(identify_pair_kinds(true).await, vec!["photos.pair"]);
    }

    #[tokio::test]
    async fn identify_enqueues_no_pairing_while_the_gate_is_off() {
        assert_eq!(identify_pair_kinds(false).await, Vec::<String>::new());
    }

    #[tokio::test]
    async fn identify_marks_a_file_without_an_identifier() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) =
            insert_asset(db, home, None, "image/jpeg", "IMG_2.jpg", exif_jpeg().len()).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(exif_jpeg(), "image/jpeg"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        let after = identified(db, home, asset).await;
        assert_eq!((after.identifier, after.version), (None, Some(1)));
    }

    #[tokio::test]
    async fn identify_skips_a_stale_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;
        update_asset(
            db,
            home,
            asset,
            "UPDATE m_photos.assets SET content_version = 2 WHERE household_id = $1 AND id = $2",
        )
        .await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(run.reads, 0);
        let after = identified(db, home, asset).await;
        assert_eq!((after.identifier, after.version), (None, None));
    }

    #[tokio::test]
    async fn identify_skips_trashed_unready_and_already_identified_assets() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let cases: [(&str, &'static str); 3] = [
            (
                "trashed",
                "UPDATE m_photos.assets SET state = 'ready', trashed_at = now() \
                 WHERE household_id = $1 AND id = $2",
            ),
            ("unready", "SELECT $1, $2"),
            (
                "already identified",
                "UPDATE m_photos.assets SET state = 'ready', identifier_version = 1, \
                 content_identifier = 'KEEP' WHERE household_id = $1 AND id = $2",
            ),
        ];
        for (why, set) in cases {
            let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
            let mut tx = crate::test_support::begin(db, home).await;
            sqlx::query(set)
                .bind(home)
                .bind(asset)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let before = identified(db, home, asset).await;

            let run = run_identify(
                db,
                home,
                asset,
                1,
                fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
                all_modules(),
            )
            .await;

            assert!(matches!(run.outcome, JobOutcome::Done), "{why}");
            assert_eq!(run.reads, 0, "{why}");
            let after = identified(db, home, asset).await;
            assert_eq!(after.identifier, before.identifier, "{why}");
            assert_eq!(after.version, before.version, "{why}");
        }
    }

    #[tokio::test]
    async fn identify_marks_ineligible_media_without_reading() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for (media_type, name, etag) in [
            ("image/png", "a.png", None),
            ("video/mp4", "a.mp4", Some("etag-old")),
        ] {
            let (asset, _) = insert_asset(db, home, etag, media_type, name, 8).await;
            update_asset(db, home, asset, MAKE_READY).await;

            let run = run_identify(
                db,
                home,
                asset,
                1,
                fixture(test_png_bytes(), media_type),
                all_modules(),
            )
            .await;

            assert!(matches!(run.outcome, JobOutcome::Done), "{name}");
            assert_eq!(run.reads, 0, "{name}");
            let after = identified(db, home, asset).await;
            assert_eq!((after.identifier, after.version), (None, Some(1)), "{name}");
        }
    }

    #[tokio::test]
    async fn identify_does_nothing_for_a_household_without_photos() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
            Arc::new(NoModules),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(run.reads, 0);
        let after = identified(db, home, asset).await;
        assert_eq!((after.identifier, after.version), (None, None));
    }

    #[tokio::test]
    async fn identify_retries_an_offline_mount() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;
        let mut content = fixture(b"offline".to_vec(), "image/jpeg");
        content.offline = true;

        let run = run_identify(db, home, asset, 1, content, all_modules()).await;

        assert!(matches!(
            run.outcome,
            JobOutcome::Retry { ref code, .. } if code.as_str() == "source-unavailable"
        ));
        let after = identified(db, home, asset).await;
        assert_eq!((after.identifier, after.version), (None, None));
    }

    #[tokio::test]
    async fn extract_sets_identifier_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;

        let outcome = run_job(
            db,
            home,
            asset,
            fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
            Arc::new(JobsRecorder::default()),
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        let after = identified(db, home, asset).await;
        assert_eq!(after.identifier.as_deref(), Some(LIVE_IDENTIFIER));
        assert_eq!(after.version, Some(1));
    }

    #[tokio::test]
    async fn identify_jobs_deduplicate_per_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let jobs = Arc::new(JobsRecorder::default());
        let ctx = context_with_services(
            db,
            Arc::new(fixture(Vec::new(), "image/jpeg")),
            all_modules(),
            jobs.clone(),
            Arc::new(EventRecorder::default()),
            Arc::new(UnusedBlobs),
        );
        let asset = Uuid::now_v7();
        let mut tx = crate::test_support::begin(db, home).await;
        for version in [1, 1, 2] {
            crate::identify::enqueue_identify(&ctx, &mut tx, asset, version)
                .await
                .unwrap();
        }

        let keys: Vec<_> = jobs
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|job| (job.kind.clone(), job.dedup_key.clone().unwrap()))
            .collect();
        let key = |version: i64| {
            (
                "photos.identify".to_owned(),
                format!("identify:{asset}:{version}"),
            )
        };
        assert_eq!(keys, [key(1), key(1), key(2)]);
    }

    #[tokio::test]
    async fn extract_stores_the_read_etag() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
        let mut content = fixture(exif_jpeg(), "image/jpeg");
        content.etag = "\"c1-read\"".to_owned();

        let outcome = run_job(db, home, asset, content, Arc::new(JobsRecorder::default())).await;

        assert!(matches!(outcome, JobOutcome::Done));
        let mut tx = crate::test_support::begin(db, home).await;
        let stored: Option<String> = sqlx::query_scalar(
            "SELECT file_etag FROM m_photos.assets WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(stored.as_deref(), Some("\"c1-read\""));
    }

    #[tokio::test]
    async fn identify_reads_octet_stream_mov_and_heic() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        for (name, bytes) in [
            ("IMG_1.MOV", live_video_mov(LIVE_IDENTIFIER)),
            ("IMG_1.HEIC", live_photo_jpeg(LIVE_IDENTIFIER)),
        ] {
            let (asset, _) = insert_asset(
                db,
                home,
                None,
                "application/octet-stream",
                name,
                bytes.len(),
            )
            .await;
            update_asset(db, home, asset, MAKE_READY).await;

            let run = run_identify(
                db,
                home,
                asset,
                1,
                fixture(bytes, "application/octet-stream"),
                all_modules(),
            )
            .await;

            assert!(matches!(run.outcome, JobOutcome::Done), "{name}");
            assert!(run.reads > 0, "{name}");
            let after = identified(db, home, asset).await;
            assert_eq!(after.identifier.as_deref(), Some(LIVE_IDENTIFIER), "{name}");
        }

        let (asset, _) = insert_asset(db, home, None, "application/octet-stream", "x.png", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;
        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(test_png_bytes(), "application/octet-stream"),
            all_modules(),
        )
        .await;
        assert_eq!(run.reads, 0);
        let after = identified(db, home, asset).await;
        assert_eq!((after.identifier, after.version), (None, Some(1)));
    }

    async fn set_columns(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
        set: &'static str,
    ) {
        update_asset(db, home, asset, set).await;
    }

    async fn etag_and_identifier(
        db: &stube_db::Db,
        home: stube_sdk::HouseholdId,
        asset: Uuid,
    ) -> (Option<String>, Option<String>) {
        let mut tx = crate::test_support::begin(db, home).await;
        sqlx::query_as(
            "SELECT file_etag, content_identifier FROM m_photos.assets \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn identify_backfills_a_missing_etag_for_the_same_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let bytes = live_video_mov(LIVE_IDENTIFIER);
        let (asset, _) =
            insert_asset(db, home, None, "video/quicktime", "IMG_1.MOV", bytes.len()).await;
        set_columns(
            db,
            home,
            asset,
            "UPDATE m_photos.assets SET state = 'ready', identifier_version = 1, \
             content_identifier = 'KEEP' WHERE household_id = $1 AND id = $2",
        )
        .await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(bytes, "video/quicktime"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        let (etag, identifier) = etag_and_identifier(db, home, asset).await;
        assert_eq!(etag.as_deref(), Some("etag-v1"));
        assert_eq!(
            identifier.as_deref(),
            Some("KEEP"),
            "the read version keeps its identifier"
        );
    }

    #[tokio::test]
    async fn identify_never_overwrites_a_present_etag() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let bytes = live_video_mov(LIVE_IDENTIFIER);
        let (asset, _) = insert_asset(
            db,
            home,
            Some("etag-v1"),
            "video/quicktime",
            "IMG_1.MOV",
            bytes.len(),
        )
        .await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(bytes, "video/quicktime"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        let (etag, identifier) = etag_and_identifier(db, home, asset).await;
        assert_eq!(etag.as_deref(), Some("etag-v1"));
        assert_eq!(identifier.as_deref(), Some(LIVE_IDENTIFIER));

        // Marked and tagged: nothing left to do, so nothing is read.
        let again = run_identify(
            db,
            home,
            asset,
            1,
            fixture(live_video_mov(LIVE_IDENTIFIER), "video/quicktime"),
            all_modules(),
        )
        .await;
        assert_eq!(again.reads, 0);
    }

    #[tokio::test]
    async fn identify_stores_the_etag_of_an_ineligible_video_without_an_identifier() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(
            db,
            home,
            None,
            "video/mp4",
            "IMG_1.MP4",
            live_video_mov(LIVE_IDENTIFIER).len(),
        )
        .await;
        update_asset(db, home, asset, MAKE_READY).await;
        let before = identified(db, home, asset).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(live_video_mov(LIVE_IDENTIFIER), "video/mp4"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        let (etag, identifier) = etag_and_identifier(db, home, asset).await;
        assert_eq!(etag.as_deref(), Some("etag-v1"));
        assert_eq!(identifier, None);
        let after = identified(db, home, asset).await;
        assert_eq!(after.version, Some(1));
        assert_eq!(after.revision, before.revision);
        assert_eq!(after.state, "ready");
        assert_eq!((run.jobs, run.events), (0, 0));
    }

    #[tokio::test]
    async fn identify_reads_at_most_one_byte_for_an_etag_only_recovery() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "video/mp4", "IMG_1.MP4", 4096).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(vec![7; 4096], "video/mp4"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(run.ranges, [ByteRange::Bounded { first: 0, last: 0 }]);
    }

    #[tokio::test]
    async fn identify_never_replaces_a_stored_etag_and_skips_a_moved_version() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (tagged, _) =
            insert_asset(db, home, Some("etag-old"), "video/mp4", "IMG_1.MP4", 8).await;
        update_asset(db, home, tagged, MAKE_READY).await;
        let (moved, _) = insert_asset(db, home, None, "video/mp4", "IMG_2.MP4", 8).await;
        update_asset(db, home, moved, MAKE_READY).await;
        update_asset(
            db,
            home,
            moved,
            "UPDATE m_photos.assets SET content_version = 2 WHERE household_id = $1 AND id = $2",
        )
        .await;

        for (asset, why) in [(tagged, "stored etag"), (moved, "moved version")] {
            let run = run_identify(
                db,
                home,
                asset,
                1,
                fixture(vec![7; 64], "video/mp4"),
                all_modules(),
            )
            .await;
            assert!(matches!(run.outcome, JobOutcome::Done), "{why}");
            assert_eq!(run.reads, 0, "{why}");
        }

        let (etag, _) = etag_and_identifier(db, home, tagged).await;
        assert_eq!(etag.as_deref(), Some("etag-old"));
        let (etag, _) = etag_and_identifier(db, home, moved).await;
        assert_eq!(etag, None);
    }

    #[tokio::test]
    async fn identify_retries_an_etag_recovery_while_the_source_is_offline() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "video/mp4", "IMG_1.MP4", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;
        let mut content = fixture(vec![7; 64], "video/mp4");
        content.offline = true;

        let run = run_identify(db, home, asset, 1, content, all_modules()).await;

        assert!(matches!(
            run.outcome,
            JobOutcome::Retry { ref code, .. } if code.as_str() == "source-unavailable"
        ));
        let (etag, _) = etag_and_identifier(db, home, asset).await;
        assert_eq!(etag, None);
        assert_eq!(identified(db, home, asset).await.version, None);
    }

    #[tokio::test]
    async fn identify_leaves_ineligible_photos_unchanged() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/png", "a.png", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(test_png_bytes(), "image/png"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(run.reads, 0);
        let (etag, identifier) = etag_and_identifier(db, home, asset).await;
        assert_eq!((etag, identifier), (None, None));
        assert_eq!(identified(db, home, asset).await.version, Some(1));
    }

    /// Runs identify over a ready MP4 without an etag, whose stored size is `size`.
    async fn run_mp4_etag_recovery(
        config: serde_json::Value,
        modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
        adjust: Option<&'static str>,
        size: usize,
    ) -> (IdentifyRun, Option<String>) {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "video/mp4", "IMG_1.MP4", size).await;
        update_asset(db, home, asset, MAKE_READY).await;
        if let Some(adjust) = adjust {
            update_asset(db, home, asset, adjust).await;
        }

        let run = run_identify_with(
            config,
            db,
            home,
            asset,
            1,
            fixture(vec![7; 64], "video/mp4"),
            modules,
        )
        .await;

        let (etag, _) = etag_and_identifier(db, home, asset).await;
        (run, etag)
    }

    #[tokio::test]
    async fn identify_etag_recovery_enqueues_pairing_for_a_ready_video_when_enabled() {
        let (run, etag) = run_mp4_etag_recovery(
            json!({"live_photos_pairing": true}),
            all_modules(),
            None,
            64,
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(etag.as_deref(), Some("etag-v1"));
        assert_eq!(run.kinds, vec!["photos.pair"]);
    }

    #[tokio::test]
    async fn identify_etag_recovery_enqueues_no_pairing_when_disabled_unchanged_or_stale() {
        let cases: [(&str, bool, bool, Option<&'static str>); 4] = [
            ("gate off", false, true, None),
            ("photos disabled", true, false, None),
            (
                "etag already stored",
                true,
                true,
                Some(
                    "UPDATE m_photos.assets SET file_etag = 'etag-old' \
                     WHERE household_id = $1 AND id = $2",
                ),
            ),
            (
                "content version moved",
                true,
                true,
                Some(
                    "UPDATE m_photos.assets SET content_version = 2 \
                     WHERE household_id = $1 AND id = $2",
                ),
            ),
        ];
        for (why, gate, enabled, adjust) in cases {
            let modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> = if enabled {
                all_modules()
            } else {
                Arc::new(NoModules)
            };
            let (run, _) =
                run_mp4_etag_recovery(json!({"live_photos_pairing": gate}), modules, adjust, 64)
                    .await;

            assert!(matches!(run.outcome, JobOutcome::Done), "{why}");
            assert_eq!(run.kinds, Vec::<String>::new(), "{why}");
        }
    }

    #[tokio::test]
    async fn identify_etag_recovery_skips_a_file_whose_size_changed() {
        let (run, etag) =
            run_mp4_etag_recovery(json!({"live_photos_pairing": true}), all_modules(), None, 8)
                .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        assert_eq!(etag, None);
        assert_eq!(run.kinds, Vec::<String>::new());
    }

    #[tokio::test]
    async fn identify_skips_an_eligible_file_whose_size_changed() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "Photos").await;
        let (asset, _) = insert_asset(db, home, None, "image/jpeg", "IMG_1.jpg", 8).await;
        update_asset(db, home, asset, MAKE_READY).await;

        let run = run_identify(
            db,
            home,
            asset,
            1,
            fixture(live_photo_jpeg(LIVE_IDENTIFIER), "image/jpeg"),
            all_modules(),
        )
        .await;

        assert!(matches!(run.outcome, JobOutcome::Done));
        let (etag, identifier) = etag_and_identifier(db, home, asset).await;
        assert_eq!((etag, identifier), (None, None));
        assert_eq!(identified(db, home, asset).await.version, None);
    }
}
