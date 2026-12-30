//! `GET` and `PATCH /api/v1/settings` (core-foundation design D16) behind the gateway,
//! with its scope, household binding and idempotency layers; tokens are fakes the
//! gateway verifies by name.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::settings::SettingsStore;
use stube_db::testing::TestDb;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_sdk::contributions::collect;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::{
    AccountId, AppPasswordVerifier, Authz, BoxFuture, CORE_ID, Capability, CompiledSettings,
    Contributions, CoreProblem, HouseholdId, Jti, Manifest, Module, ModuleCtx, ModuleError,
    ModulesConfig, Principal, PrincipalKind, Problem, Registry, Role, SettingsSchema,
    TokenVerifier, TxSource, Validators,
};
use tower::ServiceExt as _;

/// A module with household and account settings, on for households that have not chosen.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "1.2.3")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(settings_schema());
        Ok(())
    }
}

/// The Files module's household settings schema, contributed without its services.
struct FilesSettings;

impl Module for FilesSettings {
    fn manifest(&self) -> Manifest {
        Manifest::new("files", "0.1.0")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(stube_files::settings::schema());
        Ok(())
    }
}

/// The Photos module's household settings schema, contributed without its services.
struct PhotosSettings;

impl Module for PhotosSettings {
    fn manifest(&self) -> Manifest {
        Manifest::new("photos", "0.1.0")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(stube_photos::settings::schema());
        Ok(())
    }
}

/// A module with a settings schema, off for households that have not chosen.
struct Tasks;

impl Module for Tasks {
    fn manifest(&self) -> Manifest {
        Manifest::new("tasks", "0.4.0")
            .contract("^1")
            .default_enabled(false)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(settings_schema());
        Ok(())
    }
}

fn settings_schema() -> SettingsSchema {
    SettingsSchema::new(
        json!({
            "type": "object",
            "properties": {
                "default_view": {
                    "type": "string",
                    "enum": ["day", "week", "month"],
                    "default": "month"
                },
                "week_start": {
                    "type": "string",
                    "enum": ["monday", "sunday"],
                    "default": "monday"
                }
            }
        }),
        json!({
            "type": "object",
            "properties": {
                "default_view": {
                    "type": "string",
                    "enum": ["day", "week", "month"],
                    "default": "day"
                },
                "time_zone": {"type": "string", "default": "UTC"}
            }
        }),
    )
}

/// The core: its authorization built-ins and the settings routes.
struct Core(stube::settings::ApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz, Capability::Events])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube_authz::builtins::contribute(contributions)?;
        stube::settings::contribute(&self.0)(contributions)
    }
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

struct Fixture {
    _db: TestDb,
    db: stube_db::Db,
    api: Router,
    household: HouseholdId,
}

/// Household A with Alice (admin) and Bob (member); tokens `alice`, `bob` and `link`.
async fn fixture() -> Fixture {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_jobs::migrations(),
        ],
    )
    .await
    .unwrap();
    let a = Households::new(db.clone()).create("A").await.unwrap().id;
    let alice = account(&db, "alice").await;
    let bob = account(&db, "bob").await;
    member(&db, a, alice, "admin").await;
    member(&db, a, bob, "member").await;
    let api = api(&db, tokens(a, alice, bob));
    Fixture {
        _db: test_db,
        db,
        api,
        household: a,
    }
}

/// The gateway over the core's routes and the two test modules, with `tokens`.
fn api(db: &stube_db::Db, tokens: Tokens) -> Router {
    let db = db.clone();
    let handle = stube::settings::ApiHandle::default();
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Events);
    registry
        .register_core(Box::new(Core(handle.clone())))
        .unwrap();
    registry.register(Box::new(Notes)).unwrap();
    registry.register(Box::new(Tasks)).unwrap();
    registry.register(Box::new(FilesSettings)).unwrap();
    registry.register(Box::new(PhotosSettings)).unwrap();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
    let collected = collect(&order, &validators).unwrap();

    let store = store(&db);
    let settings_schemas: BTreeMap<String, CompiledSettings> = collected
        .contributions
        .get::<SettingsSchema>()
        .map(|(module, schema)| {
            (
                module.to_owned(),
                CompiledSettings::compile(module, schema).unwrap(),
            )
        })
        .collect();
    handle.set(stube::settings::Api::new(Arc::new(SettingsStore::new(
        settings_schemas,
    ))));

    let event_types = Arc::new(EventTypes::from_contributions(&collected.contributions));
    let events: Arc<dyn stube_sdk::Events> = Arc::new(ModuleEvents::new(CORE_ID, event_types));
    let schema = Arc::new(
        stube_authz::schema::compile(
            stube_authz::builtins::builtins()
                .iter()
                .map(|def| (CORE_ID, def)),
        )
        .unwrap(),
    );
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(schema));
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let modules: Arc<dyn HouseholdModules> = store;
    let context = core_context(
        db.clone(),
        Arc::clone(&authz),
        Arc::clone(&sealer),
        Arc::clone(&modules),
        events,
    );
    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(tokens))
        .app_password(Arc::new(NoPasswords))
        .build()
        .unwrap();
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap());
    stube_gateway::with_error_rendering(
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
    )
}

/// The household-module store: `notes` on by default, `tasks` off by default.
fn store(db: &stube_db::Db) -> Arc<stube_db::household_modules::HouseholdModulesStore> {
    let availability =
        |id: &str, default_enabled: bool| stube_db::household_modules::ModuleAvailability {
            id: id.to_owned(),
            default_enabled,
            instance_enabled: true,
        };
    Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
        db.clone(),
        [
            availability("notes", true),
            availability("tasks", false),
            availability("files", true),
            availability("photos", true),
        ],
    ))
}

/// The context the core's routes run in: a database, the authorization engine, the
/// core's event service and the household-module store.
fn core_context(
    db: stube_db::Db,
    authz: Arc<dyn Authz>,
    sealer: Arc<dyn stube_sdk::sealer::Sealer>,
    modules: Arc<dyn HouseholdModules>,
    events: Arc<dyn stube_sdk::Events>,
) -> impl Fn() -> ModuleCtx {
    move || {
        let manifest = Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz, Capability::Events]);
        ModuleCtxBuilder::new(
            &manifest,
            Value::Null,
            ModuleMetrics::new(CORE_ID, Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(ModuleTxSource::new(db.clone(), CORE_ID).unwrap()))
        .service::<dyn Authz>(Capability::Authz, Arc::clone(&authz))
        .service::<dyn stube_sdk::Events>(Capability::Events, Arc::clone(&events))
        .sealer(Arc::clone(&sealer))
        .household_modules(Arc::clone(&modules))
        .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
            &sealer,
        ))))
        .build()
        .unwrap()
    }
}

/// The fixture's tokens by name.
fn tokens(a: HouseholdId, alice: AccountId, bob: AccountId) -> Tokens {
    let user = |account: AccountId, role: Role| {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(format!("{account}-{role:?}")),
            ["core:read", "core:write"].into_iter().collect(),
        )
        .with_account_id(account)
        .with_household_id(a)
        .with_membership_role(role)
    };
    Tokens(HashMap::from([
        ("alice", user(alice, Role::Admin)),
        ("bob", user(bob, Role::Member)),
        (
            "link",
            Principal::mint(
                PrincipalKind::Link,
                Jti::new("link"),
                ["core:read", "core:write"].into_iter().collect(),
            )
            .with_household_id(a),
        ),
    ]))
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

struct Answer {
    status: StatusCode,
    body: String,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap()
    }

    fn problem(&self) -> String {
        self.json()["type"].as_str().unwrap_or_default().to_owned()
    }
}

async fn send(
    fx: &Fixture,
    method: Method,
    path: &str,
    token: &str,
    headers: &[(&str, &str)],
    body: Option<Value>,
) -> Answer {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = body.map(|body| serde_json::to_string(&body).unwrap());
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, Body::from))
        .unwrap();
    let response = fx.api.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// Settings rows for `module` in household A, household and account scoped.
async fn rows(fx: &Fixture, module: &str) -> Vec<(Option<AccountId>, Value)> {
    let source = ModuleTxSource::core(fx.db.clone());
    let mut tx = source
        .begin(&stube_sdk::TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    let rows = sqlx::query_as(
        "SELECT account_id, value FROM core.settings WHERE household_id = $1 AND module_id = $2",
    )
    .bind(fx.household)
    .bind(module)
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

const FILES_SETTINGS: &str = "/api/v1/settings/files/household";

#[tokio::test]
async fn a_member_cannot_turn_scan_reading_off() {
    let fx = fixture().await;

    let refused = send(
        &fx,
        Method::PATCH,
        FILES_SETTINGS,
        "bob",
        &[],
        Some(json!({"read_scans": false})),
    )
    .await;

    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(rows(&fx, "files").await, vec![]);
}

/// Turns face recognition `on` or off as `token`.
async fn switch_faces(fx: &Fixture, token: &str, on: bool, headers: &[(&str, &str)]) -> Answer {
    send(
        fx,
        Method::PATCH,
        "/api/v1/settings/photos/household",
        token,
        headers,
        Some(json!({"face_recognition": on})),
    )
    .await
}

#[tokio::test]
async fn member_cannot_enable_faces_is_403_problem() {
    let fx = fixture().await;

    for caller in ["bob", "link"] {
        let refused = switch_faces(&fx, caller, true, &[]).await;

        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        assert_eq!(refused.problem(), "urn:stube:problem:forbidden");
    }
    assert_eq!(rows(&fx, "photos").await, vec![]);
}

#[tokio::test]
async fn retried_settings_patch_replays() {
    let fx = fixture().await;
    let key = [("idempotency-key", "\"f1\"")];

    let first = switch_faces(&fx, "alice", true, &key).await;
    let off = switch_faces(&fx, "alice", false, &[]).await;
    let retry = switch_faces(&fx, "alice", true, &key).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.json()["household"]["face_recognition"], true);
    assert_eq!(off.status, StatusCode::OK, "{}", off.body);
    assert_eq!((retry.status, &retry.body), (first.status, &first.body));
    // The late retry of an old request must not turn it on again.
    assert_eq!(
        rows(&fx, "photos").await,
        vec![(
            None,
            json!({"face_recognition": false, "semantic_search": true})
        )]
    );
}

#[tokio::test]
async fn a_repeated_switch_is_the_same() {
    let fx = fixture().await;
    let off = || async {
        send(
            &fx,
            Method::PATCH,
            FILES_SETTINGS,
            "alice",
            &[],
            Some(json!({"read_scans": false})),
        )
        .await
    };

    let first = off().await;
    let second = off().await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!((second.status, &second.body), (first.status, &first.body));
    assert_eq!(
        rows(&fx, "files").await,
        vec![(
            None,
            json!({"read_scans": false, "trash_retention_days": 30})
        )]
    );
}

#[tokio::test]
async fn member_patches_own_account_settings() {
    let fx = fixture().await;

    let patched = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/notes/account",
        "bob",
        &[],
        Some(json!({"default_view": "week"})),
    )
    .await;

    assert_eq!(patched.status, StatusCode::OK, "{}", patched.body);
    let body = patched.json();
    assert_eq!(body["account"]["default_view"], "week");
    assert_eq!(body["account"]["time_zone"], "UTC");
    assert_eq!(body["household"]["default_view"], "month");

    let read = send(&fx, Method::GET, "/api/v1/settings/notes", "bob", &[], None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.json()["account"]["default_view"], "week");
}

#[tokio::test]
async fn member_cannot_patch_household_settings() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/notes/household",
        "bob",
        &[],
        Some(json!({"week_start": "sunday"})),
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    let read = send(&fx, Method::GET, "/api/v1/settings/notes", "bob", &[], None).await;
    assert_eq!(read.json()["household"]["week_start"], "monday");
}

#[tokio::test]
async fn member_cannot_patch_retention() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/files/household",
        "bob",
        &[],
        Some(json!({"trash_retention_days": 7})),
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    let read = send(
        &fx,
        Method::GET,
        "/api/v1/settings/files",
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.json()["household"]["trash_retention_days"], 30);
}

#[tokio::test]
async fn invalid_value_points_at_key() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/notes/household",
        "alice",
        &[],
        Some(json!({"week_start": "Funday"})),
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:validation");
    assert_eq!(answer.json()["errors"][0]["pointer"], "/week_start");
}

#[tokio::test]
async fn disabled_module_settings_not_found() {
    let fx = fixture().await;

    let read = send(&fx, Method::GET, "/api/v1/settings/tasks", "bob", &[], None).await;
    assert_eq!(read.status, StatusCode::NOT_FOUND, "{}", read.body);
    assert_eq!(read.problem(), "urn:stube:problem:not-found");

    let patch = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/tasks/account",
        "bob",
        &[],
        Some(json!({"default_view": "week"})),
    )
    .await;
    assert_eq!(patch.status, StatusCode::NOT_FOUND, "{}", patch.body);
    assert_eq!(patch.problem(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn patch_for_disabled_module_stores_nothing() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/tasks/account",
        "bob",
        &[],
        Some(json!({"default_view": "week"})),
    )
    .await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(rows(&fx, "tasks").await.len(), 0);
}

/// The gateway's cached view still says on; the commit reads the stored choice.
#[tokio::test]
async fn a_patch_admitted_before_the_module_was_turned_off_stores_nothing() {
    let fx = fixture().await;
    let patch = |scope: &'static str, view: &'static str| {
        send(
            &fx,
            Method::PATCH,
            scope,
            "alice",
            &[],
            Some(json!({"default_view": view})),
        )
    };
    let household = "/api/v1/settings/notes/household";
    let account = "/api/v1/settings/notes/account";
    assert_eq!(patch(household, "week").await.status, StatusCode::OK);
    let before = rows(&fx, "notes").await;
    let choices = store(&fx.db);
    let mut tx = ModuleTxSource::core(fx.db.clone())
        .begin(&stube_sdk::TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    choices.set(&mut tx, "notes", false, None).await.unwrap();
    choices.commit(tx).await.unwrap();

    let refused = [
        patch(household, "month").await,
        patch(account, "month").await,
    ];

    for answer in refused {
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    }
    assert_eq!(rows(&fx, "notes").await, before);
}

#[tokio::test]
async fn link_principal_is_forbidden() {
    let fx = fixture().await;

    for (method, path, body) in [
        (Method::GET, "/api/v1/settings/notes", None),
        (
            Method::PATCH,
            "/api/v1/settings/notes/account",
            Some(json!({"default_view": "week"})),
        ),
    ] {
        let answer = send(&fx, method, path, "link", &[], body).await;
        assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
        assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    }
}

#[tokio::test]
async fn idempotent_retry_replays() {
    let fx = fixture().await;
    let body = Some(json!({"default_view": "week"}));

    let first = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/notes/account",
        "bob",
        &[("idempotency-key", "\"settings-week\"")],
        body.clone(),
    )
    .await;
    let retry = send(
        &fx,
        Method::PATCH,
        "/api/v1/settings/notes/account",
        "bob",
        &[("idempotency-key", "\"settings-week\"")],
        body,
    )
    .await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.json(), first.json());
    assert_eq!(rows(&fx, "notes").await.len(), 1);
}
