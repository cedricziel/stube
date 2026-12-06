//! `GET /bff/callback` (design D16, callback): finishes a household sign-in
//! and starts the web session.

use std::sync::{Arc, LazyLock};

use axum::extract::{RawQuery, State};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http::header::{CONTENT_SECURITY_POLICY, SET_COOKIE, USER_AGENT};
use http::{HeaderMap, HeaderValue, StatusCode};
use sha2::{Digest as _, Sha256};
use stube_identity::web::WebTokenError;
use subtle::ConstantTimeEq as _;

use super::flow::{self, Flow, Mode, Purpose};
use super::return_to::validate_return_to;
use super::{BffServices, STATIC_CSP, cookies, html, see_other, set_cookie, store};

/// Why a sign-in failed, as the page says it.
const NO_HOUSEHOLD: &str = "Your account is not a member of a household on this Stube. Ask a household owner to invite you.";

/// The popup's script: reports on `BroadcastChannel("stube-bff")` what the
/// page's `data-` attributes say, and closes the popup on success.
const POPUP_SCRIPT: &str = "const d=document.documentElement.dataset;\
const ok=d.ok===\"true\";\
new BroadcastChannel(\"stube-bff\").postMessage({type:\"stube-bff\",purpose:d.purpose,ok});\
if(ok)window.close();";

/// The popup page's policy: its one script, nothing else.
static POPUP_CSP: LazyLock<HeaderValue> = LazyLock::new(|| {
    let hash = STANDARD.encode(Sha256::digest(POPUP_SCRIPT.as_bytes()));
    HeaderValue::from_str(&format!(
        "default-src 'none'; script-src 'sha256-{hash}'; base-uri 'none'; \
         form-action 'none'; frame-ancestors 'none'"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(STATIC_CSP))
});

fn param<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v.as_str())
}

pub(super) async fn callback(
    State(bff): State<Arc<BffServices>>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
) -> Response {
    let pairs: Vec<(String, String)> =
        url::form_urlencoded::parse(query.unwrap_or_default().as_bytes())
            .into_owned()
            .collect();
    let mut answer = HeaderMap::new();
    let Some(state) = param(&pairs, "state") else {
        return failed(answer, None, StatusCode::BAD_REQUEST, None);
    };
    // The flow ends here whatever happens.
    let name = flow::cookie_name(state);
    if let Some(clear) = set_cookie(&name, "", 0, "Lax") {
        answer.append(SET_COOKIE, clear);
    }
    let now = stube_identity::clock::Clock::now(&*bff.clock).unix_timestamp();
    let flow = cookies(&headers)
        .filter(|(n, _)| *n == name)
        .find_map(|(n, v)| Flow::open(&*bff.sealer, n, v))
        .filter(|f| bool::from(f.state.as_bytes().ct_eq(state.as_bytes())) && f.exp > now);
    let Some(flow) = flow else {
        return failed(answer, None, StatusCode::BAD_REQUEST, None);
    };
    let fail = |status, reason| failed(answer.clone(), Some(flow.purpose), status, reason);
    if let Some(error) = param(&pairs, "error") {
        // Only identity's no-membership refusal of a household sign-in says
        // why; a declined consent or an admin refusal is generic.
        let no_household = flow.purpose == Purpose::Household
            && error == "access_denied"
            && param(&pairs, "error_description").is_some_and(|d| d.contains("not a member"));
        return fail(
            StatusCode::BAD_REQUEST,
            no_household.then_some(NO_HOUSEHOLD),
        );
    }
    let Some(code) = param(&pairs, "code") else {
        return fail(StatusCode::BAD_REQUEST, None);
    };
    if flow.purpose != Purpose::Household {
        // Step-up, scope and admin sign-ins replace or add a family of an
        // existing session; they follow with group 15.
        return fail(StatusCode::BAD_REQUEST, None);
    }
    let grant = match bff.tokens.exchange_code(code, &flow.verifier).await {
        Ok(grant) => grant,
        Err(WebTokenError::InvalidGrant(reason)) => {
            tracing::info!(reason, "web sign-in code refused");
            return fail(StatusCode::BAD_REQUEST, None);
        }
        Err(error) => {
            tracing::error!(%error, "web sign-in failed");
            return fail(StatusCode::SERVICE_UNAVAILABLE, None);
        }
    };
    // In place of the ID token's nonce: the request's, from identity.
    let nonce_matches = grant
        .nonce
        .as_deref()
        .is_some_and(|n| bool::from(n.as_bytes().ct_eq(flow.nonce.as_bytes())));
    // The session needs its refresh token to call the API later.
    if !nonce_matches || grant.household.is_none() || grant.refresh_token.is_none() {
        tracing::warn!("web sign-in grant does not match its flow");
        return fail(StatusCode::BAD_REQUEST, None);
    }
    let user_agent = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
    let cookie = match store::create(&bff, &grant, user_agent).await {
        Ok((id, cookie)) => {
            // The session's first API requests need no refresh.
            bff.cache_access_token(
                (id, store::Family::Household),
                grant.access_token,
                grant.expires_in,
            );
            cookie
        }
        Err(error) => {
            tracing::error!(%error, "could not store a web session");
            return fail(StatusCode::SERVICE_UNAVAILABLE, None);
        }
    };
    // A sign-in replaces the browser's previous session.
    if let Some((_, previous)) = cookies(&headers).find(|(n, _)| *n == store::COOKIE)
        && let Err(error) = store::delete(&bff, previous).await
    {
        tracing::warn!(%error, "could not delete the replaced web session");
    }
    if let Some(cookie) = set_cookie(
        store::COOKIE,
        &cookie,
        store::ABSOLUTE.whole_seconds(),
        "Strict",
    ) {
        answer.append(SET_COOKIE, cookie);
    }
    match flow.mode {
        Mode::Redirect => see_other(answer, validate_return_to(&flow.return_to)),
        Mode::Popup => popup_page(answer, Some(flow.purpose), StatusCode::OK, Ok(())),
    }
}

/// A failed callback: whether opened as a popup or not (unknown when the
/// flow did not open), the page reports `ok: false` to the shell, which a
/// tab ignores, says why and offers "Try again".
fn failed(
    headers: HeaderMap,
    purpose: Option<Purpose>,
    status: StatusCode,
    reason: Option<&'static str>,
) -> Response {
    popup_page(headers, purpose, status, Err(reason))
}

/// The callback's page: reports the outcome on `BroadcastChannel`; on
/// success it closes the popup, on failure it stays open and says why.
fn popup_page(
    mut headers: HeaderMap,
    purpose: Option<Purpose>,
    status: StatusCode,
    outcome: Result<(), Option<&'static str>>,
) -> Response {
    let ok = outcome.is_ok();
    let message = match outcome {
        Ok(()) => "<p>Signed in. You can close this window.</p>".to_owned(),
        Err(reason) => {
            let reason = reason.map_or(String::new(), |r| format!("<p>{r}</p>\n"));
            format!(
                "<h1>Sign-in failed</h1>\n<p>Stube could not sign you in.</p>\n{reason}\
                 <p><a href=\"/bff/login\">Try again</a></p>"
            )
        }
    };
    let body = format!(
        "<!doctype html>\n<html lang=\"en\" data-purpose=\"{}\" data-ok=\"{ok}\">\n\
         <meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>Sign-in</title>\n{message}\n<script>{POPUP_SCRIPT}</script>\n</html>\n",
        purpose.map_or("", Purpose::as_str)
    );
    headers.insert(CONTENT_SECURITY_POLICY, POPUP_CSP.clone());
    html(status, headers, body)
}
