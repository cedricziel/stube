//! Module instance settings (files design D25, task 35.2): one instance-wide JSON
//! document per module, validated against the module's `InstanceSettingsSchema` and
//! read through `ctx.instance_settings()`.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::FromRequestParts as _;
use serde_json::{Value, json};
use stube_db::instance_settings::InstanceSettingsStore;
use stube_db::testing::TestDb;
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::db::sqlx;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::{
    AccountId, BoxFuture, CompiledInstanceSettings, ETag, HouseholdId, IfMatch, InstanceAuditEntry,
    InstanceSettingsSchema, Jti, Manifest, ModuleCtx, Principal, PrincipalKind, Problem,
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

/// `put` replaces the whole document, so it must not fall between the read and the write of
/// a `patch`.
#[tokio::test]
async fn put_waits_for_another_writer_of_the_document() {
    let fixture = Fixture::new().await;
    let mut writer = fixture.db.instance_tx().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('core.module_instance_settings:notes'))")
        .execute(writer.conn())
        .await
        .unwrap();
    let document = json!({"limit": 6});
    let mut put = std::pin::pin!(fixture.store.put(
        &fixture.db,
        "notes",
        &document,
        AccountId::new()
    ));

    let blocked = async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_locks l JOIN pg_database d ON d.oid = l.database \
              WHERE d.datname = current_database() AND l.locktype = 'advisory' AND NOT l.granted)",
        )
        .fetch_one(writer.conn())
        .await
        .unwrap()
        {}
    };
    tokio::select! {
        done = &mut put => panic!("put did not wait: {done:?}"),
        () = blocked => {}
    }
    writer.commit().await.unwrap();

    assert_eq!(put.await.unwrap()["limit"], 6);
}

/// The `If-Match` header `value`, or none.
async fn if_match(value: Option<&ETag>) -> IfMatch {
    let mut request = axum::http::Request::new(());
    if let Some(value) = value {
        request
            .headers_mut()
            .insert(axum::http::header::IF_MATCH, value.header_value());
    }
    let (mut parts, ()) = request.into_parts();
    let Ok(if_match) = IfMatch::from_request_parts(&mut parts, &()).await;
    if_match
}

fn entry(object_id: &str) -> InstanceAuditEntry {
    InstanceAuditEntry::new("limit.set", object_id, &json!({"by": "a test"})).unwrap()
}

impl Fixture {
    /// The object of each audit entry, newest first.
    async fn audited(&self) -> Vec<String> {
        stube_db::instance_audit::list(&self.db, None, 100)
            .await
            .unwrap()
            .into_iter()
            .map(|entry| entry.object_id)
            .collect()
    }
}

#[tokio::test]
async fn a_change_based_on_an_old_version_is_refused() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");
    let settings = notes.instance_settings().unwrap();
    let admin = instance_admin();
    let read = if_match(Some(&settings.current().await.unwrap().version)).await;

    let first = settings
        .change(&admin, &json!({"limit": 6}), &read, &entry("first"))
        .await
        .unwrap();
    let late = settings
        .change(&admin, &json!({"limit": 7}), &read, &entry("late"))
        .await
        .unwrap_err();

    assert_eq!(late.type_uri(), "urn:stube:problem:precondition-failed");
    assert_eq!(first, settings.current().await.unwrap());
    assert_eq!(first.value["limit"], 6);
    assert_eq!(fixture.audited().await, ["first"]);

    // The version a change answers with is good for the next one, and none is needed.
    let next = if_match(Some(&first.version)).await;
    settings
        .change(&admin, &json!({"limit": 7}), &next, &entry("next"))
        .await
        .unwrap();
    settings
        .change(
            &admin,
            &json!({"limit": 8}),
            &if_match(None).await,
            &entry("any"),
        )
        .await
        .unwrap();
    assert_eq!(fixture.audited().await, ["any", "next", "first"]);
}

#[tokio::test]
async fn a_change_back_to_the_default_answers_with_a_version_good_for_the_next() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");
    let settings = notes.instance_settings().unwrap();
    let admin = instance_admin();
    let any = if_match(None).await;
    settings
        .change(&admin, &json!({"greeting": "hello"}), &any, &entry("set"))
        .await
        .unwrap();

    let reset = settings
        .change(&admin, &json!({"greeting": null}), &any, &entry("reset"))
        .await
        .unwrap();

    assert_eq!(reset.value["greeting"], "hi");
    let next = if_match(Some(&reset.version)).await;
    settings
        .change(&admin, &json!({"limit": 7}), &next, &entry("next"))
        .await
        .unwrap();
}

#[tokio::test]
async fn a_change_that_fails_leaves_no_audit_entry() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");
    let settings = notes.instance_settings().unwrap();
    let any = if_match(None).await;

    let invalid = settings
        .change(
            &instance_admin(),
            &json!({"limit": "lots"}),
            &any,
            &entry("x"),
        )
        .await
        .unwrap_err();
    let denied = settings
        .change(&member(), &json!({"limit": 6}), &any, &entry("x"))
        .await
        .unwrap_err();

    assert_eq!(invalid.type_uri(), "urn:stube:problem:validation");
    assert_eq!(denied.type_uri(), "urn:stube:problem:forbidden");
    assert_eq!(settings.current().await.unwrap().value["limit"], 5);
    assert_eq!(fixture.audited().await, Vec::<String>::new());
}

#[tokio::test]
async fn a_module_learns_that_the_database_was_restored() {
    let fixture = Fixture::new().await;
    let notes = fixture.ctx("notes");
    let settings = notes.instance_settings().unwrap();
    assert_eq!(settings.last_restore().await.unwrap(), None);

    let restore = async || {
        let mut tx = fixture.db.instance_tx().await.unwrap();
        stube_db::restores::record(tx.conn(), "2026-01-02T03:04:05Z")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        settings.last_restore().await.unwrap().unwrap()
    };
    let first = restore().await;
    assert_ne!(restore().await, first);
}
