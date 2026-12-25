//! `POST /bff/household` (design D16, household switch): rebinds the web
//! session's household family to another household the account belongs to,
//! through `stube-web`'s token exchange, and stores the rotated family before
//! answering. Switching to the bound household answers 200 without an
//! exchange, so a retried request is harmless; a household the account does
//! not belong to is 404, and its refresh token stays usable.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use http::header::{CACHE_CONTROL, WWW_AUTHENTICATE};
use http::{HeaderMap, HeaderValue, StatusCode};
use serde::{Deserialize, Serialize};
use stube_gateway::{carries_csrf_token, csrf_failed, same_origin};
use stube_identity::web::WebTokenError;
use stube_sdk::HouseholdId;
use stube_sdk::problem::{CoreProblem, FieldError, Problem};

use super::store::{self, Family, StoreError};
use super::{BffServices, NO_STORE, cookie};
use crate::serve::base_headers;

/// The request body of `POST /bff/household`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchBody {
    /// The household to switch to, as its global ID.
    household_id: String,
}

/// The answer of a switch.
#[derive(Debug, Serialize)]
struct Switched {
    /// The household the session is bound to now, as its global ID.
    household_id: String,
}

/// Why a switch was refused.
enum Refused {
    /// No session cookie, or a family identity refused.
    Unauthenticated,
    /// Not this origin's request, or without the session's CSRF token.
    Csrf,
    /// The account is not a member of the household.
    NotAMember,
    /// The household signed the member out; only a new sign-in opens it.
    SignInRequired,
    /// The request body is not a switch request.
    Invalid(Problem),
    /// The database, identity or the sealer failed; nothing was stored.
    Unavailable,
}

impl From<StoreError> for Refused {
    fn from(error: StoreError) -> Self {
        tracing::error!(%error, "could not switch a web session's household");
        Self::Unavailable
    }
}

impl From<WebTokenError> for Refused {
    fn from(error: WebTokenError) -> Self {
        match error {
            WebTokenError::NotAMember => Self::NotAMember,
            WebTokenError::SignInRequired => Self::SignInRequired,
            WebTokenError::InvalidGrant(reason) => {
                tracing::info!(reason, "household switch refused");
                Self::Unauthenticated
            }
            error => {
                tracing::error!(%error, "identity could not switch a web session's household");
                Self::Unavailable
            }
        }
    }
}

pub(super) async fn switch(
    State(bff): State<Arc<BffServices>>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let mut response = match switched(&bff, &headers, &body).await {
        Ok(household) => {
            let body = Json(Switched {
                household_id: household.to_string(),
            });
            (StatusCode::OK, body).into_response()
        }
        Err(Refused::Unauthenticated) => {
            Problem::core(CoreProblem::Unauthenticated).into_response()
        }
        Err(Refused::Csrf) => csrf_failed().into_response(),
        Err(Refused::SignInRequired) => Problem::core(CoreProblem::StepUpRequired)
            .with_header(
                WWW_AUTHENTICATE,
                HeaderValue::from_static(
                    "Bearer error=\"insufficient_user_authentication\", max_age=0",
                ),
            )
            .into_response(),
        Err(Refused::NotAMember) => Problem::core(CoreProblem::NotFound).into_response(),
        Err(Refused::Invalid(problem)) => problem.into_response(),
        Err(Refused::Unavailable) => Problem::core(CoreProblem::NotReady).into_response(),
    };
    let headers = response.headers_mut();
    base_headers(headers);
    headers.insert(CACHE_CONTROL, NO_STORE);
    response
}

/// The target household the request names.
fn target(body: &[u8]) -> Result<HouseholdId, Refused> {
    let body: SwitchBody = serde_json::from_slice(body).map_err(|error| {
        Refused::Invalid(Problem::validation([FieldError::new(
            "/household_id",
            error.to_string(),
        )]))
    })?;
    body.household_id.parse().map_err(|_| {
        Refused::Invalid(Problem::validation([FieldError::new(
            "/household_id",
            "is not a household ID",
        )]))
    })
}

/// Switches the request's web session to the household `body` names.
async fn switched(
    bff: &BffServices,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<HouseholdId, Refused> {
    let Some(cookie) = cookie(headers, store::COOKIE) else {
        return Err(Refused::Unauthenticated);
    };
    if !same_origin(headers, bff.origin()) {
        return Err(Refused::Csrf);
    }
    let target = target(body)?;
    // Identity takes its own connection while this one holds the session row.
    let Some(_permit) = bff.second_connection_permit().await else {
        return Err(Refused::Unavailable);
    };
    let mut tx = bff.db.instance_tx().await.map_err(StoreError::Db)?;
    let now = stube_identity::clock::Clock::now(&*bff.clock);
    let Some((id, bound, csrf_token)) = store::lock_for_switch(&mut tx, cookie, now).await? else {
        return Err(Refused::Unauthenticated);
    };
    if !carries_csrf_token(headers, &csrf_token) {
        return Err(Refused::Csrf);
    }
    // A retry targets the household the session is bound to already: nothing
    // is exchanged, so the stored refresh token is never presented twice.
    if bound == Some(target) {
        tx.commit().await.map_err(StoreError::Db)?;
        return Ok(target);
    }
    let Some(refresh) = store::lock_refresh(bff, &mut tx, id, Family::Household).await? else {
        return Err(Refused::Unauthenticated);
    };
    let grant = bff.tokens.switch_household(&refresh, target).await?;
    let Some(rotated) = &grant.refresh_token else {
        tracing::error!("a household switch returned no refresh token");
        return Err(Refused::Unavailable);
    };
    if grant.household != Some(target) {
        tracing::error!("a household switch issued a grant for another household");
        return Err(Refused::Unavailable);
    }
    store::bind_household(bff, &mut tx, id, target, rotated.expose(), &grant.scopes).await?;
    tx.commit().await.map_err(StoreError::Db)?;
    // The old token is bound to the old household: it must not be served from
    // the cache even though the family keeps its id.
    bff.forget_access_token(id, Family::Household);
    bff.cache_access_token((id, Family::Household), grant);
    Ok(target)
}
