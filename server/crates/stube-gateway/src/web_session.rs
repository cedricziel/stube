//! Web-session authentication (client-architecture amendment A1): on REST routes
//! that accept it, a request without an `Authorization` header authenticates with the
//! `__Host-stube_web` cookie, which a [`WebSessionAuthenticator`] resolves into a
//! bearer token for the usual [`TokenVerifier`](stube_sdk::TokenVerifier) path.

use http::{HeaderMap, Method};
use stube_sdk::{BoxFuture, Problem};

/// The web session cookie the backend-for-frontend sets.
pub const WEB_SESSION_COOKIE: &str = "__Host-stube_web";

/// What a web session authenticates a request with.
#[derive(Clone)]
pub struct WebCredential {
    bearer: String,
    csrf_token: String,
}

impl std::fmt::Debug for WebCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebCredential").finish_non_exhaustive()
    }
}

impl WebCredential {
    /// The session's access token for this request and the CSRF token unsafe
    /// requests must carry in `X-Stube-CSRF`.
    #[must_use]
    pub fn new(bearer: String, csrf_token: String) -> Self {
        Self { bearer, csrf_token }
    }

    pub(crate) fn bearer(&self) -> &str {
        &self.bearer
    }

    pub(crate) fn csrf_token(&self) -> &str {
        &self.csrf_token
    }
}

/// Resolves a web session cookie into the session's credential.
pub trait WebSessionAuthenticator: Send + Sync {
    /// The credential of the session behind `cookie` for a `method` request to
    /// `path` (paths under `/api/v1/admin/` use the session's admin family).
    ///
    /// # Errors
    ///
    /// `401 unauthenticated` for an unknown or expired session; a server error when
    /// the session store fails.
    fn authenticate<'a>(
        &'a self,
        cookie: &'a str,
        method: &'a Method,
        path: &'a str,
    ) -> BoxFuture<'a, Result<WebCredential, Problem>>;
}

/// The web session cookie of a `method` request with `headers`, if it may
/// authenticate it: only when the
/// fetch metadata says the request comes from this origin (`Sec-Fetch-Site:
/// same-origin`), from the user (`none`, on `GET` and `HEAD` only), or a browser
/// that sends none. Any other request goes on as anonymous.
pub(crate) fn session_cookie<'h>(method: &Method, headers: &'h HeaderMap) -> Option<&'h str> {
    let allowed = match fetch_site(headers) {
        None | Some("same-origin") => true,
        Some("none") => crate::csrf::is_safe(method),
        Some(_) => false,
    };
    if !allowed {
        return None;
    }
    headers
        .get_all(http::header::COOKIE)
        .into_iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, value)| *name == WEB_SESSION_COOKIE && !value.is_empty())
        .map(|(_, value)| value)
}

/// `Sec-Fetch-Site`, if the request carries one.
pub(crate) fn fetch_site(headers: &HeaderMap) -> Option<&str> {
    headers
        .get("sec-fetch-site")
        .map(|value| value.to_str().unwrap_or(""))
}
