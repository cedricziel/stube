//! The address books that a person can use.
use crate::{Books, details};
use axum::{Json, extract::State, routing::get};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, Problem, RouteSpec,
    collections::Collections,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{
            Content, Ref, Response as ApiResponse,
            path::{OperationBuilder, Parameter, ParameterIn},
            schema::{ObjectBuilder, Type},
        },
    },
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/books";

pub(crate) const COLLECTIONS: Collections = Collections::new("contacts", "book", "books");

/// An address book that the caller may use. [`Books::open`] checked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    id: Uuid,
    private: bool,
}

impl Place {
    pub(crate) const fn shared(id: Uuid) -> Self {
        Self { id, private: false }
    }

    pub(crate) const fn private(id: Uuid) -> Self {
        Self { id, private: true }
    }

    pub(crate) const fn is_private(self) -> bool {
        self.private
    }

    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    /// How `cards.book_id` names it.
    pub(crate) fn column(self) -> Option<Uuid> {
        self.private.then_some(self.id)
    }

    /// Its name, and who sees what is in it.
    pub(crate) const fn words(self) -> &'static str {
        if self.private {
            "Private, seen only by you"
        } else {
            "Household, seen by all but guests"
        }
    }

    /// Its global ID, which names it on every surface.
    pub(crate) fn global(self) -> String {
        format!("stube:contacts:book:{}", self.id)
    }
}

/// Who an address book is for.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum ContactBookKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
    /// Only the person whose book it is reads and changes it.
    Private,
}

/// An address book that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct ContactBook {
    /// The book's global ID, to name it in other requests.
    id: String,
    kind: ContactBookKind,
}

/// The address books that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct ContactBooks {
    items: Vec<ContactBook>,
}

impl Books {
    /// The household's book, which guests have no part in.
    ///
    /// # Errors
    /// Denies guests.
    pub fn shared(&self) -> Result<Place, Problem> {
        self.shared
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))
    }

    pub(crate) fn places(&self) -> impl Iterator<Item = Place> + use<> {
        self.shared.into_iter().chain(self.private)
    }

    /// The book with this global ID. An unknown one and somebody else's get the same answer.
    pub(crate) fn named(&self, book: &str) -> Result<Place, Problem> {
        self.places()
            .find(|place| place.global() == book)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// The books that a list is about: one, or with [`ALL`] every one of the caller.
    pub(crate) fn listed(&self, book: Option<&str>) -> Result<Vec<Place>, Problem> {
        if book == Some(ALL) {
            return Ok(self.places().collect());
        }
        self.asked(book).map(|place| vec![place])
    }

    /// The book that a request is about. One that names none means the shared book.
    pub(crate) fn asked(&self, book: Option<&str>) -> Result<Place, Problem> {
        book.map_or_else(|| self.shared(), |book| self.named(book))
    }
}

async fn books(ctx: &ModuleCtx, principal: &Principal) -> Result<ContactBooks, Problem> {
    let books = Books::open(ctx, principal, false).await?;
    let items = books
        .places()
        .map(|place| ContactBook {
            id: place.global(),
            kind: if place.private {
                ContactBookKind::Private
            } else {
                ContactBookKind::Shared
            },
        })
        .collect();
    books.commit().await?;
    Ok(ContactBooks { items })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
) -> Result<Json<ContactBooks>, Problem> {
    books(&ctx, &p).await.map(Json)
}

pub(crate) async fn call(ctx: &ModuleCtx, principal: &Principal) -> Result<Value, Problem> {
    Ok(json!(books(ctx, principal).await?))
}

fn schemas() -> Vec<details::Named> {
    vec![
        ("ContactBooks", ContactBooks::schema()),
        ("ContactBook", ContactBook::schema()),
        ("ContactBookKind", ContactBookKind::schema()),
    ]
}

/// Which book a request is about, in its query.
pub(crate) fn parameter() -> Parameter {
    Parameter::builder()
        .name("book")
        .parameter_in(ParameterIn::Query)
        .description(Some(HERE))
        .schema(Some(ObjectBuilder::new().schema_type(Type::String)))
        .build()
}

/// What a list names to read all books of the caller together.
pub(crate) const ALL: &str = "all";

const HERE: &str =
    "The global ID of the address book that the contact is in. Without it, the shared book";

/// The same for a tool.
pub(crate) fn argument() -> Value {
    json!({"type":"string","description":HERE})
}

pub(crate) fn route() -> RouteSpec {
    let mut shown = ApiResponse::new("The address books that the caller can read");
    shown.content.insert(
        "application/json".into(),
        Content::new(Some(Ref::from_schema_name("ContactBooks"))).into(),
    );
    let operation = OperationBuilder::new()
        .operation_id(Some("listContactBooks"))
        .tag("contacts")
        .response("200", shown);
    RouteSpec::new(1, Method::GET, PATH, get(list), operation.build())
        .with_components(details::components(schemas()))
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_books",
        "List address books",
        "List the address books that the person can read, with the ID that contacts_create_card needs. The shared book belongs to the household: every member except guests reads and changes its contacts. Nobody else sees the contacts of the private one.",
    )
    .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
    .output_schema(details::inline("ContactBooks", &schemas()))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
