//! Listing what was deleted from a calendar and bringing one event back, the same over REST and
//! for an assistant. A kept row belongs to its calendar and to the people who saw it; an added
//! calendar hides older rows from people whose access came later.
use crate::{
    Place, Store,
    api::{components, inline, operation, parameter, respond, revision_answer},
    database_error,
    fields::{self, CalendarEventFields},
    kept::{self, Summary},
};
use axum::{
    Extension,
    extract::{Path, Query, State, rejection::QueryRejection},
    response::Response,
    routing::{get, post},
};
use http::{HeaderMap, Method, StatusCode};
use serde::Serialize;
use serde_json::{Value, json};
use stube_ical::{Resource, details};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, Language, ModuleCtx, Page, PageRequest,
    Principal, Problem, RouteMeta, RouteSpec, StoredResponse,
    db::sqlx::{self, types::Json as SqlJson},
    http::{HouseholdPrincipal, Json},
    language::{VARY_BY_LANGUAGE, VaryByLanguage},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            RefOr, Required, Response as ApiResponse,
            path::{Parameter, ParameterIn},
            schema::{ObjectBuilder, Schema, Type},
        },
    },
    query_fingerprint,
    route::IdempotencyMode,
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars/{id}/deletions";
const RESTORE: &str = "/calendars/{id}/deletions/{deletion}/restore";
const LIST_OP: &str = "calendar_list_deletions";

/// An event that can come back from one calendar.
#[derive(Debug, Serialize, ToSchema)]
struct EventDeletion {
    /// The deletion ID that brings it back.
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    /// The name that the list shows.
    name: String,
    /// `deleted` when the event was removed, `replaced` for an earlier version.
    reason: String,
    kept_at: String,
    restorable_until: String,
    /// The day of the event: a date for a whole day, else a UTC time as RFC 3339. Null when
    /// it cannot be read.
    #[schema(required)]
    starts_at: Option<String>,
}

/// One page of deleted events.
#[derive(Debug, Serialize, ToSchema)]
struct EventDeletionPage {
    items: Vec<EventDeletion>,
    #[schema(required)]
    next_cursor: Option<String>,
}

/// An event after it was restored.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarRestoredEvent {
    /// The event's global ID.
    id: String,
    /// The new revision, to send in `If-Match`.
    etag: String,
    /// The global ID of the calendar that it is in.
    calendar: String,
    /// The whole event as iCalendar text.
    ical: String,
    /// Null for an event whose fields cannot be read.
    #[schema(required)]
    event: Option<CalendarEventFields>,
    /// Whether a calendar app rings for it, as `reminders` of the event says in full.
    has_reminder: bool,
}

#[derive(Debug, sqlx::FromRow)]
struct StoredDeletion {
    id: Uuid,
    summary: Option<SqlJson<Summary>>,
    /// Only without a summary, because an event can be 1 MiB.
    payload: Option<String>,
    reason: String,
    kept_at: OffsetDateTime,
    restorable_until: OffsetDateTime,
}

#[derive(Debug, sqlx::FromRow)]
struct KeptEvent {
    event_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    revision: i64,
    reason: String,
}

#[derive(Debug, sqlx::FromRow)]
struct CurrentEvent {
    id: Uuid,
    href: String,
    etag: Uuid,
    payload: String,
    revision: i64,
}

#[derive(Debug, sqlx::FromRow)]
struct KeptDescription {
    summary: Option<SqlJson<Summary>>,
    payload: String,
    uid: String,
}

/// Which name a request or a tool call gives its calendar.
#[derive(Clone, Copy)]
enum CalendarName<'a> {
    /// The module-local UUID in a path.
    Path(Uuid),
    /// The global ID in a tool argument.
    Tool(&'a str),
}

impl CalendarName<'_> {
    fn find(self, store: &Store) -> Result<Place, Problem> {
        match self {
            Self::Path(id) => store.numbered(id),
            Self::Tool(id) => store.named(id),
        }
    }
}

fn field(pointer: &str, detail: &str) -> Problem {
    Problem::validation([FieldError::new(pointer, detail)])
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

fn unavailable() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn unreadable_kept() -> Problem {
    Problem::module(
        "calendar",
        "unreadable",
        StatusCode::CONFLICT,
        "This event cannot be read",
    )
    .with_detail("This event cannot be read and so cannot be restored.")
}

fn timestamp(time: OffsetDateTime) -> Result<String, Problem> {
    time.format(&Rfc3339).map_err(|e| Problem::internal(&e))
}

fn take(args: &mut Value, key: &str) -> Option<String> {
    let value = args.as_object_mut()?.remove(key)?;
    value.as_str().map(str::to_owned)
}

fn parse_deletion(text: &str) -> Result<Uuid, Problem> {
    text.parse::<Uuid>()
        .ok()
        .filter(|id| id.to_string() == text)
        .ok_or_else(unavailable)
}

/// Opens the calendar for writing, with the right to read it too: an answer that shows an
/// event, or tells whether one exists, needs both.
async fn open_write(ctx: &ModuleCtx, p: &Principal) -> Result<Store, Problem> {
    let store = Store::open(ctx, p, true).await?;
    store.readable()?;
    Ok(store)
}

/// The deletions of one calendar, the newest first. Requires the read scope and edit on the
/// calendar. A hidden, deleted or foreign calendar answers 404, like an unknown one.
async fn page(
    ctx: &ModuleCtx,
    principal: &Principal,
    name: CalendarName<'_>,
    request: &PageRequest,
    language: Language,
) -> Result<Page<EventDeletion>, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    let place = name.find(&store)?;
    if !place.edits() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let fingerprint = query_fingerprint(&json!({"calendar": place.global()}))?;
    let before: Option<Uuid> = match &request.cursor {
        None => None,
        Some(cursor) => {
            serde_json::from_value(
                ctx.cursors()
                    .open(principal, LIST_OP, fingerprint, cursor)?,
            )
            .map_err(|e| Problem::internal(&e))?
        }
    };
    let limit = request.limit();
    let (own, shared) = store.columns();
    let household = store.tx.household().uuid();
    let mut rows: Vec<StoredDeletion> = sqlx::query_as(
        "SELECT id,summary,CASE WHEN summary IS NULL THEN payload END AS payload,
                reason,kept_at,kept_at + interval '30 days' AS restorable_until
         FROM kept_events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $3 = ANY(seen_by))
           AND ($4::uuid IS NULL OR id < $4)
           AND NOT (reason='deleted' AND uid IN (
             SELECT uid FROM events
             WHERE household_id=$1
               AND (calendar_id = ANY($5) OR ($6 AND calendar_id IS NULL))
           ))
         ORDER BY id DESC LIMIT $7",
    )
    .bind(household)
    .bind(place.column())
    .bind(store.caller)
    .bind(before)
    .bind(&own)
    .bind(shared)
    .bind(i64::from(limit) + 1)
    .fetch_all(store.tx.conn())
    .await
    .map_err(database_error)?;
    store.commit().await?;
    let next_cursor = if rows.len() > limit as usize {
        rows.pop();
        rows.last()
            .map(|row| {
                ctx.cursors()
                    .seal(principal, LIST_OP, fingerprint, &json!(row.id))
            })
            .transpose()?
    } else {
        None
    };
    let items = rows
        .into_iter()
        .map(|row| {
            let summary =
                kept::shown_summary(row.summary, row.payload.as_deref()).said_in(language);
            Ok(EventDeletion {
                id: row.id,
                name: summary.name,
                reason: row.reason,
                kept_at: timestamp(row.kept_at)?,
                restorable_until: timestamp(row.restorable_until)?,
                starts_at: summary.starts_at,
            })
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    Ok(Page { items, next_cursor })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<Uuid>,
    asked: HeaderMap,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<(VaryByLanguage, Json<EventDeletionPage>), Problem> {
    let Query(request) = query.map_err(|e| invalid(&e))?;
    let language = ctx.reader_language(&p, &asked).await;
    let page = page(&ctx, &p, CalendarName::Path(id), &request, language).await?;
    Ok((
        VARY_BY_LANGUAGE,
        Json(EventDeletionPage {
            items: page.items,
            next_cursor: page.next_cursor,
        }),
    ))
}

async fn taken_id(
    tx: &mut stube_sdk::scope::HouseholdTx,
    household: Uuid,
    id: Uuid,
) -> Result<bool, Problem> {
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM events WHERE household_id=$1 AND id=$2)")
            .bind(household)
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .map_err(database_error)?;
    Ok(taken)
}

async fn taken_href(
    tx: &mut stube_sdk::scope::HouseholdTx,
    household: Uuid,
    place: Place,
    href: &str,
) -> Result<bool, Problem> {
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM events
         WHERE household_id=$1 AND href=$2 AND calendar_id IS NOT DISTINCT FROM $3)",
    )
    .bind(household)
    .bind(href)
    .bind(place.column())
    .fetch_one(tx.conn())
    .await
    .map_err(database_error)?;
    Ok(taken)
}

/// Takes the row out first, so that it does not count when a limit drops the oldest ones. A
/// restore that fails rolls back and the row stays.
async fn take_kept(store: &mut Store, place: Place, deletion: Uuid) -> Result<KeptEvent, Problem> {
    sqlx::query_as(
        "DELETE FROM kept_events
         WHERE household_id=$1 AND id=$2 AND calendar_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))
         RETURNING event_id,href,uid,payload,revision,reason",
    )
    .bind(store.tx.household().uuid())
    .bind(deletion)
    .bind(place.column())
    .bind(store.caller)
    .fetch_optional(store.tx.conn())
    .await
    .map_err(database_error)?
    .ok_or_else(unavailable)
}

/// Turns what was deleted of an event into earlier versions of it once the event is back. A
/// list leaves out a deletion whose event is there, and a later version would be lost.
/// `SKIP LOCKED` is for the same reason as in `kept`.
async fn keep_as_replaced(store: &mut Store, place: Place, uid: &str) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE kept_events SET reason='replaced'
         WHERE household_id=$1 AND id IN (
           SELECT id FROM kept_events
           WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2
             AND uid=$3 AND reason='deleted'
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(store.tx.household().uuid())
    .bind(place.column())
    .bind(uid)
    .execute(store.tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn lock_current(
    store: &mut Store,
    place: Place,
    uid: &str,
) -> Result<Option<CurrentEvent>, Problem> {
    let household = store.tx.household().uuid();
    sqlx::query_as(
        "SELECT id,href,etag,payload,revision
         FROM events
         WHERE household_id=$1 AND uid=$2 AND calendar_id IS NOT DISTINCT FROM $3
         FOR UPDATE",
    )
    .bind(household)
    .bind(uid)
    .bind(place.column())
    .fetch_optional(store.tx.conn())
    .await
    .map_err(database_error)
}

/// The first and last second in which an event can happen, and whether its text can be read.
async fn measured(payload: &str) -> Result<Option<(Option<f64>, Option<f64>)>, Problem> {
    let payload = payload.to_owned();
    tokio::task::spawn_blocking(move || {
        Resource::parse(&payload).map(|resource| crate::range(resource.span()))
    })
    .await
    .map_err(|_| Problem::core(CoreProblem::Internal))
}

/// Restores the kept version over the event that has its UID now. Nothing changes when both
/// say the same; otherwise the current version is first kept as a replaced version.
async fn restore_over_current(
    store: &mut Store,
    place: Place,
    kept: &KeptEvent,
    current: CurrentEvent,
    range: (Option<f64>, Option<f64>),
) -> Result<CalendarRestoredEvent, Problem> {
    if stube_ical::digest(&current.payload) == stube_ical::digest(&kept.payload) {
        return shown(place, current.id, current.etag, current.payload).await;
    }
    kept::keep(
        &store.ctx,
        &mut store.tx,
        place,
        kept::Reason::Replaced,
        kept::DeletedEvent {
            event_id: Some(current.id),
            href: current.href.clone(),
            uid: kept.uid.clone(),
            payload: current.payload,
            revision: current.revision,
        },
    )
    .await?;
    let (first, last) = range;
    let tag = Uuid::now_v7();
    let revision: i64 = sqlx::query_scalar(
        "UPDATE events SET etag=$1,payload=$2,indexed=true,
                revision=core.next_version(revision),unsearched=false,
                first_start=to_timestamp($5),last_end=to_timestamp($6)
         WHERE household_id=$3 AND id=$4 AND etag=$7
           AND calendar_id IS NOT DISTINCT FROM $8
         RETURNING revision",
    )
    .bind(tag)
    .bind(&kept.payload)
    .bind(store.tx.household().uuid())
    .bind(current.id)
    .bind(first)
    .bind(last)
    .bind(current.etag)
    .bind(place.column())
    .fetch_one(store.tx.conn())
    .await
    .map_err(database_error)?;
    store
        .searched(
            place.global_id()?,
            (current.id, revision, tag),
            crate::search::Words::of(&kept.payload),
        )
        .await?;
    shown(place, current.id, tag, kept.payload.clone()).await
}

async fn free_href(store: &mut Store, place: Place, preferred: &str) -> Result<String, Problem> {
    let household = store.tx.household().uuid();
    if !taken_href(&mut store.tx, household, place, preferred).await? {
        return Ok(preferred.to_owned());
    }
    loop {
        let href = format!("{}.ics", Uuid::now_v7());
        if !taken_href(&mut store.tx, household, place, &href).await? {
            return Ok(href);
        }
    }
}

/// Puts the kept version into the calendar when no event with its UID is there.
async fn restore_into_calendar(
    store: &mut Store,
    place: Place,
    kept: &KeptEvent,
    range: (Option<f64>, Option<f64>),
) -> Result<CalendarRestoredEvent, Problem> {
    let household = store.tx.household().uuid();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM events
         WHERE household_id=$1 AND calendar_id IS NOT DISTINCT FROM $2",
    )
    .bind(household)
    .bind(place.column())
    .fetch_one(store.tx.conn())
    .await
    .map_err(database_error)?;
    if count >= crate::import::MAX_EVENTS {
        return Err(Problem::core(CoreProblem::InsufficientStorage));
    }
    // Only a deletion knows the last revision of its ID. Search would ignore an earlier version
    // that comes back with an ID whose later revisions it has seen.
    let last_id = kept
        .event_id
        .filter(|_| kept.reason == kept::Reason::Deleted.as_str());
    let id = match last_id {
        Some(id) if !taken_id(&mut store.tx, household, id).await? => id,
        _ => Uuid::now_v7(),
    };
    let href = free_href(store, place, &kept.href).await?;
    let (first, last) = range;
    let etag = Uuid::now_v7();
    let revision: i64 = sqlx::query_scalar(
        "INSERT INTO events
           (household_id,id,href,uid,etag,payload,indexed,first_start,last_end,
            calendar_id,revision,unsearched)
         VALUES ($1,$2,$3,$4,$5,$6,true,to_timestamp($7),to_timestamp($8),$9,
                 core.next_version(GREATEST($10,0)),false)
         RETURNING revision",
    )
    .bind(household)
    .bind(id)
    .bind(&href)
    .bind(&kept.uid)
    .bind(etag)
    .bind(&kept.payload)
    .bind(first)
    .bind(last)
    .bind(place.column())
    .bind(kept.revision)
    .fetch_one(store.tx.conn())
    .await
    .map_err(database_error)?;
    store
        .searched(
            place.global_id()?,
            (id, revision, etag),
            crate::search::Words::of(&kept.payload),
        )
        .await?;
    keep_as_replaced(store, place, &kept.uid).await?;
    shown(place, id, etag, kept.payload.clone()).await
}

async fn restore_event(
    store: &mut Store,
    place: Place,
    deletion: Uuid,
) -> Result<CalendarRestoredEvent, Problem> {
    store.lock(place).await?;
    let kept = take_kept(store, place, deletion).await?;
    let range = measured(&kept.payload).await?.ok_or_else(unreadable_kept)?;
    let current = lock_current(store, place, &kept.uid).await?;
    match current {
        Some(current) => restore_over_current(store, place, &kept, current, range).await,
        None => restore_into_calendar(store, place, &kept, range).await,
    }
}

/// What the restore answer shows of an event, as `GET /events/{id}` does, and its ID and
/// calendar for the caller.
async fn shown(
    place: Place,
    id: Uuid,
    etag: Uuid,
    payload: String,
) -> Result<CalendarRestoredEvent, Problem> {
    let calendar = place.global();
    let global = calendar.clone();
    let (payload, event, has_reminder) = tokio::task::spawn_blocking(move || {
        let (event, has_reminder) = match details(&payload, None) {
            Ok(found) => (
                Some(CalendarEventFields::of(
                    global,
                    &found.fields,
                    &found.reminders,
                )),
                !found.reminders.is_empty(),
            ),
            Err(_) => (None, false),
        };
        (payload, event, has_reminder)
    })
    .await
    .map_err(|_| Problem::core(CoreProblem::Internal))?;
    Ok(CalendarRestoredEvent {
        id: format!("stube:calendar:event:{id}"),
        etag: format!("\"{etag}\""),
        calendar,
        ical: payload,
        event,
        has_reminder,
    })
}

fn body(bytes: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(bytes).map_err(|e| Problem::internal(&e))
}

/// Whether an earlier answer may be given again: who has lost the calendar since gets the
/// 404 of an unknown one.
fn still_theirs(store: &Store, answer: &Value) -> Result<(), Problem> {
    let calendar = answer["calendar"].as_str().ok_or_else(unavailable)?;
    let _ = store.named(calendar)?.editable()?;
    Ok(())
}

async fn restore_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((id, deletion)): Path<(Uuid, String)>,
    completion: Option<Extension<IdempotencyCompletion>>,
    replay: Option<Extension<StoredResponse>>,
) -> Result<Response, Problem> {
    let mut store = open_write(&ctx, &p).await?;
    let place = store.numbered(id)?.editable()?;
    let stored = if let Some(Extension(stored)) = replay {
        still_theirs(&store, &body(&stored.body)?)?;
        stored
    } else {
        let deletion = parse_deletion(&deletion)?;
        let restored = restore_event(&mut store, place, deletion).await?;
        let response = revision_answer(200, &restored.etag, &restored)?;
        if let Some(Extension(ticket)) = completion {
            ticket.complete(store.tx.conn(), &response).await?;
        }
        response
    };
    store.commit().await?;
    respond(stored)
}

pub(crate) async fn restore_tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let mut store = open_write(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&store, value)?;
        value.clone()
    } else {
        let calendar = take(&mut args, "calendar").ok_or_else(|| {
            field(
                "/calendar",
                "Name the calendar from calendar_list_calendars.",
            )
        })?;
        let place = store.named(&calendar)?.editable()?;
        let deletion = take(&mut args, "deletion").ok_or_else(|| {
            field(
                "/deletion",
                "Name the deletion from calendar_list_deletions.",
            )
        })?;
        let deletion = parse_deletion(&deletion).map_err(|_| {
            field(
                "/deletion",
                "Name the deletion from calendar_list_deletions.",
            )
        })?;
        let value = json!(restore_event(&mut store, place, deletion).await?);
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut store.tx, &value).await?;
        }
        value
    };
    store.commit().await?;
    Ok(value)
}

pub(crate) async fn list_tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let calendar = take(&mut args, "calendar").ok_or_else(|| {
        field(
            "/calendar",
            "Name the calendar from calendar_list_calendars.",
        )
    })?;
    let request: PageRequest = crate::edit::input(serde_json::from_value(args))?;
    let page = page(
        ctx,
        call.principal(),
        CalendarName::Tool(&calendar),
        &request,
        Language::English,
    )
    .await?;
    Ok(json!(page))
}

/// What an assistant asks before it restores an event: the calendar, whether a current
/// version is replaced, and the event's name. The name comes last, so that it cannot stand in
/// for the rest. Who may not read gets back only the ID that they sent.
pub(crate) async fn question(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Option<String> {
    let sent = args["deletion"].as_str()?;
    Some(
        described(ctx, p, args["calendar"].as_str()?, sent)
            .await
            .unwrap_or_else(|| sent.to_owned()),
    )
}

async fn described(
    ctx: &ModuleCtx,
    p: &Principal,
    calendar: &str,
    deletion: &str,
) -> Option<String> {
    let mut store = open_write(ctx, p).await.ok()?;
    let place = store.named(calendar).ok()?.editable().ok()?;
    let deletion_id = deletion.parse::<Uuid>().ok()?;
    let kept: KeptDescription = sqlx::query_as(
        "SELECT summary,payload,uid FROM kept_events
         WHERE household_id=$1 AND id=$2 AND calendar_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))",
    )
    .bind(store.tx.household().uuid())
    .bind(deletion_id)
    .bind(place.column())
    .bind(store.caller)
    .fetch_optional(store.tx.conn())
    .await
    .ok()??;
    let current: Option<String> = sqlx::query_scalar(
        "SELECT payload FROM events
         WHERE household_id=$1 AND uid=$2 AND calendar_id IS NOT DISTINCT FROM $3",
    )
    .bind(store.tx.household().uuid())
    .bind(&kept.uid)
    .bind(place.column())
    .fetch_optional(store.tx.conn())
    .await
    .ok()?;
    let words = store.words(ctx, place).await.ok()?;
    store.commit().await.ok()?;
    let replaces = if current
        .is_some_and(|current| stube_ical::digest(&current) != stube_ical::digest(&kept.payload))
    {
        ", replaces the current version, which is kept"
    } else {
        ""
    };
    let summary = kept::shown_summary(kept.summary, Some(&kept.payload)).said_in(Language::English);
    let name = if summary.name.contains(char::is_alphanumeric) {
        summary.name.as_str()
    } else {
        deletion
    };
    Some(format!("{words}{replaces}: {name}"))
}

fn calendar_path() -> Parameter {
    crate::deleted::calendar_id()
}

fn deletion_path() -> Parameter {
    let mut id = parameter("deletion", ParameterIn::Path, Required::True);
    id.description = Some("The deletion's UUID from the list of deletions".into());
    id
}

fn query_parameter(name: &str, description: &str, type_: Type) -> Parameter {
    let mut parameter = parameter(name, ParameterIn::Query, Required::False);
    parameter.description = Some(description.into());
    let schema = ObjectBuilder::new().schema_type(type_).build();
    parameter.schema = Some(Schema::Object(schema).into());
    parameter
}

fn schemas() -> Vec<(&'static str, RefOr<Schema>)> {
    let mut schemas = vec![
        ("EventDeletion", EventDeletion::schema()),
        ("EventDeletionPage", EventDeletionPage::schema()),
        ("CalendarRestoredEvent", CalendarRestoredEvent::schema()),
    ];
    schemas.extend(fields::schemas());
    schemas
}

pub(crate) fn routes() -> [RouteSpec; 2] {
    let listed = operation(
        "listEventDeletions",
        "EventDeletionPage",
        "What was deleted or replaced in the calendar in the last 30 days, the newest first",
        false,
    )
    .parameter(calendar_path())
    .parameter(query_parameter(
        "cursor",
        "The next_cursor of the page before",
        Type::String,
    ))
    .parameter(query_parameter(
        "limit",
        "Rows for each page, 50 by default, at most 200",
        Type::Integer,
    ))
    .response(
        "403",
        ApiResponse::new("The caller cannot change what is in the calendar"),
    )
    .response(
        "404",
        ApiResponse::new("Unknown, deleted or hidden calendar"),
    )
    .build();
    let restored = operation(
        "restoreCalendarEvent",
        "CalendarRestoredEvent",
        "The restored event. The quoted ETag identifies this revision",
        true,
    )
    .description(Some(
        "Bring back an event or an earlier version deleted from this calendar in the last 30 days. When an event with the same UID is there, its current version is kept as a replaced version first",
    ))
    .parameter(calendar_path())
    .parameter(deletion_path())
    .response(
        "403",
        ApiResponse::new("The caller cannot change what is in the calendar"),
    )
    .response(
        "404",
        ApiResponse::new("Unknown or hidden calendar or deletion, or the 30 days are over"),
    )
    .response(
        "409",
        ApiResponse::new(
            "The kept event cannot be read (urn:stube:problem:calendar:unreadable), or a request with the same Idempotency-Key is still running (urn:stube:problem:conflict)",
        ),
    )
    .response("507", ApiResponse::new("The calendar is full"))
    .build();
    [
        RouteSpec::new(1, Method::GET, PATH, get(list), listed).with_components(components([
            ("EventDeletion", EventDeletion::schema()),
            ("EventDeletionPage", EventDeletionPage::schema()),
        ])),
        RouteSpec::new(1, Method::POST, RESTORE, post(restore_route), restored)
            .with_components(components(schemas()))
            .with_meta(
                RouteMeta::rest(&Method::POST)
                    .with_idempotency(IdempotencyMode::ReplayAuthorized)
                    .with_extra_scope("calendar:read"),
            ),
    ]
}

pub(crate) fn tools() -> Result<[ToolSpec; 2], stube_sdk::mcp::IncompleteTool> {
    let calendar = json!({"type":"string","description":"The ID of the calendar from calendar_list_calendars"});
    let deletion = json!({"type":"string","format":"uuid",
        "description":"The deletion's UUID from the list of deletions"});
    Ok([
        ToolSpec::builder(
            "list_deletions",
            "Recently deleted events",
            "List the events deleted or replaced in one calendar in the last 30 days, the newest first. Only for someone who can change the calendar. calendar is the ID from calendar_list_calendars. Each row is a deletion that calendar_restore_event brings back by its id. Pass next_cursor as cursor to continue.",
        )
        .title_in("de", "Kürzlich gelöschte Termine anzeigen")
        .input_schema(json!({"type":"object","additionalProperties":false,"required":["calendar"],
            "properties":{"calendar":calendar,
                         "limit":{"type":"integer","minimum":0},
                         "cursor":{"type":"string"}}}))
        .output_schema(inline("EventDeletionPage", &schemas()))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()?,
        ToolSpec::builder(
            "restore_event",
            "Restore a deleted event",
            "Bring back an event that was deleted from a calendar in the last 30 days, or an earlier version of it. calendar and deletion come from calendar_list_deletions. When an event with the same UID is in the calendar, its current version is kept as a replaced version first. The person is asked each time.",
        )
        .title_in("de", "Gelöschten Termin wiederherstellen")
        .input_schema(json!({"type":"object","additionalProperties":false,
            "required":["calendar","deletion"],
            "properties":{"calendar":calendar,"deletion":deletion}}))
        .output_schema(inline("CalendarRestoredEvent", &schemas()))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("POST", RESTORE)
        .build()?,
    ])
}
