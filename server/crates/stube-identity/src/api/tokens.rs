//! `/me/tokens` and `/me/app-passwords`: the caller's personal access tokens and app
//! passwords (the `tokens` spec). Creating one needs step-up; a secret is shown once and
//! replayed sealed; revocation ends it immediately.

use axum::body::Bytes;
use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json};
use http::{Method, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use stube_sdk::problem::FieldError;
use stube_sdk::{CoreProblem, HouseholdId, Principal, Problem};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{ApiHandle, Route, account_of, internal, json};
use crate::tokens::app_passwords::{AppPassword, AppPasswordError, NewAppPassword};
use crate::tokens::pat::{
    CreatedPersonalToken, NewPersonalToken, PersonalAccessToken, PersonalTokenError,
};

pub(super) fn routes() -> Vec<Route> {
    vec![
        (
            Method::POST,
            "/me/tokens",
            "createPersonalAccessToken",
            post(create_personal_access_token),
        ),
        (
            Method::GET,
            "/me/tokens",
            "listPersonalAccessTokens",
            get(list_personal_access_tokens),
        ),
        (
            Method::DELETE,
            "/me/tokens/{id}",
            "revokePersonalAccessToken",
            delete(revoke_personal_access_token),
        ),
        (
            Method::POST,
            "/me/app-passwords",
            "createAppPassword",
            post(create_app_password),
        ),
        (
            Method::GET,
            "/me/app-passwords",
            "listAppPasswords",
            get(list_app_passwords),
        ),
        (
            Method::DELETE,
            "/me/app-passwords/{id}",
            "revokeAppPassword",
            delete(revoke_app_password),
        ),
    ]
}

/// The body that creates either kind of credential.
#[derive(Deserialize)]
struct NewCredential {
    name: String,
    #[serde(default)]
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
}

fn household_of(principal: &Principal) -> Result<HouseholdId, Problem> {
    principal
        .household_id()
        .ok_or_else(|| Problem::core(CoreProblem::HouseholdRequired))
}

/// A path id that is not a UUID names nothing.
fn uuid_path(id: &str) -> Result<Uuid, Problem> {
    Uuid::parse_str(id).map_err(|_| Problem::core(CoreProblem::NotFound))
}

fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

fn pat_problem(error: PersonalTokenError) -> Problem {
    match error {
        PersonalTokenError::InvalidName => {
            Problem::validation([FieldError::new("/name", error.to_string())])
        }
        PersonalTokenError::InvalidScope(_) => {
            Problem::validation([FieldError::new("/scopes", error.to_string())])
        }
        PersonalTokenError::ExpiryTooLong | PersonalTokenError::ExpiryInvalid => {
            Problem::validation([FieldError::new("/expires_in_days", error.to_string())])
        }
        PersonalTokenError::Forbidden => Problem::core(CoreProblem::Forbidden),
        PersonalTokenError::NotFound => Problem::core(CoreProblem::NotFound),
        error @ (PersonalTokenError::Db(_) | PersonalTokenError::Random(_)) => internal(error),
    }
}

fn app_password_problem(error: AppPasswordError) -> Problem {
    match error {
        AppPasswordError::Token(error) => pat_problem(error),
        AppPasswordError::NotFound => Problem::core(CoreProblem::NotFound),
        AppPasswordError::Unauthenticated | AppPasswordError::RateLimited(_) => {
            Problem::core(CoreProblem::Unauthenticated)
        }
        error @ (AppPasswordError::Db(_) | AppPasswordError::Random(_)) => internal(error),
    }
}

async fn create_personal_access_token(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    let household = household_of(&principal)?;
    let request: NewCredential = json(&body)?;
    let scopes: Vec<&str> = request.scopes.iter().map(String::as_str).collect();
    let created = services
        .personal_access_tokens
        .create(
            account,
            household,
            principal.membership_role(),
            &NewPersonalToken {
                name: &request.name,
                scopes: &scopes,
                expires_in_days: request.expires_in_days,
            },
        )
        .await
        .map_err(pat_problem)?;
    Ok((
        StatusCode::CREATED,
        Json(personal_access_token_json(&created)),
    )
        .into_response())
}

fn personal_access_token_json(created: &CreatedPersonalToken) -> Value {
    let token: &PersonalAccessToken = &created.token;
    json!({
        "id": token.id,
        "token": created.value.as_str(),
        "prefix": token.prefix,
        "name": token.name,
        "household_id": token.household_id,
        "scopes": token.scopes,
        "expires_at": rfc3339(token.expires_at),
    })
}

async fn list_personal_access_tokens(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    let tokens = services
        .personal_access_tokens
        .list(account)
        .await
        .map_err(internal)?;
    let items: Vec<Value> = tokens
        .iter()
        .map(|token| {
            json!({
                "id": token.id,
                "prefix": token.prefix,
                "name": token.name,
                "household_id": token.household_id,
                "scopes": token.scopes,
                "expires_at": rfc3339(token.expires_at),
                "last_used_at": token.last_used_at.map(rfc3339),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

async fn revoke_personal_access_token(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    services
        .personal_access_tokens
        .revoke(account, uuid_path(&id)?)
        .await
        .map_err(pat_problem)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn create_app_password(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    body: Bytes,
) -> Result<Response, Problem> {
    let services = handle.get()?;
    let account = services.stepped_up(&principal).await?;
    let household = household_of(&principal)?;
    let request: NewCredential = json(&body)?;
    let scopes: Vec<&str> = request.scopes.iter().map(String::as_str).collect();
    let created = services
        .app_passwords
        .create(
            account,
            household,
            &NewAppPassword {
                name: &request.name,
                scopes: &scopes,
            },
        )
        .await
        .map_err(app_password_problem)?;
    let password: &AppPassword = &created.password;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": password.id,
            "password": created.value.as_str(),
            "prefix": password.prefix,
            "name": password.name,
            "household_id": password.household_id,
            "scopes": password.scopes,
        })),
    )
        .into_response())
}

async fn list_app_passwords(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
) -> Result<Json<Value>, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    let passwords = services
        .app_passwords
        .list(account)
        .await
        .map_err(app_password_problem)?;
    let items: Vec<Value> = passwords
        .iter()
        .map(|password| {
            json!({
                "id": password.id,
                "prefix": password.prefix,
                "name": password.name,
                "household_id": password.household_id,
                "scopes": password.scopes,
                "created_at": rfc3339(password.created_at),
                "last_used_at": password.last_used_at.map(rfc3339),
            })
        })
        .collect();
    Ok(Json(json!({ "items": items, "next_cursor": null })))
}

async fn revoke_app_password(
    Extension(handle): Extension<ApiHandle>,
    principal: Principal,
    Path(id): Path<String>,
) -> Result<StatusCode, Problem> {
    let services = handle.get()?;
    let account = account_of(&principal)?;
    services
        .app_passwords
        .revoke(account, uuid_path(&id)?)
        .await
        .map_err(app_password_problem)?;
    Ok(StatusCode::NO_CONTENT)
}
