//! The backend-for-frontend (design D16), as far as it works without identity's
//! authorization endpoint.
//!
//! There is no web-session store yet, so every request is signed out, and this fails
//! closed:
//!
//! - `GET /bff/session` answers the signed-out shape, `401 unauthenticated`, so the
//!   shell sends the browser to `/bff/login`.
//! - `GET /bff/login` answers a static `503` page saying sign-in is not available yet.
//!   It reads nothing from the request, so `return_to` is never reflected or followed.
//!
//! Group 13 replaces both handlers with the cookie lookup and the authorization flow.

use axum::Router;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE, REFERRER_POLICY};
use http::{HeaderMap, HeaderValue, StatusCode};
use stube_sdk::problem::{CoreProblem, Problem};

use crate::serve::base_headers;

const NO_STORE: HeaderValue = HeaderValue::from_static("no-store");

/// The placeholder sign-in page: no script, no style, no links out.
const LOGIN_UNAVAILABLE: &str = "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
<title>Sign-in unavailable</title>\n<h1>Sign-in is not available yet</h1>\n\
<p>This Stube server cannot sign you in to the web app yet.</p>\n</html>\n";

pub(crate) fn router() -> Router {
    Router::new()
        .route("/bff/session", get(session))
        .route("/bff/login", get(login))
}

/// `GET /bff/session`: always `401 unauthenticated` until web sessions exist.
async fn session() -> Response {
    let mut response = Problem::core(CoreProblem::Unauthenticated).into_response();
    let headers = response.headers_mut();
    base_headers(headers);
    // A session answer is per browser and must never be reused.
    headers.insert(CACHE_CONTROL, NO_STORE);
    response
}

/// `GET /bff/login`: a static page until the authorization flow exists.
async fn login() -> Response {
    let mut headers = HeaderMap::new();
    base_headers(&mut headers);
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    headers.insert(CACHE_CONTROL, NO_STORE);
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    );
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    (StatusCode::SERVICE_UNAVAILABLE, headers, LOGIN_UNAVAILABLE).into_response()
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;

    async fn get(path: &str, cookie: Option<&str>) -> (StatusCode, HeaderMap, Vec<u8>) {
        let mut request = http::Request::get(path);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        let response = router()
            .oneshot(request.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        (
            parts.status,
            parts.headers,
            body.collect().await.unwrap().to_bytes().to_vec(),
        )
    }

    #[tokio::test]
    async fn session_is_401_problem_without_a_valid_cookie() {
        for cookie in [
            None,
            Some("__Host-stube_web=forged"),
            Some("__Host-stube_session=x"),
        ] {
            let (status, headers, body) = get("/bff/session", cookie).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{cookie:?}");
            assert_eq!(headers["content-type"], "application/problem+json");
            assert_eq!(headers["cache-control"], "no-store");
            assert_eq!(headers["x-content-type-options"], "nosniff");
            assert_eq!(headers["cross-origin-resource-policy"], "same-origin");
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                problem["type"], "urn:stube:problem:unauthenticated",
                "{problem}"
            );
            // The signed-out shape carries nothing the shell could mistake for a session.
            assert!(problem.get("csrf_token").is_none() && problem.get("account_id").is_none());
        }
    }

    #[tokio::test]
    async fn login_is_unavailable_and_follows_no_return_target() {
        for path in [
            "/bff/login",
            "/bff/login?return_to=%2Fapp%2Ffiles",
            "/bff/login?return_to=https%3A%2F%2Fevil.example%2F",
            "/bff/login?return_to=%3Cscript%3Ealert(1)%3C%2Fscript%3E",
        ] {
            let (status, headers, body) = get(path, None).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{path}");
            assert!(headers.get("location").is_none(), "{path}");
            assert!(headers.get("set-cookie").is_none(), "{path}");
            assert_eq!(headers["cache-control"], "no-store");
            assert_eq!(headers["x-content-type-options"], "nosniff");
            assert!(
                headers["content-security-policy"]
                    .to_str()
                    .unwrap()
                    .starts_with("default-src 'none'")
            );
            assert_eq!(body, LOGIN_UNAVAILABLE.as_bytes(), "{path}");
        }
    }
}
