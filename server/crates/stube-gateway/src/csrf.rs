//! The CSRF check for web-session requests (client-architecture amendment A2). The
//! cookie is `SameSite=Strict`, which stops other sites but not sibling subdomains,
//! which count as same-site; an unsafe request therefore also needs the session's
//! token in `X-Stube-CSRF` (which only a page of this origin can read from
//! `/bff/session`) and must come from this origin.

use http::{HeaderMap, Method, StatusCode};
use stube_sdk::Problem;
use subtle::ConstantTimeEq as _;

use crate::web_session::{WebCredential, fetch_site};

/// The header that carries the CSRF token.
pub const CSRF_HEADER: &str = "x-stube-csrf";

/// The problem a failed check answers.
#[must_use]
pub fn csrf_failed() -> Problem {
    Problem::module(
        "web",
        "csrf-failed",
        StatusCode::FORBIDDEN,
        "CSRF check failed",
    )
}

/// Whether `method` is safe for the web session: `GET` and `HEAD`, which need no
/// CSRF check. Every other method does, `OPTIONS` and `TRACE` included.
pub(crate) fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD)
}

/// Whether a web-session request with `method` and `headers` comes from this
/// origin, as an unsafe one must. Checked before the session is looked up, so a
/// forged request does not touch it.
pub(crate) fn from_this_origin(method: &Method, headers: &HeaderMap, origin: &str) -> bool {
    is_safe(method) || same_origin(headers, origin)
}

/// Whether a request with `headers` comes from this origin: `Sec-Fetch-Site:
/// same-origin` or, from a browser without fetch metadata, an `Origin` equal to
/// `origin` (the origin of `server.public_url`).
#[must_use]
pub fn same_origin(headers: &HeaderMap, origin: &str) -> bool {
    match fetch_site(headers) {
        Some(site) => site == "same-origin",
        None => headers
            .get(http::header::ORIGIN)
            .is_some_and(|sent| sent.as_bytes() == origin.as_bytes()),
    }
}

/// Whether an unsafe web-session request carries `credential`'s CSRF token.
pub(crate) fn carries_token(
    method: &Method,
    headers: &HeaderMap,
    credential: &WebCredential,
) -> bool {
    is_safe(method) || carries_csrf_token(headers, credential.csrf_token())
}

/// Whether `headers` carry `expected`, a session's non-empty CSRF token, in
/// `X-Stube-CSRF`; compared in constant time.
#[must_use]
pub fn carries_csrf_token(headers: &HeaderMap, expected: &str) -> bool {
    let expected = expected.as_bytes();
    !expected.is_empty()
        && headers
            .get(CSRF_HEADER)
            .is_some_and(|sent| bool::from(sent.as_bytes().ct_eq(expected)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::Router;
    use axum::routing::post;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{Principal, RouteSpec};

    use super::*;
    use crate::RouteTable;
    use crate::testing::{
        FakeWebSessions, TestModule, WEB_COOKIE, WEB_ORIGIN, binding, contributions, ctx,
        rate_limits, send, web_verifiers,
    };

    const COOKIE: (&str, &str) = WEB_COOKIE;
    const TOKEN: (&str, &str) = ("x-stube-csrf", "csrf-1");
    const SAME_ORIGIN: (&str, &str) = ("sec-fetch-site", "same-origin");

    /// An app whose `POST /api/files/v1/notes` counts its runs.
    fn app() -> (Router, Arc<AtomicUsize>, FakeWebSessions) {
        let runs = Arc::new(AtomicUsize::new(0));
        let counted = runs.clone();
        let files = TestModule::new("files", move |c| {
            let counted = counted.clone();
            c.add(RouteSpec::new(
                1,
                Method::POST,
                "/notes",
                post(move |principal: Principal| {
                    counted.fetch_add(1, Ordering::SeqCst);
                    async move { principal.token_id().as_str().to_owned() }
                }),
                Operation::new(),
            ));
        });
        let (verifiers, sessions) = web_verifiers();
        let app = crate::with_error_rendering(
            RouteTable::build(&contributions(vec![files]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &binding(),
                    &rate_limits(),
                    &crate::testing::idempotency(),
                ),
        );
        (app, runs, sessions)
    }

    async fn post_notes(app: &Router, headers: &[(&str, &str)]) -> (StatusCode, String) {
        let (status, _, body) = send(app.clone(), "POST", "/api/files/v1/notes", headers).await;
        (status, body)
    }

    fn assert_csrf_failed((status, body): &(StatusCode, String)) {
        assert_eq!(*status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("urn:stube:problem:web:csrf-failed"), "{body}");
    }

    #[tokio::test]
    async fn missing_header_is_403_csrf_failed() {
        let (app, runs, _) = app();
        assert_csrf_failed(&post_notes(&app, &[COOKIE, SAME_ORIGIN]).await);
        // A wrong or empty token fails the same way.
        for token in ["csrf-2", "", "csrf-1 "] {
            let answer = post_notes(&app, &[COOKIE, SAME_ORIGIN, ("x-stube-csrf", token)]).await;
            assert_csrf_failed(&answer);
        }
        assert_eq!(runs.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn wrong_origin_without_fetch_metadata_is_403() {
        let (app, runs, sessions) = app();
        for origin in [
            None,
            Some("https://evil.example"),
            Some("https://files.home.example"),
            Some("http://home.example"),
            Some("null"),
        ] {
            let mut headers = vec![COOKIE, TOKEN];
            if let Some(origin) = origin {
                headers.push(("origin", origin));
            }
            assert_csrf_failed(&post_notes(&app, &headers).await);
        }
        assert_eq!(runs.load(Ordering::SeqCst), 0);
        // A forged request never reaches the session store.
        assert_eq!(sessions.seen(), Vec::<(String, String)>::new());

        let answer = post_notes(&app, &[COOKIE, TOKEN, ("origin", WEB_ORIGIN)]).await;
        assert_eq!(answer, (StatusCode::OK, "tok-web".to_owned()));
    }

    #[test]
    fn only_get_and_head_skip_the_check() {
        for method in [Method::GET, Method::HEAD] {
            assert!(is_safe(&method), "{method}");
        }
        for method in [Method::OPTIONS, Method::TRACE, Method::POST, Method::DELETE] {
            assert!(!is_safe(&method), "{method}");
        }
    }

    #[tokio::test]
    async fn valid_token_passes() {
        let (app, runs, _) = app();
        let answer = post_notes(&app, &[COOKIE, SAME_ORIGIN, TOKEN]).await;
        assert_eq!(answer, (StatusCode::OK, "tok-web".to_owned()));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn bearer_requests_skip_csrf() {
        let (app, runs, _) = app();
        let answer = post_notes(
            &app,
            &[
                COOKIE,
                ("authorization", "Bearer good"),
                ("origin", "https://evil.example"),
            ],
        )
        .await;
        assert_eq!(answer, (StatusCode::OK, "tok-1".to_owned()));
        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }
}
