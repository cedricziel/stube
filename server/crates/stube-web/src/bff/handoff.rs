//! `POST /bff/handoff` (design D28): the General app trades its bearer token
//! for a single-use code its webview redeems for a web session. Only the
//! code's SHA-256 is stored, so the table never holds something that can be
//! redeemed; a retry mints another code and the unused one expires.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::header::{AUTHORIZATION, CACHE_CONTROL};
use http::{HeaderMap, StatusCode};
use serde_json::json;
use sha2::{Digest as _, Sha256};
use stube_identity::authn::throttle::{Bucket, ThrottleError};
use stube_identity::crypto::fill_random;
use stube_sdk::principal::{INSTANCE_ADMIN_SCOPE, PrincipalKind};
use stube_sdk::problem::{CoreProblem, Problem};
use time::Duration;

use super::{BffServices, NO_STORE};
use crate::serve::base_headers;

/// How long a code can be redeemed.
pub(super) const CODE_LIFETIME: Duration = Duration::seconds(60);
/// The only client whose tokens may ask for a handoff.
const APP_CLIENT: &str = "stube-app";
/// The scope that proves the token reads the account's household.
const CORE_READ: &str = "core:read";

/// Why a code was not issued.
enum Refused {
    /// No bearer token, or one that identity does not accept.
    Unauthenticated,
    /// A token that is good but not the General app's, or that has no
    /// household or account to bind the code to.
    Forbidden,
    /// Verification failed with a problem of its own (the service is down).
    Problem(Problem),
    /// Too many codes this minute.
    Limited(Problem),
    /// The database or the random source failed; nothing was stored.
    Unavailable,
}

pub(super) async fn create(State(bff): State<Arc<BffServices>>, headers: HeaderMap) -> Response {
    let mut response = match issue(&bff, &headers).await {
        Ok(code) => (
            StatusCode::CREATED,
            Json(json!({ "code": code, "expires_in": CODE_LIFETIME.whole_seconds() })),
        )
            .into_response(),
        Err(Refused::Unauthenticated) => {
            Problem::core(CoreProblem::Unauthenticated).into_response()
        }
        Err(Refused::Forbidden) => Problem::core(CoreProblem::Forbidden).into_response(),
        Err(Refused::Problem(problem) | Refused::Limited(problem)) => problem.into_response(),
        Err(Refused::Unavailable) => Problem::core(CoreProblem::NotReady).into_response(),
    };
    let headers = response.headers_mut();
    base_headers(headers);
    headers.insert(CACHE_CONTROL, NO_STORE);
    response
}

/// The bearer token of the request.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty()).then(|| token.trim())
}

/// Stores a code for the app session the request's bearer token belongs to,
/// and returns it.
async fn issue(bff: &BffServices, headers: &HeaderMap) -> Result<String, Refused> {
    let Some(token) = bearer(headers) else {
        return Err(Refused::Unauthenticated);
    };
    let principal = bff.verifier.verify(token).await.map_err(|problem| {
        if problem.status() == StatusCode::UNAUTHORIZED {
            Refused::Unauthenticated
        } else {
            Refused::Problem(problem)
        }
    })?;
    let app = principal
        .client_id()
        .is_some_and(|c| c.as_str() == APP_CLIENT);
    let (Some(account), Some(household), Some(session)) = (
        principal.account_id(),
        principal.household_id(),
        principal.session_id(),
    ) else {
        return Err(Refused::Forbidden);
    };
    if principal.kind() != PrincipalKind::User || !app || !principal.scopes().has(CORE_READ) {
        return Err(Refused::Forbidden);
    }
    let now = bff.clock.now();
    // Every code counts, used or not: nothing releases the reservation.
    bff.throttle
        .reserve(Bucket::WebHandoff, &account.to_string(), now)
        .await
        .map(|_reservation| ())
        .map_err(|error| match error {
            ThrottleError::Limited(limited) => Refused::Limited(limited.problem()),
            error => {
                tracing::error!(%error, "could not count a handoff code");
                Refused::Unavailable
            }
        })?;

    let mut bytes = [0u8; 32];
    fill_random(&mut bytes).map_err(|_| {
        tracing::error!("no random bytes for a handoff code");
        Refused::Unavailable
    })?;
    let code = URL_SAFE_NO_PAD.encode(bytes);
    let scopes: Vec<&str> = principal
        .scopes()
        .iter()
        .filter(|scope| *scope != INSTANCE_ADMIN_SCOPE)
        .collect();
    let stored = async {
        let mut tx = bff.db.instance_tx().await?;
        sqlx::query(
            "INSERT INTO core.web_handoffs \
               (code_hash, account_id, household_id, parent_sid, scopes, expires_at) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(Sha256::digest(code.as_bytes()).as_slice())
        .bind(account)
        .bind(household)
        .bind(session.uuid())
        .bind(&scopes)
        .bind(now + CODE_LIFETIME)
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok::<(), stube_db::DbError>(())
    };
    stored.await.map_err(|error| {
        tracing::error!(%error, "could not store a handoff code");
        Refused::Unavailable
    })?;
    Ok(code)
}
