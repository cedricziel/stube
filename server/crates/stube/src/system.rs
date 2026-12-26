//! How the backups went, as the backup service recorded them in the database. The server
//! has no access to the backups, so it cannot tell whether a set still exists.
//!
//! The route is not an `/api/v1/admin/` one: those need an admin sign-in, and an instance
//! admin should see this without being asked for one.

use axum::Extension;
use axum::Json;
use axum::http::Method;
use axum::routing::get;
use serde::Serialize;
use stube_db::{Db, backups};
use stube_identity::accounts::Accounts;
use stube_identity::oauth::clients::WEB_CLIENT_ID;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::openapi::openapi::response::Response;
use stube_sdk::openapi::openapi::{Components, Content, Ref};
use stube_sdk::openapi::{PartialSchema as _, ToSchema};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::{
    Contributions, CoreProblem, ModuleError, Principal, PrincipalKind, Problem, RouteMeta,
    RouteSpec,
};

use crate::household_jobs::InstanceApiHandle;

/// What `GET /api/v1/system/backup` returns.
#[derive(Debug, Serialize, ToSchema)]
pub struct BackupReport {
    /// How the backups went; `null` while no attempt is recorded.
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

/// Admits an instance admin in the web app. The account answers, as it is now: a web
/// session belongs to a household and its token never carries `instance:admin`.
async fn require_web_instance_admin(db: &Db, principal: &Principal) -> Result<(), Problem> {
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    let web = principal.kind() == PrincipalKind::User
        && principal
            .client_id()
            .is_some_and(|client| client.as_str() == WEB_CLIENT_ID);
    let account = principal
        .account_id()
        .filter(|_| web)
        .ok_or_else(forbidden)?;
    let account = Accounts::new(db.clone())
        .get(account)
        .await
        .map_err(|error| Problem::internal(&error))?;
    if account.is_some_and(|account| account.instance_admin) {
        Ok(())
    } else {
        Err(forbidden())
    }
}

async fn read(
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
) -> Result<Json<BackupReport>, Problem> {
    let db = handle.db()?;
    require_web_instance_admin(db, &principal).await?;
    let mut tx = db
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
    Ok(Json(BackupReport { backup }))
}

fn route(handle: &InstanceApiHandle) -> RouteSpec {
    let mut response = Response::new("How the backups went");
    response.content.insert(
        "application/json".to_owned(),
        Content::new(Some(Ref::from_schema_name("BackupReport"))).into(),
    );
    let op = OperationBuilder::new()
        .operation_id(Some("getBackupStatus"))
        .tag("system")
        .response("200", response)
        .build();
    let mut components = Components::new();
    components
        .schemas
        .insert("BackupReport".to_owned(), BackupReport::schema());
    components
        .schemas
        .insert("BackupStatus".to_owned(), BackupStatus::schema());
    components
        .schemas
        .insert("BackupOutcome".to_owned(), BackupOutcome::schema());
    RouteSpec::new(
        1,
        Method::GET,
        "/system/backup",
        get(read).layer(Extension(handle.clone())),
        op,
    )
    .with_meta(RouteMeta::rest(&Method::GET))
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
