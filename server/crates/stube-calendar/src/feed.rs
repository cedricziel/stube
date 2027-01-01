//! Reading a subscribed calendar feed in the background, and storing what changed.
//!
//! The address is opened and the request is sent outside any transaction. A short
//! transaction before it and one after it check the subscription, its `attempt` and the
//! owner's access, locking the calendar and subscription rows. Only the final transaction
//! stores the result and takes the event lock.
use crate::{
    Place,
    calendars::CalendarKind,
    database_error,
    import::{self, Known, Slot, Source},
    search,
    subscriptions::{self, SubscriptionProblem},
};
use serde::Deserialize;
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_ical::{BadFile, Budget, CalendarFile, Span, digest, without_alarms};
use stube_sdk::{
    AccountId, BoxFuture, Contributions, CoreProblem, EgressError, HouseholdTx, ModuleCtx,
    OutboundRequest, Problem, TxScope,
    db::sqlx,
    jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome, RecurringJob},
    time::OffsetDateTime,
};
use uuid::Uuid;

pub(crate) const FEED_JOB: &str = "calendar.feed";
pub(crate) const FEEDS_JOB: &str = "calendar.feeds";
pub(crate) const QUEUE: &str = "calendar-feeds";
/// The feed's own limits, which the shared client also enforces.
const MAX_FEED_BYTES: usize = 5 << 20;
const MAX_FEED_EVENTS: usize = 5_000;
const TIMEOUT: Duration = Duration::from_secs(10);
/// The work of one step: reading the file, or comparing it with the calendar.
const WORK: Duration = Duration::from_secs(20);
const MAX_STORED: usize = 256 << 20;

/// Only the calendar's ID is in the payload; the address stays in its sealed column.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FeedPayload {
    calendar: Uuid,
}

/// What the feed of one calendar asks of a job.
pub(crate) async fn ask(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    calendar: Uuid,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "UPDATE subscriptions SET attempted_at=clock_timestamp()
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    let jobs = ctx.jobs().map_err(|e| Problem::internal(&e))?;
    let payload = serde_json::json!({"calendar": calendar}).to_string();
    let request = EnqueueRequest::new(FEED_JOB, payload).dedup_key(format!("immediate:{calendar}"));
    jobs.enqueue(tx, request)
        .await
        .map(|_| ())
        .map_err(|e| Problem::internal(&e))
}

pub(crate) fn contribute(c: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
    c.add(
        JobKind::new(
            FEED_JOB,
            Arc::new(Feed {
                ctx: ctx.clone(),
                slots: Arc::new(tokio::sync::Semaphore::new(1)),
            }),
        )
        .queue(QUEUE)
        .lease(Duration::from_secs(120))
        .max_attempts(3),
    );
    c.add(
        JobKind::new(FEEDS_JOB, Arc::new(Feeds(ctx)))
            .lease(Duration::from_secs(60))
            .max_attempts(3),
    );
    c.add(RecurringJob::new(FEEDS_JOB, FEEDS_JOB, "0 * * * *").per_household());
}

struct Feed {
    ctx: Arc<OnceLock<ModuleCtx>>,
    /// One feed is parsed and stored at a time in this process.
    slots: Arc<tokio::sync::Semaphore>,
}

fn retry(code: &'static str) -> JobOutcome {
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new(code).unwrap_or(ErrorCode::PANICKED),
    }
}

impl JobHandler for Feed {
    fn run(&self, job: JobCtx, payload: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.ctx.clone();
        let slots = Arc::clone(&self.slots);
        Box::pin(async move {
            let Ok(payload) = serde_json::from_str::<FeedPayload>(&payload) else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            match read(ctx, &slots, &job, &scope, payload.calendar).await {
                Ok(()) => JobOutcome::Done,
                Err(_) => retry("calendar-feed"),
            }
        })
    }
}

struct Started {
    attempt: Uuid,
    sealed: Vec<u8>,
}

type ReadRow = (
    Option<Vec<u8>>,
    Option<Uuid>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);
type CurrentRow = (
    Option<Uuid>,
    Option<Vec<u8>>,
    Option<Uuid>,
    Option<OffsetDateTime>,
    Option<OffsetDateTime>,
);

/// One event chosen from the parsed file.
struct Estored {
    uid: String,
    digest: [u8; 32],
    span: Option<Span>,
    /// Its place in [`Prepared::file`]'s events.
    index: usize,
}

struct Prepared {
    file: CalendarFile,
    entries: Vec<Estored>,
    /// UIDs whose stored copy stays although the event could not be read this time.
    stays: HashSet<String>,
    skipped: usize,
    withheld: usize,
    /// Whether the file had any event part at all, private ones included.
    has_events: bool,
}

impl Prepared {
    fn keep_uids(&self) -> Vec<String> {
        let mut keep: HashSet<String> =
            self.entries.iter().map(|entry| entry.uid.clone()).collect();
        keep.extend(self.stays.iter().cloned());
        keep.into_iter().collect()
    }
}

impl Source for Prepared {
    fn event_count(&self) -> usize {
        self.entries.len()
    }

    fn uid(&self, index: usize) -> &str {
        &self.entries[index].uid
    }

    fn digest(&self, index: usize) -> [u8; 32] {
        self.entries[index].digest
    }

    fn span(&self, index: usize) -> Option<Span> {
        self.entries[index].span
    }

    fn is_private(&self, _: usize) -> bool {
        false
    }

    fn text(&self, index: usize) -> String {
        let event = &self.file.events()[self.entries[index].index];
        without_alarms(&self.file.resource(event)).unwrap_or_default()
    }
}

struct Done {
    prepared: Prepared,
    slot: Slot,
}

enum Answered {
    /// There was no complete answer, so the stored server stays.
    Unchanged,
    /// The server of the address answered, so the stored server is cleared.
    Same,
    /// Another server answered; its sealed name replaces the stored one.
    Other(Vec<u8>),
}

struct Outcome {
    result: Result<Done, SubscriptionProblem>,
    answered: Answered,
}

enum Fetched {
    Answer {
        status: u16,
        body: Vec<u8>,
        host: String,
    },
    Refused(SubscriptionProblem),
}

async fn read(
    ctx: &ModuleCtx,
    slots: &Arc<tokio::sync::Semaphore>,
    job: &JobCtx,
    scope: &TxScope,
    calendar: Uuid,
) -> Result<(), Problem> {
    if !ctx
        .household_modules()
        .is_enabled(scope.household(), "calendar")
        .await?
    {
        return Ok(());
    }
    let mut tx = ctx.begin(scope).await?;
    let Some(start) = begin_read(ctx, &mut tx, calendar).await? else {
        tx.commit().await?;
        return Ok(());
    };
    tx.commit().await?;

    let household = scope.household().uuid();
    let outcome = match subscriptions::open_address(ctx, household, calendar, &start.sealed) {
        Err(_) => Outcome {
            result: Err(SubscriptionProblem::Sealed),
            answered: Answered::Unchanged,
        },
        Ok(address) => match fetch(ctx, &address).await {
            Fetched::Refused(problem) => Outcome {
                result: Err(problem),
                answered: Answered::Unchanged,
            },
            Fetched::Answer { status, body, host } => {
                let answered =
                    match subscriptions::answered_by(ctx, household, calendar, &address, &host)? {
                        Some(sealed) => Answered::Other(sealed),
                        None => Answered::Same,
                    };
                if (200..300).contains(&status) {
                    let permit = Arc::clone(slots)
                        .acquire_owned()
                        .await
                        .map_err(|_| Problem::core(CoreProblem::Internal))?;
                    let slot: Slot = Arc::new(permit);
                    let held = Arc::clone(&slot);
                    let parsed = tokio::task::spawn_blocking(move || {
                        let _held = held;
                        parse_feed(body)
                    })
                    .await
                    .map_err(|_| Problem::core(CoreProblem::Internal))?;
                    match parsed {
                        Ok(prepared) => Outcome {
                            result: Ok(Done { prepared, slot }),
                            answered,
                        },
                        Err(problem) => Outcome {
                            result: Err(problem),
                            answered,
                        },
                    }
                } else {
                    Outcome {
                        result: Err(SubscriptionProblem::Answer),
                        answered,
                    }
                }
            }
        },
    };
    finish(ctx, job, scope, calendar, start.attempt, outcome).await
}

/// Checks the subscription and the owner's access, and writes this read's `attempt`.
async fn begin_read(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    calendar: Uuid,
) -> Result<Option<Started>, Problem> {
    let household = tx.household().uuid();
    let row: Option<ReadRow> = sqlx::query_as(
        "SELECT s.address,c.account_id,c.deleted_at,c.left_at
             FROM subscriptions s
             JOIN calendars c ON c.household_id=s.household_id AND c.id=s.calendar_id
             WHERE s.household_id=$1 AND s.calendar_id=$2
             FOR UPDATE OF c,s",
    )
    .bind(household)
    .bind(calendar)
    .fetch_optional(tx.conn())
    .await
    .map_err(database_error)?;
    let Some((Some(sealed), Some(owner), None, None)) = row else {
        return Ok(None);
    };
    if !owner_may_read(ctx, tx, owner, calendar).await? {
        return Ok(None);
    }
    let attempt = Uuid::now_v7();
    sqlx::query(
        "UPDATE subscriptions SET attempt=$3,attempted_at=now()
         WHERE household_id=$1 AND calendar_id=$2",
    )
    .bind(household)
    .bind(calendar)
    .bind(attempt)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(Some(Started { attempt, sealed }))
}

/// Whether the owner is still a member who can view this calendar now.
async fn owner_may_read(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    owner: Uuid,
    calendar: Uuid,
) -> Result<bool, Problem> {
    let Ok(account) = AccountId::from_uuid(owner) else {
        return Ok(false);
    };
    let place = Place::new(calendar, CalendarKind::Added, false);
    let held = ctx
        .authz()?
        .check_batch_as(tx, account, "view", &[place.object()])
        .await?;
    Ok(held == [true])
}

async fn fetch(ctx: &ModuleCtx, address: &str) -> Fetched {
    let Ok(outbound) = ctx.http_outbound() else {
        return Fetched::Refused(SubscriptionProblem::Unreachable);
    };
    let mut request = OutboundRequest::get(address.to_owned(), "text/calendar");
    request.timeout = Some(TIMEOUT);
    request.max_response_bytes = Some(MAX_FEED_BYTES as u64);
    match outbound.send(request).await {
        Ok(response) => Fetched::Answer {
            status: response.status,
            body: response.body.to_vec(),
            host: response.host,
        },
        Err(error) => Fetched::Refused(match error {
            EgressError::DestinationNotAllowed(_) | EgressError::TooManyRedirects => {
                SubscriptionProblem::Address
            }
            EgressError::ResponseTooLarge => SubscriptionProblem::TooLarge,
            EgressError::UpstreamFailed | EgressError::UpstreamTimeout => {
                SubscriptionProblem::Unreachable
            }
            _ => SubscriptionProblem::Unreachable,
        }),
    }
}

/// Reads the feed, checking privacy, structure and IDs in that order before anything else.
fn parse_feed(bytes: Vec<u8>) -> Result<Prepared, SubscriptionProblem> {
    if bytes.len() > MAX_FEED_BYTES {
        return Err(SubscriptionProblem::TooLarge);
    }
    let mut budget = Budget::new(WORK, MAX_STORED);
    let file = CalendarFile::read(bytes, &mut budget).map_err(|bad| match bad {
        BadFile::NotCalendar => SubscriptionProblem::NotCalendar,
        BadFile::CutShort { private: true } => SubscriptionProblem::Private,
        BadFile::CutShort { private: false } => SubscriptionProblem::Damaged,
        BadFile::TooLarge | BadFile::TooMuchWork => SubscriptionProblem::TooLarge,
    })?;
    if file.private_is_unclear() {
        return Err(SubscriptionProblem::Private);
    }
    if file.structure_is_damaged() {
        return Err(SubscriptionProblem::Damaged);
    }
    for event in file.events() {
        if event.usable_uid().is_none() {
            return Err(SubscriptionProblem::NoUid);
        }
    }
    for part in file.left_out() {
        if part.event && part.uid.is_none() {
            return Err(SubscriptionProblem::NoUid);
        }
    }
    let total_events =
        file.events().len() + file.left_out().iter().filter(|part| part.event).count();
    if total_events > MAX_FEED_EVENTS {
        return Err(SubscriptionProblem::TooLarge);
    }

    let mut private_uids = HashSet::new();
    for event in file.events() {
        if event.is_private()
            && let Some(uid) = event.usable_uid()
        {
            private_uids.insert(uid.to_owned());
        }
    }
    for part in file.left_out() {
        if part.event
            && part.private
            && let Some(uid) = &part.uid
        {
            private_uids.insert(uid.clone());
        }
    }
    let withheld = private_uids.len();

    let mut work = Budget::new(WORK, usize::MAX);
    let (entries, stays, skipped) = collect_entries(&file, &private_uids, &mut work)?;
    Ok(Prepared {
        file,
        entries,
        stays,
        skipped,
        withheld,
        has_events: total_events > 0,
    })
}

/// Builds the digests of the events that can be stored, bounded by `work` too.
fn collect_entries(
    file: &CalendarFile,
    private_uids: &HashSet<String>,
    work: &mut Budget,
) -> Result<(Vec<Estored>, HashSet<String>, usize), SubscriptionProblem> {
    let mut entries = Vec::new();
    let mut stays = HashSet::new();
    let mut skipped = 0_usize;
    for (index, event) in file.events().iter().enumerate() {
        let Some(uid) = event.usable_uid() else {
            return Err(SubscriptionProblem::NoUid);
        };
        if event.is_private() || private_uids.contains(uid) {
            continue;
        }
        if event.has_line_fault() {
            skipped += 1;
            stays.insert(uid.to_owned());
            continue;
        }
        let source = file.resource(event);
        if !work.take(&source) {
            return Err(SubscriptionProblem::TooLarge);
        }
        let Some(text) = without_alarms(&source) else {
            skipped += 1;
            stays.insert(uid.to_owned());
            continue;
        };
        entries.push(Estored {
            uid: uid.to_owned(),
            digest: digest(&text),
            span: event.span(),
            index,
        });
    }
    for part in file.left_out() {
        if !part.event {
            continue;
        }
        if part.private
            || part
                .uid
                .as_deref()
                .is_some_and(|uid| private_uids.contains(uid))
        {
            continue;
        }
        skipped += 1;
        if let Some(uid) = &part.uid {
            stays.insert(uid.clone());
        }
    }
    Ok((entries, stays, skipped))
}

async fn finish(
    ctx: &ModuleCtx,
    job: &JobCtx,
    scope: &TxScope,
    calendar: Uuid,
    attempt: Uuid,
    outcome: Outcome,
) -> Result<(), Problem> {
    let module_on = ctx
        .household_modules()
        .is_enabled(scope.household(), "calendar")
        .await?;
    let mut tx = ctx.begin(scope).await?;
    if !still_current(ctx, &mut tx, calendar, attempt, module_on).await? {
        return Ok(());
    }
    let place = Place::new(calendar, CalendarKind::Added, false);
    let Outcome { result, answered } = outcome;
    if !matches!(answered, Answered::Unchanged) {
        let household = tx.household().uuid();
        let sealed: Option<&[u8]> = match &answered {
            Answered::Other(sealed) => Some(sealed),
            Answered::Same | Answered::Unchanged => None,
        };
        sqlx::query(
            "UPDATE subscriptions SET answered_by=$3
             WHERE household_id=$1 AND calendar_id=$2 AND attempt=$4",
        )
        .bind(household)
        .bind(calendar)
        .bind(sealed)
        .bind(attempt)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    }
    let empty = matches!(&result, Ok(done) if !done.prepared.has_events);
    let result = if empty {
        let household = tx.household().uuid();
        let stored: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM events
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2",
        )
        .bind(household)
        .bind(place.column())
        .fetch_one(tx.conn())
        .await
        .map_err(database_error)?;
        match result {
            Ok(done) if stored > 0 => {
                drop(done.slot);
                Err(SubscriptionProblem::Empty)
            }
            other => other,
        }
    } else {
        result
    };
    match result {
        Ok(done) => {
            if let Some(problem) =
                store_success(ctx, &mut tx, place, attempt, done.prepared, &done.slot).await?
            {
                store_failure(&mut tx, place, attempt, problem).await?;
            }
        }
        Err(problem) => {
            store_failure(&mut tx, place, attempt, problem).await?;
        }
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|e| Problem::internal(&e))?;
    tx.commit().await
}

/// Checks again that this read is still the subscription's own and that its owner may
/// read the calendar.
async fn still_current(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    calendar: Uuid,
    attempt: Uuid,
    module_on: bool,
) -> Result<bool, Problem> {
    if !module_on {
        return Ok(false);
    }
    let household = tx.household().uuid();
    let row: Option<CurrentRow> = sqlx::query_as(
        "SELECT s.attempt,s.address,c.account_id,c.deleted_at,c.left_at
         FROM subscriptions s
         JOIN calendars c ON c.household_id=s.household_id AND c.id=s.calendar_id
         WHERE s.household_id=$1 AND s.calendar_id=$2
         FOR UPDATE OF c,s",
    )
    .bind(household)
    .bind(calendar)
    .fetch_optional(tx.conn())
    .await
    .map_err(database_error)?;
    let Some((Some(current), Some(_), Some(owner), None, None)) = row else {
        return Ok(false);
    };
    if current != attempt {
        return Ok(false);
    }
    owner_may_read(ctx, tx, owner, calendar).await
}

async fn store_success(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    place: Place,
    attempt: Uuid,
    prepared: Prepared,
    slot: &Slot,
) -> Result<Option<SubscriptionProblem>, Problem> {
    let household = tx.household().uuid();
    let calendar = place.id();
    crate::lock_events(tx, place).await?;
    let source = Arc::new(prepared);
    let plan = match import::compare(tx, place, &source, false, true, slot).await {
        Ok(plan) => plan,
        Err(error) => match compare_error(error) {
            Ok(problem) => return Ok(Some(problem)),
            Err(error) => return Err(error),
        },
    };
    import::room(tx, place, plan.new.len()).await?;
    let search_changed = !plan.new.is_empty() || !plan.different.is_empty();
    let new: Vec<Known> = plan
        .new
        .into_iter()
        .map(|index| Known {
            id: Uuid::now_v7(),
            etag: Uuid::nil(),
            index,
        })
        .collect();
    import::write(tx, place, &source, new, true, slot).await?;
    import::write(tx, place, &source, plan.different, false, slot).await?;
    let removed: Vec<(Uuid, i64)> = sqlx::query_as(
        "DELETE FROM events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
           AND NOT (uid = ANY($3))
         RETURNING id,core.next_version(revision)",
    )
    .bind(household)
    .bind(place.column())
    .bind(source.keep_uids())
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)?;
    for (id, revision) in removed {
        search::unfound(ctx, tx, id, revision).await?;
    }
    if search_changed {
        search::search_later(ctx, tx).await?;
    }
    let skipped = i32::try_from(source.skipped).unwrap_or(i32::MAX);
    let withheld = i32::try_from(source.withheld).unwrap_or(i32::MAX);
    sqlx::query(
        "UPDATE subscriptions SET refreshed_at=now(),problem=NULL,skipped=$3,withheld=$4
         WHERE household_id=$1 AND calendar_id=$2 AND attempt=$5",
    )
    .bind(household)
    .bind(calendar)
    .bind(skipped)
    .bind(withheld)
    .bind(attempt)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(None)
}

/// When comparing ran out of work, the feed is too large and is stored as a failure, not
/// retried. Every other error is a database failure and retries.
fn compare_error(error: Problem) -> Result<SubscriptionProblem, Problem> {
    if error.type_uri() == CoreProblem::PayloadTooLarge.type_uri() {
        Ok(SubscriptionProblem::TooLarge)
    } else {
        Err(error)
    }
}

async fn store_failure(
    tx: &mut HouseholdTx,
    place: Place,
    attempt: Uuid,
    problem: SubscriptionProblem,
) -> Result<(), Problem> {
    let household = tx.household().uuid();
    sqlx::query(
        "UPDATE subscriptions SET problem=$3
         WHERE household_id=$1 AND calendar_id=$2 AND attempt=$4",
    )
    .bind(household)
    .bind(place.id())
    .bind(problem.as_str())
    .bind(attempt)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

/// Queues one read of each due subscription an hour, at a minute that follows from its
/// calendar's ID.
struct Feeds(Arc<OnceLock<ModuleCtx>>);

impl JobHandler for Feeds {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let context = self.0.clone();
        Box::pin(async move {
            let Some(ctx) = context.get() else {
                return retry("not-ready");
            };
            let Some(scope) = job.scope() else {
                return JobOutcome::Permanent {
                    code: ErrorCode::PAYLOAD_INVALID,
                };
            };
            match ask_due(ctx, &job, &scope).await {
                Ok(()) => JobOutcome::Done,
                Err(_) => retry("calendar-feeds"),
            }
        })
    }
}

async fn ask_due(ctx: &ModuleCtx, job: &JobCtx, scope: &TxScope) -> Result<(), Problem> {
    let mut tx = ctx.begin(scope).await?;
    let household = tx.household().uuid();
    sqlx::query(
        "DELETE FROM subscription_requests
         WHERE household_id=$1 AND asked_at <= clock_timestamp() - interval '60 minutes'",
    )
    .bind(household)
    .execute(tx.conn())
    .await
    .map_err(database_error)?;
    let due: Vec<Uuid> = sqlx::query_scalar(
        "SELECT s.calendar_id
         FROM subscriptions s
         JOIN calendars c ON c.household_id=s.household_id AND c.id=s.calendar_id
         WHERE s.household_id=$1 AND s.address IS NOT NULL
           AND c.deleted_at IS NULL AND c.left_at IS NULL
         ORDER BY s.calendar_id",
    )
    .bind(household)
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)?;
    let jobs = ctx.jobs().map_err(|e| Problem::internal(&e))?;
    for calendar in due {
        let minute = minute_of(calendar);
        let run_at: OffsetDateTime =
            sqlx::query_scalar("SELECT date_trunc('hour',now()) + make_interval(mins => $1)")
                .bind(minute)
                .fetch_one(tx.conn())
                .await
                .map_err(database_error)?;
        let payload = serde_json::json!({"calendar": calendar}).to_string();
        let request = EnqueueRequest::new(FEED_JOB, payload)
            .run_at(run_at)
            .dedup_key(format!("hourly:{calendar}"));
        jobs.enqueue(&mut tx, request)
            .await
            .map_err(|e| Problem::internal(&e))?;
    }
    job.complete_in(&mut tx)
        .await
        .map_err(|e| Problem::internal(&e))?;
    tx.commit().await
}

/// The minute of the hour at which a feed is read, chosen from its calendar's ID.
pub(crate) fn minute_of(calendar: Uuid) -> i32 {
    let bytes = calendar.as_bytes();
    i32::from(u16::from_be_bytes([bytes[14], bytes[15]]) % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_loop_runs_out_of_time() {
        let source = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a@example\r\n\
                      DTSTAMP:20270101T000000Z\r\nDTSTART:20270323T090000Z\r\n\
                      DTEND:20270323T100000Z\r\nSUMMARY:A\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let mut budget = Budget::new(Duration::from_secs(20), MAX_STORED);
        let file = CalendarFile::read(source.as_bytes().to_vec(), &mut budget).unwrap();
        let mut late = Budget::new(Duration::ZERO, usize::MAX);
        let private = HashSet::new();
        assert!(matches!(
            collect_entries(&file, &private, &mut late),
            Err(SubscriptionProblem::TooLarge)
        ));
    }

    #[test]
    fn compare_too_large_is_not_retried() {
        let too_large = Problem::core(CoreProblem::PayloadTooLarge);
        assert_eq!(
            compare_error(too_large).unwrap(),
            SubscriptionProblem::TooLarge
        );
        let internal = Problem::core(CoreProblem::Internal);
        assert!(compare_error(internal).is_err());
    }
}
