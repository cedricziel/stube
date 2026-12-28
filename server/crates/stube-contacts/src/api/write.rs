//! Creating, changing and deleting a contact, the same for a request and a tool call.
use super::{contribute, item, missing};
use crate::{Book, Card, details, summaries};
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
struct Target {
    href: String,
    revision: Uuid,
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

fn field(pointer: &str, detail: impl Into<String>) -> Problem {
    Problem::validation([FieldError::new(pointer, detail)])
}

fn stale() -> Problem {
    Problem::core(CoreProblem::PreconditionFailed)
}

fn input<T: DeserializeOwned>(value: Value) -> Result<T, Problem> {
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
fn if_match(headers: &HeaderMap) -> Result<Uuid, Problem> {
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

/// Takes the contact and its revision out of a tool's arguments.
fn target(args: &mut Value, name: &str) -> Result<Target, Problem> {
    let mut text = |key: &str| {
        let value = args.as_object_mut().and_then(|args| args.remove(key));
        value
            .and_then(|value| value.as_str().map(str::to_owned))
            .ok_or_else(|| field(&format!("/{key}"), "Name the contact and its revision."))
    };
    Ok(Target {
        href: text(name)?,
        revision: revision(&text("revision")?)?,
    })
}

/// The stored text of the revision that the caller has seen. The statement that changes it
/// compares the revision again.
async fn seen(book: &mut Book, target: &Target) -> Result<String, Problem> {
    let (revision, source) = book.get(&target.href).await?.ok_or_else(missing)?;
    if revision != target.revision {
        return Err(stale());
    }
    Ok(source)
}

fn parsed(source: &str) -> Result<Card<'_>, Problem> {
    Card::parse(source).ok_or_else(|| Problem::core(CoreProblem::Internal))
}

async fn add(book: &mut Book, mut args: Value) -> Result<Value, Problem> {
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
    let revision = book.create(&href, &card).await?;
    Ok(item(&href, revision, &summaries::of(&card)))
}

async fn change(
    book: &mut Book,
    target: Target,
    wanted: impl FnOnce(&Card<'_>) -> ContactChange,
) -> Result<(Target, String), Problem> {
    let source = seen(book, &target).await?;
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
        book.replace(&target.href, target.revision, &card).await?
    };
    let href = target.href;
    Ok((Target { href, revision }, text))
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

/// Opens the book for an action. An answer that shows the contact, also one that was given
/// earlier, needs the right to read it.
async fn open(ctx: &ModuleCtx, p: &Principal, action: Action) -> Result<Book, Problem> {
    let book = Book::open(ctx, p, true).await?;
    if matches!(action, Action::Update | Action::Phone) {
        book.readable()?;
    }
    Ok(book)
}

async fn remove(book: &mut Book, target: &Target) -> Result<Value, Problem> {
    // Only a reader learns that there is no such contact.
    if book.readable().is_ok() {
        seen(book, target).await?;
    }
    book.delete(&target.href, target.revision).await?;
    Ok(json!({"deleted": true}))
}

pub(super) async fn tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    mut args: Value,
) -> Result<Value, Problem> {
    let action = contribute::action(action).ok_or_else(missing)?;
    let mut book = open(ctx, call.principal(), action).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        value.clone()
    } else {
        let value = match action {
            Action::Create => add(&mut book, args).await?,
            Action::Update => {
                let target = target(&mut args, "card")?;
                let wanted = input(args)?;
                let (now, text) = change(&mut book, target, |_| wanted).await?;
                details::shown(&now.href, now.revision, &parsed(&text)?)
            }
            Action::Delete => remove(&mut book, &target(&mut args, "card")?).await?,
            Action::Phone => correct_phone(&mut book, args).await?,
        };
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut book.tx, &value).await?;
        }
        value
    };
    book.commit().await?;
    Ok(value)
}

async fn correct_phone(book: &mut Book, mut args: Value) -> Result<Value, Problem> {
    let target = target(&mut args, "href")?;
    let number: String = input(args["phone"].take())?;
    let (now, text) = change(book, target, |card| first_number(card, number)).await?;
    Ok(item(
        &now.href,
        now.revision,
        &summaries::of(&parsed(&text)?),
    ))
}

/// What the gateway passes along so that a repeated request gets the first answer.
type Repeat = (
    Option<Extension<IdempotencyCompletion>>,
    Option<Extension<StoredResponse>>,
);

/// Keeps the answer for a repeated request and ends the transaction.
async fn answer(
    mut book: Book,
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
        let place = format!("/api/contacts/v1/cards/{href}");
        stored.headers.push(("location".into(), place));
    }
    if let Some(Extension(ticket)) = completion {
        ticket.complete(book.tx.conn(), &stored).await?;
    }
    respond(book, stored).await
}

async fn respond(book: Book, stored: StoredResponse) -> Result<Response, Problem> {
    book.commit().await?;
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

fn body(bytes: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(bytes).map_err(|e| field("", e.to_string()))
}

pub(super) async fn post_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut book = open(&ctx, &p, Action::Create).await?;
    if let Some(Extension(stored)) = replay {
        return respond(book, stored).await;
    }
    let value = add(&mut book, body(&bytes)?).await?;
    answer(book, completion, 201, &value).await
}

pub(super) async fn patch_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(href): Path<String>,
    headers: HeaderMap,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut book = open(&ctx, &p, Action::Update).await?;
    if let Some(Extension(stored)) = replay {
        return respond(book, stored).await;
    }
    let revision = if_match(&headers)?;
    let wanted = input(body(&bytes)?)?;
    let (now, text) = change(&mut book, Target { href, revision }, |_| wanted).await?;
    let value = details::shown(&now.href, now.revision, &parsed(&text)?);
    answer(book, completion, 200, &value).await
}

pub(super) async fn delete_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(href): Path<String>,
    headers: HeaderMap,
    (completion, replay): Repeat,
) -> Result<Response, Problem> {
    let mut book = open(&ctx, &p, Action::Delete).await?;
    if let Some(Extension(stored)) = replay {
        return respond(book, stored).await;
    }
    let revision = if_match(&headers)?;
    let value = remove(&mut book, &Target { href, revision }).await?;
    answer(book, completion, 204, &value).await
}

pub(super) async fn put_phone(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut book = open(&ctx, &p, Action::Phone).await?;
    if let Some(Extension(stored)) = replay {
        return respond(book, stored).await;
    }
    let value = correct_phone(&mut book, body(&bytes)?).await?;
    answer(book, completion, 200, &value).await
}
