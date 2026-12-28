//! How the backups went, as the backup service recorded them in the database. The server
//! has no access to the backups, so it cannot tell whether a set still exists.
//!
//! The route is not an `/api/v1/admin/` one: those need an admin sign-in, and an instance
//! admin should see this without being asked for one.

use axum::Extension;
use axum::Json;
use axum::http::Method;
use axum::routing::get;
use serde::{Deserialize, Serialize};
use stube_db::backups;
use stube_identity::oauth::clients::{
    APP_CLIENT_ID, APP_GENERAL_CLAIMED_REDIRECT, APP_GENERAL_SCHEME_REDIRECT, WEB_CLIENT_ID,
};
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
    /// What became of the last update that changed the schema, as `stube upgrade` left it;
    /// `null` when none is recorded (a new instance, or an install that has no such step).
    pub last_update: Option<LastUpdate>,
}

/// What became of the last update that changed the schema.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct LastUpdate {
    /// When the update step ran (RFC 3339).
    #[schema(format = DateTime)]
    pub at: String,
    /// Whether a copy of the database was made first.
    pub outcome: UpdateOutcome,
    /// Why no copy was made when a destination was set; `null` otherwise.
    pub reason: Option<String>,
}

/// Whether the update had a copy made first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum UpdateOutcome {
    /// A database-only copy was made and checked before the update.
    Copied,
    /// No backup destination is configured, so the update went on without a copy.
    NoDestination,
    /// A destination is configured but could not take the copy, and the update went on
    /// because the administrator allowed it.
    WithoutCopy,
    /// The update reached the server without `stube upgrade` having run for it (old Compose
    /// files with a new image, a single container), so no copy was made. The server says so.
    NoStep,
}

/// The record `stube upgrade` left, or `None` when there is none or it cannot be read.
async fn last_update(handle: &InstanceApiHandle) -> Option<LastUpdate> {
    let bytes = tokio::fs::read(handle.update_record()?).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Why an instance admin should hear about the backups without looking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum BackupAlert {
    /// The destination had no room left.
    Full,
    /// Attempts fail, and no backup was made for over two days.
    Failing,
    /// No backup was made for over eight days. The last outcome may explain why.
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
    if age.is_some_and(|age| age > STOPPED_AFTER) {
        return Some(BackupAlert::Stopped);
    }
    match outcome {
        BackupOutcome::Full => Some(BackupAlert::Full),
        BackupOutcome::Failed if age.is_none_or(|age| age > FAILING_AFTER) => {
            Some(BackupAlert::Failing)
        }
        _ => None,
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

async fn read(
    Extension(handle): Extension<InstanceApiHandle>,
    principal: Principal,
) -> Result<Json<BackupReport>, Problem> {
    report(&handle, &principal, PrincipalKind::User)
        .await
        .map(Json)
}

/// Only the first-party client for this transport may ask. Neither a household role
/// nor a cached claim establishes that the account still administers the instance.
pub(crate) async fn report(
    handle: &InstanceApiHandle,
    principal: &Principal,
    kind: PrincipalKind,
) -> Result<BackupReport, Problem> {
    let db = handle.db()?;
    let forbidden = || Problem::core(CoreProblem::Forbidden);
    if principal.kind() != kind {
        return Err(forbidden());
    }
    let account = principal.account_id().ok_or_else(forbidden)?;
    let sid = principal.session_id().ok_or_else(forbidden)?;
    let client = principal.client_id().ok_or_else(forbidden)?;
    if kind == PrincipalKind::Agent && client.as_str() != APP_CLIENT_ID {
        return Err(forbidden());
    }
    let mut tx = db
        .instance_tx()
        .await
        .map_err(|error| Problem::internal(&error))?;
    // A public client id alone also covers Photos, so ask for Hub's callback. Identity keeps the
    // consumed code through the family's lifetime, including for a web handoff.
    let allowed: bool = stube_sdk::db::sqlx::query_scalar(
        "SELECT EXISTS (
           SELECT FROM core.refresh_families f
           JOIN core.accounts a ON a.id = f.account_id
           WHERE f.id = $1 AND f.account_id = $2 AND f.client_id = $3
             AND a.instance_admin AND f.revoked_at IS NULL AND f.absolute_expires_at > now()
             AND (f.client_id = $4 AND f.parent_sid IS NULL
               OR f.client_id IN ($4, $5) AND EXISTS (
                 SELECT FROM core.authorization_codes c
                 JOIN core.refresh_families app ON app.id = c.family_id
                 WHERE app.id = COALESCE(f.parent_sid, f.id)
                   AND app.account_id = a.id AND app.client_id = $5
                   AND app.revoked_at IS NULL AND app.absolute_expires_at > now()
                   AND c.account_id = a.id AND c.client_id = $5
                   AND c.used_at IS NOT NULL AND c.redirect_uri = ANY($6)
               ))
         )",
    )
    .bind(sid)
    .bind(account)
    .bind(client.as_str())
    .bind(WEB_CLIENT_ID)
    .bind(APP_CLIENT_ID)
    .bind([APP_GENERAL_CLAIMED_REDIRECT, APP_GENERAL_SCHEME_REDIRECT].as_slice())
    .fetch_one(tx.conn())
    .await
    .map_err(|error| Problem::internal(&error))?;
    if !allowed {
        return Err(forbidden());
    }
    let status = backups::status(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    let mut report = BackupReport {
        backup: None,
        alert: None,
        last_update: last_update(handle).await,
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
    Ok(report)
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
    components
        .schemas
        .insert("LastUpdate".to_owned(), LastUpdate::schema());
    components
        .schemas
        .insert("UpdateOutcome".to_owned(), UpdateOutcome::schema());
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
        for outcome in [
            BackupOutcome::Ok,
            BackupOutcome::Full,
            BackupOutcome::Failed,
        ] {
            assert_eq!(
                at(outcome, edge + Duration::SECOND),
                Some(BackupAlert::Stopped)
            );
        }
        assert_eq!(at(BackupOutcome::Ok, Duration::hours(49)), None);
    }
}
