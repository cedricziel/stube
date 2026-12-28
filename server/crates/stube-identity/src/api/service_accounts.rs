//! `/household/service-accounts` (the `accounts` spec, "Service accounts"): owners and
//! admins create a non-interactive account, rotate its secret and delete it. The secret is
//! shown once and outlives the sign-in that asked for it, so getting one needs step-up.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::routing::{delete, post};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::{Deserialize, Serialize};
use stube_sdk::problem::FieldError;
use stube_sdk::{AccountId, ModuleCtx, Principal, Problem, Role};

use super::{ApiHandle, Route, account_problem, authorize, json};
use crate::service_accounts::ServiceAccounts;

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::POST,
            "/household/service-accounts",
            "createServiceAccount",
            post(create),
        ),
        (
            Method::POST,
            "/household/service-accounts/{id}/secret",
            "rotateServiceAccountSecret",
            post(rotate),
        ),
        (
            Method::DELETE,
            "/household/service-accounts/{id}",
            "deleteServiceAccount",
            delete(remove),
        ),
    ]
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewServiceAccount {
    role: String,
}

#[derive(Serialize)]
struct CreatedBody {
    id: AccountId,
    client_id: String,
    client_secret: String,
}

#[derive(Serialize)]
struct RotatedBody {
    client_id: String,
    client_secret: String,
}

/// `POST /household/service-accounts`: `ReplaySealed`, since the answer holds the only
/// copy of the secret.
async fn create(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<(StatusCode, Json<CreatedBody>), Problem> {
    let household = authorize(&ctx, &principal, "manage_service_accounts").await?;
    handle.get()?.stepped_up(&principal).await?;
    let new: NewServiceAccount = json(&body)?;
    let role = match new.role.as_str() {
        "member" => Role::Member,
        "guest" => Role::Guest,
        _ => {
            return Err(Problem::validation([FieldError::new(
                "/role",
                "a service account is `member` or `guest`",
            )]));
        }
    };
    let created = service(&handle)?
        .create(household, role)
        .await
        .map_err(account_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedBody {
            id: created.id,
            client_id: created.client_id,
            client_secret: created.secret,
        }),
    ))
}

/// `POST /household/service-accounts/{id}/secret`: a new secret; `ReplaySealed`.
async fn rotate(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<AccountId>,
) -> Result<Json<RotatedBody>, Problem> {
    let household = authorize(&ctx, &principal, "manage_service_accounts").await?;
    handle.get()?.stepped_up(&principal).await?;
    let rotated = service(&handle)?
        .rotate(household, id)
        .await
        .map_err(account_problem)?;
    Ok(Json(RotatedBody {
        client_id: rotated.client_id,
        client_secret: rotated.secret,
    }))
}

/// `DELETE /household/service-accounts/{id}`.
async fn remove(
    State(ctx): State<ModuleCtx>,
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<AccountId>,
) -> Result<StatusCode, Problem> {
    let household = authorize(&ctx, &principal, "manage_service_accounts").await?;
    service(&handle)?
        .delete(household, id)
        .await
        .map_err(account_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

/// The service accounts of the started identity.
fn service(handle: &ApiHandle) -> Result<&ServiceAccounts, Problem> {
    Ok(&handle.get()?.service_accounts)
}
