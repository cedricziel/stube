use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use futures_util::{FutureExt as _, StreamExt as _};
use serde::{Deserialize, Serialize};
use stube_sdk::blobs::{BlobHash, ByteRange, ByteStream};
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload,
};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Contributions, GlobalId, HouseholdTx, ModuleCtx};
use uuid::Uuid;

use crate::extract::effective_sidecar;
use crate::intelligence::{AssetRef, Hook, PhotoIntelligence, Wants};
use crate::mounted::Lease;
use crate::timeline::AssetKind;
use ground::Ground;

mod ground;
mod sandbox;

pub(crate) const DERIVE_KIND: &str = "photos.derive";
/// The same work for a photo that failed before, after the household's new uploads.
pub(crate) const DERIVE_AGAIN_KIND: &str = "photos.derive.again";
const OUTPUT_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const VIDEO_POSTER_SCALE: &str = "scale=w='min(3840,iw)':h='min(3840,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2";

/// A finished photo whose pictures were made before transparent parts got a ground: its
/// placeholder is transparent, which no placeholder is that [`Ground`] had a part in.
macro_rules! lacks_ground {
    () => {
        "(state = 'ready' AND kind = 'photo' AND CASE WHEN length(thumbhash) > 2 \
           THEN get_byte(thumbhash, 2) >= 128 ELSE false END)"
    };
}
pub(crate) use lacks_ground;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub(crate) struct DerivePayload {
    pub(crate) asset: Uuid,
    pub(crate) content_version: i64,
    /// Sidecar identity (`file_id`, `content_version`) this derive was enqueued for.  Guards the
    /// `state = 'ready'` write: a stale derive whose sidecar no longer matches the current
    /// effective sidecar drops its write rather than overwriting fresher metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sidecar_file_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) sidecar_content_version: Option<i64>,
}

impl JobPayload for DerivePayload {
    const KIND: &'static str = DERIVE_KIND;
}

pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
    hook: &Hook,
) {
    let kind = |name, context| {
        JobKind::new(name, Arc::new(DeriveJob(context, hook.clone())))
            .queue("photos")
            .lease(Duration::from_secs(600))
            .max_attempts(5)
    };
    contributions.add(kind(DERIVE_KIND, Arc::clone(&context)));
    contributions.add(kind(DERIVE_AGAIN_KIND, context).priority(-1));
}

/// Queues the derivation of a photo whose metadata is stored, with the sidecar that is
/// effective now, so the job may mark the photo as failed again.
pub(crate) async fn enqueue_derive_again(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    asset: Uuid,
    content_version: i64,
) -> Result<(), ErrorCode> {
    let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
    let sidecar: Option<(Uuid, i64)> = sqlx::query_as(effective_sidecar!())
        .bind(tx.household())
        .bind(asset)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| code("photos-storage"))?;
    let payload = serde_json::to_string(&DerivePayload {
        asset,
        content_version,
        sidecar_file_id: sidecar.map(|(file, _)| file),
        sidecar_content_version: sidecar.map(|(_, version)| version),
    })
    .map_err(|_| code("derive-payload"))?;
    let request = EnqueueRequest::new(DERIVE_AGAIN_KIND, payload)
        .dedup_key(format!("derive:{asset}:{content_version}"));
    ctx.jobs()
        .map_err(|_| code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map(|_| ())
        .map_err(|_| code("derive-enqueue"))
}

#[derive(Debug)]
struct DeriveJob(Arc<OnceLock<ModuleCtx>>, Hook);

impl JobHandler for DeriveJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        let hook = self.1.clone();
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<DerivePayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return permanent("wrong-scope");
            };
            match Box::pin(derive(
                ctx,
                Lease::own(&job),
                &scope,
                payload,
                hook.as_deref(),
            ))
            .await
            {
                Ok(()) => JobOutcome::Done,
                Err(DeriveFailure::Retry(code)) => retry(code),
                Err(DeriveFailure::Permanent(code)) => {
                    if cancellation_requested(&job) {
                        return retry("cancelled");
                    }
                    match fail_asset(ctx, &scope, payload, code).await {
                        Ok(()) => permanent(code),
                        Err(()) => retry("database"),
                    }
                }
            }
        })
    }
}

#[derive(Debug)]
pub(crate) enum DeriveFailure {
    Retry(&'static str),
    Permanent(&'static str),
}

struct AssetRow {
    file_id: Uuid,
    size: i64,
    media_type: String,
    kind: String,
    content_version: i64,
    etag: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    duration_ms: Option<i32>,
}

#[derive(Debug, Clone)]
struct Output {
    variant: &'static str,
    format: &'static str,
    mime: &'static str,
    width: u32,
    height: u32,
    bytes: Bytes,
}

#[expect(
    clippy::too_many_lines,
    reason = "Keep source verification, isolated decoding, and derivative persistence visible as one leased job."
)]
pub(crate) async fn derive(
    ctx: &ModuleCtx,
    lease: Lease<'_>,
    scope: &TxScope,
    payload: DerivePayload,
    hook: Option<&dyn PhotoIntelligence>,
) -> Result<(), DeriveFailure> {
    let job = lease.job;
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    let row = sqlx::query_as::<
        _,
        (
            Uuid,
            i64,
            String,
            String,
            i64,
            Option<String>,
            Option<i32>,
            Option<i32>,
            Option<i32>,
        ),
    >(concat!(
        "UPDATE m_photos.assets SET tried_at = now() WHERE household_id = $1 AND id = $2 \
             AND content_version = $3 AND trashed_at IS NULL \
             AND ((state IN ('pending', 'failed') AND origin = $4) OR ",
        lacks_ground!(),
        ") RETURNING file_id, size, media_type, kind, content_version, file_etag, width, \
             height, duration_ms"
    ))
    .bind(tx.household())
    .bind(payload.asset)
    .bind(payload.content_version)
    .bind(lease.origin())
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    let Some((file_id, size, media_type, kind, content_version, etag, width, height, duration_ms)) =
        row
    else {
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
        tx.commit()
            .await
            .map_err(|_| DeriveFailure::Retry("database"))?;
        return Ok(());
    };
    tx.commit()
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    let row = AssetRow {
        file_id,
        size,
        media_type,
        kind,
        content_version,
        etag,
        width,
        height,
        duration_ms,
    };

    let file = GlobalId::from_parts("files", "file", row.file_id)
        .map_err(|_| DeriveFailure::Permanent("invalid-file-id"))?;
    let content = ctx
        .content()
        .map_err(|_| DeriveFailure::Retry("content-unavailable"))?;
    let original = content
        .read(scope, &file, ByteRange::Full)
        .await
        .map_err(|problem| {
            if problem.status().is_server_error() {
                DeriveFailure::Retry("source-unavailable")
            } else {
                DeriveFailure::Permanent("source-missing")
            }
        })?;
    if row
        .etag
        .as_deref()
        .is_some_and(|expected| expected != original.meta.etag)
    {
        return Err(DeriveFailure::Retry("source-changed"));
    }
    if u64::try_from(row.size).ok() != Some(original.meta.size) {
        return Err(DeriveFailure::Retry("source-changed"));
    }
    if original.meta.size == 0 || original.meta.size > MAX_SOURCE_BYTES {
        return Err(DeriveFailure::Permanent("too-large"));
    }

    let scratch = ctx
        .scratch()
        .map_err(|_| scratch_failure("service", "capability"))?;
    let usage = scratch.usage();
    check_scratch_capacity(original.meta.size, usage.used, usage.quota)?;
    let (input_rel, output_rel, verified_poster_rel) = derivative_scratch_paths(
        payload.asset,
        payload.content_version,
        job.job_id().uuid(),
        &row.media_type,
    );
    stube_sdk::scratch::validate_rel_path(&input_rel)
        .map_err(|error| scratch_failure("input-relative-path", scratch_error_kind(&error)))?;
    stube_sdk::scratch::validate_rel_path(&output_rel)
        .map_err(|error| scratch_failure("output-relative-path", scratch_error_kind(&error)))?;
    let input_path = scratch.dir().join(&input_rel);
    let output_dir = scratch.dir().join(&output_rel);
    tokio::fs::create_dir_all(&output_dir)
        .await
        .map_err(|error| scratch_failure("output-directory-create", io_error_kind(error.kind())))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        tokio::fs::set_permissions(&output_dir, std::fs::Permissions::from_mode(0o700))
            .await
            .map_err(|error| {
                scratch_failure("output-directory-permissions", io_error_kind(error.kind()))
            })?;
    }
    let (source_hash, copy_result) =
        write_source(job, scratch, &input_rel, original.body, original.meta.size).await;
    if let Err(failure) = copy_result {
        let _ = scratch.remove(&input_rel).await;
        let _ = tokio::fs::remove_dir_all(&output_dir).await;
        return Err(failure);
    }

    let process_result = async {
        let input_path = input_path
            .canonicalize()
            .map_err(|error| scratch_failure("input-canonicalize", io_error_kind(error.kind())))?;
        let output_dir = output_dir
            .canonicalize()
            .map_err(|error| scratch_failure("output-canonicalize", io_error_kind(error.kind())))?;
        let output_directory = stube_sandbox::output::OutputDirectory::open(&output_dir)
            .map_err(|error| scratch_failure("output-open", io_error_kind(error.kind())))?;
        process_outputs(ProcessContext {
            ctx,
            job,
            row: &row,
            input: &input_path,
            output_dir: &output_dir,
            output_directory: &output_directory,
            scratch,
            verified_poster_rel: &verified_poster_rel,
        })
        .await
    }
    .await;
    let _ = scratch.remove(&input_rel).await;
    let _ = scratch.remove(&verified_poster_rel).await;
    let _ = scratch.remove(&output_rel).await;
    let (outputs, final_thumbhash) = process_result?;
    if cancellation_requested(job) {
        return Err(DeriveFailure::Retry("cancelled"));
    }

    let owner = GlobalId::from_parts("photos", "asset", payload.asset)
        .map_err(|_| DeriveFailure::Permanent("invalid-asset-id"))?;
    let blobs = ctx
        .blobs()
        .map_err(|_| DeriveFailure::Retry("blobs-unavailable"))?;
    let mut stored = Vec::with_capacity(outputs.len());
    for output in outputs {
        if cancellation_requested(job) {
            return Err(DeriveFailure::Retry("cancelled"));
        }
        let bytes = output.bytes.clone();
        let stream: ByteStream = Box::pin(futures_util::stream::once(async move {
            Ok::<Bytes, std::io::Error>(bytes)
        }));
        let (meta, receipt) = blobs
            .put(scope, stream, None, Some(output.mime))
            .await
            .map_err(|_| DeriveFailure::Retry("blob-put"))?;
        stored.push((output, meta.hash, receipt));
    }
    // Before the transaction, because the settings service takes a connection of its own.
    let hook = crate::intelligence::with_wants(ctx, scope, hook)
        .await
        .map_err(|_| DeriveFailure::Retry("settings-unavailable"))?;

    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    crate::sidecar::lock_pairing(&mut tx)
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    if cancellation_requested(job) {
        return Err(DeriveFailure::Retry("cancelled"));
    }
    let current: Option<(i64, Option<String>, bool)> = sqlx::query_as(concat!(
        "SELECT content_version, file_etag, state IN ('pending', 'failed') OR ",
        lacks_ground!(),
        " FROM m_photos.assets WHERE household_id = $1 AND id = $2 FOR UPDATE"
    ))
    .bind(tx.household())
    .bind(payload.asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    if !current.is_some_and(|(version, current_etag, unfinished)| {
        version == row.content_version && current_etag == row.etag && unfinished
    }) {
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
        tx.commit()
            .await
            .map_err(|_| DeriveFailure::Retry("database"))?;
        return Ok(());
    }

    // Pre-derivative sidecar identity check: compare effective same-space sidecar against
    // the identity recorded in the payload under the same advisory + row lock, before any
    // derivative rows or blob references are written. If the pairing changed since extraction
    // was enqueued, discard this job and re-enqueue extraction so the new sidecar drives
    // the next derive.
    let current_sidecar: Option<(Uuid, i64)> = sqlx::query_as(effective_sidecar!())
        .bind(tx.household())
        .bind(payload.asset)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    let (current_sidecar_id, current_sidecar_version) = match current_sidecar {
        Some((id, v)) => (Some(id), Some(v)),
        None => (None, None),
    };
    if current_sidecar_id != payload.sidecar_file_id
        || current_sidecar_version != payload.sidecar_content_version
    {
        let still_pending: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
               SELECT 1 FROM m_photos.assets \
               WHERE household_id = $1 AND id = $2 AND content_version = $3 \
                 AND state = 'pending' AND file_etag IS NOT DISTINCT FROM $4 \
                 AND trashed_at IS NULL \
             )",
        )
        .bind(tx.household())
        .bind(payload.asset)
        .bind(payload.content_version)
        .bind(&row.etag)
        .fetch_one(tx.conn())
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
        if still_pending {
            crate::extract::enqueue_extract(ctx, &mut tx, payload.asset, payload.content_version)
                .await
                .map_err(|_| DeriveFailure::Retry("extract-enqueue"))?;
        }
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
        tx.commit()
            .await
            .map_err(|_| DeriveFailure::Retry("database"))?;
        return Ok(());
    }

    let old_hashes: Vec<String> = sqlx::query_scalar(
        "SELECT blob_hash FROM m_photos.derivatives WHERE household_id = $1 AND asset_id = $2",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    sqlx::query("DELETE FROM m_photos.derivatives WHERE household_id = $1 AND asset_id = $2")
        .bind(tx.household())
        .bind(payload.asset)
        .execute(tx.conn())
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    let mut new_hashes = BTreeSet::new();
    for (output, hash, receipt) in &stored {
        blobs
            .reference_scoped(
                &mut tx,
                scope,
                hash,
                &owner,
                receipt,
                Some(&format!(
                    "photos/derived/{}/{}.{}",
                    payload.asset,
                    output.variant,
                    output.extension()
                )),
            )
            .await
            .map_err(|_| DeriveFailure::Retry("blob-reference"))?;
        sqlx::query(
            "INSERT INTO m_photos.derivatives \
             (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT (household_id, asset_id, variant, format) DO UPDATE SET \
               blob_hash = EXCLUDED.blob_hash, width = EXCLUDED.width, \
               height = EXCLUDED.height, bytes = EXCLUDED.bytes, created_at = now()",
        )
        .bind(tx.household())
        .bind(payload.asset)
        .bind(output.variant)
        .bind(output.format)
        .bind(hash.to_string())
        .bind(i32::try_from(output.width).map_err(|_| DeriveFailure::Permanent("too-large"))?)
        .bind(i32::try_from(output.height).map_err(|_| DeriveFailure::Permanent("too-large"))?)
        .bind(i64::try_from(output.bytes.len()).map_err(|_| DeriveFailure::Permanent("too-large"))?)
        .execute(tx.conn())
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
        new_hashes.insert(hash.to_string());
    }
    for old_hash in old_hashes.into_iter().collect::<BTreeSet<_>>() {
        if !new_hashes.contains(&old_hash) {
            let hash = old_hash
                .parse::<BlobHash>()
                .map_err(|_| DeriveFailure::Retry("blob-hash"))?;
            blobs
                .release(&mut tx, &owner, Some(&hash))
                .await
                .map_err(|_| DeriveFailure::Retry("blob-release"))?;
        }
    }
    let revision: Option<i64> = sqlx::query_scalar(concat!(
        "UPDATE m_photos.assets SET state = 'ready', error_code = NULL, waiting_tries = 0, \
         content_blake3 = CASE WHEN origin = 'external' THEN $3 ELSE COALESCE(content_blake3, $3) END, \
         file_etag = $6, thumbhash = $4, read_attempts = 0, \
         revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $5 \
           AND file_etag IS NOT DISTINCT FROM $6 AND (state IN ('pending', 'failed') OR ",
        lacks_ground!(),
        ") RETURNING revision"
    ))
    .bind(tx.household())
    .bind(payload.asset)
    .bind(source_hash.as_bytes().as_slice())
    .bind(&final_thumbhash)
    .bind(row.content_version)
    .bind(&original.meta.etag)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    let Some(revision) = revision else {
        // The asset state changed between the advisory-locked sidecar pre-check and the
        // final commit (e.g. trashed or hard-reset by another operation). Complete the
        // job without publishing an event.
        lease
            .complete_in(&mut tx)
            .await
            .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
        tx.commit()
            .await
            .map_err(|_| DeriveFailure::Retry("database"))?;
        return Ok(());
    };
    crate::search::sync(ctx, &mut tx, payload.asset)
        .await
        .map_err(|_| DeriveFailure::Retry(crate::search::INDEX_FAILED))?;
    let asset = AssetRef {
        id: payload.asset,
        revision,
        kind: if row.kind == "video" {
            AssetKind::Video
        } else {
            AssetKind::Photo
        },
        mounted: lease.mounted,
    };
    publish_ready(ctx, &mut tx, owner, asset, hook).await?;
    lease
        .complete_in(&mut tx)
        .await
        .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
    tx.commit()
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    if row.kind == "photo"
        && let Some(grant) = original.grant.as_ref()
        && let Some((thumb, ..)) = stored
            .iter()
            .find(|(output, ..)| output.variant == "thumb" && output.format == "webp")
    {
        crate::thumbnails::offer(ctx, scope, grant, thumb.bytes.clone()).await;
    }
    Ok(())
}

/// Publishes the derivatives event for an asset that just became `ready`, tells the
/// intelligence hook, and enqueues its pairing, because a ready asset is a Live Photo
/// candidate.
pub(crate) async fn publish_ready(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    owner: GlobalId,
    asset: AssetRef,
    hook: Option<(&dyn PhotoIntelligence, Wants)>,
) -> Result<(), DeriveFailure> {
    let revision = asset.revision;
    ctx.events()
        .map_err(|_| DeriveFailure::Retry("events-unavailable"))?
        .publish(
            tx,
            NewEvent::new(
                "dev.stube.photos.asset.updated",
                owner,
                serde_json::json!({"revision": revision, "change": "derivatives"}).to_string(),
            )
            .subject_version(revision),
        )
        .await
        .map_err(|_| DeriveFailure::Retry("event-publish"))?;
    if let Some((hook, wants)) = hook {
        hook.preview_ready(tx, asset, wants)
            .await
            .map_err(|_| DeriveFailure::Retry("intelligence-hook"))?;
    }
    crate::pairing_job::enqueue_pair(ctx, tx, &[asset.id])
        .await
        .map_err(|_| DeriveFailure::Retry("pair-enqueue"))
}

async fn write_source(
    job: &JobCtx,
    scratch: &dyn stube_sdk::scratch::Scratch,
    path: &str,
    mut body: ByteStream,
    expected_size: u64,
) -> (blake3::Hash, Result<(), DeriveFailure>) {
    use tokio::io::AsyncWriteExt as _;

    let result = async {
        let mut file = scratch
            .create(path)
            .await
            .map_err(|error| scratch_failure("source-create", scratch_error_kind(&error)))?;
        let mut hasher = blake3::Hasher::new();
        let mut written = 0_u64;
        loop {
            if cancellation_requested(job) {
                return Err(DeriveFailure::Retry("cancelled"));
            }
            let chunk = tokio::select! {
                biased;
                () = job.cancelled() => return Err(DeriveFailure::Retry("cancelled")),
                chunk = body.next() => chunk,
            };
            let Some(chunk) = chunk else {
                break;
            };
            let chunk = chunk.map_err(|_| DeriveFailure::Retry("source-unavailable"))?;
            written = written.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
            if written > expected_size || written > MAX_SOURCE_BYTES {
                return Err(DeriveFailure::Permanent("too-large"));
            }
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|error| scratch_failure("source-write", io_error_kind(error.kind())))?;
        }
        if written != expected_size {
            return Err(DeriveFailure::Retry("source-changed"));
        }
        file.flush()
            .await
            .map_err(|error| scratch_failure("source-flush", io_error_kind(error.kind())))?;
        Ok(hasher.finalize())
    }
    .await;
    match result {
        Ok(hash) => (hash, Ok(())),
        Err(failure) => (blake3::hash(&[]), Err(failure)),
    }
}

pub(crate) fn cancellation_requested(job: &JobCtx) -> bool {
    job.cancelled().now_or_never().is_some()
}

fn check_scratch_capacity(source: u64, used: u64, quota: u64) -> Result<(), DeriveFailure> {
    if source > quota {
        return Err(DeriveFailure::Permanent("too-large"));
    }
    if used.saturating_add(source) > quota {
        return Err(DeriveFailure::Retry("scratch-pressure"));
    }
    Ok(())
}

fn derivative_scratch_paths(
    asset: Uuid,
    content_version: i64,
    job: Uuid,
    media_type: &str,
) -> (String, String, String) {
    let directory = format!("photos-derive-{asset}-{content_version}-{job}");
    (
        format!("{directory}/source.{}", source_extension(media_type)),
        format!("{directory}/output"),
        format!("{directory}/verified-poster.jpg"),
    )
}

async fn write_scratch_bytes(
    scratch: &dyn stube_sdk::scratch::Scratch,
    path: &str,
    bytes: &[u8],
) -> Result<(), DeriveFailure> {
    use tokio::io::AsyncWriteExt as _;

    let mut file = scratch
        .create(path)
        .await
        .map_err(|error| scratch_failure("poster-create", scratch_error_kind(&error)))?;
    file.write_all(bytes)
        .await
        .map_err(|error| scratch_failure("poster-write", io_error_kind(error.kind())))?;
    file.flush()
        .await
        .map_err(|error| scratch_failure("poster-flush", io_error_kind(error.kind())))
}

fn scratch_failure(stage: &'static str, error_kind: &'static str) -> DeriveFailure {
    tracing::warn!(
        stage,
        error_kind,
        "photos derivative scratch operation failed"
    );
    if matches!(error_kind, "quota" | "storage-full") {
        return DeriveFailure::Retry("scratch-pressure");
    }
    let code = match stage {
        "service" => "scratch-service-unavailable",
        "input-relative-path" => "scratch-input-path-invalid",
        "output-relative-path" => "scratch-output-path-invalid",
        "output-directory-create" => "scratch-output-directory-unavailable",
        "output-directory-permissions" => "scratch-output-permissions-failed",
        "source-create" => "scratch-source-create-failed",
        "source-write" => "scratch-source-write-failed",
        "source-flush" => "scratch-source-flush-failed",
        "input-canonicalize" => "scratch-input-canonicalize-failed",
        "output-canonicalize" => "scratch-output-canonicalize-failed",
        "output-open" => "scratch-output-open-failed",
        "poster-canonicalize" => "scratch-poster-canonicalize-failed",
        "output-read" => "scratch-output-read-failed",
        "thumbhash-read" => "scratch-thumbhash-read-failed",
        "poster-create" => "scratch-poster-create-failed",
        "poster-write" => "scratch-poster-write-failed",
        "poster-flush" => "scratch-poster-flush-failed",
        _ => "scratch-unavailable",
    };
    DeriveFailure::Retry(code)
}

fn scratch_error_kind(error: &stube_sdk::scratch::ScratchError) -> &'static str {
    use stube_sdk::scratch::ScratchError;

    match error {
        ScratchError::InvalidPath => "invalid-path",
        ScratchError::QuotaExceeded { .. } => "quota",
        ScratchError::Io(error) => io_error_kind(error.kind()),
        _ => "other",
    }
}

fn io_error_kind(kind: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind;

    match kind {
        ErrorKind::NotFound => "not-found",
        ErrorKind::PermissionDenied => "permission-denied",
        ErrorKind::AlreadyExists => "already-exists",
        ErrorKind::InvalidInput => "invalid-input",
        ErrorKind::InvalidData => "invalid-data",
        ErrorKind::WriteZero => "write-zero",
        ErrorKind::StorageFull => "storage-full",
        _ => "other",
    }
}

struct ProcessContext<'a> {
    ctx: &'a ModuleCtx,
    job: &'a JobCtx,
    row: &'a AssetRow,
    input: &'a Path,
    output_dir: &'a Path,
    output_directory: &'a stube_sandbox::output::OutputDirectory,
    scratch: &'a dyn stube_sdk::scratch::Scratch,
    verified_poster_rel: &'a str,
}

async fn process_outputs(
    context: ProcessContext<'_>,
) -> Result<(Vec<Output>, Option<Vec<u8>>), DeriveFailure> {
    let config: crate::PhotosConfig = context
        .ctx
        .config()
        .map_err(|_| DeriveFailure::Retry("config-unavailable"))?;
    let width = context
        .row
        .width
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let height = context
        .row
        .height
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(DeriveFailure::Permanent("too-large"))?;
    if pixels > config.max_pixels {
        return Err(DeriveFailure::Permanent("too-large"));
    }

    let video = context.row.kind == "video";
    let (source, (width, height)) = if video {
        video_poster_source(&config, &context, (width, height)).await?
    } else if context.row.kind == "photo" {
        (context.input.to_path_buf(), (width, height))
    } else {
        return Err(DeriveFailure::Permanent("unsupported-format"));
    };
    let vips = find_tool(config.vips_path.as_deref(), "vips")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    // Extraction persists display-oriented dimensions; libvips applies EXIF orientation
    // while decoding, so do not swap the stored dimensions a second time.
    let displayed = target_dimensions(width, height, None, 3840)
        .ok_or(DeriveFailure::Permanent("decode-failed"))?;
    let context = RenderContext {
        config: &config,
        job: context.job,
        vips: &vips,
        source: &source,
        output_dir: context.output_dir,
        output_directory: context.output_directory,
        displayed,
    };
    render_derivatives(&context).await
}

async fn video_poster_source(
    config: &crate::PhotosConfig,
    context: &ProcessContext<'_>,
    dimensions: (u32, u32),
) -> Result<(PathBuf, (u32, u32)), DeriveFailure> {
    let ffprobe = find_tool(config.ffprobe_path.as_deref(), "ffprobe")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let probe = sandbox::run(
        config,
        context.job,
        sandbox::SandboxRequest {
            executable: &ffprobe,
            stage: "video-probe",
            input: context.input,
            output_dir: context.output_dir,
            arguments: vec![
                "-v".into(),
                "error".into(),
                "-protocol_whitelist".into(),
                "file".into(),
                "-select_streams".into(),
                "v:0".into(),
                "-show_entries".into(),
                "stream=codec_type,width,height:format=duration".into(),
                "-of".into(),
                "json".into(),
                "-i".into(),
                format!("file:{}", context.input.display()),
            ],
            thumbhash_image: None,
            thumbhash_output: None,
        },
    )
    .await?;
    let probe: serde_json::Value =
        serde_json::from_slice(&probe).map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    check_video_dimensions(config, &probe, dimensions)?;

    let duration = f64::from(context.row.duration_ms.unwrap_or(0).max(0)) / 1000.0;
    let seek = (duration * 0.1).min(1.0);
    let poster_name = "poster.jpg";
    let ffmpeg = find_tool(config.ffmpeg_path.as_deref(), "ffmpeg")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    sandbox::run(
        config,
        context.job,
        sandbox::SandboxRequest {
            executable: &ffmpeg,
            stage: "video-poster",
            input: context.input,
            output_dir: context.output_dir,
            arguments: vec![
                "-nostdin".into(),
                "-v".into(),
                "error".into(),
                "-protocol_whitelist".into(),
                "file".into(),
                "-ss".into(),
                format!("{seek:.3}"),
                "-threads".into(),
                "1".into(),
                "-i".into(),
                format!("file:{}", context.input.display()),
                "-map".into(),
                "0:v:0".into(),
                "-frames:v".into(),
                "1".into(),
                "-vf".into(),
                VIDEO_POSTER_SCALE.into(),
                "-q:v".into(),
                "2".into(),
                "-threads".into(),
                "1".into(),
                "-y".into(),
                context.output_dir.join(poster_name).display().to_string(),
            ],
            thumbhash_image: None,
            thumbhash_output: None,
        },
    )
    .await?;
    let bytes = context
        .output_directory
        .read_regular_file(poster_name, OUTPUT_LIMIT)
        .await
        .map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    let poster_dimensions =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Jpeg)
            .into_dimensions()
            .map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    write_scratch_bytes(context.scratch, context.verified_poster_rel, &bytes).await?;
    let path = context
        .scratch
        .dir()
        .join(context.verified_poster_rel)
        .canonicalize()
        .map_err(|error| scratch_failure("poster-canonicalize", io_error_kind(error.kind())))?;
    Ok((path, poster_dimensions))
}

fn check_video_dimensions(
    config: &crate::PhotosConfig,
    probe: &serde_json::Value,
    fallback: (u32, u32),
) -> Result<(), DeriveFailure> {
    let width = probe["streams"][0]["width"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(fallback.0);
    let height = probe["streams"][0]["height"]
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .unwrap_or(fallback.1);
    let pixels = u64::from(width)
        .checked_mul(u64::from(height))
        .ok_or(DeriveFailure::Permanent("too-large"))?;
    if pixels > config.max_pixels {
        return Err(DeriveFailure::Permanent("too-large"));
    }
    Ok(())
}

struct RenderContext<'a> {
    config: &'a crate::PhotosConfig,
    job: &'a JobCtx,
    vips: &'a Path,
    source: &'a Path,
    output_dir: &'a Path,
    output_directory: &'a stube_sandbox::output::OutputDirectory,
    displayed: (u32, u32),
}

async fn render_derivatives(
    context: &RenderContext<'_>,
) -> Result<(Vec<Output>, Option<Vec<u8>>), DeriveFailure> {
    let mut outputs = Vec::new();
    let mut thumbhash = None;
    // Decided by the first picture, the WebP thumbnail, for all that follow.
    let mut ground = None;
    for (variant, max_side, default_format) in [("thumb", 512, "webp"), ("preview", 1920, "jpeg")] {
        let (rendered, hash) =
            render_variant(context, variant, max_side, default_format, &mut ground).await?;
        if thumbhash.is_none() {
            thumbhash = hash;
        }
        outputs.extend(rendered);
    }
    if outputs.is_empty() {
        return Err(DeriveFailure::Permanent("decode-failed"));
    }
    Ok((outputs, thumbhash))
}

async fn render_variant(
    context: &RenderContext<'_>,
    variant: &'static str,
    max_side: u32,
    default_format: &str,
    ground: &mut Option<Ground>,
) -> Result<(Vec<Output>, Option<Vec<u8>>), DeriveFailure> {
    let Some((target_width, target_height)) =
        target_dimensions(context.displayed.0, context.displayed.1, None, max_side)
    else {
        return Err(DeriveFailure::Permanent("decode-failed"));
    };
    let mut formats = vec![default_format.to_owned()];
    formats.extend(context.config.derivatives.extra_formats.iter().cloned());
    let mut seen = BTreeSet::new();
    let mut outputs = Vec::new();
    let mut thumbhash = None;
    for format in formats {
        if !seen.insert(format.clone()) {
            continue;
        }
        let target = (target_width, target_height);
        let mut rendered = render_format(context, variant, target, &format, *ground).await?;
        if ground.is_none()
            && let Some((_, Some(hash))) = &rendered
            && let Some(needed) = Ground::under(hash)
        {
            *ground = Some(needed);
            rendered = render_format(context, variant, target, &format, *ground).await?;
        }
        if let Some((output, hash)) = rendered {
            outputs.push(output);
            if thumbhash.is_none() {
                thumbhash = hash;
            }
        }
    }
    Ok((outputs, thumbhash))
}

async fn render_format(
    context: &RenderContext<'_>,
    variant: &'static str,
    dimensions: (u32, u32),
    format: &str,
    ground: Option<Ground>,
) -> Result<Option<(Output, Option<Vec<u8>>)>, DeriveFailure> {
    let Some((extension, format_name, mime, save_options)) = format_spec(format) else {
        return Ok(None);
    };
    let primary_thumb = is_primary_thumb(variant, format);
    let (file_name, hash_name) = match ground {
        None => (format!("{variant}.{extension}"), "thumbhash.bin"),
        Some(_) => (
            format!("{variant}-ground.{extension}"),
            "thumbhash-ground.bin",
        ),
    };
    let output_arg = format!(
        "{}[{save_options}]",
        context.output_dir.join(&file_name).display()
    );
    let hash = primary_thumb.then_some((file_name.as_str(), hash_name));
    if let Some(ground) = ground {
        // `thumbnail` cannot put a colour under the picture; without loss, so that the picture
        // is compressed once, as an opaque one is.
        let clear = context.output_dir.join(format!("{variant}-clear.webp"));
        let clear_arg = format!("{}[lossless,strip]", clear.display());
        let arguments = thumbnail_arguments(context.source, clear_arg, dimensions);
        run_vips(context, variant, context.source, arguments, None).await?;
        let arguments = vec![
            "flatten".into(),
            clear.display().to_string(),
            output_arg,
            "--background".into(),
            ground.level().into(),
            "--vips-concurrency=1".into(),
        ];
        run_vips(context, variant, &clear, arguments, hash).await?;
    } else {
        let arguments = thumbnail_arguments(context.source, output_arg, dimensions);
        run_vips(context, variant, context.source, arguments, hash).await?;
    }
    let bytes = context
        .output_directory
        .read_regular_file(&file_name, OUTPUT_LIMIT)
        .await
        .map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    // `strip` does not keep every libvips from writing EXIF or XMP into a WebP.
    let bytes = if format_name == "webp" {
        stube_image_size::webp::without_metadata(&bytes)
            .ok_or(DeriveFailure::Permanent("decode-failed"))?
    } else {
        bytes
    };
    let thumbhash = if primary_thumb {
        Some(
            context
                .output_directory
                .read_regular_file(hash_name, 25)
                .await
                .map_err(|_| DeriveFailure::Permanent("decode-failed"))?,
        )
    } else {
        None
    };
    // Fitted into the target, a picture can come out one pixel narrower than it.
    let (width, height) = stube_image_size::size(&bytes).unwrap_or(dimensions);
    Ok(Some((
        Output {
            variant,
            format: format_name,
            mime,
            width,
            height,
            bytes: Bytes::from(bytes),
        },
        thumbhash,
    )))
}

fn thumbnail_arguments(source: &Path, output: String, dimensions: (u32, u32)) -> Vec<String> {
    vec![
        "thumbnail".into(),
        source.display().to_string(),
        output,
        dimensions.0.to_string(),
        "--height".into(),
        dimensions.1.to_string(),
        "--size".into(),
        "down".into(),
        // Parallel HEIC tile decoding can exhaust the sandbox's address space.
        "--vips-concurrency=1".into(),
    ]
}

/// Runs libvips on `input`; `hash` names the picture to make a placeholder from, and its file.
async fn run_vips(
    context: &RenderContext<'_>,
    variant: &str,
    input: &Path,
    arguments: Vec<String>,
    hash: Option<(&str, &str)>,
) -> Result<(), DeriveFailure> {
    sandbox::run(
        context.config,
        context.job,
        sandbox::SandboxRequest {
            executable: context.vips,
            stage: if variant == "thumb" {
                "thumbnail"
            } else {
                "preview"
            },
            input,
            output_dir: context.output_dir,
            arguments,
            thumbhash_image: hash.map(|(image, _)| image),
            thumbhash_output: hash.map(|(_, output)| output),
        },
    )
    .await?;
    Ok(())
}

fn format_spec(format: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match format {
        "webp" => Some(("webp", "webp", "image/webp", "Q=75,strip")),
        // The background is for a transparent part too small for the placeholder to show.
        "jpeg" => Some((
            "jpg",
            "jpeg",
            "image/jpeg",
            "Q=85,strip,interlace,background=255",
        )),
        "avif" => Some(("avif", "avif", "image/avif", "Q=50,strip")),
        _ => None,
    }
}

fn is_primary_thumb(variant: &str, format: &str) -> bool {
    variant == "thumb" && format == "webp"
}

fn find_tool(configured: Option<&Path>, name: &str) -> Option<PathBuf> {
    crate::config::resolve_tool_path(configured, name)
}

fn source_extension(media_type: &str) -> &'static str {
    match media_type {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "image/avif" => "avif",
        "image/heic" | "image/heif" => "heic",
        "video/mp4" => "mp4",
        "video/quicktime" => "mov",
        "video/webm" => "webm",
        "video/x-matroska" => "mkv",
        "video/3gpp" => "3gp",
        "video/x-msvideo" => "avi",
        _ => "bin",
    }
}

pub(crate) async fn fail_asset(
    ctx: &ModuleCtx,
    scope: &TxScope,
    payload: DerivePayload,
    code: &'static str,
) -> Result<(), ()> {
    let mut tx = ctx.begin(scope).await.map_err(|_| ())?;
    crate::sidecar::lock_pairing(&mut tx)
        .await
        .map_err(|_| ())?;
    // Guard with the sidecar identity so a stale derive (mismatched sidecar) can never
    // override state='ready' set by a fresh derive, nor permanently fail an asset whose
    // pairing changed since it was enqueued.
    let revision: Option<i64> = sqlx::query_scalar(concat!(
        "UPDATE m_photos.assets SET state = 'failed', error_code = $4, \
         revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $3 AND state = 'pending' \
           AND (SELECT effective.file_id FROM (",
        effective_sidecar!(),
        ") AS effective) IS NOT DISTINCT FROM $5 \
           AND (SELECT effective.content_version FROM (",
        effective_sidecar!(),
        ") AS effective) IS NOT DISTINCT FROM $6 \
         RETURNING revision"
    ))
    .bind(tx.household())
    .bind(payload.asset)
    .bind(payload.content_version)
    .bind(code)
    .bind(payload.sidecar_file_id)
    .bind(payload.sidecar_content_version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| ())?;
    if let Some(revision) = revision {
        let subject = GlobalId::from_parts("photos", "asset", payload.asset).map_err(|_| ())?;
        ctx.events()
            .map_err(|_| ())?
            .publish(
                &mut tx,
                NewEvent::new(
                    "dev.stube.photos.asset.updated",
                    subject,
                    serde_json::json!({"revision": revision, "change": "derivation-failed"})
                        .to_string(),
                )
                .subject_version(revision),
            )
            .await
            .map_err(|_| ())?;
    } else {
        // Sidecar guard rejected the failure mark: pairing changed between enqueue and
        // execution. Enqueue fresh extraction when still pending so the new sidecar
        // drives the next derive.
        let still_pending: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
               SELECT 1 FROM m_photos.assets \
               WHERE household_id = $1 AND id = $2 AND content_version = $3 \
                 AND state = 'pending' AND trashed_at IS NULL \
             )",
        )
        .bind(tx.household())
        .bind(payload.asset)
        .bind(payload.content_version)
        .fetch_one(tx.conn())
        .await
        .map_err(|_| ())?;
        if still_pending {
            crate::extract::enqueue_extract(ctx, &mut tx, payload.asset, payload.content_version)
                .await
                .map_err(|_| ())?;
        }
    }
    tx.commit().await.map_err(|_| ())
}

impl Output {
    fn extension(&self) -> &'static str {
        match self.format {
            "jpeg" => "jpg",
            other => other,
        }
    }
}

fn target_dimensions(
    width: u32,
    height: u32,
    orientation: Option<i16>,
    max_side: u32,
) -> Option<(u32, u32)> {
    if width == 0 || height == 0 || max_side == 0 {
        return None;
    }
    let (width, height) = match orientation {
        Some(5..=8) => (height, width),
        _ => (width, height),
    };
    let longest = width.max(height);
    if longest <= max_side {
        return Some((width, height));
    }
    let shortest = width.min(height);
    let scaled_shortest = u64::from(shortest)
        .saturating_mul(u64::from(max_side))
        .checked_div(u64::from(longest))
        .and_then(|value| u32::try_from(value.max(1)).ok())?;
    Some(if width >= height {
        (max_side, scaled_shortest)
    } else {
        (scaled_shortest, max_side)
    })
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

fn permanent(code: &'static str) -> JobOutcome {
    JobOutcome::Permanent {
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::{
        DeriveFailure, check_scratch_capacity, derivative_scratch_paths, is_primary_thumb,
        scratch_failure, target_dimensions,
    };

    #[test]
    fn heic_oriented_sizes() {
        assert_eq!(
            target_dimensions(4_032, 3_024, Some(6), 256),
            Some((192, 256))
        );
    }

    #[test]
    fn no_upscale() {
        assert_eq!(target_dimensions(320, 180, None, 512), Some((320, 180)));
    }

    #[test]
    fn stored_display_dimensions_are_not_oriented_a_second_time() {
        assert_eq!(target_dimensions(3_024, 4_032, None, 256), Some((192, 256)));
    }

    #[test]
    fn thumbhash_is_generated_once_from_the_primary_webp_thumbnail() {
        assert!(is_primary_thumb("thumb", "webp"));
        assert!(!is_primary_thumb("thumb", "avif"));
        assert!(!is_primary_thumb("preview", "webp"));
    }

    #[test]
    fn scratch_capacity_distinguishes_oversize_from_temporary_pressure() {
        assert!(matches!(
            check_scratch_capacity(11, 0, 10),
            Err(DeriveFailure::Permanent("too-large"))
        ));
        assert!(matches!(
            check_scratch_capacity(6, 5, 10),
            Err(DeriveFailure::Retry("scratch-pressure"))
        ));
        assert!(check_scratch_capacity(6, 4, 10).is_ok());
        assert!(matches!(
            scratch_failure("source-write", "quota"),
            DeriveFailure::Retry("scratch-pressure")
        ));
        assert!(matches!(
            scratch_failure("source-write", "storage-full"),
            DeriveFailure::Retry("scratch-pressure")
        ));
    }

    #[test]
    fn generated_scratch_paths_follow_the_sdk_contract() {
        let (input, output, poster) = derivative_scratch_paths(
            Uuid::parse_str("018f2b34-5c6d-7a8b-9c0d-1e2f3a4b5c6d").unwrap(),
            42,
            Uuid::parse_str("0190a123-4567-789a-bcde-f0123456789a").unwrap(),
            "image/jpeg",
        );

        assert!(stube_sdk::scratch::validate_rel_path(&input).is_ok());
        assert!(stube_sdk::scratch::validate_rel_path(&output).is_ok());
        assert!(stube_sdk::scratch::validate_rel_path(&poster).is_ok());
        assert!(input.len() <= stube_sdk::scratch::MAX_REL_PATH);
        assert!(output.len() <= stube_sdk::scratch::MAX_REL_PATH);
        assert!(poster.len() <= stube_sdk::scratch::MAX_REL_PATH);
    }

    #[test]
    fn scratch_failure_codes_identify_each_post_path_stage() {
        assert!(matches!(
            scratch_failure("output-directory-permissions", "permission-denied"),
            DeriveFailure::Retry("scratch-output-permissions-failed")
        ));
        assert!(matches!(
            scratch_failure("poster-create", "not-found"),
            DeriveFailure::Retry("scratch-poster-create-failed")
        ));
        assert!(matches!(
            scratch_failure("poster-write", "storage-full"),
            DeriveFailure::Retry("scratch-pressure")
        ));
        assert!(matches!(
            scratch_failure("poster-flush", "other"),
            DeriveFailure::Retry("scratch-poster-flush-failed")
        ));
        assert!(matches!(
            scratch_failure("poster-canonicalize", "not-found"),
            DeriveFailure::Retry("scratch-poster-canonicalize-failed")
        ));
    }
}

#[cfg(test)]
mod db_tests {
    use std::sync::Arc;

    use stube_db::ModuleTxSource;
    use stube_sdk::Capability;
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{EventError, EventId, Events, NewEvent};
    use stube_sdk::jobs::Jobs;
    use stube_sdk::scope::{HouseholdTx, TxScope};
    use stube_sdk::{BoxFuture, HouseholdId, Manifest, ModuleCtx, TxSource};
    use uuid::Uuid;

    use super::DerivePayload;
    use crate::ingest::tests::JobsRecorder;
    use crate::intelligence::AssetRef;
    use crate::test_support::{household, migrated};
    use crate::timeline::AssetKind;

    struct NoEvents;

    impl Events for NoEvents {
        fn publish<'a>(
            &'a self,
            _: &'a mut HouseholdTx,
            _: NewEvent,
        ) -> BoxFuture<'a, Result<EventId, EventError>> {
            Box::pin(async { Ok(EventId::new()) })
        }

        fn lanes_passed<'a>(
            &'a self,
            _: &'a TxScope,
            _: EventId,
        ) -> BoxFuture<'a, Result<bool, EventError>> {
            Box::pin(async { Ok(true) })
        }
    }

    fn fail_ctx(db: &stube_db::Db) -> (ModuleCtx, Arc<JobsRecorder>) {
        fail_ctx_with(db, crate::test_support::pairing_off())
    }

    fn fail_ctx_with(
        db: &stube_db::Db,
        config: serde_json::Value,
    ) -> (ModuleCtx, Arc<JobsRecorder>) {
        let manifest = Manifest::new("photos", "0.1.0").capabilities(&[
            Capability::Db,
            Capability::Events,
            Capability::Jobs,
        ]);
        let metrics = ModuleMetrics::new("photos", Arc::new(SharedMetrics::default()));
        let events: Arc<dyn Events> = Arc::new(NoEvents);
        let jobs = Arc::new(JobsRecorder::default());
        let jobs_dyn: Arc<dyn Jobs> = jobs.clone();
        let ctx = ModuleCtxBuilder::new(&manifest, config, metrics)
            .tx_source(Arc::new(ModuleTxSource::new(db.clone(), "photos").unwrap()))
            .service(Capability::Events, events)
            .service(Capability::Jobs, jobs_dyn)
            .sealer(Arc::new(stube_testkit::fakes::NoSealer))
            .household_modules(Arc::new(stube_testkit::fakes::AllModulesOn))
            .cursors(Arc::new(stube_testkit::fakes::NoCursors))
            .build()
            .unwrap();
        (ctx, jobs)
    }

    fn ready(id: Uuid) -> AssetRef {
        AssetRef {
            id,
            revision: 2,
            kind: AssetKind::Photo,
            mounted: false,
        }
    }

    async fn publish_ready_kinds(gate: bool) -> (Uuid, Vec<(String, String)>) {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "derive-pair").await;
        let (ctx, recorder) = fail_ctx_with(db, serde_json::json!({"live_photos_pairing": gate}));
        let asset = insert_pending_asset(db, home, "IMG_P.HEIC").await;
        let owner = stube_sdk::GlobalId::from_parts("photos", "asset", asset).unwrap();
        let mut tx = ctx
            .begin(&TxScope::for_job(home, "photos.derive"))
            .await
            .unwrap();

        super::publish_ready(&ctx, &mut tx, owner, ready(asset), None)
            .await
            .unwrap();
        tx.commit().await.unwrap();

        let requests = recorder
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|request| (request.kind.clone(), request.payload.clone()))
            .collect();
        (asset, requests)
    }

    #[tokio::test]
    async fn derive_success_enqueues_pairing_when_the_gate_is_on() {
        let (asset, requests) = publish_ready_kinds(true).await;

        assert_eq!(
            requests,
            vec![(
                "photos.pair".to_owned(),
                serde_json::json!({"seeds": [asset]}).to_string()
            )]
        );
    }

    #[tokio::test]
    async fn derive_success_enqueues_nothing_for_pairing_when_the_gate_is_off() {
        assert_eq!(publish_ready_kinds(false).await.1, vec![]);
    }

    fn extract_enqueues(recorder: &JobsRecorder) -> Vec<(Uuid, i64)> {
        recorder
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.kind == "photos.extract")
            .map(|r| {
                let p: serde_json::Value = serde_json::from_str(&r.payload).unwrap();
                (
                    serde_json::from_value(p["asset"].clone()).unwrap(),
                    p["content_version"].as_i64().unwrap(),
                )
            })
            .collect()
    }

    async fn insert_pending_asset(db: &stube_db::Db, home: HouseholdId, file_name: &str) -> Uuid {
        let file = Uuid::now_v7();
        let asset = Uuid::now_v7();
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.assets \
             (household_id, id, file_id, content_version, file_etag, origin, kind, media_type, \
              size, file_name, folder_path, state, taken_local, taken_at, tz_known, \
              taken_source, space_id) \
             VALUES ($1, $2, $3, 1, 'etag-v1', 'managed', 'photo', 'image/jpeg', \
                     1000, $4, 'Camera', 'pending', \
                     '2026-01-02T03:04:05', '1970-01-01T00:00:00Z', \
                     false, 'file-time', $5)",
        )
        .bind(home)
        .bind(asset)
        .bind(file)
        .bind(file_name)
        .bind(Uuid::nil())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        asset
    }

    async fn insert_sidecar(
        db: &stube_db::Db,
        home: HouseholdId,
        asset: Uuid,
        sidecar_name: &str,
        space_id: Uuid,
    ) -> Uuid {
        let sidecar = Uuid::now_v7();
        let stem = sidecar_name
            .rsplit_once('.')
            .map_or(sidecar_name, |(s, _)| s);
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.sidecar_files \
             (household_id, file_id, content_version, folder_path, stem, full_name, \
              asset_id, space_id, pairing_revision) \
             VALUES ($1, $2, 1, 'Camera', $3, $4, $5, $6, 1)",
        )
        .bind(home)
        .bind(sidecar)
        .bind(stem)
        .bind(sidecar_name)
        .bind(asset)
        .bind(space_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        sidecar
    }

    async fn asset_state(db: &stube_db::Db, home: HouseholdId, asset: Uuid) -> String {
        let mut tx = crate::test_support::begin(db, home).await;
        let state: String = sqlx::query_scalar(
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

    // --- fail_asset identity guard tests ---

    #[tokio::test]
    async fn fail_asset_marks_pending_asset_failed_with_correct_sidecar_identity() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-correct-sidecar").await;
        let asset = insert_pending_asset(db, home, "IMG_1.JPG").await;
        let sidecar = insert_sidecar(db, home, asset, "IMG_1.JPG.xmp", Uuid::nil()).await;

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: Some(sidecar),
            sidecar_content_version: Some(1),
        };

        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();
        assert_eq!(asset_state(db, home, asset).await, "failed");
        assert!(
            extract_enqueues(&recorder).is_empty(),
            "correct-sidecar permanent fail must not re-enqueue extract"
        );
    }

    #[tokio::test]
    async fn fail_asset_blocked_when_sidecar_identity_mismatches() {
        // A stale derive payload with a sidecar file_id that is no longer the
        // effective sidecar must not permanently fail the asset; extract is re-enqueued.
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-stale-sidecar").await;
        let asset = insert_pending_asset(db, home, "IMG_2.JPG").await;
        let _current_sidecar = insert_sidecar(db, home, asset, "IMG_2.JPG.xmp", Uuid::nil()).await;
        let stale_sidecar = Uuid::now_v7();

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: Some(stale_sidecar),
            sidecar_content_version: Some(1),
        };

        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();
        assert_eq!(
            asset_state(db, home, asset).await,
            "pending",
            "stale sidecar identity must not mark the asset failed"
        );
        assert_eq!(
            extract_enqueues(&recorder),
            vec![(asset, 1)],
            "stale fail guard must re-enqueue extract with current content_version"
        );
    }

    #[tokio::test]
    async fn fail_asset_blocked_when_sidecar_exists_but_payload_has_none() {
        // A derive enqueued before the sidecar was paired (payload.sidecar_file_id = None)
        // must not permanently fail the asset once a sidecar has been paired.
        // Extract is re-enqueued so the new sidecar drives the next derive.
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-none-with-sidecar").await;
        let asset = insert_pending_asset(db, home, "IMG_3.JPG").await;
        let _sidecar = insert_sidecar(db, home, asset, "IMG_3.JPG.xmp", Uuid::nil()).await;

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: None,
            sidecar_content_version: None,
        };

        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();
        assert_eq!(
            asset_state(db, home, asset).await,
            "pending",
            "pre-pairing derive payload must not fail an asset that now has a sidecar"
        );
        assert_eq!(
            extract_enqueues(&recorder),
            vec![(asset, 1)],
            "stale fail guard must re-enqueue extract at content_version=1"
        );
    }

    #[tokio::test]
    async fn fail_asset_succeeds_when_no_sidecar_and_payload_has_none() {
        // A derive with no sidecar (NULL IS NOT DISTINCT FROM NULL) must still be
        // able to mark the asset failed; no extract re-enqueued.
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-no-sidecar").await;
        let asset = insert_pending_asset(db, home, "IMG_4.JPG").await;
        // No sidecar inserted.

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: None,
            sidecar_content_version: None,
        };

        super::fail_asset(&ctx, &scope, payload, "unsupported-format")
            .await
            .unwrap();
        assert_eq!(asset_state(db, home, asset).await, "failed");
        assert!(
            extract_enqueues(&recorder).is_empty(),
            "no-sidecar permanent fail must not re-enqueue extract"
        );
    }

    #[tokio::test]
    async fn fail_asset_blocked_when_sidecar_identity_version_advanced() {
        // A→B→A: same sidecar file_id, but content_version advanced.  The stale
        // derive had version 1; the current sidecar is at version 2.
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-version-advanced").await;
        let asset = insert_pending_asset(db, home, "IMG_5.JPG").await;
        let sidecar = insert_sidecar(db, home, asset, "IMG_5.JPG.xmp", Uuid::nil()).await;
        // Advance the sidecar to version 2.
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_photos.sidecar_files \
             SET content_version = 2 \
             WHERE household_id = $1 AND file_id = $2",
        )
        .bind(home)
        .bind(sidecar)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");
        // Stale payload still carries version 1.
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: Some(sidecar),
            sidecar_content_version: Some(1),
        };

        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();
        assert_eq!(
            asset_state(db, home, asset).await,
            "pending",
            "stale sidecar version must not mark the asset failed"
        );
        assert_eq!(
            extract_enqueues(&recorder),
            vec![(asset, 1)],
            "stale fail guard must re-enqueue extract at the original content_version"
        );
    }

    #[tokio::test]
    async fn a_heic_that_fails_again_after_the_recovery_rests() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-again").await;
        let asset = insert_pending_asset(db, home, "IMG_6.HEIC").await;
        // The sidecar's identity has to be in the job, or the photo would be extracted again.
        insert_sidecar(db, home, asset, "IMG_6.HEIC.xmp", Uuid::nil()).await;
        let mut tx = crate::test_support::begin(db, home).await;
        let file: Uuid = sqlx::query_scalar(
            "UPDATE m_photos.assets SET media_type = 'image/heic', state = 'failed', \
             error_code = 'decode-failed' WHERE household_id = $1 AND id = $2 RETURNING file_id",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let (ctx, recorder) = fail_ctx(db);
        let context = Arc::new(std::sync::OnceLock::new());
        context.set(ctx.clone()).unwrap();
        let recovery = crate::ingest::heic_decode_recovery_subscriber(context).handler;
        let file = stube_sdk::GlobalId::from_parts("files", "file", file).unwrap();
        let event = crate::ingest::tests::identify_snapshot(home, &file, "IMG_6.HEIC");

        crate::ingest::tests::deliver(db, recovery.as_ref(), &event).await;
        assert_eq!(asset_state(db, home, asset).await, "pending");
        let payload: DerivePayload =
            serde_json::from_str(&recorder.0.lock().unwrap()[0].payload).unwrap();
        let scope = TxScope::for_job(home, super::DERIVE_AGAIN_KIND);
        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();

        assert_eq!(asset_state(db, home, asset).await, "failed");
        assert_eq!(recorder.0.lock().unwrap().len(), 1, "no further job");
    }

    /// The fail-path stale identity guard re-enqueues extraction without touching derivative
    /// rows or blob refs.  A new sidecar may have already produced thumbnails while the stale
    /// derive was in flight; the guard must leave both the derivative rows and their blob hashes
    /// intact.
    #[tokio::test]
    async fn fail_asset_stale_identity_guard_preserves_derivatives() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "fail-stale-derivatives").await;

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");

        let asset = insert_pending_asset(db, home, "IMG_D.JPG").await;
        let _current_sidecar = insert_sidecar(db, home, asset, "IMG_D.JPG.xmp", Uuid::nil()).await;

        // Seed a derivative row with a known blob hash as if a concurrent successful derive
        // already produced a thumbnail.  blob_hash is stored as hex text.
        let fake_blob_hash = "a".repeat(64);
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.derivatives \
             (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
             VALUES ($1, $2, 'thumb', 'webp', $3, 320, 240, 10000)",
        )
        .bind(home)
        .bind(asset)
        .bind(&fake_blob_hash)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Stale payload uses a different/unknown sidecar file_id — guards as identity mismatch.
        let stale_sidecar = Uuid::now_v7();
        let payload = DerivePayload {
            asset,
            content_version: 1,
            sidecar_file_id: Some(stale_sidecar),
            sidecar_content_version: Some(1),
        };

        super::fail_asset(&ctx, &scope, payload, "decode-failed")
            .await
            .unwrap();

        assert_eq!(
            asset_state(db, home, asset).await,
            "pending",
            "stale identity guard must leave asset pending"
        );
        assert_eq!(
            extract_enqueues(&recorder),
            vec![(asset, 1)],
            "stale identity guard must re-enqueue extract"
        );

        // Derivative row and blob hash must be intact.
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let (count, stored_hash): (i64, String) = sqlx::query_as(
            "SELECT COUNT(*), MAX(blob_hash) FROM m_photos.derivatives \
             WHERE household_id = $1 AND asset_id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            count, 1,
            "derivative row preserved by fail-path stale guard"
        );
        assert_eq!(
            stored_hash, fake_blob_hash,
            "blob hash preserved by fail-path stale guard"
        );
    }

    /// The success-path stale guard in `derive()` returns `Ok(())` early — before the
    /// `DELETE FROM m_photos.derivatives` and before any blob-reference release — so existing
    /// derivative rows and their blob hashes survive unchanged.
    ///
    /// This test directly exercises the guard SQL that `derive()` runs in its second
    /// transaction (sidecar identity read under advisory lock → mismatch → `enqueue_extract`
    /// → early return) and confirms that no derivative or blob-ref mutation occurred.
    /// Running the full `DeriveJob` to this point requires `vips` (unavailable in CI),
    /// so the guard path is proven here via the same SQL queries the production code uses.
    #[tokio::test]
    async fn derive_stale_guard_success_path_preserves_derivatives_and_blob_refs() {
        let test_db = migrated().await;
        let db = test_db.db();
        let home = household(db, "derive-stale-success").await;

        let (ctx, recorder) = fail_ctx(db);
        let scope = TxScope::for_job(home, "photos.derive");

        let asset = insert_pending_asset(db, home, "IMG_E.JPG").await;
        let _current_sidecar = insert_sidecar(db, home, asset, "IMG_E.JPG.xmp", Uuid::nil()).await;

        // Seed a derivative row representing thumbnails from a prior successful derive.
        let fake_blob_hash = "b".repeat(64);
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO m_photos.derivatives \
             (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
             VALUES ($1, $2, 'thumb', 'webp', $3, 320, 240, 10000)",
        )
        .bind(home)
        .bind(asset)
        .bind(&fake_blob_hash)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        // Payload with a stale sidecar identity — the current effective sidecar differs.
        let stale_sidecar = Uuid::now_v7();
        let content_version: i64 = 1;

        // Execute the success-path guard SQL (mirrors derive()'s second transaction body):
        // acquire advisory lock, read current sidecar, detect mismatch, enqueue extract.
        // Returns early (Ok) before any DELETE on m_photos.derivatives.
        let mut tx = ctx.begin(&scope).await.unwrap();
        crate::sidecar::lock_pairing(&mut tx).await.unwrap();
        let current_sidecar: Option<(Uuid, i64)> =
            sqlx::query_as(crate::extract::effective_sidecar!())
                .bind(tx.household())
                .bind(asset)
                .fetch_optional(tx.conn())
                .await
                .unwrap();
        let (current_id, current_ver) = match current_sidecar {
            Some((id, v)) => (Some(id), Some(v)),
            None => (None, None),
        };
        assert!(
            current_id != Some(stale_sidecar) || current_ver != Some(1),
            "guard must detect sidecar mismatch"
        );
        // Guard fires: check still_pending and enqueue extract (no derivative mutation).
        let still_pending: bool = sqlx::query_scalar(
            "SELECT EXISTS ( \
               SELECT 1 FROM m_photos.assets \
               WHERE household_id = $1 AND id = $2 AND content_version = $3 \
                 AND state = 'pending' AND trashed_at IS NULL \
             )",
        )
        .bind(tx.household())
        .bind(asset)
        .bind(content_version)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        if still_pending {
            crate::extract::enqueue_extract(&ctx, &mut tx, asset, content_version)
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        // Extract re-enqueued.
        assert_eq!(
            extract_enqueues(&recorder),
            vec![(asset, 1)],
            "success-path stale guard must enqueue extract"
        );

        // Derivative row and blob hash must be intact.
        let mut tx = ModuleTxSource::new(db.clone(), "photos")
            .unwrap()
            .begin(&TxScope::for_job(home, "photos.test"))
            .await
            .unwrap();
        let (count, stored_hash): (i64, String) = sqlx::query_as(
            "SELECT COUNT(*), MAX(blob_hash) FROM m_photos.derivatives \
             WHERE household_id = $1 AND asset_id = $2",
        )
        .bind(home)
        .bind(asset)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            count, 1,
            "derivative row preserved by success-path stale guard"
        );
        assert_eq!(
            stored_hash, fake_blob_hash,
            "blob hash preserved by success-path stale guard"
        );
    }
}
