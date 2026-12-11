use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use stube_sdk::blobs::{BlobHash, ByteRange, ByteStream};
use stube_sdk::db::sqlx;
use stube_sdk::events::NewEvent;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, JobPayload};
use stube_sdk::scope::TxScope;
use stube_sdk::{BoxFuture, Contributions, GlobalId, ModuleCtx};
use uuid::Uuid;

mod sandbox;

pub(crate) const DERIVE_KIND: &str = "photos.derive";
const OUTPUT_LIMIT: u64 = 64 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const VIDEO_POSTER_SCALE: &str = "scale=w='min(3840,iw)':h='min(3840,ih)':force_original_aspect_ratio=decrease:force_divisible_by=2";

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct DerivePayload {
    asset: Uuid,
    content_version: i64,
}

impl JobPayload for DerivePayload {
    const KIND: &'static str = DERIVE_KIND;
}

pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    contributions.add(
        JobKind::new(DERIVE_KIND, Arc::new(DeriveJob(context)))
            .queue("photos")
            .lease(Duration::from_secs(600))
            .max_attempts(5),
    );
}

#[derive(Debug)]
struct DeriveJob(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for DeriveJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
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
            match Box::pin(derive(ctx, &job, &scope, payload)).await {
                Ok(()) => JobOutcome::Done,
                Err(DeriveFailure::Retry(code)) => retry(code),
                Err(DeriveFailure::Permanent(code)) => {
                    match fail_asset(ctx, &job, &scope, payload, code).await {
                        Ok(()) => permanent(code),
                        Err(()) => retry("database"),
                    }
                }
            }
        })
    }
}

#[derive(Debug)]
enum DeriveFailure {
    Retry(&'static str),
    Permanent(&'static str),
}

struct AssetRow {
    file_id: Uuid,
    size: i64,
    media_type: String,
    content_version: i64,
    etag: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    orientation: Option<i16>,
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
async fn derive(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &TxScope,
    payload: DerivePayload,
) -> Result<(), DeriveFailure> {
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
            i64,
            Option<String>,
            Option<i32>,
            Option<i32>,
            Option<i16>,
            Option<i32>,
        ),
    >(
        "SELECT file_id, size, media_type, content_version, file_etag, width, height, orientation, duration_ms \
         FROM m_photos.assets WHERE household_id = $1 AND id = $2 \
         AND content_version = $3 AND state = 'pending' AND trashed_at IS NULL",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .bind(payload.content_version)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    let Some((
        file_id,
        size,
        media_type,
        content_version,
        etag,
        width,
        height,
        orientation,
        duration_ms,
    )) = row
    else {
        job.complete_in(&mut tx)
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
        content_version,
        etag,
        width,
        height,
        orientation,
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
    let job_name = format!(
        "{}-{}-{}",
        payload.asset,
        payload.content_version,
        job.job_id().uuid()
    );
    let input_rel = format!(
        "photos-derive-{job_name}/source.{}",
        source_extension(&row.media_type)
    );
    let output_rel = format!("photos-derive-{job_name}/output");
    stube_sdk::scratch::validate_rel_path(&input_rel)
        .map_err(|error| scratch_failure("input-relative-path", scratch_error_kind(&error)))?;
    stube_sdk::scratch::validate_rel_path(&output_rel)
        .map_err(|error| scratch_failure("output-relative-path", scratch_error_kind(&error)))?;
    let input_path = scratch.dir().join(&input_rel);
    let output_dir = scratch.dir().join(&output_rel);
    tokio::fs::create_dir_all(&output_dir)
        .await
        .map_err(|error| scratch_failure("output-directory-create", io_error_kind(error.kind())))?;
    let (source_hash, copy_result) = write_source(scratch, &input_rel, original.body).await;
    if let Err(failure) = copy_result {
        let _ = scratch.remove(&input_rel).await;
        let _ = tokio::fs::remove_dir_all(&output_dir).await;
        return Err(failure);
    }

    let process_result = Box::pin(process_outputs(ctx, &row, &input_path, &output_dir)).await;
    let _ = scratch.remove(&input_rel).await;
    let _ = tokio::fs::remove_dir_all(&output_dir).await;
    let (outputs, thumbhash) = process_result?;

    let owner = GlobalId::from_parts("photos", "asset", payload.asset)
        .map_err(|_| DeriveFailure::Permanent("invalid-asset-id"))?;
    let blobs = ctx
        .blobs()
        .map_err(|_| DeriveFailure::Retry("blobs-unavailable"))?;
    let mut stored = Vec::with_capacity(outputs.len());
    for output in outputs {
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

    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    let current: Option<(i64, Option<String>, String)> = sqlx::query_as(
        "SELECT content_version, file_etag, state FROM m_photos.assets \
         WHERE household_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    if !current.is_some_and(|(version, current_etag, state)| {
        version == row.content_version && current_etag == row.etag && state == "pending"
    }) {
        job.complete_in(&mut tx)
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
            "INSERT INTO m_photos.derivatives (household_id, asset_id, variant, format, blob_hash, width, height, bytes) \
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT (household_id, asset_id, variant, format) DO UPDATE SET \
               blob_hash = EXCLUDED.blob_hash, width = EXCLUDED.width, height = EXCLUDED.height, bytes = EXCLUDED.bytes, created_at = now()",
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
    let revision: Option<i64> = sqlx::query_scalar(
        "UPDATE m_photos.assets SET state = 'ready', error_code = NULL, \
         content_blake3 = CASE WHEN origin = 'external' THEN $3 ELSE COALESCE(content_blake3, $3) END, \
         file_etag = $6, thumbhash = $4, \
         revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $5 \
           AND state = 'pending' AND file_etag IS NOT DISTINCT FROM $6 RETURNING revision",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .bind(source_hash.as_bytes().as_slice())
    .bind(&thumbhash)
    .bind(row.content_version)
    .bind(&original.meta.etag)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| DeriveFailure::Retry("database"))?;
    let Some(revision) = revision else {
        return Err(DeriveFailure::Retry("source-changed"));
    };
    ctx.events()
        .map_err(|_| DeriveFailure::Retry("events-unavailable"))?
        .publish(
            &mut tx,
            NewEvent::new(
                "dev.stube.photos.asset.updated",
                owner,
                serde_json::json!({"revision": revision, "change": "derivatives"}).to_string(),
            )
            .subject_version(revision),
        )
        .await
        .map_err(|_| DeriveFailure::Retry("event-publish"))?;
    job.complete_in(&mut tx)
        .await
        .map_err(|_| DeriveFailure::Retry("lease-lost"))?;
    tx.commit()
        .await
        .map_err(|_| DeriveFailure::Retry("database"))?;
    Ok(())
}

async fn write_source(
    scratch: &dyn stube_sdk::scratch::Scratch,
    path: &str,
    mut body: ByteStream,
) -> (blake3::Hash, Result<(), DeriveFailure>) {
    use tokio::io::AsyncWriteExt as _;

    let result = async {
        let mut file = scratch
            .create(path)
            .await
            .map_err(|error| scratch_failure("source-create", scratch_error_kind(&error)))?;
        let mut hasher = blake3::Hasher::new();
        while let Some(chunk) = body.next().await {
            let chunk = chunk.map_err(|_| DeriveFailure::Retry("source-unavailable"))?;
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .map_err(|error| scratch_failure("source-write", io_error_kind(error.kind())))?;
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

fn scratch_failure(stage: &'static str, error_kind: &'static str) -> DeriveFailure {
    tracing::warn!(
        stage,
        error_kind,
        "photos derivative scratch operation failed"
    );
    let code = match stage {
        "service" => "scratch-service-unavailable",
        "input-relative-path" => "scratch-input-path-invalid",
        "output-relative-path" => "scratch-output-path-invalid",
        "output-directory-create" => "scratch-output-directory-unavailable",
        "source-create" => "scratch-source-create-failed",
        "source-write" => "scratch-source-write-failed",
        "source-flush" => "scratch-source-flush-failed",
        "input-canonicalize" => "scratch-input-canonicalize-failed",
        "output-canonicalize" => "scratch-output-canonicalize-failed",
        "output-read" => "scratch-output-read-failed",
        "thumbhash-read" => "scratch-thumbhash-read-failed",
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

async fn process_outputs(
    ctx: &ModuleCtx,
    row: &AssetRow,
    input: &Path,
    output_dir: &Path,
) -> Result<(Vec<Output>, Option<Vec<u8>>), DeriveFailure> {
    let config: crate::PhotosConfig = ctx
        .config()
        .map_err(|_| DeriveFailure::Retry("config-unavailable"))?;
    let width = row
        .width
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let height = row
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

    let video = row.media_type.starts_with("video/");
    let source = if video {
        video_poster_source(&config, row, input, output_dir, (width, height)).await?
    } else if row.media_type.starts_with("image/") {
        input.to_path_buf()
    } else {
        return Err(DeriveFailure::Permanent("unsupported-format"));
    };
    let vips = find_tool(config.vips_path.as_deref(), "vips")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let displayed = target_dimensions(
        width,
        height,
        if video { None } else { row.orientation },
        3840,
    )
    .ok_or(DeriveFailure::Permanent("decode-failed"))?;
    let context = RenderContext {
        config: &config,
        vips: &vips,
        source: &source,
        output_dir,
        displayed,
    };
    let result = render_derivatives(&context).await;
    if video {
        let _ = tokio::fs::remove_file(&source).await;
    }
    result
}

async fn video_poster_source(
    config: &crate::PhotosConfig,
    row: &AssetRow,
    input: &Path,
    output_dir: &Path,
    dimensions: (u32, u32),
) -> Result<PathBuf, DeriveFailure> {
    let ffprobe = find_tool(config.ffprobe_path.as_deref(), "ffprobe")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    let probe = sandbox::run(
        config,
        sandbox::SandboxRequest {
            executable: &ffprobe,
            stage: "video-probe",
            input,
            output_dir,
            arguments: vec![
                "-v".into(),
                "error".into(),
                "-protocol_whitelist".into(),
                "file".into(),
                "-show_entries".into(),
                "stream=codec_type,width,height:format=duration".into(),
                "-of".into(),
                "json".into(),
                "-i".into(),
                format!("file:{}", input.display()),
            ],
            thumbhash_image: None,
            thumbhash_output: None,
        },
    )
    .await?;
    let probe: serde_json::Value =
        serde_json::from_slice(&probe).map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    check_video_dimensions(config, &probe, dimensions)?;

    let duration = f64::from(row.duration_ms.unwrap_or(0).max(0)) / 1000.0;
    let seek = (duration * 0.1).min(1.0);
    let poster = output_dir.join("poster.jpg");
    let ffmpeg = find_tool(config.ffmpeg_path.as_deref(), "ffmpeg")
        .ok_or(DeriveFailure::Permanent("unsupported-format"))?;
    sandbox::run(
        config,
        sandbox::SandboxRequest {
            executable: &ffmpeg,
            stage: "video-poster",
            input,
            output_dir,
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
                format!("file:{}", input.display()),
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
                poster.display().to_string(),
            ],
            thumbhash_image: None,
            thumbhash_output: None,
        },
    )
    .await?;
    Ok(poster)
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
    vips: &'a Path,
    source: &'a Path,
    output_dir: &'a Path,
    displayed: (u32, u32),
}

async fn render_derivatives(
    context: &RenderContext<'_>,
) -> Result<(Vec<Output>, Option<Vec<u8>>), DeriveFailure> {
    let mut outputs = Vec::new();
    let mut thumbhash = None;
    for (variant, max_side, default_format) in [("thumb", 512, "webp"), ("preview", 1920, "jpeg")] {
        let (rendered, hash) = render_variant(context, variant, max_side, default_format).await?;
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
        if let Some((output, hash)) =
            render_format(context, variant, (target_width, target_height), &format).await?
        {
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
) -> Result<Option<(Output, Option<Vec<u8>>)>, DeriveFailure> {
    let Some((extension, format_name, mime, save_options)) = format_spec(format) else {
        return Ok(None);
    };
    let path = context.output_dir.join(format!("{variant}.{extension}"));
    let output_arg = format!("{}[{save_options}]", path.display());
    let hash_path = (variant == "thumb").then(|| context.output_dir.join("thumbhash.bin"));
    sandbox::run(
        context.config,
        sandbox::SandboxRequest {
            executable: context.vips,
            stage: if variant == "thumb" {
                "thumbnail"
            } else {
                "preview"
            },
            input: context.source,
            output_dir: context.output_dir,
            arguments: vec![
                "thumbnail".into(),
                context.source.display().to_string(),
                output_arg,
                dimensions.0.to_string(),
                "--height".into(),
                dimensions.1.to_string(),
                "--size".into(),
                "down".into(),
            ],
            thumbhash_image: (variant == "thumb").then_some(path.as_path()),
            thumbhash_output: hash_path.as_deref(),
        },
    )
    .await?;
    let metadata = tokio::fs::metadata(&path)
        .await
        .map_err(|_| DeriveFailure::Permanent("decode-failed"))?;
    if metadata.len() == 0 || metadata.len() > OUTPUT_LIMIT {
        return Err(DeriveFailure::Permanent("too-large"));
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|error| scratch_failure("output-read", io_error_kind(error.kind())))?;
    let thumbhash = if variant == "thumb" {
        Some(read_thumbhash(hash_path.as_deref()).await?)
    } else {
        None
    };
    Ok(Some((
        Output {
            variant,
            format: format_name,
            mime,
            width: dimensions.0,
            height: dimensions.1,
            bytes: Bytes::from(bytes),
        },
        thumbhash,
    )))
}

fn format_spec(format: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    match format {
        "webp" => Some(("webp", "webp", "image/webp", "Q=75,strip")),
        "jpeg" => Some(("jpg", "jpeg", "image/jpeg", "Q=85,strip,interlace")),
        "avif" => Some(("avif", "avif", "image/avif", "Q=50,strip")),
        _ => None,
    }
}

async fn read_thumbhash(path: Option<&Path>) -> Result<Vec<u8>, DeriveFailure> {
    let path = path.ok_or(DeriveFailure::Retry("scratch-unavailable"))?;
    let hash = tokio::fs::read(path)
        .await
        .map_err(|error| scratch_failure("thumbhash-read", io_error_kind(error.kind())))?;
    if hash.is_empty() || hash.len() > 25 {
        return Err(DeriveFailure::Permanent("decode-failed"));
    }
    Ok(hash)
}

fn find_tool(configured: Option<&Path>, name: &str) -> Option<PathBuf> {
    if let Some(path) = configured {
        return path.canonicalize().ok();
    }
    std::env::var_os("PATH")?
        .to_string_lossy()
        .split(':')
        .map(|directory| Path::new(directory).join(name))
        .find_map(|path| path.canonicalize().ok())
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

async fn fail_asset(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &TxScope,
    payload: DerivePayload,
    code: &'static str,
) -> Result<(), ()> {
    let mut tx = ctx.begin(scope).await.map_err(|_| ())?;
    let revision: Option<i64> = sqlx::query_scalar(
        "UPDATE m_photos.assets SET state = 'failed', error_code = $4, revision = revision + 1, updated_at = now() \
         WHERE household_id = $1 AND id = $2 AND content_version = $3 AND state = 'pending' \
         RETURNING revision",
    )
    .bind(tx.household())
    .bind(payload.asset)
    .bind(payload.content_version)
    .bind(code)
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
    }
    job.complete_in(&mut tx).await.map_err(|_| ())?;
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
    use super::target_dimensions;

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
}
