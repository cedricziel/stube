//! A module's write route behind the gateway on two server instances: the one with a
//! stale view of the household's choice cannot write once the household turned the
//! module off (core-foundation D14).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::State;
use axum::http::{Method, Request, StatusCode};
use axum::routing::post;
use http_body_util::BodyExt as _;
use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_sdk::contributions::collect;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::openapi::openapi::path::OperationBuilder;
use stube_sdk::route::RouteSpec;
use stube_sdk::scope::{TxScope, TxSource as _};
use stube_sdk::{
    AccountId, AppPasswordVerifier, BoxFuture, Contributions, CoreProblem, HouseholdId,
    HouseholdPrincipal, Jti, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig, Principal,
    PrincipalKind, Problem, Registry, Role, TokenVerifier, Validators,
};
use tower::ServiceExt as _;

/// A module with one write route.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "1.0.0")
            .contract("^1")
            .capabilities(&[stube_sdk::Capability::Db])
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(RouteSpec::new(
            1,
            Method::POST,
            "/items",
            post(create),
            OperationBuilder::new()
                .operation_id(Some("createNote"))
                .build(),
        ));
        Ok(())
    }
}

async fn create(
    State(ctx): State<ModuleCtx>,
    principal: HouseholdPrincipal,
) -> Result<StatusCode, Problem> {
    let mut tx = ctx.begin(&TxScope::from_principal(&principal)?).await?;
    sqlx::query("INSERT INTO core.probe VALUES ($1)")
        .bind(tx.household())
        .execute(tx.conn())
        .await
        .map_err(|error| Problem::internal(&error))?;
    tx.commit().await?;
    Ok(StatusCode::CREATED)
}

/// Bearer tokens by name.
#[derive(Clone, Default)]
struct Tokens(HashMap<&'static str, Principal>);

impl TokenVerifier for Tokens {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let found = self.0.get(bearer).cloned();
        Box::pin(async move { found.ok_or_else(|| Problem::core(CoreProblem::Unauthenticated)) })
    }
}

struct NoPasswords;

impl AppPasswordVerifier for NoPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// One server process: its own gateway and its own cached view of the choices.
struct Instance {
    api: Router,
    store: Arc<HouseholdModulesStore>,
}

fn instance(db: &stube_db::Db, tokens: Tokens) -> Instance {
    let mut registry = Registry::default();
    registry.provide(stube_sdk::Capability::Db);
    registry.register(Box::new(Notes)).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    let collected = collect(&order, &validators).unwrap();
    let store = Arc::new(HouseholdModulesStore::new(
        db.clone(),
        [ModuleAvailability {
            id: "notes".to_owned(),
            default_enabled: true,
            instance_enabled: true,
        }],
    ));
    let modules: Arc<dyn HouseholdModules> = store.clone();
    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(tokens))
        .app_password(Arc::new(NoPasswords))
        .build()
        .unwrap();
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), Arc::clone(&sealer)).unwrap());
    let source = db.clone();
    let module_sealer = Arc::clone(&sealer);
    let module_choices = Arc::clone(&modules);
    let context = move || {
        ModuleCtxBuilder::new(
            &Notes.manifest(),
            serde_json::Value::Null,
            ModuleMetrics::new("notes", Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(
            ModuleTxSource::new(source.clone(), "notes").unwrap(),
        ))
        .sealer(Arc::clone(&module_sealer))
        .household_modules(Arc::clone(&module_choices))
        .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
            &module_sealer,
        ))))
        .build()
        .unwrap()
    };
    let api = stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&collected.contributions)
            .unwrap()
            .router(
                &move |_| context(),
                &verifiers,
                &stube_gateway::HouseholdBinding::new(db.clone(), modules),
                &stube_gateway::RateLimits::new(
                    &stube_gateway::RateLimitConfig::default(),
                    Arc::new(|_, _| Some(std::net::Ipv4Addr::LOCALHOST.into())),
                ),
                &idempotency,
            ),
    );
    Instance { api, store }
}

impl Instance {
    /// The status and problem type of `alice` creating a note here.
    async fn create(&self, key: &str) -> (StatusCode, String) {
        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/notes/v1/items")
            .header("authorization", "Bearer alice")
            .header("idempotency-key", format!("\"{key}\""))
            .body(Body::empty())
            .unwrap();
        let response = self.api.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        let problem = serde_json::from_slice::<serde_json::Value>(&body)
            .ok()
            .and_then(|body| body["type"].as_str().map(str::to_owned))
            .unwrap_or_default();
        (status, problem)
    }

    /// Turns `notes` on or off for the household through this instance.
    async fn choose(&self, db: &stube_db::Db, household: HouseholdId, enabled: bool) {
        let mut tx = ModuleTxSource::core(db.clone())
            .begin(&TxScope::for_job(household, "test"))
            .await
            .unwrap();
        self.store
            .set(&mut tx, "notes", enabled, None)
            .await
            .unwrap();
        self.store.commit(tx).await.unwrap();
    }
}

async fn notes(db: &stube_db::Db, household: HouseholdId) -> i64 {
    let mut tx = ModuleTxSource::core(db.clone())
        .begin(&TxScope::for_job(household, "test"))
        .await
        .unwrap();
    let count = sqlx::query_scalar("SELECT count(*) FROM core.probe")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    count
}

#[tokio::test]
async fn an_instance_with_a_stale_view_cannot_write_and_the_refusal_is_not_replayed() {
    let test_db = TestDb::with_max_connections(8).await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_gateway::migrations(),
        ],
    )
    .await
    .unwrap();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query("CREATE TABLE core.probe (household_id uuid NOT NULL)")
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let alice = account(&db, "alice").await;
    member(&db, household, alice, "admin").await;
    let principal = Principal::mint(
        PrincipalKind::User,
        Jti::new("alice"),
        ["notes:read", "notes:write"].into_iter().collect(),
    )
    .with_account_id(alice)
    .with_household_id(household)
    .with_membership_role(Role::Admin);
    let tokens = Tokens(HashMap::from([("alice", principal)]));
    let first = instance(&db, tokens.clone());
    let second = instance(&db, tokens);
    assert_eq!(second.create("primes").await.0, StatusCode::CREATED);

    first.choose(&db, household, false).await;

    let refused = second.create("late").await;
    assert_eq!(
        refused,
        (
            StatusCode::NOT_FOUND,
            CoreProblem::NotFound.type_uri().to_owned()
        )
    );
    assert_eq!(notes(&db, household).await, 1);

    first.choose(&db, household, true).await;

    assert_eq!(second.create("late").await.0, StatusCode::CREATED);
    assert_eq!(notes(&db, household).await, 2);
}

async fn account(db: &stube_db::Db, username: &str) -> AccountId {
    let id = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, $2, now())",
    )
    .bind(id)
    .bind(username)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn member(db: &stube_db::Db, household: HouseholdId, account: AccountId, role: &str) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account)
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
