//! Adding an address book, giving it another name, deleting it, and bringing it back within 30
//! days. A request and a tool call take the same way.
use crate::{
    Books, Place,
    api::{
        missing,
        write::{Repeat, body, field, input, respond, take},
    },
    books::{ADDED, ContactBookKind, ContactBookSeenBy, schemas, short},
    details,
};
use axum::{
    Extension,
    body::Bytes,
    extract::{Path, State},
    response::Response,
    routing::{delete, patch, post},
};
use http::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::{
    Contributions, ModuleCtx, ModuleError, Principal, Problem, RouteMeta, RouteSpec,
    StoredResponse,
    collections::added::{LIMIT, NameRefused, valid_name},
    http::HouseholdPrincipal,
    mcp::{OutputTrust, ToolAnnotations, ToolCallCtx, ToolReplay, ToolSpec},
    openapi::PartialSchema as _,
    route::IdempotencyMode,
};
use utoipa::ToSchema;

const COLLECTION: &str = "/books";
const PATH: &str = "/books/{id}";
const RESTORE: &str = "/books/{id}/restore";
const TAKE_OVER: &str = "/books/{id}/take-over";
const LONGEST: usize = 60;

/// What an added address book is called.
#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
struct ContactBookName {
    /// 1 to 60 characters. Not Private or Household, which say who sees those books.
    name: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Create,
    Rename,
    Delete,
    Restore,
    TakeOver,
}

/// Which book a request means: by the ID in a path, or the global one of a tool call.
#[derive(Clone, Copy)]
enum Named<'a> {
    New,
    Path(&'a str),
    Tool(&'a str),
}

impl Named<'_> {
    fn find(self, books: &Books) -> Result<Place, Problem> {
        match self {
            Self::New => Err(missing()),
            Self::Path(id) => books.numbered(id),
            Self::Tool(id) => books.named(id),
        }
    }

    /// Also one that the caller can only see: whether that is enough is decided later.
    fn seen(self, books: &Books) -> Result<Place, Problem> {
        match self {
            Self::New => None,
            Self::Path(id) | Self::Tool(id) => books.seen(id),
        }
        .ok_or_else(missing)
    }

    /// Everyone has the other two, so nobody renames or deletes them.
    fn added(self, books: &Books) -> Result<Place, Problem> {
        let place = self.find(books)?;
        if place.kind() == ContactBookKind::Added {
            return Ok(place);
        }
        Err(field(
            "",
            "Everyone has Private and Household, so they stay as they are.",
        ))
    }
}

/// A name that says nothing false in a list or a question.
fn name(args: Value) -> Result<String, Problem> {
    let ContactBookName { name } = input(args)?;
    valid_name(&name, LONGEST).map_err(|refused| {
        let detail = match refused {
            NameRefused::Hidden => {
                "Leave out characters that are invisible or change the direction of text."
            }
            NameRefused::Reserved => {
                "Private and Household are the names of the address books that everyone has."
            }
            _ => "Give a name of 1 to 60 characters.",
        };
        field("/name", detail)
    })
}

async fn open(ctx: &ModuleCtx, p: &Principal, action: Action) -> Result<Books, Problem> {
    let books = Books::alone(ctx, p).await?;
    // The answer names a book and counts its contacts.
    books.readable()?;
    if action == Action::Create {
        // A guest has no part in the household's book, and adds none.
        books.shared()?;
    }
    Ok(books)
}

/// Whether an earlier answer may be given again. Who has lost that book since gets the 404 of
/// an unknown one. The answer to a deletion names no book.
fn still_theirs(books: &Books, answer: &Value) -> Result<(), Problem> {
    let Some(book) = answer["id"].as_str() else {
        return Ok(());
    };
    books.named(book).map(|_| ())
}

async fn perform(
    ctx: &ModuleCtx,
    p: &Principal,
    books: &mut Books,
    (action, book): (Action, Named<'_>),
    args: Value,
) -> Result<Value, Problem> {
    let place = match action {
        Action::Create => {
            let name = name(args)?;
            let made = ADDED.create(ctx, &mut books.tx, p, &name, &[]).await;
            let row = made.map_err(|problem| {
                if problem.status() != StatusCode::INSUFFICIENT_STORAGE {
                    return problem;
                }
                problem.with_detail(format!(
                    "You can add {LIMIT} address books. A deleted one counts until it is gone for good."
                ))
            })?;
            let place = Place::new(row.id, ContactBookKind::Added);
            books.added.push(row);
            place
        }
        Action::Rename => {
            let place = book.added(books)?;
            let name = name(args)?;
            let tx = &mut books.tx;
            let row = ADDED.change(tx, p, place.id(), Some(&name), &[]).await?;
            books.added.retain(|known| known.id != row.id);
            books.added.push(row);
            place
        }
        Action::Delete => {
            let place = book.added(books)?;
            ADDED.delete(ctx, &mut books.tx, p, place.id()).await?;
            return Ok(json!({"deleted": true}));
        }
        Action::Restore => {
            books.only_deleted(ctx, p).await?;
            let place = book.find(books)?;
            ADDED.restore(ctx, &mut books.tx, p, place.id()).await?;
            ADDED.found_again(ctx, &mut books.tx, place.id()).await?;
            books.search_later(place).await?;
            for row in &mut books.added {
                (row.deleted_at, row.edits) = (None, true);
            }
            place
        }
        Action::TakeOver => {
            let place = book.seen(books)?;
            take_over(ctx, p, books, place).await?;
            place
        }
    };
    let shown = books.described(&[place]).await?.pop();
    Ok(json!(shown.ok_or_else(missing)?))
}

/// Makes the caller the owner of a book whose owner is gone.
async fn take_over(
    ctx: &ModuleCtx,
    p: &Principal,
    books: &mut Books,
    place: Place,
) -> Result<(), Problem> {
    if place.kind() != ContactBookKind::Added {
        return Err(field("", "Nobody can take over Private or Household."));
    }
    let taken = ADDED.take_over(ctx, &mut books.tx, p, place.id()).await;
    taken.map_err(|problem| match problem.status() {
        StatusCode::CONFLICT => problem.with_detail("This address book has an owner."),
        StatusCode::FORBIDDEN => {
            problem.with_detail("Only someone who can change this address book can take it over.")
        }
        StatusCode::INSUFFICIENT_STORAGE => problem.with_detail(
            "You have as many address books as one person can have. A deleted one counts until it is gone for good.",
        ),
        _ => problem,
    })?;
    let caller = books.caller;
    for row in &mut books.added {
        if row.id == place.id() {
            (row.owner, row.edits) = (Some(caller), true);
        }
    }
    Ok(())
}

async fn answer(
    ctx: &ModuleCtx,
    p: &Principal,
    (action, book): (Action, Named<'_>),
    (completion, replay): Repeat,
    bytes: &[u8],
) -> Result<Response, Problem> {
    let mut books = open(ctx, p, action).await?;
    if let Some(Extension(stored)) = replay {
        if !stored.body.is_empty() {
            still_theirs(&books, &body(&stored.body)?)?;
        }
        return respond(books, stored).await;
    }
    let args = match action {
        Action::Create | Action::Rename => body(bytes)?,
        Action::Delete | Action::Restore | Action::TakeOver => Value::Null,
    };
    let value = perform(ctx, p, &mut books, (action, book), args).await?;
    let mut stored = StoredResponse {
        status: 204,
        headers: Vec::new(),
        body: Bytes::new(),
    };
    if action != Action::Delete {
        stored.status = if action == Action::Create { 201 } else { 200 };
        stored.headers = vec![("content-type".into(), "application/json".into())];
        stored.body = value.to_string().into();
    }
    if let Some(Extension(ticket)) = completion {
        ticket.complete(books.tx.conn(), &stored).await?;
    }
    respond(books, stored).await
}

async fn add(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    repeat: Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    answer(&ctx, &p, (Action::Create, Named::New), repeat, &bytes).await
}

async fn rename(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    repeat: Repeat,
    bytes: Bytes,
) -> Result<Response, Problem> {
    let what = (Action::Rename, Named::Path(&id));
    answer(&ctx, &p, what, repeat, &bytes).await
}

async fn delete_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    repeat: Repeat,
) -> Result<Response, Problem> {
    let what = (Action::Delete, Named::Path(&id));
    answer(&ctx, &p, what, repeat, &[]).await
}

async fn restore_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    repeat: Repeat,
) -> Result<Response, Problem> {
    let what = (Action::Restore, Named::Path(&id));
    answer(&ctx, &p, what, repeat, &[]).await
}

async fn take_over_one(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(id): Path<String>,
    repeat: Repeat,
) -> Result<Response, Problem> {
    let what = (Action::TakeOver, Named::Path(&id));
    answer(&ctx, &p, what, repeat, &[]).await
}

/// Answers a tool call, or `None` for a tool of another file.
pub(crate) async fn call(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: &str,
    args: &mut Value,
) -> Option<Result<Value, Problem>> {
    let action = match action {
        "create_book" => Action::Create,
        "rename_book" => Action::Rename,
        "delete_book" => Action::Delete,
        "restore_book" => Action::Restore,
        "take_over_book" => Action::TakeOver,
        _ => return None,
    };
    Some(tool(ctx, call, action, args.take()).await)
}

async fn tool(
    ctx: &ModuleCtx,
    call: &dyn ToolCallCtx,
    action: Action,
    mut args: Value,
) -> Result<Value, Problem> {
    let p = call.principal();
    let mut books = open(ctx, p, action).await?;
    let value = if let Some(ToolReplay::Stored(value)) = call.replay() {
        still_theirs(&books, value)?;
        value.clone()
    } else {
        let named = take(&mut args, "book").unwrap_or_default();
        let book = match action {
            Action::Create => Named::New,
            _ => Named::Tool(&named),
        };
        let value = perform(ctx, p, &mut books, (action, book), args).await?;
        if let Some(ticket) = call.replay() {
            ticket.complete(&mut books.tx, &value).await?;
        }
        value
    };
    books.commit().await?;
    Ok(value)
}

/// What a person is asked before an assistant renames, deletes or takes over a book: what goes
/// and that it can come back, or what an owner can do, and last the names that somebody chose.
pub(crate) async fn question(
    ctx: &ModuleCtx,
    p: &Principal,
    action: &str,
    args: &Value,
) -> Option<String> {
    if !matches!(action, "rename_book" | "delete_book" | "take_over_book") {
        return None;
    }
    let known = async {
        let mut books = Books::open(ctx, p, false).await.ok()?;
        let place = books.named(args["book"].as_str()?).ok()?;
        let known = books.described(&[place]).await.ok()?.pop()?;
        let words = books.words(place).await.ok()?;
        books.commit().await.ok()?;
        let shared = known.seen_by != ContactBookSeenBy::You;
        Some((known.contacts, words, shared))
    };
    let known = known.await;
    let words = known
        .as_ref()
        .map_or("Unknown address book", |known| &known.1);
    if action == "rename_book" {
        let name = short(args["name"].as_str().unwrap_or_default());
        return Some(format!("{words}: new name {name}"));
    }
    if action == "take_over_book" {
        return Some(format!("As owner you can share and delete it: {words}"));
    }
    let contacts = match &known {
        Some((1, ..)) => "its 1 contact".to_owned(),
        Some((contacts, ..)) => format!("all {contacts} contacts"),
        None => "all its contacts".to_owned(),
    };
    let only = match &known {
        Some((.., true)) => ", then only for you",
        _ => "",
    };
    Some(format!(
        "With {contacts}, restorable for 30 days{only}: {words}"
    ))
}

/// What someone can see or change after a share, without the book's name: it stands before
/// everything else in the question.
pub(crate) async fn gained(ctx: &ModuleCtx, p: &Principal, args: &Value) -> String {
    let known = async {
        let mut books = Books::open(ctx, p, true).await?;
        books.readable()?;
        let place = books.named(args["object"].as_str().unwrap_or_default())?;
        let known = books.described(&[place]).await?.pop();
        books.commit().await?;
        Ok::<_, Problem>(known.map_or(0, |known| known.contacts))
    };
    let contacts = match known.await {
        Ok(1) => "Its 1 contact".to_owned(),
        Ok(contacts) if contacts > 1 => format!("All {contacts} contacts"),
        // An empty one gets contacts later, and a number that cannot be read is not hidden.
        _ => "All its contacts".to_owned(),
    };
    let role = args["new_role"].as_str().or(args["role"].as_str());
    let can = match role {
        Some("viewer") => "seen",
        _ => "seen and changed",
    };
    let subject = args["subject"].as_str().unwrap_or_default();
    let later = if subject.starts_with("stube:core:household:") {
        ", also by people who join later"
    } else {
        ""
    };
    format!("{contacts} can be {can}{later}")
}

struct Offer {
    action: Action,
    tool: &'static str,
    title: &'static str,
    description: &'static str,
    operation: &'static str,
    about: &'static str,
}

const OFFERS: [Offer; 5] = [
    Offer {
        action: Action::Create,
        tool: "create_book",
        title: "Add an address book",
        description: "Add an address book with a name, for contacts that belong together. Only the person sees it and what is in it. Each person can add 20.",
        operation: "createContactBook",
        about: "Adds an address book that only the caller sees. Each person can add 20",
    },
    Offer {
        action: Action::Rename,
        tool: "rename_book",
        title: "Rename an address book",
        description: "Give an address book that the person added another name. Its contacts and its ID stay. Private and Household keep their names.",
        operation: "renameContactBook",
        about: "Gives an address book that the caller added another name",
    },
    Offer {
        action: Action::Delete,
        tool: "delete_book",
        title: "Delete an address book",
        description: "Delete an address book that the person added, with all its contacts. contacts_restore_book brings it back within 30 days. Private and Household cannot be deleted. The person is asked each time.",
        operation: "deleteContactBook",
        about: "Deletes an address book that the caller added, with its contacts. The caller can restore it for 30 days",
    },
    Offer {
        action: Action::Restore,
        tool: "restore_book",
        title: "Restore a deleted address book",
        description: "Bring back an address book that the person deleted in the last 30 days. Its contacts are there as before, and only the person sees it.",
        operation: "restoreContactBook",
        about: "Brings back an address book that the caller deleted in the last 30 days, with its contacts, their names and revisions",
    },
    Offer {
        action: Action::TakeOver,
        tool: "take_over_book",
        title: "Take over an address book",
        description: "Make the person the owner of an address book whose owner is gone, so that they can share, rename and delete it. Its contacts stay, and nobody gets or loses access. The person is asked each time.",
        operation: "takeOverContactBook",
        about: "Makes the caller the owner of an address book whose owner is gone. Who can change it can do that, and who can only see it when nobody can change it. Nobody gets or loses access",
    },
];

impl Offer {
    fn route(&self) -> Result<RouteSpec, ModuleError> {
        let named = |name: &str| json!({"application/json":{"schema":{"$ref":format!("#/components/schemas/{name}")}}});
        let mut operation = json!({
            "operationId":self.operation,"tags":["contacts"],"description":self.about,
            "responses":{"200":{"description":"The address book","content":named("ContactBook")}}});
        let mut schemas = schemas();
        if matches!(self.action, Action::Create | Action::Rename) {
            operation["requestBody"] = json!({"required":true,"content":named("ContactBookName")});
            schemas.push(("ContactBookName", ContactBookName::schema()));
        }
        if self.action != Action::Create {
            operation["parameters"] = json!([{"in":"path","required":true,"name":"id","schema":{"type":"string","format":"uuid"},
                "description":"The address book's module-local UUID, the last part of its global ID"}]);
        }
        let (method, path, handler) = match self.action {
            Action::Create => {
                let made = operation["responses"]["200"].take();
                operation["responses"] = json!({"201": made});
                (Method::POST, COLLECTION, post(add))
            }
            Action::Rename => (Method::PATCH, PATH, patch(rename)),
            Action::Delete => {
                operation["responses"] = json!({"204":{"description":"Deleted"}});
                (Method::DELETE, PATH, delete(delete_one))
            }
            Action::Restore => (Method::POST, RESTORE, post(restore_one)),
            Action::TakeOver => (Method::POST, TAKE_OVER, post(take_over_one)),
        };
        let meta = RouteMeta::rest(&method)
            .with_idempotency(IdempotencyMode::ReplayAuthorized)
            // The answer counts the contacts.
            .with_extra_scope("contacts:read");
        let operation =
            serde_json::from_value(operation).map_err(|e| ModuleError(e.to_string()))?;
        Ok(RouteSpec::new(1, method, path, handler, operation)
            .with_components(details::components(schemas))
            .with_meta(meta))
    }

    fn tool(&self) -> Result<ToolSpec, ModuleError> {
        let name =
            json!({"type":"string","description":"1 to 60 characters. Not Private or Household"});
        let from = match self.action {
            Action::Restore => " with deleted true",
            Action::TakeOver => ", where can_take_over is true",
            _ => "",
        };
        let book = json!({"type":"string",
            "description":format!("The ID of the address book from contacts_list_books{from}")});
        let (properties, required, method, path) = match self.action {
            Action::Create => (json!({"name":name}), json!(["name"]), "POST", COLLECTION),
            Action::Rename => (
                json!({"book":book,"name":name}),
                json!(["book", "name"]),
                "PATCH",
                PATH,
            ),
            Action::Delete => (json!({"book":book}), json!(["book"]), "DELETE", PATH),
            Action::Restore => (json!({"book":book}), json!(["book"]), "POST", RESTORE),
            Action::TakeOver => (json!({"book":book}), json!(["book"]), "POST", TAKE_OVER),
        };
        let deletes = self.action == Action::Delete;
        let (output, trust) = if deletes {
            let done = json!({"type":"object","properties":{"deleted":{"type":"boolean"}},"required":["deleted"]});
            (done, OutputTrust::Trusted)
        } else {
            // People choose the names.
            let book = details::inline("ContactBook", &schemas());
            (book, OutputTrust::UserControlled)
        };
        let changes = matches!(self.action, Action::Rename | Action::Delete);
        let again = !matches!(self.action, Action::Create | Action::TakeOver);
        let mut tool = ToolSpec::builder(self.tool, self.title, self.description)
            .title_in("de", german_title(self.tool))
            .input_schema(json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}))
            .output_schema(output)
            .output_trust(trust)
            .annotations(ToolAnnotations::new(false, changes, again, false))
            .transactional_replay()
            .rest_counterpart(method, path);
        if deletes || self.action == Action::TakeOver {
            tool = tool.always_confirm();
        }
        tool.build().map_err(|e| ModuleError(e.to_string()))
    }
}

pub(crate) fn contribute(out: &mut Contributions) -> Result<(), ModuleError> {
    for offer in &OFFERS {
        out.add(offer.route()?);
        out.add(offer.tool()?);
    }
    Ok(())
}

/// The title on the German consent page; `consent_words` fails for a tool without one.
fn german_title(action: &str) -> &'static str {
    match action {
        "create_book" => "Adressbuch anlegen",
        "rename_book" => "Adressbuch umbenennen",
        "delete_book" => "Adressbuch löschen",
        "restore_book" => "Gelöschtes Adressbuch wiederherstellen",
        "take_over_book" => "Adressbuch übernehmen",
        _ => "",
    }
}
