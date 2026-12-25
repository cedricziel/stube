//! Signing in through an upstream provider: `/login/federated/{slug}` sends
//! the browser there and `…/callback` takes it back.

use std::net::IpAddr;

use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use super::{
    NextQuery, Pages, cookie, login_link, login_page_with, next_or_home, page_not_found,
    query_next, rate_limited, unavailable,
};
use crate::authn::login::LoginError;
use crate::federation::flow::{Callback, FLOW_LIFETIME, Federation, FlowError, Identity, Purpose};

/// The cookie binding an upstream sign-in to the browser that started it.
const FLOW_COOKIE: &str = "__Host-stube_fed";

/// A provider's sign-in button.
pub(super) struct ProviderLink {
    pub(super) display_name: String,
    pub(super) href: String,
}

/// The provider's path parameter, by name (`tests/page_paths.rs`).
#[derive(Deserialize)]
pub(super) struct ProviderPath {
    slug: String,
}

/// `Set-Cookie` for the flow cookie; an empty `value` removes it. `Lax`,
/// because the provider's redirect back is a cross-site navigation.
fn flow_cookie(value: &str) -> Option<HeaderValue> {
    let age = if value.is_empty() {
        0
    } else {
        FLOW_LIFETIME.whole_seconds()
    };
    let mut header = HeaderValue::from_str(&format!(
        "{FLOW_COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={age}"
    ))
    .ok()?;
    header.set_sensitive(true);
    Some(header)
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
    begin(&pages, &federation, &slug, purpose, ip).await
}

/// Sends the browser to the provider `slug` for `purpose`.
pub(super) async fn begin(
    pages: &Pages,
    federation: &Federation,
    slug: &str,
    purpose: Purpose,
    ip: IpAddr,
) -> Response {
    match pages.0.login.federated_start(ip).await {
        Ok(()) => {}
        Err(LoginError::RateLimited(limited)) => return rate_limited(&limited),
        Err(error) => {
            tracing::error!(%error, "an upstream sign-in could not be counted");
            return unavailable();
        }
    }
    let next = purpose.next.clone();
    match federation.start(slug, purpose).await {
        Ok(started) => match flow_cookie(started.browser.expose()) {
            Some(cookie) => (
                [(header::SET_COOKIE, cookie)],
                Redirect::to(started.location.as_str()),
            )
                .into_response(),
            None => unavailable(),
        },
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
    let browser = cookie(&headers, FLOW_COOKIE);
    let mut response = match federation
        .finish(&slug, browser.as_deref(), &callback)
        .await
    {
        Ok(identity) => signed_in(&pages, &federation, identity, ip, &headers).await,
        Err(refusal) => failed(&pages, &slug, &refusal.error, refusal.next).await,
    };
    if let Some(cookie) = flow_cookie("") {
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
