//! Reads the photos and films in mounted folders, one at a time and behind uploads (files design D29).
//! The asset rows are the list of what is left, so a photo has no job of its own.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use stube_sdk::db::sqlx;
use stube_sdk::events::{DeliveryTx, EventEnvelope, EventHandler, EventSubscriber};
use stube_sdk::jobs::{
    EnqueueRequest, ErrorCode, JobCtx, JobError, JobHandler, JobKind, JobOutcome, JobPayload,
    RecurringJob,
};
use stube_sdk::scope::TxScope;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{BoxFuture, Contributions, HouseholdId, HouseholdTx, ModuleCtx, Problem};
use uuid::Uuid;

use crate::derive::{DeriveFailure, cancellation_requested};
use crate::extract::{permanent, retry};
use crate::intelligence::Hook;

/// The household job that reads the next photos from mounted folders.
pub(crate) const MOUNTED_JOB: &str = "photos.mounted";

/// A queue of its own, which the server works off one job at a time.
const QUEUE: &str = "photos-mounted";

/// Attempts after which a photo counts as unreadable until it changes.
const ATTEMPTS: i16 = 5;

/// The room a photo's previews need at the very most. With less, the reading waits.
const ROOM: u64 = 64 * 1024 * 1024;

/// A photo or film that waits to be read.
macro_rules! due {
    () => {
        "state = 'pending' AND origin = 'external' AND trashed_at IS NULL"
    };
}

/// Takes the next of one kind; see [`Run::claim`].
macro_rules! claim {
    ($kind:literal) => {
        concat!(
            "UPDATE m_photos.assets SET tried_at = now(), read_attempts = read_attempts + 1 \
             WHERE household_id = $1 AND id = ( \
               SELECT id FROM m_photos.assets WHERE household_id = $1 AND ",
            due!(),
            " AND kind = '",
            $kind,
            "' AND (tried_at IS NULL OR tried_at < $2) \
               ORDER BY tried_at NULLS FIRST, taken_local DESC, id LIMIT 1) \
             RETURNING id, content_version, CASE WHEN kind = 'video' THEN size END"
        )
    };
}

/// The job that reads an asset: its own, which ends with the asset, or the household's for
/// mounted folders, which goes on with the next.
#[derive(Clone, Copy)]
pub(crate) struct Lease<'a> {
    pub(crate) job: &'a JobCtx,
    pub(crate) mounted: bool,
}

impl<'a> Lease<'a> {
    pub(crate) const fn own(job: &'a JobCtx) -> Self {
        Self {
            job,
            mounted: false,
        }
    }

    /// The origin of the assets this job may read.
    pub(crate) const fn origin(self) -> &'static str {
        if self.mounted { "external" } else { "managed" }
    }

    /// Completes the asset's own job in `tx`.
    pub(crate) async fn complete_in(self, tx: &mut HouseholdTx) -> Result<(), JobError> {
        if self.mounted {
            return Ok(());
        }
        self.job.complete_in(tx).await
    }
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

/// A run that needs several jobs keeps its start, so that it tries each photo once.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
struct MountedPayload {
    /// When the run began; the first job of a run has none.
    #[serde(default, with = "stube_sdk::time::serde::rfc3339::option")]
    since: Option<OffsetDateTime>,
}

impl JobPayload for MountedPayload {
    const KIND: &'static str = MOUNTED_JOB;
}

/// Registers the job, what wakes it and the schedule that finds a disk which came back.
pub(crate) fn contribute(
    contributions: &mut Contributions,
    context: Arc<OnceLock<ModuleCtx>>,
    hook: &Hook,
) {
    contributions.add(
        JobKind::new(
            MOUNTED_JOB,
            Arc::new(MountedJob(Arc::clone(&context), hook.clone())),
        )
        .queue(QUEUE)
        .lease(Duration::from_secs(600))
        .max_attempts(5),
    );
    contributions.add(RecurringJob::new(MOUNTED_JOB, MOUNTED_JOB, "*/5 * * * *").per_household());
    contributions.add(EventSubscriber::new(
        "photos.mounts",
        ["dev.stube.files.mount.updated"],
        Arc::new(MountHandler(context)),
    ));
}

#[derive(Debug)]
struct MountHandler(Arc<OnceLock<ModuleCtx>>);

impl EventHandler for MountHandler {
    /// Starts a run for a mount that may be read now: switched on, or found by a scan.
    fn handle<'a>(
        &'a self,
        delivery: &'a mut DeliveryTx,
        event: &'a EventEnvelope,
    ) -> BoxFuture<'a, Result<(), ErrorCode>> {
        Box::pin(async move {
            let ctx = self.0.get().ok_or_else(|| code("not-ready"))?;
            let tx = delivery.household_tx().ok_or_else(|| code("wrong-scope"))?;
            let switched_off = event.data["background_reading"] == false;
            if switched_off || event.data["state"] == "unavailable" {
                return Ok(());
            }
            enqueue(ctx, tx).await
        })
    }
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
    let request = EnqueueRequest::typed(&payload)
        .map_err(|_| ErrorCode::PAYLOAD_INVALID)?
        .dedup_key("mounted");
    ctx.jobs()
        .map_err(|_| code("jobs-unavailable"))?
        .enqueue(tx, request)
        .await
        .map(|_| ())
        .map_err(|_| code("mounted-enqueue"))
}

/// How many photos and films in mounted folders the household has, and how many of them wait.
pub(crate) async fn progress(tx: &mut HouseholdTx) -> Result<(i64, i64), Problem> {
    sqlx::query_as(concat!(
        "SELECT count(*), count(*) FILTER (WHERE ",
        due!(),
        ") FROM m_photos.assets \
         WHERE household_id = $1 AND origin = 'external' AND trashed_at IS NULL"
    ))
    .bind(tx.household())
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))
}

/// The households whose last run stopped because the disk or their quota is nearly full.
static WITHOUT_ROOM: Mutex<BTreeSet<HouseholdId>> = Mutex::new(BTreeSet::new());

/// Whether the reading waits for room. After a restart the next run says so again.
pub(crate) fn waits_for_room(household: HouseholdId) -> bool {
    WITHOUT_ROOM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(&household)
}

struct MountedJob(Arc<OnceLock<ModuleCtx>>, Hook);

impl JobHandler for MountedJob {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let (context, hook) = (self.0.clone(), self.1.clone());
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<MountedPayload>(&payload) else {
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
            let run = Run {
                ctx,
                job: &job,
                scope,
                hook,
            };
            run.share(payload, SHARE).await
        })
    }
}

struct Run<'a> {
    ctx: &'a ModuleCtx,
    job: &'a JobCtx,
    scope: TxScope,
    hook: Hook,
}

/// Why a run cannot go on, as text for the log.
type Broken = String;

/// How the turn of one photo ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    /// Its preview is stored, or the photo has changed or gone.
    Over,
    /// The disk gave no answer, or the admins switched the reading off.
    DiskAway,
    /// Something else is in the way, not the photo: it keeps its attempts.
    NotNow,
    /// Stube's own storage takes no previews, so reading further photos would be for nothing.
    StorageAway,
    /// Reading it failed; it has further attempts.
    Failed,
}

impl Run<'_> {
    async fn share(&self, payload: MountedPayload, share: Share) -> JobOutcome {
        match self.read_share(payload, share).await {
            Ok(()) => JobOutcome::Done,
            Err(error) => {
                tracing::warn!(%error, "Photos could not work through its mounted photos");
                retry("database")
            }
        }
    }

    async fn read_share(&self, payload: MountedPayload, share: Share) -> Result<(), Broken> {
        let started = Instant::now();
        let since = match payload.since {
            Some(since) => since,
            None => self.now().await?,
        };
        let mut files = 0;
        self.give_up().await?;
        let more = loop {
            if cancellation_requested(self.job) {
                break false;
            }
            if files == share.files || started.elapsed() >= share.time {
                break true;
            }
            // The schedule asks again, so the reading goes on by itself when there is room, and
            // when the storage takes previews again.
            if !self.has_room().await? {
                break false;
            }
            let Some(asset) = self.claim(since).await? else {
                break false;
            };
            files += 1;
            if !self.fits(asset) {
                self.not_counted(asset.id).await?;
                continue;
            }
            match self.read(asset).await? {
                Turn::Over => {}
                Turn::DiskAway => self.skip_folder(asset).await?,
                Turn::NotNow => self.not_counted(asset.id).await?,
                Turn::StorageAway => {
                    self.not_counted(asset.id).await?;
                    break false;
                }
                Turn::Failed => self.give_up().await?,
            }
        };
        if more {
            let mut tx = self.begin().await?;
            let next = MountedPayload { since: Some(since) };
            enqueue_from(self.ctx, &mut tx, next).await.map_err(debug)?;
            tx.commit().await.map_err(debug)?;
        }
        Ok(())
    }

    /// Whether the previews of one more photo fit without the room kept for uploads. Notes
    /// the answer for [`waits_for_room`].
    async fn has_room(&self) -> Result<bool, Broken> {
        let blobs = self.ctx.blobs().map_err(debug)?;
        let space = blobs.space(&self.scope).await.map_err(debug)?;
        let room = space.is_none_or(|space| space.available >= ROOM);
        let household = self.scope.household();
        let mut without = WITHOUT_ROOM.lock().unwrap_or_else(PoisonError::into_inner);
        if room {
            without.remove(&household);
        } else {
            without.insert(household);
        }
        Ok(room)
    }

    /// Whether the copy of a film that its preview is made from fits into the free scratch
    /// space now. One that never fits is read, and fails as an uploaded one does.
    fn fits(&self, asset: Claimed) -> bool {
        let (Some(film), Ok(scratch)) = (asset.film, self.ctx.scratch()) else {
            return true;
        };
        let usage = scratch.usage();
        film > usage.quota || usage.used.saturating_add(film) <= usage.quota
    }

    /// Reads date, place and camera of `asset`, then makes its previews.
    async fn read(&self, asset: Claimed) -> Result<Turn, Broken> {
        let lease = Lease {
            job: self.job,
            mounted: true,
        };
        let extracted = crate::extract::extract(
            self.ctx,
            lease,
            self.scope.clone(),
            asset.id,
            asset.content_version,
            None,
        )
        .await;
        let failure = match extracted {
            Ok(None) => return Ok(Turn::Over),
            Ok(Some(payload)) => {
                let hook = self.hook.as_deref();
                match Box::pin(crate::derive::derive(
                    self.ctx,
                    lease,
                    &self.scope,
                    payload,
                    hook,
                ))
                .await
                {
                    Ok(()) => return Ok(Turn::Over),
                    Err(DeriveFailure::Permanent(_)) if cancellation_requested(self.job) => {
                        "cancelled"
                    }
                    Err(DeriveFailure::Permanent(code)) => {
                        crate::derive::fail_asset(self.ctx, &self.scope, payload, code)
                            .await
                            .map_err(|()| "database".to_owned())?;
                        return Ok(Turn::Over);
                    }
                    Err(DeriveFailure::Retry(code)) => code,
                }
            }
            Err(JobOutcome::Retry { code, .. } | JobOutcome::Permanent { code }) => {
                return turn(code.as_str(), asset.id);
            }
            Err(outcome) => return Err(debug(outcome)),
        };
        turn(failure, asset.id)
    }

    async fn now(&self) -> Result<OffsetDateTime, Broken> {
        let mut tx = self.begin().await?;
        sqlx::query_scalar("SELECT now()")
            .fetch_one(tx.conn())
            .await
            .map_err(debug)
    }

    /// Takes the photo that waits longest for its turn, new ones first and of those the latest
    /// picture, which the timeline shows first. Films come after all photos, as each can take
    /// minutes. It counts the attempt: a read that takes the server down with it has then
    /// counted too.
    async fn claim(&self, since: OffsetDateTime) -> Result<Option<Claimed>, Broken> {
        let mut tx = self.begin().await?;
        let mut claimed: Option<(Uuid, i64, Option<i64>)> = None;
        for next in [claim!("photo"), claim!("video")] {
            claimed = sqlx::query_as(next)
                .bind(tx.household())
                .bind(since)
                .fetch_optional(tx.conn())
                .await
                .map_err(debug)?;
            if claimed.is_some() {
                break;
            }
        }
        tx.commit().await.map_err(debug)?;
        Ok(claimed.map(|(id, content_version, film)| Claimed {
            id,
            content_version,
            film: film.and_then(|size| u64::try_from(size).ok()),
        }))
    }

    /// Puts a folder whose disk gave no answer behind all others. That was no attempt.
    async fn skip_folder(&self, asset: Claimed) -> Result<(), Broken> {
        self.not_counted(asset.id).await?;
        let mut tx = self.begin().await?;
        sqlx::query(concat!(
            "UPDATE m_photos.assets SET tried_at = now() \
             WHERE household_id = $1 AND (space_id, folder_path) IN ( \
               SELECT space_id, folder_path FROM m_photos.assets \
               WHERE household_id = $1 AND id = $2) AND ",
            due!()
        ))
        .bind(tx.household())
        .bind(asset.id)
        .execute(tx.conn())
        .await
        .map_err(debug)?;
        tx.commit().await.map_err(debug)
    }

    /// Takes back the attempt that [`Self::claim`] counted.
    async fn not_counted(&self, asset: Uuid) -> Result<(), Broken> {
        let mut tx = self.begin().await?;
        sqlx::query(
            "UPDATE m_photos.assets SET read_attempts = greatest(read_attempts - 1, 0) \
             WHERE household_id = $1 AND id = $2",
        )
        .bind(tx.household())
        .bind(asset)
        .execute(tx.conn())
        .await
        .map_err(debug)?;
        tx.commit().await.map_err(debug)
    }

    /// Ends the turn of photos whose last attempt failed.
    async fn give_up(&self) -> Result<(), Broken> {
        let mut tx = self.begin().await?;
        sqlx::query(concat!(
            "UPDATE m_photos.assets SET state = 'failed', error_code = 'content-read-failed', \
               read_attempts = 0, revision = revision + 1, updated_at = now() \
             WHERE household_id = $1 AND read_attempts >= $2 AND ",
            due!()
        ))
        .bind(tx.household())
        .bind(ATTEMPTS)
        .execute(tx.conn())
        .await
        .map_err(debug)?;
        tx.commit().await.map_err(debug)
    }

    async fn begin(&self) -> Result<HouseholdTx, Broken> {
        self.ctx.begin(&self.scope).await.map_err(debug)
    }
}

/// A photo or film whose turn it is.
#[derive(Debug, Clone, Copy)]
struct Claimed {
    id: Uuid,
    content_version: i64,
    /// The size of a film.
    film: Option<u64>,
}

/// What a failure with `code` means for the photo `asset`.
fn turn(code: &str, asset: Uuid) -> Result<Turn, Broken> {
    let turn = match code {
        "database" => return Err(code.to_owned()),
        "source-unavailable" | "content-unavailable" => Turn::DiskAway,
        "blob-put" | "blobs-unavailable" => Turn::StorageAway,
        "cancelled" => Turn::NotNow,
        scratch if scratch.starts_with("scratch-") => Turn::NotNow,
        _ => Turn::Failed,
    };
    tracing::info!(code, %asset, ?turn, "a mounted photo was not read");
    Ok(turn)
}

fn debug(error: impl std::fmt::Debug) -> Broken {
    format!("{error:?}")
}

fn code(slug: &'static str) -> ErrorCode {
    ErrorCode::new(slug).unwrap_or(ErrorCode::PANICKED)
}

#[cfg(test)]
mod tests;
