//! Scope checks (design §3, layer 10): an authenticated principal needs
//! `<owner>:read` or `<owner>:write`, as the route's metadata says, plus the route's
//! extra scopes such as `core:admin`. Missing scopes are `403 forbidden` with an
//! RFC 6750 `insufficient_scope` challenge naming them, before the handler runs. A
//! household-admin route reports `household-required` before checking `core:admin` for
//! an unbound principal.
//! Anonymous requests pass: whether a route serves them is its extractor's decision.

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use http::HeaderValue;
use http::header::WWW_AUTHENTICATE;
use stube_sdk::{CoreProblem, INSTANCE_ADMIN_SCOPE, Principal, Problem, ScopeLevel};

use crate::errors::rejection;
use crate::table::RouteEntry;

/// Puts the scope check around `routes`; the authentication layer must wrap the
/// result, and the route lookup layer that one.
pub(crate) fn with_scope_check(routes: Router) -> Router {
    routes.layer(middleware::from_fn(require_scope))
}

/// The scopes a request with `method` to the route of `entry` needs.
pub(crate) fn required(entry: &RouteEntry, method: &http::Method) -> Vec<String> {
    // An instance-admin route serves a principal whose token carries no household
    // scope, so only `instance:admin` (and the route's extra scopes) applies.
    if entry.instance_admin {
        return std::iter::once(INSTANCE_ADMIN_SCOPE.to_owned())
            .chain(entry.meta.extra_scopes.iter().cloned())
            .collect();
    }
    let level = match entry.meta.scope.resolve(method) {
        // Only the extra scopes; the handler checks the rest.
        ScopeLevel::ExtraOnly => None,
        ScopeLevel::Read => Some("read"),
        ScopeLevel::Submit => Some("submit"),
        // `resolve` never answers `ByMethod`; a newer level is treated as a write.
        _ => Some("write"),
    };
    level
        .map(|level| format!("{}:{level}", entry.owner))
        .into_iter()
        .chain(entry.meta.extra_scopes.iter().cloned())
        .collect()
}

async fn require_scope(request: Request, next: Next) -> Response {
    let Some(entry) = request.extensions().get::<Arc<RouteEntry>>() else {
        tracing::error!(route = ?crate::auth::template(&request), "no route entry for a scope check");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let Some(principal) = request.extensions().get::<Principal>() else {
        // An instance-admin route never serves an anonymous caller, whether its handler
        // extracts a principal or not.
        if entry.instance_admin {
            return crate::auth::challenge(false, None);
        }
        return next.run(request).await;
    };
    if !entry.instance_admin
        && principal.household_id().is_none()
        && entry
            .meta
            .extra_scopes
            .iter()
            .any(|scope| scope == "core:admin")
    {
        return rejection(Problem::core(CoreProblem::HouseholdRequired));
    }
    let missing: Vec<String> = required(entry, request.method())
        .into_iter()
        .filter(|scope| !principal.scopes().has(scope))
        .collect();
    if missing.is_empty() {
        return next.run(request).await;
    }
    let challenge = format!(
        "Bearer error=\"insufficient_scope\", scope=\"{}\"",
        missing.join(" ")
    );
    if let Ok(value) = HeaderValue::from_str(&challenge) {
        rejection(Problem::core(CoreProblem::Forbidden).with_header(WWW_AUTHENTICATE, value))
    } else {
        // Startup validates scope names; one that is no header text is a bug.
        tracing::error!(?missing, "required scopes do not form a header");
        rejection(Problem::core(CoreProblem::Internal))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::{get, post};
    use http::{Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{RouteMeta, RouteSpec, ScopeLevel};

    use super::*;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx, send, user,
    };
    use crate::{RouteTable, Verifiers};

    /// Calls of the write handlers; the read handler's are not counted, so tests
    /// running in parallel do not disturb each other.
    static CALLS: AtomicUsize = AtomicUsize::new(0);

    fn modules() -> Vec<TestModule> {
        vec![
            TestModule::new("files", |c| {
                c.add(
                    RouteSpec::new(
                        1,
                        Method::POST,
                        "/submissions",
                        post(|| async { "received" }),
                        Operation::new(),
                    )
                    .with_meta(RouteMeta::rest(&Method::POST).with_scope(ScopeLevel::Submit)),
                );
                c.add(RouteSpec::new(
                    1,
                    Method::GET,
                    "/items",
                    get(|| async { "items" }),
                    Operation::new(),
                ))
                .add(RouteSpec::new(
                    1,
                    Method::POST,
                    "/items",
                    post(|| async {
                        CALLS.fetch_add(1, Ordering::SeqCst);
                        "created"
                    }),
                    Operation::new(),
                ));
            }),
            TestModule::new(stube_sdk::CORE_ID, |c| {
                c.add(
                    RouteSpec::new(
                        1,
                        Method::POST,
                        "/admin/thing",
                        post(|| async {
                            CALLS.fetch_add(1, Ordering::SeqCst);
                            "done"
                        }),
                        Operation::new(),
                    )
                    .with_meta(RouteMeta::rest(&Method::POST).with_extra_scope("core:admin")),
                )
                .add(
                    RouteSpec::new(
                        1,
                        Method::GET,
                        "/instance/thing",
                        get(|| async { "instance" }),
                        Operation::new(),
                    )
                    .with_meta(
                        RouteMeta::rest(&Method::GET)
                            .with_scope(ScopeLevel::ExtraOnly)
                            .with_extra_scope("instance:admin"),
                    ),
                );
            }),
        ]
    }

    fn app() -> Router {
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("submit", user("s", &["files:submit"]))
                    .accept("reader", user("r", &["files:read"]))
                    .accept("core", user("c", &["core:read", "core:write"]))
                    .accept("admin", user("a", &["openid", "instance:admin"])),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        RouteTable::build(&contributions(modules()).unwrap())
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &crate::testing::binding(),
                &crate::testing::rate_limits(),
                &crate::testing::idempotency(),
            )
    }

    #[tokio::test]
    async fn submit_scope_is_route_specific() {
        for (method, path, token, expected) in [
            ("POST", "submissions", "submit", StatusCode::OK),
            ("GET", "items", "submit", StatusCode::FORBIDDEN),
            ("POST", "items", "submit", StatusCode::FORBIDDEN),
            ("POST", "submissions", "reader", StatusCode::FORBIDDEN),
        ] {
            let (status, _, body) = send(
                app(),
                method,
                &format!("/api/files/v1/{path}"),
                &[
                    ("authorization", &format!("Bearer {token}")),
                    ("idempotency-key", r#""upload""#),
                ],
            )
            .await;
            assert_eq!(status, expected, "{body}");
        }
    }

    #[tokio::test]
    async fn post_with_only_read_scope_is_403_insufficient_scope() {
        let before = CALLS.load(Ordering::SeqCst);
        let (status, headers, body) = send(
            app(),
            "POST",
            "/api/files/v1/items",
            &[("authorization", "Bearer reader")],
        )
        .await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("urn:stube:problem:forbidden"), "{body}");
        assert_eq!(
            headers[WWW_AUTHENTICATE],
            "Bearer error=\"insufficient_scope\", scope=\"files:write\""
        );
        assert_eq!(CALLS.load(Ordering::SeqCst), before, "handler not called");
    }

    #[tokio::test]
    async fn admin_route_without_core_admin_is_403() {
        let (status, headers, body) = send(
            app(),
            "POST",
            "/api/v1/admin/thing",
            &[("authorization", "Bearer core")],
        )
        .await;

        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("urn:stube:problem:forbidden"), "{body}");
        assert_eq!(
            headers[WWW_AUTHENTICATE],
            "Bearer error=\"insufficient_scope\", scope=\"core:admin\""
        );
    }

    #[tokio::test]
    async fn extra_only_route_needs_only_its_extra_scopes() {
        let (status, _, body) = send(
            app(),
            "GET",
            "/api/v1/instance/thing",
            &[("authorization", "Bearer admin")],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "instance"));

        let (status, headers, _) = send(
            app(),
            "GET",
            "/api/v1/instance/thing",
            &[("authorization", "Bearer core")],
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            headers[WWW_AUTHENTICATE],
            "Bearer error=\"insufficient_scope\", scope=\"instance:admin\""
        );
    }

    #[tokio::test]
    async fn get_with_read_scope_reaches_handler() {
        let (status, _, body) = send(
            app(),
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer reader")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "items"));
    }
}
