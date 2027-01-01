//! A whole contact: reading it over REST and MCP.
use crate::{Books, Card, Place, api::missing, books, search};
use axum::{
    Json,
    extract::{FromRequestParts, Path, Query, State},
    response::{IntoResponse, Response},
    routing::get,
};
use http::{Method, request::Parts};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ETag, FieldError, ModuleCtx, Principal, Problem, RouteSpec,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Components, Content, Ref, RefOr, Required, Response as ApiResponse,
            path::{Operation, OperationBuilder, Parameter, ParameterIn},
            schema::{ObjectBuilder, Schema, Type},
        },
    },
};
use stube_vcard::{ContactAddress, ContactEntry, ContactExtra, ContactFields};
use utoipa::ToSchema;
use uuid::Uuid;

pub(crate) const PATH: &str = "/cards/{name}";

/// A whole contact in one revision.
#[derive(Debug, Serialize, ToSchema)]
struct ContactCard {
    /// Its name in the address book, as in the list.
    href: String,
    /// The global ID of the address book that it is in.
    book: String,
    /// Names this revision when changing or deleting the contact.
    #[schema(value_type = String, format = "uuid")]
    revision: Uuid,
    contact: ContactFields,
}

pub(crate) type Named = (&'static str, RefOr<Schema>);

/// These schemas under their names, for requests and answers to share.
pub(crate) fn components(schemas: Vec<Named>) -> Components {
    let mut components = Components::new();
    for (name, schema) in schemas {
        components.schemas.insert(name.into(), schema);
    }
    components
}

pub(crate) fn schemas() -> Vec<Named> {
    vec![
        ("ContactCard", ContactCard::schema()),
        ("ContactFields", ContactFields::schema()),
        ("ContactEntry", ContactEntry::schema()),
        ("ContactAddress", ContactAddress::schema()),
        ("ContactExtra", ContactExtra::schema()),
    ]
}

/// The schema of a whole contact for a tool.
pub(crate) fn card_schema() -> Value {
    inline("ContactCard", &schemas())
}

/// One of these schemas with the others in place, because a tool has no shared schemas.
pub(crate) fn inline(name: &str, schemas: &[Named]) -> Value {
    fn resolve(value: &mut Value, schemas: &[Named]) {
        let named = value["$ref"]
            .as_str()
            .and_then(|path| path.rsplit('/').next())
            .and_then(|name| schemas.iter().find(|(known, _)| *known == name));
        if let Some((_, schema)) = named {
            *value = json!(schema);
        }
        match value {
            Value::Object(members) => members.values_mut().for_each(|v| resolve(v, schemas)),
            Value::Array(items) => items.iter_mut().for_each(|v| resolve(v, schemas)),
            _ => {}
        }
    }
    let mut schema = json!({"$ref": name});
    resolve(&mut schema, schemas);
    schema
}

/// Which address book a request is about, in its query.
#[derive(Debug, Deserialize)]
pub(crate) struct In {
    pub(crate) book: Option<String>,
}

impl<S: Send + Sync> FromRequestParts<S> for In {
    type Rejection = Problem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Problem> {
        let query = Query::from_request_parts(parts, state).await;
        query
            .map(|Query(named)| named)
            .map_err(|e| Problem::validation([FieldError::new("/book", e.to_string())]))
    }
}

async fn read(
    ctx: &ModuleCtx,
    p: &Principal,
    book: Option<&str>,
    name: &str,
) -> Result<ContactCard, Problem> {
    let mut books = Books::open(ctx, p, false).await?;
    let asked = book.map(|book| books.named(book)).transpose()?;
    let (place, name) = if search::is_id(name) {
        let found = books.by_id(name).await?;
        found
            .filter(|(place, _)| asked.is_none_or(|asked| asked == *place))
            .ok_or_else(missing)?
    } else {
        (books.asked(book)?, name.to_owned())
    };
    let (revision, source) = books.get(place, &name).await?.ok_or_else(missing)?;
    books.commit().await?;
    let card = Card::parse(&source).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    Ok(ContactCard {
        href: name,
        book: place.global(),
        revision,
        contact: card.fields(),
    })
}

/// The contact's book, with who sees it, and the name that lists show. For a caller who may
/// read it.
pub(crate) async fn name_of(
    ctx: &ModuleCtx,
    p: &Principal,
    book: Option<&str>,
    href: &str,
) -> Option<(String, String)> {
    let mut books = Books::open(ctx, p, false).await.ok()?;
    let place = books.asked(book).ok()?;
    let (_, source) = books.get(place, href).await.ok()??;
    let name = Card::parse(&source)?.summary().name;
    let words = books.words(place).await.ok()?;
    books.commit().await.ok()?;
    Some((words, name)).filter(|(_, name)| name.contains(char::is_alphanumeric))
}

/// The answer to a change, in the same form.
pub(crate) fn shown(place: Place, href: &str, revision: Uuid, card: &Card<'_>) -> Value {
    json!(ContactCard {
        href: href.to_owned(),
        book: place.global(),
        revision,
        contact: card.fields(),
    })
}

async fn show(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(name): Path<String>,
    In { book }: In,
) -> Result<Response, Problem> {
    let card = read(&ctx, &p, book.as_deref(), &name).await?;
    let etag = ETag::new(card.revision.to_string());
    Ok((etag, Json(card)).into_response())
}

pub(super) async fn call(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Result<Value, Problem> {
    let name = args["card"].as_str().unwrap_or_default();
    Ok(json!(read(ctx, p, args["book"].as_str(), name).await?))
}

/// Which contact a path is about.
pub(crate) fn name() -> Parameter {
    Parameter::builder()
        .name("name")
        .parameter_in(ParameterIn::Path)
        .required(Required::True)
        .description(Some("The contact's href from the list"))
        .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
        .build()
}

fn operation() -> Operation {
    let mut shown = ApiResponse::new("The whole contact. The quoted ETag is its revision");
    shown.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("ContactCard"))).into(),
    );
    OperationBuilder::new()
        .operation_id(Some("getContact"))
        .description(Some("Reads a contact by its href in a book, or by its global ID from a search, which needs no book. The answer names the href and the book, which every change of the contact asks for"))
        .tag("contacts")
        .parameter(name())
        .parameter(books::parameter())
        .response("200", shown)
        .build()
}

pub(super) fn route() -> RouteSpec {
    RouteSpec::new(1, Method::GET, PATH, get(show), operation())
        .with_components(components(schemas()))
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "get_card",
        "Read a contact",
        "Read a whole contact: its name, phones, emails and addresses with labels, birthday, company, job title, notes, what else a phone saved, and whether there is a photo.",
    ).title_in("de", "Kontakt lesen")
    .input_schema(json!({"type":"object","additionalProperties":false,"required":["card"],"properties":{
        "card":{"type":"string","description":"The contact's href from contacts_list_cards, or its global ID from core_search, which needs no book"},
        "book":books::argument()}}))
    .output_schema(card_schema())
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
