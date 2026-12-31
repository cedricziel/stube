//! Artwork candidate selection and derived image storage.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::future::Future;
use std::io::Cursor;
use std::sync::{Arc, LazyLock, Weak};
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
const MAX_IMAGE_SOURCE_BYTES: usize = 20 * 1024 * 1024;
const MAX_DERIVED_IMAGE_BYTES: usize = 20 * 1024 * 1024;
const MAX_CACHED_ARTWORK_TEMPLATES: usize = 64;
#[cfg(test)]
const MAX_RETAINED_IMAGE_PAYLOAD_BYTES: usize =
    crate::tags::MAX_METADATA_BYTES + MAX_DERIVED_IMAGE_BYTES;
#[cfg(test)]
const _: () = assert!(MAX_RETAINED_IMAGE_PAYLOAD_BYTES == 44 * 1024 * 1024);
const MAX_IMAGE_PIXELS: u64 = 64_000_000;
const IMAGE_JOB_TIMEOUT: Duration = Duration::from_secs(30);
static IMAGE_SELECTION: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(1)));
static IMAGE_WORKERS: LazyLock<Arc<tokio::sync::Semaphore>> =
    LazyLock::new(|| Arc::new(tokio::sync::Semaphore::new(2)));
#[cfg(test)]
static IMAGE_SELECTION_TEST_LOCK: LazyLock<tokio::sync::Mutex<()>> =
    LazyLock::new(|| tokio::sync::Mutex::new(()));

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
            .lease(Duration::from_secs(120))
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

/// Whether a folder image now counts for an album or artist that has no picture.
pub(crate) async fn missing(tx: &mut HouseholdTx) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM m_music.folder_images i JOIN m_music.tracks t \
             ON t.household_id=i.household_id AND t.space_id=i.space_id AND t.trashed_at IS NULL \
           WHERE i.household_id=core.current_household() AND i.trashed_at IS NULL \
             AND ((i.role='album' AND t.folder_path=i.folder_path \
                 AND EXISTS (SELECT 1 FROM m_music.albums a WHERE a.household_id=t.household_id \
                   AND a.id=t.album_id AND a.artwork_id IS NULL)) \
               OR (i.role='artist' AND regexp_replace(t.folder_path,'/?[^/]*$','')=i.folder_path \
                 AND EXISTS (SELECT 1 FROM m_music.album_artists aa JOIN m_music.artists ar \
                     ON ar.household_id=aa.household_id AND ar.id=aa.artist_id \
                   WHERE aa.household_id=t.household_id AND aa.album_id=t.album_id \
                     AND ar.artwork_id IS NULL))))",
    )
    .fetch_one(tx.conn())
    .await
}

pub(crate) async fn lock_source_set(tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(tx.household().uuid().to_string())
        .execute(tx.conn())
        .await
        .map_err(|_| error_code("database-unavailable"))?;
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
    run_until_cancelled(ctx, &scope, job.cancelled()).await
}

/// Rebuilds the selected album and artist artwork for the job household.
pub async fn run(ctx: &ModuleCtx, scope: &TxScope, _: ArtworkPayload) -> JobOutcome {
    run_until_cancelled(ctx, scope, std::future::pending()).await
}

async fn run_until_cancelled(
    ctx: &ModuleCtx,
    scope: &TxScope,
    cancelled: impl Future<Output = ()>,
) -> JobOutcome {
    let mut cancelled = std::pin::pin!(cancelled);
    let albums = match tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        result = load_albums(ctx, scope) => result,
    } {
        Ok(albums) => albums,
        Err(outcome) => return outcome,
    };
    let folder_images = match tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        result = load_artist_images(ctx, scope, &albums) => result,
    } {
        Ok(images) => images,
        Err(outcome) => return outcome,
    };
    let mut artist_albums = BTreeMap::<Uuid, Vec<ArtistAlbum>>::new();
    let mut image_cache = ArtworkTemplateCache::default();
    let (artists_with_artwork, household_artists) = match tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        artists = load_artists(ctx, scope) => artists,
    } {
        Ok(artists) => artists,
        Err(outcome) => return outcome,
    };
    for artist_id in artists_with_artwork {
        artist_albums.entry(artist_id).or_default();
    }
    let mut albums_to_persist = Vec::with_capacity(albums.len());
    // Their pictures stay as they are.
    let mut skipped = Vec::new();
    let mut failed_artist_ids = BTreeSet::new();
    let mut retry_pending = false;
    for album in albums {
        if album.leading_tracks().any(|track| track.mounted) {
            // Its pictures would be read again at every refresh, from a disk others use.
            skipped.push(album.id);
            continue;
        }
        if album.leading_tracks().any(|track| track.waiting) {
            // The index job asks for this one again.
            skipped.push(album.id);
            failed_artist_ids.extend(album.artist_ids.iter().copied());
            continue;
        }
        let selected = tokio::select! {
            biased;
            () = &mut cancelled => return cancellation_requested(),
            selected = select_album_image(ctx, scope, &album, &mut image_cache) => selected,
        };
        let Ok(selected) = selected else {
            retry_pending = true;
            skipped.push(album.id);
            failed_artist_ids.extend(album.artist_ids.iter().copied());
            continue;
        };
        retry_pending |= selected.incomplete();
        let has_artwork = selected.selected.is_some();
        let staged = selected.selected.map(SelectedImage::into_staged);
        add_album_artists(&mut artist_albums, &album, has_artwork);
        albums_to_persist.push((album, staged, selected.folders));
    }
    artist_albums.retain(|artist_id, _| !failed_artist_ids.contains(artist_id));
    keep_leading_albums(&mut artist_albums, &household_artists);
    let artist_selection = tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        results = select_artist_images(&artist_albums, &folder_images, ctx, scope, &mut image_cache) => results,
    };
    let (artist_results, failed_artists, artist_retry) = if let Ok(results) = artist_selection {
        results
    } else {
        retry_pending = true;
        (Vec::new(), BTreeSet::new(), false)
    };
    retry_pending |= artist_retry;
    failed_artist_ids.extend(failed_artists);
    let artist_results = artist_results
        .into_iter()
        .filter(|artist| !failed_artist_ids.contains(&artist.artist_id))
        .collect();
    let prepared = tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        prepared = prepare_artwork(ctx, scope, albums_to_persist, artist_results) => prepared,
    };
    let tx = match prepared {
        Ok(tx) => tx,
        Err(outcome) => return outcome,
    };
    tokio::select! {
        biased;
        () = &mut cancelled => return cancellation_requested(),
        () = std::future::ready(()) => {}
    }
    match commit_artwork(tx, &skipped).await {
        JobOutcome::Done if retry_pending => retry("source-unavailable"),
        outcome => outcome,
    }
}

fn cancellation_requested() -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::CANCELLED,
    }
}

struct AlbumSnapshot {
    id: Uuid,
    revision: i64,
    folder_path: String,
    year: Option<i16>,
    release_date: Option<String>,
    tracks: Vec<TrackSnapshot>,
    artist_ids: Vec<Uuid>,
}

#[derive(Clone)]
struct TrackSnapshot {
    file_id: Uuid,
    version: i64,
    revision: i64,
    space_id: Uuid,
    folder_path: String,
    disc: Option<i16>,
    track: Option<i16>,
    content_etag: Option<String>,
    link_id: Option<Uuid>,
    /// Has new content that the index job has not read yet.
    waiting: bool,
    mounted: bool,
}

impl AlbumSnapshot {
    fn leading_link(&self) -> Option<Uuid> {
        crate::origin::leading(self.tracks.iter().map(|track| track.link_id))
    }

    /// The tracks that give the album its picture; validation covers all of them.
    fn leading_tracks(&self) -> impl Iterator<Item = &TrackSnapshot> {
        let leading = self.leading_link();
        self.tracks
            .iter()
            .filter(move |track| track.link_id == leading)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FolderSnapshot {
    file_id: Uuid,
    version: i64,
    space_id: Uuid,
    folder_path: String,
    priority: i16,
    size: i64,
    role: String,
    content_etag: Option<String>,
    link_id: Option<Uuid>,
}

struct ArtistAlbum {
    album_id: Uuid,
    track_locations: Arc<Vec<(Uuid, String)>>,
    year: Option<i16>,
    release_date: Option<String>,
    has_artwork: bool,
    link_id: Option<Uuid>,
}

fn add_album_artists(
    artist_albums: &mut BTreeMap<Uuid, Vec<ArtistAlbum>>,
    album: &AlbumSnapshot,
    has_artwork: bool,
) {
    let track_locations = Arc::new(
        album
            .leading_tracks()
            .map(|track| (track.space_id, track.folder_path.clone()))
            .collect::<Vec<_>>(),
    );
    for artist_id in &album.artist_ids {
        artist_albums
            .entry(*artist_id)
            .or_default()
            .push(ArtistAlbum {
                album_id: album.id,
                track_locations: Arc::clone(&track_locations),
                year: album.year,
                release_date: album.release_date.clone(),
                has_artwork,
                link_id: album.leading_link(),
            });
    }
}

/// Leaves each artist the albums of its leading origin, so that no guest gives the picture of
/// an artist the household has. `household` credits come through no link.
fn keep_leading_albums(
    artist_albums: &mut BTreeMap<Uuid, Vec<ArtistAlbum>>,
    household: &BTreeSet<Uuid>,
) {
    for (artist_id, albums) in artist_albums {
        let leading = if household.contains(artist_id) {
            None
        } else {
            crate::origin::leading(albums.iter().map(|album| album.link_id))
        };
        albums.retain(|album| album.link_id == leading);
    }
}

struct StoredImage {
    source: Candidate,
    version: i64,
    space_id: Uuid,
    bytes: Vec<u8>,
    processed: ProcessedImage,
}

struct PreparedEmbeddedImage {
    source: Candidate,
    version: i64,
    space_id: Uuid,
    bytes: Vec<u8>,
    processed: Option<ProcessedImage>,
    template: Option<Arc<ArtworkTemplate>>,
}

#[derive(Clone)]
struct StagedImage {
    source: Candidate,
    version: i64,
    space_id: Uuid,
    template: Arc<ArtworkTemplate>,
    original_blob: Option<String>,
    original: Option<Arc<StagedBlob>>,
}

struct ArtworkTemplate {
    content_hash: String,
    mime: &'static str,
    width: u32,
    height: u32,
    sizes: serde_json::Value,
    blobs: BTreeMap<String, Arc<StagedBlob>>,
}

#[derive(Default)]
struct ArtworkTemplateCache {
    entries: HashMap<String, Arc<ArtworkTemplate>>,
    selected: HashMap<String, Weak<ArtworkTemplate>>,
    recency: VecDeque<String>,
}

impl ArtworkTemplateCache {
    fn get(&mut self, content_hash: &str) -> Option<Arc<ArtworkTemplate>> {
        let template = if let Some(template) = self.entries.get(content_hash).cloned() {
            template
        } else {
            self.selected.get(content_hash)?.upgrade()?
        };
        self.insert(Arc::clone(&template));
        Some(template)
    }

    fn remember_selected(&mut self, template: &Arc<ArtworkTemplate>) {
        self.selected
            .insert(template.content_hash.clone(), Arc::downgrade(template));
    }

    fn insert(&mut self, template: Arc<ArtworkTemplate>) {
        let content_hash = template.content_hash.clone();
        if !self.entries.contains_key(&content_hash)
            && self.entries.len() >= MAX_CACHED_ARTWORK_TEMPLATES
            && let Some(oldest) = self.recency.pop_front()
        {
            drop(self.entries.remove(&oldest));
        }
        self.touch(&content_hash);
        self.entries.insert(content_hash, template);
    }

    fn touch(&mut self, content_hash: &str) {
        self.recency.retain(|key| key != content_hash);
        self.recency.push_back(content_hash.to_owned());
    }
}

struct StagedBlob {
    hash: stube_sdk::BlobHash,
    receipt: Arc<stube_sdk::blobs::PutReceipt>,
    hint: String,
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
        let tracks = sqlx::query_as::<_, (Uuid, i64, i64, Uuid, String, Option<i16>, Option<i16>, Option<String>, Option<Uuid>, bool, bool)>(
            "SELECT file_id,file_version,revision,space_id,folder_path,disc_no,track_no,content_etag,link_id, \
                    state='pending', origin IS NOT DISTINCT FROM 'external' FROM m_music.tracks \
             WHERE household_id=core.current_household() AND album_id=$1 AND trashed_at IS NULL \
             ORDER BY disc_no NULLS LAST,track_no NULLS LAST,file_id",
        )
        .bind(id)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?
        .into_iter()
        .map(|(file_id, version, revision, space_id, folder_path, disc, track, content_etag, link_id, waiting, mounted)| TrackSnapshot {
            file_id,
            version,
            revision,
            space_id,
            folder_path,
            disc,
            track,
            content_etag,
            link_id,
            waiting,
            mounted,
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
        albums.push(AlbumSnapshot {
            id,
            revision,
            folder_path,
            year,
            release_date,
            tracks,
            artist_ids,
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
    albums: &[AlbumSnapshot],
) -> Result<Vec<FolderSnapshot>, JobOutcome> {
    let locations = artist_locations(albums);
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    let images = fetch_artist_images(&mut tx, &locations)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(images)
}

async fn fetch_artist_images(
    tx: &mut HouseholdTx,
    locations: &BTreeSet<(Uuid, String)>,
) -> Result<Vec<FolderSnapshot>, sqlx::Error> {
    let (spaces, paths): (Vec<_>, Vec<_>) = locations.iter().cloned().unzip();
    let rows = sqlx::query_as::<_, (Uuid, i64, Uuid, String, i16, i64, String, Option<String>, Option<Uuid>)>(
        "SELECT file_id,file_version,space_id,folder_path,priority,size,role,content_etag,link_id FROM m_music.folder_images \
         WHERE household_id=core.current_household() AND trashed_at IS NULL AND role='artist' \
           AND EXISTS (SELECT 1 FROM unnest($1::uuid[], $2::text[]) AS location(space_id,folder_path) \
             WHERE location.space_id=folder_images.space_id AND location.folder_path=folder_images.folder_path) \
         ORDER BY folder_path,file_id",
    )
    .bind(&spaces)
    .bind(&paths)
    .fetch_all(tx.conn())
    .await?;
    let images = rows
        .into_iter()
        .map(
            |(
                file_id,
                version,
                space_id,
                folder_path,
                priority,
                size,
                role,
                content_etag,
                link_id,
            )| {
                FolderSnapshot {
                    file_id,
                    version,
                    space_id,
                    folder_path,
                    priority,
                    size,
                    role,
                    content_etag,
                    link_id,
                }
            },
        )
        .collect::<Vec<_>>();
    Ok(images)
}

fn artist_locations(albums: &[AlbumSnapshot]) -> BTreeSet<(Uuid, String)> {
    albums
        .iter()
        .flat_map(|album| album.tracks.iter())
        .map(|track| parent_location(track.space_id, &track.folder_path))
        .collect()
}

fn parent_location(space_id: Uuid, path: &str) -> (Uuid, String) {
    (space_id, parent_path(path).to_owned())
}

fn parent_path(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(parent, _)| parent)
}

/// The artists that have a picture now, and those a live track from no link credits.
async fn load_artists(
    ctx: &ModuleCtx,
    scope: &TxScope,
) -> Result<(Vec<Uuid>, BTreeSet<Uuid>), JobOutcome> {
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    let with_artwork = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM m_music.artists WHERE household_id=core.current_household() AND artwork_id IS NOT NULL ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    let household = sqlx::query_scalar::<_, Uuid>(
        "SELECT DISTINCT ta.artist_id FROM m_music.track_artists ta \
         JOIN m_music.tracks t ON t.household_id=ta.household_id AND t.id=ta.track_id \
         WHERE ta.household_id=core.current_household() AND t.link_id IS NULL AND t.trashed_at IS NULL",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok((with_artwork, household.into_iter().collect()))
}

enum SelectedImage {
    Embedded(StagedImage),
    Folder(StagedImage),
}

struct AlbumImageSelection {
    selected: Option<SelectedImage>,
    /// Absent when a song gives the picture.
    folders: Option<FolderCovers>,
}

impl AlbumImageSelection {
    fn incomplete(&self) -> bool {
        self.folders
            .as_ref()
            .is_some_and(|folders| !folders.unread.is_empty())
    }
}

/// The images in the folders of an album, best first.
#[derive(Default)]
struct FolderCovers {
    candidates: Vec<FolderSnapshot>,
    /// The first readable one of each folder; the first of all is the one of the household.
    best: Vec<StagedImage>,
    /// The images of folders that could not be read this time, which keep what they have.
    unread: Vec<Uuid>,
}

enum ArtistArtwork {
    Folder(Box<StagedImage>),
    Album(Uuid),
}

struct ArtistArtworkSnapshot {
    artist_id: Uuid,
    link_id: Option<Uuid>,
    locations: BTreeSet<(Uuid, String)>,
    folder_candidates: Vec<FolderSnapshot>,
    artwork: Option<ArtistArtwork>,
}

impl SelectedImage {
    fn into_staged(self) -> StagedImage {
        match self {
            Self::Embedded(image) | Self::Folder(image) => image,
        }
    }
}

async fn select_album_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    album: &AlbumSnapshot,
    cache: &mut ArtworkTemplateCache,
) -> Result<AlbumImageSelection, JobOutcome> {
    let mut selection = Some(image_selection_permit()?);
    let mut fallback: Option<PreparedEmbeddedImage> = None;
    for track in album.leading_tracks() {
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
            if !front && fallback.is_some() {
                continue;
            }
            let Some(image) =
                select_embedded_picture(ctx, scope, track, picture, front, &mut selection, cache)
                    .await?
            else {
                continue;
            };
            if front {
                drop(fallback.take());
                let image = stage_prepared_embedded(ctx, scope, image, cache).await?;
                cache.remember_selected(&image.template);
                return Ok(AlbumImageSelection {
                    selected: Some(SelectedImage::Embedded(image)),
                    folders: None,
                });
            }
            fallback = Some(image);
        }
    }
    if let Some(fallback) = fallback {
        let fallback = stage_prepared_embedded(ctx, scope, fallback, cache).await?;
        cache.remember_selected(&fallback.template);
        return Ok(AlbumImageSelection {
            selected: Some(SelectedImage::Embedded(fallback)),
            folders: None,
        });
    }
    let folders = select_folder_covers(ctx, scope, album, &mut selection, cache).await?;
    Ok(AlbumImageSelection {
        selected: folders.best.first().cloned().map(SelectedImage::Folder),
        folders: Some(folders),
    })
}

async fn select_folder_covers(
    ctx: &ModuleCtx,
    scope: &TxScope,
    album: &AlbumSnapshot,
    selection: &mut Option<tokio::sync::OwnedSemaphorePermit>,
    cache: &mut ArtworkTemplateCache,
) -> Result<FolderCovers, JobOutcome> {
    let candidates = load_album_images(ctx, scope, album).await?;
    let (mut best, mut unread) = (Vec::new(), Vec::new());
    let mut done = BTreeSet::new();
    for image in &candidates {
        let folder = (image.space_id, image.folder_path.as_str());
        if done.contains(&folder) {
            continue;
        }
        let read = async {
            match read_folder_image(ctx, scope, image, selection).await? {
                Some(read) => stage_image(ctx, scope, read, cache).await.map(Some),
                None => Ok(None),
            }
        };
        match read.await {
            Ok(Some(staged)) => {
                cache.remember_selected(&staged.template);
                best.push(staged);
            }
            Ok(None) => continue,
            // Without the picture of the household, the album stays as it is.
            Err(outcome) if best.is_empty() => return Err(outcome),
            Err(_) => unread.extend(
                candidates
                    .iter()
                    .filter(|other| (other.space_id, other.folder_path.as_str()) == folder)
                    .map(|other| other.file_id),
            ),
        }
        done.insert(folder);
    }
    drop(done);
    Ok(FolderCovers {
        candidates,
        best,
        unread,
    })
}

async fn select_embedded_picture(
    ctx: &ModuleCtx,
    scope: &TxScope,
    track: &TrackSnapshot,
    picture: crate::tags::EmbeddedPicture,
    front_cover: bool,
    selection: &mut Option<tokio::sync::OwnedSemaphorePermit>,
    cache: &mut ArtworkTemplateCache,
) -> Result<Option<PreparedEmbeddedImage>, JobOutcome> {
    if picture.data.len() > MAX_IMAGE_SOURCE_BYTES {
        return Ok(None);
    }
    let source = Candidate::Embedded {
        file_id: track.file_id,
        disc: track.disc,
        track: track.track,
        front_cover,
    };
    let content_hash = blake3::hash(&picture.data).to_hex().to_string();
    if let Some(template) = cache.get(&content_hash) {
        return Ok(Some(PreparedEmbeddedImage {
            source,
            version: track.version,
            space_id: track.space_id,
            bytes: picture.data,
            processed: None,
            template: Some(template),
        }));
    }
    let Some(selection_permit) = selection.take() else {
        return Err(retry("image-worker-unavailable"));
    };
    let (bytes, processed, selection_permit) =
        match decode_image(picture.data, selection_permit).await {
            Ok(decoded) => decoded,
            Err(DecodeError::Image {
                bytes,
                error,
                selection: permit,
            }) => {
                *selection = Some(permit);
                record_unreadable(
                    ctx,
                    scope,
                    UnreadableImage {
                        source,
                        version: track.version,
                        space_id: track.space_id,
                        bytes: &bytes,
                        mime: picture
                            .mime
                            .as_deref()
                            .unwrap_or("application/octet-stream"),
                        error,
                    },
                )
                .await?;
                return Ok(None);
            }
            Err(DecodeError::Transient) => return Err(retry("image-worker-unavailable")),
        };
    *selection = Some(selection_permit);
    Ok(Some(PreparedEmbeddedImage {
        source,
        version: track.version,
        space_id: track.space_id,
        bytes,
        processed: Some(processed),
        template: None,
    }))
}

async fn stage_prepared_embedded(
    ctx: &ModuleCtx,
    scope: &TxScope,
    image: PreparedEmbeddedImage,
    cache: &mut ArtworkTemplateCache,
) -> Result<StagedImage, JobOutcome> {
    let PreparedEmbeddedImage {
        source,
        version,
        space_id,
        bytes,
        processed,
        template,
    } = image;
    if let Some(template) = template {
        return stage_cached_image(ctx, scope, source, version, space_id, bytes, template).await;
    }
    let Some(processed) = processed else {
        return Err(permanent("prepared-image-invalid"));
    };
    stage_image(
        ctx,
        scope,
        StoredImage {
            source,
            version,
            space_id,
            bytes,
            processed,
        },
        cache,
    )
    .await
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
    let images = fetch_album_images(tx.conn(), album)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(images)
}

async fn fetch_album_images(
    conn: &mut sqlx::PgConnection,
    album: &AlbumSnapshot,
) -> Result<Vec<FolderSnapshot>, sqlx::Error> {
    let leading = album.leading_link();
    let locations = album
        .leading_tracks()
        .map(|track| (track.space_id, track.folder_path.clone()))
        .collect::<BTreeSet<_>>();
    let (spaces, paths): (Vec<_>, Vec<_>) = locations.into_iter().unzip();
    sqlx::query_as::<_, (Uuid, i64, Uuid, String, i16, i64, String, Option<String>, Option<Uuid>)>(
        "SELECT file_id,file_version,space_id,folder_path,priority,size,role,content_etag,link_id FROM m_music.folder_images \
         WHERE household_id=core.current_household() AND trashed_at IS NULL AND role='album' \
           AND EXISTS (SELECT 1 FROM unnest($1::uuid[], $2::text[]) AS location(space_id,folder_path) \
             WHERE location.space_id=folder_images.space_id AND location.folder_path=folder_images.folder_path) \
         ORDER BY priority,file_id",
    )
    .bind(&spaces)
    .bind(&paths)
    .fetch_all(conn)
    .await
    .map(|rows| {
        rows.into_iter()
            .map(|(file_id, version, space_id, folder_path, priority, size, role, content_etag, link_id)| {
                FolderSnapshot {
                    file_id,
                    version,
                    space_id,
                    folder_path,
                    priority,
                    size,
                    role,
                    content_etag,
                    link_id,
                }
            })
            .filter(|image| crate::origin::image_counts(image.link_id, leading))
            .collect()
    })
}

async fn read_folder_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    folder: &FolderSnapshot,
    selection: &mut Option<tokio::sync::OwnedSemaphorePermit>,
) -> Result<Option<StoredImage>, JobOutcome> {
    if u64::try_from(folder.size).unwrap_or(u64::MAX) > MAX_IMAGE_BYTES {
        return Ok(None);
    }
    let id = GlobalId::from_parts("files", "file", folder.file_id)
        .map_err(|_| permanent("invalid-file-id"))?;
    if folder.size == 0 {
        return Ok(None);
    }
    if let Some(expected_etag) = &folder.content_etag {
        let probe = crate::content::read(
            ctx,
            scope,
            &id,
            ByteRange::Bounded { first: 0, last: 0 },
        )
        .await
        .map_err(|problem| {
            tracing::warn!(?problem, file_id = %folder.file_id, "Music artwork source read failed");
            retry("source-unavailable")
        })?;
        if expected_etag != &probe.meta.etag {
            return Err(retry("source-version-changed"));
        }
        if probe.meta.size > MAX_IMAGE_BYTES {
            return Ok(None);
        }
    }
    let read = crate::content::read(ctx, scope, &id, ByteRange::Full)
        .await
        .map_err(|problem| {
            tracing::warn!(?problem, file_id = %folder.file_id, "Music artwork source read failed");
            retry("source-unavailable")
        })?;
    if folder
        .content_etag
        .as_ref()
        .is_some_and(|expected| expected != &read.meta.etag)
    {
        return Err(retry("source-version-changed"));
    }
    if read.meta.size > MAX_IMAGE_BYTES {
        return Ok(None);
    }
    let bytes = read_bounded(read.body, MAX_IMAGE_BYTES)
        .await
        .map_err(|_| retry("source-read-failed"))?;
    let Some(selection_permit) = selection.take() else {
        return Err(retry("image-worker-unavailable"));
    };
    let (bytes, processed, selection_permit) = match decode_image(bytes, selection_permit).await {
        Ok(decoded) => decoded,
        Err(DecodeError::Image {
            bytes,
            error,
            selection: permit,
        }) => {
            *selection = Some(permit);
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
        Err(DecodeError::Transient) => return Err(retry("image-worker-unavailable")),
    };
    *selection = Some(selection_permit);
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

fn image_selection_permit() -> Result<tokio::sync::OwnedSemaphorePermit, JobOutcome> {
    IMAGE_SELECTION
        .clone()
        .try_acquire_owned()
        .map_err(|_| retry("image-worker-unavailable"))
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
    albums: &BTreeMap<Uuid, Vec<ArtistAlbum>>,
    folder_images: &[FolderSnapshot],
    ctx: &ModuleCtx,
    scope: &TxScope,
    cache: &mut ArtworkTemplateCache,
) -> Result<(Vec<ArtistArtworkSnapshot>, BTreeSet<Uuid>, bool), JobOutcome> {
    let mut results = Vec::with_capacity(albums.len());
    let mut failed = BTreeSet::new();
    let mut retry_pending = false;
    for (artist_id, albums) in albums {
        let link_id = crate::origin::leading(albums.iter().map(|album| album.link_id));
        let locations = albums
            .iter()
            .flat_map(|album| album.track_locations.iter())
            .map(|(space, path)| parent_location(*space, path))
            .collect::<BTreeSet<_>>();
        let folder_candidates = folder_images
            .iter()
            .filter(|folder| {
                folder.role == "artist"
                    && crate::origin::image_counts(folder.link_id, link_id)
                    && locations.contains(&(folder.space_id, folder.folder_path.clone()))
            })
            .cloned()
            .collect::<Vec<_>>();
        let album_paths = albums
            .iter()
            .flat_map(|album| album.track_locations.iter().map(|(_, path)| path.as_str()))
            .collect::<Vec<_>>();
        let Ok(selected_folder) =
            select_artist_folder(&folder_candidates, &album_paths, ctx, scope, cache).await
        else {
            failed.insert(*artist_id);
            retry_pending = true;
            continue;
        };
        if let Some(image) = selected_folder {
            cache.remember_selected(&image.template);
            results.push(ArtistArtworkSnapshot {
                artist_id: *artist_id,
                link_id,
                locations,
                folder_candidates,
                artwork: Some(ArtistArtwork::Folder(Box::new(image))),
            });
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
        results.push(ArtistArtworkSnapshot {
            artist_id: *artist_id,
            link_id,
            locations,
            folder_candidates,
            artwork: latest
                .first()
                .filter(|album| album.has_artwork)
                .map(|album| ArtistArtwork::Album(album.album_id)),
        });
    }
    Ok((results, failed, retry_pending))
}

async fn select_artist_folder(
    folder_candidates: &[FolderSnapshot],
    album_paths: &[&str],
    ctx: &ModuleCtx,
    scope: &TxScope,
    cache: &mut ArtworkTemplateCache,
) -> Result<Option<StagedImage>, JobOutcome> {
    let candidates = folder_candidates
        .iter()
        .map(|folder| Candidate::Folder {
            file_id: folder.file_id,
            folder_path: folder.folder_path.clone(),
            name: "artist.jpg".to_owned(),
        })
        .collect::<Vec<_>>();
    let mut remaining = candidates;
    while let Some(candidate) = select_artist_image(&remaining, album_paths).cloned() {
        remaining.retain(|remaining| remaining != &candidate);
        let Candidate::Folder { file_id, .. } = candidate else {
            continue;
        };
        if let Some(folder) = folder_candidates
            .iter()
            .find(|folder| folder.file_id == file_id)
        {
            let permit = image_selection_permit()?;
            let mut selection = Some(permit);
            if let Some(image) = read_folder_image(ctx, scope, folder, &mut selection).await? {
                return stage_image(ctx, scope, image, cache).await.map(Some);
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
fn album_folder_matches(folder: &FolderSnapshot, tracks: &[TrackSnapshot]) -> bool {
    tracks
        .iter()
        .any(|track| track.space_id == folder.space_id && track.folder_path == folder.folder_path)
}

#[cfg(test)]
fn artist_folder_matches(folder: &FolderSnapshot, albums: &[ArtistAlbum]) -> bool {
    albums.iter().any(|album| {
        album.track_locations.iter().any(|(space, album_path)| {
            *space == folder.space_id
                && parent_location(*space, album_path)
                    == (folder.space_id, folder.folder_path.clone())
        })
    })
}

type AlbumArtworkSnapshot = (AlbumSnapshot, Option<StagedImage>, Option<FolderCovers>);

/// The best image of each folder of `albums`, with its album.
fn folder_covers(albums: &[AlbumArtworkSnapshot]) -> impl Iterator<Item = (Uuid, &StagedImage)> {
    albums.iter().flat_map(|(album, _, folders)| {
        let best = folders.iter().flat_map(|folders| &folders.best);
        best.map(|image| (album.id, image))
    })
}

fn selected_images_by_hash<'a>(
    albums: &'a [AlbumArtworkSnapshot],
    artists: &'a [ArtistArtworkSnapshot],
) -> HashMap<&'a str, &'a StagedImage> {
    let mut images = HashMap::new();
    for (_, selected, _) in albums {
        if let Some(image) = selected.as_ref() {
            prefer_selected_image(&mut images, image);
        }
    }
    for artist in artists {
        if let Some(ArtistArtwork::Folder(image)) = artist.artwork.as_ref() {
            prefer_selected_image(&mut images, image);
        }
    }
    for (_, image) in folder_covers(albums) {
        prefer_selected_image(&mut images, image);
    }
    images
}

fn prefer_selected_image<'a>(
    images: &mut HashMap<&'a str, &'a StagedImage>,
    image: &'a StagedImage,
) {
    let hash = image.template.content_hash.as_str();
    images
        .entry(hash)
        .and_modify(|previous| {
            if is_embedded(&image.source) && !is_embedded(&previous.source) {
                *previous = image;
            }
        })
        .or_insert(image);
}

fn is_embedded(source: &Candidate) -> bool {
    matches!(source, Candidate::Embedded { .. })
}

async fn retained_original_artwork(
    tx: &mut HouseholdTx,
    content_hash: &str,
    refreshed_albums: &[Uuid],
    refreshed_artists: &[Uuid],
) -> Result<Option<Uuid>, JobOutcome> {
    let artwork = sqlx::query_as::<_, (Uuid, Option<String>)>(
        "SELECT id,original_blob FROM m_music.artwork \
         WHERE household_id=core.current_household() AND content_hash=$1",
    )
    .bind(content_hash)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    let Some((artwork_id, Some(_))) = artwork else {
        return Ok(None);
    };
    let has_untouched_consumer = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS ( \
           SELECT 1 FROM m_music.albums WHERE household_id=core.current_household() \
             AND artwork_id=$1 AND id <> ALL($2::uuid[]) \
           UNION ALL \
           SELECT 1 FROM m_music.album_covers WHERE household_id=core.current_household() \
             AND artwork_id=$1 AND album_id <> ALL($2::uuid[]) \
           UNION ALL \
           SELECT 1 FROM m_music.artists WHERE household_id=core.current_household() \
             AND artwork_id=$1 AND id <> ALL($3::uuid[]) \
           UNION ALL \
           SELECT 1 FROM m_music.tracks WHERE household_id=core.current_household() \
             AND artwork_id=$1 \
         )",
    )
    .bind(artwork_id)
    .bind(refreshed_albums)
    .bind(refreshed_artists)
    .fetch_one(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    Ok(has_untouched_consumer.then_some(artwork_id))
}

#[cfg(test)]
async fn persist_artwork(
    ctx: &ModuleCtx,
    scope: &TxScope,
    albums: Vec<AlbumArtworkSnapshot>,
    artists: Vec<ArtistArtworkSnapshot>,
) -> JobOutcome {
    match prepare_artwork(ctx, scope, albums, artists).await {
        Ok(tx) => commit_artwork(tx, &[]).await,
        Err(outcome) => outcome,
    }
}

async fn prepare_artwork(
    ctx: &ModuleCtx,
    scope: &TxScope,
    albums: Vec<AlbumArtworkSnapshot>,
    artists: Vec<ArtistArtworkSnapshot>,
) -> Result<HouseholdTx, JobOutcome> {
    let Ok(mut tx) = ctx.begin(scope).await else {
        return Err(retry("database-unavailable"));
    };
    validate_album_snapshots(&mut tx, &albums).await?;
    validate_artist_snapshots(&mut tx, &artists).await?;
    let chosen = albums
        .iter()
        .filter_map(|(_, selected, _)| selected.as_ref());
    for image in chosen.chain(folder_covers(&albums).map(|(_, image)| image)) {
        if !source_is_current(&mut tx, &image.source, image.version, image.space_id).await {
            return Err(retry("library-changed"));
        }
    }
    for artist in &artists {
        if let Some(ArtistArtwork::Folder(image)) = artist.artwork.as_ref()
            && !source_is_current(&mut tx, &image.source, image.version, image.space_id).await
        {
            return Err(retry("library-changed"));
        }
    }
    let mut artwork_by_hash = HashMap::new();
    let refreshed_albums = albums
        .iter()
        .map(|(album, _, _)| album.id)
        .collect::<Vec<_>>();
    let refreshed_artists = artists
        .iter()
        .map(|artist| artist.artist_id)
        .collect::<Vec<_>>();
    for (hash, image) in selected_images_by_hash(&albums, &artists) {
        if let Some(id) =
            retained_original_artwork(&mut tx, hash, &refreshed_albums, &refreshed_artists).await?
        {
            artwork_by_hash.insert(hash, id);
            continue;
        }
        match store_image(ctx, scope, &mut tx, image).await {
            Ok(id) => {
                artwork_by_hash.insert(hash, id);
            }
            Err(outcome) => return Err(outcome),
        }
    }
    let mut album_artwork = HashMap::<Uuid, Option<Uuid>>::new();
    for (album, selected, folders) in &albums {
        let artwork_id = selected.as_ref().and_then(|image| {
            artwork_by_hash
                .get(image.template.content_hash.as_str())
                .copied()
        });
        album_artwork.insert(album.id, artwork_id);
        if sqlx::query(
            "UPDATE m_music.albums SET artwork_id=$1,cover_source=$3 \
             WHERE household_id=core.current_household() AND id=$2",
        )
        .bind(artwork_id)
        .bind(album.id)
        .bind(if folders.is_some() {
            "folder"
        } else {
            "embedded"
        })
        .execute(tx.conn())
        .await
        .is_err()
        {
            return Err(retry("database-unavailable"));
        }
    }
    store_folder_covers(&mut tx, &albums, &refreshed_albums, &artwork_by_hash).await?;
    for artist in &artists {
        let artist_id = artist.artist_id;
        let artwork_id = if let Some(image) = artist.artwork.as_ref() {
            match image {
                ArtistArtwork::Folder(image) => artwork_by_hash
                    .get(image.template.content_hash.as_str())
                    .copied(),
                ArtistArtwork::Album(album_id) => album_artwork.get(album_id).copied().flatten(),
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
            return Err(retry("database-unavailable"));
        }
    }
    cleanup_unused_artwork(ctx, &mut tx).await?;
    Ok(tx)
}

async fn store_folder_covers(
    tx: &mut HouseholdTx,
    albums: &[AlbumArtworkSnapshot],
    refreshed: &[Uuid],
    artwork_by_hash: &HashMap<&str, Uuid>,
) -> Result<(), JobOutcome> {
    let covers = folder_covers(albums)
        .filter_map(|(album, image)| {
            let artwork = artwork_by_hash.get(image.template.content_hash.as_str())?;
            Some((album, candidate_file_id(&image.source), *artwork))
        })
        .collect::<Vec<_>>();
    let unread = albums
        .iter()
        .filter_map(|(_, _, folders)| folders.as_ref())
        .flat_map(|folders| folders.unread.iter().copied())
        .collect::<Vec<_>>();
    crate::covers::replace(tx, refreshed, &covers, &unread)
        .await
        .map_err(|_| retry("database-unavailable"))
}

async fn commit_artwork(mut tx: HouseholdTx, skipped: &[Uuid]) -> JobOutcome {
    if crate::covers::keep(&mut tx, skipped).await.is_err() || tx.commit().await.is_err() {
        return retry("database-unavailable");
    }
    JobOutcome::Done
}

async fn validate_album_snapshots(
    tx: &mut HouseholdTx,
    albums: &[AlbumArtworkSnapshot],
) -> Result<(), JobOutcome> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(tx.household().uuid().to_string())
        .execute(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
    for (album, _, folders) in albums {
        if let Some(FolderCovers {
            candidates: expected,
            ..
        }) = folders
        {
            let current = fetch_album_images(tx.conn(), album)
                .await
                .map_err(|_| retry("database-unavailable"))?;
            if !same_folder_candidate_set(expected, &current) {
                return Err(retry("library-changed"));
            }
        }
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
             AND album_id=$1 AND trashed_at IS NULL",
        )
        .bind(album.id)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| retry("database-unavailable"))?;
        if live_count.and_then(|count| usize::try_from(count).ok()) != Some(album.tracks.len()) {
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

async fn validate_artist_snapshots(
    tx: &mut HouseholdTx,
    artists: &[ArtistArtworkSnapshot],
) -> Result<(), JobOutcome> {
    for artist in artists {
        let mut current = fetch_artist_images(tx, &artist.locations)
            .await
            .map_err(|_| retry("database-unavailable"))?;
        current.retain(|image| crate::origin::image_counts(image.link_id, artist.link_id));
        if !same_folder_candidate_set(&artist.folder_candidates, &current) {
            return Err(retry("library-changed"));
        }
    }
    Ok(())
}

fn same_folder_candidate_set(expected: &[FolderSnapshot], current: &[FolderSnapshot]) -> bool {
    expected == current
}

async fn cleanup_unused_artwork(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), JobOutcome> {
    let Ok(unused) = sqlx::query_scalar::<_, Uuid>(
        "SELECT a.id FROM m_music.artwork a WHERE a.household_id=core.current_household() \
         AND NOT EXISTS(SELECT 1 FROM m_music.albums al WHERE al.household_id=a.household_id AND al.artwork_id=a.id) \
         AND NOT EXISTS(SELECT 1 FROM m_music.album_covers c WHERE c.household_id=a.household_id AND c.artwork_id=a.id) \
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

async fn source_is_current(
    tx: &mut HouseholdTx,
    source: &Candidate,
    version: i64,
    space_id: Uuid,
) -> bool {
    let current = match source {
        Candidate::Embedded { file_id, .. } => {
            sqlx::query_scalar::<_, i64>(
            "SELECT file_version FROM m_music.tracks WHERE household_id=core.current_household() \
             AND file_id=$1 AND file_version=$2 AND trashed_at IS NULL FOR SHARE",
        )
        .bind(file_id)
        .bind(version)
        .fetch_optional(tx.conn())
        .await
        }
        Candidate::Folder {
            file_id,
            folder_path,
            ..
        } => {
            sqlx::query_scalar::<_, i64>(
            "SELECT file_version FROM m_music.folder_images WHERE household_id=core.current_household() \
             AND file_id=$1 AND file_version=$2 AND space_id=$3 AND folder_path=$4 AND trashed_at IS NULL FOR SHARE",
        )
        .bind(file_id)
        .bind(version)
        .bind(space_id)
        .bind(folder_path)
        .fetch_optional(tx.conn())
        .await
        }
    };
    matches!(current, Ok(Some(current_version)) if current_version == version)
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
    let mut tx = ctx
        .begin(scope)
        .await
        .map_err(|_| retry("database-unavailable"))?;
    if !source_is_current(&mut tx, &source, version, space_id).await {
        return Err(retry("library-changed"));
    }
    let hash = blake3::hash(bytes).to_hex().to_string();
    sqlx::query(
        "INSERT INTO m_music.artwork (household_id,id,content_hash,origin,origin_file_id,original_blob,mime,width,height,error_code) \
         VALUES (core.current_household(),$1,$2,$3,$4,NULL,$5,$6,$7,'artwork-unreadable') \
         ON CONFLICT (household_id,content_hash) DO NOTHING",
    )
    .bind(Uuid::now_v7())
    .bind(&hash)
    .bind(if matches!(&source, Candidate::Embedded { .. }) {
        "embedded"
    } else {
        "folder"
    })
    .bind(candidate_file_id(&source))
    .bind(mime)
    .bind(i32::try_from(width).unwrap_or(i32::MAX))
    .bind(i32::try_from(height).unwrap_or(i32::MAX))
    .execute(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    tx.commit()
        .await
        .map_err(|_| retry("database-unavailable"))?;
    Ok(())
}

async fn stage_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    image: StoredImage,
    cache: &mut ArtworkTemplateCache,
) -> Result<StagedImage, JobOutcome> {
    let StoredImage {
        source,
        version,
        space_id,
        bytes,
        processed,
    } = image;
    let content_hash = blake3::hash(&bytes).to_hex().to_string();
    if let Some(template) = cache.get(&content_hash) {
        return stage_cached_image(ctx, scope, source, version, space_id, bytes, template).await;
    }
    let embedded = matches!(&source, Candidate::Embedded { .. });
    let ProcessedImage {
        mime,
        width,
        height,
        variants,
    } = processed;
    let mut blobs = BTreeMap::new();
    let (original_blob, original) = if embedded {
        let hash = stage_blob(
            ctx,
            scope,
            bytes,
            mime,
            &format!("original.{}", extension(mime)),
            &mut blobs,
        )
        .await?;
        let original = blobs
            .remove(&hash)
            .ok_or_else(|| retry("blob-stage-failed"))?;
        (Some(hash), Some(Arc::new(original)))
    } else {
        drop(bytes);
        (None, None)
    };
    let mut sizes = serde_json::Map::new();
    for (size, bytes) in variants {
        let hash = stage_blob(
            ctx,
            scope,
            bytes,
            "image/jpeg",
            &format!("{size}.jpg"),
            &mut blobs,
        )
        .await?;
        sizes.insert(size.to_string(), serde_json::Value::String(hash));
    }
    let template = Arc::new(ArtworkTemplate {
        content_hash,
        mime,
        width,
        height,
        sizes: serde_json::Value::Object(sizes),
        blobs: blobs
            .into_iter()
            .map(|(hash, blob)| (hash, Arc::new(blob)))
            .collect(),
    });
    cache.insert(Arc::clone(&template));
    Ok(StagedImage {
        source,
        version,
        space_id,
        template,
        original_blob,
        original,
    })
}

async fn stage_cached_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    source: Candidate,
    version: i64,
    space_id: Uuid,
    bytes: Vec<u8>,
    template: Arc<ArtworkTemplate>,
) -> Result<StagedImage, JobOutcome> {
    let (original_blob, original) = if matches!(&source, Candidate::Embedded { .. }) {
        let mut blobs = BTreeMap::new();
        let name = format!("original.{}", extension(template.mime));
        let hash = stage_blob(ctx, scope, bytes, template.mime, &name, &mut blobs).await?;
        let blob = blobs
            .remove(&hash)
            .ok_or_else(|| retry("blob-stage-failed"))?;
        (Some(hash), Some(Arc::new(blob)))
    } else {
        (None, None)
    };
    Ok(StagedImage {
        source,
        version,
        space_id,
        template,
        original_blob,
        original,
    })
}

async fn stage_blob(
    ctx: &ModuleCtx,
    scope: &TxScope,
    bytes: Vec<u8>,
    media_type: &str,
    hint: &str,
    staged: &mut BTreeMap<String, StagedBlob>,
) -> Result<String, JobOutcome> {
    let expected_hash = blake3::hash(&bytes).to_hex().to_string();
    if staged.contains_key(&expected_hash) {
        return Ok(expected_hash);
    }
    let (meta, receipt) = put_blob(ctx, scope, bytes, media_type).await?;
    let hash = meta.hash.to_string();
    staged.insert(
        hash.clone(),
        StagedBlob {
            hash: meta.hash,
            receipt: Arc::new(receipt),
            hint: hint.to_owned(),
        },
    );
    Ok(hash)
}

async fn store_image(
    ctx: &ModuleCtx,
    scope: &TxScope,
    tx: &mut HouseholdTx,
    image: &StagedImage,
) -> Result<Uuid, JobOutcome> {
    let id = upsert_artwork(
        tx,
        ArtworkRow {
            content_hash: &image.template.content_hash,
            origin: if matches!(&image.source, Candidate::Embedded { .. }) {
                "embedded"
            } else {
                "folder"
            },
            file_id: candidate_file_id(&image.source),
            original_blob: image.original_blob.as_deref(),
            mime: image.template.mime,
            width: image.template.width,
            height: image.template.height,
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
    if let Some(staged) = &image.original {
        let hint = format!(
            "music/artwork/{id}/original.{}",
            extension(image.template.mime)
        );
        blobs
            .reference_scoped(
                tx,
                scope,
                &staged.hash,
                &owner,
                &staged.receipt,
                Some(&hint),
            )
            .await
            .map_err(|_| retry("blob-reference-failed"))?;
    }
    for staged in image.template.blobs.values() {
        let hint = format!("music/artwork/{id}/{}", staged.hint);
        blobs
            .reference_scoped(
                tx,
                scope,
                &staged.hash,
                &owner,
                &staged.receipt,
                Some(&hint),
            )
            .await
            .map_err(|_| retry("blob-reference-failed"))?;
    }
    sqlx::query(
        "UPDATE m_music.artwork SET sizes=$1,original_blob=$2,error_code=NULL \
         WHERE household_id=core.current_household() AND id=$3",
    )
    .bind(&image.template.sizes)
    .bind(&image.original_blob)
    .bind(id)
    .execute(tx.conn())
    .await
    .map_err(|_| retry("database-unavailable"))?;
    Ok(id)
}

async fn put_blob(
    ctx: &ModuleCtx,
    scope: &TxScope,
    bytes: Vec<u8>,
    media_type: &str,
) -> Result<(stube_sdk::blobs::BlobMeta, stube_sdk::blobs::PutReceipt), JobOutcome> {
    let body: ByteStream = Box::pin(futures_util::stream::once(async move {
        Ok::<_, std::io::Error>(Bytes::from(bytes))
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
           original_blob=EXCLUDED.original_blob, \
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

#[cfg(test)]
fn select_album_candidate(candidates: &[Candidate]) -> Option<&Candidate> {
    candidates
        .iter()
        .min_by_key(|candidate| candidate_key(candidate))
}

#[cfg(test)]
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
                && album_folders
                    .iter()
                    .any(|album_folder| parent_path(album_folder) == folder_path)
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

    if let Some((width, height)) = png_header_dimensions(bytes)
        && !dimensions_allowed(width, height)
    {
        return Err(ImageError::TooLarge { width, height });
    }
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
    let mut variant_bytes = 0_usize;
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
        variant_bytes = next_derived_bytes(variant_bytes, output.len())
            .ok_or(ImageError::TooLarge { width, height })?;
        variants.push((size, output));
    }
    Ok(ProcessedImage {
        mime,
        width,
        height,
        variants,
    })
}

fn png_header_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let signature = b"\x89PNG\r\n\x1a\n";
    if bytes.get(..8)? != signature || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some((
        u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?),
        u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?),
    ))
}

fn dimensions_allowed(width: u32, height: u32) -> bool {
    width > 0 && height > 0 && u64::from(width) * u64::from(height) <= MAX_IMAGE_PIXELS
}

fn next_derived_bytes(current: usize, next: usize) -> Option<usize> {
    current
        .checked_add(next)
        .filter(|total| *total <= MAX_DERIVED_IMAGE_BYTES)
}

async fn decode_image(
    bytes: Vec<u8>,
    selection: tokio::sync::OwnedSemaphorePermit,
) -> Result<(Vec<u8>, ProcessedImage, tokio::sync::OwnedSemaphorePermit), DecodeError> {
    let permit = IMAGE_WORKERS
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| DecodeError::Transient)?;
    let mut worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let result = process_image(&bytes);
        (bytes, result, selection)
    });
    match tokio::time::timeout(IMAGE_JOB_TIMEOUT, &mut worker).await {
        Ok(Ok((bytes, Ok(processed), selection))) => Ok((bytes, processed, selection)),
        Ok(Ok((bytes, Err(error), selection))) => Err(DecodeError::Image {
            bytes,
            error,
            selection,
        }),
        Ok(Err(_)) | Err(_) => Err(DecodeError::Transient),
    }
}

enum DecodeError {
    Image {
        bytes: Vec<u8>,
        error: ImageError,
        selection: tokio::sync::OwnedSemaphorePermit,
    },
    Transient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImageError {
    TooLarge { width: u32, height: u32 },
    Unsupported,
    Unreadable,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::music_test_common as common;
    use image::GenericImageView as _;
    use stube_sdk::blobs::{BlobError, BlobMeta, BlobRead};
    use stube_sdk::scope::HouseholdTx;
    use stube_sdk::{BlobHash, Blobs, BoxFuture, Grant, Principal};

    #[derive(Debug)]
    struct ArtworkSourceBlobs {
        hash: BlobHash,
        bytes: Bytes,
        served: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Blobs for ArtworkSourceBlobs {
        fn put<'a>(
            &'a self,
            _: &'a TxScope,
            _: ByteStream,
            _: Option<BlobHash>,
            _: Option<&'a str>,
        ) -> BoxFuture<'a, Result<(BlobMeta, stube_sdk::PutReceipt), BlobError>> {
            Box::pin(async { Err(BlobError::Backend("read-only artwork fixture".into())) })
        }

        fn read<'a>(
            &'a self,
            _: &'a TxScope,
            _: &'a GlobalId,
            hash: &'a BlobHash,
            range: ByteRange,
        ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
            let expected_hash = self.hash;
            let bytes = self.bytes.clone();
            let served = Arc::clone(&self.served);
            Box::pin(async move {
                if *hash != expected_hash {
                    return Err(BlobError::NotFound);
                }
                let size = u64::try_from(bytes.len())
                    .map_err(|_| BlobError::Backend("invalid fixture size".into()))?;
                let selected = range
                    .resolve(size)
                    .ok_or(BlobError::RangeNotSatisfiable { size })?;
                let start = usize::try_from(selected.start)
                    .map_err(|_| BlobError::Backend("invalid fixture range".into()))?;
                let end = usize::try_from(selected.end)
                    .map_err(|_| BlobError::Backend("invalid fixture range".into()))?;
                let chunk = bytes.slice(start..end);
                served.fetch_add(chunk.len(), std::sync::atomic::Ordering::SeqCst);
                let meta = BlobMeta::new(
                    expected_hash,
                    size,
                    [0; 32],
                    Some("image/png".to_owned()),
                    stube_sdk::time::OffsetDateTime::UNIX_EPOCH,
                );
                Ok(BlobRead::new(
                    meta,
                    selected,
                    Box::pin(futures_util::stream::iter([Ok(chunk)])),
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
            Box::pin(async { Err(BlobError::Backend("read-only artwork fixture".into())) })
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

    #[tokio::test]
    async fn image_selection_retries_immediately_when_gate_is_held() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let _permit = IMAGE_SELECTION.clone().acquire_owned().await.unwrap();

        assert!(matches!(
            image_selection_permit(),
            Err(JobOutcome::Retry { code, .. }) if code == error_code("image-worker-unavailable")
        ));
    }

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

    #[test]
    fn artwork_retained_payload_budget_is_44_mib() {
        assert_eq!(
            next_derived_bytes(MAX_DERIVED_IMAGE_BYTES - 1, 1),
            Some(MAX_DERIVED_IMAGE_BYTES)
        );
        assert_eq!(next_derived_bytes(MAX_DERIVED_IMAGE_BYTES, 1), None);
    }

    #[test]
    fn artwork_template_cache_reuses_repeated_covers() {
        let mut cache = ArtworkTemplateCache::default();
        let template = test_template("same-cover");
        cache.insert(Arc::clone(&template));

        let first = cache.get("same-cover").unwrap();
        let second = cache.get("same-cover").unwrap();

        assert!(Arc::ptr_eq(&first, &second));
        assert!(Arc::ptr_eq(&first, &template));
    }

    #[test]
    fn artwork_template_cache_evicts_discarded_distinct_covers() {
        let mut cache = ArtworkTemplateCache::default();
        let discarded = test_template("discarded-cover");
        let discarded_ref = Arc::downgrade(&discarded);
        cache.insert(discarded);

        for index in 0..MAX_CACHED_ARTWORK_TEMPLATES {
            cache.insert(test_template(&format!("distinct-{index}")));
        }

        assert_eq!(cache.entries.len(), MAX_CACHED_ARTWORK_TEMPLATES);
        assert!(discarded_ref.upgrade().is_none());
    }

    #[test]
    fn artwork_template_cache_reuses_selected_cover_after_distinct_evictions() {
        let mut cache = ArtworkTemplateCache::default();
        let selected = test_template("cover-a");
        cache.insert(Arc::clone(&selected));
        cache.remember_selected(&selected);

        let discarded = test_template("distinct-0");
        let discarded_ref = Arc::downgrade(&discarded);
        cache.insert(discarded);
        for index in 1..=MAX_CACHED_ARTWORK_TEMPLATES {
            cache.insert(test_template(&format!("distinct-{index}")));
        }

        assert_eq!(cache.entries.len(), MAX_CACHED_ARTWORK_TEMPLATES);
        assert!(discarded_ref.upgrade().is_none());
        let mut decoder_calls = 0;
        let repeated = if let Some(template) = cache.get("cover-a") {
            template
        } else {
            decoder_calls += 1;
            Arc::clone(&selected)
        };

        assert_eq!(decoder_calls, 0);
        assert!(Arc::ptr_eq(&selected, &repeated));
    }

    fn test_template(content_hash: &str) -> Arc<ArtworkTemplate> {
        Arc::new(ArtworkTemplate {
            content_hash: content_hash.to_owned(),
            mime: "image/jpeg",
            width: 1,
            height: 1,
            sizes: serde_json::Value::Null,
            blobs: BTreeMap::new(),
        })
    }

    #[test]
    fn artist_credits_share_album_track_locations() {
        let album = AlbumSnapshot {
            id: Uuid::from_u128(1),
            revision: 1,
            folder_path: "Music/Album".to_owned(),
            year: None,
            release_date: None,
            tracks: vec![TrackSnapshot {
                file_id: Uuid::from_u128(2),
                version: 1,
                revision: 1,
                space_id: Uuid::from_u128(3),
                folder_path: "Music/Album".to_owned(),
                disc: None,
                track: None,
                content_etag: None,
                link_id: None,
                waiting: false,
                mounted: false,
            }],
            artist_ids: vec![Uuid::from_u128(4), Uuid::from_u128(5)],
        };
        let mut artist_albums = BTreeMap::new();

        add_album_artists(&mut artist_albums, &album, true);

        let first = &artist_albums[&Uuid::from_u128(4)][0];
        let second = &artist_albums[&Uuid::from_u128(5)][0];
        assert!(Arc::ptr_eq(&first.track_locations, &second.track_locations));
        assert_eq!(first.album_id, second.album_id);
    }

    #[test]
    fn shared_hash_prefers_embedded_original_for_persistence() {
        let template = test_template("shared-content");
        let folder = StagedImage {
            source: Candidate::Folder {
                file_id: Uuid::from_u128(1),
                folder_path: "Music/Album".to_owned(),
                name: "cover.png".to_owned(),
            },
            version: 1,
            space_id: Uuid::from_u128(2),
            template: Arc::clone(&template),
            original_blob: None,
            original: None,
        };
        let embedded = StagedImage {
            source: Candidate::Embedded {
                file_id: Uuid::from_u128(3),
                disc: None,
                track: None,
                front_cover: true,
            },
            version: 1,
            space_id: Uuid::from_u128(2),
            template,
            original_blob: Some("embedded-original".to_owned()),
            original: None,
        };
        let albums = vec![
            (
                AlbumSnapshot {
                    id: Uuid::from_u128(4),
                    revision: 1,
                    folder_path: "Music/Album".to_owned(),
                    year: None,
                    release_date: None,
                    tracks: Vec::new(),
                    artist_ids: Vec::new(),
                },
                Some(folder),
                None,
            ),
            (
                AlbumSnapshot {
                    id: Uuid::from_u128(5),
                    revision: 1,
                    folder_path: "Music/Other".to_owned(),
                    year: None,
                    release_date: None,
                    tracks: Vec::new(),
                    artist_ids: Vec::new(),
                },
                Some(embedded),
                None,
            ),
        ];

        let selected = selected_images_by_hash(&albums, &[]);

        assert_eq!(selected.len(), 1);
        let selected = selected["shared-content"];
        assert!(is_embedded(&selected.source));
        assert_eq!(selected.original_blob.as_deref(), Some("embedded-original"));
    }

    #[tokio::test]
    async fn artwork_upsert_replaces_obsolete_original_reference() {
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
                original_blob: Some("obsolete-original"),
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
                origin: "folder",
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
        let provenance = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT origin, original_blob FROM m_music.artwork \
             WHERE household_id=core.current_household() AND content_hash=$1",
        )
        .bind(&hash)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(first, second);
        assert_eq!(count, 1);
        assert_eq!(provenance, ("folder".into(), None));
    }

    #[tokio::test]
    async fn partial_refresh_retains_shared_original_until_omitted_album_is_updated() {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artwork partial refresh").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        let mut tx = common::begin(db.db(), household).await;
        let hash = "abcdef0123456789".repeat(4);
        let artwork_id = upsert_artwork(
            &mut tx,
            ArtworkRow {
                content_hash: &hash,
                origin: "embedded",
                file_id: Uuid::from_u128(1),
                original_blob: Some("embedded-original"),
                mime: "image/jpeg",
                width: 1,
                height: 1,
                error_code: None,
            },
        )
        .await
        .unwrap();
        let omitted_album_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO m_music.albums \
               (household_id,id,album_key,title,sort_title,title_key,folder_path,artwork_id) \
             VALUES (core.current_household(),$1,'album','Album','Album','album','Music/Album',$2)",
        )
        .bind(omitted_album_id)
        .bind(artwork_id)
        .execute(tx.conn())
        .await
        .unwrap();

        let retained = retained_original_artwork(&mut tx, &hash, &[], &[])
            .await
            .unwrap();
        let updated_in_refresh =
            retained_original_artwork(&mut tx, &hash, &[omitted_album_id], &[])
                .await
                .unwrap();
        sqlx::query("UPDATE m_music.albums SET artwork_id=NULL WHERE household_id=core.current_household() AND id=$1")
            .bind(omitted_album_id)
            .execute(tx.conn())
            .await
            .unwrap();
        cleanup_unused_artwork(&world.music, &mut tx).await.unwrap();
        let remains = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM m_music.artwork WHERE household_id=core.current_household() AND id=$1)",
        )
        .bind(artwork_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(retained, Some(artwork_id));
        assert_eq!(updated_in_refresh, None);
        assert!(!remains);
    }

    #[tokio::test]
    async fn folder_artwork_reads_through_files_content_service() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let db = common::migrated().await;
        let household = common::household(db.db(), "Folder artwork source").await;
        let files = common::Files::default();
        let bytes = png(8, 4);
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let etag = format!("\"c7-{}\"", &hash[..16]);
        let file = files.versioned(household, &bytes, &etag);
        let world = common::world(db.db(), &files);
        let folder = FolderSnapshot {
            file_id: file.uuid(),
            version: 7,
            space_id: Uuid::from_u128(1),
            folder_path: "Music/Album".to_owned(),
            priority: 0,
            size: i64::try_from(bytes.len()).unwrap(),
            role: "album".to_owned(),
            content_etag: Some(etag),
            link_id: None,
        };
        let mut selection = Some(IMAGE_SELECTION.clone().acquire_owned().await.unwrap());

        let image = read_folder_image(
            &world.music,
            &TxScope::for_job(household, ARTWORK_JOB),
            &folder,
            &mut selection,
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(image.bytes, bytes);
        assert_eq!(image.version, 7);
        assert_eq!(files.served(), u64::try_from(bytes.len() + 1).unwrap());
    }

    #[tokio::test]
    async fn folder_artwork_reads_through_production_files_content_source() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let db = common::migrated().await;
        let household = common::household(db.db(), "Production Files artwork source").await;
        let bytes = png(8, 4);
        let raw_hash = *blake3::hash(&bytes).as_bytes();
        let blob_hash = BlobHash::from_bytes(raw_hash);
        let content_hash = blake3::Hash::from_bytes(raw_hash).to_hex().to_string();
        let etag = format!("\"c7-{}\"", &content_hash[..16]);
        let space_id = Uuid::now_v7();
        let root_id = Uuid::now_v7();
        let music_id = Uuid::now_v7();
        let album_id = Uuid::now_v7();
        let file_id = Uuid::now_v7();
        let mut tx = common::begin_files(db.db(), household).await;
        sqlx::query(
            "INSERT INTO m_files.spaces \
             (household_id,id,kind,account_id,name,name_key,root_id) \
             VALUES (core.current_household(),$1,'shared',NULL,'Artwork','artwork',$2)",
        )
        .bind(space_id)
        .bind(root_id)
        .execute(tx.conn())
        .await
        .unwrap();
        for (id, parent, name) in [
            (root_id, None, "root"),
            (music_id, Some(root_id), "Music"),
            (album_id, Some(music_id), "Album"),
        ] {
            sqlx::query(
                "INSERT INTO m_files.nodes \
                 (household_id,id,kind,space_id,parent_id,name,name_key,origin) \
                 VALUES (core.current_household(),$1,'folder',$2,$3,$4,$4,'managed')",
            )
            .bind(id)
            .bind(space_id)
            .bind(parent)
            .bind(name)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO m_files.nodes \
             (household_id,id,kind,space_id,parent_id,name,name_key,origin,blob_hash,size,media_type,version,content_version) \
             VALUES (core.current_household(),$1,'file',$2,$3,'cover.png','cover.png','managed',$4,$5,'image/png',3,7)",
        )
        .bind(file_id)
        .bind(space_id)
        .bind(album_id)
        .bind(blob_hash.as_bytes().as_slice())
        .bind(i64::try_from(bytes.len()).unwrap())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let served = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let blobs = Arc::new(ArtworkSourceBlobs {
            hash: blob_hash,
            bytes: Bytes::from(bytes.clone()),
            served: Arc::clone(&served),
        });
        let world = common::world_with_production_files(db.db(), blobs);
        let folder = FolderSnapshot {
            file_id,
            version: 3,
            space_id,
            folder_path: "Music/Album".to_owned(),
            priority: 0,
            size: i64::try_from(bytes.len()).unwrap(),
            role: "album".to_owned(),
            content_etag: Some(etag),
            link_id: None,
        };
        let mut selection = Some(IMAGE_SELECTION.clone().acquire_owned().await.unwrap());

        let image = read_folder_image(
            &world.music,
            &TxScope::for_job(household, ARTWORK_JOB),
            &folder,
            &mut selection,
        )
        .await
        .unwrap()
        .unwrap();

        assert_eq!(image.bytes, bytes);
        assert_eq!(image.version, 3);
        assert_eq!(
            served.load(std::sync::atomic::Ordering::SeqCst),
            bytes.len() + 1
        );
    }

    #[tokio::test]
    async fn folder_artwork_retries_when_content_etag_changes() {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Folder artwork version guard").await;
        let files = common::Files::default();
        let file = files.versioned(household, &png(8, 4), "\"c8-stale\"");
        let world = common::world(db.db(), &files);
        let folder = FolderSnapshot {
            file_id: file.uuid(),
            version: 7,
            space_id: Uuid::from_u128(1),
            folder_path: "Music/Album".to_owned(),
            priority: 0,
            size: 128,
            role: "album".to_owned(),
            content_etag: Some("\"c7-current\"".to_owned()),
            link_id: None,
        };
        let mut selection = None;

        let result = read_folder_image(
            &world.music,
            &TxScope::for_job(household, ARTWORK_JOB),
            &folder,
            &mut selection,
        )
        .await;

        assert!(matches!(result, Err(JobOutcome::Retry { .. })));
        assert_eq!(files.served(), 1);
    }

    #[tokio::test]
    async fn offline_album_keeps_its_art_while_healthy_album_refreshes() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artwork offline source").await;
        let files = common::Files::default();
        let offline_file = files.offline(household);
        let healthy_file = files.managed(household, &test_wav());
        let world = common::world(db.db(), &files);
        let offline_album = Uuid::now_v7();
        let healthy_album = Uuid::now_v7();
        let offline_art = Uuid::now_v7();
        let healthy_art = Uuid::now_v7();
        let mut tx = common::begin(db.db(), household).await;
        for (album_id, artwork_id, title) in [
            (offline_album, offline_art, "Offline"),
            (healthy_album, healthy_art, "Healthy"),
        ] {
            sqlx::query(
                "INSERT INTO m_music.albums (household_id,id,album_key,title,sort_title,title_key,folder_path,artwork_id) \
                 VALUES (core.current_household(),$1,$2,$3,$3,$2,$3,$4)",
            )
            .bind(album_id)
            .bind(title.to_ascii_lowercase())
            .bind(title)
            .bind(artwork_id)
            .execute(tx.conn())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO m_music.artwork (household_id,id,content_hash,origin,origin_file_id,mime,width,height) \
                 VALUES (core.current_household(),$1,$2,'folder',$3,'image/jpeg',1,1)",
            )
            .bind(artwork_id)
            .bind(format!("{}", Uuid::now_v7()).replace('-', ""))
            .bind(Uuid::now_v7())
            .execute(tx.conn())
            .await
            .unwrap();
        }
        for (album_id, file_id, title) in [
            (offline_album, offline_file.uuid(), "Offline"),
            (healthy_album, healthy_file.uuid(), "Healthy"),
        ] {
            sqlx::query(
                "INSERT INTO m_music.tracks (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key,album_id) \
                 VALUES (core.current_household(),$1,$2,1,$3,$4,48,'audio/wav','Album',$5,'indexed',$6,$6,$6,$7)",
            )
            .bind(Uuid::now_v7())
            .bind(file_id)
            .bind(Uuid::now_v7())
            .bind(Uuid::now_v7())
            .bind(format!("{title}.wav"))
            .bind(title)
            .bind(album_id)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();

        let outcome = run(
            &world.music,
            &TxScope::for_job(household, ARTWORK_JOB),
            ArtworkPayload::default(),
        )
        .await;

        assert!(matches!(outcome, JobOutcome::Retry { .. }));
        let mut tx = common::begin(db.db(), household).await;
        let pointers = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
            "SELECT id,artwork_id FROM m_music.albums WHERE household_id=core.current_household() ORDER BY id",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(
            pointers
                .iter()
                .find(|(id, _)| *id == offline_album)
                .map(|(_, art)| *art),
            Some(Some(offline_art))
        );
        assert_eq!(
            pointers
                .iter()
                .find(|(id, _)| *id == healthy_album)
                .map(|(_, art)| *art),
            Some(None)
        );
    }

    /// The disk of a mounted album is not asked, and nobody waits for it.
    #[tokio::test]
    async fn a_mounted_album_is_left_as_it_is() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artwork mounted source").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        let album = Uuid::now_v7();
        let mut tx = common::begin(db.db(), household).await;
        for sql in [
            "INSERT INTO m_music.albums (household_id,id,album_key,title,sort_title,title_key,folder_path) \
             VALUES (core.current_household(),$1,'a','A','A','a','Media') RETURNING $2::uuid",
            "INSERT INTO m_music.tracks (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path,file_name,state,title,sort_title,title_key,album_id,origin) \
             VALUES (core.current_household(),$1,$2,1,$1,$1,48,'audio/wav','Media','a.wav','indexed','a','a','a',$1,'external')",
        ] {
            sqlx::query(sql)
                .bind(album)
                .bind(files.offline(household).uuid())
                .execute(tx.conn())
                .await
                .unwrap();
        }
        tx.commit().await.unwrap();

        let scope = TxScope::for_job(household, ARTWORK_JOB);
        let outcome = run(&world.music, &scope, ArtworkPayload::default()).await;

        assert_eq!(outcome, JobOutcome::Done);
    }

    #[tokio::test]
    async fn new_artist_folder_candidate_invalidates_staged_album_fallback() {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Artist artwork candidate race").await;
        let world = common::world(db.db(), &common::Files::default());
        let artist_id = Uuid::now_v7();
        let previous_artwork_id = Uuid::now_v7();
        let album_id = Uuid::now_v7();
        let space_id = Uuid::now_v7();
        let album_path = "Music/Band/Album".to_owned();
        let scope = TxScope::for_job(household, ARTWORK_JOB);
        let mut tx = common::begin(db.db(), household).await;
        sqlx::query(
            "INSERT INTO m_music.artists (household_id,id,name,sort_name,name_key,artwork_id) \
             VALUES (core.current_household(),$1,'Band','Band','band',$2)",
        )
        .bind(artist_id)
        .bind(previous_artwork_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let artist_albums = BTreeMap::from([(
            artist_id,
            vec![ArtistAlbum {
                album_id,
                track_locations: Arc::new(vec![(space_id, album_path)]),
                year: Some(2024),
                release_date: None,
                has_artwork: true,
                link_id: None,
            }],
        )]);
        let mut cache = ArtworkTemplateCache::default();
        let (staged, failed, retry_pending) =
            select_artist_images(&artist_albums, &[], &world.music, &scope, &mut cache)
                .await
                .unwrap();
        assert!(failed.is_empty());
        assert!(!retry_pending);
        assert_eq!(staged.len(), 1);
        let no_folder_candidates: &[FolderSnapshot] = &[];
        assert_eq!(staged[0].folder_candidates.as_slice(), no_folder_candidates);
        assert!(matches!(
            &staged[0].artwork,
            Some(ArtistArtwork::Album(id)) if *id == album_id
        ));

        let mut tx = common::begin(db.db(), household).await;
        sqlx::query(
            "INSERT INTO m_music.folder_images \
             (household_id,file_id,file_version,space_id,folder_id,folder_path,role,priority,size) \
             VALUES (core.current_household(),$1,1,$2,$3,'Music/Band','artist',0,10)",
        )
        .bind(Uuid::now_v7())
        .bind(space_id)
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let outcome = persist_artwork(&world.music, &scope, Vec::new(), staged).await;
        assert!(matches!(
            outcome,
            JobOutcome::Retry { code, .. } if code.as_str() == "library-changed"
        ));

        let mut tx = common::begin(db.db(), household).await;
        let artwork_id = sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT artwork_id FROM m_music.artists WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(artist_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(artwork_id, Some(previous_artwork_id));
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
        let root_artist = Candidate::Folder {
            file_id: Uuid::from_u128(8),
            folder_path: String::new(),
            name: "artist.jpg".to_owned(),
        };
        assert_eq!(
            select_artist_image(std::slice::from_ref(&root_artist), &["Band"]),
            Some(&root_artist)
        );
        assert_eq!(
            parent_location(Uuid::from_u128(9), "Band"),
            (Uuid::from_u128(9), String::new())
        );
    }

    #[test]
    fn folder_matching_keeps_space_and_path_paired() {
        let album = FolderSnapshot {
            file_id: Uuid::from_u128(1),
            version: 1,
            space_id: Uuid::from_u128(10),
            folder_path: "Music/Band/Album".to_owned(),
            priority: 0,
            size: 10,
            role: "album".to_owned(),
            content_etag: None,
            link_id: None,
        };
        let tracks = [TrackSnapshot {
            file_id: Uuid::from_u128(2),
            version: 1,
            revision: 1,
            space_id: Uuid::from_u128(10),
            folder_path: "Music/Band/Album".to_owned(),
            disc: None,
            track: None,
            content_etag: None,
            link_id: None,
            waiting: false,
            mounted: false,
        }];
        let artist = ArtistAlbum {
            album_id: Uuid::from_u128(3),
            track_locations: Arc::new(vec![(Uuid::from_u128(10), "Music/Band/Album".to_owned())]),
            year: None,
            release_date: None,
            has_artwork: false,
            link_id: None,
        };
        assert!(album_folder_matches(&album, &tracks));
        assert!(artist_folder_matches(
            &FolderSnapshot {
                role: "artist".to_owned(),
                folder_path: "Music/Band".to_owned(),
                ..album.clone()
            },
            std::slice::from_ref(&artist)
        ));

        let cross_paired_album = FolderSnapshot {
            space_id: Uuid::from_u128(11),
            ..album.clone()
        };
        let cross_paired_artist = FolderSnapshot {
            role: "artist".to_owned(),
            space_id: Uuid::from_u128(11),
            folder_path: "Music/Band".to_owned(),
            ..album
        };
        assert!(!album_folder_matches(&cross_paired_album, &tracks));
        assert!(!artist_folder_matches(
            &cross_paired_artist,
            std::slice::from_ref(&artist)
        ));
    }

    #[test]
    fn new_folder_candidate_invalidates_a_staged_refresh() {
        let prior = FolderSnapshot {
            file_id: Uuid::from_u128(1),
            version: 1,
            space_id: Uuid::from_u128(2),
            folder_path: "Music/Album".to_owned(),
            priority: 1,
            size: 10,
            role: "album".to_owned(),
            content_etag: None,
            link_id: None,
        };
        let preferred = FolderSnapshot {
            file_id: Uuid::from_u128(3),
            priority: 0,
            ..prior.clone()
        };
        let current = [prior.clone(), preferred];

        assert!(!same_folder_candidate_set(
            std::slice::from_ref(&prior),
            &current
        ));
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
        assert!(process_image(&png(8, 4)).is_ok());
    }

    #[test]
    fn oversized_header_is_rejected_by_process_image() {
        assert_eq!(
            process_image(&png_header(8_001, 8_000)).err(),
            Some(ImageError::TooLarge {
                width: 8_001,
                height: 8_000,
            })
        );
        assert!(process_image(&png(8, 4)).is_ok());
    }

    #[test]
    fn metadata_is_stripped() {
        let bytes = jpeg_with_orientation(1);
        let processed = process_image(&bytes).unwrap();
        for (size, jpeg) in processed.variants {
            assert_eq!(metadata_segments(&jpeg), 0, "{size}");
        }
        assert_eq!(metadata_segments(&bytes), 1);
    }

    /// The APP1 to APP15 and comment segments of a JPEG: EXIF, XMP, IPTC and free text.
    fn metadata_segments(jpeg: &[u8]) -> usize {
        let (mut at, mut found) = (2, 0);
        while jpeg[at + 1] != 0xda {
            found += usize::from(matches!(jpeg[at + 1], 0xe1..=0xef | 0xfe));
            at += 2 + usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        }
        found
    }

    #[test]
    fn exif_orientation_is_applied() {
        let processed = process_image(&jpeg_with_orientation(6)).unwrap();
        assert_eq!((processed.width, processed.height), (1, 2));
    }

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let image = image::DynamicImage::new_rgb8(width, height);
        let mut cursor = Cursor::new(Vec::new());
        image
            .write_to(&mut cursor, image::ImageFormat::Png)
            .unwrap();
        cursor.into_inner()
    }

    fn test_wav() -> Vec<u8> {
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

    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend_from_slice(&width.to_be_bytes());
        header.extend_from_slice(&height.to_be_bytes());
        header.extend_from_slice(&[8, 2, 0, 0, 0]);
        let crc = header[12..].iter().fold(u32::MAX, |crc, byte| {
            let mut value = crc ^ u32::from(*byte);
            for _ in 0..8 {
                value = if value & 1 == 1 {
                    (value >> 1) ^ 0xedb8_8320
                } else {
                    value >> 1
                };
            }
            value
        }) ^ u32::MAX;
        header.extend_from_slice(&crc.to_be_bytes());
        header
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

    /// Where a file came from: from the household, or through one of two links.
    #[derive(Clone, Copy)]
    pub(crate) enum Origin {
        Home,
        Link(u128),
    }

    use Origin::{Home, Link};

    impl Origin {
        fn id(self) -> Option<Uuid> {
            match self {
                Home => None,
                Link(link) => Some(Uuid::from_u128(link)),
            }
        }
    }

    /// A library whose pictures all have another width, so the width names the picture.
    pub(crate) struct Library {
        pub(crate) db: stube_db::testing::TestDb,
        pub(crate) household: stube_sdk::HouseholdId,
        space: Uuid,
        pub(crate) files: common::Files,
        pub(crate) world: common::World,
    }

    impl Library {
        pub(crate) async fn new() -> Self {
            let db = common::migrated().await;
            let household = common::household(db.db(), "Artwork origins").await;
            let files = common::Files::default();
            let world = common::world(db.db(), &files);
            Self {
                db,
                household,
                space: Uuid::now_v7(),
                files,
                world,
            }
        }

        /// A track of `album` by `Band` in `folder`, with a front cover when `cover` has a width.
        pub(crate) async fn track(
            &self,
            folder: &str,
            album: (&str, &str),
            from: Origin,
            cover: Option<u32>,
        ) {
            let bytes = cover.map_or_else(test_wav, |width| flac_with_cover(&png(width, 1)));
            let file = self.files.managed(self.household, &bytes);
            let (title, year) = album;
            let tags = serde_json::json!({
                "album": title, "album_artists": ["Band"], "artists": ["Band"], "year": year,
            });
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query(
                "INSERT INTO m_music.tracks \
                 (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path, \
                  file_name,state,title,sort_title,title_key,tag_metadata,link_id) \
                 VALUES (core.current_household(),$1,$2,1,$3,$3,48,'audio/flac',$4, \
                         'song.flac','indexed','Song','Song','song',$5,$6)",
            )
            .bind(Uuid::now_v7())
            .bind(file.uuid())
            .bind(self.space)
            .bind(folder)
            .bind(tags)
            .bind(from.id())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        async fn set_state(&self, from: Origin, state: &str) {
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query(
                "UPDATE m_music.tracks SET state=$1 WHERE household_id=core.current_household() \
                   AND link_id IS NOT DISTINCT FROM $2",
            )
            .bind(state)
            .bind(from.id())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        pub(crate) async fn image(&self, folder: &str, name: &str, from: Origin, width: u32) {
            self.file(folder, name, from, &png(width, 1)).await;
        }

        pub(crate) async fn file(&self, folder: &str, name: &str, from: Origin, bytes: &[u8]) {
            let file = self.files.managed(self.household, bytes);
            let (role, priority) = classify_folder_image(name).unwrap();
            let mut tx = common::begin(self.db.db(), self.household).await;
            sqlx::query(
                "INSERT INTO m_music.folder_images \
                 (household_id,file_id,file_version,space_id,folder_id,folder_path,role,priority,size,link_id) \
                 VALUES (core.current_household(),$1,1,$2,$2,$3,$4,$5,$6,$7)",
            )
            .bind(file.uuid())
            .bind(self.space)
            .bind(folder)
            .bind(role)
            .bind(priority)
            .bind(i64::try_from(bytes.len()).unwrap())
            .bind(from.id())
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }

        /// The width of the picture each album shows by title, and of the one `Band` shows.
        async fn shown(&self) -> (BTreeMap<String, Option<i32>>, Option<i32>) {
            let scope = TxScope::for_job(self.household, ARTWORK_JOB);
            let payload = crate::assemble::AlbumRefreshPayload::default();
            let refreshed = crate::assemble::run(&self.world.music, &scope, payload).await;
            assert!(matches!(refreshed, JobOutcome::Done), "{refreshed:?}");
            let drawn = run(&self.world.music, &scope, ArtworkPayload::default()).await;
            assert!(matches!(drawn, JobOutcome::Done), "{drawn:?}");
            let mut tx = common::begin(self.db.db(), self.household).await;
            let albums = sqlx::query_as::<_, (String, Option<i32>)>(
                "SELECT a.title, w.width FROM m_music.albums a LEFT JOIN m_music.artwork w \
                   ON w.household_id=a.household_id AND w.id=a.artwork_id \
                 WHERE a.household_id=core.current_household()",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            let band = sqlx::query_scalar::<_, Option<i32>>(
                "SELECT w.width FROM m_music.artists a LEFT JOIN m_music.artwork w \
                   ON w.household_id=a.household_id AND w.id=a.artwork_id \
                 WHERE a.household_id=core.current_household() AND a.name='Band'",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            (albums.into_iter().collect(), band)
        }

        /// Runs the artwork job alone, while no other test decodes a picture.
        pub(crate) async fn redraw(&self) -> JobOutcome {
            let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
            let scope = TxScope::for_job(self.household, ARTWORK_JOB);
            run(&self.world.music, &scope, ArtworkPayload::default()).await
        }

        /// Makes the pictures while no other test decodes one; the width of the one of `Band`.
        pub(crate) async fn draw(&self) -> Option<i32> {
            let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
            self.shown().await.1
        }

        async fn cover(&self) -> Option<i32> {
            self.shown().await.0["Album"]
        }
    }

    fn flac_with_cover(png: &[u8]) -> Vec<u8> {
        fn length(bytes: &[u8]) -> [u8; 4] {
            u32::try_from(bytes.len()).unwrap().to_be_bytes()
        }
        let mime = b"image/png";
        let mut picture = 3_u32.to_be_bytes().to_vec();
        picture.extend(length(mime));
        picture.extend(mime);
        picture.extend([0; 20]);
        picture.extend(length(png));
        picture.extend(png);
        let mut stream_info = [0_u8; 34];
        stream_info[0..2].copy_from_slice(&4096_u16.to_be_bytes());
        stream_info[2..4].copy_from_slice(&4096_u16.to_be_bytes());
        let properties = (44_100_u64 << 44) | (1 << 41) | (15 << 36) | 0xac44;
        stream_info[10..18].copy_from_slice(&properties.to_be_bytes());
        let mut file = b"fLaC\x00\x00\x00\x22".to_vec();
        file.extend(stream_info);
        file.push(0x86);
        file.extend(&length(&picture)[1..]);
        file.extend(picture);
        file
    }

    const ALBUM: (&str, &str) = ("Album", "2001");

    #[tokio::test]
    async fn a_folder_cover_from_a_link_counts_only_for_tracks_of_that_link() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        for (tracks, image, expected) in [
            (vec![Home], Link(1), None),
            (vec![Link(1)], Link(1), Some(9)),
            (vec![Link(1)], Link(2), None),
            (vec![Link(1)], Home, Some(9)),
            (vec![Home], Home, Some(9)),
            (vec![Home, Link(1)], Link(1), None),
            (vec![Link(1), Home], Link(1), None),
        ] {
            let library = Library::new().await;
            for from in tracks {
                library.track("Band/Album", ALBUM, from, None).await;
            }
            library.image("Band/Album", "cover.png", image, 9).await;
            assert_eq!(library.cover().await, expected);
        }
    }

    #[tokio::test]
    async fn the_households_cover_stays_beside_a_better_named_one_from_a_link() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Band/Album", ALBUM, Home, None).await;
        library.image("Band/Album", "folder.png", Home, 8).await;
        library.image("Band/Album", "cover.png", Link(1), 9).await;
        assert_eq!(library.cover().await, Some(8));
    }

    #[tokio::test]
    async fn an_embedded_cover_from_a_link_counts_only_for_an_album_of_that_link() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        for (ours, expected) in [(Home, None), (Link(1), Some(9)), (Link(2), Some(9))] {
            let library = Library::new().await;
            library.track("Band/Album", ALBUM, ours, None).await;
            library.track("Sent", ALBUM, Link(1), Some(9)).await;
            library.image("Sent", "folder.png", Link(1), 7).await;
            assert_eq!(library.cover().await, expected);
        }

        let library = Library::new().await;
        library.track("Band/Album", ALBUM, Home, Some(8)).await;
        library.track("Sent", ALBUM, Link(1), Some(9)).await;
        assert_eq!(library.cover().await, Some(8));
    }

    /// The household's track has new content, which the index job has not read yet.
    #[tokio::test]
    async fn pictures_stay_while_a_track_waits_to_be_read_again() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        for embedded in [Some(8), None] {
            let library = Library::new().await;
            library.track("Band/Album", ALBUM, Home, embedded).await;
            library.image("Band/Album", "folder.png", Home, 8).await;
            library.track("Sent", ALBUM, Link(1), Some(9)).await;
            let before = library.shown().await;
            assert_eq!(before.1, Some(8));
            for state in ["pending", "indexed"] {
                library.set_state(Home, state).await;
                assert_eq!(library.shown().await, before, "{embedded:?} {state}");
            }
        }
    }

    #[tokio::test]
    async fn a_guests_track_that_waits_to_be_read_holds_no_picture_back() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Band/Album", ALBUM, Home, None).await;
        library.track("Sent", ALBUM, Link(1), Some(9)).await;
        assert_eq!(library.cover().await, None);
        library.set_state(Link(1), "pending").await;
        library.image("Band/Album", "folder.png", Home, 8).await;
        assert_eq!(library.cover().await, Some(8));
    }

    #[tokio::test]
    async fn an_artist_picture_from_a_link_counts_only_for_an_artist_of_that_link() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        for (tracks, image, expected) in [
            (Home, Link(1), None),
            (Link(1), Link(1), Some(9)),
            (Link(1), Link(2), None),
            (Link(1), Home, Some(9)),
        ] {
            let library = Library::new().await;
            library.track("Band/Album", ALBUM, tracks, None).await;
            library.image("Band", "artist.png", image, 9).await;
            assert_eq!(library.shown().await.1, expected);
        }
    }

    #[tokio::test]
    async fn a_newer_album_from_a_link_does_not_give_the_households_artist_its_picture() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Band/Album", ALBUM, Home, Some(8)).await;
        library
            .track("Sent/New", ("New", "2020"), Link(1), Some(9))
            .await;
        library.image("Sent", "artist.png", Link(1), 7).await;
        let (albums, band) = library.shown().await;
        assert_eq!(albums["Album"], Some(8));
        assert_eq!(albums["New"], Some(9), "the guest's own album");
        assert_eq!(band, Some(8));
    }

    /// An artist the household knows only from a guest appearance has no album of its own here.
    #[tokio::test]
    async fn an_album_from_a_link_gives_no_picture_to_an_artist_the_household_credits() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Mix", ("Mix", "2001"), Home, None).await;
        let mut tx = common::begin(library.db.db(), library.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET tag_metadata=jsonb_set(tag_metadata,'{album_artists}','[\"Host\"]') \
             WHERE household_id=core.current_household()",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        library
            .track("Sent/New", ("New", "2020"), Link(1), Some(9))
            .await;
        let (albums, band) = library.shown().await;
        assert_eq!(albums["New"], Some(9));
        assert_eq!(band, None);
    }

    /// The job has read the cover, and writes while the event that trashes it is not committed.
    #[tokio::test]
    async fn a_cover_that_goes_to_the_trash_while_it_is_read_is_not_written() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Back", ALBUM, Home, None).await;
        library.image("Back", "folder.png", Home, 8).await;
        library.track("Sent", ALBUM, Link(1), None).await;
        library.image("Sent", "cover.png", Link(1), 9).await;
        assert_eq!(library.cover().await, Some(8));

        let music = &library.world.music;
        let scope = TxScope::for_job(library.household, ARTWORK_JOB);
        let mut cache = ArtworkTemplateCache::default();
        let mut read = Vec::new();
        for album in load_albums(music, &scope).await.unwrap() {
            let chosen = select_album_image(music, &scope, &album, &mut cache)
                .await
                .unwrap();
            let staged = chosen.selected.map(SelectedImage::into_staged);
            read.push((album, staged, chosen.folders));
        }

        let mut event = common::begin(library.db.db(), library.household).await;
        lock_source_set(&mut event).await.unwrap();
        for trash in [
            "UPDATE m_music.tracks SET trashed_at=now(), file_version=2, revision=revision+1 \
             WHERE household_id=core.current_household() AND link_id IS NULL",
            "UPDATE m_music.folder_images SET trashed_at=now(), file_version=2 \
             WHERE household_id=core.current_household() AND link_id IS NULL",
        ] {
            sqlx::query(trash).execute(event.conn()).await.unwrap();
        }
        let commit_once_the_job_waits = async {
            tokio::time::timeout(Duration::from_secs(30), async {
                while !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS (SELECT 1 FROM pg_locks \
                     WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid)))",
                )
                .fetch_one(event.conn())
                .await
                .unwrap()
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("the job waits for the event");
            event.commit().await.unwrap();
        };
        let (written, ()) = tokio::join!(
            persist_artwork(music, &scope, read, Vec::new()),
            commit_once_the_job_waits
        );

        assert!(
            matches!(&written, JobOutcome::Retry { code, .. } if code.as_str() == "library-changed"),
            "{written:?}"
        );
        assert_eq!(library.cover().await, Some(9), "the next run");
    }

    #[tokio::test]
    async fn a_cover_from_a_link_does_not_restart_a_running_refresh() {
        let _test_lock = IMAGE_SELECTION_TEST_LOCK.lock().await;
        let library = Library::new().await;
        library.track("Band/Album", ALBUM, Home, None).await;
        library.image("Band/Album", "folder.png", Home, 8).await;
        library.image("Band", "artist.png", Link(1), 7).await;
        library.image("Band/Album", "cover.png", Link(1), 9).await;
        // `shown` asserts that the job is done and not `library-changed`.
        assert_eq!(library.shown().await.1, Some(8));
    }
}
