//! Object resolvers (music task 4.2, design D7 and D15): tracks, albums, artists and
//! playlists as the shell, search, activity and the Files open-with path render them.
//!
//! The core checks `view` on the ids it hands over, so a resolver only reports what
//! exists: a trashed track (or an album or artist left with trashed tracks only) is left
//! out, which the core reports as not found.

use std::collections::{HashMap, HashSet};

use stube_sdk::authz::{Authz, MAX_BATCH, ObjectRef};
use stube_sdk::db::sqlx;
use stube_sdk::scope::{Actor, HouseholdTx};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    BoxFuture, GlobalId, ModuleCtx, ObjectResolver, ObjectSummary, Principal, Problem, TxScope,
};
use uuid::Uuid;

/// The object kinds Music resolves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `music/track`.
    Track,
    /// `music/album`.
    Album,
    /// `music/artist`.
    Artist,
    /// `music/playlist`.
    Playlist,
}

impl Kind {
    /// The object type, `<module>/<type>`.
    #[must_use]
    pub const fn object_type(self) -> &'static str {
        match self {
            Self::Track => "music/track",
            Self::Album => "music/album",
            Self::Artist => "music/artist",
            Self::Playlist => "music/playlist",
        }
    }

    /// The type segment of a global id.
    const fn type_name(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
            Self::Artist => "artist",
            Self::Playlist => "playlist",
        }
    }

    /// The route that opens an object in the web client.
    const fn route(self) -> &'static str {
        match self {
            Self::Track => "/music/track/{id}",
            Self::Album => "/music/album/{id}",
            Self::Artist => "/music/artist/{id}",
            Self::Playlist => "/music/playlist/{id}",
        }
    }
}

/// The resolver for `music/track`.
#[derive(Debug, Default, Clone, Copy)]
pub struct TrackResolver;

/// The resolver for `music/album`.
#[derive(Debug, Default, Clone, Copy)]
pub struct AlbumResolver;

/// The resolver for `music/artist`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ArtistResolver;

/// The resolver for `music/playlist`.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlaylistResolver;

impl ObjectResolver for TrackResolver {
    fn object_type(&self) -> &'static str {
        Kind::Track.object_type()
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_with(ctx, scope, Kind::Track, ids))
    }
}

impl ObjectResolver for AlbumResolver {
    fn object_type(&self) -> &'static str {
        Kind::Album.object_type()
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_with(ctx, scope, Kind::Album, ids))
    }
}

impl ObjectResolver for ArtistResolver {
    fn object_type(&self) -> &'static str {
        Kind::Artist.object_type()
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_with(ctx, scope, Kind::Artist, ids))
    }
}

impl ObjectResolver for PlaylistResolver {
    fn object_type(&self) -> &'static str {
        Kind::Playlist.object_type()
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(resolve_with(ctx, scope, Kind::Playlist, ids))
    }
}

async fn resolve_with(
    ctx: &ModuleCtx,
    scope: &TxScope,
    kind: Kind,
    ids: &[GlobalId],
) -> Result<Vec<ObjectSummary>, Problem> {
    let mut tx = ctx.begin(scope).await?;
    let authz = ctx.authz()?;
    let summaries = summaries(authz, &mut tx, scope, kind, ids).await?;
    tx.commit().await?;
    Ok(summaries)
}

/// The summaries of `ids` of `kind` that exist and are not trashed, with the counts of
/// design D7 computed over the tracks the caller may view.
///
/// This is the resolver's data layer, and the seam its tests use: the core's
/// `POST /api/v1/objects/resolve` has already checked `view` on `ids` before a resolver
/// runs, so this function answers for the ids it is given, not for a caller's whole
/// library.
///
/// # Errors
///
/// The database's or the authorization check's problem.
pub async fn summaries(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    scope: &TxScope,
    kind: Kind,
    ids: &[GlobalId],
) -> Result<Vec<ObjectSummary>, Problem> {
    let wanted: Vec<Uuid> = ids
        .iter()
        .filter(|id| id.module() == crate::MODULE_ID && id.type_name() == kind.type_name())
        .map(GlobalId::uuid)
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let caller = match scope.actor() {
        Actor::Principal(principal) => Some(principal.as_ref()),
        _ => None,
    };
    match kind {
        Kind::Track => tracks(tx, &wanted).await,
        Kind::Album => albums(authz, tx, caller, &wanted).await,
        Kind::Artist => artists(authz, tx, caller, &wanted).await,
        Kind::Playlist => playlists(authz, tx, caller, &wanted).await,
    }
}

/// The `tracks` `caller` may view; with no caller (a job or an event), all of them.
async fn visible(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    caller: Option<&Principal>,
    tracks: &[Uuid],
) -> Result<HashSet<Uuid>, Problem> {
    let Some(caller) = caller else {
        return Ok(tracks.iter().copied().collect());
    };
    // The common household case grants `view` on every track; then no per-track check is
    // needed (design D7's `all_objects` fast path).
    let every_track = authz
        .list_objects(tx, caller, "view", "music/track", None, 1)
        .await
        .map_err(Problem::from)?;
    if every_track.all_objects {
        return Ok(tracks.iter().copied().collect());
    }
    let unique: Vec<Uuid> = tracks
        .iter()
        .copied()
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut visible = HashSet::with_capacity(unique.len());
    for chunk in unique.chunks(MAX_BATCH) {
        let objects: Vec<ObjectRef> = chunk
            .iter()
            .map(|track| ObjectRef::new("music/track", *track))
            .collect();
        let allowed = authz
            .check_batch(tx, caller, "view", &objects)
            .await
            .map_err(Problem::from)?;
        visible.extend(
            chunk
                .iter()
                .zip(allowed)
                .filter(|(_, allowed)| *allowed)
                .map(|(track, _)| *track),
        );
    }
    Ok(visible)
}

fn summary(
    kind: Kind,
    id: Uuid,
    title: &str,
    updated_at: OffsetDateTime,
) -> Result<ObjectSummary, Problem> {
    let deep_link = kind.route().replace("{id}", &id.to_string());
    let id = GlobalId::from_parts(crate::MODULE_ID, kind.type_name(), id)
        .map_err(|_| Problem::core(stube_sdk::CoreProblem::Internal))?;
    Ok(ObjectSummary::new(
        id,
        kind.object_type(),
        title,
        // The shared icon set gains per-type glyphs with the web UI (design D7, amended).
        "music",
        updated_at,
        deep_link,
    ))
}

async fn tracks(tx: &mut HouseholdTx, ids: &[Uuid]) -> Result<Vec<ObjectSummary>, Problem> {
    type Row = (
        Uuid,
        String,
        String,
        OffsetDateTime,
        Option<String>,
        Option<String>,
    );
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT t.id, t.title, t.mime, t.updated_at, a.title AS album_title, \
                (SELECT ta.credited_name FROM m_music.track_artists ta \
                  WHERE ta.household_id = t.household_id AND ta.track_id = t.id \
                    AND ta.role = 'artist' ORDER BY ta.position LIMIT 1) AS artist_name \
         FROM m_music.tracks t \
         LEFT JOIN m_music.albums a \
           ON a.household_id = t.household_id AND a.id = t.album_id \
         WHERE t.household_id = core.current_household() AND t.id = ANY($1) \
           AND t.trashed_at IS NULL",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;

    rows.into_iter()
        .map(|(id, title, mime, updated_at, album, artist)| {
            let line = [artist, album]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            let mut summary = summary(Kind::Track, id, &title, updated_at)?;
            summary = summary.with_mime(mime);
            if !line.is_empty() {
                summary = summary.with_subtitle(line);
            }
            Ok(summary)
        })
        .collect()
}

async fn albums(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    caller: Option<&Principal>,
    ids: &[Uuid],
) -> Result<Vec<ObjectSummary>, Problem> {
    type Row = (Uuid, String, OffsetDateTime, Option<String>);
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT al.id, al.title, al.updated_at, \
                (SELECT string_agg(ar.name, ', ' ORDER BY aa.position) \
                   FROM m_music.album_artists aa \
                   JOIN m_music.artists ar \
                     ON ar.household_id = aa.household_id AND ar.id = aa.artist_id \
                  WHERE aa.household_id = al.household_id AND aa.album_id = al.id) AS artists \
         FROM m_music.albums al \
         WHERE al.household_id = core.current_household() AND al.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    // Existence is per caller (design D7): Files keeps `view` on a trashed file, so a
    // track the caller can see but that is trashed must not make the album resolve, and a
    // live track in a folder the caller cannot see must not either.
    let live: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT t.id, t.album_id FROM m_music.tracks t \
         WHERE t.household_id = core.current_household() AND t.album_id = ANY($1) \
           AND t.trashed_at IS NULL",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let tracks: Vec<Uuid> = live.iter().map(|(track, _)| *track).collect();
    let visible = visible(authz, tx, caller, &tracks).await?;
    let shown: HashSet<Uuid> = live
        .into_iter()
        .filter(|(track, _)| visible.contains(track))
        .map(|(_, album)| album)
        .collect();

    rows.into_iter()
        .filter(|(id, _, _, _)| shown.contains(id))
        .map(|(id, title, updated_at, artists)| {
            let summary = summary(Kind::Album, id, &title, updated_at)?;
            Ok(match artists {
                Some(artists) if !artists.is_empty() => summary.with_subtitle(artists),
                _ => summary,
            })
        })
        .collect()
}

async fn artists(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    caller: Option<&Principal>,
    ids: &[Uuid],
) -> Result<Vec<ObjectSummary>, Problem> {
    let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT ar.id, ar.name, ar.updated_at FROM m_music.artists ar \
         WHERE ar.household_id = core.current_household() AND ar.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    // Existence and the album count are per caller (design D7): any live credit the
    // caller may view keeps the artist resolvable — a trashed one, or one in a folder
    // the caller cannot see, does not — while the count covers album-artist credits.
    let credits: Vec<(Uuid, Uuid, Option<Uuid>, String)> = sqlx::query_as(
        "SELECT ta.artist_id, t.id, t.album_id, ta.role FROM m_music.track_artists ta \
         JOIN m_music.tracks t \
           ON t.household_id = ta.household_id AND t.id = ta.track_id \
         WHERE ta.household_id = core.current_household() AND ta.artist_id = ANY($1) \
           AND t.trashed_at IS NULL",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let tracks: Vec<Uuid> = credits.iter().map(|(_, track, _, _)| *track).collect();
    let visible = visible(authz, tx, caller, &tracks).await?;
    let mut shown: HashSet<Uuid> = HashSet::new();
    let mut albums: HashMap<Uuid, HashSet<Uuid>> = HashMap::new();
    for (artist, track, album, role) in credits {
        if !visible.contains(&track) {
            continue;
        }
        shown.insert(artist);
        // The count covers album-artist credits; a composer-only credit keeps the artist
        // resolvable but contributes no album (design D7).
        if role == "artist" {
            albums.entry(artist).or_default().extend(album);
        }
    }

    rows.into_iter()
        .filter(|(id, _, _)| shown.contains(id))
        .map(|(id, name, updated_at)| {
            let count = albums.get(&id).map_or(0, HashSet::len);
            Ok(
                summary(Kind::Artist, id, &name, updated_at)?.with_subtitle(format!(
                    "{count} {}",
                    if count == 1 { "album" } else { "albums" }
                )),
            )
        })
        .collect()
}

async fn playlists(
    authz: &dyn Authz,
    tx: &mut HouseholdTx,
    caller: Option<&Principal>,
    ids: &[Uuid],
) -> Result<Vec<ObjectSummary>, Problem> {
    let rows: Vec<(Uuid, String, OffsetDateTime)> = sqlx::query_as(
        "SELECT p.id, p.name, p.updated_at FROM m_music.playlists p \
         WHERE p.household_id = core.current_household() AND p.id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    // The entry count is per caller (design D7): entries naming a track the caller may
    // not view are neither counted nor numbered.
    let entries: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT e.playlist_id, e.track_id FROM m_music.playlist_entries e \
         JOIN m_music.tracks t \
           ON t.household_id = e.household_id AND t.id = e.track_id \
         WHERE e.household_id = core.current_household() AND e.playlist_id = ANY($1) \
           AND t.trashed_at IS NULL",
    )
    .bind(ids)
    .fetch_all(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    let tracks: Vec<Uuid> = entries.iter().map(|(_, track)| *track).collect();
    let visible = visible(authz, tx, caller, &tracks).await?;
    let mut counts: HashMap<Uuid, u64> = HashMap::new();
    for (playlist, track) in entries {
        if visible.contains(&track) {
            *counts.entry(playlist).or_default() += 1;
        }
    }

    rows.into_iter()
        .map(|(id, name, updated_at)| {
            let count = counts.get(&id).copied().unwrap_or(0);
            Ok(
                summary(Kind::Playlist, id, &name, updated_at)?.with_subtitle(format!(
                    "{count} {}",
                    if count == 1 { "track" } else { "tracks" }
                )),
            )
        })
        .collect()
}
