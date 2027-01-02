//! Helpers shared by the database tests: a migrated database, households, their
//! transactions and spaces. Each test binary declares it `pub mod common;`, so helpers one
//! binary leaves unused are not dead code.

#![expect(
    clippy::unwrap_used,
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use bytes::Bytes;
use stube_authz::engine::Engine;
use stube_blobs::backend::Backend;
use stube_blobs::config::Quota;
use stube_blobs::store::{BlobStore, StoreSettings};
use stube_blobs::usage::DefaultQuotas;
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_gateway::{AuthzEpoch, PgChanges};
use stube_sdk::activity::{Activity, ActivityError, FeedPage, FeedQuery, NewActivity};
use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::ctx::{ModuleCtx, ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::events::{Events, NewEvent};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::{EnqueueRequest, JobError, JobId, Jobs, ScheduleId, ScheduleRequest};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
use stube_sdk::search::{Search, SearchError, SearchPage, SearchQuery};
use stube_sdk::settings::{EffectiveSettings, Settings};
use stube_sdk::thumbnails::{Thumbnail, ThumbnailSize, Thumbnails};
use stube_sdk::{
    AccountId, Authz, BlobError, BlobHash, BlobMeta, BlobRead, Blobs, BoxFuture, ByteRange,
    ByteStream, Capability, Content, ContentRead, CoreProblem, GlobalId, Grant, HouseholdId,
    Manifest, Module, Principal, Problem, PutReceipt, StorageSpace,
};
use stube_testkit::documented::{Documented, Exchange};
use time::OffsetDateTime;
use uuid::Uuid;

/// A database with the core's and Files' migrations applied.
pub async fn migrated() -> TestDb {
    migrated_on(5).await
}

/// [`migrated`] with a pool of `connections`.
pub async fn migrated_on(connections: u32) -> TestDb {
    let test_db = TestDb::with_max_connections(connections).await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_blobs::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, stube_files::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    test_db
}

/// A new household.
pub async fn household(db: &Db, name: &str) -> HouseholdId {
    Households::new(db.clone()).create(name).await.unwrap().id
}

/// A job transaction of `household`.
pub async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_files::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}

/// A space with its root folder; returns `(space, root)`.
pub async fn space(tx: &mut HouseholdTx) -> (Uuid, Uuid) {
    let (space, root) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, root_id) \
         VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
    )
    .bind(space)
    .bind(Uuid::now_v7())
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, name, name_key, origin) \
         VALUES (core.current_household(), $1, 'folder', $2, 'root', 'root', 'managed')",
    )
    .bind(root)
    .bind(space)
    .execute(tx.conn())
    .await
    .unwrap();
    (space, root)
}

/// A managed folder `name` below `parent`.
pub async fn folder(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin) VALUES (core.current_household(), $1, 'folder', $2, $3, $4, $5, 'managed')",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A managed file `name` below `parent` whose content is `blob_hash` (`bytea`).
pub async fn file_with_content(
    tx: &mut HouseholdTx,
    space: Uuid,
    parent: Uuid,
    name: &str,
    blob_hash: &[u8],
    media_type: Option<&str>,
    size: i64,
) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, media_type, size) \
         VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'managed', $6, $7, $8)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .bind(blob_hash)
    .bind(media_type)
    .bind(size)
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A user principal with a fresh account and a membership with `role` in `household`.
pub async fn member(db: &Db, household: HouseholdId, role: &str) -> Principal {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Test', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO core.memberships (household_id, account_id, role, created_at) \
         VALUES ($1, $2, $3, now())",
    )
    .bind(household)
    .bind(account.uuid())
    .bind(role)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let scopes: Scopes = ["core:read", "core:write", "files:read", "files:write"]
        .into_iter()
        .collect();
    Principal::mint(PrincipalKind::User, Jti::new("test"), scopes)
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(match role {
            "owner" => Role::Owner,
            "admin" => Role::Admin,
            "guest" => Role::Guest,
            _ => Role::Member,
        })
}

/// A principal for `account`'s account and household carrying `scopes` on its token.
#[must_use]
pub fn principal_with(account: &Principal, scopes: &[&str]) -> Principal {
    let scopes: Scopes = scopes.iter().copied().collect();
    Principal::mint(PrincipalKind::User, Jti::new("scoped"), scopes)
        .with_account_id(account.account_id().unwrap())
        .with_household_id(account.household_id().unwrap())
        .with_membership_role(Role::Member)
}

/// The authorization engine over the core built-ins and the Files types.
#[must_use]
pub fn engine() -> Engine {
    engine_with("files", &[])
}

/// [`engine`] with the types of one more `module`.
#[must_use]
pub fn engine_with(module: &'static str, types: &[stube_sdk::authz::AuthzTypeDef]) -> Engine {
    let core = stube_authz::builtins::builtins();
    let files = stube_files::authz::types();
    let schema = stube_authz::schema::compile(
        core.iter()
            .map(|d| (stube_sdk::CORE_ID, d))
            .chain(files.iter().map(|d| ("files", d)))
            .chain(types.iter().map(|d| (module, d))),
    )
    .unwrap();
    Engine::new(Arc::new(schema))
}

/// A module context over `db`: the core engine with the Files types, a real sealer and
/// cursors, and every module enabled.
#[must_use]
pub fn context(db: &Db) -> ModuleCtx {
    context_with(db, Arc::new(FakeBlobs::default()))
}

/// [`context`] whose blob store serves `blobs`' content.
#[must_use]
pub fn context_with(db: &Db, blobs: Arc<dyn Blobs>) -> ModuleCtx {
    context_with_section(db, blobs, serde_json::Value::Null)
}

/// [`context_with`] with `section` as the `[modules.files]` configuration.
#[must_use]
pub fn context_with_section(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    section: serde_json::Value,
) -> ModuleCtx {
    context_with_services(
        db,
        blobs,
        section,
        Arc::new(FixedSettings::default()),
        Arc::new(FakeJobs::default()),
    )
}

/// [`context_with_section`] with the instance settings `instance`.
#[must_use]
pub fn context_with_instance_settings(
    db: &Db,
    section: serde_json::Value,
    instance: Arc<dyn stube_sdk::InstanceSettings>,
) -> ModuleCtx {
    build_context(
        db,
        Arc::new(FakeBlobs::default()),
        section,
        Arc::new(FixedSettings::default()),
        Arc::new(FakeJobs::default()),
        Arc::new(FakeThumbnails::default()),
        instance,
    )
}

/// [`context_with_section`] with the settings and jobs services a job reads.
#[must_use]
pub fn context_with_services(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    section: serde_json::Value,
    settings: Arc<dyn Settings>,
    jobs: Arc<dyn Jobs>,
) -> ModuleCtx {
    build_context(
        db,
        blobs,
        section,
        settings,
        jobs,
        Arc::new(FakeThumbnails::default()),
        Arc::new(MemoryInstanceSettings::default()),
    )
}

/// [`context_with`] whose previews `thumbnails` answers.
#[must_use]
pub fn context_with_thumbnails(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    thumbnails: Arc<dyn Thumbnails>,
) -> ModuleCtx {
    build_context(
        db,
        blobs,
        serde_json::Value::Null,
        Arc::new(FixedSettings::default()),
        Arc::new(FakeJobs::default()),
        thumbnails,
        Arc::new(MemoryInstanceSettings::default()),
    )
}

fn build_context(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    section: serde_json::Value,
    settings: Arc<dyn Settings>,
    jobs: Arc<dyn Jobs>,
    thumbnails: Arc<dyn Thumbnails>,
    instance: Arc<dyn stube_sdk::InstanceSettings>,
) -> ModuleCtx {
    let events = Arc::new(RecordedEvents::default());
    let manifest: Manifest = stube_files::Files::default().manifest();
    // The admin listing reports each mount path's presence as startup found it.
    let config = stube_files::FilesConfig::parse(&section);
    if let Ok(checked) = config.and_then(|config| config.check(&[])) {
        stube_files::mounts::record_presence(checked.paths);
    }
    // Bound as the host binds it, so a job scope may remove the module's own objects.
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
        Arc::new(engine()),
        stube_files::MODULE_ID,
    ));
    ModuleCtxBuilder::new(
        &manifest,
        section,
        ModuleMetrics::new(stube_files::MODULE_ID, Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_files::MODULE_ID).unwrap(),
    ))
    .service::<dyn Authz>(Capability::Authz, Arc::clone(&authz))
    .service::<dyn Blobs>(Capability::Blobs, blobs)
    .service::<dyn Events>(Capability::Events, events)
    .service::<dyn Activity>(Capability::Activity, Arc::new(TestActivity))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<dyn Search>(Capability::Search, Arc::new(TestSearch))
    .service::<dyn stube_sdk::scratch::Scratch>(
        Capability::Scratch,
        Arc::new(stube_testkit::fakes::TempScratch::new()),
    )
    .service::<dyn Jobs>(Capability::Jobs, jobs)
    .service::<dyn Thumbnails>(Capability::Thumbnails, thumbnails)
    .content(Arc::new(NoContent))
    .notify(Arc::new(NoNotify))
    .changes(Arc::new(PgChanges::new(
        sealer(),
        Arc::new(AuthzEpoch::new(authz)),
    )))
    .instance_settings(instance)
    .server_folders(Arc::new(ServerFolder))
    .sealer(Arc::new(PlainSealer))
    .household_modules(Arc::new(AllModules))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer())))
    .settings(settings)
    .build()
    .unwrap()
}

/// [`context_with_section`] with the event recorder and job queue it publishes to, for
/// tests that assert what a scan published or enqueued.
#[must_use]
pub fn context_with_recorders(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    section: serde_json::Value,
) -> (ModuleCtx, Arc<RecordedEvents>, Arc<RecordedJobs>) {
    context_recording(db, blobs, section, Arc::new(TestSearch))
}

/// [`context_with_recorders`] whose documents go to `search`.
#[must_use]
pub fn context_recording(
    db: &Db,
    blobs: Arc<dyn Blobs>,
    section: serde_json::Value,
    search: Arc<dyn Search>,
) -> (ModuleCtx, Arc<RecordedEvents>, Arc<RecordedJobs>) {
    let events = Arc::new(RecordedEvents::default());
    let jobs = Arc::new(RecordedJobs::default());
    let manifest: Manifest = stube_files::Files::default().manifest();
    // The admin listing reports each mount path's presence as startup found it.
    let config = stube_files::FilesConfig::parse(&section);
    if let Ok(checked) = config.and_then(|config| config.check(&[])) {
        stube_files::mounts::record_presence(checked.paths);
    }
    let authz: Arc<dyn Authz> = Arc::new(stube_authz::ModuleAuthz::new(
        Arc::new(engine()),
        stube_files::MODULE_ID,
    ));
    let events_service: Arc<dyn Events> = events.clone();
    let jobs_service: Arc<dyn Jobs> = jobs.clone();
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        section,
        ModuleMetrics::new(stube_files::MODULE_ID, Arc::new(SharedMetrics::default())),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_files::MODULE_ID).unwrap(),
    ))
    .service::<dyn Authz>(Capability::Authz, Arc::clone(&authz))
    .service::<dyn Blobs>(Capability::Blobs, blobs)
    .service::<dyn Events>(Capability::Events, events_service)
    .service::<dyn Activity>(Capability::Activity, Arc::new(TestActivity))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<dyn Search>(Capability::Search, search)
    .service::<dyn stube_sdk::scratch::Scratch>(
        Capability::Scratch,
        Arc::new(stube_testkit::fakes::TempScratch::new()),
    )
    .service::<dyn Jobs>(Capability::Jobs, jobs_service)
    .service::<dyn Thumbnails>(Capability::Thumbnails, Arc::new(FakeThumbnails::default()))
    .content(Arc::new(NoContent))
    .notify(Arc::new(NoNotify))
    .changes(Arc::new(PgChanges::new(
        sealer(),
        Arc::new(AuthzEpoch::new(authz)),
    )))
    .instance_settings(Arc::new(MemoryInstanceSettings::default()))
    .server_folders(Arc::new(ServerFolder))
    .sealer(Arc::new(PlainSealer))
    .household_modules(Arc::new(AllModules))
    .cursors(Arc::new(stube_gateway::SealedCursors::new(sealer())))
    .settings(Arc::new(FixedSettings::default()))
    .build()
    .unwrap();
    (ctx, events, jobs)
}

/// The event types and events a context published, in order.
#[derive(Debug, Default)]
pub struct RecordedEvents(std::sync::Mutex<Vec<NewEvent>>);

impl RecordedEvents {
    /// The events published so far.
    #[must_use]
    pub fn published(&self) -> Vec<NewEvent> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The events of `type_`.
    #[must_use]
    pub fn of_type(&self, type_: &str) -> Vec<NewEvent> {
        self.published()
            .into_iter()
            .filter(|event| event.type_ == type_)
            .collect()
    }
}

impl Events for RecordedEvents {
    fn publish<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        ev: NewEvent,
    ) -> BoxFuture<'a, Result<stube_sdk::events::EventId, stube_sdk::events::EventError>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(ev);
        Box::pin(async { Ok(stube_sdk::events::EventId::new()) })
    }

    fn lanes_passed<'a>(
        &'a self,
        _: &'a TxScope,
        _: stube_sdk::events::EventId,
    ) -> BoxFuture<'a, Result<bool, stube_sdk::events::EventError>> {
        Box::pin(async { Ok(true) })
    }
}

/// Stores module activities in the test database without publishing core events.
#[derive(Debug)]
struct TestActivity;

impl Activity for TestActivity {
    fn record<'a>(
        &'a self,
        tx: &'a mut HouseholdTx,
        activity: NewActivity,
    ) -> BoxFuture<'a, Result<Uuid, ActivityError>> {
        Box::pin(async move {
            activity.validate(stube_files::MODULE_ID)?;
            let id = Uuid::now_v7();
            let id_kind = |id: &GlobalId| format!("{}/{}", id.module(), id.type_name());
            sqlx::query(
                "INSERT INTO core.activities \
                 (household_id, id, type, actor_kind, actor_id, object_kind, object_id, \
                  target_kind, target_id, origin_kind, origin_id, published) \
                 VALUES (core.current_household(), $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, now())",
            )
            .bind(id)
            .bind(activity.kind.as2_name())
            .bind(id_kind(&activity.actor))
            .bind(activity.actor.uuid())
            .bind(id_kind(&activity.object))
            .bind(activity.object.uuid())
            .bind(activity.target.as_ref().map(id_kind))
            .bind(activity.target.as_ref().map(GlobalId::uuid))
            .bind(activity.origin.as_ref().map(id_kind))
            .bind(activity.origin.as_ref().map(GlobalId::uuid))
            .execute(tx.conn())
            .await
            .map_err(|error| ActivityError::Storage(error.to_string()))?;
            Ok(id)
        })
    }

    fn feed<'a>(
        &'a self,
        _: &'a Principal,
        _: FeedQuery,
    ) -> BoxFuture<'a, Result<FeedPage, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotReady)) })
    }
}

/// A no-op Search service for Files tests that do not exercise indexing or queries.
#[derive(Debug)]
struct TestSearch;

impl Search for TestSearch {
    fn index<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: stube_sdk::search::IndexDocument,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
        _: i64,
    ) -> BoxFuture<'a, Result<(), SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: SearchQuery,
    ) -> BoxFuture<'a, Result<SearchPage, Problem>> {
        Box::pin(async { Ok(SearchPage::new(Vec::new(), None, Vec::new(), true)) })
    }
}

/// The jobs a context enqueued, in order.
#[derive(Debug, Default)]
pub struct RecordedJobs {
    requests: std::sync::Mutex<Vec<EnqueueRequest>>,
    module_off: std::sync::atomic::AtomicBool,
}

impl RecordedJobs {
    /// Refuses every later enqueue, as for a household that turned the module off.
    pub fn turn_module_off(&self) {
        self.module_off
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// The requests enqueued so far.
    #[must_use]
    pub fn enqueued(&self) -> Vec<EnqueueRequest> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The requests of `kind`.
    #[must_use]
    pub fn of_kind(&self, kind: &str) -> Vec<EnqueueRequest> {
        self.enqueued()
            .into_iter()
            .filter(|request| request.kind == kind)
            .collect()
    }
}

impl Jobs for RecordedJobs {
    fn enqueue<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        let answer = if self.module_off.load(std::sync::atomic::Ordering::Relaxed) {
            Err(JobError::ModuleDisabled)
        } else {
            self.requests
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(req);
            Ok(JobId::new())
        };
        Box::pin(async { answer })
    }

    fn cancel<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Ok(ScheduleId::new()) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Files' instance settings, held in memory: the real service keeps them in
/// `core.module_instance_settings` (files design D25), which needs the whole `stube`
/// binary; here the same schema validates them, so a module test sees the module's
/// behavior exactly.
#[derive(Debug)]
pub struct MemoryInstanceSettings {
    compiled: stube_sdk::CompiledInstanceSettings,
    value: std::sync::Mutex<serde_json::Value>,
    /// The newest restore of the database.
    pub restore: std::sync::Mutex<Option<String>>,
    /// Where a read takes a connection from for a moment, as the server's settings do.
    pool: Option<Db>,
    /// What changes left in the audit log.
    pub audit: std::sync::Mutex<Vec<stube_sdk::InstanceAuditEntry>>,
}

impl Default for MemoryInstanceSettings {
    fn default() -> Self {
        Self {
            compiled: stube_sdk::CompiledInstanceSettings::compile(
                stube_files::MODULE_ID,
                &stube_files::mounts::instance_settings_schema(),
            )
            .unwrap(),
            value: std::sync::Mutex::new(serde_json::Value::Null),
            restore: std::sync::Mutex::default(),
            pool: None,
            audit: std::sync::Mutex::default(),
        }
    }
}

impl MemoryInstanceSettings {
    /// Settings that take a connection of `db` for each read.
    #[must_use]
    pub fn reading_from(db: &Db) -> Self {
        Self {
            pool: Some(db.clone()),
            ..Self::default()
        }
    }
}

/// The effective settings every test context reports until a test asks otherwise.
#[derive(Debug, Clone)]
pub struct FixedSettings {
    /// The household document.
    pub household: serde_json::Value,
}

impl Default for FixedSettings {
    fn default() -> Self {
        Self {
            household: serde_json::json!({"trash_retention_days": stube_files::settings::DEFAULT_RETENTION_DAYS}),
        }
    }
}

impl stube_sdk::InstanceSettings for MemoryInstanceSettings {
    fn get(&self) -> BoxFuture<'_, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            if let Some(db) = &self.pool {
                let taken = db.instance_tx().await;
                drop(taken.map_err(|error| Problem::internal(&error))?);
            }
            let stored = self.value.lock().unwrap().clone();
            Ok(self
                .compiled
                .effective((!stored.is_null()).then_some(&stored)))
        })
    }

    fn put<'a>(
        &'a self,
        principal: &'a Principal,
        value: &'a serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            if !principal.is_instance_admin() {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            self.compiled.validate(value).map_err(Problem::validation)?;
            *self.value.lock().unwrap() = value.clone();
            Ok(self.compiled.merged(value))
        })
    }

    fn patch<'a>(
        &'a self,
        principal: &'a Principal,
        patch: &'a serde_json::Value,
    ) -> BoxFuture<'a, Result<serde_json::Value, Problem>> {
        Box::pin(async move {
            if !principal.is_instance_admin() {
                return Err(Problem::core(CoreProblem::Forbidden));
            }
            let stored = self.value.lock().unwrap().clone();
            let mut document = self
                .compiled
                .effective((!stored.is_null()).then_some(&stored));
            merge_patch(&mut document, patch);
            self.compiled
                .validate(&document)
                .map_err(Problem::validation)?;
            *self.value.lock().unwrap() = document.clone();
            Ok(document)
        })
    }

    fn current(&self) -> BoxFuture<'_, Result<stube_sdk::InstanceDocument, Problem>> {
        Box::pin(async move { Ok(stube_sdk::InstanceDocument::new(self.get().await?)) })
    }

    fn change<'a>(
        &'a self,
        principal: &'a Principal,
        patch: &'a serde_json::Value,
        if_match: &'a stube_sdk::IfMatch,
        entry: &'a stube_sdk::InstanceAuditEntry,
    ) -> BoxFuture<'a, Result<stube_sdk::InstanceDocument, Problem>> {
        Box::pin(async move {
            if_match.check(&self.current().await?.version)?;
            let stored = self.patch(principal, patch).await?;
            self.audit.lock().unwrap().push(entry.clone());
            Ok(stube_sdk::InstanceDocument::new(stored))
        })
    }

    fn last_restore(&self) -> BoxFuture<'_, Result<Option<String>, Problem>> {
        Box::pin(async { Ok(self.restore.lock().unwrap().clone()) })
    }
}

impl Settings for FixedSettings {
    fn effective<'a>(
        &'a self,
        _: &'a TxScope,
    ) -> BoxFuture<'a, Result<EffectiveSettings, Problem>> {
        Box::pin(async {
            Ok(EffectiveSettings {
                household: self.household.clone(),
                account: serde_json::json!({}),
            })
        })
    }
}

/// RFC 7396: object members merge recursively, a null member removes the key, and
/// anything else replaces the target.
fn merge_patch(target: &mut serde_json::Value, patch: &serde_json::Value) {
    let serde_json::Value::Object(members) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = serde_json::Value::Object(serde_json::Map::new());
    }
    let serde_json::Value::Object(target) = target else {
        return;
    };
    for (key, value) in members {
        if value.is_null() {
            target.remove(key);
        } else {
            merge_patch(
                target.entry(key.clone()).or_insert(serde_json::Value::Null),
                value,
            );
        }
    }
}

/// The bytes and media type stored under one hash.
type Stored = BTreeMap<BlobHash, (Vec<u8>, Option<String>)>;

/// Records what a handler enqueues instead of running a job service.
#[derive(Debug, Default)]
pub struct FakeJobs {
    enqueued: std::sync::Mutex<Vec<EnqueueRequest>>,
}

impl FakeJobs {
    /// The requests enqueued so far.
    #[must_use]
    pub fn enqueued(&self) -> Vec<EnqueueRequest> {
        self.enqueued.lock().unwrap().clone()
    }
}

impl Jobs for FakeJobs {
    fn enqueue<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        Box::pin(async move {
            self.enqueued.lock().unwrap().push(req);
            Ok(JobId::new())
        })
    }

    fn cancel<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: JobId,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: ScheduleRequest,
    ) -> BoxFuture<'a, Result<ScheduleId, JobError>> {
        Box::pin(async { Ok(ScheduleId::new()) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), JobError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Blob content held in memory, shared by every context of one test.
#[derive(Debug, Default)]
pub struct FakeBlobs {
    files: std::sync::Mutex<Stored>,
    space: OnceLock<StorageSpace>,
    space_broken: std::sync::atomic::AtomicBool,
    space_reads: std::sync::atomic::AtomicUsize,
}

impl FakeBlobs {
    /// The space the store reports from now on; it reports none before.
    pub fn set_space(&self, space: StorageSpace) {
        let _ = self.space.set(space);
    }

    /// Makes every later space lookup fail.
    pub fn break_space(&self) {
        self.space_broken
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// How often the space was looked up.
    pub fn space_reads(&self) -> usize {
        self.space_reads.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Stores `bytes` under the arbitrary `hash` and returns the `bytea` a node row keeps.
    pub fn store(&self, hash: [u8; 32], bytes: &[u8], media_type: Option<&str>) -> Vec<u8> {
        let hash = BlobHash::from_bytes(hash);
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(hash, (bytes.to_vec(), media_type.map(str::to_owned)));
        hash.as_bytes().to_vec()
    }
}

fn never_written() -> BlobError {
    BlobError::Backend("the download path never writes blobs".into())
}

impl Blobs for FakeBlobs {
    fn space<'a>(
        &'a self,
        _: &'a TxScope,
    ) -> BoxFuture<'a, Result<Option<StorageSpace>, BlobError>> {
        Box::pin(async {
            self.space_reads
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if self.space_broken.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(BlobError::Backend("the usage rows are unreadable".into()));
            }
            Ok(self.space.get().copied())
        })
    }

    fn put<'a>(
        &'a self,
        _: &'a TxScope,
        _: ByteStream,
        _: Option<BlobHash>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(BlobMeta, PutReceipt), BlobError>> {
        Box::pin(async { Err(never_written()) })
    }

    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        hash: &'a BlobHash,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<BlobRead, BlobError>> {
        Box::pin(async move {
            let files = self
                .files
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (bytes, media_type) = files.get(hash).ok_or(BlobError::NotFound)?;
            let size = u64::try_from(bytes.len()).unwrap_or_default();
            let Some(selected) = range.resolve(size) else {
                return Err(BlobError::RangeNotSatisfiable { size });
            };
            let start = usize::try_from(selected.start).unwrap_or_default();
            let end = usize::try_from(selected.end).unwrap_or_default();
            let meta = BlobMeta::new(
                *hash,
                size,
                [0; 32],
                media_type.clone(),
                OffsetDateTime::UNIX_EPOCH,
            );
            let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(Bytes::from(
                bytes[start..end].to_vec(),
            ))]));
            Ok(BlobRead::new(meta, selected, body))
        })
    }

    fn reference<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a BlobHash,
        _: &'a GlobalId,
        _: Grant<'a>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), BlobError>> {
        Box::pin(async { Err(never_written()) })
    }

    fn release<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a GlobalId,
        _: Option<&'a BlobHash>,
    ) -> BoxFuture<'a, Result<u64, BlobError>> {
        Box::pin(async { Err(never_written()) })
    }
}

/// A real blob store over an in-memory object store and a temporary staging directory: an
/// upload leaves a claim for the caller's account, exactly as the upload API does.
#[derive(Debug)]
pub struct Storage {
    store: BlobStore,
    _staging: tempfile::TempDir,
}

impl Storage {
    /// A store with no quotas.
    #[must_use]
    pub fn unlimited(db: &Db) -> Self {
        Self::new(
            db,
            DefaultQuotas {
                household: Quota::Unlimited,
                account: Quota::Unlimited,
            },
        )
    }

    /// A store whose accounts may hold at most `bytes` bytes.
    #[must_use]
    pub fn with_account_quota(db: &Db, bytes: u64) -> Self {
        Self::new(
            db,
            DefaultQuotas {
                household: Quota::Unlimited,
                account: Quota::Bytes(bytes),
            },
        )
    }

    /// A store whose households may hold at most `bytes` bytes.
    #[must_use]
    pub fn with_household_quota(db: &Db, bytes: u64) -> Self {
        Self::new(
            db,
            DefaultQuotas {
                household: Quota::Bytes(bytes),
                account: Quota::Unlimited,
            },
        )
    }

    /// A store that takes no file larger than `bytes` bytes.
    #[must_use]
    pub fn with_max_size(db: &Db, bytes: u64) -> Self {
        let quotas = DefaultQuotas {
            household: Quota::Unlimited,
            account: Quota::Unlimited,
        };
        Self::build(db, quotas, bytes, std::time::Duration::from_hours(24))
    }

    /// A store that gives an upload `expiry` to finish.
    #[must_use]
    pub fn with_upload_expiry(db: &Db, expiry: std::time::Duration) -> Self {
        let quotas = DefaultQuotas {
            household: Quota::Unlimited,
            account: Quota::Unlimited,
        };
        Self::build(db, quotas, 1 << 30, expiry)
    }

    fn new(db: &Db, quotas: DefaultQuotas) -> Self {
        Self::build(db, quotas, 1 << 30, std::time::Duration::from_hours(24))
    }

    fn build(
        db: &Db,
        quotas: DefaultQuotas,
        max_size: u64,
        upload_expiry: std::time::Duration,
    ) -> Self {
        let staging = tempfile::tempdir().unwrap();
        let backend = Backend::in_memory(staging.path().to_owned());
        let store = BlobStore::new(
            db.clone(),
            backend,
            StoreSettings {
                max_size,
                claim_ttl: std::time::Duration::from_hours(24),
                upload_expiry,
                quotas,
                gc_grace: std::time::Duration::from_hours(168),
                gc_delete: true,
            },
        );
        Self {
            store,
            _staging: staging,
        }
    }

    /// The [`Blobs`] handle the host binds to Files.
    #[must_use]
    pub fn handle(&self) -> Arc<dyn Blobs> {
        Arc::new(
            self.store
                .for_module(stube_files::MODULE_ID, Arc::new(engine())),
        )
    }

    /// Whether a caller can renew a claim using a charged reference.
    pub async fn can_claim(&self, actor: &Principal, hash: BlobHash) -> bool {
        let scope = TxScope::from_principal(actor).unwrap();
        !self
            .store
            .check(&scope, actor.account_id().unwrap(), &[hash])
            .await
            .unwrap()
            .is_empty()
    }

    /// Collect unreferenced blobs in the disposable store.
    pub async fn collect(&self) -> i64 {
        self.store.collect_garbage(&|| false).await.unwrap().removed
    }

    /// Releases what lapsed claims still charge, as the expiry job does.
    pub async fn expire_claims(&self) {
        self.store.expire_claims().await.unwrap();
    }

    /// Uploads `bytes` as `p`, leaving the claim the create route needs.
    pub async fn upload(&self, p: &Principal, bytes: &[u8], media_type: Option<&str>) -> BlobHash {
        self.try_upload(p, bytes, media_type).await.unwrap()
    }

    /// [`Storage::upload`] for a test that expects the store to refuse.
    ///
    /// # Errors
    ///
    /// The store's refusal.
    pub async fn try_upload(
        &self,
        p: &Principal,
        bytes: &[u8],
        media_type: Option<&str>,
    ) -> Result<BlobHash, BlobError> {
        let scope = TxScope::from_principal(p).unwrap();
        let body: ByteStream = Box::pin(futures_util::stream::iter([Ok(Bytes::copy_from_slice(
            bytes,
        ))]));
        self.handle()
            .put(&scope, body, None, media_type)
            .await
            .map(|(put, _)| put.hash)
    }
}

/// Refuses every content read: Files serves its own bytes through `blobs`, not through
/// another module's content.
struct NoContent;

impl Content for NoContent {
    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }

    fn read_for<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a GlobalId,
        _: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::NotFound)) })
    }
}

/// Copies values instead of sealing them: the tests keep no secret.
struct PlainSealer;

impl KeyOps for PlainSealer {
    fn seal(&self, _: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(plaintext.to_vec())
    }

    fn open(&self, _: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(sealed.to_vec())
    }

    fn mac(&self, data: &[u8]) -> Vec<u8> {
        data.to_vec()
    }

    fn verify_mac(&self, data: &[u8], tag: &[u8]) -> bool {
        data == tag
    }
}

impl Sealer for PlainSealer {
    fn seal(&self, _: &str, _: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(plaintext.to_vec())
    }

    fn open(&self, _: &str, _: &[u8], sealed: &[u8]) -> Result<Vec<u8>, SealError> {
        Ok(sealed.to_vec())
    }

    fn derive(&self, _: &str, _: &[u8]) -> DerivedKey {
        DerivedKey::new(Arc::new(PlainSealer))
    }
}

/// No test here reads a notice; `notices` has its own inbox.
struct NoNotify;

impl stube_sdk::notify::Notify for NoNotify {
    fn send<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: stube_sdk::notify::NewNotification,
    ) -> BoxFuture<'a, Result<stube_sdk::notify::SendOutcome, stube_sdk::notify::NotifyError>> {
        Box::pin(async { Ok(stube_sdk::notify::SendOutcome::Suppressed) })
    }

    fn mark_subject_read<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: stube_sdk::notify::SubjectRead,
    ) -> BoxFuture<'a, Result<u64, stube_sdk::notify::NotifyError>> {
        Box::pin(async { Ok(0) })
    }
}

/// Every module is on in every household.
#[derive(Debug)]
pub(super) struct AllModules;

impl HouseholdModules for AllModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(true) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::from([stube_files::MODULE_ID.to_owned()])) })
    }
}

/// A real sealer over a freshly generated master key, so cursors and idempotency records
/// bind and refuse exactly as in the server. One per process: a context built for the
/// same test must open the sync states another one sealed.
#[must_use]
pub fn sealer() -> Arc<dyn Sealer> {
    static SEALER: OnceLock<Arc<dyn Sealer>> = OnceLock::new();
    Arc::clone(SEALER.get_or_init(|| {
        let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
        Arc::new(stube_db::sealer::PgSealer::new(ring))
    }))
}

/// An in-process app over the real gateway: the Files routes and pipeline with `token`
/// as the only accepted bearer.
pub fn app(db: &TestDb, ctx: ModuleCtx, principal: Principal, token: &str) -> axum::Router {
    app_with_verifier(db, ctx, Arc::new(FixedToken(token.to_owned(), principal)))
}

/// The same app, accepting each `(token, principal)` pair.
pub fn app_with_tokens(db: &TestDb, ctx: ModuleCtx, tokens: &[(&str, Principal)]) -> axum::Router {
    app_with_verifier(
        db,
        ctx,
        Arc::new(MultiToken(
            tokens
                .iter()
                .map(|(token, principal)| ((*token).to_owned(), principal.clone()))
                .collect(),
        )),
    )
}

/// The same app, accepting each `(token, principal)` pair and app passwords `passwords`.
pub fn app_with_tokens_and_passwords(
    db: &TestDb,
    ctx: ModuleCtx,
    tokens: &[(&str, Principal)],
    passwords: Arc<dyn stube_sdk::AppPasswordVerifier>,
) -> axum::Router {
    app_with_authenticators(
        db,
        ctx,
        Arc::new(MultiToken(
            tokens
                .iter()
                .map(|(token, principal)| ((*token).to_owned(), principal.clone()))
                .collect(),
        )),
        passwords,
        Arc::new(AllModules),
    )
}

/// The same app, authenticated by `verifier`.
pub fn app_with_verifier(
    db: &TestDb,
    ctx: ModuleCtx,
    verifier: Arc<dyn stube_sdk::TokenVerifier>,
) -> axum::Router {
    app_with_authenticators(
        db,
        ctx,
        verifier,
        Arc::new(NoAppPasswords),
        Arc::new(AllModules),
    )
}

/// The same app, accepting app passwords `passwords` too (protocol routes) and with
/// `modules` deciding which modules a household has on.
pub fn app_with_authenticators(
    db: &TestDb,
    ctx: ModuleCtx,
    verifier: Arc<dyn stube_sdk::TokenVerifier>,
    passwords: Arc<dyn stube_sdk::AppPasswordVerifier>,
    modules: Arc<dyn HouseholdModules>,
) -> axum::Router {
    let _table = stube_gateway::RouteTable::build(&contributions()).unwrap();
    let mut registry = stube_sdk::Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Blobs);
    registry.provide(Capability::Events);
    registry.provide(Capability::Jobs);
    registry.provide(Capability::Search);
    registry.provide(Capability::Mcp);
    registry.provide(Capability::Scratch);
    registry.provide(Capability::Thumbnails);
    registry.provide(Capability::Notify);
    registry.register_core(Box::new(Core)).unwrap();
    registry
        .register(Box::new(stube_files::Files::default()))
        .unwrap();
    let order = registry
        .resolve(&stube_sdk::ModulesConfig::default())
        .unwrap();
    let mut validators = stube_sdk::Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();
    let table = stube_gateway::RouteTable::build(&collected.contributions).unwrap();
    let verifiers = stube_gateway::Verifiers::builder()
        .token(verifier)
        .app_password(passwords)
        .build()
        .unwrap();
    let binding = stube_gateway::HouseholdBinding::new(db.db().clone(), modules);
    let limits = stube_gateway::RateLimits::new(
        &stube_gateway::RateLimitConfig::default(),
        Arc::new(|_, _| Some(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))),
    );
    let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(
        stube_gateway::PgIdempotency::new(db.db().clone(), Arc::new(PlainSealer)).unwrap(),
    );
    stube_gateway::with_error_rendering(table.router(
        &move |_| ctx.clone(),
        &verifiers,
        &binding,
        &limits,
        &idempotency,
    ))
}

/// Accepts `username` with `password` and answers `principal`; anything else is
/// `401 unauthenticated`, as identity does for an unknown app password.
#[derive(Debug, Clone)]
pub struct OnePassword {
    /// The accepted username.
    pub username: String,
    /// Its password.
    pub password: String,
    /// The principal the password authenticates.
    pub principal: Principal,
}

impl stube_sdk::AppPasswordVerifier for OnePassword {
    fn verify<'a>(
        &'a self,
        username: &'a str,
        password: &'a str,
    ) -> BoxFuture<'a, Result<Principal, Problem>> {
        let accepted = username == self.username && password == self.password;
        let principal = self.principal.clone();
        Box::pin(async move {
            if accepted {
                Ok(principal)
            } else {
                Err(Problem::core(CoreProblem::Unauthenticated))
            }
        })
    }
}

/// Files is off for every household.
#[derive(Debug, Clone, Copy)]
pub struct NoModules;

impl HouseholdModules for NoModules {
    fn is_enabled<'a>(
        &'a self,
        _: HouseholdId,
        _: &'a str,
    ) -> BoxFuture<'a, Result<bool, Problem>> {
        Box::pin(async { Ok(false) })
    }

    fn enabled_set(&self, _: HouseholdId) -> BoxFuture<'_, Result<BTreeSet<String>, Problem>> {
        Box::pin(async { Ok(BTreeSet::new()) })
    }
}

/// Every contribution of the core and Files, validated as at startup.
#[must_use]
pub fn contributions() -> stube_sdk::AllContributions {
    contributions_of(stube_files::Files::default())
}

/// [`contributions`] with those of `files`.
#[must_use]
pub fn contributions_of(files: stube_files::Files) -> stube_sdk::AllContributions {
    let mut registry = stube_sdk::Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Blobs);
    registry.provide(Capability::Events);
    registry.provide(Capability::Jobs);
    registry.provide(Capability::Search);
    registry.provide(Capability::Mcp);
    registry.provide(Capability::Scratch);
    registry.provide(Capability::Thumbnails);
    registry.provide(Capability::Notify);
    registry.register_core(Box::new(Core)).unwrap();
    registry.register(Box::new(files)).unwrap();
    let order = registry
        .resolve(&stube_sdk::ModulesConfig::default())
        .unwrap();
    let mut validators = stube_sdk::Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    stube_sdk::contributions::collect(&order, &validators)
        .unwrap()
        .contributions
}

/// The core pseudo-module the gateway needs in the registry.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Db, Capability::Authz])
    }

    fn contribute(
        &self,
        contributions: &mut stube_sdk::Contributions,
    ) -> Result<(), stube_sdk::ModuleError> {
        for def in stube_authz::builtins::builtins() {
            contributions.add(def);
        }
        Ok(())
    }
}

/// Accepts one bearer token and answers with the principal the caller set.
struct FixedToken(String, Principal);

impl stube_sdk::TokenVerifier for FixedToken {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let accepted = bearer == self.0;
        let principal = self.1.clone();
        Box::pin(async move {
            if accepted {
                Ok(principal)
            } else {
                Err(Problem::core(CoreProblem::Unauthenticated))
            }
        })
    }
}

/// Accepts each of several bearer tokens and answers with its principal.
#[derive(Debug, Clone)]
pub struct MultiToken(BTreeMap<String, Principal>);

/// A token verifier accepting each `(token, principal)` pair.
#[must_use]
pub fn tokens(pairs: &[(&str, Principal)]) -> MultiToken {
    MultiToken(
        pairs
            .iter()
            .map(|(token, principal)| ((*token).to_owned(), principal.clone()))
            .collect(),
    )
}

impl stube_sdk::TokenVerifier for MultiToken {
    fn verify<'a>(&'a self, bearer: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        let found = self.0.get(bearer).cloned();
        Box::pin(async move { found.ok_or_else(|| Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// Rejects every app password.
#[derive(Debug, Clone, Copy)]
pub struct NoAppPasswords;

impl stube_sdk::AppPasswordVerifier for NoAppPasswords {
    fn verify<'a>(&'a self, _: &'a str, _: &'a str) -> BoxFuture<'a, Result<Principal, Problem>> {
        Box::pin(async { Err(Problem::core(CoreProblem::Unauthenticated)) })
    }
}

/// One request through `app`: its status and JSON body (the raw text when it is not
/// JSON).
pub async fn call(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    key: Option<&str>,
    body: Option<&str>,
) -> (http::StatusCode, serde_json::Value) {
    let (status, _, value) = call_with(app, method, path, token, key, &[], body).await;
    (status, value)
}

/// [`call`] with extra headers, returning the response headers too.
pub async fn call_with(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    key: Option<&str>,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (http::StatusCode, http::HeaderMap, serde_json::Value) {
    use tower::ServiceExt as _;

    let mut request = http::Request::builder()
        .method(method.clone())
        .uri(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {token}"));
    if let Some(key) = key {
        request = request.header("idempotency-key", key);
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let sent = body.unwrap_or_default().to_owned();
    let request = request
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(axum::body::Body::from(sent.clone()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    let value = if bytes.is_empty() {
        serde_json::Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| serde_json::Value::String(String::from_utf8_lossy(&bytes).into()))
    };
    if let Some(path) = path.strip_prefix("/api/files/v1") {
        documented().check(Exchange {
            method: &method,
            path,
            request: &serde_json::from_str(&sent).unwrap_or_default(),
            status,
            headers: &headers,
            answer: if value.is_string() {
                &serde_json::Value::Null
            } else {
                &value
            },
        });
    }
    (status, headers, value)
}

/// What the API document says about the Files routes.
fn documented() -> &'static Documented {
    static DOCUMENTED: OnceLock<Documented> = OnceLock::new();
    DOCUMENTED.get_or_init(|| {
        Documented::new(
            contributions()
                .get::<stube_sdk::RouteSpec>()
                .filter(|(module, _)| *module == stube_files::MODULE_ID)
                .map(|(_, route)| route),
        )
    })
}

/// A managed file `name` below `parent`; its blob hash is 32 zero bytes.
pub async fn file(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, blob_hash, size) VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, \
         'managed', $6, 1)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .bind([0_u8; 32].to_vec())
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A folder `name` below `parent`, with the `parent` tuple `actor` writes on create.
pub async fn linked_folder(
    tx: &mut HouseholdTx,
    actor: &Principal,
    space: Uuid,
    parent: Uuid,
    name: &str,
) -> Uuid {
    let id = folder(tx, space, parent, name).await;
    engine()
        .write(
            tx,
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/folder", id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await
        .unwrap();
    id
}

/// A file `name` below `parent`, with the `parent` tuple `actor` writes on create.
pub async fn linked_file(
    tx: &mut HouseholdTx,
    actor: &Principal,
    space: Uuid,
    parent: Uuid,
    name: &str,
) -> Uuid {
    let id = file(tx, space, parent, name).await;
    engine()
        .write(
            tx,
            actor,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::new("files/file", id),
                "parent",
                SubjectRef::new("files/folder", parent),
            ))],
            &[],
        )
        .await
        .unwrap();
    id
}

/// The caller's home space id and root, creating the home on first use.
pub async fn home(ctx: &ModuleCtx, principal: &Principal) -> (Uuid, Uuid) {
    let spaces = stube_files::spaces::list(ctx, principal).await.unwrap();
    let home = spaces
        .into_iter()
        .find(|space| space.kind == stube_files::spaces::SpaceKind::Home)
        .unwrap();
    (
        home.id,
        Uuid::parse_str(home.root.rsplit(':').next().unwrap()).unwrap(),
    )
}

/// The account subject of `p`.
#[must_use]
pub fn account_of(p: &Principal) -> SubjectRef {
    SubjectRef::new("core/account", p.account_id().unwrap().uuid())
}

/// Writes `(object, relation, subject)` tuples as `actor`.
pub async fn grant(
    tx: &mut HouseholdTx,
    actor: &Principal,
    tuples: Vec<(ObjectRef, &str, SubjectRef)>,
) {
    let add: Vec<TupleWrite> = tuples
        .into_iter()
        .map(|(object, relation, subject)| {
            TupleWrite::permanent(TupleKey::new(object, relation, subject))
        })
        .collect();
    engine().write(tx, actor, &add, &[]).await.unwrap();
}

/// Removes `(object, relation, subject)` tuples as `actor`.
pub async fn revoke(
    tx: &mut HouseholdTx,
    actor: &Principal,
    tuples: Vec<(ObjectRef, &str, SubjectRef)>,
) {
    let remove: Vec<TupleKey> = tuples
        .into_iter()
        .map(|(object, relation, subject)| TupleKey::new(object, relation, subject))
        .collect();
    engine().write(tx, actor, &[], &remove).await.unwrap();
}

/// One request through `app` with `headers`: its status, headers and body.
pub async fn request(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    headers: &[(&str, &str)],
) -> (http::StatusCode, http::HeaderMap, Bytes) {
    send(app, method, path, token, headers, None).await
}

/// One request through `app` with `headers` and `body`.
pub async fn send(
    app: axum::Router,
    method: http::Method,
    path: &str,
    token: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> (http::StatusCode, http::HeaderMap, Bytes) {
    use tower::ServiceExt as _;

    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header(http::header::AUTHORIZATION, format!("Bearer {token}"));
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let body = body.map_or_else(axum::body::Body::empty, |bytes| {
        axum::body::Body::from(bytes.to_vec())
    });
    let response = app.oneshot(request.body(body).unwrap()).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let body = axum::body::to_bytes(response.into_body(), 16 << 20)
        .await
        .unwrap();
    (status, headers, body)
}

/// One request with exactly `headers` (no bearer token added), returning status, headers
/// and body text.
pub async fn send_raw(
    app: axum::Router,
    method: http::Method,
    path: &str,
    headers: &[(&str, &str)],
) -> (http::StatusCode, http::HeaderMap, String) {
    use tower::ServiceExt as _;

    let mut request = http::Request::builder().method(method).uri(path);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = app
        .oneshot(request.body(axum::body::Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 16 << 20)
        .await
        .unwrap();
    (
        status,
        headers,
        String::from_utf8_lossy(&bytes).into_owned(),
    )
}

/// A thumbnail service that answers what a test sets and records what it was asked.
#[derive(Debug, Default)]
pub struct FakeThumbnails {
    answer: std::sync::Mutex<Option<Thumbnail>>,
    full: std::sync::atomic::AtomicBool,
    refused: std::sync::atomic::AtomicBool,
    asked: std::sync::Mutex<Vec<(GlobalId, BlobHash, String, ThumbnailSize)>>,
}

impl FakeThumbnails {
    /// What every later request answers; nothing set answers `Unavailable`.
    pub fn answer(&self, thumbnail: Thumbnail) {
        *self.answer.lock().unwrap() = Some(thumbnail);
    }

    /// Makes every later request find the disk full.
    pub fn fill_the_disk(&self) {
        self.full.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Makes every later request find that the content is not for the one who asks.
    pub fn refuse(&self) {
        self.refused
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// The requests so far.
    pub fn asked(&self) -> Vec<(GlobalId, BlobHash, String, ThumbnailSize)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Thumbnails for FakeThumbnails {
    fn request<'a>(
        &'a self,
        scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        media_type: &'a str,
    ) -> BoxFuture<'a, Result<Thumbnail, BlobError>> {
        self.request_sized(scope, owner, hash, media_type, ThumbnailSize::Small)
    }

    fn request_sized<'a>(
        &'a self,
        _scope: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a BlobHash,
        media_type: &'a str,
        size: ThumbnailSize,
    ) -> BoxFuture<'a, Result<Thumbnail, BlobError>> {
        Box::pin(async move {
            self.asked
                .lock()
                .unwrap()
                .push((owner.clone(), *hash, media_type.to_owned(), size));
            if self.full.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(BlobError::InsufficientStorage {
                    scope: stube_sdk::QuotaScope::Instance,
                });
            }
            if self.refused.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(BlobError::NotFound);
            }
            Ok(self
                .answer
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(Thumbnail::Unavailable))
        })
    }
}

/// A file `name` below `parent` that lives in a ready mounted folder.
pub async fn external_file(tx: &mut HouseholdTx, space: Uuid, parent: Uuid, name: &str) -> Uuid {
    let (id, mount) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query(
        "INSERT INTO m_files.mounts (household_id, id, config_id, folder_id, state, created_by) \
         VALUES (core.current_household(), $1, 'fixture', $2, 'ready', $1)",
    )
    .bind(mount)
    .bind(parent)
    .execute(tx.conn())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, name, name_key, \
         origin, mount_id, ext_path, media_type, size) \
         VALUES (core.current_household(), $1, 'file', $2, $3, $4, $5, 'external', $6, $4, \
         'image/jpeg', 1)",
    )
    .bind(id)
    .bind(space)
    .bind(parent)
    .bind(name)
    .bind(stube_files::names::name_key(name))
    .bind(mount)
    .execute(tx.conn())
    .await
    .unwrap();
    id
}

/// A live share link `link` that lets its visitor view the file `id`.
pub async fn link_to(db: &Db, actor: &Principal, link: Uuid, id: Uuid) {
    link_to_object(db, actor, link, "files/file", id).await;
}

/// A live share link `link` that lets its visitor view the folder `id`.
pub async fn link_to_folder(db: &Db, actor: &Principal, link: Uuid, id: Uuid) {
    link_to_object(db, actor, link, "files/folder", id).await;
}

async fn link_to_object(
    db: &Db,
    actor: &Principal,
    link: Uuid,
    object_type: &'static str,
    id: Uuid,
) {
    let household = actor.household_id().unwrap();
    let mut tx = db.instance_tx().await.unwrap();
    sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
           token_hash, expires_at, created_by) \
         VALUES ($1, $2, $6, $3, 'viewer', $4, now() + interval '1 day', $5)",
    )
    .bind(link)
    .bind(household)
    .bind(id)
    .bind([7u8; 32].to_vec())
    .bind(Uuid::now_v7())
    .bind(object_type)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut tx = begin(db, household).await;
    grant(
        &mut tx,
        actor,
        vec![(
            ObjectRef::new(object_type, id),
            "viewer",
            SubjectRef::new("core/link", link),
        )],
    )
    .await;
    tx.commit().await.unwrap();
}

/// What tracing wrote while a test ran.
#[derive(Clone, Debug, Default)]
pub struct Log(Arc<std::sync::Mutex<Vec<u8>>>);

impl Log {
    /// Everything written so far.
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Log {
    type Writer = Self;

    fn make_writer(&'a self) -> Self {
        self.clone()
    }
}

/// Starts capturing the tracing output of the current thread until the guard drops: the test
/// runs on one thread (`current_thread`), so nothing of other tests lands in it.
#[must_use]
pub fn capture() -> (Log, tracing::subscriber::DefaultGuard) {
    let log = Log::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(log.clone())
        .with_ansi(false)
        // The digits of a time can match the ones a test looks for.
        .without_time()
        .with_max_level(tracing::Level::DEBUG)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    (log, guard)
}

/// The name of a folder that [`ServerFolder`] calls the server's own.
pub const SERVER_FOLDER: &str = "servers-own";

/// Calls a folder the server's own when it holds an entry [`SERVER_FOLDER`].
#[derive(Debug)]
pub struct ServerFolder;

impl stube_sdk::ServerFolders for ServerFolder {
    fn overlap(&self, folder: &std::fs::File) -> bool {
        rustix::fs::statat(folder, SERVER_FOLDER, rustix::fs::AtFlags::SYMLINK_NOFOLLOW).is_ok()
    }
}

/// An instance administrator: `instance:admin`, an account and no household.
#[must_use]
pub fn instance_admin() -> Principal {
    Principal::mint(
        PrincipalKind::User,
        Jti::new("admin"),
        ["instance:admin"].into_iter().collect(),
    )
    .with_account_id(AccountId::new())
    .with_auth_time(OffsetDateTime::now_utc())
}
