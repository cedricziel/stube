//! The webview handoff (design D28). `POST /bff/handoff`: the General app
//! trades its bearer token for a single-use code. Only the code's SHA-256 is
//! stored, so the table never holds something that can be redeemed; a retry
//! mints another code and the unused one expires. `GET /bff/handoff`: the
//! app's webview redeems the code, once and within 60 seconds, for a web
//! session on a family of its own, linked to the app's. The code travels in
//! the [`CODE_HEADER`] request header of that first load, never in the URL:
//! a link, bookmark or address-bar navigation reaches the server like the
//! app's load does (`Sec-Fetch-Site: none` or none at all) but cannot add a
//! header, and without one anybody could sign a victim in as themselves.

use std::sync::Arc;

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use http::header::{AUTHORIZATION, CACHE_CONTROL, SET_COOKIE};
use http::{HeaderMap, HeaderName, StatusCode};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest as _, Sha256};
use stube_identity::authn::throttle::{Bucket, ThrottleError};
use stube_identity::crypto::fill_random;
use stube_identity::web::WebTokenError;
use stube_sdk::principal::{INSTANCE_ADMIN_SCOPE, PrincipalKind};
use stube_sdk::problem::{CoreProblem, Problem};
use stube_sdk::{AccountId, HouseholdId};
use time::{Duration, OffsetDateTime};

use super::return_to::{DEFAULT, validate_handoff_return_to};
use super::store::{self, Family};
use super::{BffServices, NO_STORE, cookies, html, see_other, set_cookie};
use crate::serve::base_headers;

/// How long a code can be redeemed.
pub(super) const CODE_LIFETIME: Duration = Duration::seconds(60);
/// The request header that carries the code to `GET /bff/handoff`.
const CODE_HEADER: HeaderName = HeaderName::from_static("stube-handoff-code");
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
    let token_answered_at = bff
        .tokens
        .answered_at(token)
        .await
        .map_err(|error| match error {
            WebTokenError::InvalidGrant(_) => Refused::Unauthenticated,
            _ => Refused::Unavailable,
        })?;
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
               (code_hash, account_id, household_id, parent_sid, scopes, expires_at, token_answered_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(Sha256::digest(code.as_bytes()).as_slice())
        .bind(account)
        .bind(household)
        .bind(session.uuid())
        .bind(&scopes)
        .bind(now + CODE_LIFETIME)
        .bind(token_answered_at)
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

/// The query of `GET /bff/handoff`.
#[derive(Debug, Deserialize)]
pub(super) struct Redeem {
    /// Never a way to redeem: only here so that a code in the URL is refused
    /// instead of ignored, and unspent.
    code: Option<String>,
    return_to: Option<String>,
}

/// The longest code a request may present: a real one is 43 bytes.
const MAX_CODE_LEN: usize = 128;

/// Why a code was not redeemed.
enum Unredeemed {
    /// Unknown, used, expired, or refused by identity.
    Expired,
    /// The database, identity or the random source failed.
    Unavailable,
}

pub(super) async fn redeem(
    State(bff): State<Arc<BffServices>>,
    headers: HeaderMap,
    query: Result<Query<Redeem>, QueryRejection>,
) -> Response {
    let Ok(Query(query)) = query else {
        return expired_page();
    };
    let Some(code) = app_code(&headers).filter(|_| query.code.is_none()) else {
        return expired_page();
    };
    match redeemed(&bff, &headers, code).await {
        Ok(cookie) => {
            let mut answer = HeaderMap::new();
            if let Some(cookie) = set_cookie(
                store::COOKIE,
                &cookie,
                store::ABSOLUTE.whole_seconds(),
                "Strict",
            ) {
                answer.append(SET_COOKIE, cookie);
            }
            see_other(
                answer,
                validate_handoff_return_to(query.return_to.as_deref().unwrap_or(DEFAULT)),
            )
        }
        Err(Unredeemed::Expired) => expired_page(),
        Err(Unredeemed::Unavailable) => page(
            StatusCode::SERVICE_UNAVAILABLE,
            "Sign-in unavailable",
            "Stube could not sign you in right now. Go back to the Stube app and try again.",
        ),
    }
}

/// `GET /bff/handoff/done`: what the app watches for; static, with no script.
pub(super) async fn done() -> Response {
    page(
        StatusCode::OK,
        "Signed in",
        "Signed in. You can return to the Stube app.",
    )
}

fn expired_page() -> Response {
    page(
        StatusCode::BAD_REQUEST,
        "Sign-in link expired",
        "Go back to the Stube app and try again.",
    )
}

fn page(status: StatusCode, title: &str, text: &str) -> Response {
    let body = format!(
        "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<h1>{title}</h1>\n<p>{text}</p>\n</html>\n"
    );
    html(status, HeaderMap::new(), body)
}

/// The code of a request that only the embedding app can have made: in
/// [`CODE_HEADER`], exactly once, shaped like a code, and with no site as its
/// initiator (`Sec-Fetch-Site` is `none` or absent, at most once). `None` for
/// everything else, so that no code is spent and no session is touched.
fn app_code(headers: &HeaderMap) -> Option<&str> {
    let mut site = headers.get_all("sec-fetch-site").iter();
    match (site.next(), site.next()) {
        (None, _) => {}
        (Some(only), None) if only.as_bytes() == b"none" => {}
        _ => return None,
    }
    let mut codes = headers.get_all(CODE_HEADER).iter();
    let (Some(code), None) = (codes.next(), codes.next()) else {
        return None;
    };
    let code = code.to_str().ok()?;
    ((1..=MAX_CODE_LEN).contains(&code.len())
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    .then_some(code)
}

/// Redeems `code`, which [`app_code`] vouched for, for a web session and
/// returns its cookie value. A code that is consumed stays spent even if
/// what follows fails; the webview's earlier session is replaced only once
/// the new one is stored.
async fn redeemed(
    bff: &BffServices,
    headers: &HeaderMap,
    code: &str,
) -> Result<String, Unredeemed> {
    let (account, household, parent, scopes, token_answered_at) = consume(bff, code).await?;
    let grant = bff
        .tokens
        .exchange_handoff(parent, account, household, &scopes, token_answered_at)
        .await
        .map_err(|error| match error {
            WebTokenError::InvalidGrant(reason) => {
                tracing::info!(reason, "handoff refused");
                Unredeemed::Expired
            }
            error => {
                tracing::error!(%error, "identity could not start a handoff session");
                Unredeemed::Unavailable
            }
        })?;
    let user_agent = headers
        .get(http::header::USER_AGENT)
        .and_then(|value| value.to_str().ok());
    match store::create(bff, &grant, user_agent).await {
        Ok((id, cookie)) => {
            // The session's first API requests need no refresh.
            bff.cache_access_token((id, Family::Household), grant);
            // The webview's earlier session, if it has one, is replaced.
            if let Some((_, previous)) = cookies(headers).find(|(name, _)| *name == store::COOKIE)
                && let Err(error) = store::delete(bff, previous).await
            {
                tracing::warn!(%error, "could not delete the replaced web session");
            }
            Ok(cookie)
        }
        Err(error) => {
            tracing::error!(%error, "could not store a handoff web session");
            if let Some(refresh) = &grant.refresh_token {
                bff.revoke_quietly(refresh.expose(), Family::Household)
                    .await;
            }
            Err(Unredeemed::Unavailable)
        }
    }
}

/// Account, household, parent family and scopes of a handoff code, and when
/// the access token that asked for it was answered.
type Handoff = (
    AccountId,
    HouseholdId,
    uuid::Uuid,
    Vec<String>,
    OffsetDateTime,
);

/// Spends `code`: deletes its row if it has not expired and returns what it
/// was issued for. Two requests with one code: one gets the row.
async fn consume(bff: &BffServices, code: &str) -> Result<Handoff, Unredeemed> {
    let unavailable = |error: &dyn std::fmt::Display| {
        tracing::error!(%error, "could not redeem a handoff code");
        Unredeemed::Unavailable
    };
    let mut tx = bff
        .db
        .instance_tx()
        .await
        .map_err(|error| unavailable(&error))?;
    let row = sqlx::query_as(
        "DELETE FROM core.web_handoffs WHERE code_hash = $1 AND expires_at > $2 \
         RETURNING account_id, household_id, parent_sid, scopes, token_answered_at",
    )
    .bind(Sha256::digest(code.as_bytes()).as_slice())
    .bind(bff.clock.now())
    .fetch_optional(tx.conn())
    .await
    .map_err(|error| unavailable(&error))?;
    tx.commit().await.map_err(|error| unavailable(&error))?;
    row.ok_or(Unredeemed::Expired)
}
