//! Artwork candidate selection and derived image storage.

use std::cmp::Ordering;
use std::io::Cursor;
use std::time::Duration;

use bytes::Bytes;
use futures_util::StreamExt as _;
use serde::{Deserialize, Serialize};
use stube_sdk::blobs::{ByteRange, ByteStream};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, GlobalId, ModuleCtx, TxScope};
use uuid::Uuid;

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024;
const IMAGE_JOB_TIMEOUT: Duration = Duration::from_secs(30);

/// The household artwork refresh job.
pub const ARTWORK_JOB: &str = "music.artwork";

/// A request to recompute album and artist artwork for one household.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtworkPayload {}

impl JobPayload for ArtworkPayload {
    const KIND: &'static str = ARTWORK_JOB;
}

/// Registers the household artwork derivation job.
pub fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(artwork_job)
            .queue("media")
            .lease(Duration::from_secs(300))
            .max_attempts(5),
    );
}

/// Enqueues one coalesced artwork refresh in the caller's transaction.
pub(crate) async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed::<ArtworkPayload>(&ArtworkPayload::default())
        .map_err(|_| error_code("payload-invalid"))?
        .dedup_key("library");
    ctx.jobs()
        .map_err(|_| error_code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map_err(|_| error_code("artwork-enqueue-failed"))?;
    Ok(())
}

async fn artwork_job(job: JobCtx, _: ArtworkPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return retry("not-ready");
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("not-household"),
        };
    };
    run(ctx, &scope, ArtworkPayload::default()).await
}

/// Rebuilds the selected album and artist artwork for the job household.
pub async fn run(ctx: &ModuleCtx, scope: &TxScope, _: ArtworkPayload) -> JobOutcome {
    let albums = match load_albums(ctx, scope).await {
        Ok(albums) => albums,
        Err(outcome) => return outcome,
    };
    let folder_images = match load_artist_images(ctx, scope).await {
        Ok(images) => images,
        Err(outcome) => return outcome,
    };
    let mut album_results = Vec::with_capacity(albums.len());
    let mut artist_albums = std::collections::BTreeMap::<Uuid, Vec<ArtistAlbum>>::new();
    let mut decoded_images =
        std::collections::HashMap::<String, Result<ProcessedImage, ImageError>>::new();
    for album in &albums {
        let selected = match select_album_image(ctx, scope, album, &mut decoded_images).await {
            Ok(selected) => selected,
            Err(outcome) => return outcome,
        };
        for artist_id in &album.artist_ids {
            artist_albums
                .entry(*artist_id)
                .or_default()
                .push(ArtistAlbum {
                    album_id: album.id,
                    folder_path: album.folder_path.clone(),
                    year: album.year,
                    release_date: album.release_date.clone(),
                    space_ids: album.space_ids.clone(),
                    artwork: selected.as_ref().map(|value| value.image().clone()),
                });
        }
        album_results.push((album.clone(), selected));
    }
    let artist_results =
        match select_artist_images(&artist_albums, &folder_images, ctx, scope).await {
            Ok(results) => results,
            Err(outcome) => return outcome,
        };
    persist_artwork(ctx, scope, album_results, artist_results).await
}

#[derive(Clone)]
struct AlbumSnapshot {
    id: Uuid,
    revision: i64,
    folder_path: String,
    year: Option<i16>,
    release_date: Option<String>,
    tracks: Vec<TrackSnapshot>,
    artist_ids: Vec<Uuid>,
    space_ids: Vec<Uuid>,
}

#[derive(Clone)]
struct TrackSnapshot {
    file_id: Uuid,
    version: i64,
    revision: i64,
    space_id: Uuid,
    disc: Option<i16>,
    track: Option<i16>,
    content_etag: Option<String>,
}

#[derive(Clone)]
struct FolderSnapshot {
    file_id: Uuid,
    version: i64,
    space_id: Uuid,
    folder_path: String,
    priority: i16,
    size: i64,
}

struct ArtistAlbum {
    album_id: Uuid,
    folder_path: String,
    year: Option<i16>,
    release_date: Option<String>,
    space_ids: Vec<Uuid>,
    artwork: Option<StoredImage>,
}

#[derive(Clone)]
struct StoredImage {
    source: Candidate,
    version: i64,
    space_id: Uuid,
    bytes: Vec<u8>,
    processed: ProcessedImage,
}

impl Clone for ProcessedImage {
    fn clone(&self) -> Self {
        Self {
            mime: self.mime,
            width: self.width,
            height: self.height,
            variants: self.variants.clone(),
        }
    }
}

async fn load_albums(ctx: &ModuleCtx, scope: &TxScope) -> Result<Vec<AlbumSnapshot>, JobOutcome> {
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    let rows = sqlx::query_as::<_, (Uuid, String, Option<i16>, Option<String>, i64)>(
        "SELECT id,folder_path,year,release_date,revision FROM m_music.albums \
         WHERE household_id=core.current_household() ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    let mut albums = Vec::with_capacity(rows.len());
    for (id, folder_path, year, release_date, revision) in rows {
        let tracks = sqlx::query_as::<_, (Uuid, i64, i64, Uuid, Option<i16>, Option<i16>, Option<String>)>(
            "SELECT file_id,file_version,revision,space_id,disc_no,track_no,content_etag FROM m_music.tracks \
             WHERE household_id=core.current_household() AND album_id=$1 AND trashed_at IS NULL \
               AND state IN ('indexed','failed') ORDER BY disc_no NULLS LAST,track_no NULLS LAST,file_id",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?
        .into_iter()
        .map(|(file_id, version, revision, space_id, disc, track, content_etag)| TrackSnapshot {
            file_id,
            version,
            revision,
            space_id,
            disc,
            track,
            content_etag,
        })
        .collect::<Vec<_>>();
        let artist_ids = sqlx::query_scalar::<_, Uuid>(
            "SELECT artist_id FROM m_music.album_artists WHERE household_id=core.current_household() \
             AND album_id=$1 ORDER BY position",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
        let mut space_ids = tracks
            .iter()
            .map(|track| track.space_id)
            .collect::<Vec<_>>();
        space_ids.sort_unstable();
        space_ids.dedup();
        albums.push(AlbumSnapshot {
            id,
            revision,
            folder_path,
            year,
            release_date,
            tracks,
            artist_ids,
            space_ids,
        });
    }
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(albums)
}

async fn load_artist_images(
    ctx: &ModuleCtx,
    scope: &TxScope,
) -> Result<Vec<FolderSnapshot>, JobOutcome> {
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    let images = sqlx::query_as::<_, (Uuid, i64, Uuid, String, i16, i64)>(
        "SELECT file_id,file_version,space_id,folder_path,priority,size FROM m_music.folder_images \
         WHERE household_id=core.current_household() AND role='artist' AND trashed_at IS NULL \
         ORDER BY folder_path,file_id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?
    .into_iter()
    .map(
        |(file_id, version, space_id, folder_path, priority, size)| FolderSnapshot {
            file_id,
            version,
            space_id,
            folder_path,
            priority,
            size,
        },
    )
    .collect();
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(images)
}

enum SelectedImage {
    Embedded(StoredImage),
    Folder(StoredImage),
}

impl SelectedImage {
    fn image(&self) -> &StoredImage {
        match self {
            Self::Embedded(image) | Self::Folder(image) => image,
        }
    }

    fn into_image(self) -> StoredImage {
        match self {
            Self::Embedded(image) | Self::Folder(image) => image,
        }
    }
}

async fn select_album_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    album: &AlbumSnapshot,
    decoded_images: &mut std::collections::HashMap<String, Result<ProcessedImage, ImageError>>,
) -> Result<Option<SelectedImage>, JobOutcome> {
    let mut fallback = None;
    let mut front_cover = None;
    for track in &album.tracks {
        let (etag, pictures) =
            crate::index::read_embedded_pictures(ctx, scope, track.file_id).await?;
        if track
            .content_etag
            .as_ref()
            .is_some_and(|known| known != &etag)
        {
            return Err(retry("source-version-changed"));
        }
        for picture in pictures {
            let front = picture.picture_type == "front";
            let candidate = Candidate::Embedded {
                file_id: track.file_id,
                disc: track.disc,
                track: track.track,
                front_cover: front,
            };
            let content_hash = blake3::hash(&picture.data).to_hex().to_string();
            let decoded = if let Some(result) = decoded_images.get(&content_hash) {
                result.clone()
            } else {
                let result = decode_image(picture.data.clone()).await;
                decoded_images.insert(content_hash, result.clone());
                result
            };
            let processed = match decoded {
                Ok(processed) => processed,
                Err(error) => {
                    record_unreadable(
                        ctx,
                        scope,
                        UnreadableImage {
                            source: Candidate::Embedded {
                                file_id: track.file_id,
                                disc: track.disc,
                                track: track.track,
                                front_cover: front,
                            },
                            version: track.version,
                            space_id: track.space_id,
                            bytes: &picture.data,
                            mime: picture
                                .mime
                                .as_deref()
                                .unwrap_or("application/octet-stream"),
                            error,
                        },
                    )
                    .await?;
                    continue;
                }
            };
            let image = StoredImage {
                source: candidate,
                version: track.version,
                space_id: track.space_id,
                bytes: picture.data,
                processed,
            };
            if front {
                front_cover = Some(SelectedImage::Embedded(image));
                break;
            }
            if fallback.is_none() {
                fallback = Some(SelectedImage::Embedded(image));
            }
        }
        if front_cover.is_some() {
            break;
        }
    }
    if let Some(front) = front_cover {
        if let Some(other) = fallback {
            let candidates = [front.image().source.clone(), other.image().source.clone()];
            if select_album_candidate(&candidates) == Some(&candidates[0]) {
                return Ok(Some(front));
            }
            return Ok(Some(other));
        }
        return Ok(Some(front));
    }
    if fallback.is_some() {
        return Ok(fallback);
    }
    let folders = load_album_images(ctx, scope, album).await?;
    for folder in folders {
        if let Some(image) = read_folder_image(ctx, scope, &folder).await? {
            return Ok(Some(SelectedImage::Folder(image)));
        }
    }
    Ok(None)
}

async fn load_album_images(
    ctx: &ModuleCtx,
    scope: &TxScope,
    album: &AlbumSnapshot,
) -> Result<Vec<FolderSnapshot>, JobOutcome> {
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    let images = sqlx::query_as::<_, (Uuid, i64, Uuid, String, i16, i64)>(
        "SELECT file_id,file_version,space_id,folder_path,priority,size FROM m_music.folder_images \
         WHERE household_id=core.current_household() AND role='album' AND trashed_at IS NULL \
           AND folder_path=$1 AND space_id=ANY($2) ORDER BY priority,file_id",
    )
    .bind(&album.folder_path)
    .bind(&album.space_ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?
    .into_iter()
    .map(
        |(file_id, version, space_id, folder_path, priority, size)| FolderSnapshot {
            file_id,
            version,
            space_id,
            folder_path,
            priority,
            size,
        },
    )
    .collect();
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(images)
}

async fn read_folder_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    folder: &FolderSnapshot,
) -> Result<Option<StoredImage>, JobOutcome> {
    if u64::try_from(folder.size).unwrap_or(u64::MAX) > MAX_IMAGE_BYTES {
        return Ok(None);
    }
    let id = GlobalId::from_parts("files", "file", folder.file_id)
        .map_err(|_| permanent("invalid-file-id"))?;
    let read = crate::content::read(ctx, scope, &id, ByteRange::Full)
        .await
        .map_err(|problem| {
            tracing::warn!(?problem, file_id = %folder.file_id, "Music artwork source read failed");
            retry("source-unavailable")
        })?;
    if read.meta.size > MAX_IMAGE_BYTES {
        return Ok(None);
    }
    let bytes = read_bounded(read.body, MAX_IMAGE_BYTES)
        .await
        .map_err(|_| retry("source-read-failed"))?;
    let processed = match decode_image(bytes.clone()).await {
        Ok(processed) => processed,
        Err(error) => {
            record_unreadable(
                ctx,
                scope,
                UnreadableImage {
                    source: Candidate::Folder {
                        file_id: folder.file_id,
                        folder_path: folder.folder_path.clone(),
                        name: folder_name(folder.priority),
                    },
                    version: folder.version,
                    space_id: folder.space_id,
                    bytes: &bytes,
                    mime: read
                        .meta
                        .media_type
                        .as_deref()
                        .unwrap_or("application/octet-stream"),
                    error,
                },
            )
            .await?;
            return Ok(None);
        }
    };
    Ok(Some(StoredImage {
        source: Candidate::Folder {
            file_id: folder.file_id,
            folder_path: folder.folder_path.clone(),
            name: folder_name(folder.priority),
        },
        version: folder.version,
        space_id: folder.space_id,
        bytes,
        processed,
    }))
}

fn folder_name(priority: i16) -> String {
    let stem = match priority {
        0 => "cover",
        2 => "front",
        3 => "album",
        4 => "albumart",
        _ => "folder",
    };
    format!("{stem}.jpg")
}

async fn select_artist_images(
    albums: &std::collections::BTreeMap<Uuid, Vec<ArtistAlbum>>,
    folder_images: &[FolderSnapshot],
    ctx: &ModuleCtx,
    scope: &TxScope,
) -> Result<Vec<(Uuid, Option<StoredImage>)>, JobOutcome> {
    let mut results = Vec::with_capacity(albums.len());
    for (artist_id, albums) in albums {
        let album_paths = albums
            .iter()
            .map(|album| album.folder_path.as_str())
            .collect::<Vec<_>>();
        let mut candidates = Vec::new();
        for folder in folder_images {
            let parent_matches = album_paths.iter().any(|album_path| {
                album_path.rsplit_once('/').map_or("", |(parent, _)| parent) == folder.folder_path
            });
            let space_matches = albums
                .iter()
                .any(|album| album.space_ids.contains(&folder.space_id));
            if parent_matches && space_matches {
                candidates.push(Candidate::Folder {
                    file_id: folder.file_id,
                    folder_path: folder.folder_path.clone(),
                    name: "artist.jpg".to_owned(),
                });
            }
        }
        let mut remaining = candidates;
        let mut selected_folder = None;
        while let Some(candidate) = select_artist_image(&remaining, &album_paths).cloned() {
            remaining.retain(|remaining| remaining != &candidate);
            let Candidate::Folder { file_id, .. } = candidate else {
                continue;
            };
            if let Some(folder) = folder_images
                .iter()
                .find(|folder| folder.file_id == file_id)
                && let Some(image) = read_folder_image(ctx, scope, folder).await?
            {
                selected_folder = Some(image);
                break;
            }
        }
        if selected_folder.is_some() {
            results.push((*artist_id, selected_folder));
            continue;
        }
        let mut latest = albums.iter().collect::<Vec<_>>();
        latest.sort_by(|left, right| {
            right
                .year
                .cmp(&left.year)
                .then_with(|| right.release_date.cmp(&left.release_date))
                .then_with(|| left.album_id.cmp(&right.album_id))
        });
        results.push((
            *artist_id,
            latest.first().and_then(|album| album.artwork.clone()),
        ));
    }
    Ok(results)
}

async fn persist_artwork(
    ctx: &ModuleCtx,
    scope: &TxScope,
    albums: Vec<(AlbumSnapshot, Option<SelectedImage>)>,
    artists: Vec<(Uuid, Option<StoredImage>)>,
) -> JobOutcome {
    let Ok(mut tx) = ctx.begin(scope).await else {
        return retry("database-unavailable");
    };
    if let Err(outcome) = validate_album_snapshots(&mut tx, &albums).await {
        return outcome;
    }
    let mut stored = std::collections::HashMap::<String, Uuid>::new();
    for (album, selected) in albums {
        let artwork_id = if let Some(selected) = selected {
            let image = selected.into_image();
            if !source_is_current(&mut tx, &image).await {
                return retry("library-changed");
            }
            match store_image(ctx, scope, &mut tx, &image, &mut stored).await {
                Ok(id) => id,
                Err(outcome) => return outcome,
            }
        } else {
            None
        };
        if sqlx::query(
            "UPDATE m_music.albums SET artwork_id=$1 WHERE household_id=core.current_household() AND id=$2",
        )
        .bind(artwork_id)
        .bind(album.id)
        .execute(tx.conn())
        .await
        .is_err()
        {
            return retry("database-unavailable");
        }
    }
    for (artist_id, image) in artists {
        let artwork_id = if let Some(image) = image {
            if !source_is_current(&mut tx, &image).await {
                return retry("library-changed");
            }
            match store_image(ctx, scope, &mut tx, &image, &mut stored).await {
                Ok(id) => id,
                Err(outcome) => return outcome,
            }
        } else {
            None
        };
        if sqlx::query(
            "UPDATE m_music.artists SET artwork_id=$1 WHERE household_id=core.current_household() AND id=$2",
        )
        .bind(artwork_id)
        .bind(artist_id)
        .execute(tx.conn())
        .await
        .is_err()
        {
            return retry("database-unavailable");
        }
    }
    if let Err(outcome) = cleanup_unused_artwork(ctx, &mut tx).await {
        return outcome;
    }
    if tx.commit().await.is_err() {
        return retry("database-unavailable");
    }
    JobOutcome::Done
}

async fn validate_album_snapshots(
    tx: &mut HouseholdTx,
    albums: &[(AlbumSnapshot, Option<SelectedImage>)],
) -> Result<(), JobOutcome> {
    for (album, _) in albums {
        let current_album = sqlx::query_as::<_, (i64, String)>(
            "SELECT revision,folder_path FROM m_music.albums WHERE household_id=core.current_household() \
             AND id=$1 FOR UPDATE",
        )
        .bind(album.id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
        if current_album != Some((album.revision, album.folder_path.clone())) {
            return Err(retry("library-changed"));
        }
        let artist_ids = sqlx::query_scalar::<_, Uuid>(
            "SELECT artist_id FROM m_music.album_artists WHERE household_id=core.current_household() \
             AND album_id=$1 ORDER BY position",
        )
        .bind(album.id)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
        if artist_ids != album.artist_ids {
            return Err(retry("library-changed"));
        }
        let live_count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.tracks WHERE household_id=core.current_household() \
             AND album_id=$1 AND trashed_at IS NULL AND state IN ('indexed','failed')",
        )
        .bind(album.id)
        .fetch_one(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
        if usize::try_from(live_count).ok() != Some(album.tracks.len()) {
            return Err(retry("library-changed"));
        }
        for track in &album.tracks {
            let current_revision = sqlx::query_scalar::<_, i64>(
                "SELECT revision FROM m_music.tracks WHERE household_id=core.current_household() \
                 AND album_id=$1 AND file_id=$2 AND file_version=$3 AND trashed_at IS NULL FOR UPDATE",
            )
            .bind(album.id)
            .bind(track.file_id)
            .bind(track.version)
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| retry("database-unavailable"))?;
            if current_revision != Some(track.revision) {
                return Err(retry("library-changed"));
            }
        }
    }
    Ok(())
}

async fn cleanup_unused_artwork(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), JobOutcome> {
    let Ok(unused) = sqlx::query_scalar::<_, Uuid>(
        "SELECT a.id FROM m_music.artwork a WHERE a.household_id=core.current_household() \
         AND NOT EXISTS(SELECT 1 FROM m_music.albums al WHERE al.household_id=a.household_id AND al.artwork_id=a.id) \
         AND NOT EXISTS(SELECT 1 FROM m_music.artists ar WHERE ar.household_id=a.household_id AND ar.artwork_id=a.id) \
         AND NOT EXISTS(SELECT 1 FROM m_music.tracks t WHERE t.household_id=a.household_id AND t.artwork_id=a.id) \
         AND a.error_code IS NULL",
    )
    .fetch_all(tx.conn())
    .await
    else {
        return Err(retry("database-unavailable"));
    };
    let Ok(blobs) = ctx.blobs() else {
        return Err(retry("blob-store-unavailable"));
    };
    for id in unused {
        let Ok(owner) = GlobalId::from_parts("music", "artwork", id) else {
            return Err(JobOutcome::Permanent {
                code: error_code("invalid-artwork-id"),
            });
        };
        if blobs.release(tx, &owner, None).await.is_err()
            || sqlx::query(
                "DELETE FROM m_music.artwork WHERE household_id=core.current_household() AND id=$1",
            )
            .bind(id)
            .execute(tx.conn())
            .await
            .is_err()
        {
            return Err(retry("artwork-cleanup-failed"));
        }
    }
    Ok(())
}

async fn source_is_current(tx: &mut HouseholdTx, image: &StoredImage) -> bool {
    let current = match &image.source {
        Candidate::Embedded { file_id, .. } => {
            sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() \
             AND file_id=$1 AND file_version=$2 AND trashed_at IS NULL)",
        )
        .bind(file_id)
        .bind(image.version)
        .fetch_one(tx.conn())
        .await
        }
        Candidate::Folder {
            file_id,
            folder_path,
            ..
        } => {
            sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM m_music.folder_images WHERE household_id=core.current_household() \
             AND file_id=$1 AND file_version=$2 AND space_id=$3 AND folder_path=$4 AND trashed_at IS NULL)",
        )
        .bind(file_id)
        .bind(image.version)
        .bind(image.space_id)
        .bind(folder_path)
        .fetch_one(tx.conn())
        .await
        }
    };
    matches!(current, Ok(true))
}

struct UnreadableImage<'a> {
    source: Candidate,
    version: i64,
    space_id: Uuid,
    bytes: &'a [u8],
    mime: &'a str,
    error: ImageError,
}

async fn record_unreadable(
    ctx: &ModuleCtx,
    scope: &TxScope,
    unreadable: UnreadableImage<'_>,
) -> Result<(), JobOutcome> {
    let UnreadableImage {
        source,
        version,
        space_id,
        bytes,
        mime,
        error,
    } = unreadable;
    let (width, height) = match error {
        ImageError::TooLarge { width, height } => (width, height),
        ImageError::Unsupported | ImageError::Unreadable => (0, 0),
    };
    let image = StoredImage {
        source: source.clone(),
        version,
        space_id,
        bytes: bytes.to_vec(),
        processed: ProcessedImage {
            mime: "image/jpeg",
            width,
            height,
            variants: Vec::new(),
        },
    };
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    if !source_is_current(&mut tx, &image).await {
        return Err(retry("library-changed"));
    }
    let hash = blake3::hash(bytes).to_hex().to_string();
    upsert_artwork(
        &mut tx,
        ArtworkRow {
            content_hash: &hash,
            origin: if matches!(&source, Candidate::Embedded { .. }) {
                "embedded"
            } else {
                "folder"
            },
            file_id: candidate_file_id(&source),
            original_blob: None,
            mime,
            width,
            height,
            error_code: Some("artwork-unreadable"),
        },
    )
    .await
    .map_err(|_| retry("database-unavailable"))?;
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(())
}

async fn store_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    tx: &mut HouseholdTx,
    image: &StoredImage,
    stored: &mut std::collections::HashMap<String, Uuid>,
) -> Result<Option<Uuid>, JobOutcome> {
    let hash = blake3::hash(&image.bytes).to_hex().to_string();
    if let Some(id) = stored.get(&hash) {
        return Ok(Some(*id));
    }
    let embedded = matches!(image.source, Candidate::Embedded { .. });
    let original = if embedded {
        let (meta, receipt) = put_blob(ctx, scope, &image.bytes, image.processed.mime).await?;
        Some((meta.hash, receipt))
    } else {
        None
    };
    let original_blob = original.as_ref().map(|value| value.0.to_string());
    let id = upsert_artwork(
        tx,
        ArtworkRow {
            content_hash: &hash,
            origin: if embedded { "embedded" } else { "folder" },
            file_id: candidate_file_id(&image.source),
            original_blob: original_blob.as_deref(),
            mime: image.processed.mime,
            width: image.processed.width,
            height: image.processed.height,
            error_code: None,
        },
    )
    .await
    .map_err(|_| retry("database-unavailable"))?;
    let owner =
        GlobalId::from_parts("music", "artwork", id).map_err(|_| JobOutcome::Permanent {
            code: error_code("invalid-artwork-id"),
        })?;
    let blobs = ctx.blobs().map_err(|_| retry("blob-store-unavailable"))?;
    blobs
        .release(tx, &owner, None)
        .await
        .map_err(|_| retry("blob-store-failed"))?;
    let mut sizes = serde_json::Map::new();
    if let Some((hash, receipt)) = &original {
        let hint = format!(
            "music/artwork/{id}/original.{}",
            extension(image.processed.mime)
        );
        blobs
            .reference_scoped(tx, scope, hash, &owner, receipt, Some(&hint))
            .await
            .map_err(|_| retry("blob-reference-failed"))?;
    }
    for (size, bytes) in &image.processed.variants {
        let (meta, receipt) = put_blob(ctx, scope, bytes, "image/jpeg").await?;
        let hint = format!("music/artwork/{id}/{size}.jpg");
        blobs
            .reference_scoped(tx, scope, &meta.hash, &owner, &receipt, Some(&hint))
            .await
            .map_err(|_| retry("blob-reference-failed"))?;
        sizes.insert(
            size.to_string(),
            serde_json::Value::String(meta.hash.to_string()),
        );
    }
    sqlx::query(
        "UPDATE m_music.artwork SET sizes=$1,error_code=NULL WHERE household_id=core.current_household() AND id=$2",
    )
    .bind(serde_json::Value::Object(sizes))
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    stored.insert(hash, id);
    Ok(Some(id))
}

async fn put_blob(
    ctx: &ModuleCtx,
    scope: &TxScope,
    bytes: &[u8],
    media_type: &str,
) -> Result<(stube_sdk::blobs::BlobMeta, stube_sdk::blobs::PutReceipt), JobOutcome> {
    let body: ByteStream = Box::pin(futures_util::stream::once({
        let bytes = Bytes::copy_from_slice(bytes);
        async move { Ok::<_, std::io::Error>(bytes) }
    }));
    ctx.blobs()
        .map_err(|_| retry("blob-store-unavailable"))?
        .put(scope, body, None, Some(media_type))
        .await
        .map_err(|_| retry("blob-store-failed"))
}

fn extension(mime: &str) -> &'static str {
    match mime {
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "jpg",
    }
}

struct ArtworkRow<'a> {
    content_hash: &'a str,
    origin: &'a str,
    file_id: Uuid,
    original_blob: Option<&'a str>,
    mime: &'a str,
    width: u32,
    height: u32,
    error_code: Option<&'a str>,
}

async fn upsert_artwork(
    tx: &mut HouseholdTx,
    artwork: ArtworkRow<'_>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO m_music.artwork (household_id,id,content_hash,origin,origin_file_id,original_blob,mime,width,height,error_code) \
         VALUES (core.current_household(),$1,$2,$3,$4,$5,$6,$7,$8,$9) \
         ON CONFLICT (household_id,content_hash) DO UPDATE SET \
           origin=EXCLUDED.origin,origin_file_id=EXCLUDED.origin_file_id, \
           original_blob=COALESCE(EXCLUDED.original_blob,m_music.artwork.original_blob), \
           mime=EXCLUDED.mime,width=EXCLUDED.width,height=EXCLUDED.height, \
           error_code=CASE WHEN EXCLUDED.error_code IS NULL THEN NULL ELSE COALESCE(m_music.artwork.error_code,EXCLUDED.error_code) END \
         RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(artwork.content_hash)
    .bind(artwork.origin)
    .bind(artwork.file_id)
    .bind(artwork.original_blob)
    .bind(artwork.mime)
    .bind(i32::try_from(artwork.width).unwrap_or(i32::MAX))
    .bind(i32::try_from(artwork.height).unwrap_or(i32::MAX))
    .bind(artwork.error_code)
    .fetch_one(tx.conn())
    .await
}

async fn read_bounded(mut body: ByteStream, limit: u64) -> Result<Vec<u8>, std::io::Error> {
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await {
        let chunk = chunk?;
        if u64::try_from(bytes.len())
            .unwrap_or(u64::MAX)
            .saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX))
            > limit
        {
            return Err(std::io::Error::other("image exceeds the read limit"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn candidate_file_id(candidate: &Candidate) -> Uuid {
    match candidate {
        Candidate::Embedded { file_id, .. } | Candidate::Folder { file_id, .. } => *file_id,
    }
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: Some(Duration::from_secs(30)),
        code: error_code(code),
    }
}

fn permanent(code: &'static str) -> JobOutcome {
    JobOutcome::Permanent {
        code: error_code(code),
    }
}

fn error_code(code: &'static str) -> ErrorCode {
    ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Candidate {
    Embedded {
        file_id: Uuid,
        disc: Option<i16>,
        track: Option<i16>,
        front_cover: bool,
    },
    Folder {
        file_id: Uuid,
        folder_path: String,
        name: String,
    },
}

fn select_album_candidate(candidates: &[Candidate]) -> Option<&Candidate> {
    candidates
        .iter()
        .min_by_key(|candidate| candidate_key(candidate))
}

fn candidate_key(candidate: &Candidate) -> (u8, i16, i16, u8, Uuid) {
    match candidate {
        Candidate::Embedded {
            file_id,
            disc,
            track,
            front_cover,
        } => (
            u8::from(!*front_cover),
            disc.unwrap_or(i16::MAX),
            track.unwrap_or(i16::MAX),
            0,
            *file_id,
        ),
        Candidate::Folder { file_id, name, .. } => (
            2,
            i16::MAX,
            i16::MAX,
            folder_image_priority(name).unwrap_or(u8::MAX),
            *file_id,
        ),
    }
}

fn folder_image_priority(name: &str) -> Option<u8> {
    let (stem, extension) = name.rsplit_once('.')?;
    if !["jpg", "jpeg", "png", "webp"].contains(&extension.to_ascii_lowercase().as_str()) {
        return None;
    }
    match stem.to_ascii_lowercase().as_str() {
        "cover" => Some(0),
        "folder" => Some(1),
        "front" => Some(2),
        "album" => Some(3),
        "albumart" => Some(4),
        _ => None,
    }
}

pub(crate) fn classify_folder_image(name: &str) -> Option<(&'static str, i16)> {
    let (stem, extension) = name.rsplit_once('.')?;
    if !["jpg", "jpeg", "png", "webp"].contains(&extension.to_ascii_lowercase().as_str()) {
        return None;
    }
    if stem.eq_ignore_ascii_case("artist") {
        return Some(("artist", 0));
    }
    folder_image_priority(name).map(|priority| ("album", i16::from(priority)))
}

fn select_artist_image<'a>(
    candidates: &'a [Candidate],
    album_folders: &[&str],
) -> Option<&'a Candidate> {
    candidates
        .iter()
        .filter(|candidate| {
            let Candidate::Folder {
                folder_path, name, ..
            } = candidate
            else {
                return false;
            };
            classify_folder_image(name).is_some_and(|(role, _)| role == "artist")
                && album_folders.iter().any(|album_folder| {
                    album_folder
                        .rsplit_once('/')
                        .map_or("", |(parent, _)| parent)
                        == folder_path
                })
        })
        .min_by(|left, right| match (left, right) {
            (
                Candidate::Folder {
                    folder_path: left,
                    file_id: left_id,
                    ..
                },
                Candidate::Folder {
                    folder_path: right,
                    file_id: right_id,
                    ..
                },
            ) => left.cmp(right).then_with(|| left_id.cmp(right_id)),
            _ => Ordering::Equal,
        })
}

#[derive(Debug)]
struct ProcessedImage {
    mime: &'static str,
    width: u32,
    height: u32,
    variants: Vec<(u32, Vec<u8>)>,
}

fn process_image(bytes: &[u8]) -> Result<ProcessedImage, ImageError> {
    use image::ImageDecoder as _;

    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| ImageError::Unreadable)?;
    let format = reader.format().ok_or(ImageError::Unreadable)?;
    let mime = match format {
        image::ImageFormat::Jpeg => "image/jpeg",
        image::ImageFormat::Png => "image/png",
        image::ImageFormat::WebP => "image/webp",
        _ => return Err(ImageError::Unsupported),
    };
    let mut decoder = reader.into_decoder().map_err(|_| ImageError::Unreadable)?;
    let (width, height) = decoder.dimensions();
    if !dimensions_allowed(width, height) {
        return Err(ImageError::TooLarge { width, height });
    }
    let orientation = decoder.orientation().map_err(|_| ImageError::Unreadable)?;
    let mut image =
        image::DynamicImage::from_decoder(decoder).map_err(|_| ImageError::Unreadable)?;
    image.apply_orientation(orientation);
    let (width, height) = (image.width(), image.height());
    let mut variants = Vec::with_capacity(4);
    for size in [128, 300, 600, 1200] {
        let edge = image.width().max(image.height());
        let resized = if edge > size {
            image.resize(size, size, image::imageops::FilterType::Lanczos3)
        } else {
            image.clone()
        };
        let mut output = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut output, 85)
            .encode_image(&resized.to_rgb8())
            .map_err(|_| ImageError::Unreadable)?;
        variants.push((size, output));
    }
    Ok(ProcessedImage {
        mime,
        width,
        height,
        variants,
    })
}

fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS
}

async fn decode_image(bytes: Vec<u8>) -> Result<ProcessedImage, ImageError> {
    let mut worker = tokio::task::spawn_blocking(move || process_image(&bytes));
    match tokio::time::timeout(IMAGE_JOB_TIMEOUT, &mut worker).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) | Err(_) => Err(ImageError::Unreadable),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageError {
    TooLarge { width: u32, height: u32 },
    Unsupported,
    Unreadable,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::music_test_common as common;
    use image::GenericImageView as _;

    #[test]
    fn front_cover_of_lowest_track_wins() {
        let low_track = Uuid::from_u128(1);
        let high_track = Uuid::from_u128(2);
        let candidates = [
            Candidate::Embedded {
                file_id: high_track,
                disc: Some(1),
                track: Some(2),
                front_cover: true,
            },
            Candidate::Embedded {
                file_id: low_track,
                disc: Some(1),
                track: Some(1),
                front_cover: true,
            },
        ];

        assert_eq!(select_album_candidate(&candidates), Some(&candidates[1]));
    }

    #[test]
    fn folder_png_case_insensitive_fallback() {
        assert_eq!(folder_image_priority("Folder.PNG"), Some(1));
        assert_eq!(classify_folder_image("artist.WEBP"), Some(("artist", 0)));
        assert_eq!(classify_folder_image("cover.gif"), None);
    }

    #[tokio::test]
    async fn same_embedded_picture_stored_once() {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artwork deduplication").await;
        let mut tx = common::begin(db.db(), household).await;
        let hash = "0123456789abcdef".repeat(4);

        let first = upsert_artwork(
            &mut tx,
            ArtworkRow {
                content_hash: &hash,
                origin: "embedded",
                file_id: Uuid::from_u128(1),
                original_blob: None,
                mime: "image/jpeg",
                width: 1,
                height: 1,
                error_code: None,
            },
        )
        .await
        .unwrap();
        let second = upsert_artwork(
            &mut tx,
            ArtworkRow {
                content_hash: &hash,
                origin: "embedded",
                file_id: Uuid::from_u128(2),
                original_blob: None,
                mime: "image/jpeg",
                width: 1,
                height: 1,
                error_code: None,
            },
        )
        .await
        .unwrap();
        let count = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM m_music.artwork WHERE household_id=core.current_household()",
        )
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(first, second);
        assert_eq!(count, 1);
    }

    #[test]
    fn artist_image_from_parent_folder() {
        let artist_file = Candidate::Folder {
            file_id: Uuid::from_u128(7),
            folder_path: "Music/Band".to_owned(),
            name: "artist.jpg".to_owned(),
        };
        assert_eq!(
            select_artist_image(std::slice::from_ref(&artist_file), &["Music/Band/Album"]),
            Some(&artist_file)
        );
    }

    #[test]
    fn derives_four_sizes_without_upscaling() {
        let bytes = png(8, 4);
        let processed = process_image(&bytes).unwrap();
        assert_eq!(processed.variants.len(), 4);
        for (_, jpeg) in processed.variants {
            let image = image::load_from_memory(&jpeg).unwrap();
            assert_eq!(image.dimensions(), (8, 4));
        }
    }

    #[test]
    fn decompression_bomb_is_skipped() {
        assert!(!dimensions_allowed(50_000, 50_000));
        assert!(matches!(process_image(&png(8, 4)), Ok(_)));
    }

    #[test]
    fn metadata_is_stripped() {
        let bytes = jpeg_with_orientation(1);
        let processed = process_image(&bytes).unwrap();
        assert!(
            processed.variants[0]
                .1
                .windows(4)
                .all(|window| window != b"Exif")
        );
    }

    #[test]
    fn exif_orientation_is_applied() {
        let processed = process_image(&jpeg_with_orientation(6)).unwrap();
        assert_eq!((processed.width, processed.height), (1, 2));
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::DynamicImage::new_rgb8(width, height);
        let mut cursor = Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    fn jpeg_with_orientation(orientation: u16) -> Vec<u8> {
        let image = image::DynamicImage::new_rgb8(2, 1);
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut jpeg)
            .encode_image(&image)
            .unwrap();
        let mut tiff = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(b"\0\0\0\0\0\0");
        let segment_length = u16::try_from(tiff.len() + 2).unwrap();
        let mut result = jpeg[..2].to_vec();
        result.extend_from_slice(&[0xff, 0xe1]);
        result.extend_from_slice(&segment_length.to_be_bytes());
        result.extend_from_slice(&tiff);
        result.extend_from_slice(&jpeg[2..]);
        result
    }
}
