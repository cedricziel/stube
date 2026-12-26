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
use stube_sdk::time::format_description::well_known::Rfc3339;
use stube_sdk::time::{Duration, OffsetDateTime};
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
    /// Why to tell the admin unasked; `null` while there is nothing to tell.
    pub alert: Option<BackupAlert>,
}

/// Why an instance admin should hear about the backups without looking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BackupAlert {
    /// The destination had no room left.
    Full,
    /// Attempts fail, and no backup was made for over two days.
    Failing,
    /// No backup was made for over eight days, and nothing says why.
    Stopped,
}

/// How long after the last good backup a failed attempt is worth telling: one failure
/// that the next retry fixes should alarm nobody.
const FAILING_AFTER: Duration = Duration::hours(48);
/// How long without a good backup means they stopped, with a daily or weekly schedule.
const STOPPED_AFTER: Duration = Duration::days(8);

/// What to tell at `now` about a recorded attempt.
fn alert(
    outcome: BackupOutcome,
    last_success: Option<OffsetDateTime>,
    now: OffsetDateTime,
) -> Option<BackupAlert> {
    let age = last_success.map(|at| now - at);
    match outcome {
        BackupOutcome::Full => Some(BackupAlert::Full),
        BackupOutcome::Failed if age.is_none_or(|age| age > FAILING_AFTER) => {
            Some(BackupAlert::Failing)
        }
        _ => age
            .is_some_and(|age| age > STOPPED_AFTER)
            .then_some(BackupAlert::Stopped),
    }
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
#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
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
    let mut report = BackupReport {
        backup: None,
        alert: None,
    };
    if let Some(status) = status {
        let outcome = match status.last_outcome.as_str() {
            "ok" => BackupOutcome::Ok,
            "full" => BackupOutcome::Full,
            _ => BackupOutcome::Failed,
        };
        report.alert = alert(outcome, status.last_success_at, OffsetDateTime::now_utc());
        report.backup = Some(BackupStatus {
            last_attempt_at: rfc3339(status.last_attempt_at)?,
            last_success_at: status.last_success_at.map(rfc3339).transpose()?,
            last_outcome: outcome,
        });
    }
    Ok(Json(report))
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
    components
        .schemas
        .insert("BackupAlert".to_owned(), BackupAlert::schema());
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

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: OffsetDateTime = stube_sdk::time::macros::datetime!(2026-06-15 12:00 UTC);

    fn at(outcome: BackupOutcome, age: Duration) -> Option<BackupAlert> {
        alert(outcome, Some(NOW - age), NOW)
    }

    #[test]
    fn a_full_destination_is_told_at_once() {
        assert_eq!(
            at(BackupOutcome::Full, Duration::ZERO),
            Some(BackupAlert::Full)
        );
        assert_eq!(
            alert(BackupOutcome::Full, None, NOW),
            Some(BackupAlert::Full)
        );
    }

    #[test]
    fn a_failure_is_told_after_48_hours_without_a_good_backup() {
        let edge = Duration::hours(48);
        assert_eq!(at(BackupOutcome::Failed, edge), None);
        assert_eq!(
            at(BackupOutcome::Failed, edge + Duration::SECOND),
            Some(BackupAlert::Failing)
        );
        assert_eq!(
            alert(BackupOutcome::Failed, None, NOW),
            Some(BackupAlert::Failing)
        );
    }

    #[test]
    fn eight_days_without_a_good_backup_means_they_stopped() {
        let edge = Duration::days(8);
        assert_eq!(at(BackupOutcome::Ok, edge), None);
        assert_eq!(
            at(BackupOutcome::Ok, edge + Duration::SECOND),
            Some(BackupAlert::Stopped)
        );
        assert_eq!(at(BackupOutcome::Ok, Duration::hours(49)), None);
    }
}
