//! `GET /bff/callback` (design D16, callback): finishes a sign-in. A
//! household sign-in starts a web session; a step-up or scope sign-in
//! replaces the household token family of the browser's session, and an
//! admin sign-in stores the instance-admin family beside it, each revoking
//! the family it replaces.

use std::sync::{Arc, LazyLock};

use axum::extract::{RawQuery, State};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use http::header::{CONTENT_SECURITY_POLICY, SET_COOKIE, USER_AGENT};
use http::{HeaderMap, HeaderValue, StatusCode};
use sha2::{Digest as _, Sha256};
use stube_identity::web::{WebGrant, WebTokenError};
use stube_sdk::principal::INSTANCE_ADMIN_SCOPE;
use subtle::ConstantTimeEq as _;

use super::flow::{self, Flow, Mode, Purpose};
use super::return_to::validate_return_to;
use super::store::{Family, Session};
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
    // Every purpose but `household` changes the browser's live session.
    let session = match live_session(&bff, &flow).await {
        Ok(session) => session,
        Err(status) => return fail(status, None),
    };
    let user_agent = headers
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    // Once the code is exchanged, the grant is stored or revoked even if the
    // request is dropped.
    let finishing = tokio::spawn(finish(
        Arc::clone(&bff),
        code.to_owned(),
        flow.clone(),
        session,
        user_agent,
    ));
    let cookie = match finishing.await {
        Ok(Ok(None)) => return signed_in(answer, &flow),
        Ok(Ok(Some(cookie))) => cookie,
        Ok(Err(status)) => return fail(status, None),
        Err(error) => {
            tracing::error!(%error, "a web sign-in failed");
            return fail(StatusCode::INTERNAL_SERVER_ERROR, None);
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
    signed_in(answer, &flow)
}

/// Exchanges `code` and stores the grant: for `household`, as a new web
/// session, whose cookie it returns; otherwise as a family of `session`.
/// A grant that is not stored is revoked.
async fn finish(
    bff: Arc<BffServices>,
    code: String,
    flow: Flow,
    session: Option<Session>,
    user_agent: Option<String>,
) -> Result<Option<String>, StatusCode> {
    let grant = grant(&bff, &code, &flow, session.as_ref()).await?;
    if let Some(session) = session {
        let family = if flow.purpose == Purpose::Admin {
            Family::Admin
        } else {
            Family::Household
        };
        return match bff.replace_family(session.id, family, grant).await {
            Ok(true) => Ok(None),
            Ok(false) => Err(StatusCode::BAD_REQUEST),
            Err(error) => {
                tracing::error!(%error, "could not store a web session's token family");
                Err(StatusCode::SERVICE_UNAVAILABLE)
            }
        };
    }
    match store::create(&bff, &grant, user_agent.as_deref()).await {
        Ok((id, cookie)) => {
            // The session's first API requests need no refresh.
            bff.cache_access_token((id, Family::Household), grant);
            Ok(Some(cookie))
        }
        Err(error) => {
            tracing::error!(%error, "could not store a web session");
            if let Some(refresh) = &grant.refresh_token {
                bff.revoke_quietly(refresh.expose(), Family::Household)
                    .await;
            }
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// The live web session `flow` was started from, which every purpose but
/// `household` needs; `None` for `household`.
async fn live_session(bff: &BffServices, flow: &Flow) -> Result<Option<Session>, StatusCode> {
    if flow.purpose == Purpose::Household {
        return Ok(None);
    }
    let Some(token_hash) = flow
        .session
        .as_deref()
        .and_then(|h| URL_SAFE_NO_PAD.decode(h).ok())
    else {
        return Err(StatusCode::BAD_REQUEST);
    };
    match store::find_hashed(bff, &token_hash).await {
        Ok(Some(session)) => Ok(Some(session)),
        Ok(None) => Err(StatusCode::BAD_REQUEST),
        Err(error) => {
            tracing::error!(%error, "could not read a web session");
            Err(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

/// The grant of `code`, if it is what `flow` asked for; one that is not is
/// revoked.
async fn grant(
    bff: &BffServices,
    code: &str,
    flow: &Flow,
    session: Option<&Session>,
) -> Result<WebGrant, StatusCode> {
    let grant = match bff.tokens.exchange_code(code, &flow.verifier).await {
        Ok(grant) => grant,
        Err(WebTokenError::InvalidGrant(reason)) => {
            tracing::info!(reason, "web sign-in code refused");
            return Err(StatusCode::BAD_REQUEST);
        }
        Err(error) => {
            tracing::error!(%error, "web sign-in failed");
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
    };
    // In place of the ID token's nonce: the request's, from identity.
    let nonce_matches = grant
        .nonce
        .as_deref()
        .is_some_and(|n| bool::from(n.as_bytes().ct_eq(flow.nonce.as_bytes())));
    // The session needs its refresh token to call the API later.
    if !nonce_matches || grant.refresh_token.is_none() || !fits(&grant, flow.purpose, session) {
        tracing::warn!("web sign-in grant does not match its flow");
        if let Some(refresh) = &grant.refresh_token {
            bff.revoke_quietly(refresh.expose(), Family::Household)
                .await;
        }
        return Err(StatusCode::BAD_REQUEST);
    }
    Ok(grant)
}

/// Whether `grant` is what a sign-in for `purpose` asked for: for
/// `household`, a household grant and no `session`; otherwise a grant of
/// `session`'s account, bound to its household (`step_up`, `scope`) or
/// carrying `instance:admin` without one (`admin`).
fn fits(grant: &WebGrant, purpose: Purpose, session: Option<&Session>) -> bool {
    match (purpose, session) {
        (Purpose::Household, None) => grant.household.is_some(),
        (Purpose::Admin, Some(session)) => {
            grant.account == session.account
                && grant.household.is_none()
                && grant.scopes.iter().any(|s| s == INSTANCE_ADMIN_SCOPE)
        }
        (Purpose::StepUp | Purpose::Scope, Some(session)) => {
            grant.account == session.account
                && grant.household.is_some()
                && grant.household == session.household
        }
        _ => false,
    }
}

/// A finished sign-in: back to `return_to`, or the popup page reporting
/// success.
fn signed_in(answer: HeaderMap, flow: &Flow) -> Response {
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
