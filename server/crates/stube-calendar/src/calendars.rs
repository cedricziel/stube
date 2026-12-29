//! The calendars that a person can read.
use crate::Store;
use axum::{Json, extract::State, routing::get};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, ModuleCtx, Principal, Problem, RouteSpec,
    authz::ObjectRef,
    collections::Collections,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::PartialSchema as _,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars";

/// The calendars that everyone has. The view leaves out the ones that a person adds.
pub(crate) const COLLECTIONS: Collections =
    Collections::new("calendar", "calendar", "default_calendars");

/// A calendar that the caller may use. [`Store::open`] checked it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place {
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

    pub(crate) const fn id(self) -> Uuid {
        self.id
    }

    /// How `events.calendar_id` names it.
    pub(crate) fn column(self) -> Option<Uuid> {
        self.private.then_some(self.id)
    }

    /// Its name on every surface.
    pub(crate) const fn name(self) -> &'static str {
        if self.private { "Private" } else { "Household" }
    }

    /// Its name, and who sees what is in it.
    pub(crate) const fn words(self) -> &'static str {
        if self.private {
            "Private, seen only by you"
        } else {
            "Household, seen by all but guests"
        }
    }

    pub(crate) fn global(self) -> String {
        global(self.id)
    }
}

/// Who a calendar is for.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum CalendarKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
    /// Only the person whose calendar it is reads and changes it.
    Private,
}

/// A calendar that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarInfo {
    /// The calendar's global ID, to name it when creating an event.
    id: String,
    kind: CalendarKind,
}

/// The calendars that the caller can read.
#[derive(Debug, Serialize, ToSchema)]
struct CalendarCollections {
    items: Vec<CalendarInfo>,
}

pub(crate) fn global(id: Uuid) -> String {
    format!("stube:calendar:calendar:{id}")
}

impl Store {
    pub(crate) fn places(&self) -> impl Iterator<Item = Place> + use<> {
        self.shared.into_iter().chain(self.private)
    }

    /// The calendar with this global ID. An unknown one and somebody else's get the same
    /// answer.
    pub(crate) fn named(&self, calendar: &str) -> Result<Place, Problem> {
        self.places()
            .find(|place| place.global() == calendar)
            .ok_or_else(|| Problem::core(CoreProblem::NotFound))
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
        let calendar = ObjectRef::new("calendar/calendar", place.id());
        let held = ctx
            .authz()?
            .check_batch_as(&mut self.tx, account, permission, &[calendar])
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
    let store = Store::open(ctx, principal, false).await?;
    let items = store
        .places()
        .map(|place| CalendarInfo {
            id: place.global(),
            kind: if place.private {
                CalendarKind::Private
            } else {
                CalendarKind::Shared
            },
        })
        .collect();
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
        crate::api::components([
            ("CalendarCollections", CalendarCollections::schema()),
            ("CalendarInfo", CalendarInfo::schema()),
            ("CalendarKind", CalendarKind::schema()),
        ]),
    )
}

pub(super) fn tool() -> Result<ToolSpec, IncompleteTool> {
    ToolSpec::builder(
        "list_calendars",
        "List calendars",
        "List the calendars that the person can read, with the ID that calendar_create_event needs. The shared calendar belongs to the household: every member except guests reads and changes its events. Nobody else sees the events of the private one.",
    )
    .input_schema(json!({"type":"object","properties":{},"additionalProperties":false}))
    .output_schema(crate::api::inline(
        "CalendarCollections",
        &[
            ("CalendarCollections", CalendarCollections::schema()),
            ("CalendarInfo", CalendarInfo::schema()),
            ("CalendarKind", CalendarKind::schema()),
        ],
    ))
    .output_trust(OutputTrust::Trusted)
    .annotations(ToolAnnotations::new(true, false, true, false))
    .rest_counterpart("GET", PATH)
    .build()
}
