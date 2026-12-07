//! The resource-server side of MCP (mcp-host design D8): the protected-resource metadata an
//! agent reads before it asks for a token, and the scopes a tool may require.

use axum::Json;
use axum::Router;
use axum::routing::get;
use serde_json::{Value, json};

/// The endpoint's path, as the challenge's `resource_metadata` names it.
pub const PROTECTED_RESOURCE_PATH: &str = "/.well-known/oauth-protected-resource/mcp";

/// The scopes a tool can require: the core's and every enabled module's read and write
/// scopes. Grants that only identity understands (`offline_access`, `instance:admin`) are
/// not MCP scopes and are left out.
#[must_use]
pub fn grantable_scopes<'a>(modules: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut scopes = vec![
        "core:read".to_owned(),
        "core:write".to_owned(),
        "core:admin".to_owned(),
    ];
    for module in modules {
        if module == stube_sdk::CORE_ID {
            continue;
        }
        scopes.push(format!("{module}:read"));
        scopes.push(format!("{module}:write"));
    }
    scopes
}

/// The RFC 9728 document for `public_url`'s `/mcp` resource.
#[must_use]
pub fn protected_resource_metadata(public_url: &str, modules: &[&'static str]) -> Value {
    let base = public_url.trim_end_matches('/');
    json!({
        "resource": format!("{base}/mcp"),
        "authorization_servers": [base],
        "bearer_methods_supported": ["header"],
        "resource_name": "Stube",
        "scopes_supported": grantable_scopes(modules.iter().copied()),
    })
}

/// The unauthenticated metadata route, serving the document for `modules`.
pub fn router(public_url: &str, modules: &[&'static str]) -> Router {
    let document = protected_resource_metadata(public_url, modules);
    Router::new().route(
        PROTECTED_RESOURCE_PATH,
        get(move || {
            let document = document.clone();
            async move { Json(document) }
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prm_lists_grantable_scopes_only() {
        let document =
            protected_resource_metadata("https://home.example.org", &["files", "photos"]);
        let scopes: Vec<&str> = document["scopes_supported"]
            .as_array()
            .unwrap()
            .iter()
            .map(|scope| scope.as_str().unwrap())
            .collect();

        for scope in [
            "core:read",
            "core:write",
            "core:admin",
            "files:read",
            "files:write",
            "photos:read",
            "photos:write",
        ] {
            assert!(scopes.contains(&scope), "missing `{scope}`: {scopes:?}");
        }
        assert!(!scopes.contains(&"offline_access"));
        assert!(!scopes.contains(&"instance:admin"));
        assert_eq!(document["resource"], "https://home.example.org/mcp");
        assert_eq!(
            document["authorization_servers"],
            json!(["https://home.example.org"])
        );
        assert_eq!(document["bearer_methods_supported"], json!(["header"]));
        assert_eq!(document["resource_name"], "Stube");
    }
}

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use http::header::{AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use stube_gateway::HouseholdBinding;
use stube_sdk::TokenVerifier;
use stube_sdk::{AccountId, BoxFuture, CoreProblem, HouseholdId, PrincipalKind, Problem};

/// The membership rule the MCP endpoint enforces, as the gateway does per request.
pub trait Membership: Send + Sync {
    /// Whether `household` accepts `account`'s requests.
    fn active(&self, household: HouseholdId, account: Option<AccountId>) -> BoxFuture<'_, bool>;
}

impl Membership for HouseholdBinding {
    fn active(&self, household: HouseholdId, account: Option<AccountId>) -> BoxFuture<'_, bool> {
        Box::pin(async move {
            HouseholdBinding::active(self, household, account).await.unwrap_or_else(|error| {
                tracing::warn!(status = %error.status(), "could not read a household's status for /mcp");
                false
            })
        })
    }
}

/// What the auth layer needs.
#[derive(Clone)]
pub struct AuthState {
    verifier: Arc<dyn TokenVerifier>,
    membership: Arc<dyn Membership>,
    challenge: HeaderValue,
}

impl std::fmt::Debug for AuthState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AuthState").finish_non_exhaustive()
    }
}

impl AuthState {
    /// The state for `verifier` (bound to `Resource::Mcp`), `membership`, the scopes a
    /// challenge names and the server's `origin`.
    #[must_use]
    pub fn new(
        verifier: Arc<dyn TokenVerifier>,
        membership: Arc<dyn Membership>,
        scopes: &[String],
        origin: &str,
    ) -> Self {
        let metadata = format!(
            "{}{}",
            origin.trim_end_matches('/'),
            PROTECTED_RESOURCE_PATH
        );
        Self {
            verifier,
            membership,
            challenge: HeaderValue::from_str(&format!(
                "Bearer resource_metadata=\"{metadata}\", scope=\"{}\"",
                scopes.join(" ")
            ))
            .unwrap_or_else(|_| HeaderValue::from_static("Bearer")),
        }
    }
}

/// Wraps `router` in the bearer layer: the credential comes only from the header, and its
/// failure is a 401 with the protected-resource metadata challenge.
pub fn with_auth(router: Router, state: AuthState) -> Router {
    router.layer(axum::middleware::from_fn_with_state(
        Arc::new(state),
        require_bearer,
    ))
}

/// Rejects a request without a usable agent token before its body is read.
async fn require_bearer(
    State(state): State<Arc<AuthState>>,
    mut request: Request,
    next: Next,
) -> Response {
    // `?access_token=` is ignored: only the header authenticates.
    let Some(token) = bearer(request.headers()) else {
        return challenge(&state, None);
    };
    let Ok(principal) = state.verifier.verify(&token).await else {
        return challenge(&state, Some("invalid_token"));
    };
    if principal.kind() != PrincipalKind::Agent {
        return challenge(&state, Some("invalid_token"));
    }
    let (Some(household), account) = (principal.household_id(), principal.account_id()) else {
        return challenge(&state, Some("invalid_token"));
    };
    if !state.membership.active(household, account).await {
        return challenge(&state, Some("invalid_token"));
    }
    request.extensions_mut().insert(principal);
    next.run(request).await
}

/// A 401 problem with the challenge header.
fn challenge(state: &AuthState, error: Option<&str>) -> Response {
    let mut problem = Problem::core(CoreProblem::Unauthenticated);
    let mut header = state.challenge.clone();
    if let (Some(error), Ok(text)) = (error, header.to_str())
        && let Ok(value) = HeaderValue::from_str(&format!("{text}, error=\"{error}\""))
    {
        header = value;
    }
    problem = problem.with_header(WWW_AUTHENTICATE, header);
    problem.into_response()
}

/// The `Bearer` token of the `Authorization` header, or `None`.
#[must_use]
pub fn bearer(headers: &HeaderMap) -> Option<String> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    (scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty())
        .then(|| token.trim().to_owned())
}

/// A router that answers `not-ready` until it is filled, for a service that needs identity.
#[derive(Clone, Default)]
pub struct LateRouter {
    router: Arc<std::sync::OnceLock<Router>>,
}

impl std::fmt::Debug for LateRouter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LateRouter")
            .field("filled", &self.router.get().is_some())
            .finish()
    }
}

impl LateRouter {
    /// Fills the router; later calls change nothing.
    pub fn set(&self, router: Router) {
        let _ = self.router.set(router);
    }
}

impl tower::Service<Request> for LateRouter {
    type Response = Response;
    type Error = std::convert::Infallible;
    type Future = BoxFuture<'static, Result<Self::Response, Self::Error>>;

    fn poll_ready(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request) -> Self::Future {
        let Some(router) = self.router.get().cloned() else {
            return Box::pin(async { Ok(Problem::core(CoreProblem::NotReady).into_response()) });
        };
        Box::pin(async move {
            Ok(tower::ServiceExt::oneshot(router, request)
                .await
                .unwrap_or_else(|_| Problem::core(CoreProblem::Internal).into_response()))
        })
    }
}

#[cfg(test)]
mod auth_tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use stube_sdk::principal::{Jti, Scopes};
    use stube_sdk::{Principal, Problem};
    use tower::ServiceExt;

    use super::*;

    /// A verifier accepting exactly `token`, answering `principal`.
    struct Fixed {
        token: &'static str,
        principal: Principal,
    }

    impl TokenVerifier for Fixed {
        fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
            Box::pin(async move {
                if bearer == self.token {
                    Ok(self.principal.clone())
                } else {
                    Err(Problem::core(CoreProblem::Unauthenticated))
                }
            })
        }
    }

    /// Membership that accepts everything.
    struct Anyone;

    impl Membership for Anyone {
        fn active(&self, _: HouseholdId, _: Option<AccountId>) -> BoxFuture<'_, bool> {
            Box::pin(async { true })
        }
    }

    /// Membership that accepts nobody.
    struct Nobody;

    impl Membership for Nobody {
        fn active(&self, _: HouseholdId, _: Option<AccountId>) -> BoxFuture<'_, bool> {
            Box::pin(async { false })
        }
    }

    fn agent() -> Principal {
        Principal::mint(PrincipalKind::Agent, Jti::new("t"), Scopes::default())
            .with_household_id(HouseholdId::new())
    }

    fn app(principal: Principal, membership: Arc<dyn Membership>) -> Router {
        let state = AuthState::new(
            Arc::new(Fixed {
                token: "good",
                principal,
            }),
            membership,
            &["core:read".to_owned()],
            "https://home.example.org",
        );
        with_auth(
            Router::new().route("/", axum::routing::post(|_: String| async { "ok" })),
            state,
        )
    }

    async fn send(app: Router, token: Option<&str>, body: &str) -> (StatusCode, HeaderMap) {
        let mut request = Request::post("/").header(header::CONTENT_TYPE, "application/json");
        if let Some(token) = token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let response = app
            .oneshot(request.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap();
        (response.status(), response.headers().clone())
    }

    #[tokio::test]
    async fn missing_token_is_401_with_challenge() {
        let (status, headers) = send(app(agent(), Arc::new(Anyone)), None, "{}").await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let challenge = headers.get(WWW_AUTHENTICATE).unwrap().to_str().unwrap();
        assert!(challenge.starts_with("Bearer resource_metadata=\"https://home.example.org/.well-known/oauth-protected-resource/mcp\", scope=\"core:read\""), "{challenge}");
        assert!(!challenge.contains("error="), "{challenge}");
    }

    #[tokio::test]
    async fn invalid_token_has_invalid_token_error() {
        let (status, headers) = send(app(agent(), Arc::new(Anyone)), Some("bad"), "{}").await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(
            headers
                .get(WWW_AUTHENTICATE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("error=\"invalid_token\"")
        );
    }

    #[tokio::test]
    async fn service_and_link_tokens_are_rejected() {
        for kind in [PrincipalKind::Service, PrincipalKind::Link] {
            let principal = Principal::mint(kind, Jti::new("t"), Scopes::default())
                .with_household_id(HouseholdId::new());
            let (status, _) = send(app(principal, Arc::new(Anyone)), Some("good"), "{}").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{kind:?}");
        }
    }

    #[tokio::test]
    async fn token_without_household_is_rejected() {
        let principal = Principal::mint(PrincipalKind::Agent, Jti::new("t"), Scopes::default());

        let (status, _) = send(app(principal, Arc::new(Anyone)), Some("good"), "{}").await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn removed_member_is_rejected() {
        let (status, _) = send(app(agent(), Arc::new(Nobody)), Some("good"), "{}").await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn an_agent_of_an_active_household_passes() {
        let (status, _) = send(app(agent(), Arc::new(Anyone)), Some("good"), "{}").await;

        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_query_string_token_is_ignored() {
        let request = Request::post("/?access_token=good")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();

        let response = app(agent(), Arc::new(Anyone))
            .oneshot(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn unauthenticated_body_is_never_read() {
        let read = Arc::new(AtomicBool::new(false));
        let body = Body::from_stream(futures_util::stream::once({
            let read = Arc::clone(&read);
            async move {
                read.store(true, Ordering::SeqCst);
                Ok::<_, std::io::Error>("{}")
            }
        }));

        let response = app(agent(), Arc::new(Anyone))
            .oneshot(
                Request::post("/")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body)
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(!read.load(Ordering::SeqCst), "the body was polled");
    }

    #[test]
    fn bearer_only_reads_the_authorization_header() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, "Basic dXNlcjpwYXNz".parse().unwrap());
        assert_eq!(bearer(&headers), None);
        headers.insert(AUTHORIZATION, "Bearer  token  ".parse().unwrap());
        assert_eq!(bearer(&headers).as_deref(), Some("token"));
    }
}
