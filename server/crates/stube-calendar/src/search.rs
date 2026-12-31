//! Events in the household search. The calendar of an event decides who finds it, so the
//! calendar is the audience of each document (search-everywhere D1).
use crate::{
    Place, Store,
    calendars::{COLLECTIONS, CalendarKind},
    database_error, occurrences,
};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_ical::{Date, Point, Timestamp};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, HouseholdTx, LinePlace, ModuleCtx,
    ObjectSummary, Problem, SummaryLine, TxScope,
    db::sqlx::{self, AssertSqlSafe},
    jobs::{EnqueueRequest, ErrorCode, JobCtx, JobHandler, JobKind, JobOutcome},
    scope::Actor,
    search::{
        DocumentPage, DocumentSource, IndexDocument, MAX_BODY_BYTES, MAX_TITLE_BYTES, SearchSource,
        SearchSummaries,
    },
    time::OffsetDateTime,
};
use uuid::Uuid;

const EVENT: &str = "calendar/event";
const JOB: &str = "calendar.search";

/// `2` from the start, so households that already have events are indexed after the upgrade. `3`
/// when search learned of the calendars that people add.
const DOCUMENT_VERSION: u32 = 3;

/// The most events of one step, and how much of them is in memory. One can be 1 MiB.
const PAGE: i64 = 500;
const PART: i64 = 8 * 1024 * 1024;

/// What a person can look for in an event. Nothing for one that cannot be read.
pub(crate) struct Words {
    title: String,
    body: String,
}

impl Words {
    pub(crate) fn of(source: &str) -> Option<Self> {
        let words = stube_ical::words(source)?;
        Some(Self {
            title: cut(words.title, MAX_TITLE_BYTES),
            body: cut(words.text, MAX_BODY_BYTES),
        })
    }
}

fn cut(mut text: String, most: usize) -> String {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

/// A stored event: its ID, its revision and its `ETag`, which also says when it changed.
pub(crate) type Stored = (Uuid, i64, Uuid);

fn global(id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("calendar", "event", id).map_err(|e| Problem::internal(&e))
}

fn changed(etag: Uuid) -> OffsetDateTime {
    etag.get_timestamp()
        .and_then(|time| i64::try_from(time.to_unix().0).ok())
        .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

async fn index(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    document: IndexDocument,
) -> Result<(), Problem> {
    let search = ctx.search().map_err(|e| Problem::internal(&e))?;
    let done = search.index(tx, document).await;
    done.map_err(|e| Problem::internal(&e))
}

fn document(
    calendar: GlobalId,
    (id, revision, etag): Stored,
    words: Words,
) -> Result<IndexDocument, Problem> {
    let at = changed(etag);
    let document = IndexDocument::new(global(id)?, revision, words.title, words.body, at, at);
    Ok(document.audience(calendar))
}

impl Store {
    /// Lets search follow an event that this transaction wrote.
    pub(crate) async fn searched(
        &mut self,
        calendar: GlobalId,
        stored: Stored,
        words: Option<Words>,
    ) -> Result<(), Problem> {
        let Some(words) = words else {
            return self.unfound(stored.0, stored.1).await;
        };
        index(&self.ctx, &mut self.tx, document(calendar, stored, words)?).await
    }

    /// Lets nobody find an event any more that this transaction deleted.
    pub(crate) async fn unfound(&mut self, id: Uuid, revision: i64) -> Result<(), Problem> {
        unfound(&self.ctx, &mut self.tx, id, revision).await
    }

    /// Marks every event of a calendar for [`Store::search_later`].
    pub(crate) async fn mark_unsearched(&mut self, place: Place) -> Result<(), Problem> {
        sqlx::query(
            "UPDATE events SET unsearched=true
             WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .execute(self.tx.conn())
        .await
        .map_err(database_error)?;
        Ok(())
    }

    /// Has a job tell search about the marked events, once this transaction is done. For one
    /// calendar they can be 20,000, which takes longer than a person waits for an answer.
    pub(crate) async fn search_later(&mut self) -> Result<(), Problem> {
        search_later(&self.ctx, &mut self.tx).await
    }
}

/// Lets nobody find an event any more that this transaction deleted.
pub(crate) async fn unfound(
    ctx: &ModuleCtx,
    tx: &mut HouseholdTx,
    id: Uuid,
    revision: i64,
) -> Result<(), Problem> {
    let search = ctx.search().map_err(|e| Problem::internal(&e))?;
    let done = search.remove(tx, &global(id)?, revision).await;
    done.map_err(|e| Problem::internal(&e))
}

/// Has a job tell search about the marked events, once this transaction is done. For one
/// calendar they can be 20,000, which takes longer than a person waits for an answer.
pub(crate) async fn search_later(ctx: &ModuleCtx, tx: &mut HouseholdTx) -> Result<(), Problem> {
    let jobs = ctx.jobs().map_err(|e| Problem::internal(&e))?;
    let request = EnqueueRequest::new(JOB, "{}").dedup_key("unsearched");
    let done = jobs.enqueue(tx, request).await;
    done.map(|_| ()).map_err(|e| Problem::internal(&e))
}

pub(crate) fn contribute(out: &mut Contributions, ctx: &Arc<OnceLock<ModuleCtx>>) {
    let events = Arc::new(Events(ctx.clone()));
    out.add(
        SearchSource::new(EVENT, events.clone())
            .version(DOCUMENT_VERSION)
            .audience(["calendar/calendar", "calendar/added"])
            .summaries(Arc::new(Found)),
    );
    out.add(JobKind::new(JOB, events).lease(Duration::from_secs(300)));
}

struct Events(Arc<OnceLock<ModuleCtx>>);

/// Which events a step reads.
#[derive(Clone, Copy)]
enum Which {
    All,
    Unsearched,
}

#[derive(sqlx::FromRow)]
struct Text {
    id: Uuid,
    revision: i64,
    etag: Uuid,
    calendar: Uuid,
    added: bool,
    payload: String,
}

impl Text {
    fn stored(&self) -> Stored {
        (self.id, self.revision, self.etag)
    }

    fn document(&self) -> Result<Option<IndexDocument>, Problem> {
        let kind = if self.added {
            CalendarKind::Added
        } else {
            CalendarKind::Shared
        };
        let calendar = Place::new(self.calendar, kind, false).global_id()?;
        Words::of(&self.payload)
            .map(|words| document(calendar, self.stored(), words))
            .transpose()
    }
}

/// The events after this one, at most [`PART`] bytes of them, or one that is larger. A deleted
/// calendar has none: it may be from before search knew of calendars.
async fn texts(tx: &mut HouseholdTx, which: Which, after: Uuid) -> Result<Vec<Text>, Problem> {
    let which = match which {
        Which::All => "true",
        Which::Unsearched => "e.unsearched",
    };
    let query = format!(
        "SELECT id,revision,etag,calendar,added,payload FROM (
             SELECT *,sum(octet_length(payload)) OVER (ORDER BY id)-octet_length(payload) AS before
             FROM (SELECT e.id,e.revision,e.etag,c.id AS calendar,c.added,e.payload
                   FROM events e JOIN calendars c ON c.household_id=e.household_id
                     AND (c.id=e.calendar_id
                          OR (e.calendar_id IS NULL AND c.account_id IS NULL AND NOT c.added))
                   WHERE e.household_id=$1 AND e.id>$2 AND c.deleted_at IS NULL AND {which}
                   ORDER BY e.id LIMIT $3) AS next
         ) AS sized WHERE before<$4 ORDER BY id"
    );
    sqlx::query_as(AssertSqlSafe(query))
        .bind(tx.household().uuid())
        .bind(after)
        .bind(PAGE)
        .bind(PART)
        .fetch_all(tx.conn())
        .await
        .map_err(database_error)
}

/// Reads them away from the request threads.
async fn documents(texts: Vec<Text>) -> Result<Vec<IndexDocument>, Problem> {
    let read = move || {
        let documents = texts.iter().map(Text::document);
        documents.filter_map(Result::transpose).collect()
    };
    let read = tokio::task::spawn_blocking(read).await;
    read.map_err(|_| Problem::core(CoreProblem::Internal))?
}

impl DocumentSource for Events {
    fn page<'a>(
        &'a self,
        scope: &'a TxScope,
        cursor: Option<String>,
    ) -> BoxFuture<'a, Result<DocumentPage, Problem>> {
        Box::pin(async move {
            let internal = || Problem::core(CoreProblem::Internal);
            let ctx = self.0.get().ok_or_else(internal)?;
            let after = if let Some(cursor) = cursor {
                Uuid::parse_str(&cursor).map_err(|_| {
                    Problem::validation([FieldError::new("/cursor", "must be a cursor")])
                })?
            } else {
                // The shared calendar is named by its ID, and an old household may not have
                // one yet.
                COLLECTIONS.tidy(ctx, scope).await?;
                Uuid::nil()
            };
            let mut tx = ctx.begin(scope).await?;
            let texts = texts(&mut tx, Which::All, after).await?;
            tx.commit().await?;
            let next = texts.last().map(|text| text.id.to_string());
            Ok(DocumentPage::new(documents(texts).await?, next))
        })
    }
}

/// Tells search about the marked events. `false` when somebody was writing one of them, which
/// may stay marked.
async fn catch_up(ctx: &ModuleCtx, scope: &TxScope) -> Result<bool, Problem> {
    let (mut after, mut all) = (Uuid::nil(), true);
    loop {
        let mut tx = ctx.begin(scope).await?;
        let mut texts = texts(&mut tx, Which::Unsearched, after).await?;
        let Some(last) = texts.last() else {
            tx.commit().await?;
            return Ok(all);
        };
        after = last.id;
        // The marks go first, as a save also locks its event before it tells search. One that
        // changed since has another revision and its own mark. Waiting for a save could end in
        // a deadlock with an import, which writes many.
        let (ids, revisions): (Vec<_>, Vec<_>) =
            texts.iter().map(|text| (text.id, text.revision)).unzip();
        let read = ids.len();
        let taken: Vec<Uuid> = sqlx::query_scalar(
            "UPDATE events SET unsearched=false WHERE household_id=$1 AND id IN (
                 SELECT e.id FROM events e
                 JOIN unnest($2::uuid[],$3::bigint[]) AS f(id,revision)
                   ON e.id=f.id AND e.revision=f.revision
                 WHERE e.household_id=$1 AND e.unsearched FOR UPDATE OF e SKIP LOCKED)
             RETURNING id",
        )
        .bind(tx.household().uuid())
        .bind(ids)
        .bind(revisions)
        .fetch_all(tx.conn())
        .await
        .map_err(database_error)?;
        all &= taken.len() == read;
        let taken: HashSet<_> = taken.into_iter().collect();
        texts.retain(|text| taken.contains(&text.id));
        for document in documents(texts).await? {
            index(ctx, &mut tx, document).await?;
        }
        tx.commit().await?;
    }
}

impl JobHandler for Events {
    fn run(&self, job: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        let ctx = self.0.clone();
        Box::pin(async move {
            if let (Some(ctx), Some(scope)) = (ctx.get(), job.scope())
                && catch_up(ctx, &scope).await.unwrap_or(false)
            {
                return JobOutcome::Done;
            }
            JobOutcome::Retry {
                after: None,
                code: ErrorCode::new("calendar-search").unwrap_or(ErrorCode::PANICKED),
            }
        })
    }
}

/// What a result says. It reads the event again, with the access that the caller has now.
struct Found;

#[derive(sqlx::FromRow)]
struct Hit {
    id: Uuid,
    etag: Uuid,
    calendar: Uuid,
    added: bool,
    private: bool,
    name: Option<String>,
    payload: String,
}

impl Hit {
    fn place(&self) -> Place {
        let kind = match (self.added, self.private) {
            (true, _) => CalendarKind::Added,
            (_, true) => CalendarKind::Private,
            _ => CalendarKind::Shared,
        };
        Place::new(self.calendar, kind, false)
    }
}

impl SearchSummaries for Found {
    fn object_type(&self) -> &'static str {
        EVENT
    }

    fn summaries<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let Actor::Principal(caller) = scope.actor() else {
                return Ok(Vec::new());
            };
            let account = caller
                .account_id()
                .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
            let mut tx = ctx.begin(scope).await?;
            let hits: Vec<Hit> = sqlx::query_as(
                "SELECT e.id,e.etag,c.id AS calendar,c.added,c.account_id IS NOT NULL AS private,
                        c.name,e.payload
                 FROM events e JOIN calendars c ON c.household_id=e.household_id
                   AND (c.id=e.calendar_id
                        OR (e.calendar_id IS NULL AND c.account_id IS NULL AND NOT c.added))
                 WHERE e.household_id=$1 AND e.id=ANY($2) AND c.deleted_at IS NULL",
            )
            .bind(tx.household().uuid())
            .bind(ids.iter().map(GlobalId::uuid).collect::<Vec<_>>())
            .fetch_all(tx.conn())
            .await
            .map_err(database_error)?;
            let mut places: Vec<_> = hits.iter().map(Hit::place).collect();
            places.sort_unstable_by_key(|place| place.id());
            places.dedup_by_key(|place| place.id());
            let objects: Vec<_> = places.iter().map(|place| place.object()).collect();
            let held = ctx
                .authz()?
                .check_batch_as(&mut tx, account, "view", &objects)
                .await?;
            tx.commit().await?;
            let places = places.into_iter().zip(held);
            let held: HashSet<_> = places
                .filter_map(|(place, held)| held.then_some(place.id()))
                .collect();
            let shown = move || {
                let now = Timestamp::now();
                let mut budget = occurrences::budget();
                hits.into_iter()
                    .filter(|hit| held.contains(&hit.calendar))
                    .map(|hit| {
                        let day = budget
                            .take(&hit.payload)
                            .then(|| stube_ical::nearest(&hit.payload, now, &budget));
                        shown(hit, day.flatten().as_ref(), now)
                    })
                    .collect()
            };
            let shown = tokio::task::spawn_blocking(shown).await;
            shown.map_err(|_| Problem::core(CoreProblem::Internal))?
        })
    }
}

fn shown(hit: Hit, day: Option<&Point>, now: Timestamp) -> Result<ObjectSummary, Problem> {
    let calendar = match hit.place().kind() {
        CalendarKind::Shared => LinePlace::Household,
        CalendarKind::Private => LinePlace::Private,
        CalendarKind::Added => LinePlace::Named(hit.name.unwrap_or_default()),
    };
    let title = Words::of(&hit.payload).map(|words| words.title);
    let title = title.filter(|title| !title.is_empty());
    let mut parts = SummaryLine::new().with_untitled(title.is_none());
    let mut subtitle = calendar.english().to_owned();
    if let Some(day) = day {
        let (date, time) = clock(day);
        subtitle = format!("{} · {subtitle}", line(date, time.as_ref(), now));
        parts = parts.on_day(date.to_string());
        if let Some((time, zone)) = time {
            parts = parts.at_time(time, zone);
        }
    }
    // The day by the clocks of the event. Calendar looks around it for the day of the reader.
    let query = day.map_or_else(String::new, |day| format!("?day={}", clock(day).0));
    Ok(ObjectSummary::new(
        global(hit.id)?,
        EVENT,
        title.unwrap_or_else(|| "Untitled".to_owned()),
        "calendar",
        changed(hit.etag),
        format!("/calendar/event/{}{query}", hit.id),
    )
    .with_subtitle(subtitle)
    .with_line(parts.in_place(calendar)))
}

/// What a clock shows, as in `14:00`, and the time zone where a result names it.
type Clock = (String, Option<String>);

/// The day of a result, and its time unless it lasts all day.
fn clock(day: &Point) -> (Date, Option<Clock>) {
    match day {
        Point::Day(date) => (*date, None),
        Point::Time(clock, zone) => {
            let time = clock.strftime("%H:%M").to_string();
            (clock.date(), Some((time, zone.clone())))
        }
    }
}

/// The day of a result, as in `Tue 5 Jan, 14:00`. The year is left out while it is this one.
fn line(date: Date, time: Option<&Clock>, now: Timestamp) -> String {
    let time = time.map_or_else(String::new, |(time, zone)| {
        let zone = zone.as_deref().map(|zone| format!(" {zone}"));
        format!(", {time}{}", zone.unwrap_or_default())
    });
    // A date without a time names the same year in UTC, but for a few hours.
    let year = now.strftime("%Y").to_string();
    let shape = if date.strftime("%Y").to_string() == year {
        "%a %-d %b"
    } else {
        "%a %-d %b %Y"
    };
    format!("{}{time}", date.strftime(shape))
}
