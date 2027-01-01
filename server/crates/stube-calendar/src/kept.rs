//! Deleted events, kept for 30 days so that a person can bring one back.
//!
//! A kept row is separate from `events`, so no read of the live events has to skip it. Its
//! calendar goes with the foreign key, and the deletion subscriber hides older rows from
//! people who could not see an added calendar when the event was deleted.

use crate::{Place, calendars::ADDED, database_error, import::MAX_EVENTS};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, OnceLock};
use stube_ical::{Point, Resource};
use stube_sdk::{
    BoxFuture, Contributions, Language, ModuleCtx, Problem, TxScope,
    collections::added::{DeletionTable, Deletions},
    db::sqlx::{self, types::Json},
    jobs::{ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    scope::HouseholdTx,
};
use uuid::Uuid;

/// Who saw an event that was deleted from an added calendar.
pub(crate) const DELETIONS: Deletions = Deletions::new(
    "calendar.deletions",
    ADDED,
    &[DeletionTable {
        table: "kept_events",
        collection: "calendar_id",
        time: "kept_at",
        people: "seen_by",
    }],
);

const PURGE: &str = "calendar.purge-deleted";
/// How many rows one purge transaction removes.
const BATCH: u64 = 500;
/// How many earlier versions of one event a calendar keeps.
const MOST_REPLACED: i64 = 20;

/// Why an event is in the kept table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reason {
    /// The event was removed from the calendar.
    Deleted,
    /// A write or restore replaced this earlier version.
    Replaced,
}

impl Reason {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Deleted => "deleted",
            Self::Replaced => "replaced",
        }
    }
}

/// What the list shows of an event without reading its payload.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Summary {
    /// Empty for an event without a title.
    pub(crate) name: String,
    /// A date for a whole day, else a UTC time as RFC 3339. Null when the start cannot be read.
    pub(crate) starts_at: Option<String>,
    /// The event could not be read, and `name` is a stand-in that the list replaces in the
    /// reader's language.
    #[serde(default)]
    pub(crate) unreadable: bool,
}

impl Summary {
    /// With the stand-in for an event that is unreadable or has no title in this language. The
    /// titles stay.
    pub(crate) fn said_in(mut self, language: Language) -> Self {
        let name = match (self.unreadable, language.is_german()) {
            (true, true) => "Nicht lesbarer Termin",
            (true, false) => UNREADABLE,
            (false, true) => "Ohne Titel",
            (false, false) => "Untitled",
        };
        if self.unreadable || self.name.is_empty() {
            name.clone_into(&mut self.name);
        }
        self
    }
}

const UNREADABLE: &str = "Unreadable event";

fn point_text(point: &Point) -> String {
    match point {
        Point::Day(day) => day.to_string(),
        Point::Time(clock, _) => format!("{}Z", clock.strftime("%Y-%m-%dT%H:%M:%S")),
    }
}

/// The name and day of an event as it is stored.
pub(crate) fn summary_of(source: &str) -> Json<Summary> {
    if Resource::parse(source).is_none() {
        return unreadable();
    }
    let name = stube_ical::words(source).map_or_default(|words| words.title.trim().to_owned());
    let starts_at = stube_ical::first_day(source).map(|(_, point)| point_text(&point));
    Json(Summary {
        name,
        starts_at,
        unreadable: false,
    })
}

/// A row whose payload could not be read, with the stand-in for its name.
pub(crate) fn unreadable() -> Json<Summary> {
    Json(Summary {
        name: UNREADABLE.to_owned(),
        starts_at: None,
        unreadable: true,
    })
}

/// The summary of a kept row: the stored one, else read from the payload when it was never
/// stored, else the stand-in for an event that cannot be read.
pub(crate) fn shown_summary(summary: Option<Json<Summary>>, payload: Option<&str>) -> Summary {
    summary
        .map(|Json(summary)| summary)
        .or_else(|| payload.map(|payload| summary_of(payload).0))
        .unwrap_or_else(|| unreadable().0)
}

/// The event as it was before it was removed, with the revision of the removal.
pub(crate) struct DeletedEvent {
    pub(crate) event_id: Option<Uuid>,
    pub(crate) href: String,
    pub(crate) uid: String,
    pub(crate) payload: String,
    pub(crate) revision: i64,
}

/// Keeps a deleted event or a replaced version beside its calendar and leaves the oldest rows
/// out once a limit is reached. Returns the event's ID and the revision for search.
///
/// # Errors
/// Propagates database and authorization failures, which roll the change back.
pub(crate) async fn keep(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    place: Place,
    reason: Reason,
    event: DeletedEvent,
) -> Result<(Option<Uuid>, i64), Problem> {
    let seen_by = DELETIONS.seen_by(ctx, tx, place.column()).await?;
    let DeletedEvent {
        event_id,
        href,
        uid,
        payload,
        revision,
    } = event;
    // The payload can be 1 MiB, so it is read away from the threads that answer requests.
    let (payload, summary) = tokio::task::spawn_blocking(move || {
        let summary = summary_of(&payload);
        (payload, summary)
    })
    .await
    .map_err(|_| Problem::core(stube_sdk::CoreProblem::Internal))?;
    sqlx::query(
        "INSERT INTO kept_events
           (household_id,id,calendar_id,event_id,href,uid,payload,summary,revision,reason,seen_by)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
    )
    .bind(tx.household().uuid())
    .bind(Uuid::now_v7())
    .bind(place.column())
    .bind(event_id)
    .bind(&href)
    .bind(&uid)
    .bind(&payload)
    .bind(&summary)
    .bind(revision)
    .bind(reason.as_str())
    .bind(seen_by)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    limit_calendar(tx, place).await?;
    if reason == Reason::Replaced {
        limit_replaced(tx, place, &uid).await?;
    }
    Ok((event_id, revision))
}

/// Turns what was deleted of an event into earlier versions of it, now that it is in the
/// calendar again as `live`. A list leaves out a deletion whose event is there, so nobody could
/// restore it. A deletion that says the same stays left out. Looks at the newest
/// [`MOST_REPLACED`], and `SKIP LOCKED` is for the same reason as in [`limit_calendar`].
///
/// # Errors
/// Fails on a database error.
pub(crate) async fn returned(
    tx: &mut HouseholdTx,
    place: Place,
    uid: &str,
    live: &str,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    let deleted: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT id,payload FROM kept_events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
           AND uid=$3 AND reason='deleted'
         ORDER BY id DESC LIMIT $4
         FOR UPDATE SKIP LOCKED",
    )
    .bind(household)
    .bind(place.column())
    .bind(uid)
    .bind(MOST_REPLACED)
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)?;
    if deleted.is_empty() {
        return Ok(());
    }
    let live = live.to_owned();
    let earlier: Vec<Uuid> = tokio::task::spawn_blocking(move || {
        let live = stube_ical::digest(&live);
        let differs = |(_, payload): &(Uuid, String)| stube_ical::digest(payload) != live;
        deleted
            .into_iter()
            .filter(differs)
            .map(|(id, _)| id)
            .collect()
    })
    .await
    .map_err(|_| Problem::core(stube_sdk::CoreProblem::Internal))?;
    if earlier.is_empty() {
        return Ok(());
    }
    sqlx::query("UPDATE kept_events SET reason='replaced' WHERE household_id=$1 AND id=ANY($2)")
        .bind(household)
        .bind(&earlier)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    limit_replaced(tx, place, uid).await
}

/// Drops the oldest rows above [`MAX_EVENTS`] in one calendar.
///
/// `Deletions::hide` updates kept rows in no fixed order, so waiting for two of them could
/// deadlock. `SKIP LOCKED` leaves a row that someone else holds to the next deletion. The rows
/// that stay are counted without a lock, because `FOR UPDATE` also locks what `OFFSET` skips.
async fn limit_calendar(tx: &mut HouseholdTx, place: Place) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "DELETE FROM kept_events
         WHERE household_id=$1 AND id IN (
           SELECT id FROM kept_events
           WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND id <= (
             SELECT id FROM kept_events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
             ORDER BY id DESC
             OFFSET $3 LIMIT 1
           )
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(household)
    .bind(place.column())
    .bind(MAX_EVENTS)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Drops the oldest replaced versions above [`MOST_REPLACED`] for one event in one calendar.
/// The rows that stay are counted without a lock; candidates are locked with `SKIP LOCKED` for
/// the same reason as [`limit_calendar`].
async fn limit_replaced(tx: &mut HouseholdTx, place: Place, uid: &str) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "DELETE FROM kept_events
         WHERE household_id=$1 AND reason='replaced' AND uid=$4 AND id IN (
           SELECT id FROM kept_events
           WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
             AND reason='replaced' AND uid=$4 AND id <= (
               SELECT id FROM kept_events
               WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
                 AND reason='replaced' AND uid=$4
               ORDER BY id DESC
               OFFSET $3 LIMIT 1
             )
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(household)
    .bind(place.column())
    .bind(MOST_REPLACED)
    .bind(uid)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Adds the subscriber that hides older rows from people whose access ended and the daily job
/// that removes rows older than 30 days.
pub(crate) fn contribute(contributions: &mut Contributions, context: Arc<OnceLock<ModuleCtx>>) {
    DELETIONS.contribute(contributions, context.clone());
    contributions.add(JobKind::new(PURGE, Arc::new(Purge(context))).max_attempts(5));
    // No other daily job runs at minute 51 of hour 4.
    contributions.add(RecurringJob::new(PURGE, PURGE, "51 4 * * *").per_household());
}

struct Purge(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Purge {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let code = |code| ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED);
            let retry = |reason| JobOutcome::Retry {
                after: None,
                code: code(reason),
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: code("wrong-scope"),
                };
            };
            match purge(ctx, &scope).await {
                Ok(()) => JobOutcome::Done,
                Err(problem) => {
                    tracing::warn!(?problem, "calendar.purge-deleted failed");
                    retry("purge")
                }
            }
        })
    }
}

/// Removes the household's kept events older than 30 days, a bounded batch per transaction.
async fn purge(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    loop {
        let mut tx = ctx.begin(scope).await?;
        let household = tx.household().uuid();
        // A row that the limit or `Deletions::hide` holds is skipped with `SKIP LOCKED`, so
        // this run never waits for one; the daily job removes it next time.
        let removed = sqlx::query(
            "DELETE FROM kept_events
             WHERE household_id=$1 AND id IN (
               SELECT id FROM kept_events
               WHERE household_id=$1 AND kept_at <= now() - interval '30 days'
               ORDER BY id
               LIMIT $2
               FOR UPDATE SKIP LOCKED
             )",
        )
        .bind(household)
        .bind(BATCH.cast_signed())
        .execute(tx.conn())
        .await
        .map_err(database_error)?
        .rows_affected();
        tx.commit().await?;
        if removed < BATCH {
            break;
        }
    }
    Ok(())
}
