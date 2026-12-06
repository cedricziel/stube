//! Calling identity's `/api/v1` routes without the gateway: the test puts the
//! principal into the request extensions, as the gateway's authentication
//! layer does, and the routes run on a `core` module context.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

use axum::body::Body;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::Value;
use stube_identity::api::{ApiHandle, ApiServices};
use stube_sdk::authz::Authz;
use stube_sdk::ctx::ModuleCtxBuilder;
use stube_sdk::principal::{ClientId, Jti, PrincipalKind, Scopes};
use stube_sdk::scope::TxSource;
use stube_sdk::{
    AccountId, BoxFuture, Capability, CoreProblem, Cursors, HouseholdId, Manifest, ModuleMetrics,
    Principal, Problem, Role, SharedMetrics,
};
use time::OffsetDateTime;
use tower::ServiceExt as _;

use super::Fixture;

/// Every module is on in every household.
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

/// A response: status, headers and the body as JSON (`Null` when empty).
#[derive(Debug)]
pub struct Response {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: Value,
    /// The body as text.
    pub text: String,
}

impl Response {
    /// The problem type of an error response.
    #[must_use]
    pub fn problem(&self) -> &str {
        self.body["type"].as_str().unwrap_or_default()
    }
}

/// Identity's REST routes mounted at `/api/v1`.
#[derive(Debug, Clone)]
pub struct Api {
    router: axum::Router,
}

impl Api {
    /// Sends `method path` as `principal` with an optional JSON body and
    /// extra headers.
    pub async fn send(
        &self,
        principal: &Principal,
        method: Method,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, &str)],
    ) -> Response {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/api/v1{path}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(json) => {
                request = request.header("content-type", "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        let mut request = request.body(body).unwrap();
        request.extensions_mut().insert(principal.clone());
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        let body = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::Null)
        };
        Response {
            status,
            headers,
            body,
            text,
        }
    }

    /// `GET path` as `principal`.
    pub async fn get(&self, principal: &Principal, path: &str) -> Response {
        self.send(principal, Method::GET, path, None, &[]).await
    }
}

impl Fixture {
    /// The services behind identity's REST routes, for `https://home.example`.
    #[must_use]
    pub fn api_services(&self) -> ApiServices {
        ApiServices::new(
            self.db().clone(),
            self.sealer.clone(),
            &super::authenticator::ORIGIN.parse().unwrap(),
            self.clock.clone(),
        )
        .unwrap()
    }

    /// Identity's REST routes, mounted as the gateway mounts core routes.
    pub async fn api(&self) -> Api {
        self.api_from(self.api_services()).await
    }

    /// Identity's REST routes served by `services`.
    pub async fn api_from(&self, services: ApiServices) -> Api {
        stube_identity::oauth::clients::Clients::new(self.db().clone(), self.clock.clone())
            .seed_first_party(&super::authenticator::ORIGIN.parse().unwrap())
            .await
            .unwrap();
        let handle = ApiHandle::default();
        handle.set(services);
        let manifest = Manifest::new("core", "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz]);
        let builtins = stube_authz::builtins::builtins();
        let schema =
            stube_authz::schema::compile(builtins.iter().map(|def| ("core", def))).unwrap();
        let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(Arc::new(schema)));
        let source: Arc<dyn TxSource> = Arc::new(self.tx_source());
        let ctx = ModuleCtxBuilder::new(
            &manifest,
            Value::Null,
            ModuleMetrics::new("core", Arc::new(SharedMetrics::default())),
        )
        .sealer(self.sealer.clone())
        .household_modules(Arc::new(AllOn))
        .cursors(Arc::new(NoCursors))
        .service::<dyn Authz>(Capability::Authz, authz)
        .tx_source(source)
        .build()
        .unwrap();
        let mut router = axum::Router::new();
        for spec in stube_identity::api::routes(&handle) {
            router = router.route(&format!("/api/v{}{}", spec.major, spec.path), spec.handler);
        }
        Api {
            router: router.with_state(ctx),
        }
    }

    /// A first-party (`stube-app`) user principal of `account` in
    /// `household`, authenticated just now.
    #[must_use]
    pub fn principal(
        &self,
        account: AccountId,
        household: Option<(HouseholdId, Role)>,
        scopes: &[&str],
    ) -> Principal {
        let mut principal = Principal::mint(
            PrincipalKind::User,
            Jti::new(uuid::Uuid::now_v7().to_string()),
            scopes.iter().copied().collect::<Scopes>(),
        )
        .with_account_id(account)
        .with_client_id(ClientId::new(stube_identity::oauth::clients::APP_CLIENT_ID))
        .with_auth_time(self.now());
        if let Some((household, role)) = household {
            principal = principal
                .with_household_id(household)
                .with_membership_role(role);
        }
        principal
    }

    /// The fixture clock's time.
    #[must_use]
    pub fn now(&self) -> OffsetDateTime {
        stube_identity::clock::Clock::now(self.clock.as_ref())
    }
}

/// Cursors for routes that never page.
struct NoCursors;

impl Cursors for NoCursors {
    fn seal(&self, _: &Principal, _: &str, _: [u8; 32], _: &Value) -> Result<String, Problem> {
        Err(Problem::core(CoreProblem::Internal))
    }

    fn open(&self, _: &Principal, _: &str, _: [u8; 32], _: &str) -> Result<Value, Problem> {
        Err(Problem::core(CoreProblem::Validation))
    }
}
