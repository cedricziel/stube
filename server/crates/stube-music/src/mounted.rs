//! Reads the tags of songs in mounted folders, one at a time and behind uploads (files design
//! D29). The track rows are the list of what is left, so a song has no job of its own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::FutureExt as _;
use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload, RecurringJob,
};
use stube_sdk::scope::HouseholdTx;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, Contributions, ModuleCtx, TxScope};
use uuid::Uuid;

/// The household job that reads the next songs from mounted folders.
pub(crate) const MOUNTED_JOB: &str = "music.mounted";

/// A queue of its own, which the server works off one job at a time.
const QUEUE: &str = "music-mounted";

/// Attempts after which a song counts as unreadable until it changes.
const ATTEMPTS: i16 = 5;

/// A track that waits to be read, in a mounted folder as far as Music knows.
macro_rules! due {
    () => {
        "(state = 'pending' OR reread) AND trashed_at IS NULL AND origin IS DISTINCT FROM 'managed'"
    };
}

/// What one job does before it makes room for the next household.
#[derive(Debug, Clone, Copy)]
struct Share {
    files: u32,
    time: Duration,
}

const SHARE: Share = Share {
    files: 200,
    time: Duration::from_secs(180),
};

/// A run that needs several jobs keeps its start, so that it tries each song once.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct MountedPayload {
    /// When the run began; the first job of a run has none.
    #[serde(default, with = "stube_sdk::time::serde::rfc3339::option")]
    pub(crate) since: Option<OffsetDateTime>,
}

impl JobPayload for MountedPayload {
    const KIND: &'static str = MOUNTED_JOB;
}

/// Registers the job, what wakes it and the schedule that finds a disk which came back.
pub(crate) fn contribute(contributions: &mut Contributions) {
    contributions.add(
        JobKind::typed(mounted_job)
            .queue(QUEUE)
            .lease(Duration::from_secs(600))
            .max_attempts(5),
    );
    contributions.add(RecurringJob::new(MOUNTED_JOB, MOUNTED_JOB, "*/5 * * * *").per_household());
    contributions.add(EventSubscriber::new(
        "music.mounts",
        ["dev.stube.files.mount.updated"],
        Arc::new(MountHandler),
    ));
}

#[derive(Debug)]
struct MountHandler;

impl EventHandler for MountHandler {
    fn handle<'a>(
        &'a self,
        tx: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = crate::index::module_context().ok_or_else(|| code("not-ready"))?;
            let tx = tx.household_tx().ok_or_else(|| code("not-household"))?;
            mount_updated(ctx, tx, event).await
        })
    }
}

/// Starts a run for a mount that may be read now: switched on, or found by a scan.
async fn mount_updated(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    event: &EventEnvelope,
) -> Result<(), ErrorCode> {
    let switched_off = event.data["background_reading"] == false;
    if switched_off || event.data["state"] == "unavailable" {
        return Ok(());
    }
    enqueue(ctx, tx).await
}

/// Queues a run unless one waits already.
pub(crate) async fn enqueue(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), ErrorCode> {
    enqueue_from(ctx, tx, MountedPayload::default()).await
}

async fn enqueue_from(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    payload: MountedPayload,
) -> Result<(), ErrorCode> {
    let request = EnqueueRequest::typed::<MountedPayload>(&payload)
        .map_err(|_| code("payload-invalid"))?
        .dedup_key("mounted");
    ctx.jobs()
        .map_err(|_| code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map_err(|error| {
            tracing::warn!(?error, "Music mounted run enqueue failed");
            code("mounted-enqueue-failed")
        })?;
    Ok(())
}

/// How many songs in mounted folders the household has, and how many of them wait.
pub(crate) async fn progress(tx: &mut HouseholdTx) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT count(*) FILTER (WHERE origin = 'external' OR ",
        due!(),
        "), count(*) FILTER (WHERE ",
        due!(),
        ") FROM m_music.tracks \
         WHERE household_id = core.current_household() AND trashed_at IS NULL \
           AND origin IS DISTINCT FROM 'managed'"
    ))
    .fetch_one(tx.conn())
    .await
}

async fn mounted_job(job: JobCtx, payload: MountedPayload) -> JobOutcome {
    let Some(ctx) = crate::index::module_context() else {
        return retry("not-ready");
    };
    let Some(scope) = job.scope() else {
        return JobOutcome::Permanent {
            code: code("not-household"),
        };
    };
    // An attempt that broke off left songs that no album refresh has seen.
    let unseen = job.attempt() > 1;
    let stop = || job.cancelled().now_or_never().is_some();
    run(ctx, &scope, payload, SHARE, unseen, stop).await
}

async fn run(
    ctx: &ModuleCtx,
    scope: &TxScope,
    payload: MountedPayload,
    share: Share,
    unseen: bool,
    stop: impl Fn() -> bool + Send,
) -> JobOutcome {
    match read_share(ctx, scope, payload, share, unseen, stop).await {
        Ok(()) => JobOutcome::Done,
        Err(error) => {
            tracing::warn!(%error, "Music could not work through its mounted songs");
            retry("database-unavailable")
        }
    }
}

/// Why a run cannot go on; a database error or a problem as text.
type Broken = String;

async fn read_share(
    ctx: &ModuleCtx,
    scope: &TxScope,
    payload: MountedPayload,
    share: Share,
    unseen: bool,
    stop: impl Fn() -> bool + Send,
) -> Result<(), Broken> {
    let started = Instant::now();
    let since = match payload.since {
        Some(since) => since,
        None => now(ctx, scope).await?,
    };
    let (mut files, mut read) = (0, 0_u32);
    give_up(ctx, scope).await?;
    let more = loop {
        if stop() {
            break false;
        }
        if files == share.files || started.elapsed() >= share.time {
            break true;
        }
        let Some((folder, file)) = claim(ctx, scope, since).await? else {
            break false;
        };
        files += 1;
        match crate::index::read_mounted(ctx, scope, file).await {
            Ok(()) => read += 1,
            Err(JobOutcome::Retry { code, .. }) if code.as_str() == "source-unavailable" => {
                skip_folder(ctx, scope, folder, file).await?;
            }
            Err(JobOutcome::Retry { code, .. }) if code.as_str() == "database-unavailable" => {
                return Err(code.as_str().to_owned());
            }
            Err(outcome) => {
                tracing::warn!(?outcome, file_id = %file, "a mounted song was not read");
                give_up(ctx, scope).await?;
            }
        }
    };
    if more || read > 0 || unseen {
        let mut tx = begin(ctx, scope).await?;
        if read > 0 || unseen {
            crate::assemble::enqueue(ctx, &mut tx)
                .await
                .map_err(debug)?;
        }
        if more {
            let next = MountedPayload { since: Some(since) };
            enqueue_from(ctx, &mut tx, next).await.map_err(debug)?;
        }
        tx.commit().await.map_err(debug)?;
    }
    Ok(())
}

async fn now(ctx: &ModuleCtx, scope: &TxScope) -> Result<OffsetDateTime, Broken> {
    let mut tx = begin(ctx, scope).await?;
    sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.conn())
        .await
        .map_err(debug)
}

/// Takes the song that waits longest for its turn, new ones first, and counts the attempt: a
/// read that takes the server down with it has then counted too.
async fn claim(
    ctx: &ModuleCtx,
    scope: &TxScope,
    since: OffsetDateTime,
) -> Result<Option<(Uuid, Uuid)>, Broken> {
    let mut tx = begin(ctx, scope).await?;
    let claimed = sqlx::query_as(concat!(
        "UPDATE m_music.tracks SET tried_at = now(), read_attempts = read_attempts + 1 \
         WHERE household_id = core.current_household() AND file_id = ( \
           SELECT file_id FROM m_music.tracks \
           WHERE household_id = core.current_household() AND ",
        due!(),
        " AND (tried_at IS NULL OR tried_at < $1) \
           ORDER BY tried_at NULLS FIRST, folder_id, file_id LIMIT 1) \
         RETURNING folder_id, file_id"
    ))
    .bind(since)
    .fetch_optional(tx.conn())
    .await
    .map_err(debug)?;
    tx.commit().await.map_err(debug)?;
    Ok(claimed)
}

/// Puts a folder whose disk gave no answer behind all others. That was no attempt of `file`.
async fn skip_folder(
    ctx: &ModuleCtx,
    scope: &TxScope,
    folder: Uuid,
    file: Uuid,
) -> Result<(), Broken> {
    let mut tx = begin(ctx, scope).await?;
    sqlx::query(concat!(
        "UPDATE m_music.tracks SET tried_at = now(), \
           read_attempts = read_attempts - CASE WHEN file_id = $2 THEN 1 ELSE 0 END \
         WHERE household_id = core.current_household() AND folder_id = $1 AND ",
        due!()
    ))
    .bind(folder)
    .bind(file)
    .execute(tx.conn())
    .await
    .map_err(debug)?;
    tx.commit().await.map_err(debug)
}

/// Ends the turn of songs whose last attempt failed. One that is in the library already stays
/// there as it was.
async fn give_up(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Broken> {
    let mut tx = begin(ctx, scope).await?;
    sqlx::query(concat!(
        "UPDATE m_music.tracks SET reread = false, \
           error_code = CASE WHEN state = 'pending' THEN 'content-read-failed' \
                             ELSE error_code END, \
           state = CASE WHEN state = 'pending' THEN 'failed' ELSE state END \
         WHERE household_id = core.current_household() AND read_attempts >= $1 AND ",
        due!()
    ))
    .bind(ATTEMPTS)
    .execute(tx.conn())
    .await
    .map_err(debug)?;
    tx.commit().await.map_err(debug)
}

async fn begin(ctx: &ModuleCtx, scope: &TxScope) -> Result<HouseholdTx, Broken> {
    ctx.begin(scope).await.map_err(debug)
}

fn debug(error: impl std::fmt::Debug) -> Broken {
    format!("{error:?}")
}

fn retry(slug: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: code(slug),
    }
}

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::db::sqlx;
    use stube_sdk::events::{EventEnvelope, EventId};
    use stube_sdk::jobs::JobOutcome;
    use stube_sdk::scope::TxScope;
    use stube_sdk::{GlobalId, HouseholdId};
    use uuid::Uuid;

    use super::{MOUNTED_JOB, MountedPayload, SHARE, Share};
    use crate::music_test_common as common;

    /// A readable song of one second without tags.
    fn song() -> Vec<u8> {
        let mut bytes = b"RIFF\x28\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        bytes.extend([8_000_u32.to_le_bytes(), 8_000_u32.to_le_bytes()].concat());
        bytes.extend(b"\x01\0\x08\0data\x04\0\0\0\0\0\0\0");
        bytes
    }

    struct Home {
        db: stube_db::testing::TestDb,
        id: HouseholdId,
        files: common::Files,
        world: common::World,
    }

    impl Home {
        async fn new() -> Self {
            let db = common::migrated().await;
            let id = common::household(db.db(), "Mounted songs").await;
            let files = common::Files::default();
            let world = common::world(db.db(), &files);
            Self {
                db,
                id,
                files,
                world,
            }
        }

        async fn execute(&self, sql: &'static str, file: Uuid, other: Uuid) {
            let mut tx = common::begin(self.db.db(), self.id).await;
            sqlx::query(sql)
                .bind(file)
                .bind(other)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }

        /// A song as the ingest leaves it, in `folder` of a mounted folder.
        async fn add(&self, file: Uuid, folder: Uuid) {
            self.execute(
                "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
                 folder_id, size, mime, folder_path, file_name, state, title, sort_title, \
                 title_key, origin) VALUES (core.current_household(), $1, $1, 1, \
                 $2, $2, 48, 'audio/wav', 'Media', 'a.wav', 'pending', 'a', 'a', 'a', 'external')",
                file,
                folder,
            )
            .await;
        }

        async fn readable(&self, folder: Uuid) -> Uuid {
            let file = self.files.external(self.id, &song()).uuid();
            self.add(file, folder).await;
            file
        }

        async fn run(&self, payload: MountedPayload, share: Share) -> JobOutcome {
            let scope = TxScope::for_job(self.id, MOUNTED_JOB);
            super::run(&self.world.music, &scope, payload, share, false, || false).await
        }

        async fn run_all(&self) {
            let outcome = self.run(MountedPayload::default(), SHARE).await;
            assert_eq!(outcome, JobOutcome::Done);
        }

        /// State, origin, failed reads and whether the song is to be read again.
        async fn song(&self, file: Uuid) -> (String, Option<String>, i16, bool) {
            let mut tx = common::begin(self.db.db(), self.id).await;
            sqlx::query_as(
                "SELECT state, origin, read_attempts, reread FROM m_music.tracks \
                 WHERE file_id = $1",
            )
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap()
        }

        async fn waiting(&self) -> (i64, i64) {
            let mut tx = common::begin(self.db.db(), self.id).await;
            super::progress(&mut tx).await.unwrap()
        }
    }

    fn at(state: &str) -> (String, Option<String>, i16, bool) {
        (state.to_owned(), Some("external".to_owned()), 0, false)
    }

    #[tokio::test]
    async fn songs_that_failed_before_are_read() {
        let home = Home::new().await;
        let file = home.readable(Uuid::now_v7()).await;
        // Their jobs ended without a mark, and Music did not note where a song lies.
        home.execute(
            "UPDATE m_music.tracks SET origin = NULL WHERE file_id = $1 AND $2 IS NOT NULL",
            file,
            file,
        )
        .await;
        assert_eq!(home.waiting().await, (1, 1));

        home.run_all().await;

        assert_eq!(home.song(file).await, at("indexed"));
        assert_eq!(home.waiting().await, (1, 0));
        let refreshes = home.world.jobs.of_kind(crate::assemble::ALBUM_REFRESH_JOB);
        assert_eq!(refreshes.len(), 1);
    }

    #[tokio::test]
    async fn a_disk_that_was_away_leaves_no_song_failed() {
        let home = Home::new().await;
        let mut away = Vec::new();
        for _ in 0..3 {
            let folder = Uuid::now_v7();
            for _ in 0..2 {
                let file = home.files.offline(home.id).uuid();
                home.add(file, folder).await;
                away.push(file);
            }
        }
        let here = home.readable(Uuid::now_v7()).await;

        for _ in 0..6 {
            home.run_all().await;
        }

        assert_eq!(home.song(here).await, at("indexed"));
        for file in &away {
            assert_eq!(home.song(*file).await, at("pending"));
            home.files
                .replace_versioned(home.id, *file, &song(), "\"back\"");
        }
        assert_eq!(home.world.jobs.of_kind(MOUNTED_JOB).len(), 0);
        home.run_all().await;
        for file in away {
            assert_eq!(home.song(file).await, at("indexed"));
        }
    }

    /// Files refuses the second part of the song, as it does once the switch is off.
    #[tokio::test]
    async fn a_switch_off_in_the_middle_of_a_song_leaves_nothing_half_read() {
        let home = Home::new().await;
        // Its tags lie behind a gap, in the second part that is read.
        let gap = 400_000_u32;
        let mut song = b"fLaC\0\0\0\x22\x10\0\x10\0\0\0\0\0\0\0".to_vec();
        song.extend(((44_100_u64 << 44) | (1 << 41) | (15 << 36) | 0xac44).to_be_bytes());
        song.extend([0; 16]);
        song.push(1);
        song.extend(&gap.to_be_bytes()[1..]);
        song.resize(song.len() + 400_000, 0);
        song.extend(b"\x84\0\0\x1c\0\0\0\0\x01\0\0\0\x10\0\0\0TITLE=Half Moons");
        song.resize(song.len() + 1_000, 0);
        let file = home.files.first_part(home.id, &song).uuid();
        home.add(file, Uuid::now_v7()).await;

        home.run_all().await;

        assert_eq!(home.files.served(), crate::ranged::BLOCK_SIZE);
        assert_eq!(home.song(file).await, at("pending"));
        let kept = async || {
            let mut tx = common::begin(home.db.db(), home.id).await;
            sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT title, tag_status, content_etag FROM m_music.tracks",
            )
            .fetch_one(tx.conn())
            .await
            .unwrap()
        };
        assert_eq!(kept().await, ("a".to_owned(), "none".to_owned(), None));
        let nothing: [stube_sdk::NewEvent; 0] = [];
        assert_eq!(home.world.events.published(), nothing);

        home.files.replace_versioned(home.id, file, &song, "\"on\"");
        home.run_all().await;
        assert_eq!(home.song(file).await, at("indexed"));
        assert_eq!(kept().await.0, "Half Moons");
    }

    /// 300 folders with 20 songs each give no answer. Asked 50 at a time they have had their
    /// turn after six jobs, so the seventh reaches the other disk, although each job begins
    /// anew, as it does when an event starts a run in between.
    #[tokio::test]
    async fn an_absent_disk_does_not_keep_another_from_being_read() {
        let home = Home::new().await;
        let away: Vec<Uuid> = (0..6000)
            .map(|_| home.files.offline(home.id).uuid())
            .collect();
        let folders: Vec<Uuid> = (0..300).map(|_| Uuid::now_v7()).collect();
        let mut tx = common::begin(home.db.db(), home.id).await;
        sqlx::query(
            "INSERT INTO m_music.tracks (household_id, id, file_id, file_version, space_id, \
             folder_id, size, mime, folder_path, file_name, state, title, sort_title, \
             title_key, origin) SELECT core.current_household(), file, file, 1, file, \
             ($2::uuid[])[(1 + n % 300)::int], 48, 'audio/wav', 'Away', 'a.wav', 'pending', 'a', 'a', \
             'a', 'external' FROM unnest($1::uuid[]) WITH ORDINALITY AS away(file, n)",
        )
        .bind(&away)
        .bind(&folders)
        .execute(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        // One song per folder: a random pick would have to find all 30 within 7 jobs.
        let mut present = Vec::new();
        for _ in 0..30 {
            present.push(home.readable(Uuid::now_v7()).await);
        }
        let share = Share {
            files: 50,
            time: Duration::from_secs(60),
        };

        // Each job starts a new run, as when the schedule comes in between.
        for _ in 0..7 {
            home.run(MountedPayload::default(), share).await;
        }

        for file in present {
            assert_eq!(home.song(file).await, at("indexed"));
        }
        assert_eq!(home.waiting().await, (6030, 6000));
        assert_eq!(home.song(away[0]).await, at("pending"));
    }

    /// The server goes down with the read, so nothing after the claim happens.
    #[tokio::test]
    async fn a_song_that_takes_the_server_down_is_left_alone_in_the_end() {
        let home = Home::new().await;
        let file = home.readable(Uuid::now_v7()).await;
        let scope = TxScope::for_job(home.id, MOUNTED_JOB);
        for _ in 0..super::ATTEMPTS {
            let since = super::now(&home.world.music, &scope).await.unwrap();
            let claimed = super::claim(&home.world.music, &scope, since).await;
            assert_eq!(claimed.unwrap().unwrap().1, file);
        }

        home.run_all().await;

        assert_eq!(home.song(file).await.0, "failed");
        assert_eq!(home.files.served(), 0);
    }

    #[tokio::test]
    async fn a_run_ends_after_its_share_and_queues_itself() {
        let home = Home::new().await;
        for _ in 0..5 {
            home.readable(Uuid::now_v7()).await;
        }
        let share = Share {
            files: 2,
            time: Duration::from_secs(60),
        };
        let next = |jobs: usize| {
            let queued = home.world.jobs.of_kind(MOUNTED_JOB);
            assert_eq!(queued.len(), jobs);
            assert_eq!(queued[jobs - 1].dedup_key.as_deref(), Some("mounted"));
            serde_json::from_str::<MountedPayload>(&queued[jobs - 1].payload).unwrap()
        };

        home.run(MountedPayload::default(), share).await;
        assert_eq!(home.waiting().await, (5, 3));
        let first = next(1);
        assert!(first.since.is_some());
        home.run(first, share).await;
        assert_eq!(next(2), first);
        home.run(first, share).await;

        assert_eq!(home.waiting().await, (5, 0));
        assert_eq!(home.world.jobs.of_kind(MOUNTED_JOB).len(), 2);
    }

    #[tokio::test]
    async fn a_song_that_cannot_be_read_fails_after_five_tries() {
        let home = Home::new().await;
        // Files does not know these, so each read fails although no disk is away.
        let (new, known) = (Uuid::now_v7(), Uuid::now_v7());
        home.add(new, Uuid::now_v7()).await;
        home.add(known, Uuid::now_v7()).await;
        home.execute(
            "UPDATE m_music.tracks SET state = 'indexed', reread = true \
             WHERE file_id = $1 AND $2 IS NOT NULL",
            known,
            known,
        )
        .await;

        for _ in 0..4 {
            home.run_all().await;
        }
        assert_eq!(home.song(new).await.0, "pending");
        home.run_all().await;

        assert_eq!(home.song(new).await.0, "failed");
        let known = home.song(known).await;
        assert_eq!((known.0.as_str(), known.3), ("indexed", false));
        assert_eq!(home.waiting().await, (2, 0));
    }

    /// Files tells of a mount; the households whose run waits then.
    async fn woken_by(data: serde_json::Value) -> Vec<bool> {
        let db = common::migrated().await;
        let home = common::household(db.db(), "Home").await;
        let next_door = common::household(db.db(), "Next door").await;
        let jobs = common::production_music_jobs();
        let world = common::world_with_jobs(db.db(), &common::Files::default(), jobs);
        let event = EventEnvelope::new(
            EventId::new(),
            home,
            "files",
            "dev.stube.files.mount.updated",
            GlobalId::from_parts("files", "mount", Uuid::now_v7()).unwrap(),
            data,
            stube_sdk::time::OffsetDateTime::now_utc(),
        );
        let scope = TxScope::for_event(home, event.id.uuid().to_string());
        // Told twice before the run begins.
        for _ in 0..2 {
            let mut tx = common::begin_as(db.db(), &scope).await;
            super::mount_updated(&world.music, &mut tx, &event)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
        let mut waiting = Vec::new();
        for household in [home, next_door] {
            let mut tx = common::begin(db.db(), household).await;
            let runs: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM core.jobs \
                 WHERE household_id = core.current_household() AND kind = $1",
            )
            .bind(MOUNTED_JOB)
            .fetch_one(tx.conn())
            .await
            .unwrap();
            assert!(runs <= 1, "one run is enough");
            waiting.push(runs == 1);
        }
        waiting
    }

    #[tokio::test]
    async fn a_mount_that_is_switched_on_starts_a_run_in_its_household_only() {
        let on = serde_json::json!({"state": "ready", "background_reading": true});
        assert_eq!(woken_by(on).await, [true, false]);
    }

    #[tokio::test]
    async fn a_mount_that_a_scan_found_again_starts_a_run() {
        let back = serde_json::json!({"state": "ready", "scan": {}});
        assert_eq!(woken_by(back).await, [true, false]);
    }

    #[tokio::test]
    async fn a_mount_that_cannot_be_read_starts_no_run() {
        for (state, on) in [("ready", Some(false)), ("unavailable", Some(true))] {
            let data = serde_json::json!({"state": state, "background_reading": on});
            assert_eq!(woken_by(data).await, [false, false], "{state}");
        }
    }

    #[tokio::test]
    async fn a_rescan_reads_mounted_songs_in_their_own_run() {
        let home = Home::new().await;
        let file = home.readable(Uuid::now_v7()).await;
        home.run_all().await;

        let scope = TxScope::for_job(home.id, "music.rescan");
        let payload = crate::library::RescanPayload::default();
        crate::library::run(&home.world.music, &scope, payload).await;

        assert_eq!(home.world.jobs.of_kind(crate::index::INDEX_JOB).len(), 0);
        assert_eq!(home.world.jobs.of_kind(MOUNTED_JOB).len(), 1);
        let song = home.song(file).await;
        assert_eq!((song.0.as_str(), song.3), ("indexed", true));
    }

    /// Two people see a mounted song; then the access of one ends.
    #[tokio::test]
    async fn a_member_whose_access_ended_sees_no_mounted_song() {
        let home = Home::new().await;
        let db = home.db.db();
        let owner = common::member(db, home.id, "owner").await;
        let guest = common::member(db, home.id, "member").await;
        let file = home.readable(Uuid::now_v7()).await;
        home.run_all().await;
        let mut tx = common::begin(db, home.id).await;
        let track: Uuid = sqlx::query_scalar("SELECT id FROM m_music.tracks WHERE file_id = $1")
            .bind(file)
            .fetch_one(tx.conn())
            .await
            .unwrap();
        let views = |account: &stube_sdk::Principal| {
            TupleKey::new(
                ObjectRef::new("files/file", file),
                "viewer",
                SubjectRef::new("core/account", account.account_id().unwrap().uuid()),
            )
        };
        let source = TupleKey::new(
            ObjectRef::new("music/track", track),
            "source",
            SubjectRef::new("files/file", file),
        );
        let add = [source, views(&owner), views(&guest)].map(TupleWrite::permanent);
        common::engine()
            .write(&mut tx, &owner, &add, &[])
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let seen = async |who: &stube_sdk::Principal| {
            let mut tx = common::begin_as(db, &TxScope::from_principal(who).unwrap()).await;
            let status = crate::library::status(&home.world.music, &mut tx, who)
                .await
                .unwrap();
            (status.tracks, status.mounted.map(|songs| songs.total))
        };
        assert_eq!(
            seen(&guest).await,
            (1, None),
            "only admins see the progress"
        );

        let mut tx = common::begin(db, home.id).await;
        common::engine()
            .write(&mut tx, &owner, &[], &[views(&guest)])
            .await
            .unwrap();
        tx.commit().await.unwrap();

        assert_eq!(seen(&guest).await, (0, None));
        assert_eq!(seen(&owner).await, (1, Some(1)));
    }
}
