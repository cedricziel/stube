//! Album and artist identity assembled from indexed track metadata.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::authz::{MAX_BATCH, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::db::sqlx;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::{Contributions, ModuleCtx, TxScope};
use uuid::Uuid;

/// The household library refresh job.
pub const ALBUM_REFRESH_JOB: &str = "music.album-refresh";

/// The payload for a household library refresh.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlbumRefreshPayload {
    /// Only the folder paths changed, so no file is read again unless a cover is missing.
    #[serde(default)]
    pub places: bool,
}

impl JobPayload for AlbumRefreshPayload {
    const KIND: &'static str = ALBUM_REFRESH_JOB;
}

/// Registers the household album and artist assembly job.
pub fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(album_refresh_job)
            .queue("media")
            .lease(Duration::from_secs(300))
            .max_attempts(5),
    );
}

/// Enqueues one coalesced household refresh in the caller's transaction.
pub(crate) async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    enqueue_refresh(ctx, tx, AlbumRefreshPayload::default()).await
}

/// Enqueues one coalesced refresh after a change of folder paths only.
pub(crate) async fn enqueue_places(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    enqueue_refresh(ctx, tx, AlbumRefreshPayload { places: true }).await
}

async fn enqueue_refresh(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    payload: AlbumRefreshPayload,
) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed::<AlbumRefreshPayload>(&payload)
        .map_err(|_| error_code("payload-invalid"))?
        .dedup_key(if payload.places { "places" } else { "library" });
    ctx.jobs()
        .map_err(|_| error_code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map_err(|_| error_code("album-refresh-enqueue-failed"))?;
    Ok(())
}

/// Removes an old track's album and artist memberships before its row is deleted.
pub(crate) async fn remove_track_relations(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    track_id: Uuid,
) -> Result<(), ErrorCode> {
    let album = sqlx::query_scalar::<_, Option<Uuid>>(
        "SELECT album_id FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
    )
    .bind(track_id)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| error_code("database-unavailable"))?
    .flatten();
    let artists = sqlx::query_scalar::<_, Uuid>(
        "SELECT artist_id FROM m_music.track_artists WHERE household_id=core.current_household() \
         AND track_id=$1 AND role='artist'",
    )
    .bind(track_id)
    .fetch_all(tx.conn())
    .await
    .map_err(|_| error_code("database-unavailable"))?;
    let mut tuples = Vec::with_capacity(artists.len() + usize::from(album.is_some()));
    if let Some(album_id) = album {
        tuples.push(relation("music/album", album_id, track_id));
        let album_artists = sqlx::query_scalar::<_, Uuid>(
            "SELECT artist_id FROM m_music.album_artists WHERE household_id=core.current_household() AND album_id=$1",
        )
        .bind(album_id)
        .fetch_all(tx.conn())
        .await
        .map_err(|_| error_code("database-unavailable"))?;
        tuples.extend(
            album_artists
                .into_iter()
                .map(|artist| relation("music/artist", artist, track_id)),
        );
    }
    tuples.extend(
        artists
            .into_iter()
            .map(|artist| relation("music/artist", artist, track_id)),
    );
    if !tuples.is_empty() {
        ctx.authz()
            .map_err(|_| error_code("authorization-unavailable"))?
            .write_scoped(tx, scope, &[], &tuples)
            .await
            .map_err(|_| error_code("authorization-write-failed"))?;
    }
    Ok(())
}

async fn album_refresh_job(job: JobCtx, payload: AlbumRefreshPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: ErrorCode::new("not-ready").unwrap_or(ErrorCode::PANICKED),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: ErrorCode::new("not-household").unwrap_or(ErrorCode::PANICKED),
        };
    };
    run(ctx, &scope, payload).await
}

/// Rebuilds albums, artists, track credits and their authorization tuples.
pub async fn run(ctx: &ModuleCtx, scope: &TxScope, payload: AlbumRefreshPayload) -> JobOutcome {
    let Ok(config) = ctx.config::<crate::config::MusicConfig>() else {
        return permanent("invalid-config");
    };
    let Ok(mut tx) = ctx.begin(scope).await else {
        return retry("database-unavailable");
    };
    let Ok(regrouped) = refresh(ctx, &mut tx, scope, &config).await else {
        return retry("database-unavailable");
    };
    let covers = if payload.places && !regrouped {
        crate::artwork::missing(&mut tx).await
    } else {
        Ok(true)
    };
    let Ok(covers) = covers else {
        return retry("database-unavailable");
    };
    if covers && crate::artwork::enqueue(ctx, &mut tx).await.is_err() {
        return retry("artwork-enqueue-failed");
    }
    match tx.commit().await {
        Ok(()) => JobOutcome::Done,
        Err(_) => retry("database-unavailable"),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct TagMetadata {
    album: Option<String>,
    album_sort: Option<String>,
    album_artists: Vec<String>,
    album_artist_sorts: Vec<String>,
    artists: Vec<String>,
    artist_sorts: Vec<String>,
    artist_credit: Option<String>,
    composers: Vec<String>,
    compilation: serde_json::Value,
    mbid_artists: Vec<String>,
    mbid_release: Option<String>,
    mbid_release_group: Option<String>,
    mbid_album_artists: Vec<String>,
    release_types: Vec<String>,
    labels: Vec<String>,
    year: Option<String>,
    release_date: Option<String>,
    original_date: Option<String>,
}

#[derive(Clone, Debug)]
struct ArtistCredit {
    name: String,
    sort_name: String,
    name_key: String,
    mbid: Option<Uuid>,
    kind: &'static str,
}

#[derive(Clone)]
struct Track {
    id: Uuid,
    live: bool,
    link: Option<Uuid>,
    folder_path: String,
    album: String,
    album_sort: String,
    album_key: String,
    release_mbid: Option<Uuid>,
    release_group_mbid: Option<Uuid>,
    release_types: Vec<String>,
    labels: Vec<String>,
    year: Option<i16>,
    release_date: Option<String>,
    original_date: Option<String>,
    duration_ms: i32,
    genres: Vec<String>,
    artists: Vec<ArtistCredit>,
    album_artists: Vec<ArtistCredit>,
    composers: Vec<ArtistCredit>,
    compilation: bool,
}

struct AlbumPlan {
    key: String,
    title: String,
    sort_title: String,
    title_key: String,
    folder_path: String,
    release_mbid: Option<Uuid>,
    release_group_mbid: Option<Uuid>,
    year: Option<i16>,
    release_date: Option<String>,
    original_date: Option<String>,
    compilation: bool,
    release_types: Vec<String>,
    labels: Vec<String>,
    genres: Vec<String>,
    duration_ms: i64,
    track_count: i32,
    tracks: Vec<Track>,
    album_artists: Vec<ArtistCredit>,
    /// The origin whose tracks gave everything above but the counts.
    leading: Option<Uuid>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct TrackCredit {
    role: String,
    position: i16,
    artist_id: Uuid,
    credited_name: String,
}

struct PreviousTrack {
    album_id: Option<Uuid>,
    credits: Vec<TrackCredit>,
}

struct Artists {
    /// The artist of each credit, by its identity.
    ids: HashMap<String, Uuid>,
    names: HashMap<Uuid, String>,
    /// The artists each album had before this refresh, with their names then.
    previous: HashMap<Uuid, Vec<(Uuid, String)>>,
}

impl Artists {
    fn id(&self, artist: &ArtistCredit) -> Result<Uuid, ()> {
        self.ids.get(&artist_identity(artist)).copied().ok_or(())
    }
}

/// Answers whether a track that is shown is in another album than before.
async fn refresh(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    config: &crate::config::MusicConfig,
) -> Result<bool, ()> {
    let household = tx.household().uuid();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(household.to_string())
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
    let old_relations = existing_relations(tx).await?;
    let tracks = load_tracks(tx, config).await?;
    let previous_tracks = reset_track_assignments(tx).await?;
    let plans = album_plans(tracks, config);
    keep_moved_albums(tx, &plans, &previous_tracks).await?;
    let artists = ensure_artists(ctx, tx, &plans).await?;
    let mut new_relations = BTreeSet::new();
    let mut regrouped = false;
    for plan in plans {
        regrouped |= persist_album(
            ctx,
            tx,
            &plan,
            &previous_tracks,
            &artists,
            &mut new_relations,
        )
        .await?;
    }
    let removed_albums = sqlx::query_as::<_, (Uuid, i64)>(
        "DELETE FROM m_music.albums a WHERE a.household_id=core.current_household() \
         AND NOT EXISTS (SELECT 1 FROM m_music.tracks t WHERE t.household_id=a.household_id AND t.album_id=a.id) \
         RETURNING id, revision",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    for (album_id, revision) in removed_albums {
        crate::events::publish(
            ctx,
            tx,
            crate::events::ALBUM_DELETED,
            crate::events::subject("album", album_id).map_err(|_| ())?,
            crate::events::album_data(&[]),
            revision.saturating_add(1),
        )
        .await
        .map_err(|_| ())?;
        crate::search::remove(ctx, tx, "album", album_id, revision.saturating_add(1))
            .await
            .map_err(|_| ())?;
    }
    let removed_artists = sqlx::query_as::<_, (Uuid, i64)>(
        "DELETE FROM m_music.artists a WHERE a.household_id=core.current_household() \
         AND NOT EXISTS (SELECT 1 FROM m_music.track_artists ta WHERE ta.household_id=a.household_id AND ta.artist_id=a.id) \
         AND NOT EXISTS (SELECT 1 FROM m_music.album_artists aa WHERE aa.household_id=a.household_id AND aa.artist_id=a.id) \
         RETURNING id, revision",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    for (artist_id, revision) in removed_artists {
        crate::events::publish(
            ctx,
            tx,
            crate::events::ARTIST_DELETED,
            crate::events::subject("artist", artist_id).map_err(|_| ())?,
            crate::events::artist_data(),
            revision.saturating_add(1),
        )
        .await
        .map_err(|_| ())?;
        crate::search::remove(ctx, tx, "artist", artist_id, revision.saturating_add(1))
            .await
            .map_err(|_| ())?;
    }
    let removed: Vec<_> = old_relations.difference(&new_relations).cloned().collect();
    let added: Vec<_> = new_relations
        .difference(&old_relations)
        .cloned()
        .map(TupleWrite::permanent)
        .collect();
    let authz = ctx.authz().map_err(|_| ())?;
    for chunk in removed.chunks(MAX_BATCH) {
        authz
            .write_scoped(tx, scope, &[], chunk)
            .await
            .map_err(|_| ())?;
    }
    for chunk in added.chunks(MAX_BATCH) {
        authz
            .write_scoped(tx, scope, chunk, &[])
            .await
            .map_err(|_| ())?;
    }
    Ok(regrouped)
}

/// Every track that was read once. One with new content keeps its old tags, and with them its
/// place, until the index job has read it again.
async fn load_tracks(
    tx: &mut HouseholdTx,
    config: &crate::config::MusicConfig,
) -> Result<Vec<Track>, ()> {
    let rows = sqlx::query_as::<_, (Uuid, bool, Option<Uuid>, String, Option<i32>, Vec<String>, String)>(
        "SELECT id, trashed_at IS NULL, link_id, folder_path, duration_ms, genres, tag_metadata::text \
         FROM m_music.tracks WHERE household_id=core.current_household() \
           AND (state <> 'pending' OR tag_metadata <> '{}'::jsonb) ORDER BY id",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    Ok(rows
        .into_iter()
        .map(|(id, live, link, folder, duration, genres, metadata)| {
            let metadata = serde_json::from_str::<TagMetadata>(&metadata).unwrap_or_default();
            Track {
                link,
                ..track_from_metadata(
                    id,
                    live,
                    folder,
                    duration.unwrap_or_default(),
                    genres,
                    metadata,
                    config,
                )
            }
        })
        .collect())
}

fn track_from_metadata(
    id: Uuid,
    live: bool,
    folder_path: String,
    duration_ms: i32,
    genres: Vec<String>,
    metadata: TagMetadata,
    config: &crate::config::MusicConfig,
) -> Track {
    let artists = credits(
        metadata.artists,
        &metadata.artist_sorts,
        metadata.mbid_artists,
        metadata.artist_credit.as_deref(),
        "Unknown Artist",
        "unknown",
        config,
    );
    let album_artists = credits(
        metadata.album_artists,
        &metadata.album_artist_sorts,
        metadata.mbid_album_artists,
        None,
        "",
        "normal",
        config,
    );
    let composers = metadata
        .composers
        .into_iter()
        .map(|name| credit(name, None, "normal", config))
        .collect();
    let album = metadata
        .album
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            folder_path
                .rsplit('/')
                .next()
                .unwrap_or("Unknown Album")
                .to_owned()
        });
    let release_mbid = parse_uuid(metadata.mbid_release.as_deref());
    let release_group_mbid = parse_uuid(metadata.mbid_release_group.as_deref());
    let compilation = truthy(&metadata.compilation)
        || metadata
            .release_types
            .iter()
            .any(|value| crate::normalise::key(value).contains("compilation"))
        || album_artists
            .iter()
            .any(|artist| is_various(&artist.name, config));
    let album_artists = if compilation
        && (album_artists.is_empty()
            || album_artists
                .iter()
                .any(|artist| is_various(&artist.name, config)))
    {
        vec![credit(
            "Various Artists".to_owned(),
            None,
            "various",
            config,
        )]
    } else {
        album_artists
    };
    let album_key = album_key(
        release_mbid,
        &album_artists,
        compilation,
        &folder_path,
        &album,
    );
    let album_sort = metadata
        .album_sort
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| crate::normalise::sort_name(&album, &config.ignored_articles));
    Track {
        id,
        live,
        link: None,
        folder_path,
        album,
        album_sort,
        album_key,
        release_mbid,
        release_group_mbid,
        release_types: metadata.release_types,
        labels: metadata.labels,
        year: metadata.year.and_then(|year| year.parse().ok()),
        release_date: metadata.release_date,
        original_date: metadata.original_date,
        duration_ms,
        genres,
        artists,
        album_artists,
        composers,
        compilation,
    }
}

fn album_key(
    release_mbid: Option<Uuid>,
    album_artists: &[ArtistCredit],
    compilation: bool,
    folder_path: &str,
    album: &str,
) -> String {
    if let Some(mbid) = release_mbid {
        format!("mb:{mbid}")
    } else if !album_artists.is_empty() {
        format!(
            "tag:{}|{}",
            album_artists
                .iter()
                .map(artist_identity)
                .collect::<Vec<_>>()
                .join("|"),
            crate::normalise::key(album)
        )
    } else if compilation {
        format!("tag:various artists|{}", crate::normalise::key(album))
    } else {
        format!("dir:{folder_path}|{}", crate::normalise::key(album))
    }
}

fn credits(
    names: Vec<String>,
    sorts: &[String],
    mbids: Vec<String>,
    credit_name: Option<&str>,
    fallback: &str,
    kind: &'static str,
    config: &crate::config::MusicConfig,
) -> Vec<ArtistCredit> {
    let credit_name = credit_name.filter(|value| !value.trim().is_empty());
    if names.is_empty() && credit_name.is_none() && fallback.is_empty() {
        return Vec::new();
    }
    let kind = if names.is_empty() && credit_name.is_none() {
        kind
    } else {
        "normal"
    };
    let names = if names.is_empty() {
        credit_name.map_or_else(|| vec![fallback.to_owned()], |value| vec![value.to_owned()])
    } else {
        names
    };
    let ids = (mbids.len() == names.len()).then_some(mbids);
    names
        .into_iter()
        .enumerate()
        .map(|(position, name)| {
            let sort_name = sorts
                .get(position)
                .filter(|value| !value.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| crate::normalise::sort_name(&name, &config.ignored_articles));
            credit(
                name,
                ids.as_ref()
                    .and_then(|values| values.get(position))
                    .and_then(|value| parse_uuid(Some(value))),
                kind,
                config,
            )
            .with_sort(sort_name)
        })
        .collect()
}

impl ArtistCredit {
    fn with_sort(mut self, sort_name: String) -> Self {
        self.sort_name = sort_name;
        self
    }
}

fn credit(
    name: String,
    mbid: Option<Uuid>,
    kind: &'static str,
    _config: &crate::config::MusicConfig,
) -> ArtistCredit {
    ArtistCredit {
        name_key: crate::normalise::key(&name),
        sort_name: name.clone(),
        name,
        mbid,
        kind,
    }
}

fn parse_uuid(value: Option<&str>) -> Option<Uuid> {
    value.and_then(|value| Uuid::parse_str(value).ok())
}

fn truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Bool(value) => *value,
        serde_json::Value::String(value) => {
            matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes")
        }
        serde_json::Value::Number(value) => value.as_i64() == Some(1),
        _ => false,
    }
}

fn is_various(name: &str, config: &crate::config::MusicConfig) -> bool {
    let key = crate::normalise::key(name);
    config
        .various_artists_names
        .iter()
        .any(|candidate| crate::normalise::key(candidate) == key)
}

fn artist_identity(artist: &ArtistCredit) -> String {
    artist.mbid.map_or_else(
        || format!("name:{}", artist.name_key),
        |id| format!("mbid:{id}"),
    )
}

fn album_plans(tracks: Vec<Track>, config: &crate::config::MusicConfig) -> Vec<AlbumPlan> {
    let mut groups = BTreeMap::<String, Vec<Track>>::new();
    for track in tracks {
        groups
            .entry(track.album_key.clone())
            .or_default()
            .push(track);
    }
    groups
        .into_iter()
        .map(|(key, tracks)| album_plan(key, tracks, config))
        .collect()
}

fn album_plan(key: String, tracks: Vec<Track>, config: &crate::config::MusicConfig) -> AlbumPlan {
    // Trashed tracks decide only an album that has no live one.
    let some_live = tracks.iter().any(|track| track.live);
    let leading = crate::origin::leading(
        tracks
            .iter()
            .filter(|track| track.live || !some_live)
            .map(|track| track.link),
    );
    let deciding: Vec<_> = tracks
        .iter()
        .filter(|track| track.link == leading)
        .collect();
    let mut unique_artists = BTreeMap::<String, ArtistCredit>::new();
    let mut explicit_album_artists = BTreeMap::<String, ArtistCredit>::new();
    let mut genres = BTreeSet::new();
    let mut release_types = BTreeSet::new();
    let mut labels = BTreeSet::new();
    let mut compilation = false;
    for track in &deciding {
        for artist in &track.artists {
            unique_artists.insert(artist_identity(artist), artist.clone());
        }
        for artist in &track.album_artists {
            explicit_album_artists.insert(artist_identity(artist), artist.clone());
        }
        release_types.extend(track.release_types.iter().cloned());
        labels.extend(track.labels.iter().cloned());
        compilation |= track.compilation;
        if track.live {
            genres.extend(track.genres.iter().cloned());
        }
    }
    let mut duration_ms = 0_i64;
    let mut track_count = 0_i32;
    for track in tracks.iter().filter(|track| track.live) {
        track_count = track_count.saturating_add(1);
        duration_ms += i64::from(track.duration_ms);
    }
    compilation |= explicit_album_artists
        .values()
        .any(|artist| is_various(&artist.name, config));
    if explicit_album_artists.is_empty() && unique_artists.len() > 1 {
        compilation = true;
    }
    let album_artists = if compilation {
        vec![credit(
            "Various Artists".to_owned(),
            None,
            "various",
            config,
        )]
    } else if !explicit_album_artists.is_empty() {
        explicit_album_artists.into_values().collect()
    } else {
        unique_artists.into_values().collect()
    };
    let first = deciding[0];
    AlbumPlan {
        key,
        title: first.album.clone(),
        sort_title: first.album_sort.clone(),
        title_key: crate::normalise::key(&first.album),
        folder_path: deciding
            .iter()
            .map(|track| track.folder_path.as_str())
            .min()
            .unwrap_or(&first.folder_path)
            .to_owned(),
        release_mbid: first.release_mbid,
        release_group_mbid: first.release_group_mbid,
        year: deciding.iter().find_map(|track| track.year),
        release_date: deciding.iter().find_map(|track| track.release_date.clone()),
        original_date: deciding
            .iter()
            .find_map(|track| track.original_date.clone()),
        compilation,
        release_types: release_types.into_iter().collect(),
        labels: labels.into_iter().collect(),
        genres: genres.into_iter().collect(),
        duration_ms,
        track_count,
        leading,
        tracks,
        album_artists,
    }
}

/// Saves each track's assignments, then clears them so the refresh can rebuild relations.
async fn reset_track_assignments(tx: &mut HouseholdTx) -> Result<HashMap<Uuid, PreviousTrack>, ()> {
    let mut previous = sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
        "SELECT id, album_id FROM m_music.tracks WHERE household_id=core.current_household()",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?
    .into_iter()
    .map(|(id, album_id)| {
        (
            id,
            PreviousTrack {
                album_id,
                credits: Vec::new(),
            },
        )
    })
    .collect::<HashMap<_, _>>();
    let credits = sqlx::query_as::<_, (Uuid, String, i16, Uuid, String)>(
        "SELECT track_id, role, position, artist_id, credited_name FROM m_music.track_artists \
         WHERE household_id=core.current_household() ORDER BY track_id, role, position",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    for (track_id, role, position, artist_id, credited_name) in credits {
        if let Some(track) = previous.get_mut(&track_id) {
            track.credits.push(TrackCredit {
                role,
                position,
                artist_id,
                credited_name,
            });
        }
    }
    sqlx::query("DELETE FROM m_music.track_artists WHERE household_id=core.current_household()")
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
    sqlx::query(
        "UPDATE m_music.tracks SET album_id=NULL WHERE household_id=core.current_household()",
    )
    .execute(tx.conn())
    .await
    .map_err(|_| ())?;
    Ok(previous)
}

/// Gives an album that is known by its folder the key of its new folder, so that it keeps its
/// ID and its cover. An album with that key whose tracks are all in the trash gives way; the
/// refresh removes it once its tracks are in this one.
async fn keep_moved_albums(
    tx: &mut HouseholdTx,
    plans: &[AlbumPlan],
    previous_tracks: &HashMap<Uuid, PreviousTrack>,
) -> Result<(), ()> {
    let keys: Vec<&str> = plans.iter().map(|plan| plan.key.as_str()).collect();
    let previous = |plan: &AlbumPlan, live: bool| -> BTreeSet<Uuid> {
        plan.tracks
            .iter()
            .filter(|track| track.live || !live)
            .filter_map(|track| previous_tracks.get(&track.id)?.album_id)
            .collect()
    };
    let shown: Vec<Uuid> = plans.iter().flat_map(|plan| previous(plan, true)).collect();
    for plan in plans.iter().filter(|plan| plan.key.starts_with("dir:")) {
        let mut albums = previous(plan, true);
        if albums.is_empty() {
            albums = previous(plan, false);
        }
        let (Some(album), 1) = (albums.first(), albums.len()) else {
            continue;
        };
        let moved: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM m_music.albums \
             WHERE household_id=core.current_household() AND id=$1 \
               AND album_key LIKE 'dir:%' AND album_key <> ALL($2))",
        )
        .bind(album)
        .bind(&keys)
        .fetch_one(tx.conn())
        .await
        .map_err(|_| ())?;
        if !moved {
            continue;
        }
        sqlx::query(
            "UPDATE m_music.albums SET album_key='replaced:' || id \
             WHERE household_id=core.current_household() AND album_key=$1 AND id <> ALL($2)",
        )
        .bind(&plan.key)
        .bind(&shown)
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
        sqlx::query(
            "UPDATE m_music.albums a SET album_key=$1 \
             WHERE a.household_id=core.current_household() AND a.id=$2 \
               AND NOT EXISTS (SELECT 1 FROM m_music.albums b \
                 WHERE b.household_id=a.household_id AND b.album_key=$1)",
        )
        .bind(&plan.key)
        .bind(album)
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
    }
    Ok(())
}

async fn persist_album(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    plan: &AlbumPlan,
    previous_tracks: &HashMap<Uuid, PreviousTrack>,
    artists: &Artists,
    relations: &mut BTreeSet<TupleKey>,
) -> Result<bool, ()> {
    let old_album_id = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM m_music.albums WHERE household_id=core.current_household() AND album_key=$1",
    )
    .bind(&plan.key)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| ())?;
    let mut album_artist_ids = Vec::with_capacity(plan.album_artists.len());
    for artist in &plan.album_artists {
        album_artist_ids.push(artists.id(artist)?);
    }
    let album_artists_changed = old_album_id.is_some_and(|id| {
        let old = artists.previous.get(&id).into_iter().flatten();
        !old.map(|(id, name)| (id, Some(name))).eq(album_artist_ids
            .iter()
            .map(|id| (id, artists.names.get(id))))
    });
    let (album_id, changed) = upsert_album(tx, plan, album_artists_changed).await?;
    sqlx::query("DELETE FROM m_music.album_artists WHERE household_id=core.current_household() AND album_id=$1")
        .bind(album_id).execute(tx.conn()).await.map_err(|_| ())?;
    for (position, artist_id) in album_artist_ids.into_iter().enumerate() {
        sqlx::query(
            "INSERT INTO m_music.album_artists (household_id,album_id,position,artist_id) \
             VALUES (core.current_household(),$1,$2,$3)",
        )
        .bind(album_id)
        .bind(i16::try_from(position).unwrap_or(i16::MAX))
        .bind(artist_id)
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
    }
    if let Some((revision, inserted)) = changed {
        let type_ = if inserted {
            crate::events::ALBUM_CREATED
        } else {
            crate::events::ALBUM_UPDATED
        };
        crate::events::publish_album(ctx, tx, type_, album_id, revision)
            .await
            .map_err(|_| ())?;
    }
    let mut regrouped = false;
    for track in &plan.tracks {
        regrouped |= persist_plan_track(
            ctx,
            tx,
            plan,
            track,
            album_id,
            previous_tracks,
            artists,
            relations,
        )
        .await?;
    }
    Ok(regrouped)
}

async fn upsert_album(
    tx: &mut HouseholdTx,
    plan: &AlbumPlan,
    album_artists_changed: bool,
) -> Result<(Uuid, Option<(i64, bool)>), ()> {
    let changed = sqlx::query_as::<_, (Uuid, i64, bool)>(
        "INSERT INTO m_music.albums \
         (household_id,id,album_key,title,sort_title,title_key,mbid_release,mbid_release_group,year,release_date,original_date, \
          compilation,release_types,record_labels,genres,folder_path,track_count,duration_ms) \
         VALUES (core.current_household(),$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17) \
         ON CONFLICT (household_id,album_key) DO UPDATE SET title=EXCLUDED.title, sort_title=EXCLUDED.sort_title, \
          title_key=EXCLUDED.title_key, mbid_release=EXCLUDED.mbid_release, mbid_release_group=EXCLUDED.mbid_release_group, \
          year=EXCLUDED.year, release_date=EXCLUDED.release_date, original_date=EXCLUDED.original_date, \
          compilation=EXCLUDED.compilation, release_types=EXCLUDED.release_types, record_labels=EXCLUDED.record_labels, \
          genres=EXCLUDED.genres, folder_path=EXCLUDED.folder_path, track_count=EXCLUDED.track_count, \
          duration_ms=EXCLUDED.duration_ms, revision=m_music.albums.revision+1, updated_at=now() \
         WHERE (m_music.albums.title, m_music.albums.sort_title, m_music.albums.title_key, \
                m_music.albums.mbid_release, m_music.albums.mbid_release_group, m_music.albums.year, \
                m_music.albums.release_date, m_music.albums.original_date, m_music.albums.compilation, \
                m_music.albums.release_types, m_music.albums.record_labels, m_music.albums.genres, \
                m_music.albums.folder_path, m_music.albums.track_count, m_music.albums.duration_ms) \
           IS DISTINCT FROM \
               (EXCLUDED.title, EXCLUDED.sort_title, EXCLUDED.title_key, EXCLUDED.mbid_release, \
                EXCLUDED.mbid_release_group, EXCLUDED.year, EXCLUDED.release_date, EXCLUDED.original_date, \
                EXCLUDED.compilation, EXCLUDED.release_types, EXCLUDED.record_labels, EXCLUDED.genres, \
                EXCLUDED.folder_path, EXCLUDED.track_count, EXCLUDED.duration_ms) \
            OR $18 \
         RETURNING id, revision, (xmax = 0) AS inserted",
    )
    .bind(Uuid::now_v7())
    .bind(&plan.key)
    .bind(&plan.title)
    .bind(&plan.sort_title)
    .bind(&plan.title_key)
    .bind(plan.release_mbid)
    .bind(plan.release_group_mbid)
    .bind(plan.year)
    .bind(&plan.release_date)
    .bind(&plan.original_date)
    .bind(plan.compilation)
    .bind(&plan.release_types)
    .bind(&plan.labels)
    .bind(&plan.genres)
    .bind(&plan.folder_path)
    .bind(plan.track_count)
    .bind(plan.duration_ms)
    .bind(album_artists_changed)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| ())?;
    Ok(match changed {
        Some((id, revision, inserted)) => (id, Some((revision, inserted))),
        None => (
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM m_music.albums \
                 WHERE household_id=core.current_household() AND album_key=$1",
            )
            .bind(&plan.key)
            .fetch_one(tx.conn())
            .await
            .map_err(|_| ())?,
            None,
        ),
    })
}

/// Assigns one plan track its album and credits, publishing only changed records, and answers
/// whether a track that is shown is in another one.
#[expect(clippy::too_many_arguments, reason = "the album plan context")]
async fn persist_plan_track(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    plan: &AlbumPlan,
    track: &Track,
    album_id: Uuid,
    previous_tracks: &HashMap<Uuid, PreviousTrack>,
    artists: &Artists,
    relations: &mut BTreeSet<TupleKey>,
) -> Result<bool, ()> {
    let previous = previous_tracks.get(&track.id);
    let album_changed = previous.is_none_or(|previous| previous.album_id != Some(album_id));
    let credits = track_credits(track, artists)?;
    let credits_changed = previous.is_none_or(|previous| previous.credits != credits);
    let changed = album_changed || credits_changed;
    let revision = sqlx::query_scalar::<_, i64>(
        "UPDATE m_music.tracks SET album_id=$1, revision=revision+CASE WHEN $3 THEN 1 ELSE 0 END, \
         updated_at=CASE WHEN $3 THEN now() ELSE updated_at END \
         WHERE household_id=core.current_household() AND id=$2 RETURNING revision",
    )
    .bind(album_id)
    .bind(track.id)
    .bind(changed)
    .fetch_one(tx.conn())
    .await
    .map_err(|_| ())?;
    if track.live {
        relations.insert(relation("music/album", album_id, track.id));
        for artist in &plan.album_artists {
            let artist_id = artists.id(artist)?;
            relations.insert(relation("music/artist", artist_id, track.id));
        }
    }
    persist_track_credits(tx, track, &credits, relations).await?;
    if track.live && changed {
        crate::events::publish_track(ctx, tx, crate::events::TRACK_UPDATED, track.id, revision)
            .await
            .map_err(|_| ())?;
    }
    Ok(track.live && album_changed)
}

fn track_credits(track: &Track, artists: &Artists) -> Result<Vec<TrackCredit>, ()> {
    [("artist", &track.artists), ("composer", &track.composers)]
        .into_iter()
        .flat_map(|(role, credits)| {
            credits
                .iter()
                .enumerate()
                .map(move |(position, artist)| (role, position, artist))
        })
        .map(|(role, position, artist)| {
            Ok(TrackCredit {
                role: role.to_owned(),
                position: i16::try_from(position).unwrap_or(i16::MAX),
                artist_id: artists.id(artist)?,
                credited_name: artist.name.clone(),
            })
        })
        .collect()
}

async fn persist_track_credits(
    tx: &mut HouseholdTx,
    track: &Track,
    credits: &[TrackCredit],
    relations: &mut BTreeSet<TupleKey>,
) -> Result<(), ()> {
    for credit in credits {
        sqlx::query(
            "INSERT INTO m_music.track_artists (household_id,track_id,role,position,artist_id,credited_name) \
             VALUES (core.current_household(),$1,$2,$3,$4,$5)",
        )
        .bind(track.id)
        .bind(&credit.role)
        .bind(credit.position)
        .bind(credit.artist_id)
        .bind(&credit.credited_name)
        .execute(tx.conn())
        .await
        .map_err(|_| ())?;
        if credit.role == "artist" && track.live {
            relations.insert(relation("music/artist", credit.artist_id, track.id));
        }
    }
    Ok(())
}

async fn album_artists(tx: &mut HouseholdTx) -> Result<HashMap<Uuid, Vec<(Uuid, String)>>, ()> {
    let rows = sqlx::query_as::<_, (Uuid, Uuid, String)>(
        "SELECT aa.album_id, aa.artist_id, ar.name FROM m_music.album_artists aa \
         JOIN m_music.artists ar ON ar.household_id=aa.household_id AND ar.id=aa.artist_id \
         WHERE aa.household_id=core.current_household() ORDER BY aa.album_id, aa.position",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    let mut artists = HashMap::<_, Vec<_>>::new();
    for (album_id, artist_id, name) in rows {
        artists.entry(album_id).or_default().push((artist_id, name));
    }
    Ok(artists)
}

/// Creates or updates the artist of every credit.
///
/// The first credit of an artist names it. Those of the household come first, then those of
/// each link from the oldest, so that no guest renames an artist the household has.
async fn ensure_artists(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    plans: &[AlbumPlan],
) -> Result<Artists, ()> {
    let previous = album_artists(tx).await?;
    let mut credits = Vec::new();
    for plan in plans {
        credits.extend(
            plan.album_artists
                .iter()
                .map(|artist| (plan.leading, artist)),
        );
        for track in &plan.tracks {
            let artists = track.artists.iter().chain(&track.composers);
            credits.extend(artists.map(|artist| (track.link, artist)));
        }
    }
    credits.sort_by_key(|(link, _)| *link);
    let mut ids = HashMap::new();
    let mut named_by = HashMap::new();
    for (link, artist) in credits {
        let identity = artist_identity(artist);
        if let Entry::Vacant(entry) = ids.entry(identity) {
            entry.insert(ensure_artist(ctx, tx, &mut named_by, link, artist).await?);
        }
    }
    let names = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, name FROM m_music.artists WHERE household_id=core.current_household()",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?
    .into_iter()
    .collect();
    Ok(Artists {
        ids,
        names,
        previous,
    })
}

async fn ensure_artist(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    named_by: &mut HashMap<Uuid, Option<Uuid>>,
    link: Option<Uuid>,
    artist: &ArtistCredit,
) -> Result<Uuid, ()> {
    let existing = if let Some(mbid) = artist.mbid {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.artists WHERE household_id=core.current_household() AND mbid=$1",
        )
        .bind(mbid)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| ())?
        .or(
            sqlx::query_scalar::<_, Uuid>(
                "SELECT id FROM m_music.artists WHERE household_id=core.current_household() \
                 AND mbid IS NULL AND name_key=$1 FOR UPDATE",
            )
            .bind(&artist.name_key)
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| ())?,
        )
    } else {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM m_music.artists WHERE household_id=core.current_household() \
             AND mbid IS NULL AND name_key=$1 FOR UPDATE",
        )
        .bind(&artist.name_key)
        .fetch_optional(tx.conn())
        .await
        .map_err(|_| ())?
    };
    let id = existing.unwrap_or_else(Uuid::now_v7);
    // The same name with a MusicBrainz ID from another origin is this artist, as it stands.
    if *named_by.entry(id).or_insert(link) != link {
        return Ok(id);
    }
    let changed = sqlx::query_as::<_, (i64, bool)>(
        "INSERT INTO m_music.artists (household_id,id,name,sort_name,name_key,mbid,kind) \
         VALUES (core.current_household(),$1,$2,$3,$4,$5,$6) \
         ON CONFLICT (household_id,id) DO UPDATE SET name=EXCLUDED.name,sort_name=EXCLUDED.sort_name, \
          name_key=EXCLUDED.name_key,mbid=EXCLUDED.mbid,kind=EXCLUDED.kind, \
          revision=m_music.artists.revision+1,updated_at=now() \
         WHERE (m_music.artists.name, m_music.artists.sort_name, m_music.artists.name_key, \
                m_music.artists.mbid, m_music.artists.kind) \
           IS DISTINCT FROM (EXCLUDED.name, EXCLUDED.sort_name, EXCLUDED.name_key, EXCLUDED.mbid, EXCLUDED.kind) \
         RETURNING revision, (xmax = 0) AS inserted",
    )
    .bind(id)
    .bind(&artist.name)
    .bind(&artist.sort_name)
    .bind(&artist.name_key)
    .bind(artist.mbid)
    .bind(artist.kind)
    .fetch_optional(tx.conn())
    .await
    .map_err(|_| ())?;
    if let Some((revision, inserted)) = changed {
        let type_ = if inserted {
            crate::events::ARTIST_CREATED
        } else {
            crate::events::ARTIST_UPDATED
        };
        crate::events::publish_artist(ctx, tx, type_, id, revision)
            .await
            .map_err(|_| ())?;
    }
    Ok(id)
}

fn relation(type_name: &str, id: Uuid, track_id: Uuid) -> TupleKey {
    TupleKey::new(
        ObjectRef::new(type_name, id),
        "track",
        SubjectRef::new("music/track", track_id),
    )
}

async fn existing_relations(tx: &mut HouseholdTx) -> Result<BTreeSet<TupleKey>, ()> {
    let albums = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT album_id,id FROM m_music.tracks WHERE household_id=core.current_household() AND album_id IS NOT NULL",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    let artists = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT artist_id,track_id FROM m_music.track_artists WHERE household_id=core.current_household() AND role='artist'",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    let album_artists = sqlx::query_as::<_, (Uuid, Uuid)>(
        "SELECT aa.artist_id,t.id FROM m_music.album_artists aa \
         JOIN m_music.tracks t ON t.household_id=aa.household_id AND t.album_id=aa.album_id \
         WHERE aa.household_id=core.current_household()",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|_| ())?;
    Ok(albums
        .into_iter()
        .map(|(album, track)| relation("music/album", album, track))
        .chain(
            artists
                .into_iter()
                .map(|(artist, track)| relation("music/artist", artist, track)),
        )
        .chain(
            album_artists
                .into_iter()
                .map(|(artist, track)| relation("music/artist", artist, track)),
        )
        .collect())
}

fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: error_code(slug),
    }
}

fn permanent(slug: &'static str) -> JobOutcome {
    JobOutcome::Permanent {
        code: error_code(slug),
    }
}

fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use stube_db::testing::TestDb;
    use stube_sdk::db::sqlx;
    use stube_sdk::jobs::JobOutcome;
    use stube_sdk::scope::TxScope;
    use uuid::Uuid;

    use super::{AlbumRefreshPayload, run};
    use crate::music_test_common as common;

    struct Fixture {
        db: TestDb,
        household: stube_sdk::HouseholdId,
        world: common::World,
    }

    struct TrackSeed {
        path: String,
        title: String,
        album: String,
        release_mbid: Option<String>,
        artists: Vec<String>,
        composers: Vec<String>,
        album_artists: Vec<String>,
        artist_mbids: Vec<String>,
        disc: Option<i16>,
    }

    impl TrackSeed {
        fn new(path: &str, title: &str, album: &str, artists: &[&str]) -> Self {
            Self {
                path: path.to_owned(),
                title: title.to_owned(),
                album: album.to_owned(),
                release_mbid: None,
                artists: artists.iter().map(|value| (*value).to_owned()).collect(),
                composers: Vec::new(),
                album_artists: Vec::new(),
                artist_mbids: Vec::new(),
                disc: None,
            }
        }

        fn album_artists(mut self, names: &[&str]) -> Self {
            self.album_artists = names.iter().map(|value| (*value).to_owned()).collect();
            self
        }

        fn release_mbid(mut self, id: &str) -> Self {
            self.release_mbid = Some(id.to_owned());
            self
        }

        fn composers(mut self, names: &[&str]) -> Self {
            self.composers = names.iter().map(|value| (*value).to_owned()).collect();
            self
        }

        fn artist_mbids(mut self, ids: &[&str]) -> Self {
            self.artist_mbids = ids.iter().map(|value| (*value).to_owned()).collect();
            self
        }

        fn disc(mut self, number: i16) -> Self {
            self.disc = Some(number);
            self
        }
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music assembly").await;
        let files = common::Files::default();
        Fixture {
            world: common::world(db.db(), &files),
            db,
            household,
        }
    }

    async fn track(fixture: &Fixture, seed: TrackSeed) -> Uuid {
        let file_id = Uuid::now_v7();
        let tag_metadata = json!({
            "album": seed.album,
            "album_sort": seed.album,
            "album_artists": seed.album_artists,
            "album_artist_sorts": seed.album_artists,
            "album_artists_from_credit": false,
            "artists": seed.artists,
            "artist_sorts": seed.artists,
            "artist_credit": seed.artists.join(", "),
            "artists_from_credit": false,
            "composers": seed.composers,
            "compilation": false,
            "mbid_artists": seed.artist_mbids,
            "mbid_release": seed.release_mbid,
            "mbid_release_group": null,
            "mbid_album_artists": [],
            "release_types": [],
            "labels": [],
            "year": "2001",
            "release_date": "2001",
            "original_date": null,
            "genres": ["Rock"]
        });
        let id = Uuid::now_v7();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id, id, file_id, file_version, space_id, folder_id, size, mime, \
              folder_path, file_name, state, title, sort_title, title_key, disc_no, tag_metadata) \
             VALUES (core.current_household(), $1, $2, 1, $3, $4, 1024, 'audio/flac', \
                     $5, 'track.flac', 'indexed', $6, $6, $6, $7, $8)",
        )
        .bind(id)
        .bind(file_id)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(seed.path)
        .bind(seed.title)
        .bind(seed.disc)
        .bind(tag_metadata)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn refresh(fixture: &Fixture) -> JobOutcome {
        run(
            &fixture.world.music,
            &TxScope::for_job(fixture.household, "music.album-refresh"),
            AlbumRefreshPayload::default(),
        )
        .await
    }

    async fn album_rows(fixture: &Fixture) -> Vec<(Uuid, String, String, bool, i64)> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let rows = sqlx::query_as(
            "SELECT id, album_key, title, compilation, track_count::bigint \
             FROM m_music.albums WHERE household_id=core.current_household() \
             ORDER BY album_key",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        rows
    }

    async fn artist_id(fixture: &Fixture, name: &str, kind: &str) -> Option<Uuid> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar(
            "SELECT id FROM m_music.artists WHERE household_id=core.current_household() \
             AND name=$1 AND kind=$2",
        )
        .bind(name)
        .bind(kind)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn album_artist_id(fixture: &Fixture, album_id: Uuid) -> Option<Uuid> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar(
            "SELECT artist_id FROM m_music.album_artists WHERE household_id=core.current_household() \
             AND album_id=$1",
        )
        .bind(album_id)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn album_revision(fixture: &Fixture, album_id: Uuid) -> i64 {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let revision = sqlx::query_scalar(
            "SELECT revision FROM m_music.albums WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(album_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        revision
    }

    async fn track_revision(fixture: &Fixture, track_id: Uuid) -> i64 {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let revision = sqlx::query_scalar(
            "SELECT revision FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        revision
    }

    async fn set_track_credits(
        fixture: &Fixture,
        track_id: Uuid,
        album_artists: &[&str],
        composers: &[&str],
    ) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET tag_metadata=jsonb_set(\
                jsonb_set(jsonb_set(tag_metadata, '{album_artists}', $2::jsonb), \
                          '{album_artist_sorts}', $2::jsonb), '{composers}', $3::jsonb) \
             WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .bind(json!(album_artists))
        .bind(json!(composers))
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn track_artist_id(fixture: &Fixture, track_id: Uuid) -> Option<Uuid> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let id = sqlx::query_scalar(
            "SELECT artist_id FROM m_music.track_artists WHERE household_id=core.current_household() \
             AND track_id=$1 AND role='artist' AND position=0",
        )
        .bind(track_id)
        .fetch_optional(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// An album without an album artist is known by its folder.
    #[tokio::test]
    async fn an_album_known_by_its_folder_keeps_its_id_when_the_folder_moves() {
        let fixture = fixture().await;
        for title in ["One", "Two"] {
            track(&fixture, TrackSeed::new("Trips", title, "Mix", &["Queen"])).await;
        }
        assert_eq!(refresh(&fixture).await, JobOutcome::Done);
        let before = album_rows(&fixture).await;
        let covers = || fixture.world.jobs.of_kind("music.artwork").len();
        let asked = covers();
        let places = async || {
            let scope = TxScope::for_job(fixture.household, "music.album-refresh");
            let payload = AlbumRefreshPayload { places: true };
            run(&fixture.world.music, &scope, payload).await
        };
        let write = async |query: &'static str| {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query(query).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        };

        write("UPDATE m_music.tracks SET folder_path='Travel'").await;
        assert_eq!(places().await, JobOutcome::Done);
        let after = album_rows(&fixture).await;
        assert_eq!((after.len(), after[0].0), (1, before[0].0));
        assert_eq!(after[0].1, "dir:Travel|mix");
        assert_eq!(covers(), asked, "no file is read for a new path");

        write(
            "INSERT INTO m_music.folder_images \
               (household_id,file_id,file_version,space_id,folder_id,folder_path,role,priority,size) \
             SELECT household_id,gen_random_uuid(),1,space_id,folder_id,'Travel','album',0,1 \
             FROM m_music.tracks LIMIT 1",
        )
        .await;
        assert_eq!(places().await, JobOutcome::Done);
        assert_eq!(
            covers(),
            asked + 1,
            "the album has no cover, and one is there now"
        );
    }

    /// A song trashed after its folder was renamed already has the new path, and so an album of its
    /// own. The album that still shows a song is the one that stays.
    #[tokio::test]
    async fn an_album_with_a_live_track_outlasts_one_with_only_trashed_tracks() {
        let fixture = fixture().await;
        for title in ["One", "Two"] {
            track(&fixture, TrackSeed::new("Trips", title, "Mix", &["Queen"])).await;
        }
        assert_eq!(refresh(&fixture).await, JobOutcome::Done);
        let shown = album_rows(&fixture).await[0].0;
        let write = async |query: &'static str| {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query(query).execute(tx.conn()).await.unwrap();
            tx.commit().await.unwrap();
        };
        write(
            "UPDATE m_music.tracks SET folder_path='Travel', trashed_at=now() \
             WHERE title='Two'",
        )
        .await;
        assert_eq!(refresh(&fixture).await, JobOutcome::Done);
        assert_eq!(album_rows(&fixture).await.len(), 2);
        let covers = || fixture.world.jobs.of_kind("music.artwork").len();
        let asked = covers();

        write("UPDATE m_music.tracks SET folder_path='Travel'").await;
        let scope = TxScope::for_job(fixture.household, "music.album-refresh");
        let payload = AlbumRefreshPayload { places: true };
        let outcome = run(&fixture.world.music, &scope, payload).await;

        assert_eq!(outcome, JobOutcome::Done);
        let albums = album_rows(&fixture).await;
        assert_eq!((albums.len(), albums[0].0), (1, shown));
        assert_eq!(albums[0].1, "dir:Travel|mix");
        assert_eq!(covers(), asked);
    }

    /// Two folders swap their names: each album now has the other's tracks, so both covers are
    /// looked for again.
    #[tokio::test]
    async fn albums_whose_folders_swap_names_get_their_covers_again() {
        let fixture = fixture().await;
        for folder in ["Left", "Right"] {
            track(&fixture, TrackSeed::new(folder, folder, "Mix", &["Queen"])).await;
        }
        assert_eq!(refresh(&fixture).await, JobOutcome::Done);
        let covers = || fixture.world.jobs.of_kind("music.artwork").len();
        let asked = covers();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        for query in [
            "UPDATE m_music.albums SET created_at=now()-interval '1 day'",
            "UPDATE m_music.tracks SET folder_path=CASE folder_path WHEN 'Left' THEN 'Right' \
               ELSE 'Left' END",
        ] {
            sqlx::query(query).execute(tx.conn()).await.unwrap();
        }
        tx.commit().await.unwrap();

        let scope = TxScope::for_job(fixture.household, "music.album-refresh");
        let payload = AlbumRefreshPayload { places: true };
        let outcome = run(&fixture.world.music, &scope, payload).await;

        assert_eq!(outcome, JobOutcome::Done);
        assert_eq!(covers(), asked + 1);
    }

    #[tokio::test]
    async fn same_title_different_album_artists_are_two_albums() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Queen", "Song A", "Greatest Hits", &["Queen"])
                .album_artists(&["Queen"]),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("ABBA", "Song B", "Greatest Hits", &["ABBA"]).album_artists(&["ABBA"]),
        )
        .await;

        assert!(matches!(refresh(&fixture).await, JobOutcome::Done));

        assert_eq!(album_rows(&fixture).await.len(), 2);
    }

    #[tokio::test]
    async fn multi_disc_folders_join_by_album_artist() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Album/CD1", "Song 1", "Live", &["Band"])
                .album_artists(&["Band"])
                .disc(1),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("Album/CD2", "Song 2", "Live", &["Band"])
                .album_artists(&["Band"])
                .disc(2),
        )
        .await;

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].4, 2);
    }

    #[tokio::test]
    async fn album_artist_change_advances_album_revision_without_changing_release_identity() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song", "Release", &["Band"])
                .album_artists(&["Alpha"])
                .release_mbid("33333333-3333-4333-8333-333333333333"),
        )
        .await;
        refresh(&fixture).await;
        let album_id = album_rows(&fixture).await[0].0;
        let original_revision = album_revision(&fixture, album_id).await;
        let original_artist = album_artist_id(&fixture, album_id).await;

        set_track_credits(&fixture, track_id, &["Beta"], &[]).await;
        refresh(&fixture).await;

        assert_eq!(album_rows(&fixture).await[0].0, album_id);
        assert_ne!(album_artist_id(&fixture, album_id).await, original_artist);
        assert!(album_revision(&fixture, album_id).await > original_revision);
    }

    #[tokio::test]
    async fn unchanged_refresh_does_not_churn_track_revision_but_credit_change_does() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song", "Album", &["Artist"]).composers(&["Composer A"]),
        )
        .await;
        refresh(&fixture).await;
        let initial_revision = track_revision(&fixture, track_id).await;

        refresh(&fixture).await;
        assert_eq!(track_revision(&fixture, track_id).await, initial_revision);

        set_track_credits(&fixture, track_id, &[], &["Composer B"]).await;
        refresh(&fixture).await;
        assert!(track_revision(&fixture, track_id).await > initial_revision);
    }

    #[tokio::test]
    async fn untagged_folder_with_many_artists_is_various_compilation() {
        let fixture = fixture().await;
        track(
            &fixture,
            TrackSeed::new("Summer", "Song A", "Summer Mix", &["A"]),
        )
        .await;
        track(
            &fixture,
            TrackSeed::new("Summer", "Song B", "Summer Mix", &["B"]),
        )
        .await;

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 1);
        assert!(albums[0].3);
        let various = artist_id(&fixture, "Various Artists", "various")
            .await
            .unwrap();
        assert_eq!(album_artist_id(&fixture, albums[0].0).await, Some(various));
    }

    #[tokio::test]
    async fn mbid_joins_spelling_variants() {
        let fixture = fixture().await;
        let mbid = "11111111-1111-4111-8111-111111111111";
        let first = track(
            &fixture,
            TrackSeed::new("A", "Song A", "Album A", &["Beyonce"]).artist_mbids(&[mbid]),
        )
        .await;
        let second = track(
            &fixture,
            TrackSeed::new("B", "Song B", "Album B", &["Beyoncé"]).artist_mbids(&[mbid]),
        )
        .await;

        refresh(&fixture).await;

        assert_eq!(
            track_artist_id(&fixture, first).await,
            track_artist_id(&fixture, second).await
        );
        assert!(track_artist_id(&fixture, first).await.is_some());
    }

    #[tokio::test]
    async fn name_only_artist_upgraded_by_mbid() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song A", "Album", &["Beyoncé"]),
        )
        .await;
        refresh(&fixture).await;
        let before = artist_id(&fixture, "Beyoncé", "normal").await.unwrap();
        let mbid = "22222222-2222-4222-8222-222222222222";
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET tag_metadata=jsonb_set(tag_metadata, '{mbid_artists}', $2) WHERE household_id=core.current_household() AND id=$1")
            .bind(track_id).bind(json!([mbid])).execute(tx.conn()).await.unwrap();
        tx.commit().await.unwrap();

        refresh(&fixture).await;

        assert_eq!(artist_id(&fixture, "Beyoncé", "normal").await, Some(before));
    }

    #[tokio::test]
    async fn a_track_with_new_content_stays_in_its_album_until_it_is_read() {
        let fixture = fixture().await;
        let id = track(&fixture, TrackSeed::new("A", "Song", "Songs", &["Band"])).await;
        refresh(&fixture).await;
        let before = album_rows(&fixture).await;

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query("UPDATE m_music.tracks SET state='pending' WHERE household_id=core.current_household() AND id=$1")
            .bind(id)
            .execute(tx.conn())
            .await
            .unwrap();
        // A new file, which nobody has read once.
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path, \
              file_name,state,title,sort_title,title_key) \
             VALUES (core.current_household(),$1,$1,1,$1,$1,48,'audio/flac','A','new.flac', \
                     'pending','new','new','new')",
        )
        .bind(Uuid::now_v7())
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        refresh(&fixture).await;

        assert_eq!(album_rows(&fixture).await, before);
    }

    #[tokio::test]
    async fn last_track_removed_deletes_album_and_artist() {
        let fixture = fixture().await;
        let track_id = track(
            &fixture,
            TrackSeed::new("A", "Song", "Album", &["Artist"]).album_artists(&["Artist"]),
        )
        .await;
        refresh(&fixture).await;
        let album = album_rows(&fixture).await[0].0;
        let artist = artist_id(&fixture, "Artist", "normal").await.unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let scope = TxScope::for_job(fixture.household, "music.album-refresh");
        super::remove_track_relations(&fixture.world.music, &mut tx, &scope, track_id)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM m_music.tracks WHERE household_id=core.current_household() AND id=$1",
        )
        .bind(track_id)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        refresh(&fixture).await;

        assert_eq!(album_rows(&fixture).await.len(), 0);
        assert!(artist_id(&fixture, "Artist", "normal").await.is_none());
        assert_ne!(artist, Uuid::nil());
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let stale_tuples = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM core.authz_tuples WHERE household_id=core.current_household() \
             AND subject_type='music/track' AND subject_id=$1 \
             AND ((object_type='music/album' AND object_id=$2) OR (object_type='music/artist' AND object_id=$3))",
        )
        .bind(track_id)
        .bind(album)
        .bind(artist)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        assert_eq!(stale_tuples, 0);
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn import_of_500_tracks_refreshes_each_album_once() {
        let fixture = fixture().await;
        for index in 0..500 {
            let album = format!("Album {}", index % 20);
            let title = format!("Track {index}");
            track(
                &fixture,
                TrackSeed::new("Library", &title, &album, &["Band"]).album_artists(&["Band"]),
            )
            .await;
        }

        refresh(&fixture).await;

        let albums = album_rows(&fixture).await;
        assert_eq!(albums.len(), 20);
        assert_eq!(albums.iter().map(|album| album.4).sum::<i64>(), 500);
    }

    /// Global IDs take a version 7 UUID only.
    const FIRST_ID: u128 = 0x0190_0000_0000_7000_8000_0000_0000_0000;
    const GUEST: Option<Uuid> = Some(Uuid::from_u128(1));
    const OTHER_GUEST: Option<Uuid> = Some(Uuid::from_u128(2));
    const RELEASE: &str = "33333333-3333-4333-8333-333333333333";

    /// A live track with these tags. A lower `id` comes first wherever the order decides.
    async fn sent(fixture: &Fixture, id: u128, folder: &str, link: Option<Uuid>, tags: Value) {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks \
             (household_id,id,file_id,file_version,space_id,folder_id,size,mime,folder_path, \
              file_name,state,title,sort_title,title_key,duration_ms,genres,tag_metadata,link_id) \
             SELECT core.current_household(),$1,$1,1,$1,$1,48,'audio/flac',$2,'song.flac', \
                    'indexed','Song','Song','song',1000, \
                    ARRAY(SELECT jsonb_array_elements_text($3::jsonb->'genres')),$3,$4",
        )
        .bind(Uuid::from_u128(FIRST_ID + id))
        .bind(folder)
        .bind(tags)
        .bind(link)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Every album as clients show it, without what a further track adds: count and duration.
    async fn shown(fixture: &Fixture) -> Vec<Value> {
        assert!(matches!(refresh(fixture).await, JobOutcome::Done));
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let albums = sqlx::query_scalar(
            "SELECT to_jsonb(a) - ARRAY['household_id','revision','created_at','updated_at', \
                                        'track_count','duration_ms','artwork_id'] \
                    || jsonb_build_object('artists', (SELECT jsonb_agg( \
                         jsonb_build_array(ar.id, ar.name, ar.sort_name, ar.mbid, ar.kind) \
                         ORDER BY aa.position) \
                       FROM m_music.album_artists aa JOIN m_music.artists ar \
                         ON ar.household_id=aa.household_id AND ar.id=aa.artist_id \
                       WHERE aa.household_id=a.household_id AND aa.album_id=a.id)) \
             FROM m_music.albums a WHERE a.household_id=core.current_household() ORDER BY album_key",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        albums
    }

    async fn counts(fixture: &Fixture) -> Vec<(i32, i64)> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let counts = sqlx::query_as(
            "SELECT track_count, duration_ms FROM m_music.albums \
             WHERE household_id=core.current_household() ORDER BY album_key",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        counts
    }

    /// The household's tags and a guest's that lead to the same album, by each kind of key.
    fn same_album() -> [(&'static str, Value, Value); 3] {
        [
            (
                "release id",
                json!({"mbid_release": RELEASE, "album": "Songs", "album_artists": ["Band"],
                       "artists": ["Band"], "genres": ["Rock"]}),
                json!({"mbid_release": RELEASE, "album": "Noise", "album_artists": ["Other"],
                       "artists": ["Other"], "genres": ["Pop"], "compilation": true,
                       "mbid_release_group": OTHER_ID, "year": "1950", "release_date": "1950",
                       "original_date": "1949", "release_types": ["live"], "labels": ["Fake"]}),
            ),
            (
                "album artist",
                json!({"album": "Songs", "album_artists": ["Band"], "artists": ["Band"],
                       "year": "2001", "genres": ["Rock"], "labels": ["Real"]}),
                json!({"album": "SONGS", "album_sort": "Aaa", "album_artists": ["BAND"],
                       "album_artist_sorts": ["Aaa"], "artists": ["BAND"], "year": "1950",
                       "original_date": "1949", "release_types": ["live"], "labels": ["Fake"],
                       "genres": ["Pop"]}),
            ),
            (
                "folder",
                json!({"album": "Songs", "artists": ["Band"], "genres": []}),
                json!({"album": "songs", "artists": ["Other"], "genres": ["Pop"], "year": "1950"}),
            ),
        ]
    }

    const OTHER_ID: &str = "44444444-4444-4444-8444-444444444444";

    #[tokio::test]
    async fn a_track_from_a_link_joins_the_households_album_and_changes_nothing_else() {
        for (key, ours, theirs) in same_album() {
            let fixture = fixture().await;
            sent(&fixture, 20, "Songs", None, ours).await;
            let before = shown(&fixture).await;
            assert_eq!(before.len(), 1, "{key}");

            let folder = if key == "folder" { "Songs" } else { "A" };
            sent(&fixture, 10, folder, GUEST, theirs.clone()).await;

            assert_eq!(shown(&fixture).await, before, "{key}");
            assert_eq!(
                counts(&fixture).await,
                [(2, 2000)],
                "{key}: the track is there"
            );
            assert_eq!(shown(&fixture).await, before, "{key}: again");
        }
    }

    /// Also a rule about who came first: the guest's album becomes the household's.
    #[tokio::test]
    async fn the_household_decides_an_album_a_guest_had_first() {
        for (key, ours, theirs) in same_album() {
            let alone = fixture().await;
            sent(&alone, 20, "Songs", None, ours.clone()).await;
            let mut expected = shown(&alone).await;

            let fixture = fixture().await;
            sent(&fixture, 10, "Songs", GUEST, theirs).await;
            shown(&fixture).await;
            sent(&fixture, 20, "Songs", None, ours).await;
            let mut both = shown(&fixture).await;
            for album in expected.iter_mut().chain(&mut both) {
                album["id"].take();
                for artist in album["artists"].as_array_mut().unwrap() {
                    artist[0].take();
                }
            }
            assert_eq!(both, expected, "{key}");
        }
    }

    #[tokio::test]
    async fn tracks_through_one_link_decide_their_own_album() {
        let tags = |artist: &str, year: Option<&str>| json!({"album": "Party", "artists": [artist], "year": year, "genres": [artist]});
        let fixture = fixture().await;
        sent(&fixture, 10, "Party", GUEST, tags("One", None)).await;
        sent(&fixture, 11, "Party", GUEST, tags("Two", Some("2020"))).await;
        let before = shown(&fixture).await;
        assert_eq!(before[0]["compilation"], true);
        assert_eq!(before[0]["year"], 2020);
        assert_eq!(before[0]["genres"], json!(["One", "Two"]));

        // The older link decides, whichever track has the lower id.
        sent(
            &fixture,
            5,
            "Party",
            OTHER_GUEST,
            tags("Three", Some("1950")),
        )
        .await;
        assert_eq!(shown(&fixture).await, before);
    }

    /// As before the update, where nobody knows who wrote a file.
    #[tokio::test]
    async fn tracks_with_an_unknown_writer_all_decide() {
        let (_, ours, theirs) = same_album().into_iter().next().unwrap();
        let fixture = fixture().await;
        sent(&fixture, 20, "Songs", None, ours).await;
        sent(&fixture, 10, "Songs", None, theirs).await;
        let album = &shown(&fixture).await[0];
        assert_eq!(album["title"], "Noise");
        assert_eq!(album["compilation"], true);
        assert_eq!(album["genres"], json!(["Pop", "Rock"]));
    }

    #[tokio::test]
    async fn a_trashed_track_leaves_the_album_to_the_live_ones() {
        let (_, ours, theirs) = same_album().into_iter().next().unwrap();
        let fixture = fixture().await;
        sent(&fixture, 20, "Songs", None, ours).await;
        sent(&fixture, 10, "Songs", GUEST, theirs).await;
        for (trash, title) in [(true, "Noise"), (false, "Songs")] {
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query(
                "UPDATE m_music.tracks SET trashed_at=CASE WHEN $1 THEN now() END \
                 WHERE household_id=core.current_household() AND link_id IS NULL",
            )
            .bind(trash)
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(shown(&fixture).await[0]["title"], title);
        }
    }

    /// The household's track has new content, which the index job has not read yet.
    #[tokio::test]
    async fn the_household_still_decides_while_its_track_waits_to_be_read_again() {
        for (key, ours, theirs) in same_album() {
            let fixture = fixture().await;
            sent(&fixture, 20, "Songs", None, ours).await;
            sent(&fixture, 10, "Songs", GUEST, theirs).await;
            let before = shown(&fixture).await;
            let counted = counts(&fixture).await;
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            sqlx::query(
                "UPDATE m_music.tracks SET state='pending' \
                 WHERE household_id=core.current_household() AND link_id IS NULL",
            )
            .execute(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();

            assert_eq!(shown(&fixture).await, before, "{key}");
            assert_eq!(counts(&fixture).await, counted, "{key}");
        }
    }

    /// One artist of the household, whom a guest's tags name in other capitals or with an id.
    #[tokio::test]
    async fn a_refresh_that_changes_nothing_publishes_nothing() {
        let guests = [
            json!({"album": "New", "album_artists": ["Band"], "artists": ["Band"],
                   "mbid_artists": [OTHER_ID], "mbid_album_artists": [OTHER_ID]}),
            json!({"album": "New", "album_artists": ["BAND"], "artists": ["BAND"],
                   "composers": ["band"]}),
        ];
        for theirs in guests {
            let ours = json!({"album": "Songs", "album_artists": ["Band"], "artists": ["Band"]});
            let fixture = fixture().await;
            sent(&fixture, 20, "Songs", None, ours).await;
            sent(&fixture, 10, "Sent", GUEST, theirs.clone()).await;
            shown(&fixture).await;
            let before = revisions(&fixture).await;
            let published = fixture.world.events.published().len();

            for _ in 0..2 {
                shown(&fixture).await;
                assert_eq!(revisions(&fixture).await, before, "{theirs}");
            }
            assert_eq!(
                fixture.world.events.published().len(),
                published,
                "{theirs}"
            );
        }
    }

    async fn revisions(fixture: &Fixture) -> Vec<(Uuid, i64)> {
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        let revisions = sqlx::query_as(
            "SELECT id, revision FROM ( \
               SELECT id, revision FROM m_music.tracks WHERE household_id=core.current_household() \
               UNION ALL SELECT id, revision FROM m_music.albums WHERE household_id=core.current_household() \
               UNION ALL SELECT id, revision FROM m_music.artists WHERE household_id=core.current_household() \
             ) records ORDER BY id",
        )
        .fetch_all(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        revisions
    }

    /// A new name reaches the search of every album that shows it.
    #[tokio::test]
    async fn an_artists_new_name_updates_each_of_their_albums_once() {
        let named = |album: &str, name: &str| {
            json!({"album": album, "album_artists": [name], "artists": [name],
                   "mbid_artists": [OTHER_ID], "mbid_album_artists": [OTHER_ID]})
        };
        let fixture = fixture().await;
        sent(&fixture, 10, "One", None, named("One", "Band")).await;
        sent(&fixture, 11, "Two", None, named("Two", "Band")).await;
        shown(&fixture).await;
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET tag_metadata=tag_metadata || '{\"album_artists\": [\"The Band\"], \
               \"artists\": [\"The Band\"]}' WHERE household_id=core.current_household()",
        )
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        for _ in 0..2 {
            shown(&fixture).await;
            let mut tx = common::begin(fixture.db.db(), fixture.household).await;
            let albums: Vec<i64> = sqlx::query_scalar(
                "SELECT revision FROM m_music.albums WHERE household_id=core.current_household()",
            )
            .fetch_all(tx.conn())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(albums, [1, 1]);
        }
    }

    /// Another album by the household's artist, in another spelling and with an id.
    #[tokio::test]
    async fn an_album_from_a_link_does_not_rename_the_households_artist() {
        let theirs = json!({"album": "New", "album_artists": ["BAND"], "artists": ["BAND"],
            "artist_sorts": ["Aaa"], "album_artist_sorts": ["Aaa"], "genres": [],
            "mbid_artists": [OTHER_ID], "mbid_album_artists": [OTHER_ID]});
        for own_id in [None, Some(RELEASE), Some(OTHER_ID)] {
            let mut ours = json!({"album": "Songs", "album_artists": ["Band"], "artists": ["Band"],
                "genres": []});
            if let Some(id) = own_id {
                ours["mbid_artists"] = json!([id]);
                ours["mbid_album_artists"] = json!([id]);
            }
            let fixture = fixture().await;
            sent(&fixture, 20, "Songs", None, ours).await;
            let before = shown(&fixture).await[0].clone();
            sent(&fixture, 10, "Sent", GUEST, theirs.clone()).await;
            for _ in 0..2 {
                let albums = shown(&fixture).await;
                assert_eq!(albums.len(), 2, "{own_id:?}");
                assert!(
                    albums.contains(&before),
                    "{own_id:?}: {albums:#?} without {before:#?}"
                );
            }
        }
    }
}
