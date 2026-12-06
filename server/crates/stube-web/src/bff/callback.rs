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
use super::{BffServices, STATIC_CSP, cookies, failure_page, html, see_other, set_cookie, store};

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
        return failure_page(StatusCode::BAD_REQUEST, answer, None);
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
        return failure_page(StatusCode::BAD_REQUEST, answer, None);
    };
    let fail = |status, reason| finish_failed(&flow, status, answer.clone(), reason);
    if let Some(error) = param(&pairs, "error") {
        let reason = (error == "access_denied").then_some(NO_HOUSEHOLD);
        return fail(StatusCode::BAD_REQUEST, reason);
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
    if !nonce_matches || grant.household.is_none() {
        tracing::warn!("web sign-in grant does not match its flow");
        return fail(StatusCode::BAD_REQUEST, None);
    }
    let user_agent = headers.get(USER_AGENT).and_then(|v| v.to_str().ok());
    let cookie = match store::create(&bff, &grant, user_agent).await {
        Ok(cookie) => cookie,
        Err(error) => {
            tracing::error!(%error, "could not store a web session");
            return fail(StatusCode::SERVICE_UNAVAILABLE, None);
        }
    };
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
        Mode::Popup => popup_page(answer, flow.purpose, true, None),
    }
}

fn finish_failed(
    flow: &Flow,
    status: StatusCode,
    headers: HeaderMap,
    reason: Option<&'static str>,
) -> Response {
    match flow.mode {
        Mode::Redirect => failure_page(status, headers, reason),
        Mode::Popup => popup_page(headers, flow.purpose, false, reason),
    }
}

/// The popup's page: reports the outcome to the shell; on failure it stays
/// open and says why.
fn popup_page(
    mut headers: HeaderMap,
    purpose: Purpose,
    ok: bool,
    reason: Option<&'static str>,
) -> Response {
    let message = if ok {
        "<p>Signed in. You can close this window.</p>".to_owned()
    } else {
        let reason = reason.map_or(String::new(), |r| format!("<p>{r}</p>"));
        format!("<h1>Sign-in failed</h1>\n<p>Stube could not sign you in.</p>{reason}")
    };
    let body = format!(
        "<!doctype html>\n<html lang=\"en\" data-purpose=\"{}\" data-ok=\"{ok}\">\n\
         <meta charset=\"utf-8\">\n<title>Sign-in</title>\n{message}\n\
         <script>{POPUP_SCRIPT}</script>\n</html>\n",
        purpose.as_str()
    );
    headers.insert(CONTENT_SECURITY_POLICY, POPUP_CSP.clone());
    html(
        if ok {
            StatusCode::OK
        } else {
            StatusCode::BAD_REQUEST
        },
        headers,
        body,
    )
}
