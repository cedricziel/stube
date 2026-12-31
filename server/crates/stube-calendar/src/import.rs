//! Importing a whole calendar file: a report first, then everything in one transaction.
use crate::{
    Place, Store,
    api::{components, inline, invalid, operation, parameter},
    calendars::CalendarSeenBy,
    database_error, range,
};
use axum::{
    Extension, Json,
    body::Body,
    extract::{Path, Query, State, rejection::QueryRejection},
    routing::post,
};
use futures_util::{StreamExt as _, TryStreamExt as _};
use http::{Method, header::RETRY_AFTER};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};
use stube_ical::{BadFile, Budget, CalendarFile, LeftOut, MAX_FILE_BYTES, Reason, Span, digest};
use stube_sdk::{
    CoreProblem, FieldError, HouseholdTx, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec,
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Content, RefOr, Required,
            path::ParameterIn,
            request_body::RequestBody,
            schema::{ObjectBuilder, Schema, Type},
        },
    },
    route::IdempotencyMode,
};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore},
    time::timeout,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/import";
/// The most events that one calendar holds.
pub(crate) const MAX_EVENTS: i64 = 20_000;
/// The largest file in a tool call.
const MAX_TOOL_BYTES: usize = 1 << 20;
/// How long a file may take to arrive, and how long the connection may be silent.
const ARRIVAL: Duration = Duration::from_secs(120);
const SILENCE: Duration = Duration::from_secs(15);
/// The work of one step: reading the file, or comparing it with the calendar.
const WORK: Duration = Duration::from_secs(20);
/// What the events of one file take in the calendar, each with its time zones.
const MAX_STORED: usize = 256 << 20;
const MAX_COMPARED: usize = 1 << 30;
/// One statement writes so many events, or so many bytes.
const GROUP_EVENTS: usize = 500;
const GROUP_BYTES: usize = 8 << 20;
/// How many parts a report names for each reason. It counts the rest.
const MAX_NAMED: usize = 200;

/// How many files are read at the same time. Each can take 32 MiB of memory.
#[derive(Debug, Clone)]
pub(crate) struct Slots(Arc<Semaphore>);

impl Default for Slots {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(2)))
    }
}

/// One of the [`Slots`]. Work on another thread keeps it when the request has gone.
pub(crate) type Slot = Arc<OwnedSemaphorePermit>;

impl Slots {
    fn take(&self) -> Result<Slot, Problem> {
        let slot = self.0.clone().try_acquire_owned();
        slot.map(Arc::new).map_err(|_| {
            Problem::core(CoreProblem::RateLimited)
                .with_detail("Stube is reading other calendar files. Try again in a moment.")
                .with_header(RETRY_AFTER, 10.into())
        })
    }
}

/// What the person decided about a file.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Choices {
    dry_run: bool,
    replace: bool,
    include_private: bool,
}

/// Why a part of the file is not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum CalendarImportReason {
    /// Marked private or confidential, and other people see the calendar.
    Private,
    /// Stube cannot tell which events in the file are private.
    MayBePrivate,
    /// A task.
    Task,
    /// A journal entry.
    Journal,
    /// The file has the same event before.
    Repeated,
    /// Above the limits of one event.
    TooLarge,
    /// Damaged.
    Unreadable,
    /// Something else than an event.
    Other,
}

impl From<Reason> for CalendarImportReason {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::Task => Self::Task,
            Reason::Journal => Self::Journal,
            Reason::Other => Self::Other,
            Reason::Unreadable => Self::Unreadable,
            Reason::TooLarge => Self::TooLarge,
            Reason::Repeated => Self::Repeated,
        }
    }
}

/// A part of the file that is not imported.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarImportPart {
    /// The line in the file where it begins, from 1.
    line: usize,
    /// What the file calls it, shortened.
    #[schema(required)]
    title: Option<String>,
}

/// The parts of the file that are left out for one reason.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarImportLeftOut {
    reason: CalendarImportReason,
    /// How many there are.
    count: usize,
    /// The first 200 of them.
    parts: Vec<CalendarImportPart>,
}

/// What an import does, or did. The counts are of events with all their days.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarImportReport {
    /// The global ID of the calendar.
    calendar: String,
    /// Whether this is only a preview. Nothing was stored then.
    dry_run: bool,
    /// Events that the calendar did not have.
    new: usize,
    /// Events that are already there and say the same.
    same: usize,
    /// Events that are already there and say something else.
    different: usize,
    /// How many of the different ones the file replaces. The others stay as they are.
    replaced: usize,
    /// How many events are private, or may be private because Stube cannot tell which
    /// events in the file are private.
    private: usize,
    /// Whether Stube cannot tell which events in the file are private.
    private_unclear: bool,
    left_out: Vec<CalendarImportLeftOut>,
}

fn refused(reason: BadFile) -> Problem {
    let (problem, detail) = match reason {
        BadFile::NotCalendar => (
            CoreProblem::Validation,
            "This is not a calendar file (.ics).",
        ),
        BadFile::CutShort { .. } => (
            CoreProblem::Validation,
            "The end of this file is missing. Save it again from the other calendar.",
        ),
        BadFile::TooLarge => (
            CoreProblem::PayloadTooLarge,
            "A file can have at most 32 MiB and 50,000 entries. Save a shorter time from the other calendar.",
        ),
        BadFile::TooMuchWork => (
            CoreProblem::PayloadTooLarge,
            "This file needs too much work at once. Save a shorter time from the other calendar.",
        ),
    };
    match problem {
        CoreProblem::Validation => Problem::validation([FieldError::new("", detail)]),
        problem => Problem::core(problem).with_detail(detail),
    }
}

/// Work on untrusted text, off the threads that answer requests.
async fn work<T: Send + 'static>(
    slot: &Slot,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Problem> {
    let slot = slot.clone();
    tokio::task::spawn_blocking(move || {
        let done = work();
        drop(slot);
        done
    })
    .await
    .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// An event that is in the file and in the calendar.
pub(crate) struct Known {
    pub(crate) id: Uuid,
    pub(crate) etag: Uuid,
    /// Its place in the source.
    pub(crate) index: usize,
}

/// The source beside what the calendar holds.
#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) new: Vec<usize>,
    pub(crate) same: usize,
    pub(crate) different: Vec<Known>,
}

/// The events that a comparison or a write reads, as an import or a feed has them.
pub(crate) trait Source: Send + Sync {
    fn event_count(&self) -> usize;
    fn uid(&self, index: usize) -> &str;
    fn digest(&self, index: usize) -> [u8; 32];
    fn span(&self, index: usize) -> Option<Span>;
    fn is_private(&self, index: usize) -> bool;
    fn text(&self, index: usize) -> String;
}

impl Source for CalendarFile {
    fn event_count(&self) -> usize {
        self.events().len()
    }

    fn uid(&self, index: usize) -> &str {
        self.events()[index].uid()
    }

    fn digest(&self, index: usize) -> [u8; 32] {
        self.events()[index].digest()
    }

    fn span(&self, index: usize) -> Option<Span> {
        self.events()[index].span()
    }

    fn is_private(&self, index: usize) -> bool {
        self.events()[index].is_private()
    }

    fn text(&self, index: usize) -> String {
        self.resource(&self.events()[index])
    }
}

/// Opens the calendar for this caller. The report tells what is in it, so they must be
/// allowed to read it too.
async fn open(
    ctx: &ModuleCtx,
    principal: &Principal,
    calendar: &str,
) -> Result<(Store, Place), Problem> {
    let store = Store::open(ctx, principal, true).await?;
    named(store, calendar)
}

fn named(store: Store, calendar: &str) -> Result<(Store, Place), Problem> {
    store.readable()?;
    let place = store.named(calendar)?.editable()?;
    Ok((store, place))
}

/// Compares or stores a file. The caller took the slot, and commits the store.
async fn import(
    ctx: &ModuleCtx,
    principal: &Principal,
    calendar: &str,
    file: Vec<u8>,
    choices: Choices,
    slot: &Slot,
) -> Result<(Store, CalendarImportReport), Problem> {
    let mut budget = Budget::new(WORK, MAX_STORED);
    let file = work(slot, move || CalendarFile::read(file, &mut budget)).await?;
    let file = Arc::new(file.map_err(refused)?);
    // The calendar may have changed or closed while the file arrived.
    let (mut store, place) = if choices.dry_run {
        open(ctx, principal, calendar).await?
    } else {
        // A share that somebody writes now is seen below, or waits until the events are there.
        named(Store::alone(ctx, principal).await?, calendar)?
    };
    let private = file.events().iter().filter(|event| event.is_private());
    let private = private.count();
    let (seen_by, _) = store.seen_by(ctx, place).await?;
    let public_only = seen_by != CalendarSeenBy::You && !choices.include_private;
    if !choices.dry_run {
        store.lock(place).await?;
    }
    store.still(ctx, principal, place, "edit").await?;
    let plan = compare(
        &mut store.tx,
        place,
        &file,
        public_only,
        !choices.dry_run,
        slot,
    )
    .await?;
    room(&mut store.tx, place, plan.new.len()).await?;
    let report = CalendarImportReport {
        calendar: place.global(),
        dry_run: choices.dry_run,
        new: plan.new.len(),
        same: plan.same,
        different: plan.different.len(),
        replaced: if choices.replace {
            plan.different.len()
        } else {
            0
        },
        private,
        private_unclear: file.private_is_unclear(),
        left_out: left_out(&file, public_only),
    };
    if !choices.dry_run {
        let new = plan.new.into_iter().map(|index| Known {
            id: Uuid::now_v7(),
            etag: Uuid::nil(),
            index,
        });
        write(&mut store.tx, place, &file, new.collect(), true, slot).await?;
        if choices.replace {
            write(&mut store.tx, place, &file, plan.different, false, slot).await?;
        }
        store.search_later().await?;
    }
    Ok((store, report))
}

fn left_out(file: &CalendarFile, public_only: bool) -> Vec<CalendarImportLeftOut> {
    let mut groups: BTreeMap<CalendarImportReason, Vec<LeftOut>> = BTreeMap::new();
    for part in file.left_out() {
        groups
            .entry(part.reason.into())
            .or_default()
            .push(part.clone());
    }
    if public_only {
        let private = file.events().iter().filter(|event| event.is_private());
        let private: Vec<_> = private
            .map(|event| LeftOut {
                line: event.line(),
                title: event.title().map(str::to_owned),
                reason: Reason::Other,
                uid: event.usable_uid().map(str::to_owned),
                private: true,
                event: true,
            })
            .collect();
        if !private.is_empty() {
            let reason = if file.private_is_unclear() {
                CalendarImportReason::MayBePrivate
            } else {
                CalendarImportReason::Private
            };
            groups.insert(reason, private);
        }
    }
    let named = |part: LeftOut| CalendarImportPart {
        line: part.line,
        title: part.title,
    };
    groups
        .into_iter()
        .map(|(reason, parts)| CalendarImportLeftOut {
            reason,
            count: parts.len(),
            parts: parts.into_iter().take(MAX_NAMED).map(named).collect(),
        })
        .collect()
}

/// Finds which events of the source the calendar has. `hold` keeps those from changing
/// until the end of the transaction.
pub(crate) async fn compare<S: Source + 'static>(
    tx: &mut HouseholdTx,
    place: Place,
    source: &Arc<S>,
    public_only: bool,
    hold: bool,
    slot: &Slot,
) -> Result<Plan, Problem> {
    let mut left: HashMap<String, usize> = (0..source.event_count())
        .filter(|&index| !(public_only && source.is_private(index)))
        .map(|index| (source.uid(index).to_owned(), index))
        .collect();
    let uids: Vec<_> = left.keys().cloned().collect();
    let mut rows = sqlx::query_as::<_, (Uuid, String, Uuid, String)>(if hold {
        "SELECT id,uid,etag,payload FROM events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND uid = ANY($3)
         ORDER BY id FOR UPDATE"
    } else {
        "SELECT id,uid,etag,payload FROM events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2 AND uid = ANY($3)
         ORDER BY id"
    })
    .bind(tx.household().uuid())
    .bind(place.column())
    .bind(uids)
    .fetch(tx.conn());
    let mut plan = Plan::default();
    let mut budget = Budget::new(WORK, MAX_COMPARED);
    loop {
        let (mut group, mut bytes) = (Vec::new(), 0);
        while group.len() < GROUP_EVENTS && bytes < GROUP_BYTES {
            let Some((id, uid, etag, payload)) = rows.try_next().await.map_err(database_error)?
            else {
                break;
            };
            bytes += payload.len();
            if let Some(index) = left.remove(&uid) {
                group.push((Known { id, etag, index }, payload));
            }
        }
        if group.is_empty() {
            break;
        }
        let source = source.clone();
        let compared = work(slot, move || {
            for (known, payload) in group {
                if !budget.take(&payload) {
                    return None;
                }
                if digest(&payload) == source.digest(known.index) {
                    plan.same += 1;
                } else {
                    plan.different.push(known);
                }
            }
            Some((plan, budget))
        });
        (plan, budget) = compared
            .await?
            .ok_or_else(|| refused(BadFile::TooMuchWork))?;
    }
    plan.new = left.into_values().collect();
    // Their IDs then follow the source.
    plan.new.sort_unstable();
    Ok(plan)
}

/// Refuses more events than the calendar can hold.
pub(crate) async fn room(tx: &mut HouseholdTx, place: Place, new: usize) -> Result<(), Problem> {
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2",
    )
    .bind(tx.household().uuid())
    .bind(place.column())
    .fetch_one(tx.conn())
    .await
    .map_err(database_error)?;
    let added = i64::try_from(new).unwrap_or(i64::MAX);
    if new == 0 || held.saturating_add(added) <= MAX_EVENTS {
        return Ok(());
    }
    Err(
        Problem::core(CoreProblem::InsufficientStorage).with_detail(format!(
            "A calendar holds at most {MAX_EVENTS} events. \
             This one has {held}, and the file would add {new}."
        )),
    )
}

/// Stores these events of the source, as new ones or in place of what they were.
pub(crate) async fn write<S: Source + 'static>(
    tx: &mut HouseholdTx,
    place: Place,
    source: &Arc<S>,
    events: Vec<Known>,
    new: bool,
    slot: &Slot,
) -> Result<(), Problem> {
    let mut events = events.into_iter().peekable();
    while events.peek().is_some() {
        let current = source.clone();
        let (rest, group, texts) = work(slot, move || {
            let (mut group, mut texts, mut bytes) = (Vec::new(), Vec::new(), 0);
            while group.len() < GROUP_EVENTS && bytes < GROUP_BYTES {
                let Some(event) = events.next() else { break };
                let text = current.text(event.index);
                bytes += text.len();
                texts.push(text);
                group.push(event);
            }
            (events, group, texts)
        })
        .await?;
        events = rest;
        let mut columns = Columns::default();
        for event in &group {
            columns.ids.push(event.id);
            columns.before.push(event.etag);
            columns.tags.push(Uuid::now_v7());
            columns.uids.push(source.uid(event.index).to_owned());
            let (first, last) = range(source.span(event.index));
            columns.first.push(first);
            columns.last.push(last);
        }
        let statement = if new {
            "INSERT INTO events(household_id,id,href,uid,etag,payload,indexed,first_start,last_end,calendar_id,revision,unsearched)
             SELECT $1,id,id || '.ics',uid,tag,payload,true,to_timestamp(first),to_timestamp(last),$2,core.next_version(0),true
             FROM unnest($3::uuid[],$4::uuid[],$5::uuid[],$6::text[],$7::text[],$8::float8[],$9::float8[])
               AS f(id,before,tag,uid,payload,first,last)"
        } else {
            "UPDATE events e SET etag=f.tag,payload=f.payload,indexed=true,
                    revision=core.next_version(e.revision),unsearched=true,
                    first_start=to_timestamp(f.first),last_end=to_timestamp(f.last)
             FROM unnest($3::uuid[],$4::uuid[],$5::uuid[],$6::text[],$7::text[],$8::float8[],$9::float8[])
               AS f(id,before,tag,uid,payload,first,last)
             WHERE e.household_id=$1 AND e.calendar_id IS NOT DISTINCT FROM $2
               AND e.id=f.id AND e.etag=f.before AND e.uid=f.uid"
        };
        let written = sqlx::query(statement)
            .bind(tx.household().uuid())
            .bind(place.column())
            .bind(columns.ids)
            .bind(columns.before)
            .bind(columns.tags)
            .bind(columns.uids)
            .bind(texts)
            .bind(columns.first)
            .bind(columns.last)
            .execute(tx.conn())
            .await
            .map_err(database_error)?;
        if usize::try_from(written.rows_affected()).ok() != Some(group.len()) {
            return Err(Problem::core(CoreProblem::Internal));
        }
    }
    Ok(())
}

/// One list for each column of [`write`].
#[derive(Default)]
struct Columns {
    ids: Vec<Uuid>,
    before: Vec<Uuid>,
    tags: Vec<Uuid>,
    uids: Vec<String>,
    first: Vec<Option<f64>>,
    last: Vec<Option<f64>>,
}

/// The file as it arrives. A sender that stops, or never ends, cannot keep the slot.
async fn arrive(body: Body) -> Result<Vec<u8>, Problem> {
    let late = || {
        let detail = "The file did not arrive in time. Send it again.";
        Problem::validation([FieldError::new("", detail)])
    };
    let read = async {
        let mut chunks = body.into_data_stream();
        let mut file = Vec::new();
        while let Some(chunk) = timeout(SILENCE, chunks.next()).await.map_err(|_| late())? {
            let chunk = chunk.map_err(|_| invalid())?;
            if file.len() + chunk.len() > MAX_FILE_BYTES {
                return Err(refused(BadFile::TooLarge));
            }
            file.extend_from_slice(&chunk);
        }
        Ok(file)
    };
    timeout(ARRIVAL, read).await.map_err(|_| late())?
}

async fn receive(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Extension(slots): Extension<Slots>,
    Path(id): Path<Uuid>,
    choices: Result<Query<Choices>, QueryRejection>,
    body: Body,
) -> Result<Json<CalendarImportReport>, Problem> {
    // Nothing of the file is read for someone who may not use the calendar, and no
    // connection to the database waits for it.
    let store = Store::open(&ctx, &p, true).await?;
    store.readable()?;
    let calendar = store.numbered(id)?.editable()?.global();
    store.commit().await?;
    let Query(choices) =
        choices.map_err(|error| Problem::validation([FieldError::new("", error.body_text())]))?;
    let slot = slots.take()?;
    let file = arrive(body).await?;
    let (store, report) = import(&ctx, &p, &calendar, file, choices, &slot).await?;
    store.commit().await?;
    Ok(Json(report))
}

impl Choices {
    /// Those of a tool call.
    fn of(args: &Value) -> Self {
        let choice = |name: &str| args[name].as_bool().unwrap_or(false);
        Self {
            // Whoever leaves it out has not decided to store anything.
            dry_run: args["dry_run"].as_bool().unwrap_or(true),
            replace: choice("replace"),
            include_private: choice("include_private"),
        }
    }
}

/// The calendar and the text of a tool call.
fn arguments(args: &Value) -> Result<(&str, &str), Problem> {
    let text = |name: &str| args[name].as_str().ok_or_else(invalid);
    Ok((text("calendar")?, text("ical")?))
}

fn small(text: &str) -> Result<Vec<u8>, Problem> {
    if text.len() > MAX_TOOL_BYTES {
        let detail = "A tool call takes a file of at most 1 MiB. \
                      For a larger one, open Calendar on the web or in Hub and choose Import.";
        return Err(Problem::core(CoreProblem::PayloadTooLarge).with_detail(detail));
    }
    Ok(text.as_bytes().to_vec())
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    slots: &Slots,
    call: &dyn ToolCallCtx,
    args: &Value,
) -> Result<Value, Problem> {
    let (calendar, text) = arguments(args)?;
    let choices = Choices::of(args);
    let (store, _) = open(ctx, call.principal(), calendar).await?;
    store.commit().await?;
    match call.replay() {
        Some(ToolReplay::Stored(value)) if !choices.dry_run => return Ok(value.clone()),
        _ => {}
    }
    let file = small(text)?;
    let slot = slots.take()?;
    let (mut store, report) = import(ctx, call.principal(), calendar, file, choices, &slot).await?;
    let value = json!(report);
    if let Some(ticket @ ToolReplay::Execute(_)) = call.replay() {
        // A preview is made again: nothing of its file stays here.
        let kept = if choices.dry_run {
            json!({})
        } else {
            value.clone()
        };
        ticket.complete(&mut store.tx, &kept).await?;
    }
    store.commit().await?;
    Ok(value)
}

/// What the person is asked: the calendar and who sees it, what the assistant chose, then
/// the numbers. No word of the file is in it. A yes is one to the choices, so they are there
/// without the numbers too, and first: the host cuts what is above 120 characters.
pub(crate) async fn question(
    ctx: &ModuleCtx,
    slots: &Slots,
    principal: &Principal,
    args: &Value,
) -> String {
    let choices = Choices::of(args);
    let place = target(ctx, principal, args).await;
    let report = match &place {
        Some(_) => preview(ctx, slots, principal, args).await.ok(),
        None => None,
    };
    let counted = |words: &str, count: fn(&CalendarImportReport) -> usize| {
        report.as_ref().map_or_else(
            || words.to_owned(),
            |report| format!("{words} ({})", count(report)),
        )
    };
    let mut said = Vec::new();
    if choices.dry_run {
        said.push("only a preview".to_owned());
    }
    // It shares nothing in a calendar that nobody else sees.
    if choices.include_private
        && place
            .as_ref()
            .is_none_or(|(seen_by, _)| *seen_by != CalendarSeenBy::You)
    {
        let unclear = report.as_ref().is_some_and(|report| report.private_unclear);
        let words = if unclear {
            "may share private events, because Stube cannot tell which events in this file are private"
        } else {
            "shares private events"
        };
        said.push(counted(words, |report| report.private));
    }
    if choices.replace {
        said.push(counted("replaces different ones", |report| report.replaced));
    }
    said.push(report.as_ref().map_or_else(
        || "could not be checked".to_owned(),
        |report| {
            let left_out: usize = report.left_out.iter().map(|group| group.count).sum();
            format!("{} new, {left_out} left out", report.new)
        },
    ));
    let words = place.map_or_else(|| "Unknown calendar".to_owned(), |(_, words)| words);
    format!("{words}: {}", said.join(", "))
}

/// The calendar that the call names and how a question says it, when the caller may import
/// into it.
async fn target(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: &Value,
) -> Option<(CalendarSeenBy, String)> {
    let mut store = Store::open(ctx, principal, true).await.ok()?;
    let place = store.named(args["calendar"].as_str()?).ok()?;
    let place = place.editable().ok()?;
    let (seen_by, _) = store.seen_by(ctx, place).await.ok()?;
    let words = store.words(ctx, place).await.ok()?;
    store.commit().await.ok()?;
    Some((seen_by, words))
}

async fn preview(
    ctx: &ModuleCtx,
    slots: &Slots,
    principal: &Principal,
    args: &Value,
) -> Result<CalendarImportReport, Problem> {
    let (calendar, text) = arguments(args)?;
    let choices = Choices {
        dry_run: true,
        ..Choices::of(args)
    };
    let file = small(text)?;
    let slot = slots.take()?;
    let (store, report) = import(ctx, principal, calendar, file, choices, &slot).await?;
    store.commit().await?;
    Ok(report)
}

fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    vec![
        ("CalendarImportReport", CalendarImportReport::schema()),
        ("CalendarImportLeftOut", CalendarImportLeftOut::schema()),
        ("CalendarImportPart", CalendarImportPart::schema()),
        ("CalendarImportReason", CalendarImportReason::schema()),
    ]
}

pub(crate) fn route(slots: &Slots) -> RouteSpec {
    let mut body = RequestBody::new();
    body.required = Some(Required::True);
    body.description = Some("An iCalendar file (RFC 5545) of at most 32 MiB".into());
    let text = ObjectBuilder::new().schema_type(Type::String).build();
    let text = Content::new(Some(RefOr::T(Schema::Object(text))));
    body.content.insert("text/calendar".into(), text.into());
    let mut id = parameter("id", ParameterIn::Path, Required::True);
    id.description = Some("The calendar's UUIDv7, the last part of its global ID".into());
    let mut operation = operation(
        "importCalendar",
        "CalendarImportReport",
        "What was imported, or would be",
        false,
    )
    .description(Some(
        "Imports every event of a calendar file in one step, or nothing. A repeated request adds nothing twice, because an event that is already there is known by its UID and its text. The route therefore ignores an Idempotency-Key",
    ))
    .parameter(id)
    .request_body(Some(body));
    for (name, description) in [
        ("dry_run", "Only reports what an import would do"),
        (
            "replace",
            "Replaces events that are already there and say something else",
        ),
        (
            "include_private",
            "Also imports events marked private or confidential, or events that may be private because Stube cannot tell which events in a file are private, into a calendar that other people see",
        ),
    ] {
        let mut choice = parameter(name, ParameterIn::Query, Required::False);
        choice.description = Some(description.into());
        let boolean = ObjectBuilder::new().schema_type(Type::Boolean).build();
        choice.schema = Some(Schema::Object(boolean).into());
        operation = operation.parameter(choice);
    }
    let handler = post(receive).layer(Extension(slots.clone()));
    RouteSpec::new(1, Method::POST, PATH, handler, operation.build())
        .with_components(components(schemas()))
        .with_meta(
            RouteMeta::rest(&Method::POST)
                // With a key, the gateway would hold the whole file before the calendar
                // is checked.
                .with_idempotency(IdempotencyMode::None)
                .with_body_limit(MAX_FILE_BYTES)
                .with_timeout(ARRIVAL + 4 * WORK),
        )
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "import_events",
        "Import a calendar file",
        "Import every event of an iCalendar file of at most 1 MiB into one calendar, by its ID from calendar_list_calendars. Use the private calendar unless the person asked to share the events. Call it with dry_run true first and tell the person what is new, what is different and what is left out, then again with dry_run false. Events that are already there are not added twice. The person is asked each time.",
    ).title_in("de", "Kalenderdatei importieren")
    .input_schema(json!({"type":"object","properties":{
        "calendar":{"type":"string","description":"The ID of the calendar"},
        "ical":{"type":"string","description":"The whole text of the .ics file"},
        "dry_run":{"type":"boolean","description":"True to only report what would happen"},
        "replace":{"type":"boolean","description":"Replace events that are already there and say something else. They stay as they are when left out"},
        "include_private":{"type":"boolean","description":"Also import events marked private or confidential, or events that may be private because Stube cannot tell which events in a file are private, into a calendar that other people see, such as the shared one. Only when the person asked for it"}
    },"required":["calendar","ical","dry_run"],"additionalProperties":false}))
    .output_schema(inline("CalendarImportReport", &schemas()))
    // Titles of what is left out come from the file.
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(false, true, true, false))
    .always_confirm()
    .transactional_replay()
    .rest_counterpart("POST", PATH)
    .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::stream;
    use std::convert::Infallible;
    use tokio::time::{Instant, sleep};

    fn body(pause: Duration, chunks: usize) -> Body {
        Body::from_stream(stream::unfold(0, move |sent| async move {
            if sent == chunks {
                return None;
            }
            sleep(pause).await;
            Some((Ok::<_, Infallible>("BEGIN:VCALENDAR\r\n"), sent + 1))
        }))
    }

    /// Otherwise two slow senders would keep everyone else from importing.
    #[tokio::test(start_paused = true)]
    async fn a_slow_sender_gives_the_slot_back() {
        let second = Duration::from_secs(1);
        assert!(arrive(body(second, 60)).await.is_ok());
        for (pause, end) in [(60 * second, SILENCE), (10 * second, ARRIVAL)] {
            let started = Instant::now();
            assert_eq!(arrive(body(pause, 100)).await.unwrap_err().status(), 400);
            assert_eq!(started.elapsed(), end);
        }
        let large = Body::from(vec![b' '; MAX_FILE_BYTES + 1]);
        assert_eq!(arrive(large).await.unwrap_err().status(), 413);
    }
}
