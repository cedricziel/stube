//! Route contributions: the REST operations and protocol endpoints a module mounts, with
//! the metadata the gateway enforces for each (R25).
//!
//! The gateway mounts a [`RouteSpec`] at `/api/<module>/v<major>/<path>` (core:
//! `/api/v<major>/<path>`, instance-admin routes: `/api/v<major>/admin/<module>/<path>`)
//! and a [`ProtocolSpec`] at `/dav/<module>/<path>`. Every route
//! carries a [`RouteMeta`]; a request whose route has none is refused.

use std::time::Duration;

use axum::routing::MethodRouter;
use http::Method;
use time::OffsetDateTime;

use crate::contributions::Contribution;
use crate::ctx::ModuleCtx;
use crate::openapi::openapi::Components;
use crate::openapi::openapi::path::Operation;

/// The default request body limit: 1 MiB.
pub const DEFAULT_BODY_LIMIT: usize = 1024 * 1024;

/// The default request time limit.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// The shortest time a deprecated operation stays served before its sunset.
pub const MIN_DEPRECATION_PERIOD: time::Duration = time::Duration::days(180);

/// Which of the owner's read, write or submission scopes a route requires.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScopeLevel {
    /// `<owner>:submit` for upload-only links. No read or general write permission.
    Submit,
    /// `<owner>:read`.
    Read,
    /// `<owner>:write`.
    Write,
    /// Decided per request by [`ScopeLevel::for_method`]; the default for protocol
    /// routes, which accept many methods on one path.
    ByMethod,
    /// None of the owner's scopes: the gateway requires only the route's extra
    /// scopes and the handler checks the rest. Only core routes may use it, for
    /// tokens that carry no household scopes (an `instance:admin` token reading
    /// its own account, or administering the instance).
    ExtraOnly,
}

impl ScopeLevel {
    /// `Read` for methods that do not change state (`GET`, `HEAD`, `OPTIONS`, and the
    /// `WebDAV` reads `PROPFIND` and `REPORT`), `Write` for every other method.
    #[must_use]
    pub fn for_method(method: &Method) -> Self {
        match method.as_str() {
            "GET" | "HEAD" | "OPTIONS" | "PROPFIND" | "REPORT" => Self::Read,
            _ => Self::Write,
        }
    }

    /// The level a request with `method` needs: `self`, or the method's for `ByMethod`.
    #[must_use]
    pub fn resolve(self, method: &Method) -> Self {
        match self {
            Self::ByMethod => Self::for_method(method),
            level => level,
        }
    }
}

/// How the gateway treats an `Idempotency-Key` on a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum IdempotencyMode {
    /// The header is ignored; the default for safe methods and the only mode for
    /// protocol routes.
    None,
    /// Completed responses are stored and replayed; the default for `POST`, `PUT`,
    /// `PATCH` and `DELETE`.
    Replay,
    /// Like `Replay`, with the stored body sealed: for responses that carry secrets.
    ReplaySealed,
    /// Like `Replay`, but invokes the route handler on a replay so it can recheck
    /// authorization before returning the stored response.
    ReplayAuthorized,
}

/// The credentials a route accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum AuthMethods {
    /// `Authorization: Bearer` only: a REST route browsers must not reach with their
    /// web session.
    Bearer,
    /// `Bearer`, or, on a request without an `Authorization` header, the web session
    /// cookie `__Host-stube_web` (client-architecture amendment A1); the default for
    /// REST routes, never allowed on protocol routes.
    BearerOrWebSession,
    /// `Bearer`, or `Basic` with an app password; protocol routes.
    BearerOrAppPassword,
    /// A share link's access token in the `access_token` field of an
    /// `application/x-www-form-urlencoded` body (RFC 6750 §2.2), for a download a
    /// browser starts by submitting a form. No header or cookie counts, no other
    /// principal is accepted, and the gateway answers every refusal `204` with no
    /// body, so the page that submitted stays. Only for `POST` REST routes built
    /// with [`RouteMeta::link_download`].
    LinkForm,
}

/// How errors on a route are rendered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorFormat {
    /// `application/problem+json` (RFC 9457); the only format for REST routes.
    Problem,
    /// Handler errors pass unchanged and pipeline errors have empty bodies; the only
    /// format for protocol routes, whose clients expect their protocol's errors.
    Raw,
}

/// Why a [`Deprecation`] was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum DeprecationError {
    /// The sunset is less than [`MIN_DEPRECATION_PERIOD`] after the deprecation.
    #[error("the sunset must be at least 180 days after the deprecation date")]
    SunsetTooSoon,
}

/// A deprecated operation: announced with `Deprecation` and `Sunset` headers and
/// flagged in the `OpenAPI` document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deprecation {
    since: OffsetDateTime,
    sunset: Option<OffsetDateTime>,
    link: Option<String>,
    sunset_link: Option<String>,
}

impl Deprecation {
    /// Deprecated since `since`, removed no earlier than `sunset` if one is set.
    ///
    /// # Errors
    ///
    /// [`DeprecationError::SunsetTooSoon`] when `sunset` is less than 180 days after
    /// `since`.
    pub fn new(
        since: OffsetDateTime,
        sunset: Option<OffsetDateTime>,
    ) -> Result<Self, DeprecationError> {
        if sunset.is_some_and(|sunset| sunset - since < MIN_DEPRECATION_PERIOD) {
            return Err(DeprecationError::SunsetTooSoon);
        }
        Ok(Self {
            since,
            sunset,
            link: None,
            sunset_link: None,
        })
    }

    /// Adds the URL of the documentation, sent as `Link: <url>; rel="deprecation"`.
    #[must_use]
    pub fn with_link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }

    /// Adds the URL announcing the removal, sent as `Link: <url>; rel="sunset"`.
    #[must_use]
    pub fn with_sunset_link(mut self, url: impl Into<String>) -> Self {
        self.sunset_link = Some(url.into());
        self
    }

    /// When the operation was deprecated.
    #[must_use]
    pub const fn since(&self) -> OffsetDateTime {
        self.since
    }

    /// When the operation may be removed, if set.
    #[must_use]
    pub const fn sunset(&self) -> Option<OffsetDateTime> {
        self.sunset
    }

    /// The deprecation documentation URL, if set.
    #[must_use]
    pub fn link(&self) -> Option<&str> {
        self.link.as_deref()
    }

    /// The sunset documentation URL, if set.
    #[must_use]
    pub fn sunset_link(&self) -> Option<&str> {
        self.sunset_link.as_deref()
    }
}

/// What the gateway enforces for one route. Build it with [`RouteMeta::rest`] or
/// [`RouteMeta::protocol`] and adjust it with the `with_*` methods; the gateway refuses
/// at startup combinations that cannot work (such as a streaming route with replay).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct RouteMeta {
    /// The owner scope the route needs.
    pub scope: ScopeLevel,
    /// Further scopes the route needs, such as `core:admin`.
    pub extra_scopes: Vec<String>,
    /// The largest accepted request body, in bytes.
    pub body_limit: usize,
    /// The body is streamed: neither buffered nor subject to the timeout.
    pub streaming: bool,
    /// The request time limit; ignored for streaming routes.
    pub timeout: Duration,
    /// How an `Idempotency-Key` is treated.
    pub idempotency: IdempotencyMode,
    /// The accepted credentials.
    pub auth: AuthMethods,
    /// Requests count against the limit on requests without a credential, whatever
    /// credential they carry: for a route that accepts a secret in its body.
    pub counted_per_address: bool,
    /// How errors are rendered.
    pub error_format: ErrorFormat,
    /// Set when the route is deprecated.
    pub deprecation: Option<Deprecation>,
}

impl RouteMeta {
    /// The defaults for a REST route with `method`: read scope for `GET` and `HEAD`,
    /// write otherwise; replayed idempotency for `POST`, `PUT`, `PATCH` and `DELETE`;
    /// 1 MiB body limit; 30 s timeout; bearer tokens or the web session; problem
    /// errors.
    #[must_use]
    pub fn rest(method: &Method) -> Self {
        // The spec's rule for REST routes: read for GET and HEAD only. `for_method` also
        // reads OPTIONS and the WebDAV reads as safe, which matters only for protocol
        // routes (REST routes never register OPTIONS; CORS answers preflights).
        let scope = if method == Method::GET || method == Method::HEAD {
            ScopeLevel::Read
        } else {
            ScopeLevel::Write
        };
        let idempotency =
            if [Method::POST, Method::PUT, Method::PATCH, Method::DELETE].contains(method) {
                IdempotencyMode::Replay
            } else {
                IdempotencyMode::None
            };
        Self {
            scope,
            extra_scopes: Vec::new(),
            body_limit: DEFAULT_BODY_LIMIT,
            streaming: false,
            timeout: DEFAULT_TIMEOUT,
            idempotency,
            auth: AuthMethods::BearerOrWebSession,
            counted_per_address: false,
            error_format: ErrorFormat::Problem,
            deprecation: None,
        }
    }

    /// The defaults for a protocol route: scope by method, no idempotency, bearer tokens
    /// or app passwords, raw errors, 1 MiB body limit, 30 s timeout.
    #[must_use]
    pub fn protocol() -> Self {
        Self {
            scope: ScopeLevel::ByMethod,
            idempotency: IdempotencyMode::None,
            auth: AuthMethods::BearerOrAppPassword,
            error_format: ErrorFormat::Raw,
            ..Self::rest(&Method::GET)
        }
    }

    /// A download that a share link's guest starts with a form post: a streamed
    /// `POST` that needs the read scope and accepts [`AuthMethods::LinkForm`] only.
    #[must_use]
    pub fn link_download() -> Self {
        Self::rest(&Method::POST)
            .streaming()
            .with_scope(ScopeLevel::Read)
            .with_auth(AuthMethods::LinkForm)
            .with_body_limit(8 * 1024)
    }

    /// Sets the owner scope level.
    #[must_use]
    pub fn with_scope(mut self, scope: ScopeLevel) -> Self {
        self.scope = scope;
        self
    }

    /// Requires a further scope, such as `core:admin`.
    #[must_use]
    pub fn with_extra_scope(mut self, scope: impl Into<String>) -> Self {
        self.extra_scopes.push(scope.into());
        self
    }

    /// Sets the body limit in bytes.
    #[must_use]
    pub fn with_body_limit(mut self, bytes: usize) -> Self {
        self.body_limit = bytes;
        self
    }

    /// Marks the route as streaming and turns idempotency off: a streamed body can be
    /// neither fingerprinted nor stored.
    #[must_use]
    pub fn streaming(mut self) -> Self {
        self.streaming = true;
        self.idempotency = IdempotencyMode::None;
        self
    }

    /// Sets the time limit.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the idempotency mode.
    #[must_use]
    pub fn with_idempotency(mut self, mode: IdempotencyMode) -> Self {
        self.idempotency = mode;
        self
    }

    /// Sets the accepted credentials.
    #[must_use]
    pub fn with_auth(mut self, auth: AuthMethods) -> Self {
        self.auth = auth;
        self
    }

    /// Counts every request against the per-address limit on requests without a
    /// credential, so that a caller cannot leave that limit by attaching a valid one.
    #[must_use]
    pub fn counted_per_address(mut self) -> Self {
        self.counted_per_address = true;
        self
    }

    /// Sets the error format.
    #[must_use]
    pub fn with_error_format(mut self, format: ErrorFormat) -> Self {
        self.error_format = format;
        self
    }

    /// Marks the route as deprecated.
    #[must_use]
    pub fn deprecated(mut self, deprecation: Deprecation) -> Self {
        self.deprecation = Some(deprecation);
        self
    }
}

/// A REST operation, mounted at `/api/<module>/v<major>/<path>` (core:
/// `/api/v<major>/<path>`) and documented in the `OpenAPI` document; an
/// instance-admin operation mounts at `/api/v<major>/admin/<module>/<path>`.
#[non_exhaustive]
pub struct RouteSpec {
    /// The major API version.
    pub major: u16,
    /// The HTTP method.
    pub method: Method,
    /// The path below the version root, starting with `/`, in axum syntax
    /// (`/folders/{id}`).
    pub path: &'static str,
    /// The handler.
    pub handler: MethodRouter<ModuleCtx>,
    /// The operation's `OpenAPI` description.
    pub op: Operation,
    /// The schemas the operation references.
    pub components: Components,
    /// What the gateway enforces.
    pub meta: RouteMeta,
    /// Serves instance administrators: the gateway mounts the route at
    /// `/api/v<major>/admin/<module>/<path>` (or `/api/v<major>/admin<path>` for core), needs `instance:admin` with step-up for
    /// unsafe methods, and binds no household (files design D25).
    pub instance_admin: bool,
}

impl RouteSpec {
    /// An operation with the defaults of [`RouteMeta::rest`] and no components.
    #[must_use]
    pub fn new(
        major: u16,
        method: Method,
        path: &'static str,
        handler: MethodRouter<ModuleCtx>,
        op: Operation,
    ) -> Self {
        let meta = RouteMeta::rest(&method);
        Self {
            major,
            method,
            path,
            handler,
            op,
            components: Components::new(),
            meta,
            instance_admin: false,
        }
    }

    /// Sets the schemas the operation references.
    #[must_use]
    pub fn with_components(mut self, components: Components) -> Self {
        self.components = components;
        self
    }

    /// Replaces the metadata.
    #[must_use]
    pub fn with_meta(mut self, meta: RouteMeta) -> Self {
        self.meta = meta;
        self
    }

    /// Serves instance administrators on `/api/v<major>/admin/<module>/<path>`. Unsafe
    /// methods require recent authentication. POST routes retain replay metadata; GET,
    /// PUT and DELETE retain their established no-replay behavior.
    #[must_use]
    pub fn with_instance_admin(mut self) -> Self {
        self.instance_admin = true;
        if self.method != Method::POST {
            self.meta.idempotency = IdempotencyMode::None;
        }
        self
    }
}

impl std::fmt::Debug for RouteSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // utoipa's types implement `Debug` only behind a feature; the operation id is
        // what identifies an operation in logs.
        f.debug_struct("RouteSpec")
            .field("major", &self.major)
            .field("method", &self.method)
            .field("path", &self.path)
            .field("operation_id", &self.op.operation_id)
            .field("meta", &self.meta)
            .finish_non_exhaustive()
    }
}

impl Contribution for RouteSpec {
    const KIND: &'static str = "rest-route";
}

/// The methods a protocol route accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ProtocolMethods {
    /// Every method, including extension methods such as `PROPFIND`.
    Any,
    /// Only these.
    Only(Vec<Method>),
}

/// A protocol endpoint (`WebDAV`, `CalDAV`, …), mounted at `/dav/<module>/<path>`,
/// accepting any method and not documented in the `OpenAPI` document.
#[derive(Debug)]
#[non_exhaustive]
pub struct ProtocolSpec {
    /// The full path, which must start with `/dav/<module>/`, in axum syntax.
    pub path: &'static str,
    /// The accepted methods.
    pub methods: ProtocolMethods,
    /// The handler; build it with `axum::routing::any` to receive extension methods.
    pub handler: MethodRouter<ModuleCtx>,
    /// What the gateway enforces.
    pub meta: RouteMeta,
}

impl ProtocolSpec {
    /// A protocol route accepting every method, with the defaults of
    /// [`RouteMeta::protocol`].
    #[must_use]
    pub fn new(path: &'static str, handler: MethodRouter<ModuleCtx>) -> Self {
        Self {
            path,
            methods: ProtocolMethods::Any,
            handler,
            meta: RouteMeta::protocol(),
        }
    }

    /// Restricts the accepted methods.
    #[must_use]
    pub fn with_methods(mut self, methods: impl IntoIterator<Item = Method>) -> Self {
        self.methods = ProtocolMethods::Only(methods.into_iter().collect());
        self
    }

    /// Replaces the metadata.
    #[must_use]
    pub fn with_meta(mut self, meta: RouteMeta) -> Self {
        self.meta = meta;
        self
    }
}

impl Contribution for ProtocolSpec {
    const KIND: &'static str = "protocol-route";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_meta_defaults_write_for_post() {
        let post = RouteMeta::rest(&Method::POST);
        assert_eq!(post.scope, ScopeLevel::Write);
        assert_eq!(post.idempotency, IdempotencyMode::Replay);
        assert_eq!(post.body_limit, 1024 * 1024);
        assert_eq!(post.timeout, Duration::from_secs(30));
        assert!(!post.streaming);
        assert_eq!(post.auth, AuthMethods::BearerOrWebSession);
        assert_eq!(post.error_format, ErrorFormat::Problem);
        assert_eq!(post.deprecation, None);
        assert_eq!(post.extra_scopes, Vec::<String>::new());

        for method in [Method::PUT, Method::PATCH, Method::DELETE] {
            let meta = RouteMeta::rest(&method);
            assert_eq!(meta.scope, ScopeLevel::Write, "{method}");
            assert_eq!(meta.idempotency, IdempotencyMode::Replay, "{method}");
        }
        for method in [Method::GET, Method::HEAD] {
            let meta = RouteMeta::rest(&method);
            assert_eq!(meta.scope, ScopeLevel::Read, "{method}");
            assert_eq!(meta.idempotency, IdempotencyMode::None, "{method}");
        }
    }

    #[test]
    fn streaming_turns_idempotency_off() {
        let upload = RouteMeta::rest(&Method::PUT).streaming();
        assert!(upload.streaming);
        assert_eq!(upload.idempotency, IdempotencyMode::None);
    }

    #[test]
    fn protocol_meta_resolves_scope_by_method() {
        let meta = RouteMeta::protocol();
        assert_eq!(meta.idempotency, IdempotencyMode::None);
        assert_eq!(meta.error_format, ErrorFormat::Raw);
        assert_eq!(meta.auth, AuthMethods::BearerOrAppPassword);
        let propfind = Method::from_bytes(b"PROPFIND").unwrap();
        let mkcol = Method::from_bytes(b"MKCOL").unwrap();
        assert_eq!(meta.scope.resolve(&propfind), ScopeLevel::Read);
        assert_eq!(meta.scope.resolve(&mkcol), ScopeLevel::Write);
        assert_eq!(ScopeLevel::Read.resolve(&mkcol), ScopeLevel::Read);
    }

    #[test]
    fn deprecation_shorter_than_180_days_is_rejected() {
        let at = |unix| OffsetDateTime::from_unix_timestamp(unix).unwrap();
        let day = 86_400;
        // 2027-01-01T00:00:00Z.
        let since = at(1_798_761_600);

        assert_eq!(
            Deprecation::new(since, Some(at(1_798_761_600 + 179 * day))),
            Err(DeprecationError::SunsetTooSoon)
        );
        let exactly = Deprecation::new(since, Some(since + MIN_DEPRECATION_PERIOD)).unwrap();
        assert_eq!(exactly.sunset(), Some(at(1_798_761_600 + 180 * day)));
        let open_ended = Deprecation::new(since, None)
            .unwrap()
            .with_link("https://x/d");
        assert_eq!(open_ended.link(), Some("https://x/d"));
        let with_sunset = exactly.with_sunset_link("https://x/s");
        assert_eq!(with_sunset.sunset_link(), Some("https://x/s"));
        assert_eq!(open_ended.since().unix_timestamp(), 1_798_761_600);
    }

    #[test]
    fn instance_admin_keeps_replay_for_mutating_routes() {
        let spec = RouteSpec::new(
            1,
            Method::POST,
            "/mounts/{id}/retry",
            axum::routing::post(|| async {}),
            Operation::new(),
        )
        .with_instance_admin();

        assert!(spec.instance_admin);
        assert_eq!(spec.meta.idempotency, IdempotencyMode::Replay);
        let admin_put = RouteSpec::new(
            1,
            Method::PUT,
            "/mounts/{id}",
            axum::routing::put(|| async {}),
            Operation::new(),
        )
        .with_instance_admin();
        assert!(admin_put.instance_admin);
        assert_eq!(admin_put.meta.idempotency, IdempotencyMode::None);
    }

    #[test]
    fn specs_are_contributions() {
        let mut contributions = crate::Contributions::new("files");
        contributions.add(RouteSpec::new(
            1,
            Method::POST,
            "/folders",
            axum::routing::post(|| async {}),
            Operation::new(),
        ));
        contributions.add(ProtocolSpec::new(
            "/dav/files/{*path}",
            axum::routing::any(|| async {}),
        ));
        let route = contributions.get::<RouteSpec>().next().unwrap();
        assert_eq!(route.meta.idempotency, IdempotencyMode::Replay);
        assert_eq!(contributions.get::<ProtocolSpec>().count(), 1);
    }
}
