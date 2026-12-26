//! Where to return after a detour through `/account/security`: a restricted session is
//! sent there, which would otherwise lose the app sign-in it was in the middle of.

use axum::http::{HeaderMap, HeaderValue};

use super::authorize::valid_next;

const COOKIE: &str = "__Host-stube_resume";

/// The cookie that remembers `next` for ten minutes; `None` when it is not a place a
/// sign-in may continue at, or is the security page itself.
pub(super) fn remember(next: &str) -> Option<HeaderValue> {
    let next = valid_next(next).filter(|next| *next != "/account/security")?;
    let value: String = url::form_urlencoded::byte_serialize(next.as_bytes()).collect();
    HeaderValue::from_str(&format!(
        "{COOKIE}={value}; Max-Age=600; Path=/; Secure; HttpOnly; SameSite=Lax"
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
        "__Host-stube_resume=; Max-Age=0; Path=/; Secure; HttpOnly; SameSite=Lax",
    )
}
