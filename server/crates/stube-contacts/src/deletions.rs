//! Listing what was deleted from an address book and bringing one contact back, the same over
//! REST and for an assistant. A kept row belongs to its book and to the people who saw it; an
//! added book hides older rows from people whose access came later.
use crate::{
    Books, Card, Place,
    api::{
        transfer,
        write::{Repeat, answer, body, field, input, respond, take},
    },
    birthdays, kept,
    kept::{DeletedCard, Reason},
    search::Words,
    storage::{MOST_CARDS, database_error},
    summaries::{self, Summary},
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
use stube_sdk::{
    CoreProblem, FieldError, Language, ModuleCtx, ModuleError, Page, PageRequest, Principal,
    Problem, RouteMeta, RouteSpec,
    db::sqlx::{self, types::Json as SqlJson},
    http::{HouseholdPrincipal, Json},
    language::{VARY_BY_LANGUAGE, VaryByLanguage},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::openapi::Components,
    query_fingerprint,
    route::IdempotencyMode,
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use stube_vcard::same_lines;
use uuid::Uuid;

const PATH: &str = "/books/{id}/deletions";
const RESTORE: &str = "/books/{id}/deletions/{deletion}/restore";
const LIST_OP: &str = "contacts_list_deletions";

/// A contact that can come back from one address book.
#[derive(Debug, Serialize)]
struct ContactDeletion {
    /// The deletion ID that brings it back.
    id: Uuid,
    name: String,
    /// `deleted` when the contact was removed, `replaced` for an earlier version.
    reason: String,
    kept_at: String,
    restorable_until: String,
}

#[derive(Debug, sqlx::FromRow)]
struct StoredDeletion {
    id: Uuid,
    summary: Option<SqlJson<Summary>>,
    /// Only without a summary, because a card can hold a photo of 1 MiB.
    payload: Option<String>,
    reason: String,
    kept_at: OffsetDateTime,
    restorable_until: OffsetDateTime,
}

#[derive(Debug, sqlx::FromRow)]
struct KeptCard {
    card_id: Option<Uuid>,
    href: String,
    uid: String,
    payload: String,
    revision: i64,
    reason: String,
}

#[derive(Debug, sqlx::FromRow)]
struct CurrentCard {
    id: Option<Uuid>,
    href: String,
    etag: Uuid,
    payload: String,
    summary: Option<SqlJson<Value>>,
    revision: i64,
}

/// Which name a request or a tool call gives its address book.
#[derive(Clone, Copy)]
enum BookName<'a> {
    /// The module-local UUID in a path.
    Path(&'a str),
    /// The global ID in a tool argument.
    Tool(&'a str),
}

impl BookName<'_> {
    fn find(self, books: &Books) -> Result<Place, Problem> {
        match self {
            Self::Path(id) => books.numbered(id),
            Self::Tool(id) => books.named(id),
        }
    }
}

fn invalid(error: &impl ToString) -> Problem {
    Problem::validation([FieldError::new("", error.to_string())])
}

fn unavailable() -> Problem {
    Problem::core(CoreProblem::NotFound)
}

fn internal() -> Problem {
    Problem::core(CoreProblem::Internal)
}

/// Has a type of its own, because the gateway answers a repeated request with `conflict` while
/// the first one still runs.
fn unreadable_kept() -> Problem {
    Problem::module(
        "contacts",
        "unreadable",
        StatusCode::CONFLICT,
        "Unreadable contact",
    )
    .with_detail("This contact cannot be read and so cannot be restored.")
}

fn timestamp(time: OffsetDateTime) -> Result<String, Problem> {
    time.format(&Rfc3339).map_err(|e| Problem::internal(&e))
}

/// The name of a kept contact: from its summary, or read from the payload when the summary was
/// never stored. A card that cannot be read gets the words that the list of contacts uses.
fn kept_name(
    summary: Option<SqlJson<Summary>>,
    payload: Option<&str>,
    language: Language,
) -> String {
    let SqlJson(summary) = summary
        .or_else(|| {
            payload
                .and_then(Card::parse)
                .map(|card| summaries::of(&card))
        })
        .unwrap_or_else(summaries::unreadable);
    summary.said_in(language).name
}

/// The books that the caller can see, for the live UIDs of a phone move.
fn visible_books(books: &Books) -> (Vec<Uuid>, bool) {
    let places: Vec<_> = books.places().collect();
    summaries::columns(&places)
}

/// The deletions of one address book, the newest first. Requires the read scope and edit on
/// the book. A hidden, deleted or foreign book answers 404, like an unknown one.
async fn page(
    ctx: &ModuleCtx,
    principal: &Principal,
    name: BookName<'_>,
    request: &PageRequest,
    language: Language,
) -> Result<Page<ContactDeletion>, Problem> {
    let mut books = Books::open(ctx, principal, false).await?;
    let place = name.find(&books)?;
    if !books.edits(place) {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let fingerprint = query_fingerprint(&json!({"book": place.global()}))?;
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
    let (own, shared) = visible_books(&books);
    let household = books.tx.household().uuid();
    let mut rows: Vec<StoredDeletion> = sqlx::query_as(
        "SELECT id,summary,CASE WHEN summary IS NULL THEN payload END AS payload,
                reason,kept_at,kept_at + interval '30 days' AS restorable_until
         FROM kept_cards
         WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $3 = ANY(seen_by))
           AND ($4::uuid IS NULL OR id < $4)
           AND NOT (reason='deleted' AND uid IN (
             SELECT uid FROM cards
             WHERE household_id=$1
               AND (book_id=ANY($5) OR ($6 AND book_id IS NULL))
           ))
         ORDER BY id DESC LIMIT $7",
    )
    .bind(household)
    .bind(place.column())
    .bind(books.caller)
    .bind(before)
    .bind(&own)
    .bind(shared)
    .bind(i64::from(limit) + 1)
    .fetch_all(books.tx.conn())
    .await
    .map_err(database_error)?;
    books.commit().await?;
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
            Ok(ContactDeletion {
                id: row.id,
                name: kept_name(row.summary, row.payload.as_deref(), language),
                reason: row.reason,
                kept_at: timestamp(row.kept_at)?,
                restorable_until: timestamp(row.restorable_until)?,
            })
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    Ok(Page { items, next_cursor })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    asked: HeaderMap,
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<(VaryByLanguage, Json<Page<ContactDeletion>>), Problem> {
    let Query(request) = query.map_err(|e| invalid(&e))?;
    let language = ctx.reader_language(&p, &asked).await;
    let page = page(&ctx, &p, BookName::Path(&id), &request, language).await?;
    Ok((VARY_BY_LANGUAGE, Json(page)))
}

async fn taken_id(
    tx: &mut stube_sdk::scope::HouseholdTx,
    household: Uuid,
    id: Uuid,
) -> Result<bool, Problem> {
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM cards WHERE household_id=$1 AND id=$2)")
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
        "SELECT EXISTS(SELECT 1 FROM cards
         WHERE household_id=$1 AND href=$2 AND book_id IS NOT DISTINCT FROM $3)",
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
async fn take_kept(books: &mut Books, place: Place, deletion: Uuid) -> Result<KeptCard, Problem> {
    sqlx::query_as(
        "DELETE FROM kept_cards
         WHERE household_id=$1 AND id=$2 AND book_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))
         RETURNING card_id,href,uid,payload,revision,reason",
    )
    .bind(books.tx.household().uuid())
    .bind(deletion)
    .bind(place.column())
    .bind(books.caller)
    .fetch_optional(books.tx.conn())
    .await
    .map_err(database_error)?
    .ok_or_else(unavailable)
}

/// Turns what was deleted of a contact into earlier versions of it once the contact is back. A
/// list leaves out a deletion whose contact is there, and a later version would be lost.
/// `SKIP LOCKED` is for the same reason as in `kept`.
async fn keep_as_replaced(books: &mut Books, place: Place, uid: &str) -> Result<(), Problem> {
    sqlx::query(
        "UPDATE kept_cards SET reason='replaced'
         WHERE household_id=$1 AND id IN (
           SELECT id FROM kept_cards
           WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2
             AND uid=$3 AND reason='deleted'
           FOR UPDATE SKIP LOCKED
         )",
    )
    .bind(books.tx.household().uuid())
    .bind(place.column())
    .bind(uid)
    .execute(books.tx.conn())
    .await
    .map_err(database_error)?;
    Ok(())
}

async fn lock_current(
    books: &mut Books,
    place: Place,
    uid: &str,
) -> Result<Option<CurrentCard>, Problem> {
    let household = books.tx.household().uuid();
    sqlx::query_as(
        "SELECT id,href,etag,payload,summary,revision
         FROM cards
         WHERE household_id=$1 AND uid=$2 AND book_id IS NOT DISTINCT FROM $3
         FOR UPDATE",
    )
    .bind(household)
    .bind(uid)
    .bind(place.column())
    .fetch_optional(books.tx.conn())
    .await
    .map_err(database_error)
}

/// Restores the kept version over the card that has its UID now. Nothing changes when both
/// say the same; otherwise the current version is first kept as a replaced version.
async fn restore_over_current(
    books: &mut Books,
    place: Place,
    kept: &KeptCard,
    card: &Card<'_>,
    current: CurrentCard,
) -> Result<Value, Problem> {
    if same_lines(&current.payload, &kept.payload) {
        let card = Card::parse(&current.payload).ok_or_else(internal)?;
        return Ok(crate::details::shown(
            place,
            &current.href,
            current.etag,
            &card,
        ));
    }
    kept::keep(
        &books.ctx,
        &mut books.tx,
        place,
        Reason::Replaced,
        DeletedCard {
            id: current.id,
            href: current.href.clone(),
            uid: kept.uid.clone(),
            payload: current.payload,
            summary: current.summary,
            revision: current.revision,
        },
    )
    .await?;
    let etag = books
        .replace(place, &current.href, current.etag, card)
        .await?;
    Ok(crate::details::shown(place, &current.href, etag, card))
}

async fn free_href(books: &mut Books, place: Place, preferred: &str) -> Result<String, Problem> {
    let household = books.tx.household().uuid();
    if !taken_href(&mut books.tx, household, place, preferred).await? {
        return Ok(preferred.to_owned());
    }
    loop {
        let href = format!("{}.vcf", Uuid::now_v7());
        if !taken_href(&mut books.tx, household, place, &href).await? {
            return Ok(href);
        }
    }
}

/// Puts the kept version into the book when no card with its UID is there.
async fn restore_into_book(
    books: &mut Books,
    place: Place,
    kept: &KeptCard,
    card: &Card<'_>,
) -> Result<Value, Problem> {
    let household = books.tx.household().uuid();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM cards
         WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2",
    )
    .bind(household)
    .bind(place.column())
    .fetch_one(books.tx.conn())
    .await
    .map_err(database_error)?;
    if count >= MOST_CARDS {
        return Err(Problem::core(CoreProblem::InsufficientStorage));
    }
    // Only a deletion knows the last revision of its ID. Search would ignore an earlier version
    // that comes back with an ID whose later revisions it has seen.
    let last_id = kept
        .card_id
        .filter(|_| kept.reason == Reason::Deleted.as_str());
    let id = match last_id {
        Some(id) if !taken_id(&mut books.tx, household, id).await? => id,
        _ => Uuid::now_v7(),
    };
    let href = free_href(books, place, &kept.href).await?;
    let etag = Uuid::now_v7();
    let summary = summaries::of(card);
    let birthday = birthdays::of(card);
    let revision: i64 = sqlx::query_scalar(
        "INSERT INTO cards
           (household_id,href,uid,etag,payload,summary,book_id,id,birthday,revision)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,core.next_version(GREATEST($10,0)))
         RETURNING revision",
    )
    .bind(household)
    .bind(&href)
    .bind(&kept.uid)
    .bind(etag)
    .bind(&kept.payload)
    .bind(&summary)
    .bind(place.column())
    .bind(id)
    .bind(&birthday)
    .bind(kept.revision)
    .fetch_one(books.tx.conn())
    .await
    .map_err(database_error)?;
    books
        .found(place, (id, revision, etag), Words::of(card))
        .await?;
    keep_as_replaced(books, place, &kept.uid).await?;
    Ok(crate::details::shown(place, &href, etag, card))
}

async fn restore_card(books: &mut Books, place: Place, deletion: Uuid) -> Result<Value, Problem> {
    books.lock(place).await?;
    let kept = take_kept(books, place, deletion).await?;
    let card = Card::parse(&kept.payload).ok_or_else(unreadable_kept)?;
    let current = lock_current(books, place, &kept.uid).await?;
    match current {
        Some(current) => restore_over_current(books, place, &kept, &card, current).await,
        None => restore_into_book(books, place, &kept, &card).await,
    }
}

async fn restore_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((id, deletion)): Path<(String, String)>,
    (completion, replay): Repeat,
) -> Result<Response, Problem> {
    let mut books = transfer::open(&ctx, &p).await?;
    let place = books.numbered(&id)?;
    if let Some(Extension(stored)) = replay {
        transfer::still_theirs(&books, &body(&stored.body)?)?;
        return respond(books, stored).await;
    }
    let deletion = parse_deletion(&deletion)?;
    let value = restore_card(&mut books, place, deletion).await?;
    answer(books, completion, 200, &value).await
}

async fn restore_tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    let mut books = transfer::open(ctx, p).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        transfer::still_theirs(&books, value)?;
        value.clone()
    } else {
        let book =
            take(&mut args, "book").ok_or_else(|| field("/book", "Name the address book."))?;
        let place = books.named(&book)?;
        let deletion = take(&mut args, "deletion").ok_or_else(|| {
            field(
                "/deletion",
                "Name the deletion from contacts_list_deletions.",
            )
        })?;
        let deletion = parse_deletion(&deletion).map_err(|_| {
            field(
                "/deletion",
                "Name the deletion from contacts_list_deletions.",
            )
        })?;
        let value = restore_card(&mut books, place, deletion).await?;
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut books.tx, &value).await?;
        }
        value
    };
    books.commit().await?;
    Ok(value)
}

async fn list_tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let book = take(&mut args, "book").ok_or_else(|| field("/book", "Name the address book."))?;
    let request: PageRequest = input(args)?;
    let page = page(
        ctx,
        call.principal(),
        BookName::Tool(&book),
        &request,
        Language::English,
    )
    .await?;
    Ok(json!(page))
}

/// Answers a tool call, or `None` for a tool of another file.
pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: &mut Value,
) -> Option<Result<Value, Problem>> {
    match action {
        "list_deletions" => Some(list_tool(ctx, call, args.take()).await),
        "restore_card" => Some(restore_tool(ctx, call, args.take()).await),
        _ => None,
    }
}

/// What an assistant asks before it restores a contact: the address book, whether a current
/// version is replaced, and the contact's name. The name comes last, so that it cannot stand in
/// for the rest. Who may not read gets back only the ID that they sent.
pub(crate) async fn question(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Option<String> {
    let sent = args["deletion"].as_str()?;
    Some(
        described(ctx, p, args["book"].as_str()?, sent)
            .await
            .unwrap_or_else(|| sent.to_owned()),
    )
}

async fn described(ctx: &ModuleCtx, p: &Principal, book: &str, deletion: &str) -> Option<String> {
    let mut books = transfer::open(ctx, p).await.ok()?;
    let place = books.named(book).ok()?;
    let (summary, payload, uid): (Option<SqlJson<Summary>>, String, String) = sqlx::query_as(
        "SELECT summary,payload,uid FROM kept_cards
         WHERE household_id=$1 AND id=$2 AND book_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))",
    )
    .bind(books.tx.household().uuid())
    .bind(deletion.parse::<Uuid>().ok()?)
    .bind(place.column())
    .bind(books.caller)
    .fetch_optional(books.tx.conn())
    .await
    .ok()??;
    let current: Option<String> = sqlx::query_scalar(
        "SELECT payload FROM cards
         WHERE household_id=$1 AND uid=$2 AND book_id IS NOT DISTINCT FROM $3",
    )
    .bind(books.tx.household().uuid())
    .bind(&uid)
    .bind(place.column())
    .fetch_optional(books.tx.conn())
    .await
    .ok()?;
    let words = books.words(place).await.ok()?;
    books.commit().await.ok()?;
    let replaces = if current.is_some_and(|current| !same_lines(&current, &payload)) {
        ", replaces the current version, which is kept"
    } else {
        ""
    };
    let name = kept_name(summary, Some(&payload), Language::English);
    let name = if name.contains(char::is_alphanumeric) {
        &name
    } else {
        deletion
    };
    Some(format!("{words}{replaces}: {name}"))
}

fn reason_schema() -> Value {
    json!({"type":"string","enum":["deleted","replaced"],
        "description":"deleted when the contact was removed, replaced for an earlier version."})
}

fn deletion_schema(reason: &Value) -> Value {
    json!({"type":"object","required":["id","name","reason","kept_at","restorable_until"],"properties":{
        "id":{"type":"string","format":"uuid","description":"The deletion ID that brings it back."},
        "name":{"type":"string","description":"The name that the list shows."},
        "reason":reason,
        "kept_at":{"type":"string","format":"date-time"},
        "restorable_until":{"type":"string","format":"date-time"}}})
}

fn page_schema(items: &Value) -> Value {
    json!({"type":"object","required":["items","next_cursor"],"properties":{
        "items":{"type":"array","items":items},
        "next_cursor":{"type":["string","null"]}}})
}

fn components() -> Result<Components, ModuleError> {
    serde_json::from_value(json!({"schemas":{
        "ContactDeletionReason":reason_schema(),
        "ContactDeletion":deletion_schema(&json!({"$ref":"#/components/schemas/ContactDeletionReason"})),
        "ContactDeletionPage":page_schema(&json!({"$ref":"#/components/schemas/ContactDeletion"}))
    }}))
    .map_err(|e| ModuleError(e.to_string()))
}

pub(crate) fn contribute(out: &mut stube_sdk::Contributions) -> Result<(), ModuleError> {
    let deletion = deletion_schema(&reason_schema());
    let components = components()?;
    let id = json!({"type":"string","format":"uuid"});
    let limit = json!({"type":"integer","minimum":0});
    let cursor = json!({"type":"string"});
    let operation = serde_json::from_value(json!({
        "operationId":"listContactDeletions","tags":["contacts"],
        "parameters":[
            {"in":"path","required":true,"name":"id","schema":id,
             "description":"The address book's module-local UUID, the last part of its global ID"},
            {"in":"query","required":false,"name":"cursor","schema":cursor},
            {"in":"query","required":false,"name":"limit","schema":limit}],
        "responses":{
            "200":{
                "description":"What was deleted or replaced in the address book in the last 30 days, the newest first",
                "content":{"application/json":{"schema":{"$ref":"#/components/schemas/ContactDeletionPage"}}}
            },
            "403":{"description":"The caller cannot change what is in the address book"},
            "404":{"description":"Unknown, deleted or hidden address book"}
        }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    out.add(
        RouteSpec::new(1, Method::GET, PATH, get(list), operation)
            .with_components(components.clone()),
    );
    out.add(
        ToolSpec::builder(
            "list_deletions",
            "Recently deleted contacts",
            "List the contacts deleted or replaced in one address book in the last 30 days, the newest first. Only for someone who can change the address book. book is the ID from contacts_list_books. Each row is a deletion that contacts_restore_card brings back by its id. Pass next_cursor as cursor to continue.",
        )
        .title_in("de", "Kürzlich gelöschte Kontakte anzeigen")
        .input_schema(json!({"type":"object","additionalProperties":false,"required":["book"],
            "properties":{"book":{"type":"string","description":"The ID of the address book from contacts_list_books"},
                         "limit":limit,"cursor":cursor}}))
        .output_schema(page_schema(&deletion))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(true, false, true, false))
        .rest_counterpart("GET", PATH)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );

    let named = |name: &str| json!({"application/json":{"schema":{"$ref":format!("#/components/schemas/{name}")}}});
    let restore = serde_json::from_value(json!({
        "operationId":"restoreContact","tags":["contacts"],
        "description":"Bring back a contact or an earlier version deleted from this address book in the last 30 days. When a contact with the same UID is there, its current version is kept as a replaced version first. The answer is the contact, as after a change",
        "parameters":[
            {"in":"path","required":true,"name":"id","schema":id,
             "description":"The address book's module-local UUID, the last part of its global ID"},
            {"in":"path","required":true,"name":"deletion","schema":id,
             "description":"The deletion's UUID from the list of deletions"}],
        "responses":{
            "200":{"description":"The restored contact. The quoted ETag is its new revision",
                "headers":{"ETag":{"schema":{"type":"string"},"description":"The new revision"}},
                "content":named("ContactCard")},
            "403":{"description":"The caller cannot change what is in the address book"},
            "404":{"description":"Unknown or hidden address book or deletion, or the 30 days are over"},
            "409":{"description":"`urn:stube:problem:contacts:unreadable`: the kept contact cannot be read and so cannot be restored. `urn:stube:problem:conflict`: the first request with this `Idempotency-Key` still runs"},
            "507":{"description":"The address book is full"}
        }}))
    .map_err(|e| ModuleError(e.to_string()))?;
    out.add(
        RouteSpec::new(1, Method::POST, RESTORE, post(restore_route), restore)
            .with_components({
                let mut all = crate::details::components(crate::details::schemas());
                all.schemas.extend(components.schemas);
                all
            })
            .with_meta(
                RouteMeta::rest(&Method::POST)
                    .with_idempotency(IdempotencyMode::ReplayAuthorized)
                    .with_extra_scope("contacts:read"),
            ),
    );
    out.add(
        ToolSpec::builder(
            "restore_card",
            "Restore a deleted contact",
            "Bring back a contact that was deleted from an address book in the last 30 days, or an earlier version of it. book and deletion come from contacts_list_deletions. When a contact with the same UID is in the book, its current version is kept as a replaced version first. The person is asked each time.",
        )
        .title_in("de", "Gelöschten Kontakt wiederherstellen")
        .input_schema(json!({"type":"object","additionalProperties":false,
            "required":["book","deletion"],
            "properties":{
                "book":{"type":"string","description":"The ID of the address book from contacts_list_books"},
                "deletion":{"type":"string","format":"uuid",
                    "description":"The deletion ID from contacts_list_deletions"}}}))
        .output_schema(crate::details::card_schema())
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("POST", RESTORE)
        .build()
        .map_err(|e| ModuleError(e.to_string()))?,
    );
    Ok(())
}

fn parse_deletion(text: &str) -> Result<Uuid, Problem> {
    text.parse::<Uuid>()
        .ok()
        .filter(|id| id.to_string() == text)
        .ok_or_else(unavailable)
}
