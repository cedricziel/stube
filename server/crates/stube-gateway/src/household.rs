//! Household binding and module enablement (design §6, layer 11): a principal with a
//! household reaches a handler only while that household exists and is neither deleted
//! nor suspended, while its account (every principal but a share link) is still a
//! member, and only for modules the household has on. A gone household or membership is `401 unauthenticated` with
//! `invalid_token`, as if the token had been revoked; a module that is off is
//! `404 not-found` (bare on protocol routes), as if it were not installed.
//!
//! The household's status is cached per (household, account) for 30 s; whether the
//! module is on comes from the [`HouseholdModules`] service, which keeps its own,
//! shorter cache so that a toggle is seen everywhere within 5 s.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::Request;
use axum::middleware::{self, Next};
use axum::response::Response;
use stube_db::{Db, DbError};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{
    AccountId, AuthMethods, BoxFuture, CORE_ID, CoreProblem, HouseholdId, Principal, PrincipalKind,
    Problem,
};

use crate::auth::challenge;
use crate::errors::rejection;
use crate::table::RouteEntry;

/// How long a household's status is reused before it is read again.
const STATUS_TTL: Duration = Duration::from_secs(30);

/// Past this many cached statuses, expired ones are dropped before a new one is stored;
/// if none has expired, the new one is not stored (the cached ones keep serving).
const MAX_CACHED: usize = 10_000;

/// How long the household and module lookups may take together; their store is a
/// database, which may stall, and they run outside the route's timeout.
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);

/// Whether a principal's household still accepts it.
pub(crate) trait HouseholdStatus: Send + Sync {
    /// Whether `household` exists and is neither deleted nor suspended and, given an
    /// `account`, that account is still a member of it.
    fn active(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> BoxFuture<'_, Result<bool, Problem>>;
}

/// [`HouseholdStatus`] read from `core.households` and identity's
/// `core.household_settings` and `core.memberships` in an instance-scope transaction.
struct PgHouseholdStatus {
    db: Db,
}

impl HouseholdStatus for PgHouseholdStatus {
    fn active(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> BoxFuture<'_, Result<bool, Problem>> {
        Box::pin(async move {
            let mut tx = self.db.instance_tx().await.map_err(|e| problem(&e))?;
            let active: Option<bool> = sqlx::query_scalar(
                "SELECT h.deleted_at IS NULL \
                    AND NOT EXISTS (SELECT 1 FROM core.household_settings s \
                         WHERE s.household_id = h.id AND s.suspended_at IS NOT NULL) \
                    AND ($2::uuid IS NULL OR EXISTS (SELECT 1 FROM core.memberships m \
                         WHERE m.household_id = h.id AND m.account_id = $2)) \
                 FROM core.households h WHERE h.id = $1",
            )
            .bind(household)
            .bind(account)
            .fetch_optional(tx.conn())
            .await
            .map_err(|e| problem(&e.into()))?;
            tx.commit().await.map_err(|e| problem(&e))?;
            Ok(active.unwrap_or(false))
        })
    }
}

/// Pool exhaustion is overload (`not-ready`, retryable); anything else is logged and
/// `internal`.
fn problem(error: &DbError) -> Problem {
    if matches!(
        error,
        DbError::Sqlx(sqlx::Error::PoolTimedOut | sqlx::Error::PoolClosed)
    ) {
        return Problem::core(CoreProblem::NotReady);
    }
    tracing::error!(%error, "reading the household's status failed");
    Problem::core(CoreProblem::Internal)
}

type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

/// Each (household, account)'s status and when it was read.
type StatusCache = Mutex<HashMap<(HouseholdId, Option<AccountId>), (Instant, bool)>>;

/// The household binding layer's state: the household status source, the module
/// switches and the status cache.
#[derive(Clone)]
pub struct HouseholdBinding {
    status: Arc<dyn HouseholdStatus>,
    modules: Arc<dyn HouseholdModules>,
    cache: Arc<StatusCache>,
    now: Clock,
}

impl std::fmt::Debug for HouseholdBinding {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HouseholdBinding").finish_non_exhaustive()
    }
}

impl HouseholdBinding {
    /// A binding reading households from `db` and module switches from `modules`. The
    /// database needs identity's migrations (`core.memberships`,
    /// `core.household_settings`); without them every household request is `500`.
    #[must_use]
    pub fn new(db: Db, modules: Arc<dyn HouseholdModules>) -> Self {
        Self::with_status(Arc::new(PgHouseholdStatus { db }), modules)
    }

    pub(crate) fn with_status(
        status: Arc<dyn HouseholdStatus>,
        modules: Arc<dyn HouseholdModules>,
    ) -> Self {
        Self {
            status,
            modules,
            cache: Arc::default(),
            now: Arc::new(Instant::now),
        }
    }

    /// The same binding with `now` as its clock.
    #[cfg(test)]
    pub(crate) fn with_clock(mut self, now: impl Fn() -> Instant + Send + Sync + 'static) -> Self {
        self.now = Arc::new(now);
        self
    }

    /// Whether `household` accepts `account`'s requests, from the cache when it is
    /// fresh. Failures are not cached.
    ///
    /// The gateway uses it per request; the MCP endpoint uses it for the same membership
    /// rule (mcp-host design D2).
    ///
    /// # Errors
    ///
    /// `internal` when the status store fails.
    pub async fn active(
        &self,
        household: HouseholdId,
        account: Option<AccountId>,
    ) -> Result<bool, Problem> {
        let key = (household, account);
        let now = (self.now)();
        if let Ok(cache) = self.cache.lock()
            && let Some((read, active)) = cache.get(&key)
            && now.saturating_duration_since(*read) < STATUS_TTL
        {
            return Ok(*active);
        }
        let active = self.status.active(household, account).await?;
        if let Ok(mut cache) = self.cache.lock() {
            if cache.len() >= MAX_CACHED {
                cache.retain(|_, (read, _)| now.saturating_duration_since(*read) < STATUS_TTL);
            }
            if cache.len() < MAX_CACHED {
                cache.insert(key, (now, active));
            }
        }
        Ok(active)
    }
}

/// Puts the household binding around `routes`; the scope check must wrap the result,
/// and the authentication layer that one.
pub(crate) fn with_household_binding(routes: Router, binding: HouseholdBinding) -> Router {
    routes.layer(middleware::from_fn(move |request: Request, next: Next| {
        let binding = binding.clone();
        async move { bind(&binding, request, next).await }
    }))
}

async fn bind(binding: &HouseholdBinding, request: Request, next: Next) -> Response {
    let Some(principal) = request.extensions().get::<Principal>() else {
        return next.run(request).await;
    };
    // Instance administration binds no household and runs no household module check;
    // the instance-level enablement was checked when the route table was built.
    if request
        .extensions()
        .get::<Arc<RouteEntry>>()
        .is_some_and(|entry| entry.instance_admin)
    {
        return next.run(request).await;
    }
    // Instance administration without a household: household-scoped extractors refuse
    // it with `household-required`.
    let Some(household) = principal.household_id() else {
        return next.run(request).await;
    };
    let Some(entry) = request.extensions().get::<Arc<RouteEntry>>().cloned() else {
        tracing::error!(route = ?crate::auth::template(&request), "no route entry to bind a household");
        return rejection(Problem::core(CoreProblem::Internal));
    };
    // Membership is checked for every principal with an account: users, agents and
    // service accounts. Only share links have none; any other principal without an
    // account is malformed and refused like a revoked one.
    let account = match (principal.kind(), principal.account_id()) {
        (PrincipalKind::Link, _) => None,
        (_, Some(account)) => Some(account),
        (_, None) => {
            tracing::warn!(kind = ?principal.kind(), "principal without an account");
            let app_passwords = entry.meta.auth == AuthMethods::BearerOrAppPassword;
            return challenge(app_passwords, Some("invalid_token"));
        }
    };
    let checked = tokio::time::timeout(
        LOOKUP_TIMEOUT,
        check(binding, household, account, entry.owner),
    )
    .await
    .unwrap_or_else(|_| {
        tracing::error!(route = ?crate::auth::template(&request), "household binding timed out");
        Err(Problem::core(CoreProblem::Internal))
    });
    match checked {
        Ok(Binding::Accepted) => next.run(request).await,
        Ok(Binding::HouseholdGone) => {
            let app_passwords = entry.meta.auth == AuthMethods::BearerOrAppPassword;
            challenge(app_passwords, Some("invalid_token"))
        }
        Ok(Binding::ModuleOff) => rejection(Problem::core(CoreProblem::NotFound)),
        Err(problem) => rejection(problem),
    }
}

/// The outcome of the household binding.
enum Binding {
    Accepted,
    HouseholdGone,
    ModuleOff,
}

async fn check(
    binding: &HouseholdBinding,
    household: HouseholdId,
    account: Option<AccountId>,
    owner: &str,
) -> Result<Binding, Problem> {
    if !binding.active(household, account).await? {
        return Ok(Binding::HouseholdGone);
    }
    if owner != CORE_ID && !binding.modules.is_enabled(household, owner).await? {
        return Ok(Binding::ModuleOff);
    }
    Ok(Binding::Accepted)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::extract::{Path, State};
    use axum::routing::{any, get};
    use http::header::{CONTENT_TYPE, WWW_AUTHENTICATE};
    use http::{Method, StatusCode};
    use sqlx::Connection;
    use stube_db::ModuleTxSource;
    use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
    use stube_db::households::Households;
    use stube_db::migrate::{MigrationSource, migrate};
    use stube_db::testing::TestDb;
    use stube_sdk::http::HouseholdPrincipal;
    use stube_sdk::openapi::openapi::path::Operation;
    use stube_sdk::scope::TxScope;
    use stube_sdk::{Capability, Jti, Manifest, ModuleCtx, ProtocolSpec, RouteSpec, TxSource};

    use super::*;
    use crate::testing::{FakeAppPasswordVerifier, FakeVerifier, TestModule, contributions, send};
    use crate::{RouteTable, Verifiers, with_error_rendering};

    /// `m_files.notes`, isolated by household.
    static NOTES: [stube_sdk::Migration; 1] = [stube_sdk::Migration {
        version: 1,
        name: "notes",
        sql:
            "CREATE TABLE notes (household_id uuid NOT NULL, id uuid NOT NULL, body text NOT NULL);
              SELECT core.enable_tenant_isolation('notes');",
    }];

    /// Reads note `id` in the caller's household, as a module handler does.
    async fn note(
        State(ctx): State<ModuleCtx>,
        principal: HouseholdPrincipal,
        Path(id): Path<String>,
    ) -> Result<String, Problem> {
        let id = uuid::Uuid::parse_str(&id).map_err(|_| Problem::core(CoreProblem::NotFound))?;
        let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
        let body: Option<String> = sqlx::query_scalar("SELECT body FROM notes WHERE id = $1")
            .bind(id)
            .fetch_optional(tx.conn())
            .await
            .map_err(|_| Problem::core(CoreProblem::Internal))?;
        tx.commit().await?;
        body.ok_or_else(|| Problem::core(CoreProblem::NotFound))
    }

    /// A `kind` principal of `account` in `household` with read access to `files`.
    fn principal(kind: PrincipalKind, account: AccountId, household: HouseholdId) -> Principal {
        Principal::mint(
            kind,
            Jti::new("t"),
            ["files:read", "core:read"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(household)
    }

    /// A user `account` of `household`.
    fn member_of(household: HouseholdId, account: AccountId) -> Principal {
        principal(PrincipalKind::User, account, household)
    }

    struct Fixture {
        db: TestDb,
        a: HouseholdId,
        b: HouseholdId,
        /// A member of A.
        alice: AccountId,
        /// A member of B.
        bob: AccountId,
        /// A service account in A.
        robot: AccountId,
        calls: Arc<AtomicUsize>,
    }

    impl Fixture {
        async fn new() -> Self {
            let db = TestDb::migrated().await.unwrap();
            migrate(
                db.db(),
                &[
                    stube_identity::migrations(),
                    MigrationSource::module("files", &NOTES),
                ],
            )
            .await
            .unwrap();
            let households = Households::new(db.db().clone());
            let a = households.create("A").await.unwrap().id;
            let b = households.create("B").await.unwrap().id;
            let fixture = Self {
                db,
                a,
                b,
                alice: stube_sdk::Id::new(),
                bob: stube_sdk::Id::new(),
                robot: stube_sdk::Id::new(),
                calls: Arc::default(),
            };
            for (account, name, household) in [
                (fixture.alice, "alice", a),
                (fixture.bob, "bob", b),
                (fixture.robot, "robot", a),
            ] {
                fixture.add_member(account, name, household).await;
            }
            fixture
        }

        /// The database's superuser, for rows identity would write.
        async fn admin(&self) -> sqlx::PgConnection {
            sqlx::PgConnection::connect(self.db.admin_url())
                .await
                .unwrap()
        }

        /// Creates account `account` named `name` as a member of `household`.
        async fn add_member(&self, account: AccountId, name: &str, household: HouseholdId) {
            let mut admin = self.admin().await;
            sqlx::query(
                "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
                 VALUES ($1, CASE WHEN $2 = 'robot' THEN 'service' ELSE 'person' END, $2, $2, now())",
            )
            .bind(account)
            .bind(name)
            .execute(&mut admin)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
                 VALUES ($1, $2, 'member', now())",
            )
            .bind(household)
            .bind(account)
            .execute(&mut admin)
            .await
            .unwrap();
        }

        /// Removes `account` from `household`, as identity does.
        async fn remove_member(&self, account: AccountId, household: HouseholdId) {
            sqlx::query("DELETE FROM core.memberships WHERE household_id = $1 AND account_id = $2")
                .bind(household)
                .bind(account)
                .execute(&mut self.admin().await)
                .await
                .unwrap();
        }

        /// Stores household `household`'s choice for `module`, as its admin would.
        async fn set_module(&self, household: HouseholdId, module: &str, enabled: bool) {
            let mut admin = self.admin().await;
            sqlx::query(
                "INSERT INTO core.household_modules (household_id, module_id, enabled) \
                 VALUES ($1, $2, $3)",
            )
            .bind(household)
            .bind(module)
            .bind(enabled)
            .execute(&mut admin)
            .await
            .unwrap();
        }

        /// Stores a note in `household`'s part of `m_files.notes`.
        async fn add_note(&self, household: HouseholdId, body: &str) -> uuid::Uuid {
            let id = uuid::Uuid::now_v7();
            let source = ModuleTxSource::new(self.db.db().clone(), "files").unwrap();
            let mut tx = source
                .begin(&TxScope::for_job(household, "test"))
                .await
                .unwrap();
            sqlx::query("INSERT INTO notes (household_id, id, body) VALUES ($1, $2, $3)")
                .bind(household)
                .bind(id)
                .bind(body)
                .execute(tx.conn())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            id
        }

        /// A context for `module` whose transactions reach this database.
        fn ctx(&self, module: &'static str) -> ModuleCtx {
            let manifest = Manifest::new(module, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Db]);
            crate::testing::ctx_builder(&manifest)
                .tx_source(Arc::new(
                    ModuleTxSource::new(self.db.db().clone(), module).unwrap(),
                ))
                .build()
                .unwrap()
        }

        /// The binding over this database, with `now` as its clock.
        fn binding(&self, now: impl Fn() -> Instant + Send + Sync + 'static) -> HouseholdBinding {
            let modules = HouseholdModulesStore::new(
                self.db.db().clone(),
                [ModuleAvailability {
                    id: "files".to_owned(),
                    default_enabled: true,
                    instance_enabled: true,
                }],
            );
            HouseholdBinding::new(self.db.db().clone(), Arc::new(modules)).with_clock(now)
        }

        /// The pipeline with a `files` REST and protocol route and a core route,
        /// accepting token `a` for household A, `b` for B and `ghost` for a household
        /// that does not exist.
        fn app(&self, binding: &HouseholdBinding) -> Router {
            let rest_calls = Arc::clone(&self.calls);
            let dav_calls = Arc::clone(&self.calls);
            let core_calls = Arc::clone(&self.calls);
            let modules = vec![
                TestModule::new("files", move |c| {
                    let rest_calls = Arc::clone(&rest_calls);
                    let dav_calls = Arc::clone(&dav_calls);
                    c.add(RouteSpec::new(
                        1,
                        Method::GET,
                        "/items",
                        get(move || async move {
                            rest_calls.fetch_add(1, Ordering::SeqCst);
                            "items"
                        }),
                        Operation::new(),
                    ))
                    .add(RouteSpec::new(
                        1,
                        Method::GET,
                        "/notes/{id}",
                        get(note),
                        Operation::new(),
                    ))
                    .add(ProtocolSpec::new(
                        "/dav/files/{*path}",
                        any(move || async move {
                            dav_calls.fetch_add(1, Ordering::SeqCst);
                            "dav"
                        }),
                    ));
                }),
                TestModule::new(CORE_ID, move |c| {
                    let core_calls = Arc::clone(&core_calls);
                    c.add(RouteSpec::new(
                        1,
                        Method::GET,
                        "/thing",
                        get(move || async move {
                            core_calls.fetch_add(1, Ordering::SeqCst);
                            "thing"
                        }),
                        Operation::new(),
                    ));
                }),
            ];
            let verifiers = Verifiers::builder()
                .token(Arc::new(
                    FakeVerifier::default()
                        .accept("a", member_of(self.a, self.alice))
                        .accept("b", member_of(self.b, self.bob))
                        .accept("ghost", member_of(HouseholdId::new(), self.alice))
                        .accept("agent", principal(PrincipalKind::Agent, self.alice, self.a))
                        .accept(
                            "service",
                            principal(PrincipalKind::Service, self.robot, self.a),
                        )
                        .accept(
                            "link",
                            Principal::mint_link(
                                "stube:core:link:0193a4f2-7c1e-7b3a-9f00-4d2c1a7e5b10"
                                    .parse()
                                    .unwrap(),
                                self.a,
                                Jti::new("link"),
                                ["files:read"].into_iter().collect(),
                            ),
                        )
                        .accept(
                            "accountless",
                            Principal::mint(
                                PrincipalKind::User,
                                Jti::new("t"),
                                ["files:read"].into_iter().collect(),
                            )
                            .with_household_id(self.a),
                        ),
                ))
                .app_password(Arc::new(FakeAppPasswordVerifier::default()))
                .build()
                .unwrap();
            with_error_rendering(
                RouteTable::build(&contributions(modules).unwrap())
                    .unwrap()
                    .router(
                        &|owner| self.ctx(owner),
                        &verifiers,
                        binding,
                        &crate::testing::rate_limits(),
                        &crate::testing::idempotency(),
                    ),
            )
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    fn assert_invalid_token(status: StatusCode, headers: &http::HeaderMap, body: &str) {
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
        assert!(body.contains("urn:stube:problem:unauthenticated"), "{body}");
        assert_eq!(headers[WWW_AUTHENTICATE], "Bearer error=\"invalid_token\"");
    }

    #[tokio::test]
    async fn deleted_household_token_is_401() {
        let fixture = Fixture::new().await;
        Households::new(fixture.db.db().clone())
            .soft_delete(fixture.a)
            .await
            .unwrap();
        let app = fixture.app(&fixture.binding(Instant::now));

        for path in ["/api/files/v1/items", "/api/v1/thing"] {
            let (status, headers, body) =
                send(app.clone(), "GET", path, &[("authorization", "Bearer a")]).await;
            assert_invalid_token(status, &headers, &body);
        }
        assert_eq!(fixture.calls(), 0, "no handler called");
    }

    #[tokio::test]
    async fn unknown_household_token_is_401() {
        let fixture = Fixture::new().await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, headers, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer ghost")],
        )
        .await;

        assert_invalid_token(status, &headers, &body);
        assert_eq!(fixture.calls(), 0);
    }

    #[tokio::test]
    async fn module_disabled_for_household_is_404_before_handler() {
        let fixture = Fixture::new().await;
        fixture.set_module(fixture.a, "files", false).await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, _, body) = send(
            app.clone(),
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer a")],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(body.contains("urn:stube:problem:not-found"), "{body}");
        assert_eq!(fixture.calls(), 0, "handler not called");

        // The core is never switched off.
        let (status, _, _) = send(
            app,
            "GET",
            "/api/v1/thing",
            &[("authorization", "Bearer a")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn module_enabled_in_other_household_is_served() {
        let fixture = Fixture::new().await;
        fixture.set_module(fixture.a, "files", false).await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, _, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer b")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "items"));
    }

    #[tokio::test]
    async fn module_disabled_protocol_route_is_bare_404() {
        let fixture = Fixture::new().await;
        fixture.set_module(fixture.a, "files", false).await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, headers, body) = send(
            app,
            "PROPFIND",
            "/dav/files/a/b.txt",
            &[("authorization", "Bearer a")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, ""));
        assert!(headers.get(CONTENT_TYPE).is_none());
        assert_eq!(fixture.calls(), 0);
    }

    #[tokio::test]
    async fn removed_membership_token_is_401_invalid_token() {
        let fixture = Fixture::new().await;
        fixture.remove_member(fixture.alice, fixture.a).await;
        let app = fixture.app(&fixture.binding(Instant::now));

        for (token, path) in [
            ("Bearer a", "/api/files/v1/items"),
            ("Bearer a", "/api/v1/thing"),
            ("Bearer agent", "/api/files/v1/items"),
        ] {
            let (status, headers, body) =
                send(app.clone(), "GET", path, &[("authorization", token)]).await;
            assert_invalid_token(status, &headers, &body);
        }
        let (status, headers, _) = send(
            app.clone(),
            "PROPFIND",
            "/dav/files/x",
            &[("authorization", "Bearer a")],
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert_eq!(
            headers.get_all(WWW_AUTHENTICATE).iter().count(),
            2,
            "Basic and Bearer"
        );
        assert_eq!(fixture.calls(), 0, "no handler called");

        // A member of another household is unaffected.
        let (status, _, _) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer b")],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }

    #[tokio::test]
    async fn removed_service_account_token_is_401() {
        let fixture = Fixture::new().await;
        let request = |app: Router| {
            send(
                app,
                "GET",
                "/api/files/v1/items",
                &[("authorization", "Bearer service")],
            )
        };
        let app = fixture.app(&fixture.binding(Instant::now));
        assert_eq!(request(app).await.0, StatusCode::OK);

        fixture.remove_member(fixture.robot, fixture.a).await;
        let app = fixture.app(&fixture.binding(Instant::now));
        let (status, headers, body) = request(app).await;
        assert_invalid_token(status, &headers, &body);
    }

    #[tokio::test]
    async fn link_principal_skips_membership_check() {
        let fixture = Fixture::new().await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, _, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer link")],
        )
        .await;

        assert_eq!((status, body.as_str()), (StatusCode::OK, "items"));
    }

    #[tokio::test]
    async fn principal_without_account_is_401() {
        let fixture = Fixture::new().await;
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, headers, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer accountless")],
        )
        .await;

        assert_invalid_token(status, &headers, &body);
    }

    #[tokio::test]
    async fn suspended_household_token_is_401() {
        let fixture = Fixture::new().await;
        sqlx::query(
            "INSERT INTO core.household_settings (household_id, suspended_at) VALUES ($1, now())",
        )
        .bind(fixture.a)
        .execute(&mut fixture.admin().await)
        .await
        .unwrap();
        let app = fixture.app(&fixture.binding(Instant::now));

        let (status, headers, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer a")],
        )
        .await;

        assert_invalid_token(status, &headers, &body);
    }

    #[tokio::test]
    async fn cached_result_expires_after_30s() {
        let fixture = Fixture::new().await;
        let start = Instant::now();
        let now = Arc::new(Mutex::new(start));
        let clock = Arc::clone(&now);
        let app = fixture.app(&fixture.binding(move || *clock.lock().unwrap()));
        let request = || {
            send(
                app.clone(),
                "GET",
                "/api/files/v1/items",
                &[("authorization", "Bearer a")],
            )
        };

        assert_eq!(request().await.0, StatusCode::OK);
        Households::new(fixture.db.db().clone())
            .soft_delete(fixture.a)
            .await
            .unwrap();
        *now.lock().unwrap() = start + Duration::from_secs(29);
        assert_eq!(request().await.0, StatusCode::OK, "cached for 30 s");

        *now.lock().unwrap() = start + Duration::from_secs(30);
        let (status, headers, body) = request().await;
        assert_invalid_token(status, &headers, &body);
    }

    #[tokio::test]
    async fn other_household_object_is_404() {
        let fixture = Fixture::new().await;
        let in_b = fixture.add_note(fixture.b, "B's note").await;
        let app = fixture.app(&fixture.binding(Instant::now));
        let path = format!("/api/files/v1/notes/{in_b}");

        let (status, _, body) =
            send(app.clone(), "GET", &path, &[("authorization", "Bearer a")]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
        assert!(body.contains("urn:stube:problem:not-found"), "{body}");
        assert!(!body.contains("B's note"), "{body}");

        let (status, _, body) = send(app, "GET", &path, &[("authorization", "Bearer b")]).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "B's note"));
    }

    /// A household status source that answers `answer` after `delay`.
    struct FixedStatus {
        answer: Result<bool, Problem>,
        delay: Duration,
    }

    impl HouseholdStatus for FixedStatus {
        fn active(
            &self,
            _: HouseholdId,
            _: Option<AccountId>,
        ) -> BoxFuture<'_, Result<bool, Problem>> {
            Box::pin(async move {
                tokio::time::sleep(self.delay).await;
                self.answer.clone()
            })
        }
    }

    /// The pipeline over a database-free binding answering `answer` after `delay`, with
    /// a `files` REST and protocol route; token `hh` has a household, `admin` has none.
    fn fake_app(answer: Result<bool, Problem>, delay: Duration) -> Router {
        let modules = vec![TestModule::new("files", |c| {
            c.add(RouteSpec::new(
                1,
                Method::GET,
                "/items",
                get(|| async { "items" }),
                Operation::new(),
            ))
            .add(ProtocolSpec::new(
                "/dav/files/{*path}",
                any(|| async { "dav" }),
            ));
        })];
        let admin = Principal::mint(
            PrincipalKind::User,
            Jti::new("admin"),
            ["files:read", "instance:admin"].into_iter().collect(),
        )
        .with_account_id(stube_sdk::Id::new());
        let verifiers = Verifiers::builder()
            .token(Arc::new(
                FakeVerifier::default()
                    .accept("hh", member_of(HouseholdId::new(), stube_sdk::Id::new()))
                    .accept("admin", admin),
            ))
            .app_password(Arc::new(FakeAppPasswordVerifier::default()))
            .build()
            .unwrap();
        let binding = HouseholdBinding::with_status(
            Arc::new(FixedStatus { answer, delay }),
            crate::testing::binding().modules,
        );
        with_error_rendering(
            RouteTable::build(&contributions(modules).unwrap())
                .unwrap()
                .router(
                    &crate::testing::ctx,
                    &verifiers,
                    &binding,
                    &crate::testing::rate_limits(),
                    &crate::testing::idempotency(),
                ),
        )
    }

    #[tokio::test]
    async fn principal_without_household_is_not_bound() {
        let app = fake_app(Ok(false), Duration::ZERO);
        let (status, _, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer admin")],
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "items"));
    }

    #[tokio::test]
    async fn gone_household_on_protocol_route_challenges_basic_and_bearer() {
        let app = fake_app(Ok(false), Duration::ZERO);
        let request = http::Request::builder()
            .method("PROPFIND")
            .uri("/dav/files/a")
            .header("authorization", "Bearer hh")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = tower::ServiceExt::oneshot(app, request).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let challenges: Vec<_> = response
            .headers()
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect();
        assert!(
            challenges[0].starts_with("Basic realm=\"stube\""),
            "{challenges:?}"
        );
        assert_eq!(challenges[1], "Bearer error=\"invalid_token\"");
    }

    #[tokio::test]
    async fn failed_status_lookup_passes_its_problem() {
        let app = fake_app(Err(Problem::core(CoreProblem::NotReady)), Duration::ZERO);
        let (status, _, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer hh")],
        )
        .await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
        assert!(body.contains("urn:stube:problem:not-ready"), "{body}");
    }

    #[tokio::test(start_paused = true)]
    async fn stalled_status_lookup_is_500_internal() {
        let app = fake_app(Ok(true), Duration::from_secs(3600));
        let (status, _, body) = send(
            app,
            "GET",
            "/api/files/v1/items",
            &[("authorization", "Bearer hh")],
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    }
}
