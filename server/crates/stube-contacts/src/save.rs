//! `GET /books/{id}/export`: an address book as one file that other programs import.
//!
//! The cards go out as stored, a part at a time. Each part asks again whether the caller may
//! read the book, and no transaction waits for a slow reader. A download that cannot go on
//! breaks off, so that a part of a book never looks like the whole.
//!
//! MCP parity exemption: a file download is for a person's device, and an agent reads the
//! same contacts with `contacts_list_cards` and `contacts_get_card`. `ParityExemption` names a
//! tool without a route, so it cannot record this.
use crate::{
    Books,
    books::{ADDED, ContactBookKind},
    export::gap,
    storage::database_error,
};
use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    response::Response,
    routing::get,
};
use futures_util::{StreamExt as _, stream};
use http::{
    HeaderValue, Method,
    header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_TYPE},
};
use serde_json::json;
use stube_sdk::{
    BoxFuture, GlobalId, ModuleCtx, ModuleError, ObjectResolver, ObjectSummary, Principal, Problem,
    RouteSpec, TxScope, db::sqlx, http::HouseholdPrincipal, time::OffsetDateTime,
};
use uuid::Uuid;

const PATH: &str = "/books/{id}/export";
/// How much of a book is in memory for one download, or one card that is larger.
const PART: i64 = 8 * 1024 * 1024;

/// What the book is called outside Stube, where "Private" alone says too little.
fn title(kind: ContactBookKind, name: Option<&str>) -> &str {
    match kind {
        ContactBookKind::Shared => "Household contacts",
        ContactBookKind::Private => "Private contacts",
        ContactBookKind::Added => name.unwrap_or("Contacts"),
    }
}

/// The header that names a download (RFC 6266): plain letters, then the exact name.
fn attachment(name: &str) -> Result<HeaderValue, Problem> {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '"' | '\\' | '/' => '_',
            ' '..='~' => c,
            _ => '_',
        })
        .collect();
    let mut value = format!("attachment; filename=\"{plain}.vcf\"");
    if plain != name {
        let exact: String = name
            .bytes()
            .map(|byte| match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => {
                    char::from(byte).to_string()
                }
                _ => format!("%{byte:02X}"),
            })
            .collect();
        value.push_str("; filename*=UTF-8''");
        value.push_str(&exact);
        value.push_str(".vcf");
    }
    HeaderValue::from_str(&value).map_err(|error| Problem::internal(&error))
}

/// The title of the book with this ID, its cards after this one, and the name of the last of
/// them. No cards at the end.
async fn part(
    ctx: &ModuleCtx,
    p: &Principal,
    book: &str,
    after: &str,
) -> Result<(String, Option<(Bytes, String)>), Problem> {
    let mut books = Books::open(ctx, p, false).await?;
    let place = books.numbered(book)?;
    books.still(ctx, p, place, "view").await?;
    let title = title(place.kind(), Some(books.name(place))).to_owned();
    let cards: Vec<(String, String)> = sqlx::query_as(
        "SELECT href,payload FROM (
             SELECT href,payload,
                    sum(octet_length(payload)) OVER (ORDER BY href)-octet_length(payload) AS before
             FROM (SELECT href,payload FROM cards
                   WHERE household_id=$1 AND book_id IS NOT DISTINCT FROM $2 AND href>$3
                   ORDER BY href LIMIT 500) AS next
         ) AS sized WHERE before<$4 ORDER BY href",
    )
    .bind(books.tx.household().uuid())
    .bind(place.column())
    .bind(after)
    .bind(PART)
    .fetch_all(books.tx.conn())
    .await
    .map_err(database_error)?;
    books.commit().await?;
    let Some((last, _)) = cards.last() else {
        return Ok((title, None));
    };
    let last = last.clone();
    let mut text = String::new();
    for (_, card) in cards {
        text.push_str(&card);
        text.push_str(gap(&card));
    }
    Ok((title, Some((text.into(), last))))
}

async fn save(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
) -> Result<Response, Problem> {
    let (title, first) = part(&ctx, &p, &id, "").await?;
    let name = attachment(&title)?;
    let caller: Principal = (*p).clone();
    let (first, last) = first.unzip();
    let rest = stream::try_unfold(last, move |last| {
        let (ctx, caller, book) = (ctx.clone(), caller.clone(), id.clone());
        async move {
            let Some(last) = last else { return Ok(None) };
            let (_, next) = part(&ctx, &caller, &book, &last)
                .await
                .map_err(|_| std::io::Error::other("the book cannot be read any more"))?;
            Ok(next.map(|(text, last)| (text, Some(last))))
        }
    });
    let mut answer = Response::new(Body::from_stream(
        stream::iter(first.map(Ok::<_, std::io::Error>)).chain(rest),
    ));
    let headers = answer.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/vcard; charset=utf-8"),
    );
    headers.insert(CONTENT_DISPOSITION, name);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    Ok(answer)
}

pub(super) fn route() -> Result<RouteSpec, ModuleError> {
    let operation = serde_json::from_value(json!({
        "operationId":"exportContacts","tags":["contacts"],
        "description":"The whole address book as one .vcf file, with every contact as stored. The download breaks off when the caller loses access",
        "parameters":[{"in":"path","required":true,"name":"id","schema":{"type":"string","format":"uuid"},"description":"The address book's module-local UUID, the last part of its global ID"}],
        "responses":{"200":{"description":"Every contact of the address book",
            "content":{"text/vcard":{"schema":{"type":"string","format":"binary"}}}}}}))
    .map_err(|e| ModuleError(e.to_string()))?;
    Ok(RouteSpec::new(1, Method::GET, PATH, get(save), operation))
}

/// Names address books of one type for a host that saves them. The core has checked who may see
/// them.
pub(super) struct BookResolver(ContactBookKind);

impl BookResolver {
    pub(super) const ALL: [Self; 2] = [Self(ContactBookKind::Shared), Self(ContactBookKind::Added)];
}

impl ObjectResolver for BookResolver {
    fn object_type(&self) -> &'static str {
        self.0.object_type()
    }

    fn resolve<'a>(
        &'a self,
        ctx: &'a ModuleCtx,
        scope: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            let ids: Vec<_> = ids.iter().map(GlobalId::uuid).collect();
            let mut tx = ctx.begin(scope).await?;
            let rows: Vec<(Uuid, bool, Option<String>, OffsetDateTime)> = sqlx::query_as(
                "SELECT id,account_id IS NOT NULL,name,now() FROM books
                 WHERE household_id=$1 AND id=ANY($2) AND added=$3 AND deleted_at IS NULL",
            )
            .bind(tx.household().uuid())
            .bind(ids)
            .bind(self.0.type_name() == ADDED.name())
            .fetch_all(tx.conn())
            .await
            .map_err(database_error)?;
            tx.commit().await?;
            let summary =
                |(id, private, name, read): (Uuid, bool, Option<String>, OffsetDateTime)| {
                    let global = GlobalId::from_parts("contacts", self.0.type_name(), id)
                        .map_err(|e| Problem::internal(&e))?;
                    Ok(ObjectSummary::new(
                        global,
                        self.object_type(),
                        title(
                            ContactBookKind::of(name.is_some(), private),
                            name.as_deref(),
                        )
                        .to_owned(),
                        "contacts",
                        read,
                        "/contacts/cards",
                    )
                    .with_mime("text/vcard"))
                };
            rows.into_iter().map(summary).collect()
        })
    }
}
