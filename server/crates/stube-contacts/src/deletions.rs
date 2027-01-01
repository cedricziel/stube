//! Listing what was deleted from an address book and bringing one contact back, the same over
//! REST and for an assistant. A kept row belongs to its book and to the people who saw it; an
//! added book hides older rows from people whose access came later.
use crate::{
    Books, Card, Place,
    api::{
        missing,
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
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, FieldError, ModuleCtx, ModuleError, Page, PageRequest, Principal, Problem,
    RouteMeta, RouteSpec,
    db::sqlx::{self, types::Json as SqlJson},
    http::HouseholdPrincipal,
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
    payload: String,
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

fn timestamp(time: OffsetDateTime) -> Result<String, Problem> {
    time.format(&Rfc3339).map_err(|e| Problem::internal(&e))
}

/// The name of a kept contact: from its summary, or read from the payload when the summary was
/// never stored. A card that cannot be read gets the words that the list of contacts uses.
fn kept_name(row: &StoredDeletion) -> String {
    if let Some(SqlJson(summary)) = &row.summary
        && !summary.name.is_empty()
    {
        return summary.name.clone();
    }
    if let Some(card) = Card::parse(&row.payload) {
        let name = card.summary().name;
        if !name.is_empty() {
            return name;
        }
    }
    let SqlJson(unreadable) = summaries::unreadable();
    unreadable.name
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
        "SELECT id,summary,payload,reason,kept_at,kept_at + interval '30 days' AS restorable_until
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
        .iter()
        .map(|row| {
            Ok(ContactDeletion {
                id: row.id,
                name: kept_name(row),
                reason: row.reason.clone(),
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
    query: Result<Query<PageRequest>, QueryRejection>,
) -> Result<stube_sdk::http::Json<Page<ContactDeletion>>, Problem> {
    let Query(request) = query.map_err(|e| invalid(&e))?;
    let page = page(&ctx, &p, BookName::Path(&id), &request).await?;
    Ok(stube_sdk::http::Json(page))
}

/// Opens the books for restoring: both the read and the write scope are needed, because the
/// answer names the restored contact and a hidden row must look like an unknown one.
async fn open_restore(ctx: &ModuleCtx, principal: &Principal) -> Result<Books, Problem> {
    let books = Books::open(ctx, principal, true).await?;
    books.readable()?;
    Ok(books)
}

async fn next_version(
    tx: &mut stube_sdk::scope::HouseholdTx,
    revision: i64,
) -> Result<i64, Problem> {
    sqlx::query_scalar("SELECT core.next_version($1)")
        .bind(revision)
        .fetch_one(tx.conn())
        .await
        .map_err(database_error)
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

async fn remove_kept(
    tx: &mut stube_sdk::scope::HouseholdTx,
    household: Uuid,
    deletion: Uuid,
) -> Result<(), Problem> {
    sqlx::query("DELETE FROM kept_cards WHERE household_id=$1 AND id=$2")
        .bind(household)
        .bind(deletion)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
    Ok(())
}

async fn lock_kept(books: &mut Books, place: Place, deletion: Uuid) -> Result<KeptCard, Problem> {
    let household = books.tx.household().uuid();
    let caller = books.caller;
    sqlx::query_as(
        "SELECT card_id,href,uid,payload,revision
         FROM kept_cards
         WHERE household_id=$1 AND id=$2 AND book_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))
         FOR UPDATE",
    )
    .bind(household)
    .bind(deletion)
    .bind(place.column())
    .bind(caller)
    .fetch_optional(books.tx.conn())
    .await
    .map_err(database_error)?
    .ok_or_else(unavailable)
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
    deletion: Uuid,
    kept: &KeptCard,
    current: CurrentCard,
) -> Result<Value, Problem> {
    let household = books.tx.household().uuid();
    if same_lines(&current.payload, &kept.payload) {
        let card = Card::parse(&current.payload).ok_or_else(internal)?;
        remove_kept(&mut books.tx, household, deletion).await?;
        return Ok(crate::details::shown(
            place,
            &current.href,
            current.etag,
            &card,
        ));
    }
    let kept_card = Card::parse(&kept.payload).ok_or_else(internal)?;
    let revision = next_version(&mut books.tx, current.revision).await?;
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
            revision,
        },
    )
    .await?;
    let etag = books
        .replace(place, &current.href, current.etag, &kept_card)
        .await?;
    remove_kept(&mut books.tx, household, deletion).await?;
    Ok(crate::details::shown(
        place,
        &current.href,
        etag,
        &kept_card,
    ))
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
    deletion: Uuid,
    kept: &KeptCard,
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
    let card = Card::parse(&kept.payload).ok_or_else(internal)?;
    let id = match kept.card_id {
        Some(id) if !taken_id(&mut books.tx, household, id).await? => id,
        _ => Uuid::now_v7(),
    };
    let href = free_href(books, place, &kept.href).await?;
    let etag = Uuid::now_v7();
    let summary = summaries::of(&card);
    let birthday = birthdays::of(&card);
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
        .found(place, (id, revision, etag), Words::of(&card))
        .await?;
    remove_kept(&mut books.tx, household, deletion).await?;
    Ok(crate::details::shown(place, &href, etag, &card))
}

async fn restore_card(books: &mut Books, place: Place, deletion: Uuid) -> Result<Value, Problem> {
    books.lock(place).await?;
    let kept = lock_kept(books, place, deletion).await?;
    let current = lock_current(books, place, &kept.uid).await?;
    match current {
        Some(current) => restore_over_current(books, place, deletion, &kept, current).await,
        None => restore_into_book(books, place, deletion, &kept).await,
    }
}

/// Whether an earlier answer may be given again. Who has lost the book since gets the 404 of an
/// unknown one.
fn still_theirs(books: &Books, value: &Value) -> Result<(), Problem> {
    let book = value["book"].as_str().ok_or_else(missing)?;
    books.named(book).map(|_| ())
}

async fn restore_route(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path((id, deletion)): Path<(String, String)>,
    (completion, replay): Repeat,
) -> Result<Response, Problem> {
    let mut books = open_restore(&ctx, &p).await?;
    let place = books.numbered(&id)?;
    if let Some(Extension(stored)) = replay {
        still_theirs(&books, &body(&stored.body)?)?;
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
    let mut books = open_restore(ctx, p).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&books, value)?;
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
    let page = page(ctx, call.principal(), BookName::Tool(&book), &request).await?;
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

/// What an assistant asks before it restores a contact: the address book, the contact's name
/// and, when a current version would be replaced, that it is kept. Only a caller with
/// `contacts:read` sees names.
pub(crate) async fn question(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Option<String> {
    let mut books = Books::open(ctx, p, true).await.ok()?;
    let place = books.named(args["book"].as_str()?).ok()?;
    let deletion = args["deletion"].as_str()?.parse::<Uuid>().ok()?;
    let readable = books.readable().is_ok();
    let words = if readable {
        books.words(place).await.ok()?
    } else {
        "This address book".to_owned()
    };
    let household = books.tx.household().uuid();
    let found: Option<(Option<String>, String, String)> = sqlx::query_as(
        "SELECT summary->>'name',payload,uid FROM kept_cards
         WHERE household_id=$1 AND id=$2 AND book_id IS NOT DISTINCT FROM $3
           AND kept_at > now() - interval '30 days'
           AND (seen_by IS NULL OR $4 = ANY(seen_by))",
    )
    .bind(household)
    .bind(deletion)
    .bind(place.column())
    .bind(books.caller)
    .fetch_optional(books.tx.conn())
    .await
    .ok()?;
    let mut name = deletion.to_string();
    let mut replaces = false;
    if readable && let Some((summary, payload, uid)) = found {
        if let Some(summary) = summary.filter(|name| !name.is_empty()) {
            name = summary;
        } else if let Some(card) = Card::parse(&payload) {
            let parsed = card.summary().name;
            if !parsed.is_empty() {
                name = parsed;
            }
        }
        let current: Option<String> = sqlx::query_scalar(
            "SELECT payload FROM cards
             WHERE household_id=$1 AND uid=$2 AND book_id IS NOT DISTINCT FROM $3",
        )
        .bind(household)
        .bind(&uid)
        .bind(place.column())
        .fetch_optional(books.tx.conn())
        .await
        .ok()?;
        replaces = current.is_some_and(|current| !same_lines(&current, &payload));
    }
    books.commit().await.ok()?;
    let suffix = if replaces {
        " (replaces the current version, which is kept)"
    } else {
        ""
    };
    Some(format!("{words}: {name}{suffix}"))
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
            "List the contacts deleted or replaced in one address book in the last 30 days, the newest first. book is the ID from contacts_list_books. Each row is a deletion that contacts_restore_card brings back by its id. Pass next_cursor as cursor to continue.",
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
             "description":"The deletion ID from the list of deletions"}],
        "responses":{
            "200":{"description":"The restored contact. The quoted ETag is its new revision",
                "headers":{"ETag":{"schema":{"type":"string"},"description":"The new revision"}},
                "content":named("ContactCard")},
            "404":{"description":"Unknown, deleted or hidden deletion"},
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
            "Bring back a contact or an earlier version from an address book in the last 30 days. book and deletion come from contacts_list_deletions. When a contact with the same UID is in the book, its current version is kept as a replaced version first. The person is asked each time.",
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
