//! Request body limits and time limits (design §3, layers 8 and 15).
//!
//! The body limit runs right after the route lookup: a `Content-Length` above the
//! route's limit is `413` before any credential is checked or any byte is read, and
//! every other body is counted as it is read, so a chunked body is cut off once it
//! passes the limit. Nothing is buffered here; streaming routes read their bodies as
//! they arrive. The timeout runs innermost and drops the handler's future when the
//! route's time is up; streaming routes have none.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Request};
use axum::middleware::{self, Next};
use axum::response::Response;
use http::header::CONTENT_LENGTH;
use http_body_util::{BodyExt, LengthLimitError, Limited};
use stube_sdk::{CoreProblem, Problem};

use crate::errors::rejection;
use crate::table::RouteEntry;

/// Puts the timeout layer around `routes`, innermost. The route lookup layer must wrap
/// the result: it reads the route's entry.
pub(crate) fn with_timeout(routes: Router) -> Router {
    routes
        // The route's own limit replaces axum's 2 MiB default for its extractors.
        .layer(DefaultBodyLimit::disable())
        .layer(middleware::from_fn(timeout))
}

/// Puts the body limit layer around `routes`, before any credential is checked. The
/// route lookup layer must wrap the result: it reads the route's entry.
pub(crate) fn with_body_limit(routes: Router) -> Router {
    routes.layer(middleware::from_fn(body_limit))
}

/// The route's entry, which the lookup layer stored; without one the request fails
/// closed.
pub(crate) fn entry(request: &Request) -> Result<Arc<RouteEntry>, Response> {
    request
        .extensions()
        .get::<Arc<RouteEntry>>()
        .cloned()
        .ok_or_else(|| {
            tracing::error!(path = request.uri().path(), "no route entry for a limit");
            rejection(Problem::core(CoreProblem::Internal))
        })
}

fn too_large() -> Response {
    rejection(Problem::core(CoreProblem::PayloadTooLarge))
}

async fn body_limit(request: Request, next: Next) -> Response {
    let limit = match entry(&request) {
        Ok(entry) => entry.meta.body_limit,
        Err(response) => return response,
    };
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > limit as u64) {
        return too_large();
    }
    // Whatever the handler makes of the read error (axum's extractors answer 413,
    // a hand-rolled reader may answer 500), the client learns the real reason.
    let exceeded = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&exceeded);
    let request = request.map(|body| {
        Body::new(Limited::new(body, limit).map_err(move |error| {
            if error.is::<LengthLimitError>() {
                flag.store(true, Ordering::Relaxed);
            }
            error
        }))
    });
    let response = next.run(request).await;
    if exceeded.load(Ordering::Relaxed) {
        return too_large();
    }
    response
}

async fn timeout(request: Request, next: Next) -> Response {
    let meta = match entry(&request) {
        Ok(entry) => entry,
        Err(response) => return response,
    };
    if meta.meta.streaming {
        return next.run(request).await;
    }
    // The template, never the path: paths can name private files.
    let route = request
        .extensions()
        .get::<axum::extract::MatchedPath>()
        .map(|matched| matched.as_str().to_owned());
    if let Ok(response) = tokio::time::timeout(meta.meta.timeout, next.run(request)).await {
        response
    } else {
        tracing::error!(?route, timeout = ?meta.meta.timeout, "request timed out");
        rejection(Problem::core(CoreProblem::Internal))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::time::Duration;

    use axum::body::Bytes;
    use axum::routing::{get, post, put};
    use http::{Method, StatusCode};
    use http_body_util::channel::Channel;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{RouteMeta, RouteSpec};

    use super::*;
    use crate::RouteTable;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx, send, send_body,
    };

    static CALLS: AtomicUsize = AtomicUsize::new(0);

    fn app() -> Router {
        app_with(&crate::testing::verifiers())
    }

    fn app_with(verifiers: &crate::Verifiers) -> Router {
        let files = TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::POST,
                "/json",
                post(|stube_sdk::http::Json(v): stube_sdk::http::Json<serde_json::Value>| async move {
                    CALLS.fetch_add(1, Ordering::SeqCst);
                    v.to_string()
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/raw",
                // A reader that hides the cause of a failed read.
                post(|body: Body| async move {
                    match body.collect().await {
                        Ok(_) => StatusCode::OK,
                        Err(_) => StatusCode::INTERNAL_SERVER_ERROR,
                    }
                }),
                Operation::new(),
            ))
            .add(
                RouteSpec::new(
                    1,
                    Method::PUT,
                    "/blobs",
                    // Answers after the first chunk, while the client still sends.
                    put(|mut body: Body| async move {
                        let first = body.frame().await.unwrap().unwrap();
                        format!("first {}", first.into_data().unwrap().len())
                    }),
                    Operation::new(),
                )
                .with_meta(RouteMeta::rest(&Method::PUT).streaming()),
            )
            .add(RouteSpec::new(
                1,
                Method::GET,
                "/slow",
                get(|| async {
                    let _guard = DropFlag;
                    tokio::time::sleep(Duration::from_secs(31)).await;
                    "done"
                }),
                Operation::new(),
            ))
            .add(
                RouteSpec::new(
                    1,
                    Method::GET,
                    "/feed",
                    get(|| async {
                        tokio::time::sleep(Duration::from_secs(3600)).await;
                        "still here"
                    }),
                    Operation::new(),
                )
                .with_meta(RouteMeta::rest(&Method::GET).streaming()),
            );
        });
        RouteTable::build(&contributions(vec![files]).unwrap())
            .unwrap()
            .router(
                &ctx,
                verifiers,
                &crate::testing::binding(),
                &crate::testing::rate_limits(),
                &crate::testing::idempotency(),
            )
    }

    static DROPPED: AtomicBool = AtomicBool::new(false);

    struct DropFlag;

    impl Drop for DropFlag {
        fn drop(&mut self) {
            DROPPED.store(true, Ordering::SeqCst);
        }
    }

    const MIB: usize = 1024 * 1024;

    fn problem_type(body: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(body).unwrap();
        value["type"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn oversized_content_length_is_413_before_verifier_call() {
        let before = CALLS.load(Ordering::SeqCst);
        let verifier_calls = Arc::new(AtomicUsize::new(0));
        let verifiers = crate::Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default().counting(Arc::clone(&verifier_calls)),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        // The declared length alone decides: the body is never read.
        let (sender, body) = Channel::<Bytes, std::convert::Infallible>::new(1);
        let length = (2 * MIB).to_string();
        let headers = [
            ("content-type", "application/json"),
            ("content-length", length.as_str()),
            ("authorization", "Bearer token"),
        ];
        let (status, _, body) = send_body(
            app_with(&verifiers),
            "POST",
            "/api/files/v1/json",
            &headers,
            Body::new(body),
        )
        .await;
        drop(sender);
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(problem_type(&body), "urn:stube:problem:payload-too-large");
        assert_eq!(
            CALLS.load(Ordering::SeqCst),
            before,
            "the handler never ran"
        );
        assert_eq!(verifier_calls.load(Ordering::SeqCst), 0, "nor the verifier");
    }

    async fn chunked(app: Router, path: &str, chunks: usize) -> (StatusCode, String) {
        let (mut sender, body) = Channel::<Bytes, std::convert::Infallible>::new(4);
        tokio::spawn(async move {
            for _ in 0..chunks {
                if sender
                    .send_data(Bytes::from(vec![b' '; 64 * 1024]))
                    .await
                    .is_err()
                {
                    break;
                }
            }
        });
        let headers = [("content-type", "application/json")];
        let (status, _, body) = send_body(app, "POST", path, &headers, Body::new(body)).await;
        (status, body)
    }

    #[tokio::test]
    async fn oversized_chunked_body_is_413() {
        for path in ["/api/files/v1/json", "/api/files/v1/raw"] {
            // 17 chunks of 64 KiB: one past 1 MiB.
            let (status, body) = chunked(app(), path, 17).await;
            assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{path}");
            assert_eq!(problem_type(&body), "urn:stube:problem:payload-too-large");
        }
        let (status, _) = chunked(app(), "/api/files/v1/raw", 16).await;
        assert_eq!(status, StatusCode::OK, "exactly 1 MiB is accepted");
    }

    #[tokio::test]
    async fn streaming_route_is_not_buffered() {
        let (mut sender, body) = Channel::<Bytes, std::convert::Infallible>::new(1);
        sender.send_data(Bytes::from_static(b"abc")).await.unwrap();
        // The sender stays open: a buffering layer would wait for the end forever.
        let response = tokio::time::timeout(
            Duration::from_secs(5),
            send_body(app(), "PUT", "/api/files/v1/blobs", &[], Body::new(body)),
        )
        .await
        .expect("the handler answered before the body ended");
        assert_eq!(
            (response.0, response.2.as_str()),
            (StatusCode::OK, "first 3")
        );
        drop(sender);
    }

    #[tokio::test]
    async fn protocol_413_has_an_empty_body() {
        let calendar = TestModule::new("calendar", |c| {
            c.add(stube_sdk::ProtocolSpec::new(
                "/dav/calendar/{*path}",
                axum::routing::any(|| async { "dav" }),
            ));
        });
        let app = crate::with_error_rendering(
            RouteTable::build(&contributions(vec![calendar]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &crate::testing::verifiers(),
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &crate::testing::idempotency(),
                ),
        );
        let length = (2 * MIB).to_string();
        let headers = [("content-length", length.as_str())];
        let (status, headers, body) = send(app, "PUT", "/dav/calendar/a.ics", &headers).await;
        assert_eq!((status, body.as_str()), (StatusCode::PAYLOAD_TOO_LARGE, ""));
        assert!(headers.get(http::header::CONTENT_TYPE).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn slow_handler_times_out_with_500_internal() {
        let (status, _, body) = send(app(), "GET", "/api/files/v1/slow", &[]).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(problem_type(&body), "urn:stube:problem:internal");
        assert!(
            DROPPED.load(Ordering::SeqCst),
            "the handler's future is dropped"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn streaming_route_has_no_timeout() {
        let (status, _, body) = send(app(), "GET", "/api/files/v1/feed", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "still here"));
    }
}
