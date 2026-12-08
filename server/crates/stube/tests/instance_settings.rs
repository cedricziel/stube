//! Module instance settings (files design D25, task 35.2): one instance-wide JSON
//! document per module, validated against the module's `InstanceSettingsSchema` and
//! read through `ctx.instance_settings()`.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use stube_db::instance_settings::InstanceSettingsStore;
use stube_db::testing::TestDb;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::{
    AccountId, BoxFuture, CompiledInstanceSettings, HouseholdId, InstanceSettingsSchema, Jti,
    Manifest, ModuleCtx, Principal, PrincipalKind, Problem,
};

/// Who cannot sign or unseal anything; instance settings never do.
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

/// Every module is on in every household.
struct EveryModuleOn;

impl HouseholdModules for EveryModuleOn {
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

/// A schema that defaults every member and refuses unknown ones.
fn schema(properties: &Value) -> InstanceSettingsSchema {
    InstanceSettingsSchema::new(json!({
        "type": "object",
        "properties": properties,
        "additionalProperties": false,
    }))
}

struct Fixture {
    _db: TestDb,
    db: stube_db::Db,
    store: Arc<InstanceSettingsStore>,
}

impl Fixture {
    async fn new() -> Self {
        let test_db = TestDb::migrated().await.unwrap();
        let db = test_db.db().clone();
        let store = Arc::new(InstanceSettingsStore::new([
            (
                "notes".to_owned(),
                CompiledInstanceSettings::compile(
                    "notes",
                    &schema(&json!({
                        "greeting": {"type": ["string", "null"], "default": "hi"},
                        "limit": {"type": "integer", "default": 5},
                        "mounts": {
                            "type": "object",
                            "additionalProperties": {"type": "array", "items": {"type": "string"}}
                        },
                    })),
                )
                .unwrap(),
            ),
            (
                "tasks".to_owned(),
                CompiledInstanceSettings::compile(
                    "tasks",
                    &schema(&json!({
                        "greeting": {"type": ["string", "null"], "default": "hi"},
                        "limit": {"type": "integer", "default": 5},
                    })),
                )
                .unwrap(),
            ),
        ]));
        Self {
            _db: test_db,
            db,
            store,
        }
    }

    /// The context of `module`, with instance settings serving from `now`.
    fn ctx_at(
        &self,
        module: &'static str,
        now: impl Fn() -> Instant + Send + Sync + 'static,
    ) -> ModuleCtx {
        let manifest = Manifest::new(module, "0.1.0").contract("^1");
        let sealer: Arc<dyn Sealer> = Arc::new(NoSealer);
        ModuleCtxBuilder::new(
            &manifest,
            Value::Null,
            ModuleMetrics::new(module, Arc::new(SharedMetrics::default())),
        )
        .sealer(Arc::clone(&sealer))
        .household_modules(Arc::new(EveryModuleOn))
        .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer)))
        .instance_settings(Arc::new(
            stube::instance_settings::ModuleInstanceSettings::new(
                module,
                self.db.clone(),
                Arc::clone(&self.store),
            )
            .with_clock(now),
        ))
        .build()
        .unwrap()
    }

    /// The context of `module` on the real clock.
    fn ctx(&self, module: &'static str) -> ModuleCtx {
        self.ctx_at(module, Instant::now)
    }
}

/// A principal holding `instance:admin`, belonging to no household.
fn instance_admin() -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["instance:admin"].into_iter().collect(),
    )
    .with_account_id(AccountId::new())
}

/// A household member without `instance:admin`.
fn member() -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("member"),
        ["notes:read", "notes:write"].into_iter().collect(),
    )
    .with_account_id(AccountId::new())
    .with_household_id(HouseholdId::new())
}

#[tokio::test]
async fn module_reads_only_its_own_instance_settings() {
    let fixture = Fixture::new().await;
    let admin = instance_admin();

    // Both modules declare the same schema, so one reading the other's row would be
    // visible rather than falling back to its own defaults.
    fixture
        .ctx("notes")
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": "notes", "limit": 1}))
        .await
        .unwrap();
    fixture
        .ctx("tasks")
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": "tasks", "limit": 2}))
        .await
        .unwrap();

    // Fresh contexts read through the database, not the writer's cache.
    let notes = fixture.ctx("notes");
    let tasks = fixture.ctx("tasks");
    assert_eq!(
        notes.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "notes", "limit": 1})
    );
    assert_eq!(
        tasks.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "tasks", "limit": 2})
    );
}

#[tokio::test]
async fn put_returns_what_a_reader_sees() {
    let fixture = Fixture::new().await;
    let writer = fixture.ctx("notes");
    let admin = instance_admin();

    // An explicit `null` takes the default (RFC 7396), and the write returns that
    // document, so a reader and the writer agree.
    let stored = writer
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": null, "limit": 3}))
        .await
        .unwrap();

    assert_eq!(stored, json!({"greeting": "hi", "limit": 3}));
    assert_eq!(
        fixture
            .ctx("notes")
            .instance_settings()
            .unwrap()
            .get()
            .await
            .unwrap(),
        stored
    );
}

#[tokio::test]
async fn put_without_instance_admin_is_forbidden() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");

    let problem = notes
        .instance_settings()
        .unwrap()
        .put(&member(), &json!({"greeting": "not mine"}))
        .await
        .unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:forbidden");
    assert_eq!(
        notes.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "hi", "limit": 5})
    );
}

#[tokio::test]
async fn invalid_instance_settings_is_validation_with_pointer() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");
    let admin = instance_admin();

    let problem = notes
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": "hello", "limit": "lots"}))
        .await
        .unwrap_err();

    assert_eq!(problem.type_uri(), "urn:stube:problem:validation");
    assert_eq!(problem.extensions()["errors"][0]["pointer"], "/limit");
    assert_eq!(
        notes.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "hi", "limit": 5})
    );
}

#[tokio::test]
async fn setting_change_visible_within_five_seconds() {
    let fixture = Fixture::new().await;
    let start = Instant::now();
    let now = Arc::new(Mutex::new(start));
    let clock = Arc::clone(&now);
    let reader = fixture.ctx_at("notes", move || *clock.lock().unwrap());
    let writer = fixture.ctx("notes");
    let admin = instance_admin();

    writer
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": "one", "limit": 1}))
        .await
        .unwrap();
    assert_eq!(
        reader.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "one", "limit": 1})
    );

    writer
        .instance_settings()
        .unwrap()
        .put(&admin, &json!({"greeting": "two", "limit": 2}))
        .await
        .unwrap();
    // The reader cached the first document; another process sees it immediately.
    assert_eq!(
        reader.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "one", "limit": 1})
    );
    assert_eq!(
        fixture
            .ctx("notes")
            .instance_settings()
            .unwrap()
            .get()
            .await
            .unwrap(),
        json!({"greeting": "two", "limit": 2})
    );

    *now.lock().unwrap() = start + Duration::from_secs(5);
    assert_eq!(
        reader.instance_settings().unwrap().get().await.unwrap(),
        json!({"greeting": "two", "limit": 2})
    );
}

#[tokio::test]
async fn concurrent_patches_keep_every_writer() {
    let fixture = Fixture::new().await;
    let admin = instance_admin();
    let writer = |index: usize| {
        let ctx = fixture.ctx("notes");
        let admin = admin.clone();
        async move {
            let patch = json!({"mounts": {format!("m{index}"): ["*"]}});
            ctx.instance_settings()
                .unwrap()
                .patch(&admin, &patch)
                .await
                .unwrap();
        }
    };

    futures_util::future::join_all((0..8).map(writer)).await;

    let document = fixture
        .ctx("notes")
        .instance_settings()
        .unwrap()
        .get()
        .await
        .unwrap();
    for index in 0..8 {
        assert_eq!(document["mounts"][format!("m{index}")], json!(["*"]));
    }
}
