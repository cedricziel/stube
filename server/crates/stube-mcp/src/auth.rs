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
use std::time::Instant;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use http::header::{AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use stube_gateway::HouseholdBinding;
use stube_sdk::TokenVerifier;
use stube_sdk::{
    AccountId, BoxFuture, CoreProblem, HouseholdId, Principal, PrincipalKind, Problem,
};

/// The membership rule the MCP endpoint enforces, as the gateway does per request.
pub trait Membership: Send + Sync {
    /// Whether `household` accepts `account`'s requests, or the problem that kept it from
    /// being told.
    fn active(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> BoxFuture<'_, Result<bool, Problem>>;
}

impl Membership for HouseholdBinding {
    fn active(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> BoxFuture<'_, Result<bool, Problem>> {
        Box::pin(HouseholdBinding::active(self, household, account))
    }
}

/// What the auth layer needs.
#[derive(Clone)]
pub struct AuthState {
    verifier: Arc<dyn TokenVerifier>,
    membership: Arc<dyn Membership>,
    challenge: HeaderValue,
    requests: Arc<crate::limits::KeyedLimit>,
    approvals: Arc<crate::approvals::Cache>,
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
        requests: Arc<crate::limits::KeyedLimit>,
        approvals: Arc<crate::approvals::Cache>,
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
            requests,
            approvals,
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
    let recheck = Recheck::new(
        Arc::clone(&state.verifier),
        Arc::clone(&state.membership),
        &token,
    );
    let principal = match recheck.principal().await {
        Ok(principal) => principal,
        // An outage says nothing about the token: the client must not drop it.
        Err(problem) if problem.status().is_server_error() => return outage(&problem),
        Err(_) => return challenge(&state, Some("invalid_token")),
    };
    let (Some(household), Some(account), Some(client)) = (
        principal.household_id(),
        principal.account_id(),
        principal.client_id(),
    ) else {
        return challenge(&state, Some("invalid_token"));
    };
    // The client's own bucket, before the body is read.
    if !state
        .requests
        .acquire(&format!("{household}/{}", client.as_str()))
    {
        return Problem::core(CoreProblem::RateLimited).into_response();
    }
    let approval = match state
        .approvals
        .lookup(household, account, client, Instant::now())
        .await
    {
        Ok(Some(approval)) => approval,
        Ok(None) => return challenge(&state, Some("invalid_token")),
        Err(problem) => return outage(&problem),
    };
    request
        .extensions_mut()
        .insert(Approved(Arc::new(approval)));
    request.extensions_mut().insert(recheck);
    request.extensions_mut().insert(principal);
    next.run(request).await
}

/// Checks a request's own credential again, for a call that waited for its person.
#[derive(Clone)]
pub struct Recheck {
    verifier: Arc<dyn TokenVerifier>,
    membership: Arc<dyn Membership>,
    token: Arc<str>,
}

impl std::fmt::Debug for Recheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recheck").finish_non_exhaustive()
    }
}

impl Recheck {
    /// The check of `token` by `verifier` and `membership`.
    #[must_use]
    pub fn new(
        verifier: Arc<dyn TokenVerifier>,
        membership: Arc<dyn Membership>,
        token: &str,
    ) -> Self {
        Self {
            verifier,
            membership,
            token: token.into(),
        }
    }

    /// Who the credential stands for now: an agent with a household, an account and a
    /// client, whose household still accepts them.
    ///
    /// # Errors
    ///
    /// `unauthenticated` when it no longer counts, and a server problem when that could not
    /// be told.
    pub async fn principal(&self) -> Result<Principal, Problem> {
        let unauthenticated = || Problem::core(CoreProblem::Unauthenticated);
        let principal = match self.verifier.verify(&self.token).await {
            Err(problem) if !problem.status().is_server_error() => return Err(unauthenticated()),
            verified => verified?,
        };
        // The audit log and the approval are keyed by the client: a token without one is not
        // usable, rather than served as an anonymous client.
        let named = principal
            .client_id()
            .is_some_and(|client| !client.as_str().is_empty());
        let (Some(household), Some(account), true, PrincipalKind::Agent) = (
            principal.household_id(),
            principal.account_id(),
            named,
            principal.kind(),
        ) else {
            return Err(unauthenticated());
        };
        if self.membership.active(household, Some(account)).await? {
            Ok(principal)
        } else {
            Err(unauthenticated())
        }
    }
}

/// `500 internal` for a check that failed on the server's side, without its detail.
fn outage(problem: &Problem) -> Response {
    tracing::warn!(status = %problem.status(), "could not check a credential for /mcp");
    Problem::core(CoreProblem::Internal).into_response()
}

/// The approval this request runs under.
#[derive(Debug, Clone)]
pub struct Approved(pub Arc<crate::approvals::Approval>);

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
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use serde_json::Value;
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
        fn active(
            &self,
            _: HouseholdId,
            _: Option<AccountId>,
        ) -> BoxFuture<'_, Result<bool, Problem>> {
            Box::pin(async { Ok(true) })
        }
    }

    /// Membership that accepts nobody.
    struct Nobody;

    impl Membership for Nobody {
        fn active(
            &self,
            _: HouseholdId,
            _: Option<AccountId>,
        ) -> BoxFuture<'_, Result<bool, Problem>> {
            Box::pin(async { Ok(false) })
        }
    }

    fn agent() -> Principal {
        Principal::mint(PrincipalKind::Agent, Jti::new("t"), Scopes::default())
            .with_household_id(HouseholdId::new())
            .with_account_id(AccountId::new())
            .with_client_id(stube_sdk::ClientId::new("agent"))
    }

    /// Every agent is approved.
    struct Approved;

    impl crate::approvals::Approvals for Approved {
        fn lookup(
            &self,
            _: HouseholdId,
            _: AccountId,
            _: &stube_sdk::ClientId,
        ) -> BoxFuture<'_, Result<Option<crate::approvals::Approval>, Problem>> {
            Box::pin(async {
                Ok(Some(crate::approvals::Approval {
                    tool_snapshot: Vec::new(),
                    scopes: Vec::new(),
                    unattended_writes: false,
                    version: 1,
                }))
            })
        }
    }

    fn approvals() -> Arc<crate::approvals::Cache> {
        Arc::new(crate::approvals::Cache::new(Arc::new(Approved)))
    }

    /// An approval with `snapshot`, or none.
    struct Snapshot(Option<Vec<String>>);

    impl crate::approvals::Approvals for Snapshot {
        fn lookup(
            &self,
            _: HouseholdId,
            _: AccountId,
            _: &stube_sdk::ClientId,
        ) -> BoxFuture<'_, Result<Option<crate::approvals::Approval>, Problem>> {
            let approval = self
                .0
                .clone()
                .map(|tool_snapshot| crate::approvals::Approval {
                    tool_snapshot,
                    scopes: Vec::new(),
                    unattended_writes: false,
                    version: 1,
                });
            Box::pin(async move { Ok(approval) })
        }
    }

    /// An approval for one client id only, counting its lookups.
    struct OnlyClient(&'static str, AtomicUsize);

    impl crate::approvals::Approvals for OnlyClient {
        fn lookup(
            &self,
            household: HouseholdId,
            account: AccountId,
            client: &stube_sdk::ClientId,
        ) -> BoxFuture<'_, Result<Option<crate::approvals::Approval>, Problem>> {
            self.1.fetch_add(1, Ordering::SeqCst);
            let approved = client.as_str() == self.0;
            let _ = (household, account);
            Box::pin(async move {
                Ok(approved.then(|| crate::approvals::Approval {
                    tool_snapshot: Vec::new(),
                    scopes: Vec::new(),
                    unattended_writes: false,
                    version: 1,
                }))
            })
        }
    }

    fn app(principal: Principal, membership: Arc<dyn Membership>) -> Router {
        app_approving(principal, membership, approvals())
    }

    fn app_approving(
        principal: Principal,
        membership: Arc<dyn Membership>,
        approvals: Arc<crate::approvals::Cache>,
    ) -> Router {
        let state = AuthState::new(
            Arc::new(Fixed {
                token: "good",
                principal,
            }),
            membership,
            &["core:read".to_owned()],
            "https://home.example.org",
            Arc::new(crate::limits::KeyedLimit::new(600, 120)),
            approvals,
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
    async fn token_without_client_id_is_rejected() {
        let principal = Principal::mint(PrincipalKind::Agent, Jti::new("t"), Scopes::default())
            .with_household_id(HouseholdId::new())
            .with_account_id(AccountId::new());

        let (status, headers) = send(app(principal, Arc::new(Anyone)), Some("good"), "{}").await;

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
    async fn empty_client_id_is_rejected_even_with_matching_approval() {
        let principal = agent().with_client_id(stube_sdk::ClientId::new(""));
        let approvals = Arc::new(OnlyClient("", AtomicUsize::new(0)));
        let cache = Arc::new(crate::approvals::Cache::new(approvals.clone()));

        let (status, _) = send(
            app_approving(principal, Arc::new(Anyone), cache),
            Some("good"),
            "{}",
        )
        .await;

        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            approvals.1.load(Ordering::SeqCst),
            0,
            "an approval was looked up"
        );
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

    /// A verifier, membership and approval store whose database is down.
    struct Down;

    impl TokenVerifier for Down {
        fn verify<'a>(&'a self, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }
    }

    impl Membership for Down {
        fn active(
            &self,
            _: HouseholdId,
            _: Option<AccountId>,
        ) -> BoxFuture<'_, Result<bool, Problem>> {
            Box::pin(async { Err(Problem::core(CoreProblem::Internal)) })
        }
    }

    /// A 401 would make the client drop its token, and count against its address.
    #[tokio::test]
    async fn an_outage_is_500_and_not_a_bad_token() {
        let good = || {
            Arc::new(Fixed {
                token: "good",
                principal: agent(),
            })
        };
        let cases: [(Arc<dyn TokenVerifier>, Arc<dyn Membership>); 2] =
            [(Arc::new(Down), Arc::new(Anyone)), (good(), Arc::new(Down))];
        for (verifier, membership) in cases {
            let state = AuthState::new(
                verifier,
                membership,
                &["core:read".to_owned()],
                "https://home.example.org",
                Arc::new(crate::limits::KeyedLimit::new(600, 120)),
                approvals(),
            );
            let routes = Router::new().route("/", axum::routing::post(|_: String| async { "ok" }));
            let (status, headers) = send(with_auth(routes, state), Some("good"), "{}").await;

            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
            assert!(!headers.contains_key(WWW_AUTHENTICATE));
        }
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

    fn agent_with(scopes: &[&str]) -> Principal {
        Principal::mint(
            PrincipalKind::Agent,
            Jti::new("t"),
            scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        )
        .with_household_id(HouseholdId::new())
        .with_account_id(AccountId::new())
        .with_client_id(stube_sdk::ClientId::new("client"))
    }

    /// The endpoint behind the bearer layer, with `catalog`'s tool scopes.
    fn gated(
        principal: Principal,
        catalog: std::collections::HashMap<String, Vec<String>>,
        tool: &str,
    ) -> Router {
        let state = AuthState::new(
            Arc::new(Fixed {
                token: "good",
                principal,
            }),
            Arc::new(Anyone),
            &["core:read".to_owned()],
            "https://home.example.org",
            Arc::new(crate::limits::KeyedLimit::new(600, 120)),
            Arc::new(crate::approvals::Cache::new(Arc::new(Snapshot(Some(
                vec![tool.to_owned()],
            ))))),
        );
        with_auth(
            crate::endpoint::router(
                &crate::config::McpConfig::default(),
                "https://home.example.org",
                Arc::new(crate::catalog::Catalog::with_scopes(catalog)),
                enablement(),
                dispatch(),
                audit(),
            ),
            state,
        )
    }

    /// An audit log that keeps its rows in memory.
    fn audit() -> Arc<crate::audit::Audit> {
        let sealer =
            stube_db::sealer::PgSealer::new(stube_db::sealer::KeyRing::generate(1).unwrap().0);
        Arc::new(crate::audit::Audit::new(
            Arc::new(crate::audit::Memory::default()),
            &sealer,
        ))
    }

    /// A dispatcher for a test that never reaches a module.
    fn dispatch() -> Arc<dyn crate::pipeline::Dispatch> {
        struct NoDispatch;

        impl crate::pipeline::Dispatch for NoDispatch {
            fn call<'a>(
                &'a self,
                _: &'a str,
                _: &'a str,
                _: &'a dyn stube_sdk::mcp::ToolCallCtx,
                _: serde_json::Value,
            ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
                Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
            }
        }

        Arc::new(NoDispatch)
    }

    /// Module choices that answer without a database.
    fn enablement() -> Arc<crate::catalog::Enablement> {
        struct AllOn;

        impl stube_sdk::household_modules::HouseholdModules for AllOn {
            fn is_enabled<'a>(
                &'a self,
                _: HouseholdId,
                _: &'a str,
            ) -> BoxFuture<'a, Result<bool, Problem>> {
                Box::pin(async { Ok(true) })
            }

            fn enabled_set(
                &self,
                _: HouseholdId,
            ) -> BoxFuture<'_, Result<std::collections::BTreeSet<String>, Problem>> {
                Box::pin(async { Ok(std::collections::BTreeSet::new()) })
            }
        }

        Arc::new(crate::catalog::Enablement::new(Arc::new(AllOn)))
    }

    /// A `tools/call` for `tool` as the 2026-07-28 rules require it.
    fn tool_call(tool: &str) -> Request<Body> {
        Request::post("/")
            .header(header::HOST, "home.example.org")
            .header(AUTHORIZATION, "Bearer good")
            .header(header::CONTENT_TYPE, "application/json")
            .header("mcp-protocol-version", "2026-07-28")
            .header("mcp-method", "tools/call")
            .header("mcp-name", tool)
            .body(Body::from(
                serde_json::json!({
                    "jsonrpc": "2.0", "id": 1, "method": "tools/call",
                    "params": {"name": tool, "arguments": {}},
                })
                .to_string(),
            ))
            .unwrap()
    }

    #[tokio::test]
    async fn read_token_cannot_call_write_tool() {
        let catalog = std::collections::HashMap::from([(
            "files_create".to_owned(),
            vec!["files:write".to_owned()],
        )]);

        let response = gated(agent_with(&["files:read"]), catalog, "files_create")
            .oneshot(tool_call("files_create"))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let challenge = response
            .headers()
            .get(WWW_AUTHENTICATE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned();
        assert!(
            challenge.contains("error=\"insufficient_scope\""),
            "{challenge}"
        );
        assert!(challenge.contains("scope=\"files:write\""), "{challenge}");
    }

    #[tokio::test]
    async fn admin_tool_challenge_lists_core_admin() {
        let catalog = std::collections::HashMap::from([(
            "core_jobs".to_owned(),
            vec!["core:read".to_owned(), "core:admin".to_owned()],
        )]);

        let response = gated(agent_with(&["core:read"]), catalog, "core_jobs")
            .oneshot(tool_call("core_jobs"))
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(
            response
                .headers()
                .get(WWW_AUTHENTICATE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("scope=\"core:admin\"")
        );
    }

    #[tokio::test]
    async fn a_tool_added_after_the_approval_is_unknown() {
        let catalog = std::collections::HashMap::from([(
            "demo_new".to_owned(),
            vec!["demo:read".to_owned()],
        )]);
        let state = AuthState::new(
            Arc::new(Fixed {
                token: "good",
                principal: agent_with(&["demo:read"]),
            }),
            Arc::new(Anyone),
            &["core:read".to_owned()],
            "https://home.example.org",
            Arc::new(crate::limits::KeyedLimit::new(600, 120)),
            Arc::new(crate::approvals::Cache::new(Arc::new(Snapshot(Some(
                vec!["demo_old".to_owned()],
            ))))),
        );

        let response = with_auth(
            crate::endpoint::router(
                &crate::config::McpConfig::default(),
                "https://home.example.org",
                Arc::new(crate::catalog::Catalog::with_scopes(catalog)),
                enablement(),
                dispatch(),
                audit(),
            ),
            state,
        )
        .oneshot(tool_call("demo_new"))
        .await
        .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap();
        let document: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(document["error"]["code"], -32602);
        assert!(
            document["error"]["message"]
                .as_str()
                .unwrap()
                .contains("demo_new")
        );
    }

    #[tokio::test]
    async fn an_agent_without_an_approval_is_rejected() {
        let state = AuthState::new(
            Arc::new(Fixed {
                token: "good",
                principal: agent_with(&[]),
            }),
            Arc::new(Anyone),
            &["core:read".to_owned()],
            "https://home.example.org",
            Arc::new(crate::limits::KeyedLimit::new(600, 120)),
            Arc::new(crate::approvals::Cache::new(Arc::new(Snapshot(None)))),
        );

        let response = with_auth(
            crate::endpoint::router(
                &crate::config::McpConfig::default(),
                "https://home.example.org",
                Arc::new(crate::catalog::Catalog::default()),
                enablement(),
                dispatch(),
                audit(),
            ),
            state,
        )
        .oneshot(tool_call("core_whoami"))
        .await
        .unwrap();

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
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
