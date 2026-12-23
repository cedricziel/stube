//! Test modules and contexts: a module made of a closure, and a `ModuleCtx` without
//! services.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use stube_sdk::contributions::{AllContributions, Collected, ContributionError, collect};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::{
    BoxFuture, Contributions, HouseholdId, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig,
    Problem, Registry, SignatureCheck, Validators,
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

/// Every household active and every module on.
struct AllActive;

impl crate::household::HouseholdStatus for AllActive {
    fn active(
        &self,
        _: HouseholdId,
        _: Option<stube_sdk::AccountId>,
    ) -> BoxFuture<'_, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }
}

/// A household binding that lets every household through with every module on.
pub(crate) fn binding() -> crate::HouseholdBinding {
    crate::HouseholdBinding::with_status(Arc::new(AllActive), Arc::new(AllModulesOn))
}

/// Rate limits too generous for any test to reach, each request counted for its
/// `ConnectInfo` peer, or `127.0.0.1` without one.
pub(crate) fn rate_limits() -> crate::RateLimits {
    let lots = std::num::NonZeroU32::new(1_000_000).unwrap();
    let mut config = crate::RateLimitConfig::default();
    config.ip = crate::Quota::new(lots, lots);
    config.ip_unauthenticated = config.ip;
    config.client = config.ip;
    config.account = config.ip;
    limits_with(config)
}

/// The limits of `config`, each request counted for its `ConnectInfo` peer, or
/// `127.0.0.1` without one.
pub(crate) fn limits_with(config: crate::RateLimitConfig) -> crate::RateLimits {
    crate::RateLimits::new(
        &config,
        Arc::new(|extensions, _| {
            Some(
                extensions
                    .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
                    .map_or(std::net::Ipv4Addr::LOCALHOST.into(), |peer| peer.0.ip()),
            )
        }),
    )
}

/// A context for `module` without any declared service.
pub(crate) fn ctx(module: &'static str) -> ModuleCtx {
    ctx_builder(&Manifest::new(module, "0.1.0").contract("^1"))
        .build()
        .unwrap()
}

/// A context builder for `manifest`'s module with the services every context needs.
pub(crate) fn ctx_builder(manifest: &Manifest) -> ModuleCtxBuilder {
    ModuleCtxBuilder::new(
        manifest,
        serde_json::Value::Null,
        ModuleMetrics::new(manifest.id, Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::new(NoSealer))
    .household_modules(Arc::new(AllModulesOn))
    .cursors(Arc::new(crate::SealedCursors::new(Arc::new(NoSealer))))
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

/// Like [`send`], from the TCP peer `peer` (`ip:port`).
pub(crate) async fn send_from(
    app: Router,
    peer: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut request = Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let mut request = request.body(Body::empty()).unwrap();
    request
        .extensions_mut()
        .insert(axum::extract::ConnectInfo::<std::net::SocketAddr>(
            peer.parse().unwrap(),
        ));
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, headers, String::from_utf8_lossy(&body).into_owned())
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

/// A user principal with token id `jti` and `scopes`, bound to a fresh household.
pub(crate) fn user(jti: &str, scopes: &[&str]) -> stube_sdk::Principal {
    stube_sdk::Principal::mint(
        stube_sdk::PrincipalKind::User,
        stube_sdk::Jti::new(jti),
        scopes.iter().copied().collect(),
    )
    .with_account_id(stube_sdk::Id::new())
    .with_household_id(HouseholdId::new())
}

fn rejected() -> Problem {
    Problem::core(stube_sdk::CoreProblem::Unauthenticated)
}

/// A token verifier answering from a fixed map; unknown tokens are rejected.
#[derive(Default)]
pub(crate) struct FakeVerifier {
    answers: std::collections::BTreeMap<String, Result<stube_sdk::Principal, Problem>>,
    revoked: Arc<std::sync::Mutex<std::collections::BTreeSet<String>>>,
    slow: Option<std::time::Duration>,
    calls: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

impl FakeVerifier {
    /// Takes `delay` for each answer.
    pub(crate) fn slow(mut self, delay: std::time::Duration) -> Self {
        self.slow = Some(delay);
        self
    }

    /// The tokens it rejects from now on, whatever [`accept`](Self::accept) said.
    pub(crate) fn revoked(&self) -> Arc<std::sync::Mutex<std::collections::BTreeSet<String>>> {
        Arc::clone(&self.revoked)
    }

    /// Accepts `token` as `principal`.
    pub(crate) fn accept(mut self, token: &str, principal: stube_sdk::Principal) -> Self {
        self.answers.insert(token.to_owned(), Ok(principal));
        self
    }

    /// Rejects `token` with `401 unauthenticated`.
    pub(crate) fn reject(mut self, token: &str) -> Self {
        self.answers.insert(token.to_owned(), Err(rejected()));
        self
    }

    /// Answers `token` with `problem`.
    pub(crate) fn fail(mut self, token: &str, problem: Problem) -> Self {
        self.answers.insert(token.to_owned(), Err(problem));
        self
    }

    /// Counts each call in `calls`.
    pub(crate) fn counting(mut self, calls: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        self.calls = Some(calls);
        self
    }
}

impl stube_sdk::TokenVerifier for FakeVerifier {
    fn verify<'a>(
        &'a self,
        bearer: &'a str,
    ) -> BoxFuture<'a, Result<stube_sdk::Principal, Problem>> {
        if let Some(calls) = &self.calls {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let revoked = self.revoked.lock().unwrap().contains(bearer);
        let answer = self
            .answers
            .get(bearer)
            .filter(|_| !revoked)
            .cloned()
            .unwrap_or_else(|| Err(rejected()));
        Box::pin(async move {
            if let Some(delay) = self.slow {
                tokio::time::sleep(delay).await;
            }
            answer
        })
    }

    /// A `pat-…` bearer is unsigned, `expired` has expired, `aging-…` has once it is
    /// revoked, and any other one the map does not name is forged.
    fn check_signature<'a>(
        &'a self,
        bearer: &'a str,
    ) -> BoxFuture<'a, Result<SignatureCheck, Problem>> {
        let aged = bearer.starts_with("aging-") && self.revoked.lock().unwrap().contains(bearer);
        let check = if bearer.starts_with("pat-") {
            SignatureCheck::Unsigned
        } else if bearer == "expired" || aged {
            SignatureCheck::Expired
        } else if self.answers.contains_key(bearer) {
            SignatureCheck::Signed
        } else {
            SignatureCheck::Forged
        };
        Box::pin(std::future::ready(Ok(check)))
    }
}

/// An app password verifier answering from a fixed map; anything else is rejected.
#[derive(Default)]
pub(crate) struct FakeAppPasswordVerifier {
    answers: std::collections::BTreeMap<(String, String), stube_sdk::Principal>,
    calls: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

impl FakeAppPasswordVerifier {
    /// Accepts `username` with `password` as `principal`.
    pub(crate) fn accept(
        mut self,
        username: &str,
        password: &str,
        principal: stube_sdk::Principal,
    ) -> Self {
        self.answers
            .insert((username.to_owned(), password.to_owned()), principal);
        self
    }

    /// Counts each call in `calls`.
    pub(crate) fn counting(mut self, calls: Arc<std::sync::atomic::AtomicUsize>) -> Self {
        self.calls = Some(calls);
        self
    }
}

impl stube_sdk::AppPasswordVerifier for FakeAppPasswordVerifier {
    fn verify<'a>(
        &'a self,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<stube_sdk::Principal, Problem>> {
        if let Some(calls) = &self.calls {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let answer = self
            .answers
            .get(&(username.to_owned(), password.to_owned()))
            .cloned()
            .ok_or_else(rejected);
        Box::pin(async move { answer })
    }
}

/// The credentials [`verifiers`] accepts: a user with read and write scopes on the
/// test modules and the core.
pub(crate) const AUTH: (&str, &str) = ("authorization", "Bearer test");

/// Verifiers that accept [`AUTH`] and reject every other credential.
pub(crate) fn verifiers() -> crate::Verifiers {
    let scopes = ["core", "files", "calendar"]
        .iter()
        .flat_map(|owner| [format!("{owner}:read"), format!("{owner}:write")])
        .collect::<Vec<_>>();
    let scopes: Vec<&str> = scopes.iter().map(String::as_str).collect();
    crate::Verifiers::builder()
        .token(Arc::new(
            FakeVerifier::default().accept("test", user("test", &scopes)),
        ))
        .app_password(Arc::new(FakeAppPasswordVerifier::default()))
        .build()
        .unwrap()
}

/// The origin [`FakeWebSessions`] registers with.
pub(crate) const WEB_ORIGIN: &str = "https://home.example";

/// A web session authenticator answering from a fixed map of cookie values; it
/// records each `(method, path)` it resolves.
#[derive(Default, Clone)]
pub(crate) struct FakeWebSessions {
    sessions: std::collections::BTreeMap<String, Result<crate::WebCredential, Problem>>,
    seen: Arc<std::sync::Mutex<Vec<(String, String)>>>,
}

impl FakeWebSessions {
    /// Resolves cookie `value` to bearer `token` with CSRF token `csrf`.
    pub(crate) fn session(mut self, value: &str, token: &str, csrf: &str) -> Self {
        self.sessions.insert(
            value.to_owned(),
            Ok(crate::WebCredential::new(token.to_owned(), csrf.to_owned())),
        );
        self
    }

    /// Answers cookie `value` with `problem`.
    pub(crate) fn fail(mut self, value: &str, problem: Problem) -> Self {
        self.sessions.insert(value.to_owned(), Err(problem));
        self
    }

    /// The `(method, path)` of each resolution so far.
    pub(crate) fn seen(&self) -> Vec<(String, String)> {
        self.seen.lock().unwrap().clone()
    }
}

impl crate::WebSessionAuthenticator for FakeWebSessions {
    fn authenticate<'a>(
        &'a self,
        cookie: &'a str,
        method: &'a http::Method,
        path: &'a str,
    ) -> BoxFuture<'a, Result<crate::WebCredential, Problem>> {
        self.seen
            .lock()
            .unwrap()
            .push((method.to_string(), path.to_owned()));
        let answer = self
            .sessions
            .get(cookie)
            .cloned()
            .unwrap_or_else(|| Err(rejected()));
        Box::pin(async move { answer })
    }
}

/// The `Cookie` header of web session `s1`, which [`web_verifiers`] resolves.
pub(crate) const WEB_COOKIE: (&str, &str) = ("cookie", "theme=dark; __Host-stube_web=s1");

/// Verifiers with web session `s1` (bearer `web` as `tok-web`, CSRF token `csrf-1`;
/// cookie `broken` fails the store), bearer `good` as `tok-1` and app password
/// `alice`/`pw` as `app-1`; the users hold `files:read` and `files:write`.
pub(crate) fn web_verifiers() -> (crate::Verifiers, FakeWebSessions) {
    let scopes = ["files:read", "files:write"];
    let sessions = FakeWebSessions::default()
        .session("s1", "web", "csrf-1")
        .fail("broken", Problem::core(stube_sdk::CoreProblem::Internal));
    let verifiers = crate::Verifiers::builder()
        .token(Arc::new(
            FakeVerifier::default()
                .accept("good", user("tok-1", &scopes))
                .accept("web", user("tok-web", &scopes)),
        ))
        .app_password(Arc::new(FakeAppPasswordVerifier::default().accept(
            "alice",
            "pw",
            user("app-1", &scopes),
        )))
        .web_session(Arc::new(sessions.clone()), WEB_ORIGIN)
        .build()
        .unwrap();
    (verifiers, sessions)
}

/// An idempotency service that runs every request and stores nothing.
struct PassThrough;

impl stube_sdk::Idempotency for PassThrough {
    fn begin<'a>(
        &'a self,
        _: stube_sdk::IdemKey<'a>,
    ) -> BoxFuture<'a, Result<stube_sdk::IdemBegin, Problem>> {
        Box::pin(async {
            Ok(stube_sdk::IdemBegin::Execute(
                stube_sdk::IdemTicket::new(()),
            ))
        })
    }

    fn complete<'a>(
        &'a self,
        _: stube_sdk::IdemTicket,
        _: &'a stube_sdk::StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Ok(()) })
    }

    fn complete_in_transaction<'a>(
        &'a self,
        _: &'a stube_sdk::IdemTicket,
        _: &'a mut sqlx::PgConnection,
        _: &'a stube_sdk::StoredResponse,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async { Ok(()) })
    }

    fn abandon(&self, _: stube_sdk::IdemTicket) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

/// An idempotency service for tests that do not exercise it.
pub(crate) fn idempotency() -> Arc<dyn stube_sdk::Idempotency> {
    Arc::new(PassThrough)
}

/// A real sealer over a freshly generated master key.
pub(crate) fn sealer() -> Arc<dyn Sealer> {
    let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
    Arc::new(stube_db::sealer::PgSealer::new(ring))
}

/// A test database with the core and gateway migrations applied.
pub(crate) async fn migrated() -> stube_db::testing::TestDb {
    let db = stube_db::testing::TestDb::migrated().await.unwrap();
    stube_db::migrate::migrate(db.db(), &[crate::migrations()])
        .await
        .unwrap();
    db
}

/// A new household named `name`.
pub(crate) async fn household(db: &stube_db::testing::TestDb, name: &str) -> HouseholdId {
    stube_db::households::Households::new(db.db().clone())
        .create(name)
        .await
        .unwrap()
        .id
}

/// A transaction bound to `household`.
pub(crate) async fn household_tx(
    db: &stube_db::testing::TestDb,
    household: HouseholdId,
) -> stube_sdk::scope::HouseholdTx {
    use stube_sdk::scope::TxSource as _;
    stube_db::ModuleTxSource::new(db.db().clone(), "core")
        .unwrap()
        .begin(&stube_sdk::scope::TxScope::for_job(household, "test"))
        .await
        .unwrap()
}
