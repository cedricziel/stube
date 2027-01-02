//! `/me/sign-out` ends the caller's sign-ins on all devices;
//! `/household/members/{id}/sign-out` ends a member's access to the household
//! until they sign in again.

use axum::Extension;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::post;
use http::{Method, StatusCode};
use serde::Deserialize;
use stube_sdk::{CoreProblem, ModuleCtx, Principal, Problem};

use super::household::target;
use super::{ApiHandle, Route, account_problem, authorize, internal, json};
use crate::sign_out::{end_sign_ins, revoke_app_credentials};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::POST,
            "/me/sign-out",
            "signOutEverywhere",
            post(sign_out),
        ),
        (
            Method::POST,
            "/household/members/{id}/sign-out",
            "signOutHouseholdMember",
            post(sign_out_member),
        ),
    ]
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
        revoke_app_credentials(&mut tx, Some(account), None)
            .await
            .map_err(internal)?;
    }
    tx.commit().await.map_err(internal)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignOutMember {
    #[serde(default)]
    revoke_app_credentials: bool,
}

async fn sign_out_member(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<StatusCode, Problem> {
    let household = authorize(&ctx, &principal, "manage_members").await?;
    let services = handle.get()?;
    let actor = services.stepped_up(&principal).await?;
    let target = target(&id)?;
    let request: SignOutMember = json(&body)?;
    if target == actor {
        return Err(Problem::core(CoreProblem::Conflict)
            .with_detail("sign out everywhere from your own settings instead"));
    }
    services
        .accounts
        .sign_out_member(
            household,
            actor,
            target,
            request.revoke_app_credentials,
            services.clock.now(),
        )
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}
