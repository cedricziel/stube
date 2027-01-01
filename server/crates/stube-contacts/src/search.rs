//! Contacts in the household search. The address book of a contact decides who finds it, so the
//! book is the audience of each document (search-everywhere D1).
use crate::{
    Books, Card, Contacts, Place,
    books::{COLLECTIONS, ContactBookKind},
    storage::database_error,
    summaries::{self, Summary},
};
use http::HeaderMap;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, OnceLock},
    time::Duration,
};
use stube_sdk::{
    BoxFuture, Contributions, CoreProblem, FieldError, GlobalId, HouseholdTx, Language, LinePlace,
    ModuleCtx, ObjectSummary, Problem, SummaryLine, TxScope,
    authz::ObjectRef,
    db::sqlx::{self, types::Json},
    jobs::{EnqueueRequest, ErrorCode, JobCtx, JobKind, JobOutcome, JobPayload},
    scope::Actor,
    search::{
        DocumentPage, DocumentSource, IndexDocument, MAX_BODY_BYTES, SearchSource, SearchSummaries,
    },
    time::OffsetDateTime,
};
use uuid::Uuid;

const CARD: &str = "contacts/card";

/// `2` from the start, so households that already have contacts are indexed after the upgrade.
const DOCUMENT_VERSION: u32 = 2;

/// The most cards of one page of an index run, and how much of them is in memory. One card can
/// be 1 MiB.
const PAGE: i64 = 500;
const PART: i64 = 8 * 1024 * 1024;

/// How many older cards get an ID in one transaction.
const NAMED: i64 = 1000;

/// What a person can look for in a contact.
#[derive(Debug)]
pub(crate) struct Words {
    title: String,
    body: String,
}

impl Words {
    /// Nothing for a card that describes a group, because no list shows it.
    pub(crate) fn of(card: &Card<'_>) -> Option<Self> {
        if card.is_group() {
            return None;
        }
        let fields = card.fields();
        let addresses = fields.addresses.into_iter().map(|address| {
            let parts = [
                address.po_box,
                address.extended,
                address.street,
                address.postal_code,
                address.city,
                address.region,
                address.country,
            ];
            let parts = parts.into_iter().filter(|part| !part.trim().is_empty());
            parts.collect::<Vec<_>>().join(", ")
        });
        let names = fields.extras.into_iter();
        let phones: Vec<_> = fields.phones.into_iter().map(|phone| phone.value).collect();
        // `+1 (202) 555-0177` is also found as `12025550177`.
        let digits: Vec<_> = phones
            .iter()
            .map(|phone| summaries::digits(phone))
            .filter(|digits| !digits.is_empty() && !phones.contains(digits))
            .collect();
        let lines = names
            .filter(|extra| extra.kind == "nickname")
            .map(|extra| extra.value)
            .chain(fields.company)
            .chain(fields.job_title)
            .chain(phones)
            .chain(fields.emails.into_iter().map(|email| email.value))
            .chain(addresses)
            .chain(digits)
            .chain(fields.notes)
            .filter(|line| !line.is_empty());
        let mut body = lines.collect::<Vec<_>>().join("\n");
        // The notes come last, so only they are cut.
        let mut end = MAX_BODY_BYTES.min(body.len());
        while !body.is_char_boundary(end) {
            end -= 1;
        }
        body.truncate(end);
        Some(Self {
            title: card.summary().name,
            body,
        })
    }
}

/// A stored card: its ID, its revision and its `ETag`, which also says when it changed.
pub(crate) type Stored = (Uuid, i64, Uuid);

pub(crate) fn global(kind: &str, id: Uuid) -> Result<GlobalId, Problem> {
    GlobalId::from_parts("contacts", kind, id).map_err(|e| Problem::internal(&e))
}

fn changed(etag: Uuid) -> OffsetDateTime {
    etag.get_timestamp()
        .and_then(|time| i64::try_from(time.to_unix().0).ok())
        .and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok())
        .unwrap_or(OffsetDateTime::UNIX_EPOCH)
}

fn document(
    (book, kind): (Uuid, ContactBookKind),
    (id, revision, etag): Stored,
    words: Words,
) -> Result<IndexDocument, Problem> {
    let at = changed(etag);
    let id = global("card", id)?;
    let document = IndexDocument::new(id, revision, words.title, words.body, at, at);
    Ok(document.audience(global(kind.type_name(), book)?))
}

impl Books {
    /// Lets search follow a card that this transaction wrote.
    pub(crate) async fn found(
        &mut self,
        place: Place,
        stored: Stored,
        words: Option<Words>,
    ) -> Result<(), Problem> {
        let Some(words) = words else {
            return self.lost(stored.0, stored.1).await;
        };
        let document = document((place.id(), place.kind()), stored, words)?;
        let search = self.ctx.search().map_err(|e| Problem::internal(&e))?;
        let done = search.index(&mut self.tx, document).await;
        done.map_err(|e| Problem::internal(&e))
    }

    /// Lets nobody find a card any more that this transaction deleted.
    pub(crate) async fn lost(&mut self, id: Uuid, revision: i64) -> Result<(), Problem> {
        let id = global("card", id)?;
        let search = self.ctx.search().map_err(|e| Problem::internal(&e))?;
        let done = search.remove(&mut self.tx, &id, revision).await;
        done.map_err(|e| Problem::internal(&e))
    }

    /// The book and the name of the contact with this global ID, in the books of the caller. A
    /// foreign one gets the answer of an unknown one.
    pub(crate) async fn by_id(&mut self, id: &str) -> Result<Option<(Place, String)>, Problem> {
        let Some(id) = id.parse::<GlobalId>().ok().filter(is_card) else {
            return Ok(None);
        };
        let found: Option<(Option<Uuid>, String)> =
            sqlx::query_as("SELECT book_id,href FROM cards WHERE household_id=$1 AND id=$2")
                .bind(self.tx.household().uuid())
                .bind(id.uuid())
                .fetch_optional(self.tx.conn())
                .await
                .map_err(database_error)?;
        Ok(found.and_then(|(book, href)| {
            let place = self.places().find(|place| place.column() == book)?;
            Some((place, href))
        }))
    }
}

fn is_card(id: &GlobalId) -> bool {
    id.module() == "contacts" && id.type_name() == "card"
}

/// Whether `name` is the global ID of a contact, and not its name in a book.
pub(crate) fn is_id(name: &str) -> bool {
    name.starts_with("stube:contacts:card:")
}

pub(crate) fn contribute(out: &mut Contributions, ctx: Arc<OnceLock<ModuleCtx>>) {
    let later = ctx.clone();
    let job = JobKind::typed(move |job, restored| run(later.clone(), job, restored));
    out.add(job.lease(Duration::from_secs(300)));
    out.add(
        SearchSource::new(CARD, Arc::new(Contacts(ctx)))
            .version(DOCUMENT_VERSION)
            .audience(["contacts/book", "contacts/added"])
            .summaries(Arc::new(Found)),
    );
}

/// Gives an ID to the cards that were stored before they had one.
async fn name(ctx: &ModuleCtx, scope: &TxScope) -> Result<(), Problem> {
    loop {
        let mut tx = ctx.begin(scope).await?;
        let cards: Vec<(String, Option<Uuid>)> = sqlx::query_as(
            "SELECT href,book_id FROM cards WHERE household_id=$1 AND id IS NULL
             ORDER BY href LIMIT $2 FOR UPDATE",
        )
        .bind(tx.household().uuid())
        .bind(NAMED)
        .fetch_all(tx.conn())
        .await
        .map_err(database_error)?;
        if cards.is_empty() {
            return tx.commit().await;
        }
        let ids: Vec<_> = cards.iter().map(|_| Uuid::now_v7()).collect();
        let (hrefs, books): (Vec<_>, Vec<_>) = cards.into_iter().unzip();
        sqlx::query(
            "UPDATE cards SET id=new.id
             FROM unnest($2::text[],$3::uuid[],$4::uuid[]) AS new(href,book_id,id)
             WHERE cards.household_id=$1 AND cards.href=new.href
               AND cards.book_id IS NOT DISTINCT FROM new.book_id",
        )
        .bind(tx.household().uuid())
        .bind(hrefs)
        .bind(books)
        .bind(ids)
        .execute(tx.conn())
        .await
        .map_err(database_error)?;
        tx.commit().await?;
    }
}

type Text = (Uuid, i64, Uuid, Uuid, bool, String);

/// The cards after this one, of one book or of all, at most [`PART`] bytes of them, or one that
/// is larger. A deleted book has none.
async fn cards(
    tx: &mut HouseholdTx,
    book: Option<Uuid>,
    after: Uuid,
) -> Result<Vec<Text>, Problem> {
    sqlx::query_as(
        "SELECT id,revision,etag,book,added,payload FROM (
             SELECT *,sum(octet_length(payload)) OVER (ORDER BY id)-octet_length(payload) AS before
             FROM (SELECT cards.id,revision,etag,books.id AS book,books.added,payload FROM cards
                   JOIN books ON books.household_id=cards.household_id
                     AND (books.id=cards.book_id
                          OR (cards.book_id IS NULL AND books.account_id IS NULL
                              AND NOT books.added))
                   WHERE cards.household_id=$1 AND cards.id>$2 AND books.deleted_at IS NULL
                     AND ($5::uuid IS NULL OR books.id=$5)
                   ORDER BY cards.id LIMIT $3) AS next
         ) AS sized WHERE before<$4 ORDER BY id",
    )
    .bind(tx.household().uuid())
    .bind(after)
    .bind(PAGE)
    .bind(PART)
    .bind(book)
    .fetch_all(tx.conn())
    .await
    .map_err(database_error)
}

fn documents(cards: Vec<Text>) -> Result<Vec<IndexDocument>, Problem> {
    let mut documents = Vec::new();
    for (id, revision, etag, book, added, source) in cards {
        // Only an added one has another type.
        let book = (book, ContactBookKind::of(added, false));
        if let Some(words) = Card::parse(&source).and_then(|card| Words::of(&card)) {
            documents.push(document(book, (id, revision, etag), words)?);
        }
    }
    Ok(documents)
}

/// The restored book whose contacts search has to take in again.
#[derive(Serialize, Deserialize)]
struct Restored {
    book: Uuid,
}

impl JobPayload for Restored {
    const KIND: &'static str = "contacts.search";
}

impl Books {
    /// Has a job tell search about every contact of a restored book, once this transaction is
    /// done. They can be 10,000, which takes longer than a person waits for an answer.
    pub(crate) async fn search_later(&mut self, place: Place) -> Result<(), Problem> {
        let jobs = self.ctx.jobs().map_err(|e| Problem::internal(&e))?;
        let request = EnqueueRequest::typed(&Restored { book: place.id() });
        let request = request.map_err(|e| Problem::internal(&e))?;
        let done = jobs.enqueue(&mut self.tx, request).await;
        done.map(|_| ()).map_err(|e| Problem::internal(&e))
    }
}

/// Search keeps the newest revision of a contact and what was deleted, so a change that comes
/// between reading a contact and telling search about it wins.
async fn catch_up(ctx: &ModuleCtx, scope: &TxScope, book: Uuid) -> Result<(), Problem> {
    let mut after = Uuid::nil();
    loop {
        let mut tx = ctx.begin(scope).await?;
        let cards = cards(&mut tx, Some(book), after).await?;
        let Some((last, ..)) = cards.last() else {
            return tx.commit().await;
        };
        after = *last;
        let search = ctx.search().map_err(|e| Problem::internal(&e))?;
        for document in documents(cards)? {
            let done = search.index(&mut tx, document).await;
            done.map_err(|e| Problem::internal(&e))?;
        }
        tx.commit().await?;
    }
}

async fn run(ctx: Arc<OnceLock<ModuleCtx>>, job: JobCtx, restored: Restored) -> JobOutcome {
    if let (Some(ctx), Some(scope)) = (ctx.get(), job.scope())
        && catch_up(ctx, &scope, restored.book).await.is_ok()
    {
        return JobOutcome::Done;
    }
    JobOutcome::Retry {
        after: None,
        code: ErrorCode::new("contacts-search").unwrap_or(ErrorCode::PANICKED),
    }
}

impl DocumentSource for Contacts {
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
                // The shared book is named by its ID, and an old household may not have one yet.
                COLLECTIONS.tidy(ctx, scope).await?;
                name(ctx, scope).await?;
                Uuid::nil()
            };
            let mut tx = ctx.begin(scope).await?;
            let cards = cards(&mut tx, None, after).await?;
            tx.commit().await?;
            let next = cards.last().map(|(id, ..)| id.to_string());
            Ok(DocumentPage::new(documents(cards)?, next))
        })
    }
}

/// What a result says. It reads the contact again, with the access that the caller has now.
struct Found;

type Hit = (
    Uuid,
    Uuid,
    Uuid,
    bool,
    Option<String>,
    Option<Json<Summary>>,
    Option<String>,
);

impl SearchSummaries for Found {
    fn object_type(&self) -> &'static str {
        CARD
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
                "SELECT cards.id,etag,books.id,account_id IS NOT NULL,name,summary,
                        CASE WHEN summary IS NULL THEN payload END
                 FROM cards JOIN books ON books.household_id=cards.household_id
                   AND (books.id=cards.book_id
                        OR (cards.book_id IS NULL AND books.account_id IS NULL
                            AND NOT books.added))
                 WHERE cards.household_id=$1 AND cards.id=ANY($2)
                   AND books.deleted_at IS NULL",
            )
            .bind(tx.household().uuid())
            .bind(ids.iter().map(GlobalId::uuid).collect::<Vec<_>>())
            .fetch_all(tx.conn())
            .await
            .map_err(database_error)?;
            // Only an added book has a name.
            let kind = |hit: &Hit| ContactBookKind::of(hit.4.is_some(), hit.3);
            let books: HashMap<_, _> = hits.iter().map(|hit| (hit.2, kind(hit))).collect();
            let books: Vec<_> = books.into_iter().collect();
            let objects: Vec<_> = books
                .iter()
                .map(|(id, kind)| ObjectRef::new(kind.object_type(), *id))
                .collect();
            let held = ctx
                .authz()?
                .check_batch_as(&mut tx, account, "view", &objects)
                .await?;
            tx.commit().await?;
            // Only a stand-in for a name depends on the language, so most answers need none.
            let stand_in = |hit: &Hit| matches!(&hit.5, Some(Json(summary)) if summary.unreadable);
            let language = if hits.iter().any(stand_in) {
                ctx.reader_language(caller, &HeaderMap::new()).await
            } else {
                Language::default()
            };
            let held: HashMap<_, _> = books.into_iter().map(|(id, _)| id).zip(held).collect();
            hits.into_iter()
                .filter(|hit| held.get(&hit.2) == Some(&true))
                .filter_map(|(id, etag, _, private, name, summary, source)| {
                    let summary = match summary {
                        Some(Json(summary)) => summary.said_in(language),
                        None => summaries::of(&Card::parse(&source?)?).0,
                    };
                    let book = match name {
                        Some(name) => LinePlace::Named(name),
                        None if private => LinePlace::Private,
                        None => LinePlace::Household,
                    };
                    Some(shown(id, etag, book, summary))
                })
                .collect()
        })
    }
}

fn shown(id: Uuid, etag: Uuid, book: LinePlace, card: Summary) -> Result<ObjectSummary, Problem> {
    let id = global("card", id)?;
    let opens = format!("/contacts/contact/{id}");
    let about = card.company.or_else(|| card.phones.into_iter().next());
    let mut line = SummaryLine::new();
    let mut subtitle = book.english().to_owned();
    if let Some(about) = about {
        subtitle = format!("{about} · {subtitle}");
        line = line.about(about);
    }
    Ok(
        ObjectSummary::new(id, CARD, card.name, "user", changed(etag), opens)
            .with_subtitle(subtitle)
            .with_line(line.in_place(book)),
    )
}
