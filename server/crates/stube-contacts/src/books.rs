//! The address books that a person can use.
use crate::{Books, api::write::field, details, storage::database_error};
use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    routing::get,
};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, Problem, RouteSpec,
    authz::{AuthzTypeDef, ObjectRef},
    collections::{
        Collections,
        added::{Added, Row},
    },
    db::sqlx,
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
    time::format_description::well_known::Rfc3339,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/books";

/// The shared book and one private one for each member. The view leaves out the others.
pub(crate) const COLLECTIONS: Collections = Collections::new("contacts", "book", "default_books");
/// The books that people add. Only the person who adds one uses it.
pub(crate) const ADDED: Added = Added::new("contacts", "added", "books");

/// Without roles nobody can share one: every check here takes who finds a book for someone who
/// can change it.
pub(crate) fn added_type() -> AuthzTypeDef {
    let mut added = ADDED.authz_type();
    added.share_roles.clear();
    added
}

/// An address book that the caller may use. [`Books::open`] checked it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    id: Uuid,
    kind: ContactBookKind,
}

impl Place {
    pub(crate) const fn new(id: Uuid, kind: ContactBookKind) -> Self {
        Self { id, kind }
    }

    pub(crate) const fn kind(self) -> ContactBookKind {
        self.kind
    }

    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    /// How `cards.book_id` names it. A card of the shared book names none, so a query that
    /// forgets the other books finds too little and never too much.
    pub(crate) fn column(self) -> Option<Uuid> {
        (self.kind != ContactBookKind::Shared).then_some(self.id)
    }

    pub(crate) fn object(self) -> ObjectRef {
        ObjectRef::new(self.kind.object_type(), self.id)
    }

    /// Its global ID, which names it on every surface.
    pub(crate) fn global(self) -> String {
        format!("stube:contacts:{}:{}", self.kind.type_name(), self.id)
    }
}

/// Who an address book is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ContactBookKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
    /// Only the person whose book it is reads and changes it.
    Private,
    /// The caller added it. Only they read and change it.
    Added,
}

impl ContactBookKind {
    /// What a row of `books` says about it. One without an owner can be an added one too.
    pub(crate) const fn of(added: bool, owned: bool) -> Self {
        match (added, owned) {
            (true, _) => Self::Added,
            (false, true) => Self::Private,
            (false, false) => Self::Shared,
        }
    }

    pub(crate) const fn type_name(self) -> &'static str {
        match self {
            Self::Added => ADDED.name(),
            Self::Shared | Self::Private => "book",
        }
    }

    pub(crate) const fn object_type(self) -> &'static str {
        match self {
            Self::Added => "contacts/added",
            Self::Shared | Self::Private => "contacts/book",
        }
    }
}

/// An address book that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct ContactBook {
    /// The book's global ID, to name it in other requests.
    id: String,
    kind: ContactBookKind,
    name: String,
    /// How many contacts are in it.
    pub(crate) contacts: i64,
    /// Only for a deleted book: until when it can be restored (RFC 3339).
    #[serde(skip_serializing_if = "Option::is_none")]
    restorable_until: Option<String>,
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

    pub(crate) fn places(&self) -> impl Iterator<Item = Place> {
        let added = self.added.iter();
        self.shared
            .into_iter()
            .chain(self.private)
            .chain(added.map(|row| Place::new(row.id, ContactBookKind::Added)))
    }

    /// Its name on every surface.
    pub(crate) fn name(&self, place: Place) -> &str {
        match place.kind {
            ContactBookKind::Shared => "Household",
            ContactBookKind::Private => "Private",
            ContactBookKind::Added => self.row(place).map_or("", |row| &row.name),
        }
    }

    fn row(&self, place: Place) -> Option<&Row> {
        self.added.iter().find(|row| row.id == place.id)
    }

    /// Leaves only the books that the caller deleted and can restore.
    pub(crate) async fn only_deleted(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
    ) -> Result<(), Problem> {
        self.added = ADDED.deleted(ctx, &mut self.tx, principal).await?;
        (self.shared, self.private) = (None, None);
        Ok(())
    }

    /// The books as the list shows them. A card that describes a group is no contact.
    pub(crate) async fn described(
        &mut self,
        places: &[Place],
    ) -> Result<Vec<ContactBook>, Problem> {
        let own: Vec<_> = places.iter().filter_map(|place| place.column()).collect();
        let counts: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
            "SELECT book_id,count(*) FROM cards
             WHERE household_id=$1 AND (book_id=ANY($2) OR ($3 AND book_id IS NULL))
               AND NOT coalesce((summary->>'is_group')::boolean,false)
             GROUP BY book_id",
        )
        .bind(self.tx.household().uuid())
        .bind(&own)
        .bind(own.len() < places.len())
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let describe = |place: &Place| {
            let count = counts.iter().find(|(book, _)| *book == place.column());
            let until = self.row(*place).and_then(Row::kept_until);
            let until = until.map(|until| until.format(&Rfc3339)).transpose();
            Ok(ContactBook {
                id: place.global(),
                kind: place.kind,
                name: self.name(*place).to_owned(),
                contacts: count.map_or(0, |(_, count)| *count),
                restorable_until: until.map_err(|e| Problem::internal(&e))?,
            })
        };
        places.iter().map(describe).collect()
    }

    /// Who sees what is in it, and its name. A name that somebody chose comes last and short, so
    /// that a question cannot say something else about that.
    pub(crate) fn words(&self, place: Place) -> String {
        match place.kind {
            ContactBookKind::Shared => "Household, seen by all but guests".to_owned(),
            ContactBookKind::Private => "Private, seen only by you".to_owned(),
            ContactBookKind::Added => {
                format!("Added book, seen only by you ({})", short(self.name(place)))
            }
        }
    }

    /// The book with this global ID. An unknown one and somebody else's get the same answer.
    pub(crate) fn named(&self, book: &str) -> Result<Place, Problem> {
        self.places()
            .find(|place| place.global() == book)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// The book with this ID in a path.
    pub(crate) fn numbered(&self, id: &str) -> Result<Place, Problem> {
        self.places()
            .find(|place| place.id.to_string() == id)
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

/// A name as a question may show it.
pub(crate) fn short(name: &str) -> String {
    const MAX: usize = 40;
    let mut text: String = name.chars().take(MAX).collect();
    if text.len() < name.len() {
        text.push('…');
    }
    text
}

const DELETED: &str = "True for only the address books that the caller deleted in the last 30 days";

/// Which books to list.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    #[serde(default)]
    deleted: bool,
}

async fn books(
    ctx: &ModuleCtx,
    principal: &Principal,
    which: Result<Which, String>,
) -> Result<ContactBooks, Problem> {
    let mut books = Books::open(ctx, principal, false).await?;
    // Access comes before the question.
    if which.map_err(|error| field("", error))?.deleted {
        books.only_deleted(ctx, principal).await?;
    }
    let places: Vec<_> = books.places().collect();
    let items = books.described(&places).await?;
    books.commit().await?;
    Ok(ContactBooks { items })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
    which: Result<Query<Which>, QueryRejection>,
) -> Result<Json<ContactBooks>, Problem> {
    let which = which.map(|Query(which)| which);
    let which = which.map_err(|error| error.to_string());
    books(&ctx, &p, which).await.map(Json)
}

pub(crate) async fn call(
    ctx: &ModuleCtx,
    principal: &Principal,
    args: Value,
) -> Result<Value, Problem> {
    let which = serde_json::from_value(args).map_err(|error| error.to_string());
    Ok(json!(books(ctx, principal, which).await?))
}

pub(crate) fn schemas() -> Vec<details::Named> {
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
        .parameter(
            Parameter::builder()
                .name("deleted")
                .parameter_in(ParameterIn::Query)
                .description(Some(DELETED))
                .schema(Some(ObjectBuilder::new().schema_type(Type::Boolean))),
        )
        .response("200", shown);
    RouteSpec::new(1, Method::GET, PATH, get(list), operation.build())
        .with_components(details::components(schemas()))
}

pub(crate) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_books",
        "List address books",
        "List the address books that the person can read, with the ID that contacts_create_card needs. The shared book belongs to the household: every member except guests reads and changes its contacts. Nobody else sees the contacts of the private one and of those that the person added. With deleted it lists what contacts_restore_book can bring back.",
    )
    .input_schema(json!({"type":"object","properties":{"deleted":{"type":"boolean","description":DELETED}},"additionalProperties":false}))
    .output_schema(details::inline("ContactBooks", &schemas()))
    // People choose the names.
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
