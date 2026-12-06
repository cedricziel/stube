//! The route lookup layer (design §3, layer 6): after routing, find the matched path's
//! entry for the request's method and hand it to the later layers. Fail closed: a known
//! path with an unregistered method is `405` with `Allow`, a matched path without an
//! entry is `500`, and in both cases the handler never runs.
//!
//! Also the well-known redirects (R54): a claimed `/.well-known/<name>` answers `GET`,
//! `HEAD` and `PROPFIND` with `301` to the claimed protocol path (RFC 6764 §5).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{MatchedPath, Request, State};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use http::header::{ALLOW, LOCATION};
use http::{HeaderValue, Method, StatusCode};
use stube_sdk::{CoreProblem, Problem, ProtocolMethods};

use crate::errors::rejection;
use crate::table::RouteEntry;

/// The routes registered on one path template.
#[derive(Debug, Clone, Default)]
pub(crate) struct PathMeta {
    /// REST routes by method.
    pub(crate) methods: BTreeMap<String, Arc<RouteEntry>>,
    /// The protocol route on this path, with its accepted methods.
    pub(crate) protocol: Option<(ProtocolMethods, Arc<RouteEntry>)>,
}

/// Every path template's routes.
pub(crate) type Paths = Arc<BTreeMap<String, PathMeta>>;

impl PathMeta {
    /// The entry serving `method`, or the methods this path allows (`None` when the
    /// route's method list has a form this gateway does not know). `HEAD` is served by
    /// a `GET` route, as axum does.
    fn entry(&self, method: &Method) -> Result<Arc<RouteEntry>, Option<Vec<String>>> {
        let head_as_get = |name: &str| *method == Method::HEAD && name == "GET";
        if let Some((methods, entry)) = &self.protocol {
            return match methods {
                ProtocolMethods::Any => Ok(Arc::clone(entry)),
                ProtocolMethods::Only(list)
                    if list.iter().any(|m| m == method || head_as_get(m.as_str())) =>
                {
                    Ok(Arc::clone(entry))
                }
                ProtocolMethods::Only(list) => {
                    Err(Some(with_head(list.iter().map(Method::as_str))))
                }
                // `ProtocolMethods` is non-exhaustive: a newer SDK form is a wiring
                // mistake until the gateway learns it.
                _ => Err(None),
            };
        }
        self.methods
            .get(method.as_str())
            .or_else(|| self.methods.get("GET").filter(|_| *method == Method::HEAD))
            .cloned()
            .ok_or_else(|| Some(with_head(self.methods.keys().map(String::as_str))))
    }
}

/// `methods`, with `HEAD` after `GET` when `GET` is allowed and `HEAD` is not listed.
fn with_head<'a>(methods: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut allow: Vec<String> = Vec::new();
    let methods: Vec<&str> = methods.collect();
    for method in &methods {
        allow.push((*method).to_owned());
        if *method == "GET" && !methods.contains(&"HEAD") {
            allow.push("HEAD".to_owned());
        }
    }
    allow
}

/// Puts the lookup layer in front of every route of `router`.
pub(crate) fn with_lookup(router: Router, paths: Paths) -> Router {
    router.layer(middleware::from_fn_with_state(paths, lookup))
}

/// Runs [`route`] and puts the matched template on the response too, for a host that
/// mounts the router behind a fallback, whose own layers see no `MatchedPath`.
async fn lookup(paths: State<Paths>, request: Request, next: Next) -> Response {
    let template = request.extensions().get::<MatchedPath>().cloned();
    let mut response = route(paths, request, next).await;
    if let Some(template) = template {
        response.extensions_mut().insert(template);
    }
    response
}

async fn route(State(paths): State<Paths>, mut request: Request, next: Next) -> Response {
    let matched = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|matched| paths.get(matched.as_str()));
    let Some(routes) = matched else {
        // A route without metadata is a wiring mistake in the server, never a client's.
        tracing::error!(path = request.uri().path(), "matched route has no metadata");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    match routes.entry(request.method()) {
        Ok(entry) => {
            let format = entry.meta.error_format;
            request.extensions_mut().insert(entry);
            crate::errors::stamp(next.run(request).await, format)
        }
        Err(Some(allow)) => {
            if let Ok(header) = HeaderValue::from_str(&allow.join(", ")) {
                rejection(Problem::core(CoreProblem::MethodNotAllowed).with_header(ALLOW, header))
            } else {
                tracing::error!(?allow, "route methods do not form an Allow header");
                rejection(Problem::core(CoreProblem::Internal))
            }
        }
        Err(None) => {
            tracing::error!(path = request.uri().path(), "unknown protocol method list");
            rejection(Problem::core(CoreProblem::Internal))
        }
    }
}

/// The well-known redirects for `claims` (`(name, target)`).
pub(crate) fn well_known_routes(claims: &[(&'static str, &'static str)]) -> Router {
    claims
        .iter()
        .fold(Router::new(), |router, &(name, target)| {
            router.route(
                &format!("/.well-known/{name}"),
                any(move |method: Method| async move { redirect(&method, target) }),
            )
        })
}

fn redirect(method: &Method, target: &'static str) -> Response {
    if [Method::GET, Method::HEAD].contains(method) || method.as_str() == "PROPFIND" {
        (
            StatusCode::MOVED_PERMANENTLY,
            [(LOCATION, HeaderValue::from_static(target))],
        )
            .into_response()
    } else {
        Problem::core(CoreProblem::MethodNotAllowed)
            .with_header(ALLOW, HeaderValue::from_static("GET, HEAD, PROPFIND"))
            .into_response()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::routing::get;
    use http::StatusCode;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{ProtocolSpec, RouteMeta, RouteSpec, WellKnownClaim};

    use tower::ServiceExt;

    use super::*;
    use crate::RouteTable;
    use crate::testing::{AUTH, TestModule, contributions, ctx, send};

    fn files() -> TestModule {
        TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/folders/{id}",
                get(|| async { "folder" }),
                Operation::new(),
            ));
        })
    }

    fn app(modules: Vec<TestModule>) -> Router {
        RouteTable::build(&contributions(modules).unwrap())
            .unwrap()
            .router(
                &ctx,
                &crate::testing::verifiers(),
                &crate::testing::binding(),
                &crate::testing::rate_limits(),
                &crate::testing::idempotency(),
            )
    }

    #[tokio::test]
    async fn matched_route_without_metadata_is_500_and_handler_not_called() {
        static CALLED: AtomicBool = AtomicBool::new(false);
        let unregistered = Router::new().route(
            "/api/files/v1/ghost",
            get(|| async {
                CALLED.store(true, Ordering::SeqCst);
                "ghost"
            }),
        );
        let app = with_lookup(unregistered, Arc::new(BTreeMap::new()));

        let (status, _, body) = send(app, "GET", "/api/files/v1/ghost", &[]).await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(body.contains("urn:stube:problem:internal"), "{body}");
        assert!(!CALLED.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn known_path_with_unregistered_method_is_405_with_allow() {
        let app = app(vec![files()]);

        let (status, headers, body) =
            send(app.clone(), "PUT", "/api/files/v1/folders/x", &[]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(headers[ALLOW], "GET, HEAD");
        assert!(body.contains("urn:stube:problem:method-not-allowed"));

        let (status, _, body) = send(app.clone(), "GET", "/api/files/v1/folders/x", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "folder"));
        let (status, _, _) = send(app, "HEAD", "/api/files/v1/folders/x", &[]).await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn response_carries_the_matched_template() {
        let response = app(vec![files()])
            .oneshot(
                Request::get("/api/files/v1/folders/x")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let template = response.extensions().get::<MatchedPath>().unwrap();
        assert_eq!(template.as_str(), "/api/files/v1/folders/{id}");
    }

    #[tokio::test]
    async fn protocol_method_list_is_enforced() {
        let app = app(vec![TestModule::new("calendar", |c| {
            c.add(
                ProtocolSpec::new("/dav/calendar/{*path}", any(|| async { "dav" }))
                    .with_methods([Method::from_bytes(b"PROPFIND").unwrap(), Method::GET])
                    .with_meta(RouteMeta::protocol()),
            );
        })]);

        let (status, _, body) = send(app.clone(), "PROPFIND", "/dav/calendar/a", &[AUTH]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "dav"));
        let (status, headers, _) = send(app, "DELETE", "/dav/calendar/a", &[AUTH]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(headers[ALLOW], "PROPFIND, GET, HEAD");
    }

    #[tokio::test]
    async fn route_entry_reaches_the_handler() {
        let app = app(vec![TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/owner",
                get(
                    |axum::Extension(entry): axum::Extension<Arc<RouteEntry>>| async move {
                        entry.owner
                    },
                ),
                Operation::new(),
            ));
        })]);
        let (_, _, body) = send(app, "GET", "/api/files/v1/owner", &[]).await;
        assert_eq!(body, "files");
    }

    fn calendar_claims_caldav() -> TestModule {
        TestModule::new("calendar", |c| {
            c.add(WellKnownClaim::new("caldav", "/dav/calendar/"))
                .add(ProtocolSpec::new(
                    "/dav/calendar/",
                    any(|| async { "root" }),
                ))
                .add(ProtocolSpec::new(
                    "/dav/calendar/{*path}",
                    any(|| async { "dav" }),
                ));
        })
    }

    #[test]
    fn claim_without_a_serving_protocol_route_fails_startup() {
        let all = contributions(vec![TestModule::new("calendar", |c| {
            c.add(WellKnownClaim::new("caldav", "/dav/calendar/"))
                .add(ProtocolSpec::new(
                    "/dav/calendar/{*path}",
                    any(|| async { "dav" }),
                ));
        })])
        .unwrap();
        let errors = RouteTable::build(&all).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].item, "caldav");
    }

    #[tokio::test]
    async fn propfind_well_known_caldav_redirects_301() {
        let app = app(vec![calendar_claims_caldav()]);

        for method in ["PROPFIND", "GET", "HEAD"] {
            let (status, headers, _) = send(app.clone(), method, "/.well-known/caldav", &[]).await;
            assert_eq!(status, StatusCode::MOVED_PERMANENTLY, "{method}");
            assert_eq!(headers[LOCATION], "/dav/calendar/", "{method}");
        }
        let (status, _, _) = send(app.clone(), "DELETE", "/.well-known/caldav", &[]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        let (status, _, body) = send(app, "PROPFIND", "/dav/calendar/", &[AUTH]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "root"));
    }

    #[tokio::test]
    async fn unclaimed_well_known_is_404() {
        let app = app(vec![calendar_claims_caldav()]);

        let (status, _, body) = send(app, "GET", "/.well-known/carddav", &[]).await;

        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(body.contains("urn:stube:problem:not-found"));
    }
}
