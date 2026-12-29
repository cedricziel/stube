//! `GET /api/v1/admin/audit`: what server admins changed for the whole server
//! (manage-mounts design D6).
//!
//! `ParityExemption` for MCP: a token of an assistant never carries `instance:admin`, so
//! no assistant can read this. `ParityExemption` names a tool without a route, so it
//! cannot record this.

use axum::Json;
use axum::extract::{Extension, Query, State};
use axum::http::Method;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use serde_json::json;
use stube_db::instance_audit::{self, Entry};
use stube_sdk::openapi::PartialSchema as _;
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::{FieldError, ModuleCtx, Principal, Problem, RouteMeta, RouteSpec};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::household_jobs::{
    InstanceApiHandle, described, problem_response, query_parameter, require_instance_admin,
};

const LIST_OP: &str = "core.instance-audit.list";

/// Paging for `GET /api/v1/admin/audit`.
#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AuditQuery {
    /// Sealed cursor from the preceding page.
    pub cursor: Option<String>,
    /// Number of entries to return, from 1 to 100.
    pub limit: Option<u32>,
}

/// One change a server admin made.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub(crate) struct InstanceAuditItem {
    /// The entry's UUID.
    pub id: String,
    /// When it happened.
    pub occurred_at: String,
    /// The UUID of the account that did it, which may be deleted since.
    pub account_id: String,
    /// The module the change belongs to.
    pub module: String,
    /// What was done, such as `mount.households`.
    pub action: String,
    /// The module's ID of what it was done to.
    pub object_id: String,
    /// What the module says about the change; it depends on `action`.
    #[schema(value_type = Object)]
    pub details: serde_json::Value,
}

impl TryFrom<Entry> for InstanceAuditItem {
    type Error = Problem;

    fn try_from(entry: Entry) -> Result<Self, Problem> {
        Ok(Self {
            id: entry.id.to_string(),
            occurred_at: entry
                .occurred_at
                .format(&Rfc3339)
                .map_err(|error| Problem::internal(&error))?,
            account_id: entry.account_id.to_string(),
            module: entry.module_id,
            action: entry.action,
            object_id: entry.object_id,
            details: entry.details,
        })
    }
}

/// One page of the server's audit log, newest first.
#[derive(Debug, Serialize, stube_sdk::openapi::ToSchema)]
pub(crate) struct InstanceAuditPage {
    /// The entries.
    pub items: Vec<InstanceAuditItem>,
    /// A sealed cursor for the next page.
    pub next_cursor: Option<String>,
}

async fn list(
    ctx: &ModuleCtx,
    db: &stube_db::Db,
    principal: &Principal,
    query: &AuditQuery,
) -> Result<InstanceAuditPage, Problem> {
    require_instance_admin(principal)?;
    let fingerprint = stube_sdk::query_fingerprint(query)?;
    let before = query
        .cursor
        .as_deref()
        .map(|cursor| {
            ctx.cursors()
                .open(principal, LIST_OP, fingerprint, cursor)?
                .as_str()
                .and_then(|id| Uuid::parse_str(id).ok())
                .ok_or_else(|| {
                    Problem::validation([FieldError::new(
                        "/cursor",
                        "the cursor is not valid for this request",
                    )])
                })
        })
        .transpose()?;
    let limit = query.limit.unwrap_or(50);
    if !(1..=100).contains(&limit) {
        return Err(Problem::validation([FieldError::new(
            "/limit",
            "must be between 1 and 100",
        )]));
    }
    let mut entries = instance_audit::list(db, before, i64::from(limit) + 1)
        .await
        .map_err(|error| Problem::internal(&error))?;
    let more = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    let next_cursor = entries
        .last()
        .filter(|_| more)
        .map(|last| {
            ctx.cursors()
                .seal(principal, LIST_OP, fingerprint, &json!(last.id))
        })
        .transpose()?;
    let items = entries
        .into_iter()
        .map(InstanceAuditItem::try_from)
        .collect::<Result<_, _>>()?;
    Ok(InstanceAuditPage { items, next_cursor })
}

async fn list_route(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
    Query(query): Query<AuditQuery>,
) -> Result<Json<InstanceAuditPage>, Problem> {
    Ok(Json(list(&ctx, handle.db()?, &principal, &query).await?))
}

/// The route, reading through `handle`.
pub(crate) fn route(handle: &InstanceApiHandle) -> RouteSpec {
    let mut components = Components::new();
    components
        .schemas
        .insert("InstanceAuditItem".to_owned(), InstanceAuditItem::schema());
    components
        .schemas
        .insert("InstanceAuditPage".to_owned(), InstanceAuditPage::schema());
    let operation = OperationBuilder::new()
        .operation_id(Some("coreAdminListAudit"))
        .tag("admin")
        .parameter(query_parameter("cursor"))
        .parameter(query_parameter("limit"))
        .response(
            "200",
            described(
                "What server admins changed, newest first",
                "InstanceAuditPage",
            ),
        )
        .response("400", problem_response("Invalid query parameters"))
        .response("403", problem_response("Not a server admin"))
        .build();
    RouteSpec::new(
        1,
        Method::GET,
        "/audit",
        get(list_route).layer(Extension(handle.clone())),
        operation,
    )
    .with_meta(RouteMeta::rest(&Method::GET))
    .with_instance_admin()
    .with_components(components)
}
