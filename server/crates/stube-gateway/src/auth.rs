//! Authentication (design §5, layer 9): a bearer token goes to the [`TokenVerifier`],
//! HTTP Basic with an app password to the [`AppPasswordVerifier`] on routes that accept
//! one (protocol routes), and the verified [`Principal`] goes into the request
//! extensions for the handler's extractor. A request without credentials goes on as
//! anonymous, except on protocol routes, whose clients learn from the `401` challenge
//! which credentials to send. A rejected credential is `401` on every route, public
//! ones included: a client must not mistake an expired token for anonymous access.
//!
//! On REST routes that accept it, a request without an `Authorization` header may
//! authenticate with the web session cookie instead (client-architecture amendments
//! A1 and A2): the [`WebSessionAuthenticator`] turns it into a bearer token for the
//! [`TokenVerifier`], after the fetch metadata rule and, for unsafe methods, the CSRF
//! check.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;

use axum::extract::{MatchedPath, Request};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http::header::{AUTHORIZATION, CONTENT_LENGTH, WWW_AUTHENTICATE};
use http::request::Parts;
use http::{HeaderMap, HeaderValue, Method, StatusCode};
use stube_sdk::database::NamesFullStorage;
use stube_sdk::{
    AppPasswordVerifier, AuthMethods, CoreProblem, Principal, PrincipalKind, Problem, TokenVerifier,
};
use tracing::Instrument as _;

use crate::cors::is_origin;
use crate::csrf;
use crate::errors::rejection;
use crate::link_form;
use crate::ratelimit::{Bearer, Lookup, Unauthenticated};
use crate::table::RouteEntry;
use crate::web_session::{WebSessionAuthenticator, session_cookie};

/// The credential verifiers the gateway authenticates with. The token and app
/// password verifiers are required: a server without them would serve every route
/// anonymously. Web sessions are rejected until an authenticator is registered.
#[derive(Clone)]
pub struct Verifiers {
    token: Arc<dyn TokenVerifier>,
    app_password: Arc<dyn AppPasswordVerifier>,
    web_sessions: Option<WebSessions>,
}

/// The web session authenticator and the origin of `server.public_url`, which an
/// unsafe web-session request's `Origin` must equal when it carries no fetch
/// metadata.
#[derive(Clone)]
struct WebSessions {
    authenticator: Arc<dyn WebSessionAuthenticator>,
    origin: String,
}

impl std::fmt::Debug for Verifiers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Verifiers").finish_non_exhaustive()
    }
}

/// Collects the [`Verifiers`]; [`VerifiersBuilder::build`] fails when one is missing.
#[derive(Default)]
pub struct VerifiersBuilder {
    token: Option<Arc<dyn TokenVerifier>>,
    app_password: Option<Arc<dyn AppPasswordVerifier>>,
    web_sessions: Option<WebSessions>,
}

impl std::fmt::Debug for VerifiersBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiersBuilder")
            .field("token", &self.token.is_some())
            .field("app_password", &self.app_password.is_some())
            .field("web_sessions", &self.web_sessions.is_some())
            .finish()
    }
}

/// A verifier the server did not register; startup stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum MissingVerifier {
    /// No bearer token verifier.
    #[error("no token verifier is registered")]
    Token,
    /// No app password verifier.
    #[error("no app password verifier is registered")]
    AppPassword,
    /// The web session origin is not a lowercase `http(s)://host[:port]`.
    #[error("the web session origin is not like `https://home.example`")]
    WebOrigin,
}

impl Verifiers {
    /// A builder without verifiers.
    #[must_use]
    pub fn builder() -> VerifiersBuilder {
        VerifiersBuilder::default()
    }

    /// These verifiers with the web session authenticator and origin
    /// [`VerifiersBuilder::web_session`] takes, for a server that builds its
    /// verifiers before its web sessions exist.
    ///
    /// # Errors
    ///
    /// An origin that is not a lowercase `http(s)://host[:port]`.
    pub fn with_web_session(
        mut self,
        authenticator: Arc<dyn WebSessionAuthenticator>,
        origin: impl Into<String>,
    ) -> Result<Self, MissingVerifier> {
        let origin = origin.into();
        if !is_origin(&origin) {
            return Err(MissingVerifier::WebOrigin);
        }
        self.web_sessions = Some(WebSessions {
            authenticator,
            origin,
        });
        Ok(self)
    }
}

impl VerifiersBuilder {
    /// Sets the bearer token verifier.
    #[must_use]
    pub fn token(mut self, verifier: Arc<dyn TokenVerifier>) -> Self {
        self.token = Some(verifier);
        self
    }

    /// Sets the app password verifier.
    #[must_use]
    pub fn app_password(mut self, verifier: Arc<dyn AppPasswordVerifier>) -> Self {
        self.app_password = Some(verifier);
        self
    }

    /// Sets the web session authenticator and the server's origin (`https://host`,
    /// with a port if not the default), which unsafe web-session requests without
    /// fetch metadata must name in `Origin`.
    #[must_use]
    pub fn web_session(
        mut self,
        authenticator: Arc<dyn WebSessionAuthenticator>,
        origin: impl Into<String>,
    ) -> Self {
        self.web_sessions = Some(WebSessions {
            authenticator,
            origin: origin.into(),
        });
        self
    }

    /// The verifiers; without a web session authenticator, every web session is
    /// rejected.
    ///
    /// # Errors
    ///
    /// The first required verifier that was not set, or a web session origin that
    /// is not a lowercase `http(s)://host[:port]`, which no browser's `Origin`
    /// would equal.
    pub fn build(self) -> Result<Verifiers, MissingVerifier> {
        let verifiers = Verifiers {
            token: self.token.ok_or(MissingVerifier::Token)?,
            app_password: self.app_password.ok_or(MissingVerifier::AppPassword)?,
            web_sessions: None,
        };
        match self.web_sessions {
            Some(sessions) => verifiers.with_web_session(sessions.authenticator, sessions.origin),
            None => Ok(verifiers),
        }
    }
}

/// Puts the authentication layer around `routes`. The route lookup layer must wrap the
/// result: it reads the route's entry.
pub(crate) fn with_authentication(routes: Router, verifiers: Verifiers) -> Router {
    let verifiers = Arc::new(verifiers);
    routes.layer(middleware::from_fn(move |request: Request, next: Next| {
        let verifiers = Arc::clone(&verifiers);
        async move { authenticate(&verifiers, request, next).await }
    }))
}

/// The credentials of a request.
enum Credentials {
    None,
    Bearer(String),
    Basic(String, String),
    /// An `Authorization` header this gateway cannot read.
    Malformed,
}

/// The bearer token of the `Authorization` header, if it carries one.
pub(crate) fn bearer(headers: &HeaderMap) -> Option<String> {
    match credentials(headers) {
        Credentials::Bearer(token) => Some(token),
        _ => None,
    }
}

fn credentials(headers: &HeaderMap) -> Credentials {
    let Some(header) = headers.get(AUTHORIZATION) else {
        return Credentials::None;
    };
    let Some((scheme, value)) = header.to_str().ok().and_then(|h| h.split_once(' ')) else {
        return Credentials::Malformed;
    };
    let value = value.trim();
    if scheme.eq_ignore_ascii_case("bearer") && !value.is_empty() {
        Credentials::Bearer(value.to_owned())
    } else if scheme.eq_ignore_ascii_case("basic") {
        STANDARD
            .decode(value)
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|pair| {
                pair.split_once(':')
                    .map(|(user, password)| (user.to_owned(), password.to_owned()))
            })
            .map_or(Credentials::Malformed, |(user, password)| {
                Credentials::Basic(user, password)
            })
    } else {
        Credentials::Malformed
    }
}

/// How long a verifier may take; its store is a database, which may stall.
pub(crate) const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);

/// The matched path template, for logs: paths can name private files.
pub(crate) fn template(request: &Request) -> Option<String> {
    request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_owned())
}

/// What `verifying` answers, or `None` once [`VERIFY_TIMEOUT`] passes.
async fn within_limit<T>(verifying: impl Future<Output = T>, route: Option<&str>) -> Option<T> {
    let verified = tokio::time::timeout(VERIFY_TIMEOUT, verifying).await.ok();
    if verified.is_none() {
        tracing::error!(?route, "credential verification timed out");
    }
    verified
}

async fn authenticate(verifiers: &Verifiers, request: Request, next: Next) -> Response {
    let Some(entry) = request.extensions().get::<Arc<RouteEntry>>().cloned() else {
        tracing::error!(route = ?template(&request), "no route entry to authenticate");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let Some(unauthenticated) = request.extensions().get::<Unauthenticated>().cloned() else {
        tracing::error!(route = ?template(&request), "no rate limit to authenticate under");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let route = template(&request);
    let (mut parts, mut body) = request.into_parts();
    let found = if entry.meta.auth == AuthMethods::LinkForm {
        // The body is the credential: the handler gets none of it.
        let form = std::mem::take(&mut body);
        link_form::principal(verifiers, &parts, form, &unauthenticated, route.as_deref()).await
    } else {
        let methods = entry.meta.auth;
        principal(
            verifiers,
            &parts,
            methods,
            &unauthenticated,
            route.as_deref(),
        )
        .await
    };
    // A guest, with a link or on the way to one, is not told whose storage is full.
    let mut member = false;
    match found {
        Ok(None) => {}
        Ok(Some(principal)) => {
            member = principal.kind() != PrincipalKind::Link;
            if entry.meta.counted_per_address
                && let Err(limited) = unauthenticated.take()
            {
                return limited;
            }
            parts.extensions.insert::<Principal>(principal);
        }
        Err(refused) => return for_guest(refused),
    }
    let response = next.run(Request::from_parts(parts, body)).await;
    if member {
        response
    } else {
        for_guest(response)
    }
}

/// `response`, without which storage is full when it says that.
fn for_guest(response: Response) -> Response {
    if response.extensions().get::<NamesFullStorage>().is_none() {
        return response;
    }
    let (mut parts, _dropped) = response.into_parts();
    let bare = Problem::core(CoreProblem::InsufficientStorage).into_response();
    parts.headers.remove(CONTENT_LENGTH);
    parts.extensions.remove::<NamesFullStorage>();
    Response::from_parts(parts, bare.into_body())
}

/// The principal of the request with `parts`, `None` for an anonymous one, or the
/// answer that refuses it. A request without a valid credential counts against
/// `unauthenticated`, except one whose token only expired.
pub(crate) async fn principal(
    verifiers: &Verifiers,
    parts: &Parts,
    methods: AuthMethods,
    unauthenticated: &Unauthenticated,
    route: Option<&str>,
) -> Result<Option<Principal>, Response> {
    let app_passwords = methods == AuthMethods::BearerOrAppPassword;
    let refuse = |error: &str| Err(challenge(app_passwords, Some(error)));
    let (check, lookup) = match credentials(&parts.headers) {
        Credentials::None => {
            let cookie = (methods == AuthMethods::BearerOrWebSession)
                .then(|| session_cookie(&parts.method, &parts.headers))
                .flatten();
            let Some(cookie) = cookie else {
                unauthenticated.take()?;
                return if app_passwords {
                    Err(challenge(app_passwords, None))
                } else {
                    Ok(None)
                };
            };
            let lookup = unauthenticated.lookup("cookie", cookie).await?;
            let check = Check::Cookie {
                cookie: cookie.to_owned(),
                method: parts.method.clone(),
                path: parts.uri.path().to_owned(),
                headers: parts.headers.clone(),
            };
            (check, lookup)
        }
        Credentials::Bearer(token) => {
            match unauthenticated.bearer(&*verifiers.token, &token).await? {
                Bearer::Check(lookup) => (Check::Bearer(token), lookup),
                Bearer::Expired => return refuse("invalid_token"),
                Bearer::Forged => {
                    unauthenticated.take()?;
                    return refuse("invalid_token");
                }
            }
        }
        Credentials::Basic(user, password) if app_passwords => {
            // A user name has no colon, so the pair is unambiguous.
            let pair = format!("{user}:{password}");
            let lookup = unauthenticated.lookup("basic", &pair).await?;
            (Check::Basic(user, password), lookup)
        }
        Credentials::Basic(..) => {
            unauthenticated.take()?;
            return refuse("invalid_token");
        }
        Credentials::Malformed => {
            unauthenticated.take()?;
            return refuse("invalid_request");
        }
    };
    match settled(verifiers.clone(), check, lookup, route.map(str::to_owned)).await? {
        Some(Ok(principal)) => Ok(Some(principal)),
        // A failure of the verifier itself (its store is down) and a throttle of its own
        // pass as they are; every other answer is a rejection of the credential.
        Some(Err(problem))
            if !refuses(&problem) || problem.status() == StatusCode::TOO_MANY_REQUESTS =>
        {
            Err(rejection(problem))
        }
        Some(Err(_)) => refuse("invalid_token"),
        None => Err(rejection(Problem::core(CoreProblem::Internal))),
    }
}

/// Whether `problem` tells that the credential is bad, rather than that it was not
/// checked. That includes `429`: identity throttles wrong app passwords only.
fn refuses(problem: &Problem) -> bool {
    !problem.status().is_server_error()
}

/// A credential to check, owning all it takes to outlive the request.
enum Check {
    Cookie {
        cookie: String,
        method: Method,
        path: String,
        headers: HeaderMap,
    },
    Bearer(String),
    Basic(String, String),
}

/// What the verifier says of a credential: `None` when it took too long, or an answer
/// of its own for a web session that fails the CSRF check.
type Verified = Result<Option<Result<Principal, Problem>>, Response>;

/// Checks `check` and settles `lookup` by the outcome. A check that counts runs to its
/// end even if the client goes away: a valid credential would otherwise stay charged,
/// and whoever hangs up early could use up the budget of others.
async fn settled(
    verifiers: Verifiers,
    check: Check,
    lookup: Lookup,
    route: Option<String>,
) -> Verified {
    let counts = lookup.is_charged();
    let checking = async move {
        let verified = match &check {
            Check::Cookie {
                cookie,
                method,
                path,
                headers,
            } => {
                let request = (method, path.as_str(), headers);
                by_web_session(&verifiers, request, cookie, route.as_deref()).await?
            }
            Check::Bearer(token) => {
                within_limit(verifiers.token.verify(token), route.as_deref()).await
            }
            Check::Basic(user, password) => {
                let verifying = verifiers.app_password.verify(user, password);
                within_limit(verifying, route.as_deref()).await
            }
        };
        let bearer = match &check {
            Check::Bearer(token) => Some((&*verifiers.token, token.as_str())),
            _ => None,
        };
        settle(lookup, verified.as_ref(), bearer).await;
        Ok(verified)
    };
    if !counts {
        return checking.await;
    }
    tokio::spawn(stube_sdk::database::watch(checking).in_current_span())
        .await
        .unwrap_or_else(|error| {
            tracing::error!(%error, "a credential check did not finish");
            Err(rejection(Problem::core(CoreProblem::Internal)))
        })
}

/// Settles `lookup` by what its credential's verifier said; `bearer` is the token it was,
/// if it was one, with its verifier.
async fn settle(
    lookup: Lookup,
    verified: Option<&Result<Principal, Problem>>,
    bearer: Option<(&dyn TokenVerifier, &str)>,
) {
    match (verified, bearer) {
        (Some(Ok(principal)), _) => lookup.accepted(principal),
        (Some(Err(problem)), Some((tokens, token))) if refuses(problem) => {
            lookup.refused_bearer(tokens, token).await;
        }
        (Some(Err(problem)), None) if refuses(problem) => lookup.refused(),
        // It was not checked to the end.
        _ => drop(lookup),
    }
}

/// [`settled`] for the bearer `token` of a route that authenticates it once more itself;
/// what the check says of the token, `None` when it took too long.
pub(crate) async fn settled_bearer(
    tokens: Arc<dyn TokenVerifier>,
    token: String,
    lookup: Lookup,
) -> Option<Result<Principal, Problem>> {
    let checking = async move {
        let verified = within_limit(tokens.verify(&token), None).await;
        settle(lookup, verified.as_ref(), Some((&*tokens, &token))).await;
        verified
    };
    tokio::spawn(checking.in_current_span())
        .await
        .ok()
        .flatten()
}

/// The principal of the web session behind `cookie` on a `method` request to `path`
/// with `headers`, or the verifier's refusal; a request that fails the CSRF check is
/// answered at once. Resolving the session and verifying its token share one
/// [`VERIFY_TIMEOUT`].
async fn by_web_session(
    verifiers: &Verifiers,
    (method, path, headers): (&Method, &str, &HeaderMap),
    cookie: &str,
    route: Option<&str>,
) -> Result<Option<Result<Principal, Problem>>, Response> {
    let Some(sessions) = &verifiers.web_sessions else {
        return Ok(Some(Err(Problem::core(CoreProblem::Unauthenticated))));
    };
    if !csrf::from_this_origin(method, headers, &sessions.origin) {
        return Err(rejection(csrf::csrf_failed()));
    }
    let verifying = async {
        let credential = match sessions
            .authenticator
            .authenticate(cookie, method, path)
            .await
        {
            Ok(credential) => credential,
            Err(problem) => return Ok(Err(problem)),
        };
        if !csrf::carries_token(method, headers, &credential) {
            return Err(rejection(csrf::csrf_failed()));
        }
        Ok(verifiers.token.verify(credential.bearer()).await)
    };
    within_limit(verifying, route).await.transpose()
}

/// `401 unauthenticated` with the route's challenges: `Bearer` (with `error`, if any)
/// and, where app passwords are accepted, `Basic realm="stube"`.
pub(crate) fn challenge(app_passwords: bool, error: Option<&str>) -> Response {
    let bearer = match error {
        Some(error) => format!("Bearer error=\"{error}\""),
        None => "Bearer".to_owned(),
    };
    let mut problem = Problem::core(CoreProblem::Unauthenticated);
    if app_passwords {
        problem = problem.with_header(
            WWW_AUTHENTICATE,
            HeaderValue::from_static("Basic realm=\"stube\", charset=\"UTF-8\""),
        );
    }
    match HeaderValue::from_str(&bearer) {
        Ok(value) => rejection(problem.with_header(WWW_AUTHENTICATE, value)),
        Err(_) => rejection(Problem::core(CoreProblem::Internal)),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::routing::{any, get, post};
    use http::{Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{GlobalId, HouseholdId, ProtocolSpec, RouteMeta, RouteSpec};

    use super::*;
    use crate::RouteTable;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, FakeWebSessions, TestModule, WEB_COOKIE,
        contributions, ctx, send, user, web_verifiers,
    };

    fn files() -> TestModule {
        TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/me",
                get(|principal: Principal| async move {
                    format!(
                        "{}|{}|{}",
                        principal.kind(),
                        principal.account_id().is_some(),
                        principal.token_id().as_str()
                    )
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::POST,
                "/notes",
                post(|principal: Option<Principal>| async move {
                    principal.map_or_else(
                        || "anonymous".to_owned(),
                        |principal| principal.token_id().as_str().to_owned(),
                    )
                }),
                Operation::new(),
            ))
            .add(RouteSpec::new(
                1,
                Method::GET,
                "/public",
                get(|principal: Option<Principal>| async move {
                    format!("public:{}", principal.is_some())
                }),
                Operation::new(),
            ))
            .add(
                ProtocolSpec::new(
                    "/dav/files/{*path}",
                    any(|principal: Principal| async move {
                        principal.token_id().as_str().to_owned()
                    }),
                )
                .with_meta(RouteMeta::protocol()),
            );
        })
    }

    fn link_id() -> GlobalId {
        "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
            .parse()
            .unwrap()
    }

    fn app_with(tokens: FakeVerifier, passwords: FakeAppPasswordVerifier) -> Router {
        app_with_verifiers(
            &Verifiers::builder()
                .token(Arc::new(tokens))
                .app_password(Arc::new(passwords))
                .build()
                .unwrap(),
        )
    }

    fn app_with_verifiers(verifiers: &Verifiers) -> Router {
        crate::with_error_rendering(
            RouteTable::build(&contributions(vec![files()]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
                    &crate::testing::idempotency(),
                ),
        )
    }

    fn app() -> Router {
        let link = Principal::mint_link(
            link_id(),
            HouseholdId::new(),
            stube_sdk::Jti::new("link-1"),
            ["files:read"].into_iter().collect(),
        );
        app_with(
            FakeVerifier::default()
                .accept("good", user("tok-1", &["files:read"]))
                .accept("link", link)
                .reject("expired")
                .fail("forbidden", Problem::core(CoreProblem::Forbidden))
                .fail("broken", Problem::core(CoreProblem::Internal)),
            FakeAppPasswordVerifier::default().accept(
                "alice",
                "pw",
                user("app-1", &["files:read"]),
            ),
        )
    }

    fn basic(user: &str, password: &str) -> String {
        format!("Basic {}", STANDARD.encode(format!("{user}:{password}")))
    }

    #[tokio::test]
    async fn accepted_token_yields_principal() {
        let (status, _, body) = send(
            app(),
            "GET",
            "/api/files/v1/me",
            &[("authorization", "Bearer good")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "user|true|tok-1"));
    }

    #[tokio::test]
    async fn link_principal_has_no_account() {
        let (status, _, body) = send(
            app(),
            "GET",
            "/api/files/v1/me",
            &[("authorization", "Bearer link")],
        )
        .await;

        assert_eq!(
            (status, body.as_str()),
            (StatusCode::OK, "link|false|link-1")
        );
    }

    #[tokio::test]
    async fn verifier_rejection_is_401_invalid_token() {
        for token in ["Bearer expired", "Bearer unknown", "Bearer forbidden"] {
            let (status, headers, body) = send(
                app(),
                "GET",
                "/api/files/v1/me",
                &[("authorization", token)],
            )
            .await;

            assert_eq!(status, StatusCode::UNAUTHORIZED, "{token}");
            assert_eq!(headers[WWW_AUTHENTICATE], "Bearer error=\"invalid_token\"");
            assert_eq!(headers.get_all(WWW_AUTHENTICATE).iter().count(), 1);
            assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
        }
    }

    /// Only the rate limit treats the two differently; the answer must not tell which.
    #[tokio::test]
    async fn expired_and_forged_tokens_get_the_same_answer() {
        let answer = |token| {
            let headers = [("authorization", token)];
            async move { send(app(), "GET", "/api/files/v1/me", &headers).await }
        };
        assert_eq!(
            answer("Bearer expired").await,
            answer("Bearer forged").await
        );
    }

    #[tokio::test]
    async fn malformed_credentials_are_401_invalid_request() {
        for value in ["Token x", "Bearer", "Basic not-base64!"] {
            let (status, headers, _) = send(
                app(),
                "GET",
                "/api/files/v1/me",
                &[("authorization", value)],
            )
            .await;

            assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
            assert_eq!(
                headers[WWW_AUTHENTICATE],
                "Bearer error=\"invalid_request\""
            );
        }
    }

    #[tokio::test]
    async fn verifier_failure_passes_as_internal() {
        let (status, headers, body) = send(
            app(),
            "GET",
            "/api/files/v1/me",
            &[("authorization", "Bearer broken")],
        )
        .await;

        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(headers.get(WWW_AUTHENTICATE).is_none());
        assert!(body.contains("urn:stube:problem:internal"), "{body}");
    }

    #[tokio::test]
    async fn rejected_token_on_public_route_is_401() {
        let app = app();
        let (status, _, body) = send(app.clone(), "GET", "/api/files/v1/public", &[]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "public:false"));

        let (status, headers, _) = send(
            app,
            "GET",
            "/api/files/v1/public",
            &[("authorization", "Bearer expired")],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[WWW_AUTHENTICATE], "Bearer error=\"invalid_token\"");
    }

    #[tokio::test]
    async fn missing_token_on_protected_route_is_401() {
        let (status, headers, body) = send(app(), "GET", "/api/files/v1/me", &[]).await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[WWW_AUTHENTICATE], "Bearer");
        assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
    }

    #[tokio::test]
    async fn app_password_on_protocol_route_yields_principal() {
        let (status, _, body) = send(
            app(),
            "PROPFIND",
            "/dav/files/a",
            &[("authorization", &basic("alice", "pw"))],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "app-1"));

        // Bearer tokens work on protocol routes too.
        let (status, _, body) = send(
            app(),
            "PROPFIND",
            "/dav/files/a",
            &[("authorization", "Bearer good")],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "tok-1"));
    }

    #[tokio::test]
    async fn app_password_on_api_route_is_401() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app = app_with(
            FakeVerifier::default(),
            FakeAppPasswordVerifier::default()
                .accept("alice", "pw", user("app-1", &["files:read"]))
                .counting(Arc::clone(&calls)),
        );

        let (status, headers, body) = send(
            app,
            "GET",
            "/api/files/v1/public",
            &[("authorization", &basic("alice", "pw"))],
        )
        .await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers[WWW_AUTHENTICATE], "Bearer error=\"invalid_token\"");
        assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
        assert_eq!(
            calls.load(Ordering::SeqCst),
            0,
            "app password never checked"
        );
    }

    #[tokio::test]
    async fn protocol_401_challenges_basic_and_bearer() {
        for auth in [None, Some(basic("alice", "wrong"))] {
            let headers: Vec<(&str, &str)> = auth
                .iter()
                .map(|value| ("authorization", value.as_str()))
                .collect();
            let (status, response, body) = send(app(), "PROPFIND", "/dav/files/a", &headers).await;

            assert_eq!(status, StatusCode::UNAUTHORIZED, "{auth:?}");
            let challenges: Vec<_> = response
                .get_all(WWW_AUTHENTICATE)
                .iter()
                .map(|v| v.to_str().unwrap().to_owned())
                .collect();
            assert!(
                challenges[0].starts_with("Basic realm=\"stube\""),
                "{challenges:?}"
            );
            assert!(challenges[1].starts_with("Bearer"), "{challenges:?}");
            assert_eq!(body, "", "protocol pipeline errors have empty bodies");
        }
    }

    #[test]
    fn startup_fails_without_verifiers() {
        let tokens: Arc<dyn TokenVerifier> = Arc::new(FakeVerifier::default());
        let passwords: Arc<dyn AppPasswordVerifier> = Arc::new(FakeAppPasswordVerifier::default());

        let missing_token = Verifiers::builder()
            .app_password(Arc::clone(&passwords))
            .build();
        let missing_password = Verifiers::builder().token(Arc::clone(&tokens)).build();

        assert_eq!(missing_token.unwrap_err(), MissingVerifier::Token);
        assert_eq!(missing_password.unwrap_err(), MissingVerifier::AppPassword);
        assert!(
            Verifiers::builder()
                .token(tokens)
                .app_password(passwords)
                .build()
                .is_ok()
        );
    }

    #[test]
    fn startup_refuses_a_web_origin_no_browser_sends() {
        for origin in [
            "",
            "https://Home.example",
            "https://home.example/",
            "home.example",
            "https://home.example/app",
        ] {
            let built = Verifiers::builder()
                .token(Arc::new(FakeVerifier::default()))
                .app_password(Arc::new(FakeAppPasswordVerifier::default()))
                .web_session(Arc::new(FakeWebSessions::default()), origin)
                .build();
            assert_eq!(built.unwrap_err(), MissingVerifier::WebOrigin, "{origin}");
            let added = Verifiers::builder()
                .token(Arc::new(FakeVerifier::default()))
                .app_password(Arc::new(FakeAppPasswordVerifier::default()))
                .build()
                .unwrap()
                .with_web_session(Arc::new(FakeWebSessions::default()), origin);
            assert_eq!(added.unwrap_err(), MissingVerifier::WebOrigin, "{origin}");
        }
    }

    fn web_app() -> (Router, FakeWebSessions) {
        let (verifiers, sessions) = web_verifiers();
        (app_with_verifiers(&verifiers), sessions)
    }

    const COOKIE: (&str, &str) = WEB_COOKIE;

    #[tokio::test]
    async fn cookie_used_without_authorization_header() {
        let (app, sessions) = web_app();
        for headers in [
            vec![COOKIE, ("sec-fetch-site", "same-origin")],
            // A browser without fetch metadata.
            vec![COOKIE],
        ] {
            let (status, _, body) = send(app.clone(), "GET", "/api/files/v1/me", &headers).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::OK, "user|true|tok-web")
            );
        }
        assert_eq!(
            sessions.seen(),
            vec![("GET".to_owned(), "/api/files/v1/me".to_owned()); 2]
        );

        // An unknown session is a rejected credential, on public routes too.
        for path in ["/api/files/v1/me", "/api/files/v1/public"] {
            let (status, headers, body) = send(
                app.clone(),
                "GET",
                path,
                &[("cookie", "__Host-stube_web=gone")],
            )
            .await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
            assert_eq!(headers[WWW_AUTHENTICATE], "Bearer error=\"invalid_token\"");
            assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
        }
        // A failing session store passes as it is.
        let (status, _, _) = send(
            app,
            "GET",
            "/api/files/v1/me",
            &[("cookie", "__Host-stube_web=broken")],
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[tokio::test]
    async fn bearer_wins_over_cookie() {
        let (app, sessions) = web_app();
        let (status, _, body) = send(
            app.clone(),
            "GET",
            "/api/files/v1/me",
            &[COOKIE, ("authorization", "Bearer good")],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "user|true|tok-1"));

        // A rejected bearer token does not fall back to the cookie.
        let (status, _, _) = send(
            app,
            "GET",
            "/api/files/v1/me",
            &[COOKIE, ("authorization", "Bearer expired")],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(sessions.seen(), Vec::<(String, String)>::new());
    }

    #[tokio::test]
    async fn protocol_routes_ignore_cookie() {
        let (app, sessions) = web_app();
        let (status, headers, _) = send(
            app.clone(),
            "GET",
            "/dav/files/a.txt",
            &[COOKIE, ("sec-fetch-site", "same-origin")],
        )
        .await;
        // Without credentials, the protocol challenge, as if no cookie were sent.
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(headers.get_all(WWW_AUTHENTICATE).iter().count(), 2);

        let (status, _, body) = send(
            app,
            "GET",
            "/dav/files/a.txt",
            &[COOKIE, ("authorization", &basic("alice", "pw"))],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "app-1"));
        assert_eq!(sessions.seen(), Vec::<(String, String)>::new());
    }

    #[tokio::test]
    async fn cross_site_fetch_ignores_cookie() {
        let (app, sessions) = web_app();
        for site in ["cross-site", "same-site", "bogus", ""] {
            let (status, _, body) = send(
                app.clone(),
                "GET",
                "/api/files/v1/public",
                &[COOKIE, ("sec-fetch-site", site)],
            )
            .await;
            // Anonymous, not rejected.
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::OK, "public:false"),
                "{site}"
            );
            let (status, _, body) = send(
                app.clone(),
                "POST",
                "/api/files/v1/notes",
                &[COOKIE, ("sec-fetch-site", site), ("x-stube-csrf", "csrf-1")],
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::OK, "anonymous"),
                "{site}"
            );
        }
        assert_eq!(sessions.seen(), Vec::<(String, String)>::new());
    }

    #[tokio::test]
    async fn fetch_site_none_only_for_safe_methods() {
        let (app, _) = web_app();
        for method in ["GET", "HEAD"] {
            let (status, _, _) = send(
                app.clone(),
                method,
                "/api/files/v1/me",
                &[COOKIE, ("sec-fetch-site", "none")],
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{method}");
        }
        let (status, _, body) = send(
            app,
            "POST",
            "/api/files/v1/notes",
            &[
                COOKIE,
                ("sec-fetch-site", "none"),
                ("x-stube-csrf", "csrf-1"),
            ],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "anonymous"));
    }

    #[tokio::test]
    async fn without_an_authenticator_every_session_is_rejected() {
        let app = app_with(FakeVerifier::default(), FakeAppPasswordVerifier::default());
        let (status, _, _) = send(app, "GET", "/api/files/v1/public", &[COOKIE]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
