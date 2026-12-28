//! Signing in through an upstream provider: `/login/federated/{slug}` sends
//! the browser there and `…/callback` takes it back. `/account/link/{slug}`
//! makes the same trip to link the identity to the signed-in account.

use std::net::IpAddr;

use askama::Template;
use axum::Form;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use stube_sdk::AccountId;
use uuid::Uuid;

use super::{
    Change, CsrfForm, FRESH_AUTH, NextQuery, Pages, Reply, change_session, cookie, csrf,
    format_time, login_link, login_page_with, message, next_or_home, page_not_found, query_next,
    rate_limited, render, require_session, security_page, unavailable,
};
use crate::authn::login::LoginError;
use crate::authn::session::Session;
use crate::federation::flow::{
    Callback, FLOW_LIFETIME, Federation, FlowError, Identity, Purpose, flow_id,
};
use crate::federation::links::{LinkError, NewLink};

/// The cookie binding an upstream sign-in to the browser that started it,
/// followed by the sign-in's ID: each tab may have one under way.
const FLOW_COOKIE: &str = "__Host-stube_fed_";

/// The upstream sign-ins one browser can have under way.
const MAX_FLOWS: usize = 5;

/// `Sealer` purpose of the identity waiting for confirmation; the context is
/// the session ID.
const LINK_SEAL_PURPOSE: &str = "identity/federated-link/v1";
/// The CSRF form IDs of linking and unlinking.
const LINK_FORM: &str = "link-identity";
pub(super) const UNLINK_FORM: &str = "identity-delete";

/// A provider's button, to sign in or to link.
pub(super) struct ProviderLink {
    pub(super) display_name: String,
    pub(super) href: String,
}

/// The provider's path parameter, by name (`tests/page_paths.rs`).
#[derive(Deserialize)]
pub(super) struct ProviderPath {
    slug: String,
}

/// The link's path parameter.
#[derive(Deserialize)]
pub(super) struct IdentityPath {
    id: Uuid,
}

/// `Set-Cookie` for the cookie of flow `id`; an empty `value` removes it.
/// `Lax`, because the provider's redirect back is a cross-site navigation.
fn flow_cookie(id: &str, value: &str) -> Option<HeaderValue> {
    let age = if value.is_empty() {
        0
    } else {
        FLOW_LIFETIME.whole_seconds()
    };
    let mut header = HeaderValue::from_str(&format!(
        "{FLOW_COOKIE}{id}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age}"
    ))
    .ok()?;
    header.set_sensitive(true);
    Some(header)
}

/// The flows `headers` carry cookies of. Browsers send the oldest first
/// (RFC 6265 §5.4).
fn flows(headers: &HeaderMap) -> Vec<&str> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| {
            let (id, _) = pair.trim().strip_prefix(FLOW_COOKIE)?.split_once('=')?;
            Some(id)
        })
        .collect()
}

/// The sign-in buttons of `/login`, keeping `next`; none (logged) when the
/// providers cannot be read, so the other ways to sign in stay usable.
pub(super) async fn provider_links(pages: &Pages, next: &str) -> Vec<ProviderLink> {
    let Some(federation) = &pages.0.federation else {
        return Vec::new();
    };
    match federation.enabled().await {
        Ok(providers) => providers
            .into_iter()
            .map(|provider| ProviderLink {
                href: login_link(next).replacen(
                    "/login",
                    &format!("/login/federated/{}", provider.slug),
                    1,
                ),
                display_name: provider.display_name,
            })
            .collect(),
        Err(error) => {
            tracing::error!(%error, "could not read the sign-in providers");
            Vec::new()
        }
    }
}

/// Whether the authorization request in `next` wants a new authentication.
fn asks_for_new_sign_in(next: &str) -> bool {
    next.split_once('?').is_some_and(|(_, query)| {
        url::form_urlencoded::parse(query.as_bytes())
            .any(|(name, value)| name == "max_age" || (name == "prompt" && value.contains("login")))
    })
}

/// The refusal of a start that no person is behind: a browser that says it is
/// loading an image, a script, a frame or data for a page. Older browsers say
/// nothing.
fn not_a_navigation(headers: &HeaderMap) -> Option<Response> {
    let differs = |name, expected| headers.get(name).is_some_and(|value| value != expected);
    let refused = differs("sec-fetch-mode", "navigate") || differs("sec-fetch-dest", "document");
    refused.then(|| {
        message(
            StatusCode::FORBIDDEN,
            "Request refused",
            "Open this address in the browser to sign in.",
        )
    })
}

/// `GET /login/federated/{slug}`.
pub(super) async fn start(
    State(pages): State<Pages>,
    Path(ProviderPath { slug }): Path<ProviderPath>,
    query: Result<Query<NextQuery>, QueryRejection>,
    request: Request,
) -> Response {
    let Some(federation) = pages.0.federation.clone() else {
        return page_not_found().await;
    };
    if let Some(refused) = not_a_navigation(request.headers()) {
        return refused;
    }
    let next = query_next(query);
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.into_parts().0.headers;
    // A browser that is still signed in to Stube is here to prove who holds
    // it, which the provider's own live session would not.
    let signed_in = match pages.session(&headers).await {
        Ok(session) => session.is_some(),
        Err(()) => return unavailable(),
    };
    let purpose = Purpose {
        link: None,
        fresh: signed_in || asks_for_new_sign_in(&next),
        next,
    };
    begin(&pages, &federation, &slug, purpose, ip, &headers).await
}

/// Sends the browser to the provider `slug` for `purpose`. A slug nobody can
/// sign in through is not counted. The oldest sign-ins under way in the
/// browser give way to this one.
pub(super) async fn begin(
    pages: &Pages,
    federation: &Federation,
    slug: &str,
    purpose: Purpose,
    ip: IpAddr,
    headers: &HeaderMap,
) -> Response {
    let next = purpose.next.clone();
    let provider = match federation.provider(slug).await {
        Ok(provider) => provider,
        Err(error) => return failed(pages, slug, &error, next).await,
    };
    match pages.0.login.federated_start(ip).await {
        Ok(()) => {}
        Err(LoginError::RateLimited(limited)) => return rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "an upstream sign-in could not be counted");
            return unavailable();
        }
    }
    match federation.start(&provider, purpose).await {
        Ok(started) => {
            let Some(cookie) = flow_cookie(&started.id, started.browser.expose()) else {
                return unavailable();
            };
            let mut response = Redirect::to(started.location.as_str()).into_response();
            let flows = flows(headers);
            let surplus = (flows.len() + 1).saturating_sub(MAX_FLOWS);
            let dropped = flows.iter().take(surplus);
            for cookie in dropped.filter_map(|id| flow_cookie(id, "")).chain([cookie]) {
                response.headers_mut().append(header::SET_COOKIE, cookie);
            }
            response
        }
        Err(error) => failed(pages, slug, &error, next).await,
    }
}

/// `GET /login/federated/{slug}/callback`.
pub(super) async fn callback(
    State(pages): State<Pages>,
    Path(ProviderPath { slug }): Path<ProviderPath>,
    query: Result<Query<Callback>, QueryRejection>,
    request: Request,
) -> Response {
    let Some(federation) = pages.0.federation.clone() else {
        return page_not_found().await;
    };
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.into_parts().0.headers;
    let callback = query.map(|Query(callback)| callback).unwrap_or_default();
    let flow = flow_id(&callback.state).and_then(|id| {
        let browser = cookie(&headers, &format!("{FLOW_COOKIE}{id}"))?;
        Some((id, browser))
    });
    let browser = flow.as_ref().map(|(_, browser)| browser.as_str());
    let mut response = match federation.finish(&slug, browser, &callback).await {
        Ok(identity) if identity.purpose.link.is_some() => {
            ask_to_link(&pages, &identity, &headers).await
        }
        Ok(identity) => signed_in(&pages, &federation, identity, ip, &headers).await,
        Err(refusal) => failed(&pages, &slug, &refusal.error, refusal.next).await,
    };
    if let Some(cookie) = flow.and_then(|(id, _)| flow_cookie(&id, "")) {
        response.headers_mut().append(header::SET_COOKIE, cookie);
    }
    response
}

/// Signs in the account `identity` is linked to.
async fn signed_in(
    pages: &Pages,
    federation: &Federation,
    identity: Identity,
    ip: IpAddr,
    headers: &HeaderMap,
) -> Response {
    match federation
        .account(&identity.provider.issuer, &identity.sub)
        .await
    {
        Ok(Some(account)) => {
            pages
                .signed_in_upstream(
                    account,
                    identity.auth_time,
                    ip,
                    headers,
                    next_or_home(&identity.purpose.next),
                )
                .await
        }
        Ok(None) => {
            let text = format!(
                "No Stube account is linked to {} at {}. Sign in another way, then link it \
                 under Account security.",
                identity.label, identity.provider.display_name
            );
            login_page_with(
                pages,
                Some(&text),
                identity.purpose.next,
                StatusCode::FORBIDDEN,
            )
            .await
        }
        Err(error) => {
            tracing::error!(%error, "could not read a linked identity");
            unavailable()
        }
    }
}

/// A linked identity on `/account/security`.
pub(super) struct LinkedRow {
    pub(super) id: String,
    pub(super) provider: String,
    pub(super) email: Option<String>,
    pub(super) linked: String,
}

/// The identities linked to `account` and the providers it can still link;
/// `None` (logged) when they cannot be read.
pub(super) async fn linked_section(
    pages: &Pages,
    account: AccountId,
) -> Option<(Vec<LinkedRow>, Vec<ProviderLink>)> {
    let Some(federation) = &pages.0.federation else {
        return Some((Vec::new(), Vec::new()));
    };
    let linked = federation
        .linked(account)
        .await
        .map_err(|error| tracing::error!(%error, "could not read the linked identities"))
        .ok()?;
    let enabled = federation
        .enabled()
        .await
        .map_err(|error| tracing::error!(%error, "could not read the sign-in providers"))
        .ok()?;
    let linkable = enabled
        .into_iter()
        .filter(|provider| !linked.iter().any(|l| l.provider_slug == provider.slug))
        .map(|provider| ProviderLink {
            href: format!("/account/link/{}", provider.slug),
            display_name: provider.display_name,
        })
        .collect();
    let linked = linked
        .into_iter()
        .map(|identity| LinkedRow {
            id: identity.id.to_string(),
            provider: identity.provider_name,
            email: identity.email,
            linked: format_time(identity.linked_at),
        })
        .collect();
    Some((linked, linkable))
}

/// `GET /account/link/{slug}`: sends a recently signed-in person to the
/// provider to prove which identity is theirs.
pub(super) async fn link(
    State(pages): State<Pages>,
    Path(ProviderPath { slug }): Path<ProviderPath>,
    request: Request,
) -> Response {
    let Some(federation) = pages.0.federation.clone() else {
        return page_not_found().await;
    };
    if let Some(refused) = not_a_navigation(request.headers()) {
        return refused;
    }
    let Some(ip) = pages.request_ip(&request) else {
        return unavailable();
    };
    let headers = request.into_parts().0.headers;
    let session = match require_session(&pages, &headers).await {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    if pages.0.clock.now() - session.auth_time > FRESH_AUTH {
        return Redirect::to(&login_link("/account/security")).into_response();
    }
    let purpose = Purpose {
        link: Some(session.id),
        next: "/account/security".to_owned(),
        fresh: false,
    };
    begin(&pages, &federation, &slug, purpose, ip, &headers).await
}

#[derive(Template)]
#[template(path = "link_identity.html")]
struct LinkPage {
    provider: String,
    slug: String,
    label: String,
    email: Option<String>,
    display_name: String,
    username: String,
    identity: String,
    csrf: String,
}

/// Asks whether to link `identity`, which waits sealed to the session in the
/// form: nothing is stored before the person confirms.
async fn ask_to_link(pages: &Pages, identity: &Identity, headers: &HeaderMap) -> Response {
    let session = match require_session(pages, headers).await {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    // Somebody else signed in to this browser meanwhile.
    if identity.purpose.link != Some(session.id) {
        let next = identity.purpose.next.clone();
        return failed(
            pages,
            &identity.provider.slug,
            &FlowError::UnknownFlow,
            next,
        )
        .await;
    }
    let account = match pages.0.accounts.get(session.account).await {
        Ok(Some(account)) => account,
        Ok(None) => return Redirect::to("/login").into_response(),
        Err(error) => {
            tracing::error!(%error, "could not read the account");
            return unavailable();
        }
    };
    let new = NewLink {
        provider: identity.provider.id,
        sub: identity.sub.clone(),
        email: identity.email.clone(),
        at: pages.0.clock.now(),
    };
    let Some(sealed) = seal_link(pages, &session, &new) else {
        return unavailable();
    };
    render(
        &LinkPage {
            provider: identity.provider.display_name.clone(),
            slug: identity.provider.slug.clone(),
            label: identity.label.clone(),
            // A username need not be unique there; the address says more.
            email: identity
                .email
                .clone()
                .filter(|email| *email != identity.label),
            display_name: account.display_name,
            username: account.username,
            identity: sealed,
            csrf: csrf::token(session.csrf_secret(), LINK_FORM),
        },
        StatusCode::OK,
    )
}

/// The form field carrying `new`, sealed to `session`.
fn seal_link(pages: &Pages, session: &Session, new: &NewLink) -> Option<String> {
    let plain = serde_json::to_vec(new).ok()?;
    let sealed = pages
        .0
        .sealer
        .seal(LINK_SEAL_PURPOSE, session.id.uuid().as_bytes(), &plain)
        .ok()?;
    Some(URL_SAFE_NO_PAD.encode(sealed))
}

/// The identity a form field sealed to `session` carries, for as long as the
/// sign-in there counts as recent: an old page cannot link again what was
/// unlinked since.
fn open_link(pages: &Pages, session: &Session, field: &str) -> Option<NewLink> {
    let sealed = URL_SAFE_NO_PAD.decode(field).ok()?;
    let plain = pages
        .0
        .sealer
        .open(LINK_SEAL_PURPOSE, session.id.uuid().as_bytes(), &sealed)
        .ok()?;
    let new: NewLink = serde_json::from_slice(&plain).ok()?;
    (pages.0.clock.now() - new.at <= FRESH_AUTH).then_some(new)
}

#[derive(Deserialize)]
pub(super) struct LinkForm {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    identity: String,
}

/// `POST /account/link/{slug}`: stores the link the person confirmed.
pub(super) async fn confirm_link(
    State(pages): State<Pages>,
    headers: HeaderMap,
    Form(form): Form<LinkForm>,
) -> Response {
    let Some(federation) = pages.0.federation.clone() else {
        return page_not_found().await;
    };
    let session = match change_session(
        &pages,
        &headers,
        LINK_FORM,
        &form.csrf,
        Change::Other,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let Some(new) = open_link(&pages, &session, &form.identity) else {
        return message(
            StatusCode::UNPROCESSABLE_ENTITY,
            "Request refused",
            "This form has expired. Start linking again under Account security.",
        );
    };
    let refused = federation.link(session.account, &new).await;
    link_outcome(&pages, &session, refused).await
}

/// `POST /account/security/identities/{id}/delete`.
pub(super) async fn unlink(
    State(pages): State<Pages>,
    Path(IdentityPath { id }): Path<IdentityPath>,
    headers: HeaderMap,
    Form(form): Form<CsrfForm>,
) -> Response {
    let Some(federation) = pages.0.federation.clone() else {
        return page_not_found().await;
    };
    let session = match change_session(
        &pages,
        &headers,
        UNLINK_FORM,
        &form.csrf,
        Change::Other,
        Reply::Page,
    )
    .await
    {
        Ok(session) => session,
        Err(refused) => return refused,
    };
    let refused = federation.unlink(session.account, id).await;
    link_outcome(&pages, &session, refused).await
}

/// Back to `/account/security`, with a note when the change was refused.
async fn link_outcome(
    pages: &Pages,
    session: &Session,
    outcome: Result<(), LinkError>,
) -> Response {
    let (status, note) = match outcome {
        Ok(()) => return Redirect::to("/account/security").into_response(),
        Err(LinkError::NotFound) => (
            StatusCode::NOT_FOUND,
            "That sign-in does not exist or was already removed.",
        ),
        Err(LinkError::LinkedElsewhere) => (
            StatusCode::CONFLICT,
            "That account is already linked to somebody else in this Stube.",
        ),
        Err(LinkError::OnlySignIn) => (
            StatusCode::CONFLICT,
            "This is your only way to sign in. Add a passkey or a password first.",
        ),
        Err(LinkError::Db(error)) => {
            tracing::error!(%error, "could not change a linked identity");
            return unavailable();
        }
    };
    security_page(pages, session, Some(note), status).await
}

/// The page for a sign-in that did not work: not found for no such provider,
/// otherwise `/login` with what to do next, still returning to `next`. Why it failed is only logged.
async fn failed(pages: &Pages, slug: &str, error: &FlowError, next: String) -> Response {
    let (status, text) = match error {
        FlowError::UnknownProvider => return page_not_found().await,
        FlowError::UnknownFlow | FlowError::Refused(_) => (
            StatusCode::UNAUTHORIZED,
            "That sign-in did not work. Try again, or sign in another way.",
        ),
        FlowError::NotFresh => (
            StatusCode::UNAUTHORIZED,
            "Stube needs to know it is still you, and the provider did not ask you to sign in \
             again. Use your passkey or password for this.",
        ),
        FlowError::Unreachable(_) => (
            StatusCode::BAD_GATEWAY,
            "The provider cannot be reached right now. Sign in another way.",
        ),
        FlowError::Provider(_) | FlowError::Random(_) | FlowError::Db(_) => {
            tracing::error!(%error, provider = slug, "upstream sign-in failed");
            return unavailable();
        }
    };
    tracing::warn!(%error, provider = slug, "upstream sign-in failed");
    login_page_with(pages, Some(text), next, status).await
}
