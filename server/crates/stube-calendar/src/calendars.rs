//! The calendars of a household. A calendar decides who reads and changes its events; an
//! event has no access rule of its own.
use crate::{Store, database_error};
use axum::{Json, extract::State, routing::get};
use http::Method;
use serde::Serialize;
use serde_json::{Value, json};
use stube_sdk::{
    CoreProblem, GlobalId, ModuleCtx, Principal, Problem, RouteSpec,
    authz::{AuthzTypeDef, ObjectRef, SubjectRef, SubjectType, TupleKey, TupleWrite},
    db::sqlx,
    http::HouseholdPrincipal,
    mcp::{IncompleteTool, OutputTrust, ToolAnnotations, ToolSpec},
    openapi::PartialSchema as _,
};
use utoipa::ToSchema;
use uuid::Uuid;

const PATH: &str = "/calendars";
const TYPE: &str = "calendar/calendar";

/// Nobody can share a calendar, and managing the household gives no access to one.
pub(super) fn authz_type() -> AuthzTypeDef {
    AuthzTypeDef::new("calendar")
        .relation("owner", [SubjectType::ACCOUNT])
        .relation("member", [SubjectType::HOUSEHOLD_EDIT])
        .permission("view", ["owner", "member"])
        .permission("edit", ["owner", "member"])
        .visibility("view")
}

/// Who a calendar is for.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
enum CalendarKind {
    /// Every member of the household except guests reads and changes it.
    Shared,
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
    /// The household's shared calendar. The first request makes it.
    pub(crate) async fn shared_calendar(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
    ) -> Result<Uuid, Problem> {
        let household = self.tx.household().uuid();
        let find = "SELECT id FROM calendars WHERE household_id=$1 AND account_id IS NULL";
        let found = sqlx::query_scalar(find)
            .bind(household)
            .fetch_optional(self.tx.conn())
            .await
            .map_err(database_error)?;
        if let Some(id) = found {
            return Ok(id);
        }
        let made: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO calendars(household_id,id) VALUES ($1,$2)
             ON CONFLICT DO NOTHING RETURNING id",
        )
        .bind(household)
        .bind(Uuid::now_v7())
        .fetch_optional(self.tx.conn())
        .await
        .map_err(database_error)?;
        let Some(id) = made else {
            // Another first request was faster.
            return sqlx::query_scalar(find)
                .bind(household)
                .fetch_one(self.tx.conn())
                .await
                .map_err(database_error);
        };
        let members = SubjectRef::new("core/household", household).with_relation("edit");
        let tuple = TupleKey::new(ObjectRef::new(TYPE, id), "member", members);
        let add = [TupleWrite::permanent(tuple)];
        ctx.authz()?
            .write(&mut self.tx, principal, &add, &[])
            .await?;
        Ok(id)
    }

    /// The calendar with this global ID, once the caller holds the permission on it. An
    /// unknown one and somebody else's get the same answer.
    pub(crate) async fn calendar(
        &mut self,
        ctx: &ModuleCtx,
        principal: &Principal,
        permission: &str,
        calendar: &str,
    ) -> Result<Uuid, Problem> {
        let missing = || Problem::core(CoreProblem::NotFound);
        let id = calendar
            .parse::<GlobalId>()
            .ok()
            .filter(|id| id.module() == "calendar" && id.type_name() == "calendar")
            .ok_or_else(missing)?
            .uuid();
        let object = ObjectRef::new(TYPE, id);
        ctx.authz()?
            .access(&mut self.tx, principal, permission, &object)
            .await?
            .require()?;
        // Until members have a calendar of their own, every event is in the shared one.
        if id != self.shared_calendar(ctx, principal).await? {
            return Err(missing());
        }
        Ok(id)
    }
}

async fn collections(
    ctx: &ModuleCtx,
    principal: &Principal,
) -> Result<CalendarCollections, Problem> {
    let mut store = Store::open(ctx, principal, false).await?;
    let id = store.shared_calendar(ctx, principal).await?;
    store.commit().await?;
    Ok(CalendarCollections {
        items: vec![CalendarInfo {
            id: global(id),
            kind: CalendarKind::Shared,
        }],
    })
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
        "List the calendars that the person can read, with the ID that calendar_create_event needs. The shared calendar belongs to the household: every member except guests reads and changes its events.",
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
