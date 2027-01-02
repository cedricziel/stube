//! Error rendering (design §3, layer 5; §4): every error leaves in its route's format.
//!
//! On `Problem` routes (everything under `/api/`), a problem document passes unchanged
//! and any other status of 400 and above loses its body to the problem for its status:
//! a 5xx becomes `internal` without detail, so a leaked SQL error or panic message
//! never reaches the client. On `Raw` routes (`/dav/`), the handler's own errors pass
//! unchanged, even problem documents, and the pipeline's rejections keep their status
//! and headers with an empty body. Other paths (health, discovery, OAuth endpoints) answer in their own formats.
//! The page of a guest's failed download ([`OwnPage`]) passes unchanged.
//! Panics become `500` in the route's format, and the server keeps serving.

use std::any::Any;

use axum::Router;
use axum::body::Body;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use http::HeaderMap;
use http::header::{
    CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_LANGUAGE, CONTENT_LENGTH, CONTENT_LOCATION,
    CONTENT_RANGE, CONTENT_TYPE, ETAG, LAST_MODIFIED,
};
use stube_sdk::problem::PROBLEM_JSON;
use stube_sdk::{CoreProblem, ErrorFormat, Problem};
use tower_http::catch_panic::CatchPanicLayer;

use crate::link_form::OwnPage;

/// Wraps `router` with error rendering and panic catching. Apply it outside the route
/// table's router and inside compression, so the bodies it reads are not encoded.
pub fn with_error_rendering(router: Router) -> Router {
    router
        .layer(CatchPanicLayer::custom(panic_response))
        .layer(middleware::from_fn(render))
        .layer(middleware::from_fn(|request: Request, next: Next| {
            stube_sdk::database::watch(next.run(request))
        }))
}

/// The panic message never reaches the client; the server's panic hook logs it.
fn panic_response(_panic: Box<dyn Any + Send + 'static>) -> Response {
    Problem::core(CoreProblem::Internal).into_response()
}

/// The format of a response the route table did not stamp (a fallback, a panic): the
/// route kind follows from the path, since startup validation pins REST routes to
/// `Problem` and protocol routes to `Raw`.
fn format_of_path(path: &str) -> Option<ErrorFormat> {
    if path.starts_with("/api/") {
        Some(ErrorFormat::Problem)
    } else if path.starts_with("/dav/") {
        Some(ErrorFormat::Raw)
    } else {
        None
    }
}

async fn render(request: Request, next: Next) -> Response {
    let by_path = format_of_path(request.uri().path());
    let response = next.run(request).await;
    if response.status().as_u16() < 400 || response.extensions().get::<OwnPage>().is_some() {
        return response;
    }
    let stamped = response.extensions().get::<ErrorFormat>().copied();
    // Unstamped responses (fallbacks, panics) come from the gateway too.
    let from_pipeline = stamped.is_none() || response.extensions().get::<Rejection>().is_some();
    match stamped.or(by_path) {
        Some(ErrorFormat::Problem) if !is_problem(response.headers()) => problem_for(response),
        Some(ErrorFormat::Raw) if from_pipeline && is_problem(response.headers()) => {
            empty_body(response)
        }
        _ => response,
    }
}

/// Whether the media type is `application/problem+json`, whatever its case and
/// parameters.
fn is_problem(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case(PROBLEM_JSON))
}

/// The headers that describe the dropped body, not the problem that replaces it.
const BODY_HEADERS: [http::HeaderName; 8] = [
    CONTENT_DISPOSITION,
    CONTENT_ENCODING,
    CONTENT_LANGUAGE,
    CONTENT_LENGTH,
    CONTENT_LOCATION,
    CONTENT_RANGE,
    ETAG,
    LAST_MODIFIED,
];

/// The problem for `response`'s status, keeping its other headers (`Allow`,
/// `Retry-After`, `WWW-Authenticate`).
fn problem_for(response: Response) -> Response {
    let (mut parts, _dropped) = response.into_parts();
    let problem = match parts.status.as_u16() {
        500.. => Problem::core(CoreProblem::Internal),
        400 => Problem::core(CoreProblem::Validation),
        401 => Problem::core(CoreProblem::Unauthenticated),
        403 => Problem::core(CoreProblem::Forbidden),
        404 => Problem::core(CoreProblem::NotFound),
        405 => Problem::core(CoreProblem::MethodNotAllowed),
        409 => Problem::core(CoreProblem::Conflict),
        412 => Problem::core(CoreProblem::PreconditionFailed),
        413 => Problem::core(CoreProblem::PayloadTooLarge),
        429 => Problem::core(CoreProblem::RateLimited),
        // No generic core type: `about:blank` with the status phrase (RFC 9457 §4.2.1).
        _ => Problem::standard(
            "about:blank",
            parts.status,
            parts.status.canonical_reason().unwrap_or("Error"),
        ),
    };
    let rendered = problem.into_response();
    for name in BODY_HEADERS {
        parts.headers.remove(name);
    }
    parts.headers.extend(rendered.headers().clone());
    parts.status = rendered.status();
    Response::from_parts(parts, rendered.into_body())
}

/// `response` without its problem body: protocol clients expect their protocol's
/// errors, so the pipeline sends only the status and headers.
fn empty_body(response: Response) -> Response {
    let (mut parts, _dropped) = response.into_parts();
    parts.headers.remove(CONTENT_TYPE);
    for name in BODY_HEADERS {
        parts.headers.remove(name);
    }
    Response::from_parts(parts, Body::empty())
}

/// Marks a response the pipeline produced, as opposed to a handler.
#[derive(Debug, Clone, Copy)]
struct Rejection;

/// The pipeline's rejection of a request with `problem`: on a `Raw` route only its
/// status and headers reach the client.
pub(crate) fn rejection(problem: Problem) -> Response {
    let mut response = problem.into_response();
    response.extensions_mut().insert(Rejection);
    response
}

/// Stamps responses of a route with its error format, for [`with_error_rendering`].
pub(crate) fn stamp(mut response: Response, format: ErrorFormat) -> Response {
    response.extensions_mut().insert(format);
    response
}

#[cfg(test)]
mod tests {
    use axum::routing::{any, get, post};
    use http::header::{ALLOW, RETRY_AFTER};
    use http::{Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{ProtocolSpec, RouteSpec};

    use super::*;
    use crate::RouteTable;
    use crate::testing::{AUTH, TestModule, contributions, ctx, send, send_body};

    fn rest(
        path: &'static str,
        handler: axum::routing::MethodRouter<stube_sdk::ModuleCtx>,
    ) -> RouteSpec {
        RouteSpec::new(1, Method::GET, path, handler, Operation::new())
    }

    fn app() -> Router {
        let files = TestModule::new("files", |c| {
            c.add(rest(
                "/leak",
                get(|| async {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "ERROR: relation \"core.secrets\" does not exist",
                    )
                }),
            ))
            .add(rest(
                "/bad",
                get(|| async {
                    (
                        StatusCode::BAD_REQUEST,
                        [(RETRY_AFTER, "5")],
                        "expected value at line 1",
                    )
                }),
            ))
            .add(rest(
                "/teapot",
                get(|| async { (StatusCode::IM_A_TEAPOT, "short and stout") }),
            ))
            .add(rest(
                "/gone",
                get(|| async {
                    (
                        StatusCode::NOT_FOUND,
                        [(CONTENT_ENCODING, "gzip"), (ETAG, "\"v1\"")],
                        "gzip bytes",
                    )
                }),
            ))
            .add(rest(
                "/own-problem",
                get(|| async {
                    (
                        StatusCode::BAD_REQUEST,
                        [(CONTENT_TYPE, "Application/Problem+JSON; charset=utf-8")],
                        r#"{"type":"urn:stube:problem:validation","errors":[{"pointer":"/a"}]}"#,
                    )
                }),
            ))
            .add(rest(
                "/refuses",
                get(|| async { (StatusCode::METHOD_NOT_ALLOWED, [(ALLOW, "POST")], "no") }),
            ))
            .add(rest(
                "/boom",
                get(|| async {
                    panic!("password=hunter2");
                }),
            ))
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/json",
                // axum's own extractor answers malformed JSON with a text body.
                post(|axum::Json(value): axum::Json<serde_json::Value>| async move {
                    value.to_string()
                }),
                Operation::new(),
            ));
        });
        let calendar = TestModule::new("calendar", |c| {
            c.add(
                ProtocolSpec::new(
                    "/dav/calendar/{*path}",
                    any(|method: Method| async move {
                        match method.as_str() {
                            "PUT" => (
                                StatusCode::FORBIDDEN,
                                [(CONTENT_TYPE, "application/xml")],
                                "<d:error xmlns:d=\"DAV:\"><d:need-privileges/></d:error>",
                            )
                                .into_response(),
                            "DELETE" => Problem::core(CoreProblem::Conflict).into_response(),
                            _ => panic!("dav panic"),
                        }
                    }),
                )
                .with_methods([Method::GET, Method::PUT, Method::DELETE]),
            );
        });
        let table = RouteTable::build(&contributions(vec![files, calendar]).unwrap()).unwrap();
        with_error_rendering(table.router(
            &ctx,
            &crate::testing::verifiers(),
            &crate::testing::binding(),
            &crate::testing::rate_limits(),
            &crate::testing::idempotency(),
        ))
    }

    fn problem_type(headers: &HeaderMap, body: &str) -> String {
        assert_eq!(headers[CONTENT_TYPE], PROBLEM_JSON, "{body}");
        let value: serde_json::Value = serde_json::from_str(body).unwrap();
        value["type"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn handler_500_text_body_becomes_internal_without_detail() {
        let (status, headers, body) = send(app(), "GET", "/api/files/v1/leak", &[]).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:internal");
        assert!(!body.contains("secrets"), "{body}");
        assert!(!body.contains("detail"), "{body}");
    }

    #[tokio::test]
    async fn handler_400_text_body_becomes_validation_problem() {
        let (status, headers, body) = send(app(), "GET", "/api/files/v1/bad", &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            problem_type(&headers, &body),
            "urn:stube:problem:validation"
        );
        assert!(!body.contains("line 1"), "{body}");
        assert_eq!(headers[RETRY_AFTER], "5", "other headers are kept");

        let (status, headers, body) = send(app(), "GET", "/api/files/v1/teapot", &[]).await;
        assert_eq!(status, StatusCode::IM_A_TEAPOT);
        assert_eq!(problem_type(&headers, &body), "about:blank");
        assert!(body.contains("I'm a teapot"), "{body}");
    }

    #[tokio::test]
    async fn replaced_body_takes_its_headers_along() {
        let (status, headers, body) = send(app(), "GET", "/api/files/v1/gone", &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:not-found");
        assert!(headers.get(CONTENT_ENCODING).is_none());
        assert!(headers.get(ETAG).is_none());
    }

    #[tokio::test]
    async fn problem_with_parameters_passes_unchanged() {
        let (status, _, body) = send(app(), "GET", "/api/files/v1/own-problem", &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.contains("/a"), "{body}");
    }

    #[tokio::test]
    async fn panic_returns_500_internal_without_message() {
        let app = app();
        let (status, headers, body) = send(app.clone(), "GET", "/api/files/v1/boom", &[]).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:internal");
        assert!(!body.contains("hunter2"), "{body}");

        let (status, _, _) = send(app, "GET", "/api/files/v1/teapot", &[]).await;
        assert_eq!(status, StatusCode::IM_A_TEAPOT, "the server keeps serving");
    }

    #[tokio::test]
    async fn wrong_method_returns_405_method_not_allowed_with_allow() {
        for (method, path, allow) in [
            ("DELETE", "/api/files/v1/leak", "GET, HEAD"),
            ("GET", "/api/files/v1/refuses", "POST"),
        ] {
            let (status, headers, body) = send(app(), method, path, &[]).await;
            assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
            assert_eq!(headers[ALLOW], allow);
            assert_eq!(
                problem_type(&headers, &body),
                "urn:stube:problem:method-not-allowed"
            );
        }
    }

    #[tokio::test]
    async fn malformed_json_is_validation_400() {
        let headers = [("content-type", "application/json")];
        let (status, headers, body) =
            send_body(app(), "POST", "/api/files/v1/json", &headers, "{nope").await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(
            problem_type(&headers, &body),
            "urn:stube:problem:validation"
        );
    }

    #[tokio::test]
    async fn raw_route_handler_error_passes_through() {
        let (status, headers, body) = send(app(), "PUT", "/dav/calendar/a.ics", &[AUTH]).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(headers[CONTENT_TYPE], "application/xml");
        assert!(body.contains("need-privileges"), "{body}");

        // Even a problem document, when the handler chose it.
        let (status, headers, body) = send(app(), "DELETE", "/dav/calendar/a.ics", &[AUTH]).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(problem_type(&headers, &body), "urn:stube:problem:conflict");
    }

    #[tokio::test]
    async fn raw_route_pipeline_error_has_empty_body() {
        let (status, headers, body) = send(app(), "PATCH", "/dav/calendar/a.ics", &[AUTH]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(headers[ALLOW], "GET, HEAD, PUT, DELETE");
        assert!(headers.get(CONTENT_TYPE).is_none());
        assert_eq!(body, "");

        let (status, headers, body) = send(app(), "GET", "/dav/calendar/a.ics", &[AUTH]).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(headers.get(CONTENT_TYPE).is_none());
        assert_eq!(body, "", "a protocol panic is bare too");

        let (status, _, body) = send(app(), "GET", "/dav/contacts/x", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, ""));
    }

    #[tokio::test]
    async fn other_paths_keep_their_error_format() {
        let app = with_error_rendering(Router::new().route(
            "/oauth/token",
            post(|| async {
                (
                    StatusCode::BAD_REQUEST,
                    [(CONTENT_TYPE, "application/json")],
                    r#"{"error":"invalid_grant"}"#,
                )
            }),
        ));
        let (status, _, body) = send(app, "POST", "/oauth/token", &[]).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert_eq!(body, r#"{"error":"invalid_grant"}"#);
    }
}
