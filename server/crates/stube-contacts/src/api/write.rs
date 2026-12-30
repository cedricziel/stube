//! Creating, changing and deleting a contact, the same for a request and a tool call.
use super::{contribute, item, missing};
use crate::{
    Books, Card, Place,
    details::{self, In},
    summaries,
};
use axum::{
    Extension,
    body::{Body, Bytes},
    extract::{Path, State},
    response::Response,
};
use http::{
    HeaderMap,
    header::{IF_MATCH, IF_NONE_MATCH},
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, FieldError, IdempotencyCompletion, ModuleCtx, Principal, Problem, StoredResponse,
    http::HouseholdPrincipal,
    mcp::{ToolCallCtx, ToolReplay},
    time::{OffsetDateTime, format_description::well_known::Rfc3339},
};
use stube_vcard::{ContactChange, ContactEntryChange, Refused, create};
use uuid::Uuid;

/// One revision of one contact.
pub(super) struct Target {
    pub(super) place: Place,
    pub(super) href: String,
    pub(super) revision: Uuid,
}

/// What a caller asks for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Create,
    Update,
    Delete,
    /// The older way to correct only the first number.
    Phone,
}

pub(crate) fn field(pointer: &str, detail: impl Into<String>) -> Problem {
    Problem::validation([FieldError::new(pointer, detail)])
}

fn stale() -> Problem {
    Problem::core(CoreProblem::PreconditionFailed)
}

pub(crate) fn input<T: DeserializeOwned>(value: Value) -> Result<T, Problem> {
    serde_json::from_value(value).map_err(|e| field("", e.to_string()))
}

fn refused(refused: Refused) -> Problem {
    match refused {
        Refused::TooLarge => Problem::core(CoreProblem::PayloadTooLarge),
        Refused::Fields(faults) => Problem::validation(
            faults
                .into_iter()
                .map(|fault| FieldError::new(fault.pointer, fault.detail)),
        ),
    }
}

/// Only the exact text of a revision names one.
fn revision(text: &str) -> Result<Uuid, Problem> {
    text.parse::<Uuid>()
        .ok()
        .filter(|id| id.to_string() == text)
        .ok_or_else(stale)
}

/// The revision in `If-Match`. A change without one could undo someone else's.
pub(super) fn if_match(headers: &HeaderMap) -> Result<Uuid, Problem> {
    let needed = || field("", "Send the contact's revision in one If-Match header.");
    let mut all = headers.get_all(IF_MATCH).iter();
    let (Some(tag), None, false) = (all.next(), all.next(), headers.contains_key(IF_NONE_MATCH))
    else {
        return Err(needed());
    };
    let tag = tag.to_str().map_err(|_| needed())?;
    let tag = tag.strip_prefix('"').and_then(|tag| tag.strip_suffix('"'));
    revision(tag.ok_or_else(stale)?)
}

/// Takes a text out of a body or a tool's arguments.
pub(crate) fn take(args: &mut Value, key: &str) -> Option<String> {
    let value = args.as_object_mut()?.remove(key)?;
    value.as_str().map(str::to_owned)
}

/// The book of a new contact. It has no default, so that nobody shares one by leaving it out.
fn chosen(books: &Books, args: &mut Value) -> Result<Place, Problem> {
    let book = take(args, "book").ok_or_else(|| {
        field(
            "/book",
            "Name the address book, so that it is clear who sees the contact.",
        )
    })?;
    books.named(&book)
}

/// Takes the contact and its revision out of a tool's arguments.
pub(super) fn target(place: Place, args: &mut Value, name: &str) -> Result<Target, Problem> {
    let mut text = |key: &str| {
        take(args, key)
            .ok_or_else(|| field(&format!("/{key}"), "Name the contact and its revision."))
    };
    Ok(Target {
        place,
        href: text(name)?,
        revision: revision(&text("revision")?)?,
    })
}

/// The stored text of the revision that the caller has seen. The statement that changes it
/// compares the revision again.
pub(super) async fn seen(books: &mut Books, target: &Target) -> Result<String, Problem> {
    let found = books.get(target.place, &target.href).await?;
    let (revision, source) = found.ok_or_else(missing)?;
    if revision != target.revision {
        return Err(stale());
    }
    Ok(source)
}

fn parsed(source: &str) -> Result<Card<'_>, Problem> {
    Card::parse(source).ok_or_else(|| Problem::core(CoreProblem::Internal))
}

async fn add(books: &mut Books, place: Place, mut args: Value) -> Result<Value, Problem> {
    let phone = args.as_object_mut().and_then(|args| args.remove("phone"));
    let mut wanted: ContactChange = input(args)?;
    if let Some(phone) = phone {
        if wanted.phones.is_some() {
            return Err(field("/phone", "Send either phone or phones."));
        }
        wanted.phones = Some(vec![ContactEntryChange {
            value: Some(input(phone)?),
            ..ContactEntryChange::default()
        }]);
    }
    let uid = Uuid::now_v7();
    let source = create(&uid.to_string(), &wanted).map_err(refused)?;
    let card = parsed(&source)?;
    let href = format!("{uid}.vcf");
    let revision = books.create(place, &href, &card).await?;
    Ok(item(place, &href, revision, &summaries::of(&card)))
}

async fn change(
    books: &mut Books,
    target: Target,
    wanted: impl FnOnce(&Card<'_>) -> ContactChange,
) -> Result<(Target, String), Problem> {
    let source = seen(books, &target).await?;
    let old = parsed(&source)?;
    let now = OffsetDateTime::now_utc()
        .replace_nanosecond(0)
        .map_err(|e| Problem::internal(&e))?
        .format(&Rfc3339)
        .map_err(|e| Problem::internal(&e))?;
    let text = old.changed(&wanted(&old), &now).map_err(refused)?;
    let revision = if text == source {
        // Nobody has to load it again.
        target.revision
    } else {
        let card = parsed(&text)?;
        let Target {
            place,
            href,
            revision,
        } = &target;
        books.replace(*place, href, *revision, &card).await?
    };
    Ok((Target { revision, ..target }, text))
}

/// Replaces the first number and keeps the others.
fn first_number(card: &Card<'_>, number: String) -> ContactChange {
    let mut phones: Vec<_> = card
        .fields()
        .phones
        .iter()
        .map(|phone| ContactEntryChange {
            id: Some(phone.id),
            ..ContactEntryChange::default()
        })
        .collect();
    if phones.is_empty() {
        phones.push(ContactEntryChange::default());
    }
    phones[0].value = Some(number);
    ContactChange {
        phones: Some(phones),
        ..ContactChange::default()
    }
}

/// Opens the books for an action. An answer that shows the contact, also one that was given
/// earlier, needs the right to read it.
async fn open(ctx: &ModuleCtx, p: &Principal, action: Action) -> Result<Books, Problem> {
    let books = Books::open(ctx, p, true).await?;
    if matches!(action, Action::Update | Action::Phone) {
        books.readable()?;
    }
    Ok(books)
}

async fn remove(books: &mut Books, target: &Target) -> Result<Value, Problem> {
    // Only a reader learns that there is no such contact.
    if books.readable().is_ok() {
        seen(books, target).await?;
    }
    books
        .delete(target.place, &target.href, target.revision)
        .await?;
    Ok(json!({"deleted": true}))
}

pub(super) async fn tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    let action = contribute::action(action).ok_or_else(missing)?;
    let mut books = open(ctx, call.principal(), action).await?;
    // Also before an earlier answer is given again: the caller may have lost the book.
    let place = match action {
        Action::Create => chosen(&books, &mut args)?,
        Action::Phone => books.shared()?,
        Action::Update | Action::Delete => books.asked(take(&mut args, "book").as_deref())?,
    };
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let value = match action {
            Action::Create => add(&mut books, place, args).await?,
            Action::Update => {
                let target = target(place, &mut args, "card")?;
                let wanted = input(args)?;
                let (now, text) = change(&mut books, target, |_| wanted).await?;
                details::shown(place, &now.href, now.revision, &parsed(&text)?)
            }
            Action::Delete => remove(&mut books, &target(place, &mut args, "card")?).await?,
            Action::Phone => correct_phone(&mut books, place, args).await?,
        };
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut books.tx, &value).await?;
        }
        value
    };
    books.commit().await?;
    Ok(value)
}

async fn correct_phone(books: &mut Books, place: Place, mut args: Value) -> Result<Value, Problem> {
    let target = target(place, &mut args, "href")?;
    let number: String = input(args["phone"].take())?;
    let (now, text) = change(books, target, |card| first_number(card, number)).await?;
    Ok(item(
        place,
        &now.href,
        now.revision,
        &summaries::of(&parsed(&text)?),
    ))
}

/// What the gateway passes along so that a repeated request gets the first answer.
pub(crate) type Repeat = (
    Option<Extension<IdempotencyCompletion>>,
    Option<Extension<StoredResponse>>,
);

/// Keeps the answer for a repeated request and ends the transaction.
pub(super) async fn answer(
    mut books: Books,
    completion: Option<Extension<IdempotencyCompletion>>,
    status: u16,
    value: &Value,
) -> Result<Response, Problem> {
    let mut stored = StoredResponse {
        status,
        headers: Vec::new(),
        body: Bytes::new(),
    };
    if status != 204 {
        let revision = value["revision"].as_str().unwrap_or_default();
        stored.headers = vec![
            ("content-type".into(), "application/json".into()),
            ("etag".into(), format!("\"{revision}\"")),
        ];
        stored.body = serde_json::to_vec(value)
            .map_err(|e| Problem::internal(&e))?
            .into();
    }
    if status == 201 {
        let href = value["href"].as_str().unwrap_or_default();
        let book = value["book"].as_str().unwrap_or_default();
        let address = format!("/api/contacts/v1/cards/{href}?book={book}");
        stored.headers.push(("location".into(), address));
    }
    if let Some(Extension(ticket)) = completion {
        ticket.complete(books.tx.conn(), &stored).await?;
    }
    respond(books, stored).await
}

pub(crate) async fn respond(books: Books, stored: StoredResponse) -> Result<Response, Problem> {
    books.commit().await?;
    let mut response = Response::builder().status(stored.status);
    for (key, value) in &stored.headers {
        response = response.header(key, value);
    }
    let mut response = response
        .body(Body::from(stored.body.clone()))
        .map_err(|e| Problem::internal(&e))?;
    response.extensions_mut().insert(stored);
    Ok(response)
}

pub(crate) fn body(bytes: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(bytes).map_err(|e| field("", e.to_string()))
}

pub(super) async fn post_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut books = open(&ctx, &p, Action::Create).await?;
    let mut args = body(&bytes)?;
    let place = chosen(&books, &mut args)?;
    if let Some(Extension(stored)) = replay {
        return respond(books, stored).await;
    }
    let value = add(&mut books, place, args).await?;
    answer(books, completion, 201, &value).await
}

pub(super) async fn patch_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(href): Path<String>,
    In { book }: In,
    headers: HeaderMap,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut books = open(&ctx, &p, Action::Update).await?;
    let place = books.asked(book.as_deref())?;
    if let Some(Extension(stored)) = replay {
        return respond(books, stored).await;
    }
    let target = Target {
        place,
        href,
        revision: if_match(&headers)?,
    };
    let wanted = input(body(&bytes)?)?;
    let (now, text) = change(&mut books, target, |_| wanted).await?;
    let value = details::shown(place, &now.href, now.revision, &parsed(&text)?);
    answer(books, completion, 200, &value).await
}

pub(super) async fn delete_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(href): Path<String>,
    In { book }: In,
    headers: HeaderMap,
    (completion, replay): Repeat,
) -> Result<Response, Problem> {
    let mut books = open(&ctx, &p, Action::Delete).await?;
    let place = books.asked(book.as_deref())?;
    if let Some(Extension(stored)) = replay {
        return respond(books, stored).await;
    }
    let target = Target {
        place,
        href,
        revision: if_match(&headers)?,
    };
    let value = remove(&mut books, &target).await?;
    answer(books, completion, 204, &value).await
}

pub(super) async fn put_phone(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut books = open(&ctx, &p, Action::Phone).await?;
    let place = books.shared()?;
    if let Some(Extension(stored)) = replay {
        return respond(books, stored).await;
    }
    let value = correct_phone(&mut books, place, body(&bytes)?).await?;
    answer(books, completion, 200, &value).await
}
