//! The route table (design §2): every REST and protocol route of every enabled module,
//! keyed by its full path template, with the metadata the pipeline enforces.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::routing::MethodRouter;
use stube_sdk::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator,
};
use stube_sdk::{
    AuthMethods, CORE_ID, CoreProblem, ErrorFormat, IdempotencyMode, ModuleCtx, Problem,
    ProtocolMethods, ProtocolSpec, RouteMeta, RouteSpec, Validators,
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

/// A path template with every parameter name dropped, so `/a/{id}` and `/a/{x}`, which
/// axum cannot mount side by side, compare equal.
fn shape(path: &str) -> String {
    path.split('/')
        .map(|segment| {
            if segment.starts_with("{*") {
                "{*}"
            } else if segment.starts_with('{') {
                "{}"
            } else {
                segment
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn error(
    module: &'static str,
    kind: &'static str,
    item: String,
    reason: &str,
) -> ContributionError {
    ContributionError {
        modules: vec![module],
        kind,
        item,
        reason: reason.to_owned(),
    }
}

/// Records `item` under `key`, or an error naming both modules when it is taken.
fn check_unique(
    seen: &mut BTreeMap<String, &'static str>,
    errors: &mut Vec<ContributionError>,
    kind: &'static str,
    key: String,
    module: &'static str,
) {
    if let Some(first) = seen.insert(key.clone(), module) {
        errors.push(ContributionError {
            modules: vec![first, module],
            kind,
            item: key,
            reason: "the route is registered twice".to_owned(),
        });
    }
}

/// `v<number>` names an API version, so it cannot be a module's path segment.
fn is_version(id: &str) -> bool {
    id.strip_prefix('v')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Why a route's metadata cannot work, if it cannot.
fn meta_problem(meta: &RouteMeta, kind: RouteKind) -> Option<&'static str> {
    let replayed = meta.idempotency != IdempotencyMode::None;
    match kind {
        _ if meta.streaming && replayed => {
            Some("a streaming route cannot be replayed by idempotency")
        }
        RouteKind::Rest if meta.error_format != ErrorFormat::Problem => {
            Some("REST routes render errors as problem documents")
        }
        RouteKind::Rest if meta.auth != AuthMethods::Bearer => {
            Some("REST routes accept bearer tokens only")
        }
        RouteKind::Protocol if meta.error_format != ErrorFormat::Raw => {
            Some("protocol routes render their own errors (raw)")
        }
        RouteKind::Protocol if replayed => Some("protocol routes have no idempotency"),
        _ => None,
    }
}

struct RestRouteValidator;

impl ContributionValidator for RestRouteValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let kind = <RouteSpec as Contribution>::KIND;
        let mut errors = Vec::new();
        let mut seen = BTreeMap::new();
        for (owner, spec) in all.get::<RouteSpec>() {
            let item = format!("{} {}", spec.method, rest_path(owner, spec));
            if is_version(owner) {
                errors.push(error(
                    owner,
                    kind,
                    item.clone(),
                    "a module id cannot be `v<number>`",
                ));
            }
            if !spec.path.starts_with('/') {
                errors.push(error(
                    owner,
                    kind,
                    item.clone(),
                    "the path must start with `/`",
                ));
            }
            if let Some(reason) = meta_problem(&spec.meta, RouteKind::Rest) {
                errors.push(error(owner, kind, item.clone(), reason));
            }
            let key = format!("{} {}", spec.method, shape(&rest_path(owner, spec)));
            check_unique(&mut seen, &mut errors, kind, key, owner);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

struct ProtocolRouteValidator;

impl ContributionValidator for ProtocolRouteValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let kind = <ProtocolSpec as Contribution>::KIND;
        let mut errors = Vec::new();
        let mut seen = BTreeMap::new();
        for (owner, spec) in all.get::<ProtocolSpec>() {
            let item = spec.path.to_owned();
            if !spec.path.starts_with(&format!("/dav/{owner}/")) {
                errors.push(error(
                    owner,
                    kind,
                    item.clone(),
                    "protocol routes must be under `/dav/<module>/`",
                ));
            }
            if matches!(&spec.methods, ProtocolMethods::Only(methods) if methods.is_empty()) {
                errors.push(error(owner, kind, item.clone(), "the method list is empty"));
            }
            if let Some(reason) = meta_problem(&spec.meta, RouteKind::Protocol) {
                errors.push(error(owner, kind, item.clone(), reason));
            }
            check_unique(&mut seen, &mut errors, kind, shape(spec.path), owner);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use axum::routing::{any, get, post};
    use http::Method;
    use http::StatusCode;
    use stube_sdk::openapi::openapi::path::Operation;

    use super::*;
    use stube_sdk::Registry;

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

    fn errors(modules: Vec<TestModule>) -> Vec<(Vec<&'static str>, String, String)> {
        contributions(modules)
            .unwrap_err()
            .into_iter()
            .map(|e| (e.modules, e.item, e.reason))
            .collect()
    }

    #[test]
    fn module_id_v2_fails_startup() {
        // The registry already refuses the id (core-foundation); the route validator
        // refuses it again for any owner that reaches it.
        let mut registry = Registry::default();
        assert!(
            registry
                .register(Box::new(TestModule::new("v2", |_| {})))
                .is_err()
        );
        assert!(is_version("v2") && !is_version("v") && !is_version("video"));
    }

    #[test]
    fn protocol_route_outside_dav_fails_startup() {
        let found = errors(vec![TestModule::new("calendar", |c| {
            c.add(ProtocolSpec::new("/caldav/{*path}", any(|| async {})))
                .add(ProtocolSpec::new("/dav/contacts/{*path}", any(|| async {})));
        })]);
        let items: Vec<_> = found
            .iter()
            .map(|(m, item, _)| (m.clone(), item.as_str()))
            .collect();
        assert_eq!(
            items,
            [
                (vec!["calendar"], "/caldav/{*path}"),
                (vec!["calendar"], "/dav/contacts/{*path}"),
            ]
        );
    }

    #[test]
    fn duplicate_route_fails_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            c.add(rest(1, Method::GET, "/folders/{id}", "a"))
                .add(rest(1, Method::GET, "/folders/{folder}", "b"))
                .add(rest(1, Method::POST, "/folders/{id}", "c"));
        })]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, ["files", "files"]);
        assert_eq!(found[0].1, "GET /api/files/v1/folders/{}");
    }

    #[test]
    fn raw_error_format_on_rest_route_fails_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            c.add(
                rest(1, Method::GET, "/raw", "x")
                    .with_meta(RouteMeta::rest(&Method::GET).with_error_format(ErrorFormat::Raw)),
            );
            c.add(
                ProtocolSpec::new("/dav/files/{*p}", any(|| async {}))
                    .with_meta(RouteMeta::protocol().with_error_format(ErrorFormat::Problem)),
            );
        })]);
        let mut reasons: Vec<_> = found
            .iter()
            .map(|(_, item, reason)| (item.as_str(), reason.as_str()))
            .collect();
        reasons.sort_unstable();
        assert_eq!(
            reasons,
            [
                (
                    "/dav/files/{*p}",
                    "protocol routes render their own errors (raw)"
                ),
                (
                    "GET /api/files/v1/raw",
                    "REST routes render errors as problem documents"
                ),
            ]
        );
    }

    #[test]
    fn streaming_route_with_replay_idempotency_fails_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            let mut meta = RouteMeta::rest(&Method::PUT).streaming();
            meta = meta.with_idempotency(IdempotencyMode::Replay);
            c.add(rest(1, Method::PUT, "/blobs/{id}", "x").with_meta(meta));
        })]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, "PUT /api/files/v1/blobs/{id}");
        assert_eq!(
            found[0].2,
            "a streaming route cannot be replayed by idempotency"
        );
    }
}
