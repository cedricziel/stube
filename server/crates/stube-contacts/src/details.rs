//! A whole contact: reading it over REST and MCP.
use crate::{Book, Card, api::missing};
use axum::{
    Json,
    extract::{Path, State},
    response::{IntoResponse, Response},
    routing::get,
};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ETag, ModuleCtx, Principal, Problem, RouteSpec,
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
    /// Names this revision when changing or deleting the contact.
    #[schema(value_type = String, format = "uuid")]
    revision: Uuid,
    contact: ContactFields,
}

pub(crate) type Named = (&'static str, RefOr<Schema>);

fn schemas() -> Vec<Named> {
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

async fn read(ctx: &ModuleCtx, p: &Principal, name: &str) -> Result<ContactCard, Problem> {
    let mut book = Book::open(ctx, p, false).await?;
    let (revision, source) = book.get(name).await?.ok_or_else(missing)?;
    book.commit().await?;
    let card = Card::parse(&source).ok_or_else(|| Problem::core(CoreProblem::Internal))?;
    Ok(ContactCard {
        href: name.to_owned(),
        revision,
        contact: card.fields(),
    })
}

/// The name that lists show, for a caller who may read it.
pub(crate) async fn name_of(ctx: &ModuleCtx, p: &Principal, href: &str) -> Option<String> {
    let mut book = Book::open(ctx, p, false).await.ok()?;
    let (_, source) = book.get(href).await.ok()??;
    let name = Card::parse(&source)?.summary().name;
    Some(name).filter(|name| name.contains(char::is_alphanumeric))
}

/// The answer to a change, in the same form.
pub(crate) fn shown(href: &str, revision: Uuid, card: &Card<'_>) -> Value {
    json!(ContactCard {
        href: href.to_owned(),
        revision,
        contact: card.fields(),
    })
}

async fn show(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    Path(name): Path<String>,
) -> Result<Response, Problem> {
    let card = read(&ctx, &p, &name).await?;
    let etag = ETag::new(card.revision.to_string());
    Ok((etag, Json(card)).into_response())
}

pub(super) async fn call(ctx: &ModuleCtx, p: &Principal, args: &Value) -> Result<Value, Problem> {
    let name = args["card"].as_str().unwrap_or_default();
    Ok(json!(read(ctx, p, name).await?))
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
        .tag("contacts")
        .parameter(name())
        .response("200", shown)
        .build()
}

pub(super) fn route() -> RouteSpec {
    let mut components = Components::new();
    for (name, schema) in schemas() {
        components.schemas.insert(name.into(), schema);
    }
    RouteSpec::new(1, Method::GET, PATH, get(show), operation()).with_components(components)
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "get_card",
        "Read a contact",
        "Read a whole contact: its name, phones, emails and addresses with labels, birthday, company, job title, notes, what else a phone saved, and whether there is a photo.",
    )
    .input_schema(json!({"type":"object","additionalProperties":false,"required":["card"],"properties":{
        "card":{"type":"string","description":"The contact's href from contacts_list_cards"}}}))
    .output_schema(card_schema())
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
