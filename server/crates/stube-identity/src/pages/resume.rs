//! Where to return after a recovery-code sign-in: the person first adds a sign-in
//! method on `/account/security`, which would otherwise lose the app sign-in or the
//! invitation they came for. Only that sign-in records the place, so no page visit
//! can replace it, and any other change of the browser's session forgets it.

use axum::extract::Request;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

use super::authorize::valid_next;
use crate::authn::session::SESSION_COOKIE;
use crate::oauth::authorize::Authorizer;

const COOKIE: &str = "__Host-stube_resume";

/// The cookie that remembers `next` for ten minutes; `None` when it is not a place a
/// sign-in may continue at, is the security page itself, or is an authorization
/// request that does not carry the marker of having sent the person to sign in.
pub(super) fn remember(authorizer: Option<&Authorizer>, next: &str) -> Option<HeaderValue> {
    let next = valid_next(next).filter(|next| *next != "/account/security")?;
    if let Some(query) = next.strip_prefix("/oauth/authorize?") {
        authorizer?.sign_in_marked_at(query)?;
    }
    let value: String = url::form_urlencoded::byte_serialize(next.as_bytes()).collect();
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=600"
    ))
    .ok()
}

/// The remembered place, checked again as it comes back from the browser.
pub(super) fn recall(headers: &HeaderMap) -> Option<String> {
    let value = super::cookie(headers, COOKIE)?;
    let query = format!("next={value}");
    let (_, next) = url::form_urlencoded::parse(query.as_bytes()).next()?;
    valid_next(&next).map(str::to_owned)
}

/// The cookie that forgets the remembered place.
pub(super) const fn forget() -> HeaderValue {
    HeaderValue::from_static(
        "__Host-stube_resume=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0",
    )
}

/// Forgets the place whenever a response signs the browser in or out without
/// recording one, so it never carries over to another session or account.
pub(super) async fn forget_with_the_session(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let sets = |name: &str| {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .any(|value| value.split_once('=').is_some_and(|(set, _)| set == name))
    };
    if sets(SESSION_COOKIE) && !sets(COOKIE) {
        response.headers_mut().append(header::SET_COOKIE, forget());
    }
    response
}
