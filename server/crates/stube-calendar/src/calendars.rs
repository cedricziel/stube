//! The calendars that a person can read.
use crate::{Store, added::Added, database_error};
use axum::{Json, extract::State, routing::get};
use http::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, Problem, RouteSpec,
    authz::ObjectRef,
    collections::Collections,
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::{
        PartialSchema as _,
        openapi::{RefOr, schema::Schema},
    },
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars";

/// The shared calendar and one private one for each member. The view leaves out the others.
pub(crate) const COLLECTIONS: Collections =
    Collections::new("calendar", "calendar", "default_calendars");
/// The calendars that people add.
pub(crate) const ADDED: Added = Added {
    module: "calendar",
    name: "added",
    table: "calendars",
};

/// A calendar that the caller may use. [`Store::open`] checked it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
    id: Uuid,
    kind: CalendarKind,
}

impl Place {
    pub(crate) const fn new(id: Uuid, kind: CalendarKind) -> Self {
        Self { id, kind }
    }

    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    pub(crate) const fn kind(self) -> CalendarKind {
        self.kind
    }

    /// How `events.calendar_id` names it. An event of the shared calendar names none, so a
    /// query that forgets the other calendars finds too little and never too much.
    pub(crate) fn column(self) -> Option<Uuid> {
        (self.kind != CalendarKind::Shared).then_some(self.id)
    }

    fn object(self) -> ObjectRef {
        match self.kind {
            CalendarKind::Added => ADDED.object(self.id),
            _ => ObjectRef::new("calendar/calendar", self.id),
        }
    }

    pub(crate) fn global(self) -> String {
        let kind = match self.kind {
            CalendarKind::Added => ADDED.name,
            _ => "calendar",
        };
        format!("stube:calendar:{kind}:{}", self.id)
    }
}

/// Who a calendar is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
    /// Only the person whose calendar it is reads and changes it.
    Private,
    /// A person added it, and nobody else sees it.
    Added,
}

/// The colour of a calendar, by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum CalendarColour {
    Teal,
    Blue,
    Purple,
    Pink,
    Red,
    Orange,
    Green,
    Grey,
}

impl CalendarColour {
    pub(crate) const ALL: [Self; 8] = [
        Self::Teal,
        Self::Blue,
        Self::Purple,
        Self::Pink,
        Self::Red,
        Self::Orange,
        Self::Green,
        Self::Grey,
    ];

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Teal => "teal",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Pink => "pink",
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Green => "green",
            Self::Grey => "grey",
        }
    }

    /// The colour with this name. Grey for one that this version does not know.
    pub(crate) fn named(name: &str) -> Self {
        let mut all = Self::ALL.into_iter();
        all.find(|colour| colour.name() == name)
            .unwrap_or(Self::Grey)
    }
}

/// A calendar that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
pub(crate) struct CalendarInfo {
    /// The calendar's global ID, to name it when creating an event.
    pub(crate) id: String,
    kind: CalendarKind,
    name: String,
    colour: CalendarColour,
    /// How many events are in it. A series counts once.
    events: i64,
}

/// The calendars that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarCollections {
    items: Vec<CalendarInfo>,
}

/// A name as a question may show it. The host cuts a long question, and what comes after the
/// name counts more than its end.
pub(crate) fn short(name: &str) -> String {
    const MAX: usize = 30;
    let mut text: String = name.chars().take(MAX).collect();
    if text.len() < name.len() {
        text.push('…');
    }
    text
}

impl Store {
    pub(crate) fn places(&self) -> impl Iterator<Item = Place> {
        let added = self.added.iter();
        self.shared
            .into_iter()
            .chain(self.private)
            .chain(added.map(|row| Place::new(row.id, CalendarKind::Added)))
    }

    /// The calendar with this global ID. An unknown one and somebody else's get the same
    /// answer.
    pub(crate) fn named(&self, calendar: &str) -> Result<Place, Problem> {
        self.found(|place| place.global() == calendar)
    }

    /// The calendar with this ID in a path.
    pub(crate) fn numbered(&self, id: Uuid) -> Result<Place, Problem> {
        self.found(|place| place.id == id)
    }

    /// The calendar that a row of `events` names.
    pub(crate) fn place(&self, calendar: Option<Uuid>) -> Result<Place, Problem> {
        self.found(|place| place.column() == calendar)
    }

    fn found(&self, is: impl Fn(&Place) -> bool) -> Result<Place, Problem> {
        self.places()
            .find(is)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// The calendars as a query over `events` names them: the IDs, and whether the shared one
    /// is among them.
    pub(crate) fn columns(&self) -> (Vec<Uuid>, bool) {
        let ids = self.places().filter_map(Place::column).collect();
        (ids, self.shared.is_some())
    }

    fn look(&self, place: Place) -> (&str, CalendarColour) {
        match place.kind {
            CalendarKind::Shared => ("Household", CalendarColour::Blue),
            CalendarKind::Private => ("Private", CalendarColour::Teal),
            CalendarKind::Added => {
                let row = self.added.iter().find(|row| row.id == place.id);
                row.map_or(("", CalendarColour::Grey), |row| {
                    (row.name.as_str(), CalendarColour::named(&row.colour))
                })
            }
        }
    }

    /// Its name on every surface.
    pub(crate) fn name(&self, place: Place) -> &str {
        self.look(place).0
    }

    /// The first colour that none of the caller's calendars has.
    pub(crate) fn free_colour(&self) -> CalendarColour {
        let mut all = CalendarColour::ALL.into_iter();
        all.find(|colour| self.places().all(|place| self.look(place).1 != *colour))
            .unwrap_or(CalendarColour::Teal)
    }

    /// Its name, and who sees what is in it. A name that somebody chose comes last, so that it
    /// cannot say something else about who sees it.
    pub(crate) fn words(&self, place: Place) -> String {
        match place.kind {
            CalendarKind::Shared => "Household, seen by all but guests".to_owned(),
            CalendarKind::Private => "Private, seen only by you".to_owned(),
            CalendarKind::Added => {
                format!(
                    "Added calendar, seen only by you, not on phones yet ({})",
                    short(self.name(place))
                )
            }
        }
    }

    /// The calendars as the list shows them.
    pub(crate) async fn described(
        &mut self,
        places: &[Place],
    ) -> Result<Vec<CalendarInfo>, Problem> {
        let (ids, shared) = self.columns();
        let counts: Vec<(Option<Uuid>, i64)> = sqlx::query_as(
            "SELECT calendar_id,count(*) FROM events
             WHERE household_id=$1 AND (calendar_id = ANY($2) OR ($3 AND calendar_id IS NULL))
             GROUP BY calendar_id",
        )
        .bind(self.tx.household().uuid())
        .bind(ids)
        .bind(shared)
        .fetch_all(self.tx.conn())
        .await
        .map_err(database_error)?;
        let described = places.iter().map(|&place| {
            let (name, colour) = self.look(place);
            let count = counts.iter().find(|(id, _)| *id == place.column());
            CalendarInfo {
                id: place.global(),
                kind: place.kind,
                name: name.to_owned(),
                colour,
                events: count.map_or(0, |(_, count)| *count),
            }
        });
        Ok(described.collect())
    }

    /// Asks again what the caller may do with a calendar now. The role in a principal is from
    /// the start of the request, which can be minutes ago when a file travels. The answer to
    /// someone who has lost the calendar is the one for an unknown calendar.
    pub(crate) async fn still(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
        place: Place,
        permission: &str,
    ) -> Result<(), Problem> {
        let account = principal
            .account_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
        let held = ctx
            .authz()?
            .check_batch_as(&mut self.tx, account, permission, &[place.object()])
            .await?;
        if held == [true] {
            return Ok(());
        }
        Err(Problem::core(CoreProblem::NotFound))
    }
}

async fn collections(
    ctx: &ModuleCtx,
    principal: &Principal,
) -> Result<CalendarCollections, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    let places: Vec<_> = store.places().collect();
    let items = store.described(&places).await?;
    store.commit().await?;
    Ok(CalendarCollections { items })
}

async fn list(
    State(ctx): State<ModuleCtx>,
    p: HouseholdPrincipal,
) -> Result<Json<CalendarCollections>, Problem> {
    collections(&ctx, &p).await.map(Json)
}

pub(super) async fn call(ctx: &ModuleCtx, principal: &Principal) -> Result<Value, Problem> {
    Ok(json!(collections(ctx, principal).await?))
}

pub(super) fn route() -> RouteSpec {
    let operation = crate::api::operation(
        "listCalendars",
        "CalendarCollections",
        "The calendars that the caller can read",
        false,
    );
    RouteSpec::new(1, Method::GET, PATH, get(list), operation.build()).with_components(
        crate::api::components(
            [("CalendarCollections", CalendarCollections::schema())]
                .into_iter()
                .chain(schemas()),
        ),
    )
}

/// What a calendar in an answer needs, by name.
pub(crate) fn schemas() -> [(&'static str, RefOr<Schema>); 3] {
    [
        ("CalendarInfo", CalendarInfo::schema()),
        ("CalendarKind", CalendarKind::schema()),
        ("CalendarColour", CalendarColour::schema()),
    ]
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    let mut schemas = schemas().to_vec();
    schemas.push(("CalendarCollections", CalendarCollections::schema()));
    ToolSpec::builder(
        "list_calendars",
        "List calendars",
        "List the calendars that the person can read, with the ID that calendar_create_event needs. The shared calendar belongs to the household: every member except guests reads and changes its events. Nobody else sees the events of the private one, or of a calendar that the person added.",
    )
    .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
    .output_schema(crate::api::inline(
        "CalendarCollections",
        &schemas,
    ))
    // People choose the names.
    .output_trust(OutputTrust::UserControlled)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
