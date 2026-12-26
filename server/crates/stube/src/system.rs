//! What an instance admin should know about the server itself. So far: how the backups
//! went, as the backup service recorded them in the database. The server has no access
//! to the backups, so it cannot tell whether a set still exists.

use axum::Extension;
use axum::Json;
use axum::http::Method;
use axum::routing::get;
use serde::Serialize;
use stube_db::backups;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::{Components, Content, Ref};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    Contributions, CoreProblem, ModuleError, Principal, Problem, RouteMeta, RouteSpec,
};

use crate::household_jobs::InstanceApiHandle;

/// The state of the server, as `GET /api/v1/admin/system` returns it.
#[derive(Debug, Serialize, ToSchema)]
pub struct SystemStatus {
    /// How the backups went; `null` when none has run on this instance yet.
    pub backup: Option<BackupStatus>,
}

/// How the backups went.
#[derive(Debug, Serialize, ToSchema)]
pub struct BackupStatus {
    /// When the last attempt ended (RFC 3339).
    #[schema(format = DateTime)]
    pub last_attempt_at: String,
    /// When the last attempt that made a complete set ended (RFC 3339); `null` when none
    /// has yet. The set may have been removed since.
    #[schema(format = DateTime)]
    pub last_success_at: Option<String>,
    /// How the last attempt ended.
    pub last_outcome: BackupOutcome,
}

/// How a backup attempt ended.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BackupOutcome {
    /// A complete set was made.
    Ok,
    /// The destination had no room left.
    Full,
    /// Anything else went wrong; the backup service's log says what.
    Failed,
}

fn rfc3339(at: OffsetDateTime) -> Result<String, Problem> {
    at.format(&Rfc3339)
        .map_err(|error| Problem::internal(&error))
}

async fn read(
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
) -> Result<Json<SystemStatus>, Problem> {
    if principal.household_id().is_some() || !principal.is_instance_admin() {
        return Err(Problem::core(CoreProblem::Forbidden));
    }
    let mut tx = handle
        .db()?
        .instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))?;
    let status = backups::status(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let backup = status
        .map(|status| {
            Ok::<_, Problem>(BackupStatus {
                last_attempt_at: rfc3339(status.last_attempt_at)?,
                last_success_at: status.last_success_at.map(rfc3339).transpose()?,
                last_outcome: match status.last_outcome.as_str() {
                    "ok" => BackupOutcome::Ok,
                    "full" => BackupOutcome::Full,
                    _ => BackupOutcome::Failed,
                },
            })
        })
        .transpose()?;
    Ok(Json(SystemStatus { backup }))
}

fn route(handle: &InstanceApiHandle) -> RouteSpec {
    let mut response = Response::new("The state of the server");
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name("SystemStatus"))).into(),
    );
    let op = OperationBuilder::new()
        .operation_id(Some("getSystemStatus"))
        .tag("system")
        .response("200", response)
        .build();
    let mut components = Components::new();
    components
        .schemas
        .insert("SystemStatus".to_owned(), SystemStatus::schema());
    components
        .schemas
        .insert("BackupStatus".to_owned(), BackupStatus::schema());
    components
        .schemas
        .insert("BackupOutcome".to_owned(), BackupOutcome::schema());
    RouteSpec::new(
        1,
        Method::GET,
        "/system",
        get(read).layer(Extension(handle.clone())),
        op,
    )
    .with_meta(RouteMeta::rest(&Method::GET))
    .with_instance_admin()
    .with_components(components)
}

/// The core's contribution of the route.
pub fn contribute(
    handle: &InstanceApiHandle,
) -> impl Fn(&mut Contributions) -> Result<(), ModuleError> + Send + Sync + 'static {
    let handle = handle.clone();
    move |contributions| {
        contributions.add(route(&handle));
        Ok(())
    }
}
