//! The gateway over a test core whose routes answer who called them, with
//! web sessions authenticated by the BFF.

use std::sync::Arc;

use super::{Browser, Harness, ORIGIN};
use axum::body::Body;
use axum::routing::get;
use http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use stube_identity::tokens::verify::Resource;
use stube_sdk::contributions::{Collected, collect};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::openapi::openapi::path::Operation;
use stube_sdk::{
    BoxFuture, ClientId, Contributions, CoreProblem, HouseholdId, Manifest, Module, ModuleCtx,
    ModuleError, ModulesConfig, Principal, Problem, Registry, RouteMeta, RouteSpec, ScopeLevel,
    Validators,
};
use tower::ServiceExt as _;

/// What a route answers: the principal's client, family, account and
/// household.
async fn whoami(principal: Principal) -> String {
    format!(
        "{}|{}|{}|{}",
        principal.client_id().map_or("", ClientId::as_str),
        principal
            .session_id()
            .map_or_else(String::new, |s| s.uuid().to_string()),
        principal
            .account_id()
            .map_or_else(String::new, |a| a.to_string()),
        principal
            .household_id()
            .map_or_else(String::new, |h| h.to_string()),
    )
}

/// The core with a household route, an instance-admin route and a
/// bearer-only route.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, c: &mut Contributions) -> Result<(), ModuleError> {
        c.add(RouteSpec::new(
            1,
            Method::GET,
            "/household",
            get(whoami),
            Operation::new(),
        ))
        .add(
            RouteSpec::new(
                1,
                Method::GET,
                "/admin/accounts",
                get(whoami),
                Operation::new(),
            )
            .with_meta(
                RouteMeta::rest(&Method::GET)
                    .with_scope(ScopeLevel::ExtraOnly)
                    .with_extra_scope("instance:admin"),
            ),
        )
        // Stands for `/mcp`, whose layer (mcp-host 3.2) reads only the
        // `Authorization` header, like a bearer-only route.
        .add(
            RouteSpec::new(1, Method::GET, "/mcp", get(whoami), Operation::new()).with_meta(
                RouteMeta::rest(&Method::GET).with_auth(stube_sdk::AuthMethods::Bearer),
            ),
        );
        Ok(())
    }
}

struct AllModulesOn;

impl HouseholdModules for AllModulesOn {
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

/// The gateway over [`Core`], authenticating web sessions with the BFF.
pub fn api(h: &Harness) -> axum::Router {
    let verifiers = stube_gateway::Verifiers::builder()
        .token(h.identity.token_verifier(Resource::Api))
        .app_password(Arc::new(DenyPasswords))
        .web_session(Arc::new(stube_web::WebSessions::new(h.bff.clone())), ORIGIN)
        .build()
        .unwrap();
    let mut registry = Registry::default();
    registry.register_core(Box::new(Core)).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    let Collected { contributions, .. } = collect(&order, &validators).unwrap();
    let modules: Arc<dyn HouseholdModules> = Arc::new(AllModulesOn);
    let sealer = h.bff.sealer.clone();
    let ctx_modules = modules.clone();
    let ctx = move |id: &'static str| -> ModuleCtx {
        let manifest = Manifest::new(id, "0.1.0").contract("^1");
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(id, Arc::new(SharedMetrics::default())),
        )
        .sealer(sealer.clone())
        .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer.clone())))
        .household_modules(ctx_modules.clone())
        .build()
        .unwrap()
    };
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(h.db().clone(), h.bff.sealer.clone()).unwrap());
    stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&contributions)
            .unwrap()
            .router(
                &ctx,
                &verifiers,
                &stube_gateway::HouseholdBinding::new(h.db().clone(), modules),
                &stube_gateway::RateLimits::new(
                    &stube_gateway::RateLimitConfig::default(),
                    Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                ),
                &idempotency,
            ),
    )
}

struct DenyPasswords;

impl stube_sdk::AppPasswordVerifier for DenyPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// `GET path` on `api` from the shell: same-origin, with `browser`'s cookies.
pub async fn call(api: &axum::Router, browser: &Browser, path: &str) -> (StatusCode, String) {
    let cookies: Vec<String> = browser
        .jar
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    let request = Request::get(path)
        .header("cookie", cookies.join("; "))
        .header("sec-fetch-site", "same-origin")
        .body(Body::empty())
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}
