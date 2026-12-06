//! The route table (design §2): every REST and protocol route of every enabled module,
//! keyed by its full path template, with the metadata the pipeline enforces.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::routing::MethodRouter;
use stube_sdk::contributions::{AllContributions, ContributionError, ContributionValidator};
use stube_sdk::{
    CORE_ID, CoreProblem, ModuleCtx, Problem, ProtocolMethods, ProtocolSpec, RouteMeta, RouteSpec,
    Validators,
};

/// Whether a route is a REST operation or a protocol endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    /// Under `/api/`, documented, problem errors.
    Rest,
    /// Under `/dav/<module>/`, any method, raw errors.
    Protocol,
}

/// One route's owner and metadata, as the pipeline's layers see it.
#[derive(Debug)]
pub struct RouteEntry {
    /// The module id, or `core`.
    pub owner: &'static str,
    /// REST or protocol.
    pub kind: RouteKind,
    /// What the pipeline enforces.
    pub meta: RouteMeta,
}

/// The methods registered on one path template.
#[derive(Debug, Default)]
struct PathRoutes {
    /// REST routes by method.
    methods: BTreeMap<String, Arc<RouteEntry>>,
    /// The protocol route on this path, with its accepted methods.
    protocol: Option<(ProtocolMethods, Arc<RouteEntry>)>,
}

/// A handler to mount, with the module whose context it runs in.
struct Mount {
    path: String,
    owner: &'static str,
    handler: MethodRouter<ModuleCtx>,
}

/// Every route of every enabled module, built once at startup.
pub struct RouteTable {
    paths: BTreeMap<String, PathRoutes>,
    mounts: Vec<Mount>,
}

impl std::fmt::Debug for RouteTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouteTable")
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}

/// The full path of a REST route: `/api/v<major><path>` for the core,
/// `/api/<owner>/v<major><path>` for a module.
fn rest_path(owner: &str, spec: &RouteSpec) -> String {
    if owner == CORE_ID {
        format!("/api/v{}{}", spec.major, spec.path)
    } else {
        format!("/api/{owner}/v{}{}", spec.major, spec.path)
    }
}

impl RouteTable {
    /// The table of `all`'s REST and protocol routes. `all` has passed the validators
    /// from [`register_validators`], so paths are well-formed and unique.
    #[must_use]
    pub fn build(all: &AllContributions) -> Self {
        let mut paths: BTreeMap<String, PathRoutes> = BTreeMap::new();
        let mut mounts = Vec::new();
        for (owner, spec) in all.get::<RouteSpec>() {
            let path = rest_path(owner, spec);
            let entry = Arc::new(RouteEntry {
                owner,
                kind: RouteKind::Rest,
                meta: spec.meta.clone(),
            });
            paths
                .entry(path.clone())
                .or_default()
                .methods
                .insert(spec.method.as_str().to_owned(), entry);
            mounts.push(Mount {
                path,
                owner,
                handler: spec.handler.clone(),
            });
        }
        for (owner, spec) in all.get::<ProtocolSpec>() {
            let entry = Arc::new(RouteEntry {
                owner,
                kind: RouteKind::Protocol,
                meta: spec.meta.clone(),
            });
            paths.entry(spec.path.to_owned()).or_default().protocol =
                Some((spec.methods.clone(), entry));
            mounts.push(Mount {
                path: spec.path.to_owned(),
                owner,
                handler: spec.handler.clone(),
            });
        }
        Self { paths, mounts }
    }

    /// The router serving every route, each handler with its module's context from
    /// `ctx_of`. Paths outside the table are `404 not-found`.
    pub fn router(&self, ctx_of: &dyn Fn(&'static str) -> ModuleCtx) -> Router {
        let mut by_path: BTreeMap<&str, MethodRouter> = BTreeMap::new();
        for mount in &self.mounts {
            let handler = mount.handler.clone().with_state(ctx_of(mount.owner));
            let merged = match by_path.remove(mount.path.as_str()) {
                Some(existing) => existing.merge(handler),
                None => handler,
            };
            by_path.insert(&mount.path, merged);
        }
        by_path
            .into_iter()
            .fold(Router::new(), |router, (path, handler)| {
                router.route(path, handler)
            })
            .fallback(|| async { Problem::core(CoreProblem::NotFound) })
    }
}

/// Registers the validators of the route contribution kinds.
///
/// # Panics
///
/// When called twice on the same `validators`, a startup wiring mistake.
pub fn register_validators(validators: &mut Validators) {
    let registered = validators
        .register::<RouteSpec>(Box::new(RestRouteValidator))
        .and_then(|()| validators.register::<ProtocolSpec>(Box::new(ProtocolRouteValidator)));
    assert!(registered.is_ok(), "route validators registered twice");
}

struct RestRouteValidator;

impl ContributionValidator for RestRouteValidator {
    fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

struct ProtocolRouteValidator;

impl ContributionValidator for ProtocolRouteValidator {
    fn validate(&self, _all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::{any, get, post};
    use http::Method;
    use http::StatusCode;
    use stube_sdk::openapi::openapi::path::Operation;

    use super::*;
    use crate::testing::{TestModule, contributions, ctx, send};

    fn rest(major: u16, method: Method, path: &'static str, body: &'static str) -> RouteSpec {
        let handler = match method {
            Method::POST => post(move || async move { body }),
            _ => get(move || async move { body }),
        };
        RouteSpec::new(major, method, path, handler, Operation::new())
    }

    fn app(modules: Vec<TestModule>) -> Router {
        RouteTable::build(&contributions(modules).unwrap()).router(&ctx)
    }

    #[tokio::test]
    async fn module_route_is_mounted_under_module_prefix() {
        let app = app(vec![
            TestModule::new("core", |c| {
                c.add(rest(1, Method::GET, "/household", "core household"));
            }),
            TestModule::new("files", |c| {
                c.add(rest(1, Method::GET, "/folders/{id}", "folder"))
                    .add(rest(1, Method::POST, "/folders/{id}", "created"));
            }),
        ]);

        let (status, _, body) = send(app.clone(), "GET", "/api/files/v1/folders/x", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "folder"));
        let (status, _, body) = send(app.clone(), "POST", "/api/files/v1/folders/x", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "created"));
        let (status, _, body) = send(app.clone(), "GET", "/api/v1/household", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "core household"));
        let (status, _, _) = send(app, "GET", "/folders/x", &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn module_v2_routes_mount_beside_v1() {
        let app = app(vec![TestModule::new("files", |c| {
            c.add(rest(1, Method::GET, "/folders", "v1")).add(rest(
                2,
                Method::GET,
                "/folders",
                "v2",
            ));
        })]);

        let (_, _, body) = send(app.clone(), "GET", "/api/files/v1/folders", &[]).await;
        assert_eq!(body, "v1");
        let (_, _, body) = send(app, "GET", "/api/files/v2/folders", &[]).await;
        assert_eq!(body, "v2");
    }

    #[tokio::test]
    async fn unknown_api_path_is_404_problem() {
        let app = app(vec![TestModule::new("files", |c| {
            c.add(rest(1, Method::GET, "/folders", "v1"));
        })]);

        for path in ["/api/files/v1/nope", "/api/photos/v1/folders", "/api/v1/x"] {
            let (status, headers, body) = send(app.clone(), "GET", path, &[]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(headers["content-type"], "application/problem+json");
            assert!(body.contains("urn:stube:problem:not-found"), "{path}");
        }
    }

    #[tokio::test]
    async fn propfind_reaches_protocol_handler() {
        let app = app(vec![TestModule::new("calendar", |c| {
            c.add(ProtocolSpec::new(
                "/dav/calendar/{*path}",
                any(|method: Method| async move { method.to_string() }),
            ));
        })]);

        let (status, _, body) = send(app, "PROPFIND", "/dav/calendar/alice/home", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "PROPFIND"));
    }
}
