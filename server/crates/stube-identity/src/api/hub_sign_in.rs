//! `POST /me/watch-sign-ins` and `POST /me/files-provider-sign-ins`: a code that Hub passes
//! to the paired Watch, or to its place in the Files app and Finder, for a sign-in of its own.
//! No step-up: each gets less than Hub has, and no longer than Hub has it. No tool returns a
//! code, for the reason `device_setup` gives.

use axum::extract::State;
use axum::routing::post;
use axum::{Extension, Json};
use http::header::{AUTHORIZATION, CACHE_CONTROL, HeaderName};
use http::{HeaderMap, Method, StatusCode};
use serde::Serialize;
use stube_sdk::{CoreProblem, ModuleCtx, Principal, Problem};

use super::{ApiHandle, Route};
use crate::oauth::clients::APP_CLIENT_ID;
use crate::oauth::token::Failure;
use crate::oauth::token::by_hub::{ByHub, CODE_LIFETIME, FILES_PROVIDER, Hub, WATCH};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::POST,
            "/me/watch-sign-ins",
            "createWatchSignIn",
            post(|_: State<ModuleCtx>, handle, principal, headers| {
                create(&WATCH, handle, principal, headers)
            }),
        ),
        (
            Method::POST,
            "/me/files-provider-sign-ins",
            "createFilesProviderSignIn",
            post(|_: State<ModuleCtx>, handle, principal, headers| {
                create(&FILES_PROVIDER, handle, principal, headers)
            }),
        ),
    ]
}

#[derive(Serialize)]
struct Answer {
    code: String,
    expires_in: i64,
    /// Where the client redeems the code and reaches this server.
    server: String,
}

async fn create(
    by_hub: &ByHub,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    headers: HeaderMap,
) -> Result<(StatusCode, [(HeaderName, &'static str); 1], Json<Answer>), Problem> {
    let devices = handle
        .get()?
        .devices
        .as_ref()
        .ok_or_else(|| Problem::core(CoreProblem::NotReady))?;
    let refused = || Problem::core(CoreProblem::Forbidden);
    let hub = principal
        .client_id()
        .is_some_and(|client| client.as_str() == APP_CLIENT_ID)
        .then(|| {
            Some(Hub {
                account: principal.account_id()?,
                household: principal.household_id()?,
                sid: principal.session_id()?.uuid(),
                access_token: bearer(&headers)?,
            })
        })
        .flatten()
        .ok_or_else(refused)?;
    let code = devices
        .code_for(by_hub, &hub)
        .await
        .map_err(|failure| problem(&failure))?
        .ok_or_else(refused)?;
    Ok((
        StatusCode::CREATED,
        [(CACHE_CONTROL, "no-store")],
        Json(Answer {
            code: code.expose().to_owned(),
            expires_in: CODE_LIFETIME.whole_seconds(),
            server: devices.issuer().to_owned(),
        }),
    ))
}

fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = headers.get(AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn problem(failure: &Failure) -> Problem {
    match failure {
        Failure::Limited(limited) => limited.problem(),
        // Logged where it happened.
        _ => Problem::core(CoreProblem::Internal),
    }
}
