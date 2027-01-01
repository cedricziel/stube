//! Exports over REST and their jobs (core-foundation tasks 21.1 to 21.3, design D17).

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::collections::HashMap;
use std::io::{Cursor, Read as _};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt as _;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use stube_db::ModuleTxSource;
use stube_db::households::Households;
use stube_db::migrate::migrate;
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::authz::ObjectRef;
use stube_sdk::contributions::collect;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::exports::{ExportFormat, ExportSink, ExportTarget, Exporter};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    AccountId, AppPasswordVerifier, Authz, BlobError, BlobHash, BlobMeta, BlobRead, Blobs,
    BoxFuture, ByteRange, ByteStream, CORE_ID, Capability, Contributions, CoreProblem, GlobalId,
    Grant, HouseholdId, Jti, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig, Principal,
    PrincipalKind, Problem, PutReceipt, Registry, Role, TokenVerifier, TxScope, TxSource,
    Validators,
};
use tower::ServiceExt as _;
use uuid::Uuid;

/// The exporter of a test module: writes the target marker under `files/hello.txt`.
struct MarkerExporter;

const TEST_FORMATS: [ExportFormat; 1] = [ExportFormat::new("test", "plain text", "txt")];

impl Exporter for MarkerExporter {
    fn formats(&self) -> &'static [ExportFormat] {
        &TEST_FORMATS
    }

    fn export<'a>(
        &'a self,
        _ctx: &'a ModuleCtx,
        _scope: &'a TxScope,
        target: ExportTarget,
        out: &'a mut dyn ExportSink,
    ) -> BoxFuture<'a, Result<(), Problem>> {
        Box::pin(async move {
            let body = match target {
                ExportTarget::Household => "household".to_owned(),
                ExportTarget::Account(account) => account.to_string(),
                _ => "unknown".to_owned(),
            };
            let mut file = out.file("files/hello.txt").await?;
            file.write_all(body.as_bytes())?;
            Ok(())
        })
    }
}

/// A module with an exporter.
struct Files;

impl Module for Files {
    fn manifest(&self) -> Manifest {
        Manifest::new("files", "1.0.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let exporter: Box<dyn Exporter> = Box::new(MarkerExporter);
        contributions.add(exporter);
        Ok(())
    }
}

/// A module without an exporter.
struct Music;

impl Module for Music {
    fn manifest(&self) -> Manifest {
        Manifest::new("music", "0.2.0").contract("^1")
    }
}

/// A module with an exporter that the instance configuration disables.
struct Calendar;

impl Module for Calendar {
    fn manifest(&self) -> Manifest {
        Manifest::new("calendar", "1.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let exporter: Box<dyn Exporter> = Box::new(MarkerExporter);
        contributions.add(exporter);
        Ok(())
    }
}

/// The core: its authorization built-ins and the export routes, jobs and type.
struct Core(stube::exports::ApiHandle);

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz, Capability::Events])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube_authz::builtins::contribute(contributions)?;
        stube::exports::contribute(&self.0)(contributions)
    }
}

/// An in-memory blob store: enough of the contract for exports and cleanup.
#[derive(Clone, Default)]
struct MemoryBlobs {
    inner: Arc<Mutex<BlobsState>>,
}

#[derive(Default)]
struct BlobsState {
    bytes: HashMap<BlobHash, Vec<u8>>,
    refs: HashMap<GlobalId, BlobHash>,
    counts: HashMap<BlobHash, usize>,
}

impl MemoryBlobs {
    fn bytes(&self, hash: &BlobHash) -> Option<Vec<u8>> {
        self.inner.lock().unwrap().bytes.get(hash).cloned()
    }

    fn references(&self, owner: &GlobalId) -> bool {
        self.inner.lock().unwrap().refs.contains_key(owner)
    }
}

impl Blobs for MemoryBlobs {
    fn put<'a>(
        &'a self,
        scope: &'a TxScope,
        mut body: ByteStream,
        _: Option<BlobHash>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
        Box::pin(async move {
            use futures_util::StreamExt as _;

            let mut bytes = Vec::new();
            while let Some(chunk) = body.next().await {
                bytes.extend_from_slice(
                    &chunk.map_err(|error| BlobError::Backend(error.to_string()))?,
                );
            }
            let hash = BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes());
            let sha256: [u8; 32] = Sha256::digest(&bytes).into();
            let meta = BlobMeta::new(
                hash,
                bytes.len() as u64,
                sha256,
                media_type.map(ToOwned::to_owned),
                OffsetDateTime::now_utc(),
            );
            self.inner.lock().unwrap().bytes.insert(hash, bytes);
            Ok((meta, PutReceipt::mint(hash, scope.household(), CORE_ID)))
        })
    }

    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a BlobHash,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
        Box::pin(async { Err(BlobError::NotFound) })
    }

    fn reference<'a>(
        &'a self,
        _: &'a mut stube_sdk::scope::HouseholdTx,
        _: &'a Principal,
        _: &'a BlobHash,
        _: &'a GlobalId,
        _: Grant<'a>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async { Err(BlobError::NotFound) })
    }

    fn reference_scoped<'a>(
        &'a self,
        _: &'a mut stube_sdk::scope::HouseholdTx,
        _: &'a TxScope,
        hash: &'a BlobHash,
        owner: &'a GlobalId,
        _: &'a PutReceipt,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async move {
            let mut state = self.inner.lock().unwrap();
            state.refs.insert(owner.clone(), *hash);
            *state.counts.entry(*hash).or_default() += 1;
            Ok(())
        })
    }

    fn release<'a>(
        &'a self,
        _: &'a mut stube_sdk::scope::HouseholdTx,
        owner: &'a GlobalId,
        _: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>> {
        Box::pin(async move {
            let mut state = self.inner.lock().unwrap();
            let Some(hash) = state.refs.remove(owner) else {
                return Ok(0);
            };
            let count = state.counts.entry(hash).or_default();
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.bytes.remove(&hash);
            }
            Ok(1)
        })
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
    exports: stube::exports::Api,
    blobs: MemoryBlobs,
    authz: Arc<dyn Authz>,
    household: HouseholdId,
    alice: AccountId,
    bob: AccountId,
}

#[expect(
    clippy::too_many_lines,
    reason = "the fixture builds the whole core and the three test modules once"
)]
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
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let alice = account(&db, "alice").await;
    let bob = account(&db, "bob").await;
    let carol = account(&db, "carol").await;
    member(&db, household, alice, "owner").await;
    member(&db, household, bob, "member").await;
    member(&db, household, carol, "admin").await;

    let handle = stube::exports::ApiHandle::default();
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Events);
    registry
        .register_core(Box::new(Core(handle.clone())))
        .unwrap();
    registry.register(Box::new(Files)).unwrap();
    registry.register(Box::new(Music)).unwrap();
    registry.register(Box::new(Calendar)).unwrap();
    let mut config = ModulesConfig::default();
    config.set_enabled("calendar", false);
    let order = registry.resolve(&config).unwrap();
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::AuthzTypeValidator::register(&mut validators).unwrap();
    let collected = collect(&order, &validators).unwrap();
    let schema = Arc::new(stube_authz::validator::compile(&collected.contributions).unwrap());
    let contributions = Arc::new(collected.contributions);
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::engine::Engine::new(schema));
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn stube_sdk::sealer::Sealer> = Arc::new(PgSealer::new(keys));
    let modules_store = Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
        db.clone(),
        [
            stube_db::household_modules::ModuleAvailability {
                id: "files".to_owned(),
                default_enabled: true,
                instance_enabled: true,
            },
            stube_db::household_modules::ModuleAvailability {
                id: "music".to_owned(),
                default_enabled: true,
                instance_enabled: true,
            },
            stube_db::household_modules::ModuleAvailability {
                id: "calendar".to_owned(),
                default_enabled: true,
                instance_enabled: false,
            },
        ],
    ));
    let modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> = modules_store.clone();
    let event_types = Arc::new(EventTypes::from_contributions(&contributions));
    let events: Arc<dyn stube_sdk::Events> = Arc::new(ModuleEvents::new(CORE_ID, event_types));
    let context = core_context(
        db.clone(),
        Arc::clone(&authz),
        Arc::clone(&sealer),
        Arc::clone(&modules),
        events,
    );

    let kind_registry = Arc::new(KindRegistry::from_contributions(&contributions, |_| true));
    let jobs: Arc<dyn stube_sdk::Jobs> = Arc::new(ModuleJobs::new(CORE_ID, kind_registry));
    let blobs = MemoryBlobs::default();
    let export_modules = vec![
        stube::exports::ExportModule {
            id: "files",
            version: "1.0.0",
            instance_enabled: true,
            records: false,
        },
        stube::exports::ExportModule {
            id: "music",
            version: "0.2.0",
            instance_enabled: true,
            records: false,
        },
        stube::exports::ExportModule {
            id: "calendar",
            version: "1.1.0",
            instance_enabled: false,
            records: false,
        },
        stube::exports::ExportModule {
            id: "shelf",
            version: "0.1.0",
            instance_enabled: true,
            records: true,
        },
    ];
    let contexts = stube::exports::Contexts::default();
    let exports = stube::exports::Api::new(
        db.clone(),
        Arc::new(blobs.clone()),
        jobs,
        Arc::clone(&authz),
        Arc::clone(&contributions),
        export_modules,
        "0.1.0".to_owned(),
        contexts.clone(),
    );
    let files_manifest = Files.manifest();
    let files_ctx = ModuleCtxBuilder::new(
        &files_manifest,
        Value::Null,
        ModuleMetrics::new("files", Arc::new(SharedMetrics::default())),
    )
    .sealer(Arc::clone(&sealer))
    .household_modules(Arc::clone(&modules))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(Arc::clone(
        &sealer,
    ))))
    .build()
    .unwrap();
    contexts.register(&files_ctx);
    handle.set(exports.clone());

    let verifiers = stube_gateway::Verifiers::builder()
        .token(Arc::new(tokens(household, alice, bob, carol)))
        .app_password(Arc::new(NoPasswords))
        .build()
        .unwrap();
    let idempotency: Arc<dyn stube_sdk::Idempotency> =
        Arc::new(stube_gateway::PgIdempotency::new(db.clone(), sealer).unwrap());
    let api = stube_gateway::with_error_rendering(
        stube_gateway::RouteTable::build(&contributions)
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
    Fixture {
        _db: test_db,
        db,
        api,
        exports,
        blobs,
        authz,
        household,
        alice,
        bob,
    }
}

fn core_context(
    db: stube_db::Db,
    authz: Arc<dyn Authz>,
    sealer: Arc<dyn stube_sdk::sealer::Sealer>,
    modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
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

fn tokens(a: HouseholdId, alice: AccountId, bob: AccountId, carol: AccountId) -> Tokens {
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
        ("alice", user(alice, Role::Owner)),
        ("bob", user(bob, Role::Member)),
        ("carol", user(carol, Role::Admin)),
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

async fn create(fx: &Fixture, token: &str, scope: &str) -> Answer {
    send(
        fx,
        Method::POST,
        "/api/v1/exports",
        token,
        &[],
        Some(json!({"scope": scope})),
    )
    .await
}

async fn run(fx: &Fixture, id: Uuid) {
    fx.exports.run_export(fx.household, id).await.unwrap();
}

async fn row(fx: &Fixture, id: Uuid) -> Option<(String, Option<String>)> {
    let source = ModuleTxSource::core(fx.db.clone());
    let mut tx = source
        .begin(&TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    let row = sqlx::query_as(
        "SELECT status, blob_hash FROM core.exports WHERE household_id = $1 AND id = $2",
    )
    .bind(fx.household)
    .bind(id)
    .fetch_optional(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    row
}

async fn set_expired(fx: &Fixture, id: Uuid) {
    let source = ModuleTxSource::core(fx.db.clone());
    let mut tx = source
        .begin(&TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    sqlx::query(
        "UPDATE core.exports SET completed_at = now() - interval '8 days', \
                expires_at = now() - interval '1 day' WHERE household_id = $1 AND id = $2",
    )
    .bind(fx.household)
    .bind(id)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

fn zip_files(bytes: &[u8]) -> HashMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).unwrap();
    let mut files = HashMap::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        let name = file.name().unwrap().into_owned();
        let mut body = Vec::new();
        file.read_to_end(&mut body).unwrap();
        files.insert(name, body);
    }
    files
}

async fn archived(fx: &Fixture, id: Uuid) -> HashMap<String, Vec<u8>> {
    let (_, hash) = row(fx, id).await.unwrap();
    let hash: BlobHash = hash.unwrap().parse().unwrap();
    zip_files(&fx.blobs.bytes(&hash).unwrap())
}

fn manifest(files: &HashMap<String, Vec<u8>>) -> Value {
    serde_json::from_slice(files.get("manifest.json").unwrap()).unwrap()
}

#[tokio::test]
async fn export_object_is_viewable_by_requester_only() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.body);
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    let object = ObjectRef::new("core/export", id);
    let source = ModuleTxSource::core(fx.db.clone());
    let mut tx = source
        .begin(&TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    let alice = Principal::mint(
        PrincipalKind::User,
        Jti::new("alice"),
        ["core:read"].into_iter().collect(),
    )
    .with_account_id(fx.alice)
    .with_household_id(fx.household)
    .with_membership_role(Role::Owner);
    let bob = Principal::mint(
        PrincipalKind::User,
        Jti::new("bob"),
        ["core:read"].into_iter().collect(),
    )
    .with_account_id(fx.bob)
    .with_household_id(fx.household)
    .with_membership_role(Role::Member);

    assert!(
        fx.authz
            .check(&mut tx, &alice, "view", &object)
            .await
            .unwrap()
    );
    assert!(
        !fx.authz
            .check(&mut tx, &bob, "view", &object)
            .await
            .unwrap()
    );
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn owner_household_export_contains_manifest_and_module_folders() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.body);
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();

    run(&fx, id).await;

    let files = archived(&fx, id).await;
    assert_eq!(
        files.get("files/hello.txt").unwrap().as_slice(),
        b"household"
    );
    let manifest = manifest(&files);
    assert_eq!(manifest["scope"], "household");
    assert!(
        manifest["modules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| { m["id"] == "files" && m["exported"] == true && m["folder"] == "files" })
    );
}

#[tokio::test]
async fn module_without_exporter_is_listed_not_exported() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(&fx, id).await;

    let files = archived(&fx, id).await;
    let manifest = manifest(&files);
    let music = manifest["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "music")
        .unwrap();
    assert_eq!(music["exported"], false);
    assert_eq!(music["reason"], "no-exporter");
    assert!(!files.keys().any(|path| path.starts_with("music/")));
}

/// A collection of `shelf` that `owner` has, with a field, `rows` rows and maybe a reader.
async fn collection(fx: &Fixture, owner: AccountId, rows: i32, reader: Option<AccountId>) -> Uuid {
    let id = Uuid::now_v7();
    let mut tx = ModuleTxSource::core(fx.db.clone())
        .begin(&TxScope::for_job(fx.household, "test"))
        .await
        .unwrap();
    for statement in [
        "INSERT INTO core.record_collections (household_id, module, id, owner_id, title, revision)
         VALUES ($1, 'shelf', $2, $3, 'Garage', 1)",
        "INSERT INTO core.record_fields (household_id, module, collection_id, id, name, kind, ordinal)
         SELECT $1, 'shelf', $2, gen_random_uuid(), 'Name', 'text', 0 WHERE $3::uuid IS NOT NULL",
    ] {
        sqlx::query(statement)
            .bind(fx.household)
            .bind(id)
            .bind(owner)
            .execute(tx.conn())
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO core.record_rows (household_id, module, collection_id, id, revision, cells)
         SELECT $1, 'shelf', $2, gen_random_uuid(), 1, '{}' FROM generate_series(1, $3)",
    )
    .bind(fx.household)
    .bind(id)
    .bind(rows)
    .execute(tx.conn())
    .await
    .unwrap();
    if let Some(reader) = reader {
        sqlx::query(
            "INSERT INTO core.authz_tuples
               (id, household_id, object_type, object_id, relation, subject_type, subject_id)
             VALUES (gen_random_uuid(), $1, 'shelf/collection', $2, 'reader', 'core/account', $3)",
        )
        .bind(fx.household)
        .bind(id)
        .bind(reader)
        .execute(tx.conn())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    id
}

async fn exported(fx: &Fixture, who: &str, scope: &str) -> HashMap<String, Vec<u8>> {
    let answer = create(fx, who, scope).await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(fx, id).await;
    archived(fx, id).await
}

#[tokio::test]
async fn account_export_has_the_records_it_owns() {
    let fx = fixture().await;
    let full = collection(&fx, fx.bob, 17, None).await;
    let even = collection(&fx, fx.bob, 8, None).await;
    let empty = collection(&fx, fx.bob, 0, None).await;
    let shared = collection(&fx, fx.alice, 1, Some(fx.bob)).await;

    let files = exported(&fx, "bob", "account").await;

    for (id, rows) in [(full, 17), (even, 8), (empty, 0)] {
        let schema: Value =
            serde_json::from_slice(&files[&format!("shelf/{id}/schema.json")]).unwrap();
        assert_eq!(schema["title"], "Garage");
        assert_eq!(schema["fields"][0]["name"], "Name");
        let lines = String::from_utf8(files[&format!("shelf/{id}/rows.jsonl")].clone()).unwrap();
        let lines: Vec<Value> = lines
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), rows);
    }
    assert!(!files.keys().any(|path| path.contains(&shared.to_string())));
    let manifest = manifest(&files);
    let modules = manifest["modules"].as_array().unwrap();
    let shelf = modules.iter().find(|m| m["id"] == "shelf").unwrap();
    assert_eq!(shelf["exported"], true);
    assert_eq!(shelf["formats"][1]["ext"], "jsonl");
}

#[tokio::test]
async fn household_export_has_no_records_of_members() {
    let fx = fixture().await;
    collection(&fx, fx.alice, 1, None).await;
    collection(&fx, fx.bob, 1, Some(fx.alice)).await;

    let files = exported(&fx, "alice", "household").await;

    let shelf: Vec<_> = files
        .keys()
        .filter(|path| path.starts_with("shelf/"))
        .collect();
    assert_eq!(shelf, ["shelf/private.txt"]);
    let manifest = manifest(&files);
    let modules = manifest["modules"].as_array().unwrap();
    let shelf = modules.iter().find(|m| m["id"] == "shelf").unwrap();
    assert_eq!(shelf["formats"].as_array().unwrap().len(), 1);
    assert_eq!(shelf["formats"][0]["ext"], "txt");
}

#[tokio::test]
async fn records_of_someone_who_left_stay_out() {
    let fx = fixture().await;
    let id = collection(&fx, fx.bob, 1, None).await;
    let before = exported(&fx, "bob", "account").await;
    assert!(before.contains_key(&format!("shelf/{id}/rows.jsonl")));
    let answer = create(&fx, "bob", "account").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    let mut tx = fx.db.instance_tx().await.unwrap();
    sqlx::query("DELETE FROM core.memberships WHERE account_id = $1")
        .bind(fx.bob)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    run(&fx, id).await;

    let files = archived(&fx, id).await;
    assert!(!files.keys().any(|path| path.starts_with("shelf/")));
}

#[tokio::test]
async fn instance_disabled_module_is_listed_not_exported() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(&fx, id).await;

    let files = archived(&fx, id).await;
    let manifest = manifest(&files);
    let calendar = manifest["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == "calendar")
        .unwrap();
    assert_eq!(calendar["exported"], false);
    assert_eq!(calendar["reason"], "instance-disabled");
    assert!(!files.keys().any(|path| path.starts_with("calendar/")));
}

#[tokio::test]
async fn non_owner_household_export_is_forbidden() {
    let fx = fixture().await;

    let answer = create(&fx, "carol", "household").await;

    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:forbidden");
    let mut tx = fx.db.instance_tx().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM core.exports")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn account_export_contains_only_own_data() {
    let fx = fixture().await;
    let answer = create(&fx, "bob", "account").await;
    assert_eq!(answer.status, StatusCode::ACCEPTED, "{}", answer.body);
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();

    run(&fx, id).await;

    let files = archived(&fx, id).await;
    assert_eq!(
        files.get("files/hello.txt").unwrap().as_slice(),
        fx.bob.to_string().as_bytes()
    );
    assert_eq!(manifest(&files)["scope"], "account");
}

#[tokio::test]
async fn idempotent_retry_returns_same_export() {
    let fx = fixture().await;
    let body = Some(json!({"scope": "household"}));
    let headers = [("idempotency-key", "\"export-once\"")];

    let first = send(
        &fx,
        Method::POST,
        "/api/v1/exports",
        "alice",
        &headers,
        body.clone(),
    )
    .await;
    let retry = send(
        &fx,
        Method::POST,
        "/api/v1/exports",
        "alice",
        &headers,
        body,
    )
    .await;

    assert_eq!(first.status, StatusCode::ACCEPTED, "{}", first.body);
    assert_eq!(retry.status, StatusCode::ACCEPTED, "{}", retry.body);
    assert_eq!(retry.json()["id"], first.json()["id"]);
    let mut tx = fx.db.instance_tx().await.unwrap();
    let exports: i64 = sqlx::query_scalar("SELECT count(*) FROM core.exports")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM core.jobs WHERE kind = 'core.export'")
        .fetch_one(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!((exports, jobs), (1, 1));
}

#[tokio::test]
async fn requester_gets_download_link() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(&fx, id).await;

    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/exports/{id}"),
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.json()["status"], "complete");
    let download = answer.json()["download"].as_str().unwrap().to_owned();
    assert!(download.starts_with("/api/v1/blobs/"), "{download}");
    assert!(
        download.contains(&format!("via=stube:core:export:{id}")),
        "{download}"
    );
}

#[tokio::test]
async fn other_member_gets_not_found() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id = answer.json()["id"].as_str().unwrap().to_owned();

    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/exports/{id}"),
        "bob",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn expired_export_is_gone() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(&fx, id).await;
    set_expired(&fx, id).await;

    let answer = send(
        &fx,
        Method::GET,
        &format!("/api/v1/exports/{id}"),
        "alice",
        &[],
        None,
    )
    .await;

    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
    assert_eq!(answer.problem(), "urn:stube:problem:not-found");
}

#[tokio::test]
async fn cleanup_releases_archive_blob() {
    let fx = fixture().await;
    let answer = create(&fx, "alice", "household").await;
    let id: Uuid = answer.json()["id"].as_str().unwrap().parse().unwrap();
    run(&fx, id).await;
    let (_, hash) = row(&fx, id).await.unwrap();
    let hash: BlobHash = hash.unwrap().parse().unwrap();
    assert!(fx.blobs.bytes(&hash).is_some());
    let owner = GlobalId::from_parts("core", "export", id).unwrap();
    assert!(fx.blobs.references(&owner));
    set_expired(&fx, id).await;

    assert_eq!(fx.exports.cleanup_expired().await.unwrap(), 1);

    assert!(row(&fx, id).await.is_none());
    assert!(fx.blobs.bytes(&hash).is_none());
    assert!(!fx.blobs.references(&owner));
}
