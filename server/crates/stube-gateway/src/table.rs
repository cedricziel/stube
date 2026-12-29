//! The route table (design §2): every REST and protocol route of every enabled module,
//! keyed by its full path template, with the metadata the pipeline enforces.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::routing::{MethodFilter, MethodRouter, on_service};
use stube_sdk::contributions::{
    AllContributions, Contribution, ContributionError, ContributionValidator,
};
use stube_sdk::openapi::openapi::Components;
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::{
    AuthMethods, CORE_ID, CoreProblem, ErrorFormat, Idempotency, IdempotencyMode, ModuleCtx,
    Problem, ProtocolMethods, ProtocolSpec, RouteMeta, RouteSpec, ScopeLevel, Validators,
    WellKnownClaim,
};

use crate::auth::{Verifiers, with_authentication};
use crate::deprecation::with_deprecation;
use crate::household::{HouseholdBinding, with_household_binding};
use crate::idempotency::with_idempotency;
use crate::limits::{with_body_limit, with_timeout};
use crate::link_form::with_link_form;
use crate::lookup::{PathMeta, Paths, well_known_routes, with_lookup};
use crate::ratelimit::{RateLimits, with_ip_limit, with_principal_limit};
use crate::scope::with_scope_check;
use crate::step_up::with_step_up;
use crate::stored::with_stored_headers;

/// One route's owner and metadata, as the pipeline's layers see it.
#[derive(Debug)]
pub struct RouteEntry {
    /// The module id, or `core`.
    pub owner: &'static str,
    /// What the pipeline enforces.
    pub meta: RouteMeta,
    /// The route serves instance administrators: no household binding, no owner scope,
    /// `instance:admin` with step-up (files design D25).
    pub instance_admin: bool,
}

/// Everything registered on one path template.
#[derive(Default)]
struct PathRoutes {
    /// The metadata the lookup layer reads.
    meta: PathMeta,
    /// The handlers, each with the module whose context it runs in and, for REST
    /// routes, the one method it is mounted for.
    handlers: Vec<(&'static str, Option<MethodFilter>, MethodRouter<ModuleCtx>)>,
}

impl std::fmt::Debug for PathRoutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PathRoutes")
            .field("meta", &self.meta)
            .finish_non_exhaustive()
    }
}

/// A REST route as the `OpenAPI` document describes it.
pub(crate) struct Documented {
    /// The module id, or `core`.
    pub(crate) owner: &'static str,
    /// The full path template.
    pub(crate) path: String,
    /// The HTTP method.
    pub(crate) method: http::Method,
    /// The module's description of the operation.
    pub(crate) op: Operation,
    /// The schemas it references.
    pub(crate) components: Components,
    /// What the gateway enforces.
    pub(crate) meta: RouteMeta,
    /// The route serves instance administrators (`admin` tag).
    pub(crate) instance_admin: bool,
}

/// Every route of every enabled module, built once at startup.
pub struct RouteTable {
    paths: BTreeMap<String, PathRoutes>,
    /// Every REST route, in registration order, for the `OpenAPI` document.
    pub(crate) documented: Vec<Documented>,
    /// `(name, target)` of every well-known claim.
    well_known: Vec<(&'static str, &'static str)>,
}

impl std::fmt::Debug for RouteTable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RouteTable")
            .field("paths", &self.paths)
            .field("well_known", &self.well_known)
            .finish_non_exhaustive()
    }
}

/// The full path of a REST route: `/api/v<major><path>` for the core,
/// `/api/<owner>/v<major><path>` for a module, and
/// `/api/v<major>/admin/<owner><path>` for a module instance-admin route, or
/// `/api/v<major>/admin<path>` for a core instance-admin route.
fn rest_path(owner: &str, spec: &RouteSpec) -> String {
    if spec.instance_admin {
        if owner == CORE_ID {
            format!("/api/v{}/admin{}", spec.major, spec.path)
        } else {
            format!("/api/v{}/admin/{owner}{}", spec.major, spec.path)
        }
    } else if owner == CORE_ID {
        format!("/api/v{}{}", spec.major, spec.path)
    } else {
        format!("/api/{owner}/v{}{}", spec.major, spec.path)
    }
}

impl RouteTable {
    /// The table of `all`'s REST and protocol routes.
    ///
    /// # Errors
    ///
    /// The route validators' errors, which [`register_validators`] also reports during
    /// collection; checked again here so a table never holds clashing routes.
    pub fn build(all: &AllContributions) -> Result<Self, Vec<ContributionError>> {
        let mut errors = RestRouteValidator.validate(all).err().unwrap_or_default();
        errors.extend(
            ProtocolRouteValidator
                .validate(all)
                .err()
                .unwrap_or_default(),
        );
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut paths: BTreeMap<String, PathRoutes> = BTreeMap::new();
        let mut documented = Vec::new();
        for (owner, spec) in all.get::<RouteSpec>() {
            let path = rest_path(owner, spec);
            let meta = spec.meta.clone();
            documented.push(Documented {
                owner,
                path: path.clone(),
                method: spec.method.clone(),
                op: spec.op.clone(),
                components: spec.components.clone(),
                meta: meta.clone(),
                instance_admin: spec.instance_admin,
            });
            let routes = paths.entry(path).or_default();
            let entry = RouteEntry {
                owner,
                meta,
                instance_admin: spec.instance_admin,
            };
            routes
                .meta
                .methods
                .insert(spec.method.as_str().to_owned(), Arc::new(entry));
            // Validation guarantees a standard method.
            let filter = MethodFilter::try_from(spec.method.clone()).ok();
            routes.handlers.push((owner, filter, spec.handler.clone()));
        }
        for (owner, spec) in all.get::<ProtocolSpec>() {
            let routes = paths.entry(spec.path.to_owned()).or_default();
            let entry = RouteEntry {
                owner,
                meta: spec.meta.clone(),
                instance_admin: false,
            };
            routes.meta.protocol = Some((spec.methods.clone(), Arc::new(entry)));
            routes.handlers.push((owner, None, spec.handler.clone()));
        }
        let well_known = well_known_claims(all, &paths)?;
        Ok(Self {
            paths,
            documented,
            well_known,
        })
    }

    /// The router serving every route, each handler with its module's context from
    /// `ctx_of` (called once per module), behind the route lookup,
    /// deprecation headers, IP rate limit (with `limits`), body limit, authentication (with `verifiers`),
    /// principal rate limit, scope, step-up on instance-admin routes, household binding
    /// (with `binding`), idempotency (with `idempotency`) and timeout layers; plus the
    /// well-known redirects. Paths outside the table are `404 not-found`.
    pub fn router(
        &self,
        ctx_of: &dyn Fn(&'static str) -> ModuleCtx,
        verifiers: &Verifiers,
        binding: &HouseholdBinding,
        limits: &RateLimits,
        idempotency: &Arc<dyn Idempotency>,
    ) -> Router {
        let lookup: Paths = Arc::new(
            self.paths
                .iter()
                .map(|(path, routes)| (path.clone(), routes.meta.clone()))
                .collect(),
        );
        let inner = with_authentication(
            with_principal_limit(
                with_scope_check(with_step_up(with_household_binding(
                    with_idempotency(with_timeout(self.routes(ctx_of)), Arc::clone(idempotency)),
                    binding.clone(),
                ))),
                limits.clone(),
            ),
            verifiers.clone(),
        );
        // Deprecation headers right inside the lookup, so every answer of a deprecated
        // route carries them, the pipeline's rejections included.
        let limited = with_ip_limit(with_body_limit(inner), limits.clone());
        // Outside the limits, so their refusals of a form download are empty too.
        let outer = with_deprecation(with_link_form(limited));
        with_lookup(with_stored_headers(outer), lookup)
            .merge(well_known_routes(&self.well_known))
            .fallback(|| async { Problem::core(CoreProblem::NotFound) })
    }

    /// Every handler, mounted at its path.
    fn routes(&self, ctx_of: &dyn Fn(&'static str) -> ModuleCtx) -> Router {
        let mut contexts: BTreeMap<&str, ModuleCtx> = BTreeMap::new();
        let mut router = Router::new();
        for (path, routes) in &self.paths {
            let mut merged: Option<MethodRouter> = None;
            for (owner, filter, handler) in &routes.handlers {
                let ctx = contexts
                    .entry(owner)
                    .or_insert_with(|| ctx_of(owner))
                    .clone();
                let handler: MethodRouter = handler.clone().with_state(ctx);
                // A REST handler serves only its declared method, whatever methods its
                // `MethodRouter` was built with.
                let handler = match filter {
                    Some(filter) => on_service(*filter, handler),
                    None => handler,
                };
                merged = Some(match merged {
                    Some(existing) => existing.merge(handler),
                    None => handler,
                });
            }
            if let Some(handler) = merged {
                router = router.route(path, handler);
            }
        }
        router
    }
}

/// The `(name, target)` of every well-known claim, each target served by a protocol
/// route; a redirect to a path nothing serves would break discovery (RFC 6764).
fn well_known_claims(
    all: &AllContributions,
    paths: &BTreeMap<String, PathRoutes>,
) -> Result<Vec<(&'static str, &'static str)>, Vec<ContributionError>> {
    let mut protocol = matchit::Router::new();
    for (path, routes) in paths {
        if routes.meta.protocol.is_some() {
            // Validated templates, inserted once each.
            let _ = protocol.insert(path.as_str(), ());
        }
    }
    let mut claims = Vec::new();
    let mut errors = Vec::new();
    for (module, claim) in all.get::<WellKnownClaim>() {
        if protocol.at(claim.target()).is_ok() {
            claims.push((claim.name(), claim.target()));
        } else {
            errors.push(ContributionError {
                modules: vec![module],
                kind: <WellKnownClaim as Contribution>::KIND,
                item: claim.name().to_owned(),
                reason: format!("no protocol route serves the target `{}`", claim.target()),
            });
        }
    }
    if errors.is_empty() {
        Ok(claims)
    } else {
        Err(errors)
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

/// Whether a route is a REST operation or a protocol endpoint.
#[derive(Clone, Copy)]
enum RouteKind {
    Rest,
    Protocol,
}

/// Why a route's metadata cannot work, if it cannot.
fn meta_problem(meta: &RouteMeta, kind: RouteKind) -> Option<&'static str> {
    let replayed = meta.idempotency != IdempotencyMode::None;
    match kind {
        _ if meta.streaming && replayed => {
            Some("a streaming route cannot be replayed by idempotency")
        }
        _ if !meta.streaming && meta.timeout.is_zero() => {
            Some("a non-streaming route needs a positive timeout")
        }
        RouteKind::Rest if meta.error_format != ErrorFormat::Problem => {
            Some("REST routes render errors as problem documents")
        }
        RouteKind::Rest if meta.auth == AuthMethods::BearerOrAppPassword => {
            Some("REST routes accept bearer tokens or the web session only")
        }
        RouteKind::Protocol if meta.auth == AuthMethods::LinkForm => {
            Some("protocol routes take no token from a form body")
        }
        RouteKind::Protocol if meta.auth == AuthMethods::BearerOrWebSession => {
            Some("protocol routes never accept the web session cookie")
        }
        RouteKind::Protocol if meta.error_format != ErrorFormat::Raw => {
            Some("protocol routes render their own errors (raw)")
        }
        RouteKind::Protocol if replayed => Some("protocol routes have no idempotency"),
        _ if !meta.extra_scopes.iter().all(|scope| is_scope_token(scope)) => {
            Some("extra scopes must be RFC 6749 scope tokens")
        }
        _ if !meta.deprecation.as_ref().is_none_or(|deprecation| {
            [deprecation.link(), deprecation.sunset_link()]
                .into_iter()
                .flatten()
                .all(is_link_target)
        }) =>
        {
            Some("deprecation links must be URLs that fit a `Link` header")
        }
        _ => None,
    }
}

/// Whether `scope` is one RFC 6749 §3.3 scope token: printable ASCII except space,
/// `"` and `\\`, so it can be quoted in a `WWW-Authenticate` challenge.
fn is_scope_token(scope: &str) -> bool {
    !scope.is_empty()
        && scope
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b'"' && b != b'\\')
}

/// Whether `url` can stand between `<` and `>` in a `Link` header (RFC 8288): an
/// absolute URL of printable ASCII without spaces, `<` or `>`.
fn is_link_target(url: &str) -> bool {
    url.contains("://")
        && url
            .bytes()
            .all(|b| (0x21..=0x7e).contains(&b) && b != b'<' && b != b'>')
}

/// Collects one kind's errors: per-route problems, routes whose key is taken, and
/// templates axum's router refuses (malformed, or conflicting with another).
struct Checker {
    kind: &'static str,
    errors: Vec<ContributionError>,
    seen: BTreeMap<String, &'static str>,
    templates: matchit::Router<()>,
    inserted: BTreeMap<String, &'static str>,
}

impl Checker {
    fn new(kind: &'static str) -> Self {
        Self {
            kind,
            errors: Vec::new(),
            seen: BTreeMap::new(),
            templates: matchit::Router::new(),
            inserted: BTreeMap::new(),
        }
    }

    /// Inserts `template` the way axum will, once per distinct template.
    fn template(&mut self, module: &'static str, template: &str) {
        if self.inserted.contains_key(template) {
            return;
        }
        if template
            .split('/')
            .any(|segment| segment.starts_with(':') || segment.starts_with('*'))
        {
            self.reject(
                module,
                template,
                "use `{name}` and `{*name}` for parameters",
            );
            return;
        }
        match self.templates.insert(template, ()) {
            Ok(()) => {
                self.inserted.insert(template.to_owned(), module);
            }
            Err(matchit::InsertError::Conflict { with }) => {
                let first = self.inserted.get(&with).copied().unwrap_or(module);
                self.errors.push(ContributionError {
                    modules: vec![first, module],
                    kind: self.kind,
                    item: template.to_owned(),
                    reason: format!("the path conflicts with `{with}`"),
                });
            }
            Err(error) => self.reject(module, template, &error.to_string()),
        }
    }

    fn reject(&mut self, module: &'static str, item: &str, reason: &str) {
        self.errors.push(ContributionError {
            modules: vec![module],
            kind: self.kind,
            item: item.to_owned(),
            reason: reason.to_owned(),
        });
    }

    /// Records `key`, or reports it against the module that registered it first.
    fn unique(&mut self, module: &'static str, key: String) {
        match self.seen.entry(key) {
            std::collections::btree_map::Entry::Vacant(vacant) => {
                vacant.insert(module);
            }
            std::collections::btree_map::Entry::Occupied(taken) => {
                self.errors.push(ContributionError {
                    modules: vec![*taken.get(), module],
                    kind: self.kind,
                    item: taken.key().clone(),
                    reason: "the route is registered twice".to_owned(),
                });
            }
        }
    }

    fn finish(self) -> Result<(), Vec<ContributionError>> {
        if self.errors.is_empty() {
            Ok(())
        } else {
            Err(self.errors)
        }
    }
}

/// Module ids of the form `v<number>` are refused by the registry (`check_id`), so a
/// REST path segment never looks like a version.
struct RestRouteValidator;

impl ContributionValidator for RestRouteValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut check = Checker::new(<RouteSpec as Contribution>::KIND);
        for (owner, spec) in all.get::<RouteSpec>() {
            let path = rest_path(owner, spec);
            let item = || format!("{} {path}", spec.method);
            if !spec.path.starts_with('/') {
                check.reject(owner, &item(), "the path must start with `/`");
            }
            if let Some(reason) = meta_problem(&spec.meta, RouteKind::Rest) {
                check.reject(owner, &item(), reason);
            }
            let form = spec.meta.auth == AuthMethods::LinkForm;
            if form && (spec.method != http::Method::POST || spec.instance_admin) {
                check.reject(
                    owner,
                    &item(),
                    "only a `POST` route takes a token from a form",
                );
            }
            if spec.meta.scope == ScopeLevel::ExtraOnly && owner != CORE_ID {
                check.reject(
                    owner,
                    &item(),
                    "only core routes may leave the scope check to their extra scopes",
                );
            }
            if spec.instance_admin
                && ![
                    http::Method::GET,
                    http::Method::PUT,
                    http::Method::DELETE,
                    http::Method::POST,
                ]
                .contains(&spec.method)
            {
                check.reject(
                    owner,
                    &item(),
                    "instance-admin routes use `GET`, `PUT`, `POST` or `DELETE`",
                );
            }
            if MethodFilter::try_from(spec.method.clone()).is_err() {
                check.reject(owner, &item(), "REST routes use standard HTTP methods");
            }
            check.template(owner, &path);
            check.unique(owner, format!("{} {}", spec.method, shape(&path)));
        }
        check.finish()
    }
}

struct ProtocolRouteValidator;

impl ContributionValidator for ProtocolRouteValidator {
    fn validate(&self, all: &AllContributions) -> Result<(), Vec<ContributionError>> {
        let mut check = Checker::new(<ProtocolSpec as Contribution>::KIND);
        for (owner, spec) in all.get::<ProtocolSpec>() {
            let under_own_mount = spec
                .path
                .strip_prefix("/dav/")
                .and_then(|rest| rest.strip_prefix(owner))
                .is_some_and(|rest| rest.starts_with('/'));
            if !under_own_mount {
                check.reject(
                    owner,
                    spec.path,
                    "protocol routes must be under `/dav/<module>/`",
                );
            }
            if matches!(&spec.methods, ProtocolMethods::Only(methods) if methods.is_empty()) {
                check.reject(owner, spec.path, "the method list is empty");
            }
            if let Some(reason) = meta_problem(&spec.meta, RouteKind::Protocol) {
                check.reject(owner, spec.path, reason);
            }
            check.template(owner, spec.path);
            check.unique(owner, shape(spec.path));
        }
        check.finish()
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

    use crate::testing::{AUTH, TestModule, contributions, ctx, send};

    fn rest(major: u16, method: Method, path: &'static str, body: &'static str) -> RouteSpec {
        let handler = match method {
            Method::POST => post(move || async move { body }),
            Method::PUT => axum::routing::put(move || async move { body }),
            Method::DELETE => axum::routing::delete(move || async move { body }),
            _ => get(move || async move { body }),
        };
        RouteSpec::new(major, method, path, handler, Operation::new())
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

        let (status, _, body) = send(app, "PROPFIND", "/dav/calendar/alice/home", &[AUTH]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "PROPFIND"));
    }

    /// An instance-admin route of `files`: `GET /mounts` and `PUT /mounts/{id}`.
    fn admin_module() -> TestModule {
        TestModule::new("files", |c| {
            c.add(rest(1, Method::GET, "/mounts", "mounts").with_instance_admin())
                .add(rest(1, Method::PUT, "/mounts/{id}", "saved").with_instance_admin());
        })
    }

    /// Verifiers accepting `admin` (an instance admin without a household),
    /// `stale` (the same, authenticated 30 minutes ago) and `owner` (a household
    /// owner without `instance:admin`).
    fn admin_verifiers() -> Verifiers {
        use stube_sdk::{Jti, Principal, PrincipalKind};

        let admin = |jti: &str, auth_time: Option<time::OffsetDateTime>| {
            let mut principal = Principal::mint(
                PrincipalKind::User,
                Jti::new(jti),
                ["instance:admin"].into_iter().collect(),
            )
            .with_account_id(stube_sdk::Id::new());
            if let Some(auth_time) = auth_time {
                principal = principal.with_auth_time(auth_time);
            }
            principal
        };
        let owner = Principal::mint(
            PrincipalKind::User,
            Jti::new("owner"),
            ["files:read", "files:write"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::Id::new())
        .with_household_id(stube_sdk::HouseholdId::new());
        Verifiers::builder()
            .token(Arc::new(
                crate::testing::FakeVerifier::default()
                    .accept(
                        "admin",
                        admin("admin", Some(time::OffsetDateTime::now_utc())),
                    )
                    .accept(
                        "stale",
                        admin(
                            "stale",
                            Some(time::OffsetDateTime::now_utc() - time::Duration::minutes(30)),
                        ),
                    )
                    .accept("owner", owner),
            ))
            .app_password(Arc::new(crate::testing::FakeAppPasswordVerifier::default()))
            .build()
            .unwrap()
    }

    /// The pipeline over an instance-admin route of `files`.
    fn admin_app() -> Router {
        RouteTable::build(&contributions(vec![admin_module()]).unwrap())
            .unwrap()
            .router(
                &ctx,
                &admin_verifiers(),
                &crate::testing::binding(),
                &crate::testing::rate_limits(),
                &crate::testing::idempotency(),
            )
    }

    #[tokio::test]
    async fn instance_admin_route_serves_token_without_household() {
        let (status, _, body) = send(
            admin_app(),
            "GET",
            "/api/v1/admin/files/mounts",
            &[("authorization", "Bearer admin")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "mounts"));
    }

    #[tokio::test]
    async fn anonymous_instance_admin_route_is_401() {
        for (method, path) in [
            ("GET", "/api/v1/admin/files/mounts"),
            ("PUT", "/api/v1/admin/files/mounts/home"),
        ] {
            let (status, headers, body) = send(admin_app(), method, path, &[]).await;

            assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {body}");
            assert!(
                body.contains("urn:stube:problem:unauthenticated"),
                "{method} {body}"
            );
            assert_eq!(headers[http::header::WWW_AUTHENTICATE], "Bearer");
        }
    }

    #[tokio::test]
    async fn household_owner_on_instance_admin_route_is_forbidden() {
        let (status, _, body) = send(
            admin_app(),
            "GET",
            "/api/v1/admin/files/mounts",
            &[("authorization", "Bearer owner")],
        )
        .await;

        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
        assert!(body.contains("urn:stube:problem:forbidden"), "{body}");
    }

    #[tokio::test]
    async fn stale_auth_put_is_step_up_required() {
        let path = "/api/v1/admin/files/mounts/home";
        let (status, headers, body) = send(
            admin_app(),
            "PUT",
            path,
            &[("authorization", "Bearer stale")],
        )
        .await;

        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert!(
            body.contains("urn:stube:problem:step-up-required"),
            "{body}"
        );
        assert_eq!(
            headers[http::header::WWW_AUTHENTICATE],
            "Bearer error=\"insufficient_user_authentication\", max_age=600"
        );

        // Only unsafe methods need the recent authentication.
        let (status, _, _) = send(
            admin_app(),
            "GET",
            "/api/v1/admin/files/mounts",
            &[("authorization", "Bearer stale")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, _, _) = send(
            admin_app(),
            "PUT",
            path,
            &[("authorization", "Bearer admin")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[test]
    fn post_instance_admin_route_is_accepted() {
        let all = contributions(vec![TestModule::new("files", |c| {
            c.add(rest(1, Method::POST, "/mounts", "x").with_instance_admin());
        })])
        .unwrap();
        let table = RouteTable::build(&all).unwrap();

        let route = table
            .documented
            .iter()
            .find(|route| route.path == "/api/v1/admin/files/mounts")
            .unwrap();
        assert_eq!(route.method, Method::POST);
        assert_eq!(route.meta.idempotency, IdempotencyMode::Replay);
    }

    #[test]
    fn core_instance_admin_route_uses_admin_root() {
        let all = contributions(vec![TestModule::new("core", |c| {
            c.add(rest(1, Method::GET, "/jobs", "jobs").with_instance_admin());
        })])
        .unwrap();
        let table = RouteTable::build(&all).unwrap();

        assert!(
            table
                .documented
                .iter()
                .any(|route| route.path == "/api/v1/admin/jobs")
        );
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
        // The registry refuses the id (core-foundation), so no `v<number>` module ever
        // contributes a route.
        let mut registry = Registry::default();
        assert!(
            registry
                .register(Box::new(TestModule::new("v2", |_| {})))
                .is_err()
        );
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
                .add(rest(1, Method::GET, "/folders/{id}", "b"))
                .add(rest(1, Method::POST, "/folders/{id}", "c"));
        })]);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].0, ["files", "files"]);
        assert_eq!(found[0].1, "GET /api/files/v1/folders/{}");
    }

    #[test]
    fn conflicting_or_malformed_templates_fail_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            c.add(rest(1, Method::GET, "/folders/{id}", "a"))
                .add(rest(1, Method::POST, "/folders/{folder}", "b"))
                .add(rest(1, Method::GET, "/blobs/{*rest}/meta", "c"))
                .add(rest(1, Method::GET, "/old/:id", "d"));
        })]);
        let mut items: Vec<_> = found.iter().map(|(_, item, _)| item.as_str()).collect();
        items.sort_unstable();
        assert_eq!(
            items,
            [
                "/api/files/v1/blobs/{*rest}/meta",
                "/api/files/v1/folders/{folder}",
                "/api/files/v1/old/:id",
            ],
            "{found:?}"
        );
    }

    #[tokio::test]
    async fn rest_handler_serves_only_its_declared_method() {
        let app = app(vec![TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::POST,
                "/x",
                get(|| async { "get handler" }).post(|| async { "post" }),
                Operation::new(),
            ));
        })]);
        let (status, _, body) = send(app.clone(), "POST", "/api/files/v1/x", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "post"));
        let (status, _, _) = send(app, "GET", "/api/files/v1/x", &[]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
    }

    #[test]
    fn duplicate_names_the_first_module() {
        let found = errors(vec![TestModule::new("files", |c| {
            for body in ["a", "b", "c"] {
                c.add(rest(1, Method::GET, "/x", body));
            }
        })]);
        assert_eq!(found.len(), 2);
        assert!(
            found
                .iter()
                .all(|(modules, _, _)| modules == &["files", "files"])
        );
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
    fn startup_refuses_web_session_on_protocol_spec() {
        let found = errors(vec![TestModule::new("files", |c| {
            c.add(
                ProtocolSpec::new("/dav/files/{*p}", any(|| async {}))
                    .with_meta(RouteMeta::protocol().with_auth(AuthMethods::BearerOrWebSession)),
            );
            c.add(rest(1, Method::GET, "/basic", "x").with_meta(
                RouteMeta::rest(&Method::GET).with_auth(AuthMethods::BearerOrAppPassword),
            ));
            // Bearer only stays a valid choice for REST routes.
            c.add(
                rest(1, Method::GET, "/bearer", "x")
                    .with_meta(RouteMeta::rest(&Method::GET).with_auth(AuthMethods::Bearer)),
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
                    "protocol routes never accept the web session cookie"
                ),
                (
                    "GET /api/files/v1/basic",
                    "REST routes accept bearer tokens or the web session only"
                ),
            ]
        );
    }

    #[test]
    fn zero_timeout_fails_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            let meta = RouteMeta::rest(&Method::GET).with_timeout(std::time::Duration::ZERO);
            c.add(rest(1, Method::GET, "/x", "x").with_meta(meta));
        })]);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].2, "a non-streaming route needs a positive timeout");
    }

    #[test]
    fn extra_scope_that_is_no_scope_token_fails_startup() {
        for scope in ["", "admin write", "files:\"x"] {
            let all = contributions(vec![TestModule::new("files", move |c| {
                let meta = RouteMeta::rest(&Method::GET).with_extra_scope(scope);
                c.add(rest(1, Method::GET, "/x", "x").with_meta(meta));
            })]);
            assert!(all.is_err(), "{scope:?}");
        }
    }

    #[test]
    fn module_route_with_extra_only_scope_fails_startup() {
        let found = errors(vec![TestModule::new("files", |c| {
            let meta = RouteMeta::rest(&Method::GET)
                .with_scope(ScopeLevel::ExtraOnly)
                .with_extra_scope("files:read");
            c.add(rest(1, Method::GET, "/x", "x").with_meta(meta));
        })]);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].2,
            "only core routes may leave the scope check to their extra scopes"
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
