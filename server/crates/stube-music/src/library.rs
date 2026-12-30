//! The library status service and the rescan job (music design D9, D13).
//!
//! Status counts what the caller may see: their visible tracks, and the albums and
//! artists those tracks make visible. Index progress is the household's, since a failed
//! index is an operational fact rather than a view-dependent one.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use stube_sdk::authz::ObjectRef;
use stube_sdk::db::sqlx;
use stube_sdk::jobs::JobError;
use stube_sdk::jobs::{EnqueueRequest, ErrorCode, JobCtx, JobId, JobKind, JobOutcome, JobPayload};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{Contributions, CoreProblem, ModuleCtx, Principal, Problem, TxScope};
use uuid::Uuid;

use crate::index::IndexPayload;

/// [`enqueue`] was refused because the household turned Music off.
pub(crate) const MODULE_DISABLED: &str = "module-disabled";

/// The household job that re-reads every track's tags.
pub const RESCAN_JOB: &str = "music.rescan";

/// The most tracks one rescan page carries.
const PAGE: i64 = 500;

/// A rescan page resumes after the last committed track ID.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RescanPayload {
    /// The last track committed by the prior page.
    #[serde(default)]
    pub cursor: Option<Uuid>,
}

impl JobPayload for RescanPayload {
    const KIND: &'static str = RESCAN_JOB;
}

/// Registers the rescan job.
pub fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(rescan_job)
            .queue("media")
            .lease(Duration::from_secs(300))
            .max_attempts(5)
            .household_visible(),
    );
}

/// The counts `GET /library` reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, stube_sdk::openapi::ToSchema)]
pub struct LibraryStatus {
    /// The caller's visible live tracks.
    pub tracks: i64,
    /// The albums at least one visible track belongs to.
    pub albums: i64,
    /// The artists credited on a visible track.
    pub artists: i64,
    /// The household's tracks waiting for their first index.
    pub pending: i64,
    /// The household's failed indexes, by error code.
    pub failed: Vec<FailedIndex>,
    /// The latest successful index time among tracks visible to the caller.
    #[schema(value_type = Option<String>, format = "date-time")]
    #[serde(with = "stube_sdk::time::serde::rfc3339::option")]
    pub last_indexed_at: Option<OffsetDateTime>,
    /// Songs in mounted folders; null unless the caller manages the household and it has some.
    pub mounted: Option<MountedSongs>,
}

/// How far Music is with the songs in mounted folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, stube_sdk::openapi::ToSchema)]
pub struct MountedSongs {
    /// All songs in mounted folders.
    pub total: i64,
    /// Those Music has yet to read.
    pub waiting: i64,
}

/// One failed-index reason and how many tracks carry it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, stube_sdk::openapi::ToSchema)]
pub struct FailedIndex {
    /// The recorded error code.
    pub code: String,
    /// The tracks that failed with it.
    pub count: i64,
}

/// Reports the caller's visible counts and the household's index progress.
///
/// # Errors
///
/// The authorization or household problem of the caller's view check.
pub async fn status(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<LibraryStatus, Problem> {
    let candidates = sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM m_music.tracks \
         WHERE household_id=core.current_household() AND trashed_at IS NULL",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library track lookup failed");
        Problem::core(CoreProblem::Internal)
    })?;
    let visible = crate::visibility::candidates(
        ctx.authz().map_err(|error| {
            tracing::warn!(?error, "Music authorization service unavailable");
            Problem::core(CoreProblem::Internal)
        })?,
        tx,
        principal,
        &candidates,
    )
    .await?;
    let ids: Vec<Uuid> = visible.iter().copied().collect();
    let albums = sqlx::query_scalar::<_, i64>(
        "SELECT count(DISTINCT album_id) FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id = ANY($1) AND album_id IS NOT NULL",
    )
    .bind(&ids)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library album count failed");
        Problem::core(CoreProblem::Internal)
    })?;
    let artists = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM ( \
           SELECT artist_id FROM m_music.track_artists \
            WHERE household_id=core.current_household() AND track_id = ANY($1) \
           UNION \
           SELECT aa.artist_id FROM m_music.album_artists aa JOIN m_music.tracks t \
             ON t.household_id=aa.household_id AND t.album_id=aa.album_id \
            WHERE aa.household_id=core.current_household() AND t.id = ANY($1) \
         ) credited",
    )
    .bind(&ids)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library artist count failed");
        Problem::core(CoreProblem::Internal)
    })?;
    let (pending, failed) = index_progress(tx).await?;
    let mounted = mounted_songs(ctx, tx, principal).await?;
    let last_indexed_at = sqlx::query_scalar::<_, Option<OffsetDateTime>>(
        "SELECT max(indexed_at) FROM m_music.tracks \
         WHERE household_id=core.current_household() AND id = ANY($1) \
           AND trashed_at IS NULL",
    )
    .bind(&ids)
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library last-indexed time lookup failed");
        Problem::core(CoreProblem::Internal)
    })?;
    Ok(LibraryStatus {
        tracks: i64::try_from(visible.len()).unwrap_or(i64::MAX),
        albums,
        artists,
        pending,
        failed,
        last_indexed_at,
        mounted,
    })
}

async fn mounted_songs(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    principal: &Principal,
) -> Result<Option<MountedSongs>, Problem> {
    let household = ObjectRef::new("core/household", tx.household().uuid());
    let authz = ctx.authz().map_err(|error| {
        tracing::warn!(?error, "Music authorization service unavailable");
        Problem::core(CoreProblem::Internal)
    })?;
    if !authz.check(tx, principal, "manage", &household).await? {
        return Ok(None);
    }
    let (total, waiting) = crate::mounted::progress(tx).await.map_err(|error| {
        tracing::warn!(%error, "Music mounted song count failed");
        Problem::core(CoreProblem::Internal)
    })?;
    Ok((total > 0).then_some(MountedSongs { total, waiting }))
}

async fn index_progress(tx: &mut HouseholdTx) -> Result<(i64, Vec<FailedIndex>), Problem> {
    let pending = sqlx::query_scalar::<_, i64>(
        "SELECT count(*) FROM m_music.tracks \
         WHERE household_id=core.current_household() AND state='pending' \
           AND trashed_at IS NULL",
    )
    .fetch_one(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library pending count failed");
        Problem::core(CoreProblem::Internal)
    })?;
    let failed = sqlx::query_as::<_, (String, i64)>(
        "SELECT coalesce(error_code, 'index-failed'), count(*) FROM m_music.tracks \
         WHERE household_id=core.current_household() AND state='failed' \
           AND trashed_at IS NULL \
         GROUP BY 1 ORDER BY 1",
    )
    .fetch_all(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music library failed count failed");
        Problem::core(CoreProblem::Internal)
    })?
    .into_iter()
    .map(|(code, count)| FailedIndex { code, count })
    .collect();
    Ok((pending, failed))
}

/// Enqueues one coalesced rescan in the caller's transaction.
///
/// # Errors
///
/// The error code of a missing Jobs service or a failed enqueue.
pub async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<JobId, ErrorCode> {
    let request = EnqueueRequest::typed::<RescanPayload>(&RescanPayload::default())
        .map_err(|_| error_code("payload-invalid"))?
        .dedup_key("rescan");
    ctx.jobs()
        .map_err(|error| {
            tracing::warn!(?error, "Music Jobs service unavailable");
            error_code("jobs-unavailable")
        })?
        .enqueue(tx, request)
        .await
        .map_err(|error| {
            tracing::warn!(?error, "Music rescan enqueue failed");
            match error {
                JobError::ModuleDisabled => error_code(MODULE_DISABLED),
                _ => error_code("rescan-enqueue-failed"),
            }
        })
}

async fn rescan_job(job: JobCtx, payload: RescanPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return JobOutcome::Retry {
            after: Some(Duration::from_millis(500)),
            code: error_code("not-ready"),
        };
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: error_code("not-household"),
        };
    };
    run(ctx, &scope, payload).await
}

/// Puts `tracks` on the list of the mounted run: songs in mounted folders, and those from
/// before Music knew the difference that were never read, which may be such songs.
async fn read_again(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    tracks: &[Uuid],
) -> Result<(), ErrorCode> {
    sqlx::query(
        "UPDATE m_music.tracks SET reread = true, tried_at = NULL, read_attempts = 0 \
         WHERE household_id=core.current_household() AND id = ANY($1)",
    )
    .bind(tracks)
    .execute(tx.conn())
    .await
    .map_err(|error| {
        tracing::warn!(%error, "Music rescan of mounted songs failed");
        error_code("database-unavailable")
    })?;
    crate::mounted::enqueue(ctx, tx).await
}

/// Re-reads one page of live tracks and queues the next page in the same commit.
pub async fn run(ctx: &ModuleCtx, scope: &TxScope, payload: RescanPayload) -> JobOutcome {
    let Ok(mut tx) = ctx.begin(scope).await else {
        return retry("database-unavailable");
    };
    let rows = match sqlx::query_as::<_, (Uuid, Uuid, bool)>(
        "SELECT id, file_id, origin='managed' OR (origin IS NULL AND content_etag IS NOT NULL) FROM m_music.tracks \
         WHERE household_id=core.current_household() AND trashed_at IS NULL \
           AND ($1::uuid IS NULL OR id > $1) \
         ORDER BY id LIMIT $2",
    )
    .bind(payload.cursor)
    .bind(PAGE)
    .fetch_all(tx.conn())
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(%error, "Music rescan page failed");
            return retry("database-unavailable");
        }
    };
    if rows.is_empty() {
        return JobOutcome::Done;
    }
    let Ok(jobs) = ctx.jobs() else {
        return retry("jobs-unavailable");
    };
    let unmanaged: Vec<Uuid> = rows.iter().filter(|row| !row.2).map(|row| row.0).collect();
    if !unmanaged.is_empty() && read_again(ctx, &mut tx, &unmanaged).await.is_err() {
        return retry("mounted-enqueue-failed");
    }
    for (_, file_id, _) in rows.iter().filter(|row| row.2) {
        let Ok(request) = EnqueueRequest::typed::<IndexPayload>(&IndexPayload::new(*file_id, true))
        else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        if jobs
            .enqueue(
                &mut tx,
                request.dedup_key(format!("index:{file_id}:reparse")),
            )
            .await
            .is_err()
        {
            return retry("index-enqueue-failed");
        }
    }
    if i64::try_from(rows.len()).unwrap_or(PAGE) == PAGE {
        let Some(cursor) = rows.last().map(|row| row.0) else {
            return JobOutcome::Done;
        };
        let Ok(request) = EnqueueRequest::typed::<RescanPayload>(&RescanPayload {
            cursor: Some(cursor),
        }) else {
            return JobOutcome::Permanent {
                code: error_code("payload-invalid"),
            };
        };
        if jobs
            .enqueue(&mut tx, request.dedup_key(format!("rescan:{cursor}")))
            .await
            .is_err()
        {
            return retry("rescan-enqueue-failed");
        }
    }
    if tx.commit().await.is_err() {
        return retry("database-unavailable");
    }
    JobOutcome::Done
}

fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: error_code(slug),
    }
}

fn error_code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::scope::TxScope;
    use stube_sdk::time::OffsetDateTime;
    use stube_sdk::{HouseholdId, Principal};
    use uuid::Uuid;

    use crate::index::IndexPayload;
    use crate::music_test_common as common;

    struct Fixture {
        db: stube_db::testing::TestDb,
        household: HouseholdId,
        world: common::World,
    }

    async fn fixture() -> Fixture {
        let db = common::migrated().await;
        let household = common::household(db.db(), "Music library").await;
        let files = common::Files::default();
        let world = common::world(db.db(), &files);
        Fixture {
            db,
            household,
            world,
        }
    }

    struct Seed {
        /// The tracks the viewer may see, with their files.
        visible: Vec<(Uuid, Uuid)>,
        /// A track credited to another album and artist, invisible to the viewer.
        hidden: (Uuid, Uuid),
    }

    async fn add_tracks(fixture: &Fixture, count: usize) {
        let tracks: Vec<_> = (0..count).map(|_| Uuid::now_v7()).collect();
        let files: Vec<_> = (0..count).map(|_| Uuid::now_v7()).collect();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
             folder_id, size, mime, folder_path, file_name, state, title, sort_title, title_key, \
             origin) SELECT core.current_household(), t.id, t.file_id, 1, gen_random_uuid(), gen_random_uuid(), \
                    1024, 'audio/flac', 'Music', 'bulk.flac', 'indexed', 'Bulk', 'Bulk', 'bulk', 'managed' \
             FROM unnest($1::uuid[], $2::uuid[]) AS t(id, file_id)",
        )
        .bind(tracks)
        .bind(files)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    async fn seed(fixture: &Fixture, owner: &Principal, viewer: &Principal) -> Seed {
        let album = Uuid::now_v7();
        let artist = Uuid::now_v7();
        let hidden_album = Uuid::now_v7();
        let hidden_artist = Uuid::now_v7();
        let mut tx = common::begin_as(
            fixture.db.db(),
            &TxScope::for_job(fixture.household, "music.test"),
        )
        .await;
        for (id, name, key) in [
            (artist, "Low", "low"),
            (hidden_artist, "Slowdive", "slowdive"),
        ] {
            sqlx::query(
                "INSERT INTO m_music.artists (household_id, id, name, sort_name, name_key) \
                 VALUES (core.current_household(), $1, $2, $2, $3)",
            )
            .bind(id)
            .bind(name)
            .bind(key)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        for (id, title) in [(album, "Transmission"), (hidden_album, "Souvlaki")] {
            sqlx::query(
                "INSERT INTO m_music.albums (household_id, id, album_key, title, sort_title, \
                 title_key, folder_path) VALUES (core.current_household(), $1, $1::text, $2, \
                 lower($2), lower($2), 'Music')",
            )
            .bind(id)
            .bind(title)
            .execute(tx.conn())
            .await
            .unwrap();
        }
        let mut visible = Vec::new();
        for (title, state, error_code) in [
            ("Cherub", "indexed", None),
            ("Transmission", "pending", None),
            ("Hum", "failed", Some("tag-unreadable")),
        ] {
            let track = Uuid::now_v7();
            let file = Uuid::now_v7();
            insert_track(
                &mut tx,
                track,
                file,
                Some(album),
                &[(artist, "artist")],
                title,
                state,
                error_code,
            )
            .await;
            visible.push((track, file));
        }
        let hidden_track = Uuid::now_v7();
        let hidden_file = Uuid::now_v7();
        insert_track(
            &mut tx,
            hidden_track,
            hidden_file,
            Some(hidden_album),
            &[(hidden_artist, "artist")],
            "Alison",
            "indexed",
            None,
        )
        .await;
        for (id, name) in [(album, "Low"), (hidden_album, "Slowdive")] {
            sqlx::query(
                "INSERT INTO m_music.album_artists (household_id, album_id, position, artist_id) \
                 VALUES (core.current_household(), $1, 0, $2)",
            )
            .bind(id)
            .bind(if id == album { artist } else { hidden_artist })
            .execute(tx.conn())
            .await
            .unwrap();
            let _ = name;
        }
        grant(&mut tx, owner, viewer, &visible, hidden_file).await;
        tx.commit().await.unwrap();
        Seed {
            visible,
            hidden: (hidden_track, hidden_file),
        }
    }

    #[expect(clippy::too_many_arguments, reason = "a test fixture row")]
    async fn insert_track(
        tx: &mut stube_sdk::scope::HouseholdTx,
        track: Uuid,
        file: Uuid,
        album: Option<Uuid>,
        artists: &[(Uuid, &str)],
        title: &str,
        state: &str,
        error_code: Option<&str>,
    ) {
        sqlx::query(
            "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
             folder_id, size, mime, folder_path, file_name, state, error_code, title, \
             sort_title, title_key, album_id, origin) VALUES (core.current_household(), $1, $2, 1, \
             $3, $4, 1024, 'audio/flac', 'Music', 'track.flac', $5, $6, $7, lower($7), \
             lower($7), $8, 'managed')",
        )
        .bind(track)
        .bind(file)
        .bind(Uuid::now_v7())
        .bind(Uuid::now_v7())
        .bind(state)
        .bind(error_code)
        .bind(title)
        .bind(album)
        .execute(tx.conn())
        .await
        .unwrap();
        for (position, (artist, role)) in artists.iter().enumerate() {
            sqlx::query(
                "INSERT INTO m_music.track_artists (household_id, track_id, role, position, \
                 artist_id, credited_name) VALUES (core.current_household(), $1, $2, $3, $4, \
                 'credited')",
            )
            .bind(track)
            .bind(*role)
            .bind(i16::try_from(position).unwrap())
            .bind(*artist)
            .execute(tx.conn())
            .await
            .unwrap();
        }
    }

    async fn grant(
        tx: &mut stube_sdk::scope::HouseholdTx,
        owner: &Principal,
        viewer: &Principal,
        visible: &[(Uuid, Uuid)],
        hidden_file: Uuid,
    ) {
        let mut tuples = Vec::new();
        for (track, file) in visible {
            tuples.push((
                ObjectRef::new("music/track", *track),
                "source",
                SubjectRef::new("files/file", *file),
            ));
            tuples.push((
                ObjectRef::new("files/file", *file),
                "viewer",
                SubjectRef::new("core/account", viewer.account_id().unwrap().uuid()),
            ));
        }
        tuples.push((
            ObjectRef::new("files/file", hidden_file),
            "editor",
            SubjectRef::new("core/account", owner.account_id().unwrap().uuid()),
        ));
        let writes = tuples
            .into_iter()
            .map(|(object, relation, subject)| {
                TupleWrite::permanent(TupleKey::new(object, relation, subject))
            })
            .collect::<Vec<_>>();
        common::engine()
            .write(tx, owner, &writes, &[])
            .await
            .unwrap();
    }

    async fn status(fixture: &Fixture, viewer: &Principal) -> super::LibraryStatus {
        let scope = TxScope::from_principal(viewer).unwrap();
        let mut tx = common::begin_as(fixture.db.db(), &scope).await;
        let status = super::status(&fixture.world.music, &mut tx, viewer)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        status
    }

    #[tokio::test]
    async fn status_counts_pending_and_failed_codes() {
        let fixture = fixture().await;
        let owner = common::member(fixture.db.db(), fixture.household, "owner").await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;
        let seed = seed(&fixture, &owner, &viewer).await;

        let status = status(&fixture, &viewer).await;

        assert_eq!(status.tracks, 3, "the caller sees three live tracks");
        assert_eq!(status.albums, 1, "only their album is counted");
        assert_eq!(status.artists, 1, "only their artist is counted");
        assert_eq!(status.pending, 1);
        assert_eq!(
            status.failed,
            [super::FailedIndex {
                code: "tag-unreadable".to_owned(),
                count: 1,
            }]
        );
        assert_eq!(status.last_indexed_at, None);
        assert_eq!(seed.visible.len(), 3);
        assert_ne!(seed.hidden.0, seed.visible[0].0);
    }

    #[tokio::test]
    async fn status_response_includes_latest_visible_index_time() {
        let fixture = fixture().await;
        let owner = common::member(fixture.db.db(), fixture.household, "owner").await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;
        let seed = seed(&fixture, &owner, &viewer).await;
        let visible_indexed_at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let older_visible_indexed_at = OffsetDateTime::from_unix_timestamp(1_600_000_000).unwrap();
        let hidden_indexed_at = OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        for (track, indexed_at) in [
            (seed.visible[0].0, visible_indexed_at),
            (seed.visible[1].0, older_visible_indexed_at),
        ] {
            sqlx::query("UPDATE m_music.tracks SET indexed_at=$2, updated_at=$3 WHERE id=$1")
                .bind(track)
                .bind(indexed_at)
                .bind(indexed_at)
                .execute(tx.conn())
                .await
                .unwrap();
        }
        sqlx::query("UPDATE m_music.tracks SET indexed_at=$2, updated_at=$3 WHERE id=$1")
            .bind(seed.hidden.0)
            .bind(hidden_indexed_at)
            .bind(hidden_indexed_at)
            .execute(tx.conn())
            .await
            .unwrap();
        sqlx::query(
            "UPDATE m_music.tracks SET folder_path='Renamed', \
             album_id=(SELECT album_id FROM m_music.tracks WHERE id=$3), updated_at=$2 \
             WHERE id=$1",
        )
        .bind(seed.visible[0].0)
        .bind(hidden_indexed_at)
        .bind(seed.hidden.0)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let response = serde_json::to_value(status(&fixture, &viewer).await).unwrap();

        assert_eq!(
            response["last_indexed_at"],
            serde_json::json!("2023-11-14T22:13:20Z")
        );
    }

    #[tokio::test]
    async fn failed_reindex_preserves_latest_visible_index_time() {
        let fixture = fixture().await;
        let owner = common::member(fixture.db.db(), fixture.household, "owner").await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;
        let seed = seed(&fixture, &owner, &viewer).await;
        let indexed_at = OffsetDateTime::from_unix_timestamp(1_700_000_000).unwrap();
        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET state='indexed', error_code=NULL, \
             indexed_at=$2, updated_at=$2 WHERE id=$1",
        )
        .bind(seed.visible[0].0)
        .bind(indexed_at)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let mut tx = common::begin(fixture.db.db(), fixture.household).await;
        sqlx::query(
            "UPDATE m_music.tracks SET state='failed', error_code='tags-unreadable', \
             updated_at=$2 WHERE id=$1",
        )
        .bind(seed.visible[0].0)
        .bind(indexed_at)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();

        let response = serde_json::to_value(status(&fixture, &viewer).await).unwrap();

        assert_eq!(response["last_indexed_at"], "2023-11-14T22:13:20Z");
    }

    #[tokio::test]
    async fn empty_library_status_has_no_last_index_time() {
        let fixture = fixture().await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;

        let response = serde_json::to_value(status(&fixture, &viewer).await).unwrap();

        assert_eq!(response["last_indexed_at"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn rescan_reenqueues_every_track_once() {
        let fixture = fixture().await;
        let owner = common::member(fixture.db.db(), fixture.household, "owner").await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;
        seed(&fixture, &owner, &viewer).await;

        let outcome = super::run(
            &fixture.world.music,
            &TxScope::for_job(fixture.household, "music.rescan"),
            super::RescanPayload::default(),
        )
        .await;
        assert_eq!(outcome, stube_sdk::jobs::JobOutcome::Done);

        let jobs = fixture.world.jobs.of_kind(crate::index::INDEX_JOB);
        assert_eq!(jobs.len(), 4, "one job per live track");
        let mut files = jobs
            .iter()
            .map(|request| {
                let payload = serde_json::from_str::<IndexPayload>(&request.payload).unwrap();
                assert!(payload.reparse, "a rescan rereads the tags");
                payload.file_id
            })
            .collect::<Vec<_>>();
        files.sort_unstable();
        files.dedup();
        assert_eq!(files.len(), 4, "no track is enqueued twice");

        let keys = jobs
            .iter()
            .map(|request| request.dedup_key.clone().unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(keys.len(), 4, "each track coalesces on its own file");
    }

    #[tokio::test]
    async fn rescan_persists_cursor_with_the_committed_page() {
        let fixture = fixture().await;
        let owner = common::member(fixture.db.db(), fixture.household, "owner").await;
        let viewer = common::member(fixture.db.db(), fixture.household, "member").await;
        seed(&fixture, &owner, &viewer).await;
        add_tracks(&fixture, 497).await;
        let scope = TxScope::for_job(fixture.household, "music.rescan");

        assert_eq!(
            super::run(
                &fixture.world.music,
                &scope,
                super::RescanPayload::default(),
            )
            .await,
            stube_sdk::jobs::JobOutcome::Done
        );
        let first_page = fixture.world.jobs.of_kind(crate::index::INDEX_JOB);
        assert_eq!(first_page.len(), 500);
        let continuations = fixture.world.jobs.of_kind(super::RESCAN_JOB);
        assert_eq!(continuations.len(), 1);
        let payload =
            serde_json::from_str::<super::RescanPayload>(&continuations[0].payload).unwrap();
        let cursor = payload.cursor.unwrap();
        assert_eq!(
            continuations[0].dedup_key.as_deref(),
            Some(format!("rescan:{cursor}").as_str())
        );

        assert_eq!(
            super::run(&fixture.world.music, &scope, payload).await,
            stube_sdk::jobs::JobOutcome::Done
        );
        let all_pages = fixture.world.jobs.of_kind(crate::index::INDEX_JOB);
        assert_eq!(all_pages.len(), 501);
        let distinct_files = all_pages
            .iter()
            .map(|job| {
                serde_json::from_str::<IndexPayload>(&job.payload)
                    .unwrap()
                    .file_id
            })
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(distinct_files.len(), 501);
    }
}
