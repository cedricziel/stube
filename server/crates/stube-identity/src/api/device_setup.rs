//! `POST /me/device-setups`: a link that sets up a device's own calendar and contacts
//! apps. It needs step-up, like an app password. No tool returns it, as none returns an
//! app password: whoever holds it can open the household's data, so it must not reach a
//! model. `ParityExemption` names a tool without a route, so it cannot record this.

use axum::body::Bytes;
use axum::extract::State;
use axum::routing::post;
use axum::{Extension, Json};
use http::header::{CACHE_CONTROL, HeaderName};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::problem::FieldError;
use stube_sdk::{AccountId, CoreProblem, ModuleCtx, Principal, Problem, SessionId};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ApiHandle, ApiServices, Route, authorize, internal, json};
use crate::device_setup::{DeviceSetupError, NewSetup};

pub(super) fn routes() -> Vec<Route> {
    vec![(
        Method::POST,
        "/me/device-setups",
        "createDeviceSetup",
        post(create),
    )]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    name: String,
    apps: Vec<String>,
    #[serde(default)]
    replaces: Vec<Uuid>,
    /// The sign-in of the account that ends the link; the caller's own when absent. An app
    /// whose fresh sign-in ends with this request names the one that stays.
    session: Option<Uuid>,
}

#[derive(Serialize)]
struct Link {
    url: String,
    /// The same link for another device's camera.
    qr_svg: String,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
}

async fn create(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<(StatusCode, [(HeaderName, &'static str); 1], Json<Link>), Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    // What Calendar and Contacts ask of a member, so guests cannot.
    let household = authorize(&ctx, &principal, "edit").await?;
    let request: Request = json(&body)?;
    let session = match request.session {
        Some(session) => signed_in(services, account, session).await?,
        None => principal
            .session_id()
            .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?,
    };
    let made = services
        .device_setups
        .create(
            account,
            household,
            session,
            &NewSetup::new(&request.name, &request.apps, &request.replaces),
        )
        .await
        .map_err(problem)?;
    Ok((
        StatusCode::CREATED,
        [(CACHE_CONTROL, "no-store")],
        Json(Link {
            url: made.url,
            qr_svg: made.qr_svg,
            expires_at: made.expires_at,
        }),
    ))
}

/// `session`, when it is a sign-in of `account` that has not ended.
async fn signed_in(
    services: &ApiServices,
    account: AccountId,
    session: Uuid,
) -> Result<SessionId, Problem> {
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    let living: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM core.refresh_families \
           WHERE id = $1 AND account_id = $2 AND revoked_at IS NULL)",
    )
    .bind(session)
    .bind(account)
    .fetch_one(tx.conn())
    .await
    .map_err(internal)?;
    tx.commit().await.map_err(internal)?;
    SessionId::from_uuid(session)
        .ok()
        .filter(|_| living)
        .ok_or_else(|| Problem::core(CoreProblem::NotFound))
}

fn problem(error: DeviceSetupError) -> Problem {
    let field =
        |pointer: String| Problem::validation([FieldError::new(pointer, error.to_string())]);
    match error {
        DeviceSetupError::Name => field("/name".into()),
        DeviceSetupError::NoApp => field("/apps".into()),
        DeviceSetupError::App(at) => field(format!("/apps/{at}")),
        DeviceSetupError::Address => Problem::core(CoreProblem::Conflict).with_detail(
            "A device can only use a public https address. The person who runs this server can \
             change it.",
        ),
        DeviceSetupError::Unknown => Problem::core(CoreProblem::NotFound),
        DeviceSetupError::Wider(at) => field(format!("/replaces/{at}")),
        DeviceSetupError::RateLimited(limited) => limited.problem(),
        DeviceSetupError::Modules(problem) => problem,
        error => internal(error),
    }
}
