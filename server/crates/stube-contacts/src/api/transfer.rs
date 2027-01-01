//! Moving a contact to another address book, which changes who sees it.
use super::{
    missing,
    write::{Repeat, Target, answer, body, field, if_match, input, respond, seen, take, target},
};
use crate::{
    Books, books,
    details::{self, In},
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::post,
};
use http::{HeaderMap, Method};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, ModuleCtx, ModuleError, Principal, Problem, RouteMeta, RouteSpec,
    http::HouseholdPrincipal,
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::{PartialSchema as _, ToSchema},
    route::IdempotencyMode,
};
use stube_vcard::Card;
use uuid::Uuid;

const PATH: &str = "/cards/{name}/move";

/// Where a contact goes.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ContactMove {
    /// The global ID of the address book.
    to: String,
}

/// A contact in its new address book. Its old name names nothing any more.
#[derive(Debug, Serialize, ToSchema)]
struct ContactMoved {
    /// The contact's name in that book.
    href: String,
    /// The revision to send in `If-Match`.
    #[schema(format = "uuid")]
    revision: String,
    /// The global ID of the address book that it is in now.
    book: String,
}

/// Creates the contact in the other book and deletes it here, so that no name ever changes
/// who can see it.
async fn transfer(books: &mut Books, from: &Target, to: &str) -> Result<Value, Problem> {
    let place = books.named(to)?;
    let source = seen(books, from).await?;
    if place.id() == from.place.id() {
        return Err(field("/to", "The contact is already in this address book."));
    }
    let card = Card::parse(&source).ok_or_else(missing)?;
    let href = format!("{}.vcf", Uuid::now_v7());
    let revision = books.create(place, &href, &card).await?;
    books
        .delete_moved(from.place, &from.href, from.revision)
        .await?;
    Ok(json!(ContactMoved {
        href,
        revision: revision.to_string(),
        book: place.global(),
    }))
}

/// Whether an earlier answer may be given again. Who has lost that book since gets the 404 of
/// an unknown one.
pub(crate) fn still_theirs(books: &Books, answer: &Value) -> Result<(), Problem> {
    let book = answer["book"].as_str().ok_or_else(missing)?;
    books.named(book).map(|_| ())
}

/// A conflict says what the other book holds, so only a reader moves contacts.
pub(crate) async fn open(ctx: &ModuleCtx, p: &Principal) -> Result<Books, Problem> {
    let books = Books::open(ctx, p, true).await?;
    books.readable()?;
    Ok(books)
}

async fn move_card(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(href): Path<String>,
    In { book }: In,
    headers: HeaderMap,
    (completion, replay): Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let mut books = open(&ctx, &p).await?;
    if let Some(Extension(stored)) = replay {
        still_theirs(&books, &body(&stored.body)?)?;
        return respond(books, stored).await;
    }
    let from = Target {
        place: books.asked(book.as_deref())?,
        href,
        revision: if_match(&headers)?,
    };
    let ContactMove { to } = input(body(&bytes)?)?;
    let moved = transfer(&mut books, &from, &to).await?;
    answer(books, completion, 200, &moved).await
}

pub(super) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    mut args: Value,
) -> Result<Value, Problem> {
    let mut books = open(ctx, call.principal()).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&books, value)?;
        value.clone()
    } else {
        let place = books.asked(take(&mut args, "book").as_deref())?;
        let from = target(place, &mut args, "card")?;
        let to = take(&mut args, "to").ok_or_else(|| field("/to", "Name the address book."))?;
        let value = transfer(&mut books, &from, &to).await?;
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut books.tx, &value).await?;
        }
        value
    };
    books.commit().await?;
    Ok(value)
}

/// The book that a move goes to and who sees it, if the caller may change that book.
pub(super) async fn destination(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Option<String> {
    let mut books = Books::open(ctx, p, true).await.ok()?;
    let place = books.named(args["to"].as_str()?).ok()?;
    let words = books.words(place).await.ok()?;
    books.commit().await.ok()?;
    Some(words)
}

pub(super) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    let wrong = |error: &dyn std::fmt::Display| ModuleError(error.to_string());
    let named = |name: &str| json!({"application/json":{"schema":{"$ref":format!("#/components/schemas/{name}")}}});
    let operation = serde_json::from_value(json!({
        "operationId":"moveContact","tags":["contacts"],
        "description":"Moves a contact to another address book of the caller. It gets a new name, and the old one answers 404 for everyone. Who sees that book then sees the contact",
        "parameters":[details::name(), books::parameter(),
            {"in":"header","required":true,"name":"If-Match","schema":{"type":"string"},
             "description":"The quoted revision that the caller has seen"}],
        "requestBody":{"required":true,"content":named("ContactMove")},
        "responses":{"200":{"description":"Where the contact is now",
            "headers":{"ETag":{"schema":{"type":"string"},"description":"The new revision"}},
            "content":named("ContactMoved")}}}))
    .map_err(|e| wrong(&e))?;
    out.add(
        RouteSpec::new(1, Method::POST, PATH, post(move_card), operation)
            .with_components(details::components(vec![
                ("ContactMove", ContactMove::schema()),
                ("ContactMoved", ContactMoved::schema()),
            ]))
            .with_meta(
                RouteMeta::rest(&Method::POST).with_idempotency(IdempotencyMode::ReplayAuthorized),
            ),
    );
    out.add(
        ToolSpec::builder(
            "move_card",
            "Move a contact to another address book",
            "Move a contact to another address book, by its ID from contacts_list_books. In the shared book every member of the household except guests can see and change it. In the private book the others no longer see it. The contact gets a new href and revision, which the answer names. The person is asked each time.",
        ).title_in("de", "Kontakt in ein anderes Adressbuch verschieben")
        .input_schema(json!({"type":"object","properties":{
            "card":{"type":"string","description":"The contact's href from contacts_list_cards"},
            "book":books::argument(),
            "revision":{"type":"string","format":"uuid","description":"The revision from contacts_get_card or contacts_list_cards"},
            "to":{"type":"string","description":"The ID of the address book that the contact goes to"}
        },"required":["card","revision","to"],"additionalProperties":false}))
        .output_schema(json!(ContactMoved::schema()))
        .output_trust(OutputTrust::Trusted)
        .annotations(ToolAnnotations::new(false, true, true, false))
        .always_confirm()
        .transactional_replay()
        .rest_counterpart("POST", PATH)
        .build()
        .map_err(|e| wrong(&e))?,
    );
    Ok(())
}
