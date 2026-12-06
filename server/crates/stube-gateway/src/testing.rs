//! Test modules and contexts: a module made of a closure, and a `ModuleCtx` without
//! services.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use stube_sdk::contributions::{AllContributions, Collected, ContributionError, collect};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::{
    BoxFuture, Contributions, HouseholdId, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig,
    Problem, Registry, Validators,
};
use tower::ServiceExt;

type Contribute = Box<dyn Fn(&mut Contributions) + Send + Sync>;

/// A module whose contributions come from a closure.
pub(crate) struct TestModule {
    id: &'static str,
    contribute: Contribute,
}

impl TestModule {
    pub(crate) fn new(
        id: &'static str,
        contribute: impl Fn(&mut Contributions) + Send + Sync + 'static,
    ) -> Self {
        Self {
            id,
            contribute: Box::new(contribute),
        }
    }
}

impl Module for TestModule {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.id, "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        (self.contribute)(contributions);
        Ok(())
    }
}

/// The validated contributions of `modules` (and of `core`, when one of them has that
/// id), with the gateway's validators registered.
pub(crate) fn contributions(
    modules: Vec<TestModule>,
) -> Result<AllContributions, Vec<ContributionError>> {
    let mut registry = Registry::default();
    for module in modules {
        if module.id == stube_sdk::CORE_ID {
            registry.register_core(Box::new(module)).unwrap();
        } else {
            registry.register(Box::new(module)).unwrap();
        }
    }
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    crate::register_validators(&mut validators);
    collect(&order, &validators).map(|Collected { contributions, .. }| contributions)
}

struct NoKey;

impl KeyOps for NoKey {
    fn seal(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Failed)
    }
    fn open(&self, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Invalid)
    }
    fn mac(&self, _: &[u8]) -> Vec<u8> {
        Vec::new()
    }
    fn verify_mac(&self, _: &[u8], _: &[u8]) -> bool {
        false
    }
}

struct NoSealer;

impl Sealer for NoSealer {
    fn seal(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Failed)
    }
    fn open(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
        Err(SealError::Invalid)
    }
    fn derive(&self, _: &str, _: &[u8]) -> DerivedKey {
        DerivedKey::new(Arc::new(NoKey))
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

/// A context for `module` without any declared service.
pub(crate) fn ctx(module: &'static str) -> ModuleCtx {
    let manifest = Manifest::new(module, "0.1.0").contract("^1");
    ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(module, Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .build()
    .unwrap()
}

/// Sends `method path` with `headers` and returns status, headers and body text.
pub(crate) async fn send(
    app: Router,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    send_body(app, method, path, headers, Body::empty()).await
}

/// Like [`send`], with a request body.
pub(crate) async fn send_body(
    app: Router,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: impl Into<Body>,
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .oneshot(request.body(body.into()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
}
