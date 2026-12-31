//! Adding the contacts of a whole file to one address book, with a preview that stores
//! nothing.
//!
//! The file is never kept, and nothing that it names is fetched. Names from it go to the
//! caller's own report and nowhere else. The route takes no `Idempotency-Key`: the gateway
//! would read the file before anyone checked access, and importing a file again adds nothing.
use crate::{
    Books, Card, Place,
    api::missing,
    birthdays, details,
    search::{Stored, Words},
    storage::{MOST_CARDS, database_error},
    summaries::{self, Summary},
};
use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State, rejection::QueryRejection},
    routing::post,
};
use futures_util::StreamExt as _;
use http::{
    HeaderMap, HeaderValue, Method,
    header::{CONTENT_LENGTH, RETRY_AFTER},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock},
    time::Duration,
};
use stube_sdk::{
    Contributions, CoreProblem, FieldError, ModuleCtx, ModuleError, Principal, Problem, RouteMeta,
    RouteSpec,
    db::sqlx::{self, types::Json as Column},
    http::{HouseholdPrincipal, Json},
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{PartialSchema as _, ToSchema},
    route::IdempotencyMode,
};
use stube_vcard::{Filled, LeftOut, cards, same_lines};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use uuid::Uuid;

const PATH: &str = "/books/{id}/import";
const MAX_FILE: usize = 64 * 1024 * 1024;
/// What fits into one message of an assistant.
const MAX_TEXT: usize = 1024 * 1024;
/// How long the file may take to arrive.
const ARRIVAL: Duration = Duration::from_secs(120);
/// With the time to read and store it.
const LIMIT: Duration = Duration::from_secs(180);
/// How many files the server holds at a time, and how many texts of assistants.
const FILES: usize = 2;
const TEXTS: usize = 8;
/// How much of a book one statement reads or writes.
const BATCH: usize = 8 * 1024 * 1024;
/// How many contacts each list of a report names. The numbers count all.
const LISTED: usize = 200;

type Slots = LazyLock<Arc<Semaphore>>;
static FILE_SLOTS: Slots = LazyLock::new(|| Arc::new(Semaphore::new(FILES)));
static TEXT_SLOTS: Slots = LazyLock::new(|| Arc::new(Semaphore::new(TEXTS)));

/// What the caller chose.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Choices {
    dry_run: bool,
    replace: bool,
}

/// Why a contact of the file is named in the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
enum ContactImportReason {
    /// Left out: above 1 MiB.
    TooLarge,
    /// Left out: more than 5,000 lines.
    TooManyLines,
    /// Left out: the file ends or goes on before the contact does.
    Unfinished,
    /// Left out: it holds another contact.
    Nested,
    /// Left out: not vCard 2.1, 3.0 or 4.0.
    Version,
    /// Left out: its text cannot be read for certain.
    Characters,
    /// Left out: nothing in it can serve as a name.
    NoName,
    /// Left out: a line of it cannot be read.
    Unreadable,
    /// Left out: the file already had a contact with this identifier.
    Repeated,
    /// Filled: the name parts and the display name from each other.
    FromName,
    /// Filled: the name from the company.
    FromCompany,
    /// Filled: the name from an email address.
    FromEmail,
    /// Filled: the name from a phone number.
    FromPhone,
    /// Different: the book already has this contact with other contents.
    Different,
}

impl From<LeftOut> for ContactImportReason {
    fn from(why: LeftOut) -> Self {
        match why {
            LeftOut::TooLarge => Self::TooLarge,
            LeftOut::TooManyLines => Self::TooManyLines,
            LeftOut::Unfinished => Self::Unfinished,
            LeftOut::Nested => Self::Nested,
            LeftOut::Version => Self::Version,
            LeftOut::Characters => Self::Characters,
            LeftOut::NoName => Self::NoName,
            LeftOut::Unreadable => Self::Unreadable,
        }
    }
}

impl From<Filled> for ContactImportReason {
    fn from(from: Filled) -> Self {
        match from {
            Filled::Name => Self::FromName,
            Filled::Company => Self::FromCompany,
            Filled::Email => Self::FromEmail,
            Filled::Phone => Self::FromPhone,
        }
    }
}

/// One contact of the file.
#[derive(Debug, Serialize, ToSchema)]
struct ContactImportNote {
    /// The line of the file on which it begins, from 1.
    line: usize,
    /// Its name, or empty when that cannot be read.
    name: String,
    reason: ContactImportReason,
}

/// How many contacts of the file each thing happened to, or would happen to in a preview.
#[derive(Debug, Default, Serialize, ToSchema)]
struct ContactImportCounts {
    /// New in the book.
    added: usize,
    /// Already there with the same contents.
    unchanged: usize,
    /// Already there with other contents, and left as they are.
    kept: usize,
    /// Already there with other contents, and replaced by those of the file.
    replaced: usize,
    /// Not taken from the file.
    left_out: usize,
    /// Had no name, or only a part of it, which was filled in from another field.
    filled: usize,
    /// In vCard 2.1 or 4.0 and written as 3.0.
    converted: usize,
}

/// What an import did, or in a preview would do.
#[derive(Debug, Serialize, ToSchema)]
struct ContactImport {
    /// The global ID of the address book.
    book: String,
    /// Whether this is a preview, which stores nothing.
    dry_run: bool,
    counts: ContactImportCounts,
    /// The first 200 contacts that are left out.
    left_out: Vec<ContactImportNote>,
    /// The first 200 contacts whose name was filled in.
    filled: Vec<ContactImportNote>,
    /// The first 200 contacts that the book already has with other contents.
    different: Vec<ContactImportNote>,
}

/// A contact of the file that can be stored.
struct Entry {
    line: usize,
    uid: String,
    /// The vCard, which is a part of the file where that is possible.
    source: Bytes,
    summary: Column<Summary>,
    birthday: String,
    words: Option<Words>,
}

impl Entry {
    fn source(&self) -> &str {
        // It was text when the entry was made of it.
        std::str::from_utf8(&self.source).unwrap_or_default()
    }

    fn note(&self, reason: ContactImportReason) -> ContactImportNote {
        ContactImportNote {
            line: self.line,
            name: self.summary.name.chars().take(100).collect(),
            reason,
        }
    }
}

/// A file after it was read, before anyone looked into the book.
struct Contents {
    entries: Vec<Entry>,
    report: ContactImport,
}

fn list(notes: &mut Vec<ContactImportNote>, note: ContactImportNote) {
    if notes.len() < LISTED {
        notes.push(note);
    }
}

fn too_large(detail: &'static str) -> Problem {
    Problem::core(CoreProblem::PayloadTooLarge).with_detail(detail)
}

fn wrong(detail: impl Into<String>) -> Problem {
    Problem::validation([FieldError::new("", detail)])
}

fn contents(file: &Bytes, place: Place, choices: Choices) -> Result<Contents, Problem> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let mut report = ContactImport {
        book: place.global(),
        dry_run: choices.dry_run,
        counts: ContactImportCounts::default(),
        left_out: Vec::new(),
        filled: Vec::new(),
        different: Vec::new(),
    };
    let mut any = false;
    for (at, found) in cards(file).enumerate() {
        any = true;
        if at >= usize::try_from(MOST_CARDS).unwrap_or(usize::MAX) {
            return Err(too_large("A file can have at most 10,000 contacts."));
        }
        let ready = found.card.as_ref();
        let card = ready.map(|ready| (ready, Card::parse(&ready.source)));
        let (ready, card) = match card {
            Ok((ready, Some(card))) if seen.insert(card.uid().to_owned()) => (ready, card),
            other => {
                let reason = match other {
                    Err(why) => (*why).into(),
                    Ok((_, None)) => ContactImportReason::Unreadable,
                    Ok((_, Some(_))) => ContactImportReason::Repeated,
                };
                report.counts.left_out += 1;
                let note = ContactImportNote {
                    line: found.line,
                    name: found.name().unwrap_or_default(),
                    reason,
                };
                list(&mut report.left_out, note);
                continue;
            }
        };
        let entry = Entry {
            line: found.line,
            uid: card.uid().to_owned(),
            source: match &ready.source {
                Cow::Borrowed(part) => file.slice_ref(part.as_bytes()),
                Cow::Owned(text) => text.clone().into(),
            },
            summary: summaries::of(&card),
            birthday: birthdays::of(&card),
            words: Words::of(&card),
        };
        report.counts.converted += usize::from(ready.converted);
        if let Some(from) = ready.filled {
            report.counts.filled += 1;
            list(&mut report.filled, entry.note(from.into()));
        }
        entries.push(entry);
    }
    if !any {
        return Err(wrong("This is not a contacts file. It has no vCard."));
    }
    Ok(Contents { entries, report })
}

/// Runs work that takes long on another thread. It keeps the slot until it ends, also when
/// the caller is gone.
async fn away<T: Send + 'static>(
    slot: &Arc<OwnedSemaphorePermit>,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Problem> {
    let slot = Arc::clone(slot);
    tokio::task::spawn_blocking(move || {
        let done = work();
        drop(slot);
        done
    })
    .await
    .map_err(|_| Problem::core(CoreProblem::Internal))
}

fn slot(slots: &Slots) -> Result<Arc<OwnedSemaphorePermit>, Problem> {
    let slot = Arc::clone(slots).try_acquire_owned().map_err(|_| {
        Problem::core(CoreProblem::RateLimited)
            .with_detail("The server is busy with other imports. Try again in a moment.")
            .with_header(RETRY_AFTER, HeaderValue::from_static("15"))
    })?;
    Ok(Arc::new(slot))
}

/// The items in groups of at most [`BATCH`] bytes, or one that is larger.
fn batches<T>(items: Vec<T>, size: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut all: Vec<Vec<T>> = Vec::new();
    let mut room = 0;
    for item in items {
        let size = size(&item);
        if size > room || all.is_empty() {
            all.push(Vec::new());
            room = BATCH;
        }
        room = room.saturating_sub(size);
        if let Some(last) = all.last_mut() {
            last.push(item);
        }
    }
    all
}

/// A stored contact with the same identifier.
struct Known {
    href: String,
    size: usize,
}

/// A contact to replace: its name in the book and the revision that was compared.
type Older = (String, Uuid, Entry);

impl Books {
    /// The contacts of a book by their identifier.
    async fn known(&mut self, place: Place) -> Result<HashMap<String, Known>, Problem> {
        let rows: Vec<(String, String, i32)> = sqlx::query_as(
            "SELECT uid,href,octet_length(payload) FROM cards
             WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let known = rows.into_iter().map(|(uid, href, size)| {
            let size = usize::try_from(size).unwrap_or_default();
            (uid, Known { href, size })
        });
        Ok(known.collect())
    }

    /// The current text of these contacts by their identifier. With `hold` nobody changes
    /// them before the transaction ends.
    async fn texts(
        &mut self,
        place: Place,
        hrefs: Vec<String>,
        hold: bool,
    ) -> Result<HashMap<String, (String, Uuid, String)>, Problem> {
        let query = if hold {
            "SELECT uid,href,etag,payload FROM cards
             WHERE household_id=$1 AND href=ANY($2) AND book_id IS NOT DISTINCT FROM $3
             ORDER BY href FOR UPDATE"
        } else {
            "SELECT uid,href,etag,payload FROM cards
             WHERE household_id=$1 AND href=ANY($2) AND book_id IS NOT DISTINCT FROM $3"
        };
        let rows: Vec<(String, String, Uuid, String)> = sqlx::query_as(query)
            .bind(self.tx.household().uuid())
            .bind(hrefs)
            .bind(place.column())
            .fetch_all(self.tx.conn())
            .await
            .map_err(database_error)?;
        let by_uid = rows
            .into_iter()
            .map(|(uid, href, etag, payload)| (uid, (href, etag, payload)));
        Ok(by_uid.collect())
    }

    async fn insert(&mut self, place: Place, entries: Vec<Entry>) -> Result<(), Problem> {
        let mut columns = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut birthdays = Vec::new();
        for entry in &entries {
            columns.0.push(format!("{}.vcf", Uuid::now_v7()));
            columns.1.push(entry.uid.as_str());
            columns.2.push(Uuid::now_v7());
            columns.3.push(entry.source());
            columns.4.push(&entry.summary);
            birthdays.push(entry.birthday.as_str());
        }
        let etags = columns.2.clone();
        let ids: Vec<_> = etags.iter().map(|_| Uuid::now_v7()).collect();
        // The lock of the book keeps every other new contact away.
        let stored: Vec<Stored> = sqlx::query_as(
            "INSERT INTO cards (household_id,book_id,href,uid,etag,payload,summary,id,birthday,revision)
             SELECT $1,$2,*,core.next_version(0)
             FROM unnest($3::text[],$4::text[],$5::uuid[],$6::text[],$7::jsonb[],$8::uuid[],$9::text[])
             RETURNING id,revision,etag",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(columns.0)
        .bind(columns.1)
        .bind(columns.2)
        .bind(columns.3)
        .bind(columns.4)
        .bind(ids)
        .bind(birthdays)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        self.stored(place, stored, etags, entries).await
    }

    async fn overwrite(&mut self, place: Place, older: Vec<Older>) -> Result<(), Problem> {
        let mut columns = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut birthdays = Vec::new();
        for (href, etag, entry) in &older {
            columns.0.push(href.as_str());
            columns.1.push(*etag);
            columns.2.push(Uuid::now_v7());
            columns.3.push(entry.source());
            columns.4.push(&entry.summary);
            birthdays.push(entry.birthday.as_str());
        }
        let etags = columns.2.clone();
        let ids: Vec<_> = etags.iter().map(|_| Uuid::now_v7()).collect();
        let stored: Vec<Stored> = sqlx::query_as(
            "UPDATE cards SET etag=new.etag,payload=new.payload,summary=new.summary,birthday=new.birthday,
                    id=coalesce(cards.id,new.id),revision=core.next_version(cards.revision)
             FROM unnest($3::text[],$4::uuid[],$5::uuid[],$6::text[],$7::jsonb[],$8::uuid[],$9::text[])
                  AS new(href,seen,etag,payload,summary,id,birthday)
             WHERE cards.household_id=$1 AND cards.book_id IS NOT DISTINCT FROM $2
               AND cards.href=new.href AND cards.etag=new.seen
             RETURNING cards.id,cards.revision,cards.etag",
        )
        .bind(self.tx.household().uuid())
        .bind(place.column())
        .bind(columns.0)
        .bind(columns.1)
        .bind(columns.2)
        .bind(columns.3)
        .bind(columns.4)
        .bind(ids)
        .bind(birthdays)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let entries = older.into_iter().map(|(_, _, entry)| entry).collect();
        self.stored(place, stored, etags, entries).await
    }

    /// Checks that everything was written, and lets search follow it. Each entry has the `ETag`
    /// at its place in `etags`.
    async fn stored(
        &mut self,
        place: Place,
        stored: Vec<Stored>,
        etags: Vec<Uuid>,
        entries: Vec<Entry>,
    ) -> Result<(), Problem> {
        // All or nothing: a statement that did less ends the transaction.
        if stored.len() != entries.len() {
            return Err(Problem::core(CoreProblem::Conflict));
        }
        let words = entries.into_iter().map(|entry| entry.words);
        let mut words: HashMap<_, _> = etags.into_iter().zip(words).collect();
        for row in stored {
            let words = words.remove(&row.2).flatten();
            self.found(place, row, words).await?;
        }
        Ok(())
    }
}

/// Compares the file with the book and, unless this is a preview, stores it. The caller
/// commits.
async fn store(
    books: &mut Books,
    place: Place,
    contents: Contents,
    choices: Choices,
    slot: &Arc<OwnedSemaphorePermit>,
) -> Result<ContactImport, Problem> {
    let Contents {
        entries,
        mut report,
    } = contents;
    if !choices.dry_run {
        // Another import and every other new contact wait here, so that each of them sees
        // what the one before it stored.
        books.lock(place).await?;
    }
    let known = books.known(place).await?;
    let (there, mut new): (Vec<_>, Vec<_>) = entries
        .into_iter()
        .partition(|entry| known.contains_key(&entry.uid));
    let mut older: Vec<Older> = Vec::new();
    let size = |entry: &Entry| known.get(&entry.uid).map_or(0, |known| known.size);
    for batch in batches(there, size) {
        let hrefs = batch
            .iter()
            .filter_map(|entry| Some(known.get(&entry.uid)?.href.clone()))
            .collect();
        let hold = choices.replace && !choices.dry_run;
        let mut texts = books.texts(place, hrefs, hold).await?;
        let compared = away(slot, move || {
            let compare = |entry: Entry| {
                let text = texts.remove(&entry.uid);
                let same = text
                    .as_ref()
                    .is_some_and(|(_, _, text)| same_lines(text, entry.source()));
                (entry, text.map(|(href, etag, _)| (href, etag)), same)
            };
            batch.into_iter().map(compare).collect::<Vec<_>>()
        });
        for (entry, stored, same) in compared.await? {
            match stored {
                Some(_) if same => report.counts.unchanged += 1,
                Some((href, etag)) => {
                    list(
                        &mut report.different,
                        entry.note(ContactImportReason::Different),
                    );
                    if choices.replace {
                        older.push((href, etag, entry));
                    } else {
                        report.counts.kept += 1;
                    }
                }
                // Somebody deleted it just now.
                None => new.push(entry),
            }
        }
    }
    report.counts.added = new.len();
    report.counts.replaced = older.len();
    let most = usize::try_from(MOST_CARDS).unwrap_or(usize::MAX);
    if !new.is_empty() && known.len() + new.len() > most {
        return Err(Problem::core(CoreProblem::InsufficientStorage)
            .with_detail("An address book holds 10,000 contacts, and nothing was imported."));
    }
    if !choices.dry_run {
        for batch in batches(new, |entry| entry.source.len()) {
            books.insert(place, batch).await?;
        }
        for batch in batches(older, |(_, _, entry)| entry.source.len()) {
            books.overwrite(place, batch).await?;
        }
    }
    Ok(report)
}

/// Checks access before anything of the file is read. A report says what the book holds, so
/// only a reader gets one.
async fn open(
    ctx: &ModuleCtx,
    p: &Principal,
    find: impl Fn(&Books) -> Result<Place, Problem>,
) -> Result<(Books, Place), Problem> {
    let mut books = Books::open(ctx, p, true).await?;
    books.readable()?;
    let place = find(&books)?;
    books.still(ctx, p, place, "edit").await?;
    Ok((books, place))
}

async fn arrived(headers: &HeaderMap, body: Body) -> Result<Bytes, Problem> {
    let length = headers.get(CONTENT_LENGTH).and_then(|v| v.to_str().ok());
    let length = length.and_then(|v| v.parse().ok()).unwrap_or_default();
    let mut file = Vec::with_capacity(MAX_FILE.min(length));
    let mut parts = body.into_data_stream();
    while let Some(part) = parts.next().await {
        let part = part.map_err(|_| wrong("The file did not arrive completely."))?;
        if file.len() + part.len() > MAX_FILE {
            return Err(too_large("A file can have at most 64 MiB."));
        }
        file.extend_from_slice(&part);
    }
    Ok(file.into())
}

async fn import(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    choices: Result<Query<Choices>, QueryRejection>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<ContactImport>, Problem> {
    let named = |books: &Books| books.numbered(&id);
    let (books, place) = open(&ctx, &p, named).await?;
    // No connection to the database waits for the network.
    books.commit().await?;
    let choices = choices.map_err(|e| wrong(e.to_string()))?.0;
    let slot = slot(&FILE_SLOTS)?;
    let file = tokio::time::timeout(ARRIVAL, arrived(&headers, body))
        .await
        .map_err(|_| wrong("The file took too long to arrive."))??;
    let contents = away(&slot, move || contents(&file, place, choices)).await??;
    let (mut books, place) = open(&ctx, &p, named).await?;
    let report = store(&mut books, place, contents, choices, &slot).await?;
    books.commit().await?;
    Ok(Json(report))
}

fn asked(args: &Value) -> (String, Choices) {
    let choices = Choices {
        dry_run: args["dry_run"].as_bool().unwrap_or_default(),
        replace: args["replace"].as_bool().unwrap_or_default(),
    };
    (
        args["book"].as_str().unwrap_or_default().to_owned(),
        choices,
    )
}

/// Reads the text of a tool call and compares it with the book, up to the commit.
async fn text(
    ctx: &ModuleCtx,
    p: &Principal,
    args: &Value,
    preview: bool,
) -> Result<(Books, ContactImport), Problem> {
    let (book, mut choices) = asked(args);
    choices.dry_run |= preview;
    let (books, place) = open(ctx, p, |books| books.named(&book)).await?;
    books.commit().await?;
    let file = args["file"].as_str().unwrap_or_default();
    if file.len() > MAX_TEXT {
        return Err(too_large(
            "An assistant can import at most 1 MiB. Import a larger file in Contacts on the web or in the app.",
        ));
    }
    let slot = slot(&TEXT_SLOTS)?;
    let file = Bytes::copy_from_slice(file.as_bytes());
    let contents = away(&slot, move || contents(&file, place, choices)).await??;
    let (mut books, place) = open(ctx, p, |books| books.named(&book)).await?;
    let report = store(&mut books, place, contents, choices, &slot).await?;
    Ok((books, report))
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    if let Some(ToolReplay::Stored(value)) = call.replay() {
        let book = value["book"].as_str().ok_or_else(missing)?;
        let (books, _) = open(ctx, p, |books| books.named(book)).await?;
        books.commit().await?;
        return Ok(value.clone());
    }
    let (mut books, report) = text(ctx, p, &args, false).await?;
    let value = json!(report);
    if let Some(ticket) = call.replay() {
        ticket.complete(&mut books.tx, &value).await?;
    }
    books.commit().await?;
    Ok(value)
}

/// The book and who sees it, then what the call asks for and what would happen. The choices
/// come from the call, because it can succeed although its preview did not. Nothing of the
/// file is in it.
pub(crate) async fn target(ctx: &ModuleCtx, p: &Principal, args: &Value) -> String {
    let (book, choices) = asked(args);
    let place = match Books::open(ctx, p, true).await {
        Ok(mut books) => match books.named(&book) {
            Ok(place) => books.words(place).await.ok(),
            Err(_) => None,
        },
        Err(_) => None,
    };
    let counts = match &place {
        Some(_) => text(ctx, p, args, true).await.ok(),
        None => None,
    }
    .map(|(_, report)| report.counts);
    let mut words = Vec::new();
    if choices.dry_run {
        words.push("preview".to_owned());
    }
    if let Some(counts) = &counts {
        words.push(format!("adds {}", counts.added));
    }
    if choices.replace {
        let number = counts
            .as_ref()
            .map_or_else(String::new, |counts| format!(" ({})", counts.replaced));
        words.push(format!("replaces contacts that differ{number}"));
    }
    words.push(counts.map_or_else(
        || "the file could not be checked".to_owned(),
        |counts| format!("leaves out {}", counts.left_out),
    ));
    let book = place.unwrap_or_else(|| "another book".to_owned());
    format!("{book}: {}", words.join(", "))
}

fn schemas() -> Vec<details::Named> {
    vec![
        ("ContactImport", ContactImport::schema()),
        ("ContactImportCounts", ContactImportCounts::schema()),
        ("ContactImportNote", ContactImportNote::schema()),
        ("ContactImportReason", ContactImportReason::schema()),
    ]
}

const PREVIEW: &str = "Only report what would happen, and store nothing";
const REPLACE: &str = "Replace contacts that the book already has with other contents. Without it, they stay as they are";

pub(crate) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let wrong = |error: &dyn std::fmt::Display| ModuleError(error.to_string());
    let flag = |name: &str, description: &str| json!({"in":"query","required":false,"name":name,"schema":{"type":"boolean","default":false},"description":description});
    let operation = serde_json::from_value(json!({
        "operationId":"importContacts","tags":["contacts"],
        "description":"Adds every contact of a .vcf file in vCard 2.1, 3.0 or 4.0 to an address book, or none. The file has at most 64 MiB and 10,000 contacts of at most 1 MiB. Sending it again adds nothing, so an Idempotency-Key has no effect",
        "parameters":[
            {"in":"path","required":true,"name":"id","schema":{"type":"string","format":"uuid"},"description":"The address book's module-local UUID, the last part of its global ID"},
            flag("dry_run", PREVIEW), flag("replace", REPLACE)],
        "requestBody":{"required":true,"content":{"text/vcard":{"schema":{"type":"string","format":"binary"}}}},
        "responses":{"200":{"description":"What happened to the contacts of the file",
            "content":{"application/json":{"schema":{"$ref":"#/components/schemas/ContactImport"}}}}}}))
    .map_err(|e| wrong(&e))?;
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(import), operation)
            .with_components(details::components(schemas()))
            .with_meta(
                RouteMeta::rest(&Method::POST)
                    .with_body_limit(MAX_FILE)
                    .with_timeout(LIMIT)
                    .with_idempotency(IdempotencyMode::None),
            ),
    );
    out.add(
        ToolSpec::builder(
            "import_cards",
            "Import contacts",
            "Add every contact of a .vcf file to an address book, or none. Call it with dry_run first, and tell the person what would be added and left out. Use the private book from contacts_list_books unless the person asked to share the contacts: every household member except guests sees and can change those in the shared book. Importing a file again adds nothing. The person is asked each time.",
        ).title_in("de", "Kontakte importieren")
        .input_schema(json!({"type":"object","properties":{
            "book":{"type":"string","description":"The global ID of the address book, from contacts_list_books. It says who sees the contacts"},
            "file":{"type":"string","description":"The text of the .vcf file, at most 1 MiB. A larger one is imported on the web"},
            "dry_run":{"type":"boolean","description":PREVIEW},
            "replace":{"type":"boolean","description":REPLACE}
        },"required":["book","file"],"additionalProperties":false}))
        .output_schema(details::inline("ContactImport", &schemas()))
        .output_trust(OutputTrust::UserControlled)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("POST", PATH)
        .build()
        .map_err(|e| wrong(&e))?,
    );
    Ok(())
}
