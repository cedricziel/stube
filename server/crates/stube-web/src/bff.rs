//! The backend-for-frontend (design D16), as far as it works without identity's
//! authorization endpoint: `GET /bff/session` answers the signed-out shape.
//!
//! There is no web-session store yet, so every request is signed out. This fails closed:
//! the shell sees `401 unauthenticated` and sends the browser to `/bff/login`. Group 13
//! replaces the handler with the cookie lookup.

use axum::Router;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use http::header::{CACHE_CONTROL, HeaderValue};
use stube_sdk::problem::{CoreProblem, Problem};

pub(crate) fn router() -> Router {
    Router::new().route("/bff/session", get(session))
}

/// `GET /bff/session`: always `401 unauthenticated` until web sessions exist.
async fn session() -> Response {
    let mut response = Problem::core(CoreProblem::Unauthenticated).into_response();
    // A session answer is per browser and must never be reused.
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
mod tests {
    use http_body_util::BodyExt as _;
    use tower::ServiceExt as _;

    use super::*;

    async fn get(path: &str, cookie: Option<&str>) -> (http::StatusCode, http::HeaderMap, Vec<u8>) {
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
    async fn session_without_cookie_is_401_problem() {
        for cookie in [
            None,
            Some("__Host-stube_web=forged"),
            Some("__Host-stube_session=x"),
        ] {
            let (status, headers, body) = get("/bff/session", cookie).await;
            assert_eq!(status, http::StatusCode::UNAUTHORIZED, "{cookie:?}");
            assert_eq!(headers["content-type"], "application/problem+json");
            assert_eq!(headers["cache-control"], "no-store");
            let problem: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                problem["type"], "urn:stube:problem:unauthenticated",
                "{problem}"
            );
            // The signed-out shape carries nothing the shell could mistake for a session.
            assert!(problem.get("csrf_token").is_none() && problem.get("account_id").is_none());
        }
    }
}
