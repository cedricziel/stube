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
use stube_sdk::{CoreProblem, ModuleCtx, Principal, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ApiHandle, Route, authorize, internal, json};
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
}

#[derive(Serialize)]
struct Link {
    url: String,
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
    let session = principal
        .session_id()
        .ok_or_else(|| Problem::core(CoreProblem::Forbidden))?;
    let request: Request = json(&body)?;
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
            expires_at: made.expires_at,
        }),
    ))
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
