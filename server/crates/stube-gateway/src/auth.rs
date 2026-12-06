//! Authentication (design §5, layer 9): a bearer token goes to the [`TokenVerifier`],
//! HTTP Basic with an app password to the [`AppPasswordVerifier`] on routes that accept
//! one (protocol routes), and the verified [`Principal`] goes into the request
//! extensions for the handler's extractor. A request without credentials goes on as
//! anonymous, except on protocol routes, whose clients learn from the `401` challenge
//! which credentials to send. A rejected credential is `401` on every route, public
//! ones included: a client must not mistake an expired token for anonymous access.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;

use axum::extract::{MatchedPath, Request};
use axum::middleware::{self, Next};
use axum::response::Response;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use http::HeaderValue;
use http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use stube_sdk::{
    AppPasswordVerifier, AuthMethods, BoxFuture, CoreProblem, Principal, Problem, TokenVerifier,
};

use crate::errors::rejection;
use crate::table::RouteEntry;

/// The credential verifiers the gateway authenticates with. Both are required: a server
/// without them would serve every route anonymously.
#[derive(Clone)]
pub struct Verifiers {
    token: Arc<dyn TokenVerifier>,
    app_password: Arc<dyn AppPasswordVerifier>,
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
}

impl std::fmt::Debug for VerifiersBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VerifiersBuilder")
            .field("token", &self.token.is_some())
            .field("app_password", &self.app_password.is_some())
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
}

impl Verifiers {
    /// A builder without verifiers.
    #[must_use]
    pub fn builder() -> VerifiersBuilder {
        VerifiersBuilder::default()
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

    /// Both verifiers.
    ///
    /// # Errors
    ///
    /// The first verifier that was not set.
    pub fn build(self) -> Result<Verifiers, MissingVerifier> {
        Ok(Verifiers {
            token: self.token.ok_or(MissingVerifier::Token)?,
            app_password: self.app_password.ok_or(MissingVerifier::AppPassword)?,
        })
    }
}

/// Puts the authentication layer around `routes`. The route lookup layer must wrap the
/// result: it reads the route's entry.
pub(crate) fn with_authentication(routes: Router, verifiers: Verifiers) -> Router {
    routes.layer(middleware::from_fn(move |request: Request, next: Next| {
        let verifiers = verifiers.clone();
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

fn credentials(request: &Request) -> Credentials {
    let Some(header) = request.headers().get(AUTHORIZATION) else {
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
const VERIFY_TIMEOUT: Duration = Duration::from_secs(10);

/// The matched path template, for logs: paths can name private files.
pub(crate) fn template(request: &Request) -> Option<String> {
    request
        .extensions()
        .get::<MatchedPath>()
        .map(|matched| matched.as_str().to_owned())
}

/// `verifying`, or `500 internal` once [`VERIFY_TIMEOUT`] passes.
async fn within_limit(
    verifying: BoxFuture<'_, Result<Principal, Problem>>,
    route: Option<&str>,
) -> Result<Principal, Problem> {
    tokio::time::timeout(VERIFY_TIMEOUT, verifying)
        .await
        .unwrap_or_else(|_| {
            tracing::error!(?route, "credential verification timed out");
            Err(Problem::core(CoreProblem::Internal))
        })
}

async fn authenticate(verifiers: &Verifiers, mut request: Request, next: Next) -> Response {
    let Some(entry) = request.extensions().get::<Arc<RouteEntry>>().cloned() else {
        tracing::error!(route = ?template(&request), "no route entry to authenticate");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    let app_passwords = entry.meta.auth == AuthMethods::BearerOrAppPassword;
    let route = template(&request);
    let verified = match credentials(&request) {
        Credentials::None if app_passwords => return challenge(app_passwords, None),
        Credentials::None => None,
        Credentials::Bearer(token) => {
            Some(within_limit(verifiers.token.verify(&token), route.as_deref()).await)
        }
        Credentials::Basic(user, password) if app_passwords => Some(
            within_limit(
                verifiers.app_password.verify(&user, &password),
                route.as_deref(),
            )
            .await,
        ),
        Credentials::Basic(..) => return challenge(app_passwords, Some("invalid_token")),
        Credentials::Malformed => return challenge(app_passwords, Some("invalid_request")),
    };
    match verified {
        None => {}
        Some(Ok(principal)) => {
            request.extensions_mut().insert::<Principal>(principal);
        }
        // A failure of the verifier itself (its store is down) passes as it is; every
        // other answer is a rejection of the credential.
        Some(Err(problem)) if problem.status().is_server_error() => return rejection(problem),
        Some(Err(_)) => return challenge(app_passwords, Some("invalid_token")),
    }
    next.run(request).await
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

    use axum::routing::{any, get};
    use http::{Method, StatusCode};
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::{GlobalId, HouseholdId, ProtocolSpec, RouteMeta, RouteSpec};

    use super::*;
    use crate::RouteTable;
    use crate::testing::{
        FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, ctx, send, user,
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
        let verifiers = Verifiers::builder()
            .token(Arc::new(tokens))
            .app_password(Arc::new(passwords))
            .build()
            .unwrap();
        crate::with_error_rendering(
            RouteTable::build(&contributions(vec![files()]).unwrap())
                .unwrap()
                .router(
                    &ctx,
                    &verifiers,
                    &crate::testing::binding(),
                    &crate::testing::rate_limits(),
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
}
