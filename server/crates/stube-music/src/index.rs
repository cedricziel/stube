//! Background indexing for Files-derived tracks.

use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, GlobalId, ModuleCtx, Problem, TxScope};
use uuid::Uuid;

use crate::config::MusicConfig;

/// The job kind that parses one Files object into Music track metadata.
pub const INDEX_JOB: &str = "music.index";

const SOURCE_UNAVAILABLE: &str = "urn:stube:problem:music:source-unavailable";
const SOURCE_RETRY: Duration = Duration::from_secs(30);
const PARSE_TIMEOUT: Duration = Duration::from_secs(30);

static CONTEXT: OnceLock<ModuleCtx> = OnceLock::new();

/// The payload for one track's metadata parse.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexPayload {
    /// The UUID from the `files/file` global ID.
    pub file_id: Uuid,
    /// Whether this job should parse bytes even when metadata is already present.
    #[serde(default)]
    pub reparse: bool,
}

impl IndexPayload {
    /// Creates a parse request for `file_id`.
    #[must_use]
    pub const fn new(file_id: Uuid, reparse: bool) -> Self {
        Self { file_id, reparse }
    }
}

impl JobPayload for IndexPayload {
    const KIND: &'static str = INDEX_JOB;
}

/// Adds the Music index job to the module's validated contributions.
pub fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(index_job)
            .queue("media")
            .lease(Duration::from_secs(300))
            .max_attempts(5),
    );
}

/// Stores the module context used by job handlers after startup.
pub fn remember_context(ctx: &ModuleCtx) {
    let _ = CONTEXT.set(ctx.clone());
}

pub(crate) fn module_context() -> Option<&'static ModuleCtx> {
    CONTEXT.get()
}

async fn index_job(job: JobCtx, payload: IndexPayload) -> JobOutcome {
    let Some(ctx) = CONTEXT.get() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: code("not-household"),
        };
    };
    run(ctx, &scope, payload).await
}

struct IndexTrack {
    file_id: Uuid,
    version: i64,
    file_name: String,
    folder_path: String,
    trashed: bool,
    content_etag: Option<String>,
    mounted: bool,
}

struct ParsedTags {
    etag: String,
    stored: bool,
    result: Result<(crate::tags::TrackTags, crate::tags::AudioProps), crate::tags::TagReadError>,
}

struct IndexedTrack {
    file_id: Uuid,
    version: i64,
    etag: String,
    /// Where the content lies, for a row that does not say yet.
    origin: &'static str,
    tags: crate::tags::TrackTags,
    audio: Option<crate::tags::AudioProps>,
    state: &'static str,
    error_code: Option<&'static str>,
    tag_status: &'static str,
    title: String,
    sort_title: String,
    title_key: String,
    tag_metadata: String,
}

pub(crate) async fn run(ctx: &ModuleCtx, scope: &TxScope, payload: IndexPayload) -> JobOutcome {
    let file_id = payload.file_id;
    let track = match load_track(ctx, scope, file_id).await {
        Ok(Some(track)) => track,
        Ok(None) => return JobOutcome::Done,
        Err(outcome) => return outcome,
    };
    if track.trashed {
        return JobOutcome::Done;
    }
    if !payload.reparse && track.content_etag.is_some() {
        return refresh_fallbacks(ctx, scope, file_id).await;
    }
    if track.mounted {
        // Its row is in the list of the mounted run, which an event or the schedule starts.
        return JobOutcome::Done;
    }
    match read_track(ctx, scope, &track).await {
        Ok(indexed) => persist_index(ctx, scope, indexed, true).await,
        Err(outcome) => outcome,
    }
}

/// Reads one song of the mounted run, which refreshes the albums at its end.
///
/// # Errors
///
/// The outcome a job of this song alone would have had.
pub(crate) async fn read_mounted(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file_id: Uuid,
) -> Result<(), JobOutcome> {
    let Some(track) = load_track(ctx, scope, file_id).await? else {
        return Ok(());
    };
    if track.trashed {
        return Ok(());
    }
    let indexed = read_track(ctx, scope, &track).await?;
    match persist_index(ctx, scope, indexed, false).await {
        JobOutcome::Done => Ok(()),
        outcome => Err(outcome),
    }
}

async fn read_track(
    ctx: &ModuleCtx,
    scope: &TxScope,
    track: &IndexTrack,
) -> Result<IndexedTrack, JobOutcome> {
    let parsed = read_tags(ctx, scope, track).await?;
    let config = ctx.config::<MusicConfig>().map_err(|error| {
        tracing::error!(%error, "Music configuration could not be read by index job");
        JobOutcome::Permanent {
            code: code("invalid-config"),
        }
    })?;
    Ok(prepare_index(track, parsed, &config))
}

async fn load_track(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file_id: Uuid,
) -> Result<Option<IndexTrack>, JobOutcome> {
    let mut tx = ctx.begin(scope).await.map_err(|problem| {
        tracing::warn!(?problem, %file_id, "could not open Music index read transaction");
        retry("database-unavailable")
    })?;
    let row = sqlx::query_as::<_, (i64, String, String, bool, Option<String>, bool)>(
        "SELECT file_version, file_name, folder_path, trashed_at IS NOT NULL, content_etag, \
                origin IS NOT DISTINCT FROM 'external' \
         FROM m_music.tracks WHERE household_id = core.current_household() AND file_id = $1",
    )
    .bind(file_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, %file_id, "could not read Music track for indexing");
        retry("database-unavailable")
    })?;
    let Some((version, file_name, folder_path, trashed, content_etag, mounted)) = row else {
        return Ok(None);
    };
    tx.commit().await.map_err(|problem| {
        tracing::warn!(?problem, %file_id, "could not close Music index read transaction");
        retry("database-unavailable")
    })?;
    Ok(Some(IndexTrack {
        file_id,
        version,
        file_name,
        folder_path,
        trashed,
        content_etag,
        mounted,
    }))
}

async fn read_tags(
    ctx: &ModuleCtx,
    scope: &TxScope,
    track: &IndexTrack,
) -> Result<ParsedTags, JobOutcome> {
    let file = GlobalId::from_parts("files", "file", track.file_id).map_err(|error| {
        tracing::error!(%error, file_id = %track.file_id, "Music track has an invalid Files id");
        JobOutcome::Permanent {
            code: code("invalid-file-id"),
        }
    })?;
    let source = match tokio::time::timeout(
        PARSE_TIMEOUT,
        crate::ranged::RangedSource::open(ctx.clone(), scope.clone(), file),
    )
    .await
    {
        Ok(Ok(source)) => source,
        Ok(Err(error)) => {
            if crate::ranged::problem(&error)
                .is_some_and(|problem| problem.type_uri() == SOURCE_UNAVAILABLE)
            {
                return Err(retry_after(SOURCE_RETRY, "source-unavailable"));
            }
            tracing::warn!(%error, file_id = %track.file_id, "Music content read failed");
            return Err(retry("content-read-failed"));
        }
        Err(_) => return Err(retry("tag-parser-timeout")),
    };
    let etag = source.etag().to_owned();
    let stored = source.stored();
    let source_failure = Arc::new(AtomicBool::new(false));
    let source_problem = Arc::new(Mutex::new(None));
    let failed = Arc::clone(&source_failure);
    let problem = Arc::clone(&source_problem);
    let mut worker = tokio::task::spawn_blocking(move || {
        let mut source = TrackedSource {
            source,
            failed,
            problem,
        };
        crate::tags::read(&mut source)
    });
    let result = match tokio::time::timeout(PARSE_TIMEOUT, &mut worker).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => {
            tracing::warn!(%error, file_id = %track.file_id, "Music tag parser failed");
            return Err(retry("tag-parser-failed"));
        }
        Err(_) => {
            if let Err(error) = worker.await {
                tracing::warn!(%error, file_id = %track.file_id, "Music tag parser failed after timeout");
            }
            return Err(retry("tag-parser-timeout"));
        }
    };
    if source_failure.load(Ordering::SeqCst) {
        if source_problem
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|problem| problem.type_uri() == SOURCE_UNAVAILABLE)
        {
            return Err(retry_after(SOURCE_RETRY, "source-unavailable"));
        }
        tracing::warn!(file_id = %track.file_id, "Music content read failed during tag parsing");
        return Err(retry("content-read-failed"));
    }
    Ok(ParsedTags {
        etag,
        stored,
        result,
    })
}

pub(crate) async fn read_embedded_pictures(
    ctx: &ModuleCtx,
    scope: &TxScope,
    file_id: Uuid,
) -> Result<(String, Vec<crate::tags::EmbeddedPicture>), JobOutcome> {
    let track = IndexTrack {
        file_id,
        version: 0,
        file_name: String::new(),
        folder_path: String::new(),
        trashed: false,
        content_etag: None,
        mounted: false,
    };
    let parsed = read_tags(ctx, scope, &track).await?;
    let pictures = parsed
        .result
        .map_or_else(|_| Vec::new(), |(tags, _)| tags.pictures);
    Ok((parsed.etag, pictures))
}

fn prepare_index(track: &IndexTrack, parsed: ParsedTags, config: &MusicConfig) -> IndexedTrack {
    let (mut tags, audio, unreadable) = match parsed.result {
        Ok((tags, audio)) => (
            crate::normalise::normalize(tags, config),
            Some(audio),
            false,
        ),
        Err(_) => (crate::tags::TrackTags::default(), None, true),
    };
    let fallback = fallback_metadata(&format!("{}/{}", track.folder_path, track.file_name));
    let had_metadata = has_metadata(&tags);
    let fallback_title = tags.title.is_none();
    let fallback_album = tags.album.is_none();
    let fallback_artist = tags.artists.is_empty();
    let incomplete = tags.title.is_none() || tags.artists.is_empty() || tags.album.is_none();
    if tags.title.is_none() {
        tags.title = Some(fallback.title.clone());
    }
    if tags.artists.is_empty() {
        tags.artists.push(fallback.artist.clone());
    }
    if tags.album.is_none() {
        tags.album = Some(fallback.album.clone());
    }
    let tag_status = if unreadable {
        "none"
    } else if had_metadata {
        if incomplete { "partial" } else { "full" }
    } else {
        "none"
    };
    let title = tags.title.as_deref().unwrap_or(&fallback.title).to_owned();
    let sort_title = tags
        .title_sort
        .clone()
        .unwrap_or_else(|| crate::normalise::sort_name(&title, &config.ignored_articles));
    let title_key = crate::normalise::key(&title);
    let album = tags.album.as_deref().unwrap_or(&fallback.album);
    let album_sort = tags
        .album_sort
        .clone()
        .unwrap_or_else(|| crate::normalise::sort_name(album, &config.ignored_articles));
    let tag_metadata = serde_json::json!({
        "_fallback_title": fallback_title,
        "_fallback_album": fallback_album,
        "_fallback_artist": fallback_artist,
        "album": album,
        "album_sort": album_sort,
        "album_artist_credit": tags.album_artist_credit,
        "album_artists": tags.album_artists,
        "album_artist_sorts": tags.album_artist_sorts,
        "album_artists_from_credit": tags.album_artists_from_credit,
        "artists": tags.artists,
        "artist_credit": tags.artist_credit,
        "artist_sorts": tags.artist_sorts,
        "artists_from_credit": tags.artists_from_credit,
        "composers": tags.composers,
        "compilation": tags.compilation,
        "mbid_artists": tags.mbid_artists,
        "mbid_release": tags.mbid_release,
        "mbid_release_group": tags.mbid_release_group,
        "mbid_album_artists": tags.mbid_album_artists,
        "release_types": tags.release_types,
        "labels": tags.labels,
        "year": tags.date.as_deref().and_then(|date| date.get(..4)),
        "release_date": tags.date,
        "original_date": tags.original_date,
        "genres": tags.genres,
    });
    IndexedTrack {
        file_id: track.file_id,
        version: track.version,
        etag: parsed.etag,
        origin: if parsed.stored { "managed" } else { "external" },
        tags,
        audio,
        state: if unreadable { "failed" } else { "indexed" },
        error_code: unreadable.then_some("tags-unreadable"),
        tag_status,
        title,
        sort_title,
        title_key,
        tag_metadata: tag_metadata.to_string(),
    }
}

async fn persist_index(
    ctx: &ModuleCtx,
    scope: &TxScope,
    indexed: IndexedTrack,
    refresh: bool,
) -> JobOutcome {
    let mut tx = match ctx.begin(scope).await {
        Ok(tx) => tx,
        Err(problem) => {
            tracing::warn!(?problem, file_id = %indexed.file_id, "could not open Music index transaction");
            return retry("database-unavailable");
        }
    };
    let current_version = match sqlx::query_scalar::<_, i64>(
        "SELECT file_version FROM m_music.tracks \
         WHERE household_id = core.current_household() AND file_id = $1 FOR UPDATE",
    )
    .bind(indexed.file_id)
    .fetch_optional(tx.conn())
    .await
    {
        Ok(Some(version)) => version,
        Ok(None) => return JobOutcome::Done,
        Err(error) => {
            tracing::warn!(%error, file_id = %indexed.file_id, "could not lock Music track after indexing");
            return retry("database-unavailable");
        }
    };
    if current_version != indexed.version {
        return JobOutcome::Done;
    }
    let file_id = indexed.file_id;
    match write_indexed_track(tx.conn(), indexed).await {
        Ok(1) => {
            if refresh && crate::assemble::enqueue(ctx, &mut tx).await.is_err() {
                return retry("album-refresh-enqueue-failed");
            }
            if let Ok(Some(track_id)) = sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM m_music.tracks \
                 WHERE household_id = core.current_household() AND file_id = $1",
            )
            .bind(file_id)
            .fetch_optional(tx.conn())
            .await
            {
                let revision = match sqlx::query_scalar::<_, i64>(
                    "SELECT revision FROM m_music.tracks \
                     WHERE household_id = core.current_household() AND id = $1",
                )
                .bind(track_id)
                .fetch_one(tx.conn())
                .await
                {
                    Ok(revision) => revision,
                    Err(error) => {
                        tracing::warn!(%error, %file_id, "could not read Music track revision after indexing");
                        return retry("database-unavailable");
                    }
                };
                if crate::events::publish_track(
                    ctx,
                    &mut tx,
                    crate::events::TRACK_UPDATED,
                    track_id,
                    revision,
                )
                .await
                .is_err()
                {
                    return retry("event-publish-failed");
                }
            }
            match tx.commit().await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(?problem, "could not commit Music index update");
                    retry("database-unavailable")
                }
            }
        }
        Ok(_) => JobOutcome::Done,
        Err(error) => {
            tracing::warn!(%error, "could not update Music track metadata");
            retry("database-unavailable")
        }
    }
}

async fn write_indexed_track(
    conn: &mut sqlx::PgConnection,
    indexed: IndexedTrack,
) -> Result<u64, sqlx::Error> {
    let IndexedTrack {
        file_id,
        version,
        etag,
        origin,
        tags,
        audio,
        state,
        error_code,
        tag_status,
        title,
        sort_title,
        title_key,
        tag_metadata,
    } = indexed;
    let AudioColumns {
        duration_ms,
        bitrate_kbps,
        sample_rate,
        bit_depth,
        channels,
        container,
        seekable_input_required,
    } = audio_columns(audio);
    sqlx::query(
        "UPDATE m_music.tracks SET content_etag = $1, state = $2, error_code = $3, \
         tag_status = $4, container = $5, codec = NULL, duration_ms = $6, bitrate_kbps = $7, \
         sample_rate = $8, bit_depth = $9, channels = $10, seekable_input_required = $11, \
         title = $12, sort_title = $13, title_key = $14, year = $15, release_date = $16, \
         original_date = $17, genres = $18, disc_no = $19, disc_total = $20, \
         disc_subtitle = $21, track_no = $22, track_total = $23, bpm = $24, comment = $25, \
         isrc = $26, mbid_recording = $27, mbid_track = $28, \
         replay_gain = $29::jsonb, lyrics = $30::jsonb, explicit = $31, \
         tag_metadata = $32::jsonb, revision = revision + 1, updated_at = now(), \
         origin = COALESCE(origin, $35), reread = false, read_attempts = 0, \
         indexed_at = CASE WHEN $2 = 'indexed' THEN now() ELSE indexed_at END \
         WHERE household_id = core.current_household() AND file_id = $33 AND file_version = $34",
    )
    .bind(etag)
    .bind(state)
    .bind(error_code)
    .bind(tag_status)
    .bind(container)
    .bind(duration_ms)
    .bind(bitrate_kbps)
    .bind(sample_rate)
    .bind(bit_depth)
    .bind(channels)
    .bind(seekable_input_required)
    .bind(title)
    .bind(sort_title)
    .bind(title_key)
    .bind(
        tags.date
            .as_deref()
            .and_then(|date| date.get(..4))
            .and_then(|year| year.parse::<i16>().ok()),
    )
    .bind(tags.date)
    .bind(tags.original_date)
    .bind(tags.genres)
    .bind(tags.disc_number.as_deref().and_then(parse_number))
    .bind(tags.disc_total.as_deref().and_then(parse_number))
    .bind(tags.disc_subtitle)
    .bind(tags.track_number.as_deref().and_then(parse_number))
    .bind(tags.track_total.as_deref().and_then(parse_number))
    .bind(
        tags.bpm
            .as_deref()
            .and_then(|value| value.parse::<i16>().ok()),
    )
    .bind(tags.comment)
    .bind(tags.isrcs)
    .bind(
        tags.mbid_recording
            .as_deref()
            .and_then(|value| value.parse::<Uuid>().ok()),
    )
    .bind(
        tags.mbid_track
            .as_deref()
            .and_then(|value| value.parse::<Uuid>().ok()),
    )
    .bind(
        serde_json::to_value(tags.replay_gain)
            .unwrap_or(serde_json::Value::Null)
            .to_string(),
    )
    .bind(lyrics_json(tags.lyrics, tags.synced_lyrics).map(|value| value.to_string()))
    .bind(explicit(tags.explicit.as_deref()))
    .bind(tag_metadata)
    .bind(file_id)
    .bind(version)
    .bind(origin)
    .execute(conn)
    .await
    .map(|result| result.rows_affected())
}

struct AudioColumns {
    duration_ms: Option<i32>,
    bitrate_kbps: Option<i32>,
    sample_rate: Option<i32>,
    bit_depth: Option<i16>,
    channels: Option<i16>,
    container: Option<String>,
    seekable_input_required: bool,
}

fn audio_columns(audio: Option<crate::tags::AudioProps>) -> AudioColumns {
    audio.map_or(
        AudioColumns {
            duration_ms: None,
            bitrate_kbps: None,
            sample_rate: None,
            bit_depth: None,
            channels: None,
            container: None,
            seekable_input_required: false,
        },
        |audio| AudioColumns {
            duration_ms: i32::try_from(audio.duration_ms.unwrap_or_default()).ok(),
            bitrate_kbps: audio
                .bitrate_kbps
                .and_then(|value| i32::try_from(value).ok()),
            sample_rate: audio
                .sample_rate
                .and_then(|value| i32::try_from(value).ok()),
            bit_depth: audio.bit_depth.map(i16::from),
            channels: audio.channels.map(i16::from),
            container: audio.container,
            seekable_input_required: audio.seekable_input_required,
        },
    )
}

fn refreshed_fallback_values(
    file_name: &str,
    folder_path: &str,
    title: String,
    sort_title: String,
    title_key: String,
    metadata_json: &str,
    ignored_articles: &[String],
) -> Result<(String, String, String, serde_json::Value), serde_json::Error> {
    let mut metadata: serde_json::Value = serde_json::from_str(metadata_json)?;
    let fallback = fallback_metadata(&format!("{folder_path}/{file_name}"));
    let title_is_fallback = metadata["_fallback_title"] == true;
    if metadata["_fallback_album"] == true {
        metadata["album"] = serde_json::Value::String(fallback.album.clone());
        metadata["album_sort"] = serde_json::Value::String(crate::normalise::sort_name(
            &fallback.album,
            ignored_articles,
        ));
    }
    let (title, sort_title, title_key) = if title_is_fallback {
        let title = fallback.title;
        let sort_title = crate::normalise::sort_name(&title, ignored_articles);
        let title_key = crate::normalise::key(&title);
        (title, sort_title, title_key)
    } else {
        (title, sort_title, title_key)
    };
    Ok((title, sort_title, title_key, metadata))
}

async fn publish_refreshed_track(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    track_id: Uuid,
    revision: i64,
) -> Result<(), &'static str> {
    crate::assemble::enqueue(ctx, tx)
        .await
        .map_err(|_| "album-refresh-enqueue-failed")?;
    crate::events::publish_track(ctx, tx, crate::events::TRACK_UPDATED, track_id, revision)
        .await
        .map_err(|_| "event-publish-failed")
}

async fn refresh_fallbacks(ctx: &ModuleCtx, scope: &TxScope, file_id: Uuid) -> JobOutcome {
    let mut tx = match ctx.begin(scope).await {
        Ok(tx) => tx,
        Err(problem) => {
            tracing::warn!(?problem, %file_id, "could not open Music fallback refresh transaction");
            return retry("database-unavailable");
        }
    };
    if let Err(outcome) = refresh_names(ctx, &mut tx, file_id).await {
        return outcome;
    }
    match tx.commit().await {
        Ok(()) => JobOutcome::Done,
        Err(problem) => {
            tracing::warn!(?problem, %file_id, "could not commit Music fallback refresh");
            retry("database-unavailable")
        }
    }
}

/// Lets the title and album that a read track took from its file and folder follow them, and
/// refreshes the albums if that changed it. No file is read; a track that was never read waits.
///
/// # Errors
///
/// The outcome of a job that did only this.
pub(crate) async fn refresh_names(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    file_id: Uuid,
) -> Result<(), JobOutcome> {
    let row = match sqlx::query_as::<_, (String, String, String, String, String, String, bool)>(
        "SELECT file_name, folder_path, title, sort_title, title_key, tag_metadata::text, \
                trashed_at IS NOT NULL \
         FROM m_music.tracks WHERE household_id = core.current_household() \
           AND file_id = $1 AND content_etag IS NOT NULL FOR UPDATE",
    )
    .bind(file_id)
    .fetch_optional(tx.conn())
    .await
    {
        Ok(Some(row)) => row,
        Ok(None) => return Ok(()),
        Err(error) => {
            tracing::warn!(%error, %file_id, "could not lock Music track for fallback refresh");
            return Err(retry("database-unavailable"));
        }
    };
    let (file_name, folder_path, title, sort_title, title_key, metadata_json, trashed) = row;
    if trashed {
        return Ok(());
    }
    let config = match ctx.config::<MusicConfig>() {
        Ok(config) => config,
        Err(error) => {
            tracing::error!(%error, "Music configuration could not be read by index job");
            return Err(JobOutcome::Permanent {
                code: code("invalid-config"),
            });
        }
    };
    let (effective_title, effective_sort, effective_key, metadata) = match refreshed_fallback_values(
        &file_name,
        &folder_path,
        title,
        sort_title,
        title_key,
        &metadata_json,
        &config.ignored_articles,
    ) {
        Ok(values) => values,
        Err(error) => {
            tracing::warn!(%error, %file_id, "could not decode Music tag metadata");
            return Err(retry("database-unavailable"));
        }
    };
    let result = sqlx::query_as::<_, (Uuid, i64)>(
        "UPDATE m_music.tracks SET title = $1, sort_title = $2, title_key = $3, \
         tag_metadata = $4::jsonb, revision = revision + 1, updated_at = now() \
         WHERE household_id = core.current_household() AND file_id = $5 \
           AND (title, sort_title, title_key, tag_metadata) \
               IS DISTINCT FROM ($1, $2, $3, $4::jsonb) RETURNING id, revision",
    )
    .bind(effective_title)
    .bind(effective_sort)
    .bind(effective_key)
    .bind(metadata.to_string())
    .bind(file_id)
    .fetch_optional(tx.conn())
    .await;
    match result {
        Ok(Some((track_id, revision))) => publish_refreshed_track(ctx, tx, track_id, revision)
            .await
            .map_err(retry),
        Ok(None) => Ok(()),
        Err(error) => {
            tracing::warn!(%error, %file_id, "could not update Music fallback metadata");
            Err(retry("database-unavailable"))
        }
    }
}

struct TrackedSource {
    source: crate::ranged::RangedSource,
    failed: Arc<AtomicBool>,
    problem: Arc<Mutex<Option<Problem>>>,
}

impl Read for TrackedSource {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.source.read(buffer).inspect_err(|error| {
            if error.kind() == io::ErrorKind::InvalidData {
                return;
            }
            self.failed.store(true, Ordering::SeqCst);
            if let Some(problem) = crate::ranged::problem(error) {
                *self.problem.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(problem.clone());
            }
        })
    }
}

impl Seek for TrackedSource {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.source.seek(position).inspect_err(|error| {
            // RangedSource validates offsets locally; parser probes can seek before byte zero.
            if matches!(
                error.kind(),
                io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput
            ) {
                return;
            }
            self.failed.store(true, Ordering::SeqCst);
            if let Some(problem) = crate::ranged::problem(error) {
                *self.problem.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(problem.clone());
            }
        })
    }
}

struct FallbackMetadata {
    title: String,
    album: String,
    artist: String,
}

fn fallback_metadata(path: &str) -> FallbackMetadata {
    let (folder, file) = path.rsplit_once('/').unwrap_or(("", path));
    let title = file
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map_or(file, |(stem, _)| stem);
    let album = folder
        .rsplit('/')
        .next()
        .filter(|folder| !folder.is_empty())
        .unwrap_or("Unknown Album");
    FallbackMetadata {
        title: title.to_owned(),
        album: album.to_owned(),
        artist: "Unknown Artist".to_owned(),
    }
}

fn has_metadata(tags: &crate::tags::TrackTags) -> bool {
    tags.title.is_some()
        || tags.title_sort.is_some()
        || tags.artist_credit.is_some()
        || !tags.artists.is_empty()
        || !tags.artist_sorts.is_empty()
        || tags.album_artist_credit.is_some()
        || !tags.album_artists.is_empty()
        || !tags.album_artist_sorts.is_empty()
        || tags.album.is_some()
        || tags.album_sort.is_some()
        || tags.track_number.is_some()
        || tags.track_total.is_some()
        || tags.disc_number.is_some()
        || tags.disc_total.is_some()
        || tags.disc_subtitle.is_some()
        || tags.date.is_some()
        || tags.original_date.is_some()
        || !tags.genres.is_empty()
        || !tags.composers.is_empty()
        || tags.compilation.is_some()
        || tags.mbid_recording.is_some()
        || tags.mbid_track.is_some()
        || tags.mbid_release.is_some()
        || tags.mbid_release_group.is_some()
        || !tags.mbid_artists.is_empty()
        || !tags.mbid_album_artists.is_empty()
        || !tags.release_types.is_empty()
        || !tags.replay_gain.is_empty()
        || !tags.pictures.is_empty()
        || tags.lyrics.is_some()
        || tags.synced_lyrics.is_some()
        || !tags.labels.is_empty()
        || !tags.isrcs.is_empty()
        || tags.bpm.is_some()
        || tags.comment.is_some()
        || tags.explicit.is_some()
}

fn parse_number(value: &str) -> Option<i16> {
    let number = value.split('/').next()?.parse::<i32>().ok()?;
    i16::try_from(number).ok()
}

fn explicit(value: Option<&str>) -> Option<&'static str> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "explicit" | "yes" => Some("explicit"),
        "0" | "false" | "clean" | "no" => Some("clean"),
        _ => None,
    }
}

fn lyrics_json(lyrics: Option<String>, synced: Option<String>) -> Option<serde_json::Value> {
    match (lyrics, synced) {
        (None, None) => None,
        (lyrics, synced) => Some(serde_json::json!({
            "lyrics": lyrics,
            "synced": synced,
        })),
    }
}

fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: code(slug),
    }
}

fn retry_after(after: Duration, slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: Some(after),
        code: code(slug),
    }
}

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use bytes::Bytes;
    use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
    use stube_db::testing::TestDb;
    use stube_db::{Db, ModuleTxSource};
    use stube_sdk::blobs::{ByteRange, RANGE_NOT_SATISFIABLE};
    use stube_sdk::content::{Content, ContentMeta, ContentRead};
    use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
    use stube_sdk::jobs::JobOutcome;
    use stube_sdk::scope::{TxScope, TxSource};
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{
        BoxFuture, Capability, CoreProblem, GlobalId, Manifest, Problem, SharedMetrics,
    };
    use uuid::Uuid;

    use super::{INDEX_JOB, IndexPayload, run};

    use crate::music_test_common as common;

    #[derive(Clone)]
    enum ContentBehavior {
        Bytes(Vec<u8>),
        Unavailable,
        FailsAfterFirstRead(Vec<u8>),
        BumpVersion {
            bytes: Vec<u8>,
            db: Db,
            file_id: Uuid,
        },
    }

    struct TestContent {
        behavior: ContentBehavior,
        bumped: AtomicBool,
        reads: std::sync::atomic::AtomicUsize,
    }

    impl TestContent {
        fn new(behavior: ContentBehavior) -> Self {
            Self {
                behavior,
                bumped: AtomicBool::new(false),
                reads: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    impl Content for TestContent {
        fn read<'a>(
            &'a self,
            scope: &'a TxScope,
            _: &'a GlobalId,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async move {
                let bytes = match &self.behavior {
                    ContentBehavior::Bytes(bytes) | ContentBehavior::BumpVersion { bytes, .. } => {
                        bytes.clone()
                    }
                    ContentBehavior::FailsAfterFirstRead(bytes) => {
                        if self.reads.fetch_add(1, Ordering::SeqCst) > 0 {
                            return Err(Problem::core(CoreProblem::Internal));
                        }
                        bytes.clone()
                    }
                    ContentBehavior::Unavailable => {
                        return Err(Problem::module(
                            "files",
                            "mount-unavailable",
                            http::StatusCode::SERVICE_UNAVAILABLE,
                            "The mount is offline",
                        ));
                    }
                };
                if let ContentBehavior::BumpVersion { db, file_id, .. } = &self.behavior
                    && !self.bumped.swap(true, Ordering::SeqCst)
                {
                    let source = ModuleTxSource::new(db.clone(), crate::MODULE_ID).unwrap();
                    let mut tx = source.begin(scope).await.unwrap();
                    sqlx::query(
                        "UPDATE m_music.tracks SET file_version = file_version + 1 \
                         WHERE household_id = core.current_household() AND file_id = $1",
                    )
                    .bind(file_id)
                    .execute(tx.conn())
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                }
                let total = u64::try_from(bytes.len()).unwrap();
                let selected = range.resolve(total).ok_or_else(|| {
                    Problem::standard(
                        RANGE_NOT_SATISFIABLE,
                        http::StatusCode::RANGE_NOT_SATISFIABLE,
                        "Range",
                    )
                })?;
                let body = Bytes::from(bytes).slice(
                    usize::try_from(selected.start).unwrap()
                        ..usize::try_from(selected.end).unwrap(),
                );
                Ok(ContentRead::new(
                    ContentMeta::new(
                        total,
                        Some("audio/wav".to_owned()),
                        "test-etag".to_owned(),
                        OffsetDateTime::UNIX_EPOCH,
                    )
                    .with_hash(stube_sdk::BlobHash::from_bytes([0; 32])),
                    selected,
                    Box::pin(futures_util::stream::iter([Ok::<_, std::io::Error>(body)])),
                ))
            })
        }

        fn read_for<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            _: &'a GlobalId,
            _: ByteRange,
        ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
        }
    }

    async fn database() -> TestDb {
        common::migrated().await
    }

    fn context(db: &Db, content: Arc<dyn Content>) -> stube_sdk::ModuleCtx {
        context_with_observers(db, content).0
    }

    fn context_with_observers(
        db: &Db,
        content: Arc<dyn Content>,
    ) -> (
        stube_sdk::ModuleCtx,
        Arc<common::RecordedEvents>,
        Arc<common::RecordedSearch>,
    ) {
        let manifest = Manifest::new(crate::MODULE_ID, env!("CARGO_PKG_VERSION")).capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Events,
            Capability::Jobs,
            Capability::Search,
        ]);
        let seal = common::sealer();
        let household_modules = Arc::new(HouseholdModulesStore::new(
            db.clone(),
            [
                ModuleAvailability {
                    id: "files".into(),
                    default_enabled: true,
                    instance_enabled: true,
                },
                ModuleAvailability {
                    id: "music".into(),
                    default_enabled: true,
                    instance_enabled: true,
                },
            ],
        ));
        let events = Arc::new(common::RecordedEvents::default());
        let search = Arc::new(common::RecordedSearch::default());
        let ctx = ModuleCtxBuilder::new(
            &manifest,
            serde_json::json!({}),
            ModuleMetrics::new(crate::MODULE_ID, Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(
            ModuleTxSource::new(db.clone(), crate::MODULE_ID).unwrap(),
        ))
        .service::<dyn stube_sdk::Blobs>(
            Capability::Blobs,
            Arc::new(common::MemoryBlobs::default()),
        )
        .service::<dyn stube_sdk::jobs::Jobs>(
            Capability::Jobs,
            Arc::new(common::RecordedJobs::default()),
        )
        .service::<dyn stube_sdk::events::Events>(Capability::Events, events.clone())
        .search(search.clone())
        .content(content)
        .sealer(Arc::clone(&seal))
        .household_modules(household_modules)
        .cursors(Arc::new(stube_gateway::SealedCursors::new(seal)))
        .build()
        .unwrap();
        (ctx, events, search)
    }

    async fn insert_track(db: &Db, household: stube_sdk::HouseholdId) -> (Uuid, TxScope) {
        let file_id = Uuid::now_v7();
        let mut tx = common::begin(db, household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 48, 'audio/wav', \
                     'Rehearsals', 'Demo 3.wav', 'pending', 'Demo 3', 'Demo 3', 'demo 3')",
        )
        .bind(Uuid::now_v7())
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        (file_id, TxScope::for_job(household, INDEX_JOB))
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

    fn flac_with_padding(padding: usize) -> Vec<u8> {
        let picture = b"PICTURE-BLOCK";
        let mut file = b"fLaC".to_vec();
        file.extend([0x00, 0x00, 0x00, 34]);
        file.extend([0_u8; 34]);
        let length = u32::try_from(padding).unwrap();
        file.extend([
            0x01,
            u8::try_from((length >> 16) & 0xff).unwrap(),
            u8::try_from((length >> 8) & 0xff).unwrap(),
            u8::try_from(length & 0xff).unwrap(),
        ]);
        file.extend(std::iter::repeat_n(0_u8, padding));
        file.extend([0x86, 0x00, 0x00, u8::try_from(picture.len()).unwrap()]);
        file.extend(picture);
        file.extend([0_u8; 1024]);
        file
    }

    fn flac_with_comment(comment: &str) -> Vec<u8> {
        let vendor = b"stube-test";
        let comment = format!("COMMENT={comment}");
        let mut comments = Vec::new();
        comments.extend_from_slice(&u32::try_from(vendor.len()).unwrap().to_le_bytes());
        comments.extend_from_slice(vendor);
        comments.extend_from_slice(&1_u32.to_le_bytes());
        comments.extend_from_slice(&u32::try_from(comment.len()).unwrap().to_le_bytes());
        comments.extend_from_slice(comment.as_bytes());

        let length = comments.len();
        let mut file = b"fLaC".to_vec();
        file.extend_from_slice(&[0, 0, 0, 34]);
        let mut stream_info = [0_u8; 34];
        stream_info[0..2].copy_from_slice(&4096_u16.to_be_bytes());
        stream_info[2..4].copy_from_slice(&4096_u16.to_be_bytes());
        let properties = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 0xac44;
        stream_info[10..18].copy_from_slice(&properties.to_be_bytes());
        file.extend_from_slice(&stream_info);
        file.extend_from_slice(&[
            0x84,
            u8::try_from(length >> 16).unwrap(),
            u8::try_from((length >> 8) & 0xff).unwrap(),
            u8::try_from(length & 0xff).unwrap(),
        ]);
        file.extend_from_slice(&comments);
        file
    }

    async fn track_state(
        db: &Db,
        scope: &TxScope,
        file_id: Uuid,
    ) -> (
        String,
        Option<String>,
        String,
        Option<String>,
        String,
        serde_json::Value,
    ) {
        let mut tx = common::begin_as(db, scope).await;
        let row = sqlx::query_as::<
            _,
            (
                String,
                Option<String>,
                String,
                Option<String>,
                String,
                String,
            ),
        >(
            "SELECT state, error_code, title, content_etag, tag_status, tag_metadata::text \
             FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let (state, error_code, title, content_etag, tag_status, metadata) = row;
        (
            state,
            error_code,
            title,
            content_etag,
            tag_status,
            serde_json::from_str(&metadata).unwrap(),
        )
    }

    #[tokio::test]
    async fn newer_file_version_aborts_done() {
        let db = database().await;
        let household = common::household(db.db(), "index version").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::BumpVersion {
            bytes: wav(),
            db: db.db().clone(),
            file_id,
        }));
        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done));
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "pending");
        assert_eq!(state.3, None);
    }

    #[tokio::test]
    async fn untagged_wav_uses_file_and_folder_names() {
        let db = database().await;
        let household = common::household(db.db(), "index fallback").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Bytes(wav())));
        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert!(
            matches!(outcome, JobOutcome::Done),
            "index job should finish successfully, got {outcome:?}"
        );
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "indexed");
        assert_eq!(state.2, "Demo 3");
        assert_eq!(state.4, "none");
        assert_eq!(state.5["album"], "Rehearsals");
        assert_eq!(state.5["artists"], serde_json::json!(["Unknown Artist"]));
    }

    #[tokio::test]
    async fn fallback_refresh_submits_renamed_track_document() {
        let db = database().await;
        let household = common::household(db.db(), "index moved fallback").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let (ctx, events, search) = context_with_observers(
            db.db(),
            Arc::new(TestContent::new(ContentBehavior::Unavailable)),
        );
        let mut tx = common::begin(db.db(), household).await;
        let track_id = sqlx::query_scalar::<_, Uuid>(
            "UPDATE m_music.tracks SET file_name='New Name.wav', folder_path='Live', \
             state='indexed', content_etag='stored-etag', \
             tag_metadata=$2::jsonb \
             WHERE household_id=core.current_household() AND file_id=$1 RETURNING id",
        )
        .bind(file_id)
        .bind(serde_json::json!({"_fallback_title":true,"_fallback_album":true}))
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(
            run(&ctx, &scope, IndexPayload::new(file_id, false)).await,
            JobOutcome::Done
        );

        let id = GlobalId::from_parts(crate::MODULE_ID, "track", track_id).unwrap();
        assert_eq!(search.document(&id).unwrap().title, "New Name");
        assert!(
            events
                .published()
                .iter()
                .any(|event| { event.type_ == crate::events::TRACK_UPDATED })
        );
    }

    #[tokio::test]
    async fn comment_only_flac_is_retained_as_metadata() {
        let db = database().await;
        let household = common::household(db.db(), "index comment only").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Bytes(flac_with_comment(
            "demo",
        ))));

        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "indexed");
        assert_eq!(state.4, "partial");
        let mut tx = common::begin_as(db.db(), &scope).await;
        let comment = sqlx::query_scalar::<_, Option<String>>(
            "SELECT comment FROM m_music.tracks \
             WHERE household_id = core.current_household() AND file_id = $1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(comment.as_deref(), Some("demo"));
    }

    #[tokio::test]
    async fn short_wavpack_header_does_not_retry_for_local_seek() {
        let db = database().await;
        let household = common::household(db.db(), "index short wavpack").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Bytes(b"wvpk".to_vec())));

        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;

        assert!(
            matches!(outcome, JobOutcome::Done),
            "a local parser seek must not become a content retry: {outcome:?}"
        );
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "failed");
        assert_eq!(state.1.as_deref(), Some("tags-unreadable"));
    }

    #[tokio::test]
    async fn default_payload_parses_a_new_pending_track() {
        let db = database().await;
        let household = common::household(db.db(), "index default payload").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Bytes(wav())));

        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload {
                file_id,
                reparse: false,
            },
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Done));
        assert_eq!(track_state(db.db(), &scope, file_id).await.0, "indexed");
        let mut tx = common::begin_as(db.db(), &scope).await;
        let indexed_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT indexed_at FROM m_music.tracks \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert!(indexed_at.is_some(), "successful indexing records its time");
    }

    #[tokio::test]
    async fn unreadable_tags_index_as_failed_but_playable() {
        let db = database().await;
        let household = common::household(db.db(), "index unreadable").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Bytes(
            b"not audio".to_vec(),
        )));
        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert!(matches!(outcome, JobOutcome::Done));
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "failed");
        assert_eq!(state.1.as_deref(), Some("tags-unreadable"));
        assert_eq!(state.2, "Demo 3");
        let mut tx = common::begin_as(db.db(), &scope).await;
        let indexed_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT indexed_at FROM m_music.tracks \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert!(indexed_at.is_none(), "failed indexing has no success time");
    }

    #[tokio::test]
    async fn failed_forced_reparse_preserves_successful_index_time() {
        let db = database().await;
        let household = common::household(db.db(), "index failed forced reparse").await;
        let (file_id, scope) = insert_track(db.db(), household).await;

        let successful = run(
            &context(
                db.db(),
                Arc::new(TestContent::new(ContentBehavior::Bytes(wav()))),
            ),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert_eq!(successful, JobOutcome::Done);

        let mut tx = common::begin_as(db.db(), &scope).await;
        let indexed_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT indexed_at FROM m_music.tracks \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap()
        .expect("successful indexing stores its time");
        tx.commit().await.unwrap();

        let failed = run(
            &context(
                db.db(),
                Arc::new(TestContent::new(ContentBehavior::Bytes(
                    b"not audio".to_vec(),
                ))),
            ),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert_eq!(failed, JobOutcome::Done);

        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "failed");
        assert_eq!(state.1.as_deref(), Some("tags-unreadable"));
        let mut tx = common::begin_as(db.db(), &scope).await;
        let after = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
            "SELECT indexed_at FROM m_music.tracks \
             WHERE household_id=core.current_household() AND file_id=$1",
        )
        .bind(file_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(after, Some(indexed_at));
    }

    #[tokio::test]
    async fn unavailable_source_retries() {
        let db = database().await;
        let household = common::household(db.db(), "index unavailable").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::Unavailable));
        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;
        assert!(
            matches!(outcome, JobOutcome::Retry { code, .. } if code.as_str() == "source-unavailable")
        );
        assert_eq!(track_state(db.db(), &scope, file_id).await.0, "pending");
    }

    #[tokio::test]
    async fn later_content_read_failure_retries_without_persisting_fallbacks() {
        let db = database().await;
        let household = common::household(db.db(), "index later read failure").await;
        let (file_id, scope) = insert_track(db.db(), household).await;
        let content = Arc::new(TestContent::new(ContentBehavior::FailsAfterFirstRead(
            flac_with_padding(2 * 1024 * 1024),
        )));

        let outcome = run(
            &context(db.db(), content),
            &scope,
            IndexPayload::new(file_id, true),
        )
        .await;

        assert!(
            matches!(outcome, JobOutcome::Retry { code, .. } if code.as_str() == "content-read-failed")
        );
        let state = track_state(db.db(), &scope, file_id).await;
        assert_eq!(state.0, "pending");
        assert_eq!(state.3, None);
    }
}
