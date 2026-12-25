//! `/me/sign-out`: ends the caller's sign-ins on all devices.

use axum::Extension;
use axum::body::Bytes;
use axum::routing::post;
use http::{Method, StatusCode};
use serde::Deserialize;
use stube_sdk::{Principal, Problem};

use super::{ApiHandle, Route, internal, json};
use crate::sign_out::{end_sign_ins, revoke_app_credentials};

pub(super) fn routes() -> Vec<Route> {
    vec![(
        Method::POST,
        "/me/sign-out",
        "signOutEverywhere",
        post(sign_out),
    )]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignOut {
    #[serde(default = "yes")]
    keep_current: bool,
    #[serde(default)]
    revoke_app_credentials: bool,
}

const fn yes() -> bool {
    true
}

async fn sign_out(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = services.first_party(&principal).await?;
    let request: SignOut = json(&body)?;
    let keep = principal
        .session_id()
        .filter(|_| request.keep_current)
        .map(|sid| sid.uuid());
    let mut tx = services.db.instance_tx().await.map_err(internal)?;
    end_sign_ins(&mut tx, account, keep)
        .await
        .map_err(internal)?;
    if request.revoke_app_credentials {
        revoke_app_credentials(&mut tx, account)
            .await
            .map_err(internal)?;
    }
    tx.commit().await.map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}
