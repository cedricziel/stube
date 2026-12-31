//! Household-module and job-admin REST routes behind the gateway, with its scope,
//! household binding and idempotency layers; tokens are fakes verified by name.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::HashMap;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::FromRequestParts as _;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use sha2::{Digest, Sha256};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_files::Files;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_sdk::contributions::collect;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::surface::{ClientSurface, NavEntry};
use stube_sdk::{
    AccountId, AppPasswordVerifier, Authz, BoxFuture, CORE_ID, Contributions, CoreProblem,
    HouseholdId, Jti, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig, Principal,
    PrincipalKind, Problem, Registry, Role, TokenVerifier, Validators,
};
use tower::ServiceExt as _;
use uuid::Uuid;

/// A module with a navigation entry, on for households that have not chosen.
struct Notes;

impl Module for Notes {
    fn manifest(&self) -> Manifest {
        Manifest::new("notes", "1.2.3")
            .contract("^1")
            .default_enabled(true)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(ClientSurface::new().nav("Notes", "file-text"));
        Ok(())
    }
}

/// A module with a navigation entry, off for households that have not chosen.
struct Tasks;

impl Module for Tasks {
    fn manifest(&self) -> Manifest {
        Manifest::new("tasks", "0.4.0")
            .contract("^1")
            .content_reads(&["files/file"])
            .default_enabled(false)
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        contributions.add(
            ClientSurface::new().nav_entry(NavEntry::new("Tasks", "check").named("de", "Aufgaben")),
        );
        Ok(())
    }
}

/// A module the instance configuration disables; a household may still choose it.
struct Archive;

impl Module for Archive {
    fn manifest(&self) -> Manifest {
        Manifest::new("archive", "0.9.0").contract("^1")
    }
}

/// The core: its authorization built-ins and the household-module part.
struct Core(
    stube::household_modules::ApiHandle,
    stube::household_jobs::InstanceApiHandle,
);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[
                stube_sdk::Capability::Db,
                stube_sdk::Capability::Authz,
                stube_sdk::Capability::Events,
            ])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube_authz::builtins::contribute(contributions)?;
        stube::household_modules::contribute(&self.0)(contributions)?;
        stube::household_jobs::contribute(contributions, &self.1)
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
    let handle = stube::household_modules::ApiHandle::default();
    let jobs_handle = stube::household_jobs::InstanceApiHandle::default();
    jobs_handle.set(db.clone());
    jobs_handle.show_kinds(["files.thumbnail"]);
    let mut registry = Registry::default();
    registry.provide(stube_sdk::Capability::Db);
    registry.provide(stube_sdk::Capability::Authz);
    registry.provide(stube_sdk::Capability::Events);
    registry
        .register_core(Box::new(Core(handle.clone(), jobs_handle)))
        .unwrap();
    registry.register(Box::new(Notes)).unwrap();
    registry.register(Box::new(Tasks)).unwrap();
    registry.register(Box::new(Archive)).unwrap();
    let manifests = registry.manifests();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
    let collected = collect(&order, &validators).unwrap();

    let store = store(&db);
    let event_types = Arc::new(EventTypes::from_contributions(&collected.contributions));
    let events: Arc<dyn stube_sdk::Events> = Arc::new(ModuleEvents::new(CORE_ID, event_types));
    let surfaces: HashMap<&str, ClientSurface> = collected
        .contributions
        .get::<ClientSurface>()
        .map(|(module, surface)| (module, surface.clone()))
        .collect();
    let entries = manifests
        .iter()
        .filter(|manifest| manifest.id != CORE_ID)
        .map(|manifest| {
            stube::household_modules::ModuleEntry::new(
                manifest,
                surfaces.get(manifest.id).cloned(),
                manifest.id != "archive",
            )
        })
        .collect();
    handle.set(stube::household_modules::Api::new(
        Arc::clone(&store),
        entries,
        events.clone(),
    ));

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

/// The household-module store: `notes` on by default, `tasks` off by default, `archive`
/// compiled in but disabled by the instance.
fn store(db: &stube_db::Db) -> Arc<stube_db::household_modules::HouseholdModulesStore> {
    let availability = |id: &str, default_enabled: bool, instance_enabled: bool| {
        stube_db::household_modules::ModuleAvailability {
            id: id.to_owned(),
            default_enabled,
            instance_enabled,
        }
    };
    Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
        db.clone(),
        [
            availability("notes", true, true),
            availability("tasks", false, true),
            availability("archive", true, false),
        ],
    ))
}

/// The context the core's routes run in: a database, the authorization engine, the core's
/// event service and the household-module store.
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
            .capabilities(&[
                stube_sdk::Capability::Db,
                stube_sdk::Capability::Authz,
                stube_sdk::Capability::Events,
            ]);
        ModuleCtxBuilder::new(
            &manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(CORE_ID, Arc::new(SharedMetrics::default())),
        )
        .tx_source(Arc::new(ModuleTxSource::new(db.clone(), CORE_ID).unwrap()))
        .service::<dyn Authz>(stube_sdk::Capability::Authz, Arc::clone(&authz))
        .service::<dyn stube_sdk::Events>(stube_sdk::Capability::Events, Arc::clone(&events))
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
        let scopes = if role == Role::Admin {
            ["core:read", "core:write", "core:admin"]
                .into_iter()
                .collect()
        } else {
            ["core:read", "core:write"].into_iter().collect()
        };
        Principal::mint(
            PrincipalKind::User,
            Jti::new(format!("{account}-{role:?}")),
            scopes,
        )
        .with_account_id(account)
        .with_household_id(a)
        .with_membership_role(role)
    };
    let instance_admin = |name: &'static str, auth_time: time::OffsetDateTime| {
        Principal::mint(
            PrincipalKind::User,
            Jti::new(name),
            ["core:read", "instance:admin"].into_iter().collect(),
        )
        .with_account_id(AccountId::new())
        .with_auth_time(auth_time)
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
        (
            "instance-admin",
            instance_admin("instance-admin", time::OffsetDateTime::now_utc()),
        ),
        (
            "stale-instance-admin",
            instance_admin(
                "stale-instance-admin",
                time::OffsetDateTime::now_utc() - time::Duration::minutes(30),
            ),
        ),
    ]))
}

async fn insert_job(db: &stube_db::Db, household: HouseholdId, state: &str) -> Uuid {
    insert_job_with_dedup(db, household, state, None).await
}

async fn insert_job_with_dedup(
    db: &stube_db::Db,
    household: HouseholdId,
    state: &str,
    dedup_key: Option<&str>,
) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.jobs \
         (id, household_id, queue, kind, module, payload, state, attempt, error_code, dedup_key) \
         VALUES ($1, $2, 'default', 'files.thumbnail', 'files', \
                 '{\"private_name\":\"secret.jpg\"}', $3::core.job_state, 4, 'failed', $4)",
    )
    .bind(id)
    .bind(household)
    .bind(state)
    .bind(dedup_key)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

async fn set_automation_parent(db: &stube_db::Db, id: Uuid, parent: Uuid) {
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET automation_parent = $2 WHERE id = $1")
        .bind(id)
        .bind(parent)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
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
    fn json(&self) -> serde_json::Value {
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
    body: Option<String>,
) -> Answer {
    send_api(&fx.api, method, path, token, headers, body).await
}

async fn retry_job(fx: &Fixture, token: &str, base: &str, id: Uuid, key: &str) -> Answer {
    send(
        fx,
        Method::POST,
        &format!("{base}/{id}/retry"),
        token,
        &[("idempotency-key", key)],
        None,
    )
    .await
}

async fn send_api(
    api: &Router,
    method: Method,
    path: &str,
    token: &str,
    headers: &[(&str, &str)],
    body: Option<String>,
) -> Answer {
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("authorization", format!("Bearer {token}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request
        .body(body.map_or_else(Body::empty, Body::from))
        .unwrap();
    let response = api.clone().oneshot(request).await.unwrap();
    let (parts, body) = response.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    Answer {
        status: parts.status,
        body: String::from_utf8(body.to_vec()).unwrap(),
    }
}

/// `(type, module)` of every household-module event in the outbox, oldest first.
async fn module_events(fx: &Fixture) -> Vec<(String, String)> {
    let mut tx = fx.db.instance_tx().await.unwrap();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT type, envelope->'data'->>'module' FROM core.events \
         WHERE type LIKE 'dev.stube.core.module.%' ORDER BY seq",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    rows
}

#[tokio::test]
async fn member_sees_enabled_only() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "bob",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let items = answer.json()["items"].as_array().cloned().unwrap();
    let ids: Vec<&str> = items.iter().filter_map(|m| m["id"].as_str()).collect();
    // `tasks` is off by default, so a member does not learn it exists.
    assert_eq!(ids, ["notes"]);
    assert_eq!(items[0]["enabled"], true);
    assert_eq!(items[0]["version"], "1.2.3");
    assert_eq!(items[0]["surface"]["nav"]["name"], "Notes");
}

#[tokio::test]
async fn admin_sees_disabled_without_surface() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let items = answer.json()["items"].as_array().cloned().unwrap();
    let by_id = |id: &str| {
        items
            .iter()
            .find(|m| m["id"] == id)
            .unwrap_or_else(|| panic!("{id} missing from {}", answer.body))
            .clone()
    };
    assert_eq!(by_id("notes")["enabled"], true);
    assert_eq!(by_id("notes")["surface"]["nav"]["name"], "Notes");
    assert_eq!(by_id("tasks")["enabled"], false);
    // A disabled module carries no surface, but whoever manages it still reads its name.
    assert_eq!(by_id("tasks")["name"], "Tasks");
    assert_eq!(
        by_id("tasks")["names"],
        serde_json::json!({ "de": "Aufgaben" })
    );
    assert!(by_id("notes").get("names").is_none(), "{}", answer.body);
    assert!(by_id("tasks").get("surface").is_none(), "{}", answer.body);
}

/// Whoever manages the household sees whose content a module may read, also while it is off.
#[tokio::test]
async fn household_modules_item_lists_content_reads() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "alice",
        &[],
        None,
    )
    .await;

    let listed = answer.json();
    let reads = |id: &str| {
        let mut items = listed["items"].as_array().unwrap().iter();
        items.find(|m| m["id"] == id).unwrap().get("content_reads")
    };
    assert_eq!(
        reads("tasks"),
        Some(&serde_json::json!(["files/file"])),
        "{}",
        answer.body
    );
    assert_eq!(reads("notes"), None, "{}", answer.body);
}

#[tokio::test]
async fn link_principal_is_forbidden() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "link",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn admin_turns_module_off_and_emits_disabled_once() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/notes",
        "alice",
        &[],
        Some(r#"{"enabled":false}"#.to_owned()),
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["enabled"], false);
    assert!(answer.json().get("surface").is_none(), "{}", answer.body);
    // The module is off for the household now: a member no longer lists it.
    let member = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "bob",
        &[],
        None,
    )
    .await;
    assert_eq!(member.json()["items"], serde_json::json!([]));
    assert_eq!(
        module_events(&fx).await,
        [(
            "dev.stube.core.module.disabled".to_owned(),
            "notes".to_owned()
        )]
    );
}

#[tokio::test]
async fn unchanged_value_emits_no_event() {
    let fx = fixture().await;

    // `tasks` is already off, so the choice changes nothing.
    let answer = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/tasks",
        "alice",
        &[],
        Some(r#"{"enabled":false}"#.to_owned()),
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["enabled"], false);
    assert_eq!(module_events(&fx).await, []);
}

#[tokio::test]
async fn instance_disabled_module_is_stored_but_stays_off() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/archive",
        "alice",
        &[],
        Some(r#"{"enabled":true}"#.to_owned()),
    )
    .await;

    // The instance keeps `archive` off, so the effective state stays off even though the
    // household's choice was recorded.
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["enabled"], false);
    assert!(answer.json().get("surface").is_none(), "{}", answer.body);
    assert_eq!(module_events(&fx).await, []);
    // An instance-disabled module is not part of the household's list at all.
    let admin = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "alice",
        &[],
        None,
    )
    .await;
    assert!(
        admin.json()["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["id"] != "archive"),
        "{}",
        admin.body
    );
}

#[tokio::test]
async fn member_is_forbidden() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/notes",
        "bob",
        &[],
        Some(r#"{"enabled":false}"#.to_owned()),
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    // Nothing changed and nothing was published.
    let admin = send(
        &fx,
        Method::GET,
        "/api/v1/household/modules",
        "alice",
        &[],
        None,
    )
    .await;
    let notes = admin.json()["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "notes")
        .cloned()
        .unwrap();
    assert_eq!(notes["enabled"], true);
    assert_eq!(module_events(&fx).await, []);
}

#[tokio::test]
async fn unknown_module_is_not_found() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/nonexistent",
        "alice",
        &[],
        Some(r#"{"enabled":true}"#.to_owned()),
    )
    .await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn idempotent_retry_replays() {
    let fx = fixture().await;
    let body = Some(r#"{"enabled":false}"#.to_owned());

    let first = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/notes",
        "alice",
        &[("idempotency-key", "\"turn-off\"")],
        body.clone(),
    )
    .await;
    let retry = send(
        &fx,
        Method::PUT,
        "/api/v1/household/modules/notes",
        "alice",
        &[("idempotency-key", "\"turn-off\"")],
        body,
    )
    .await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.json(), first.json());
    // The choice was recorded and announced once.
    assert_eq!(
        module_events(&fx).await,
        [(
            "dev.stube.core.module.disabled".to_owned(),
            "notes".to_owned()
        )]
    );
}

#[tokio::test]
async fn admin_lists_only_own_household_dead_jobs_without_payload() {
    let fx = fixture().await;
    let household_b = Households::new(fx.db.clone()).create("B").await.unwrap().id;
    let own_dead = insert_job(&fx.db, fx.household, "dead").await;
    insert_job(&fx.db, fx.household, "pending").await;
    insert_job(&fx.db, household_b, "dead").await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/jobs?state=dead",
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let items = answer.json()["items"].as_array().cloned().unwrap();
    assert_eq!(items.len(), 1, "{}", answer.body);
    assert_eq!(items[0]["id"], own_dead.to_string());
    assert_eq!(items[0]["state"], "dead");
    assert!(items[0].get("payload").is_none(), "{}", answer.body);
}

#[tokio::test]
async fn instance_admin_sees_all_households_without_payload() {
    let fx = fixture().await;
    let household_b = Households::new(fx.db.clone()).create("B").await.unwrap().id;
    insert_job(&fx.db, fx.household, "dead").await;
    insert_job(&fx.db, household_b, "dead").await;
    insert_job(&fx.db, fx.household, "pending").await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/admin/jobs?state=dead",
        "instance-admin",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let items = answer.json()["items"].as_array().cloned().unwrap();
    assert_eq!(items.len(), 2, "{}", answer.body);
    let households: Vec<_> = items
        .iter()
        .map(|item| item["household_id"].as_str().unwrap())
        .collect();
    let first_household_uuid = fx.household.uuid().to_string();
    let second_household_uuid = household_b.uuid().to_string();
    assert!(households.contains(&first_household_uuid.as_str()));
    assert!(households.contains(&second_household_uuid.as_str()));
    assert!(items.iter().all(|item| item.get("payload").is_none()));
}

async fn audited(db: &stube_db::Db, object_id: &str) {
    let settings = stube_db::instance_settings::InstanceSettingsStore::new([(
        "notes".to_owned(),
        stube_sdk::CompiledInstanceSettings::compile(
            "notes",
            &stube_sdk::InstanceSettingsSchema::new(serde_json::json!({"type": "object"})),
        )
        .unwrap(),
    )]);
    let (mut parts, ()) = Request::new(()).into_parts();
    let Ok(anything) = stube_sdk::IfMatch::from_request_parts(&mut parts, &()).await;
    let details = serde_json::json!({"path": "/srv/example"});
    let entry = stube_sdk::InstanceAuditEntry::new("note.shown", object_id, &details).unwrap();
    settings
        .change(
            db,
            "notes",
            &serde_json::json!({object_id: true}),
            AccountId::new(),
            &anything,
            &entry,
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn a_server_admin_pages_through_the_audit_log() {
    let fx = fixture().await;
    for object_id in ["first", "second", "third"] {
        audited(&fx.db, object_id).await;
    }
    let page = async |path: &str| {
        let answer = send(&fx, Method::GET, path, "instance-admin", &[], None).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.json()
    };

    let first = page("/api/v1/admin/audit?limit=2").await;

    assert_eq!(first["items"][0]["object_id"], "third", "{first}");
    assert_eq!(first["items"][1]["object_id"], "second");
    assert_eq!(first["items"][0]["module"], "notes");
    assert_eq!(first["items"][0]["action"], "note.shown");
    assert_eq!(first["items"][0]["details"]["path"], "/srv/example");
    let cursor = first["next_cursor"].as_str().unwrap();
    let last = page(&format!("/api/v1/admin/audit?limit=2&cursor={cursor}")).await;
    assert_eq!(last["items"].as_array().unwrap().len(), 1, "{last}");
    assert_eq!(last["items"][0]["object_id"], "first");
    assert!(last["next_cursor"].is_null());
}

/// Household owners and admins read other audit logs; this one names server folders.
#[tokio::test]
async fn a_household_owner_cannot_read_the_servers_audit_log() {
    let fx = fixture().await;
    audited(&fx.db, "first").await;

    let answer = send(&fx, Method::GET, "/api/v1/admin/audit", "alice", &[], None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    assert!(!answer.body.contains("/srv/example"));
}

#[tokio::test]
async fn household_owner_on_instance_endpoint_is_403() {
    let fx = fixture().await;

    let answer = send(&fx, Method::GET, "/api/v1/admin/jobs", "alice", &[], None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn stale_auth_time_retry_is_401_step_up_required() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "dead").await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/admin/jobs/{id}/retry"),
        "stale-instance-admin",
        &[("idempotency-key", "\"stale-retry\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:step-up-required");
}

#[tokio::test]
async fn instance_retry_idempotent() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "dead").await;
    let path = format!("/api/v1/admin/jobs/{id}/retry");

    let first = send(
        &fx,
        Method::POST,
        &path,
        "instance-admin",
        &[("idempotency-key", "\"retry-once\"")],
        None,
    )
    .await;
    let replay = send(
        &fx,
        Method::POST,
        &path,
        "instance-admin",
        &[("idempotency-key", "\"retry-once\"")],
        None,
    )
    .await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(replay.status, StatusCode::OK, "{}", replay.body);
    assert_eq!(replay.json(), first.json());
}

#[tokio::test]
async fn instance_cancel_idempotent() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "pending").await;
    let path = format!("/api/v1/admin/jobs/{id}/cancel");

    let first = send(
        &fx,
        Method::POST,
        &path,
        "instance-admin",
        &[("idempotency-key", "\"cancel-once\"")],
        None,
    )
    .await;
    let replay = send(
        &fx,
        Method::POST,
        &path,
        "instance-admin",
        &[("idempotency-key", "\"cancel-once\"")],
        None,
    )
    .await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(replay.status, StatusCode::OK, "{}", replay.body);
    assert_eq!(replay.json(), first.json());
}

#[tokio::test]
async fn household_job_listing_indexes_match_filter_and_order() {
    let fx = fixture().await;
    let mut tx = fx.db.instance_tx().await.unwrap();
    let definitions: Vec<String> = sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes \
         WHERE schemaname = 'core' AND tablename = 'jobs' \
           AND indexname IN ('jobs_admin_list', 'jobs_admin_state_list') \
         ORDER BY indexname",
    )
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(definitions.len(), 2);
    assert!(
        definitions
            .iter()
            .any(|definition| { definition.contains("(household_id, id DESC)") })
    );
    assert!(
        definitions
            .iter()
            .any(|definition| { definition.contains("(household_id, state, id DESC)") })
    );
}

#[tokio::test]
async fn member_list_is_403_forbidden() {
    let fx = fixture().await;

    let answer = send(&fx, Method::GET, "/api/v1/jobs", "bob", &[], None).await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn token_without_household_is_403_household_required() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/jobs",
        "instance-admin",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:household-required");
}

#[tokio::test]
async fn other_household_job_is_404_not_found() {
    let fx = fixture().await;
    let own = insert_job(&fx.db, fx.household, "dead").await;
    let household_b = Households::new(fx.db.clone()).create("B").await.unwrap().id;
    let foreign = insert_job(&fx.db, household_b, "dead").await;

    let visible = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{own}"),
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(visible.status, StatusCode::OK, "{}", visible.body);

    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{foreign}"),
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn member_get_is_403_without_core_admin_scope() {
    let fx = fixture().await;
    let own = insert_job(&fx.db, fx.household, "dead").await;

    let visible = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{own}"),
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(visible.status, StatusCode::OK, "{}", visible.body);

    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{own}"),
        "bob",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
}

#[tokio::test]
async fn malformed_job_id_is_a_validation_problem() {
    let fx = fixture().await;

    let answer = send(
        &fx,
        Method::GET,
        "/api/v1/jobs/not-a-uuid",
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:validation");
}

#[tokio::test]
async fn cursor_from_other_filter_rejected() {
    let fx = fixture().await;
    insert_job(&fx.db, fx.household, "dead").await;
    insert_job(&fx.db, fx.household, "dead").await;
    insert_job(&fx.db, fx.household, "pending").await;

    let first = send(
        &fx,
        Method::GET,
        "/api/v1/jobs?state=dead&limit=1",
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let cursor = first.json()["next_cursor"].as_str().unwrap().to_owned();
    let next = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs?state=dead&limit=1&cursor={cursor}"),
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(next.status, StatusCode::OK, "{}", next.body);
    assert_eq!(next.json()["items"].as_array().unwrap().len(), 1);
    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs?state=pending&limit=1&cursor={cursor}"),
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:validation");
}

#[tokio::test]
async fn retry_dead_job_resets_attempts() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "dead").await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-dead\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["state"], "scheduled");
    assert_eq!(answer.json()["attempt"], 0);
    assert!(answer.json()["error_code"].is_null());
}

#[tokio::test]
async fn administrative_retry_notifies_the_job_queue_after_commit() {
    let fx = fixture().await;
    let mut listener = sqlx::postgres::PgListener::connect_with(fx.db.pool())
        .await
        .unwrap();
    listener.listen("core_jobs").await.unwrap();
    let id = insert_job(&fx.db, fx.household, "dead").await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-notify\"")],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    let notification = tokio::time::timeout(std::time::Duration::from_secs(2), listener.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(notification.payload(), "default");
}

#[tokio::test]
async fn retry_running_job_is_409_conflict() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "running").await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-running\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "running");
}

#[tokio::test]
async fn retry_deduplication_conflict_is_409_and_keeps_jobs_unchanged() {
    let fx = fixture().await;
    let dead = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("retry-key")).await;
    let pending = insert_job_with_dedup(&fx.db, fx.household, "pending", Some("retry-key")).await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{dead}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-dedup\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let states: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, state::text FROM core.jobs WHERE id = ANY($1) ORDER BY id")
            .bind(vec![dead, pending])
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        states,
        [(dead, "dead".to_owned()), (pending, "pending".to_owned())]
    );
}

#[tokio::test]
async fn retry_separates_host_stamped_parents_for_household_and_instance_admin() {
    for (token, base) in [
        ("alice", "/api/v1/jobs"),
        ("instance-admin", "/api/v1/admin/jobs"),
    ] {
        let fx = fixture().await;
        let parent = Uuid::now_v7();
        let live_other = insert_job_with_dedup(&fx.db, fx.household, "pending", Some("k")).await;
        set_automation_parent(&fx.db, live_other, Uuid::now_v7()).await;
        let dead = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("k")).await;
        set_automation_parent(&fx.db, dead, parent).await;
        let answer = retry_job(&fx, token, base, dead, "\"other-parent\"").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(answer.json()["state"], "scheduled");
        let conflicting = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("k")).await;
        set_automation_parent(&fx.db, conflicting, parent).await;
        let answer = retry_job(&fx, token, base, conflicting, "\"same-parent\"").await;
        assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
        assert_eq!(answer.problem(), "urn:stube:problem:conflict");
        let mut tx = fx.db.instance_tx().await.unwrap();
        let states: Vec<String> =
            sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = ANY($1) ORDER BY id")
                .bind(vec![dead, conflicting])
                .fetch_all(tx.conn())
                .await
                .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(states, ["scheduled", "dead"]);
    }
}

#[tokio::test]
async fn retry_conflicts_with_older_scheduled_same_key_and_keeps_jobs_unchanged() {
    let fx = fixture().await;
    let scheduled =
        insert_job_with_dedup(&fx.db, fx.household, "scheduled", Some("retry-key")).await;
    let dead = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("retry-key")).await;
    assert!(scheduled < dead);

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{dead}/retry"),
        "alice",
        &[("idempotency-key", "\"older-key-conflict\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let states: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, state::text FROM core.jobs WHERE id = ANY($1) ORDER BY id")
            .bind(vec![scheduled, dead])
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        states,
        [
            (scheduled, "scheduled".to_owned()),
            (dead, "dead".to_owned())
        ]
    );
}

#[tokio::test]
async fn retry_conflicts_with_older_pending_same_key_and_keeps_jobs_unchanged() {
    let fx = fixture().await;
    let pending = insert_job_with_dedup(&fx.db, fx.household, "pending", Some("retry-key")).await;
    let dead = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("retry-key")).await;
    assert!(pending < dead);

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{dead}/retry"),
        "alice",
        &[("idempotency-key", "\"older-pending-key-conflict\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let states: Vec<(Uuid, String)> =
        sqlx::query_as("SELECT id, state::text FROM core.jobs WHERE id = ANY($1) ORDER BY id")
            .bind(vec![pending, dead])
            .fetch_all(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        states,
        [(pending, "pending".to_owned()), (dead, "dead".to_owned())]
    );
}

#[tokio::test]
async fn retry_conflicts_when_newer_same_key_is_running() {
    let fx = fixture().await;
    let older = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("retry-key")).await;
    let newer = insert_job_with_dedup(&fx.db, fx.household, "running", Some("retry-key")).await;
    assert!(newer > older);

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{older}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-newer-running\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let rows: Vec<(Uuid, String, i32, Option<String>)> = sqlx::query_as(
        "SELECT id, state::text, attempt, error_code FROM core.jobs \
         WHERE id = ANY($1) ORDER BY id",
    )
    .bind(vec![older, newer])
    .fetch_all(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        rows,
        [
            (older, "dead".to_owned(), 4, Some("failed".to_owned())),
            (newer, "running".to_owned(), 4, Some("failed".to_owned()))
        ]
    );
}

async fn retry_waits_for_dedup_lock(fx: &Fixture, blocker_pid: i32) -> bool {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let mut tx = fx.db.instance_tx().await.unwrap();
        let blocked: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity a \
             WHERE $1 = ANY(pg_blocking_pids(a.pid)) \
               AND a.query LIKE '%pg_advisory_xact_lock%')",
        )
        .bind(blocker_pid)
        .fetch_one(tx.conn())
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if blocked {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn retry_locks_dedup_key_before_reloading_a_changed_target() {
    assert_retry_takes_dedup_lock_before_row_reload("scheduled", "cancelled", "retry-state-change")
        .await;
}

#[tokio::test]
async fn retry_locks_dedup_key_before_reloading_a_running_target() {
    assert_retry_takes_dedup_lock_before_row_reload(
        "running",
        "dead",
        "retry-running-state-change",
    )
    .await;
}

async fn assert_retry_takes_dedup_lock_before_row_reload(
    initial_state: &str,
    final_state: &str,
    key: &str,
) {
    let fx = fixture().await;
    let target = insert_job_with_dedup(&fx.db, fx.household, initial_state, Some(key)).await;

    let mut key_lock = fx.db.instance_tx().await.unwrap();
    let key_lock_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(key_lock.conn())
        .await
        .unwrap();
    stube_jobs::runner::lock_retry_dedup(
        key_lock.conn(),
        Some(fx.household),
        "files.thumbnail",
        key,
    )
    .await
    .unwrap();

    let mut row_lock = fx.db.instance_tx().await.unwrap();
    sqlx::query("SELECT id FROM core.jobs WHERE id = $1 FOR UPDATE")
        .bind(target)
        .fetch_one(row_lock.conn())
        .await
        .unwrap();

    let api = fx.api.clone();
    let idempotency_key = format!("\"{key}\"");
    let retry = tokio::spawn(async move {
        send_api(
            &api,
            Method::POST,
            &format!("/api/v1/jobs/{target}/retry"),
            "alice",
            &[("idempotency-key", idempotency_key.as_str())],
            None,
        )
        .await
    });

    let waited_for_key = retry_waits_for_dedup_lock(&fx, key_lock_pid).await;
    if !waited_for_key {
        row_lock.rollback().await.unwrap();
        key_lock.rollback().await.unwrap();
        let answer = retry.await.unwrap();
        assert!(
            waited_for_key,
            "retry did not acquire the dedup lock before waiting on the target row; response: {}",
            answer.body
        );
        return;
    }

    sqlx::query(
        "UPDATE core.jobs SET state = $2::core.job_state, finished_at = now() WHERE id = $1",
    )
    .bind(target)
    .bind(final_state)
    .execute(row_lock.conn())
    .await
    .unwrap();
    let newer = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO core.jobs \
         (id, household_id, queue, kind, module, payload, state, dedup_key) \
         VALUES ($1, $2, 'default', 'files.thumbnail', 'files', '{}', 'scheduled', $3)",
    )
    .bind(newer)
    .bind(fx.household)
    .bind(key)
    .execute(row_lock.conn())
    .await
    .unwrap();
    row_lock.commit().await.unwrap();
    key_lock.commit().await.unwrap();

    let answer = retry.await.unwrap();
    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:conflict");
}

#[tokio::test]
async fn retry_denied_for_member_leaves_job_metadata_unchanged() {
    let fx = fixture().await;
    let id = insert_job_with_dedup(&fx.db, fx.household, "dead", Some("retry-key")).await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "bob",
        &[("idempotency-key", "\"member-retry\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let row: (String, i32, Option<String>) =
        sqlx::query_as("SELECT state::text, attempt, error_code FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(row, ("dead".to_owned(), 4, Some("failed".to_owned())));
}

#[tokio::test]
async fn retry_replayed_with_same_idempotency_key_returns_first_response() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "dead").await;
    let path = format!("/api/v1/jobs/{id}/retry");
    let key = [("idempotency-key", "\"retry-replay\"")];

    let first = send(&fx, Method::POST, &path, "alice", &key, None).await;
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query(
        "UPDATE core.jobs SET state = 'dead', attempt = 9, error_code = 'second-failure', \
         finished_at = now() WHERE id = $1",
    )
    .bind(id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let replay = send(&fx, Method::POST, &path, "alice", &key, None).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(replay.status, StatusCode::OK, "{}", replay.body);
    assert_eq!(replay.json(), first.json());
    let mut tx = fx.db.instance_tx().await.unwrap();
    let (state, attempt, error_code): (String, i32, Option<String>) =
        sqlx::query_as("SELECT state::text, attempt, error_code FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        (state.as_str(), attempt, error_code.as_deref()),
        ("dead", 9, Some("second-failure"))
    );
}

#[tokio::test]
async fn retry_rolls_back_when_replay_record_cannot_be_stored() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "dead").await;
    let key_value = "retry-replay-write-failure";
    let mut key_hash = String::with_capacity(64);
    for byte in Sha256::digest(key_value.as_bytes()) {
        use std::fmt::Write as _;
        write!(&mut key_hash, "{byte:02x}").unwrap();
    }
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query(
        "CREATE FUNCTION core.fail_idempotency_completion() RETURNS trigger \
         LANGUAGE plpgsql AS $$ BEGIN \
           IF NEW.state = 'completed' AND NEW.key_hash = decode(TG_ARGV[0], 'hex') THEN \
             RAISE EXCEPTION 'injected replay-record failure'; \
           END IF; RETURN NEW; END; $$",
    )
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE TRIGGER fail_one_idempotency_completion BEFORE UPDATE \
         ON core.idempotency_keys FOR EACH ROW EXECUTE FUNCTION \
         core.fail_idempotency_completion('{key_hash}')"
    )))
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let first = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-replay-write-failure\"")],
        None,
    )
    .await;

    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query("DROP TRIGGER fail_one_idempotency_completion ON core.idempotency_keys")
        .execute(tx.conn())
        .await
        .unwrap();
    sqlx::query("DROP FUNCTION core.fail_idempotency_completion()")
        .execute(tx.conn())
        .await
        .unwrap();
    let row: (String, i32, Option<String>) =
        sqlx::query_as("SELECT state::text, attempt, error_code FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();

    assert_eq!(
        first.status,
        StatusCode::INTERNAL_SERVER_ERROR,
        "{}",
        first.body
    );
    assert_eq!(row, ("dead".to_owned(), 4, Some("failed".to_owned())));

    let retry = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/retry"),
        "alice",
        &[("idempotency-key", "\"retry-replay-write-failure\"")],
        None,
    )
    .await;
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.json()["state"], "scheduled");
}

#[tokio::test]
async fn cancel_replayed_with_same_idempotency_key_returns_first_response() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "pending").await;
    let path = format!("/api/v1/jobs/{id}/cancel");
    let key = [("idempotency-key", "\"cancel-replay\"")];

    let first = send(&fx, Method::POST, &path, "alice", &key, None).await;
    let replay = send(&fx, Method::POST, &path, "alice", &key, None).await;

    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(replay.status, StatusCode::OK, "{}", replay.body);
    assert_eq!(replay.json(), first.json());
}

#[tokio::test]
async fn cancel_running_job_sets_request_without_changing_state() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "running").await;

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/cancel"),
        "alice",
        &[("idempotency-key", "\"cancel-running\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["state"], "running");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let (state, cancel_requested): (String, bool) =
        sqlx::query_as("SELECT state::text, cancel_requested FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "running");
    assert!(cancel_requested);
}

#[tokio::test]
async fn admin_can_manage_legacy_job_with_bc_run_at() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "pending").await;
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query("UPDATE core.jobs SET run_at = '0002-01-01 00:00:00+00 BC' WHERE id = $1")
        .bind(id)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let page = send(
        &fx,
        Method::GET,
        "/api/v1/jobs?state=pending",
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert_eq!(
        page.json()["items"][0]["run_at"],
        "-0001-01-01T00:00:00.000000000Z"
    );

    let read = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{id}"),
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.json()["run_at"], "-0001-01-01T00:00:00.000000000Z");

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/cancel"),
        "alice",
        &[("idempotency-key", "\"cancel-invalid-run-at\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["state"], "cancelled");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let (state, cancel_requested): (String, bool) =
        sqlx::query_as("SELECT state::text, cancel_requested FROM core.jobs WHERE id = $1")
            .bind(id)
            .fetch_one(tx.conn())
            .await
            .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "cancelled");
    assert!(!cancel_requested);
}

#[tokio::test]
async fn member_cancel_is_403_without_core_admin_scope_and_job_unchanged() {
    let fx = fixture().await;
    let id = insert_job(&fx.db, fx.household, "pending").await;

    let visible = send(
        &fx,
        Method::GET,
        &format!("/api/v1/jobs/{id}"),
        "alice",
        &[],
        None,
    )
    .await;
    assert_eq!(visible.status, StatusCode::OK, "{}", visible.body);

    let answer = send(
        &fx,
        Method::POST,
        &format!("/api/v1/jobs/{id}/cancel"),
        "bob",
        &[("idempotency-key", "\"member-cancel\"")],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let state: String = sqlx::query_scalar("SELECT state::text FROM core.jobs WHERE id = $1")
        .bind(id)
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(state, "pending");
}

fn files_validators() -> Validators {
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    validators
}

/// The Files module's `ClientSurface` reaches the household listing unchanged, so the
/// shell can show a launcher app instead of the raw id.
/// A core context and the household-module handle with only Files enabled.
async fn files_listing() -> (
    ModuleCtx,
    stube::household_modules::ApiHandle,
    Principal,
    TestDb,
) {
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
    let account = account(&db, "alice").await;
    member(&db, a, account, "admin").await;
    let alice = Principal::mint(
        PrincipalKind::User,
        Jti::new("alice"),
        ["core:read"].into_iter().collect(),
    )
    .with_account_id(account)
    .with_household_id(a)
    .with_membership_role(Role::Admin);

    let handle = stube::household_modules::ApiHandle::default();
    let jobs_handle = stube::household_jobs::InstanceApiHandle::default();
    jobs_handle.set(db.clone());
    let mut registry = Registry::default();
    registry.provide(stube_sdk::Capability::Db);
    registry.provide(stube_sdk::Capability::Authz);
    registry.provide(stube_sdk::Capability::Blobs);
    registry.provide(stube_sdk::Capability::Jobs);
    registry.provide(stube_sdk::Capability::Events);
    registry.provide(stube_sdk::Capability::Search);
    registry.provide(stube_sdk::Capability::Scratch);
    registry.provide(stube_sdk::Capability::Mcp);
    registry.provide(stube_sdk::Capability::Thumbnails);
    registry.provide(stube_sdk::Capability::Notify);
    registry
        .register_core(Box::new(Core(handle.clone(), jobs_handle)))
        .unwrap();
    registry.register(Box::new(Files::default())).unwrap();
    let manifests = registry.manifests();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let collected = collect(&order, &files_validators()).unwrap();

    let store = Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
        db.clone(),
        [stube_db::household_modules::ModuleAvailability {
            id: "files".to_owned(),
            default_enabled: true,
            instance_enabled: true,
        }],
    ));
    let surfaces: HashMap<&str, ClientSurface> = collected
        .contributions
        .get::<ClientSurface>()
        .map(|(module, surface)| (module, surface.clone()))
        .collect();
    let entries = manifests
        .iter()
        .filter(|manifest| manifest.id != CORE_ID)
        .map(|manifest| {
            stube::household_modules::ModuleEntry::new(
                manifest,
                surfaces.get(manifest.id).cloned(),
                true,
            )
        })
        .collect();
    let event_types = Arc::new(EventTypes::from_contributions(&collected.contributions));
    let events: Arc<dyn stube_sdk::Events> = Arc::new(ModuleEvents::new(CORE_ID, event_types));
    handle.set(stube::household_modules::Api::new(
        Arc::clone(&store),
        entries,
        Arc::clone(&events),
    ));
    let schema = Arc::new(
        stube_authz::schema::compile(
            collected
                .contributions
                .get::<stube_sdk::authz::AuthzTypeDef>(),
        )
        .unwrap(),
    );
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(schema));
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let modules: Arc<dyn HouseholdModules> = store;
    let ctx = core_context(
        db.clone(),
        Arc::clone(&authz),
        Arc::clone(&sealer),
        Arc::clone(&modules),
        events,
    )();
    (ctx, handle, alice, test_db)
}

/// The Files module's `ClientSurface` reaches the household listing unchanged, so the
/// shell can show a launcher app instead of the raw id.
#[tokio::test(flavor = "multi_thread")]
async fn household_modules_listing_contains_files_surface() {
    let (ctx, handle, alice, _db) = files_listing().await;

    let page = stube::household_modules::list(&ctx, &handle, &alice)
        .await
        .unwrap();
    let files = page
        .items
        .iter()
        .find(|item| item.id == "files")
        .expect("the files module is listed");
    let surface = files.surface.as_ref().expect("the surface is published");
    assert_eq!(surface.nav.as_ref().unwrap().name, "Files");
    assert_eq!(surface.nav.as_ref().unwrap().icon, "folder");
    assert!(surface.routes.contains(&"/files/file/{id}"));
    assert!(surface.routes.contains(&"/files/save"));
    let apps: Vec<_> = surface
        .apps
        .iter()
        .map(|app| (app.id, app.nav.name))
        .collect();
    assert_eq!(apps, [("notes", "Notes")]);
    assert!(
        surface
            .open_with
            .iter()
            .any(|handler| handler.mime == "*/*" && handler.route == "/files/file/{id}")
    );
    assert!(
        surface
            .share_targets
            .iter()
            .any(|handler| handler.mime == "*/*" && handler.route == "/files/save")
    );
}

/// A client in another language shows the module's name in it, for the module and for each
/// further app.
#[tokio::test(flavor = "multi_thread")]
async fn translated_name_is_published() {
    let (ctx, handle, alice, _db) = files_listing().await;

    let page = stube::household_modules::list(&ctx, &handle, &alice)
        .await
        .unwrap();
    let files = page
        .items
        .iter()
        .find(|item| item.id == "files")
        .expect("the files module is listed");
    let surface = serde_json::to_value(files.surface.as_ref().unwrap()).unwrap();

    assert_eq!(surface["nav"]["names"]["de"], "Dateien");
    assert_eq!(surface["apps"][0]["nav"]["names"]["de"], "Notizen");
}
