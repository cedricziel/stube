//! Helpers shared by the Music tests: a migrated database, households, their members,
//! transactions and the authorization engine started as the server starts it.

#![expect(
    clippy::missing_panics_doc,
    reason = "fixtures fail the test by panicking"
)]

use std::sync::Arc;

use bytes::Bytes;
use futures_util::StreamExt as _;
use stube_authz::engine::Engine;
use stube_blobs::ContentService;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::testing::TestDb;
use stube_db::{Db, ModuleTxSource};
use stube_gateway::SealedCursors;
use stube_sdk::authz::{AuthzTypeDef, ObjectRef, SubjectRef, TupleKey, TupleWrite};
use stube_sdk::blobs::ByteRange;
use stube_sdk::content::{ContentMeta, ContentRead, ContentSource, Presence};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::events::{EventError, EventId, Events, NewEvent};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::{
    EnqueueRequest, JobCtx, JobError, JobHandler, JobId, JobKind, JobOutcome, Jobs, ScheduleId,
    ScheduleRequest,
};
use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
use stube_sdk::scope::{HouseholdTx, TxScope, TxSource};
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, CoreProblem, GlobalId, HouseholdId, Manifest,
    Module, ModuleCtx, ModuleError, ModulesConfig, Principal, Problem, Registry, SharedMetrics,
};

/// A database with the core's, Files' and Music's migrations applied.
pub async fn migrated() -> TestDb {
    let test_db = TestDb::new().await.unwrap();
    migrate(
        test_db.db(),
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            stube_gateway::migrations(),
            stube_jobs::migrations(),
            stube_blobs::migrations(),
            // Before any module source: it installs `btree_gin`, which Music's indexes use.
            stube_search::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, stube_files::MIGRATIONS),
            MigrationSource::module(stube_music::MODULE_ID, stube_music::migrations::MIGRATIONS),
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

/// A job transaction of `household` in Music's module.
pub async fn begin(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_music::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "music.test"))
        .await
        .unwrap()
}

/// A job transaction of `household` in Files' module.
pub async fn begin_files(db: &Db, household: HouseholdId) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_files::MODULE_ID)
        .unwrap()
        .begin(&TxScope::for_job(household, "files.test"))
        .await
        .unwrap()
}

/// A transaction of `household` for `scope`.
pub async fn begin_as(db: &Db, scope: &TxScope) -> HouseholdTx {
    ModuleTxSource::new(db.clone(), stube_music::MODULE_ID)
        .unwrap()
        .begin(scope)
        .await
        .unwrap()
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
    let scopes: Scopes = ["core:read", "core:write", "files:read", "music:read"]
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

/// Grants `principal` the `viewer` relation on Files' `file` in `household`.
pub async fn grant(db: &Db, household: HouseholdId, principal: &Principal, file: &GlobalId) {
    let mut tx = begin(db, household).await;
    let tuple = TupleWrite::permanent(TupleKey::new(
        ObjectRef::new("files/file", file.uuid()),
        "viewer",
        SubjectRef::new("core/account", principal.account_id().unwrap().uuid()),
    ));
    engine()
        .write(&mut tx, principal, &[tuple], &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Every type the server compiles at startup for these tests: the core's built-ins,
/// Files' and Music's.
#[must_use]
pub fn types() -> Vec<(&'static str, &'static AuthzTypeDef)> {
    let core = Box::leak(Box::new(stube_authz::builtins::builtins()));
    let files = Box::leak(Box::new(stube_files::authz::types()));
    let music = Box::leak(Box::new(stube_music::authz::types()));
    core.iter()
        .map(|def| (stube_sdk::CORE_ID, def))
        .chain(files.iter().map(|def| ("files", def)))
        .chain(music.iter().map(|def| (stube_music::MODULE_ID, def)))
        .collect()
}

/// The sealer the engine and the cursors use, once per test binary.
pub fn sealer() -> Arc<dyn stube_sdk::sealer::Sealer> {
    static SEALER: std::sync::OnceLock<Arc<dyn stube_sdk::sealer::Sealer>> =
        std::sync::OnceLock::new();
    Arc::clone(SEALER.get_or_init(|| {
        let (ring, _) = stube_db::sealer::KeyRing::generate(1).unwrap();
        Arc::new(stube_db::sealer::PgSealer::new(ring))
    }))
}

/// The authorization engine over the core built-ins and the Files and Music types, with
/// the cursor service the resolver's `list_objects` fast path needs.
#[must_use]
pub fn engine() -> Engine {
    let schema = stube_authz::schema::compile(types()).unwrap();
    Engine::new(Arc::new(schema)).with_cursors(Arc::new(SealedCursors::new(sealer())))
}

/// The bytes a fake file serves: its content, or the failure an offline mount produces.
#[derive(Clone, Debug)]
pub enum Stored {
    /// A file Files stores itself.
    Bytes(Vec<u8>),
    /// A file on an external mount, which the content service serves the same way.
    External(Vec<u8>),
    /// A managed file whose `ETag` can change between range reads.
    Versioned(Vec<u8>, String),
    /// An offline external mount.
    Offline,
    /// A file on a mount that answers no read after the first part.
    FirstPart(Vec<u8>),
}

/// Files' content source: the fake files, keyed by household and file uuid as RLS would
/// scope them.
#[derive(Clone, Debug, Default)]
pub struct Files(
    Arc<std::sync::Mutex<std::collections::BTreeMap<(HouseholdId, uuid::Uuid), Stored>>>,
    Arc<std::sync::atomic::AtomicU64>,
    Arc<std::sync::Mutex<std::collections::BTreeMap<uuid::Uuid, Presence>>>,
);

impl Files {
    /// What Files answers when asked whether `file` still exists; `Unknown` until then.
    pub fn says(&self, file: uuid::Uuid, presence: Presence) {
        self.2
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(file, presence);
    }

    /// Adds a managed file holding `bytes`.
    #[must_use]
    pub fn managed(&self, household: HouseholdId, bytes: &[u8]) -> GlobalId {
        self.add(household, Stored::Bytes(bytes.to_vec()))
    }

    /// Adds a file on an external mount holding `bytes` (files design D3).
    #[must_use]
    pub fn external(&self, household: HouseholdId, bytes: &[u8]) -> GlobalId {
        self.add(household, Stored::External(bytes.to_vec()))
    }

    /// Adds a managed file with a chosen content validator.
    #[must_use]
    pub fn versioned(&self, household: HouseholdId, bytes: &[u8], etag: &str) -> GlobalId {
        self.add(
            household,
            Stored::Versioned(bytes.to_vec(), etag.to_owned()),
        )
    }

    /// Replaces bytes and validator for a versioned test file.
    pub fn replace_versioned(
        &self,
        household: HouseholdId,
        file_id: uuid::Uuid,
        bytes: &[u8],
        etag: &str,
    ) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(
                (household, file_id),
                Stored::Versioned(bytes.to_vec(), etag.to_owned()),
            );
    }

    /// Takes the content of a file away, as a mount that goes offline.
    pub fn lose(&self, household: HouseholdId, file_id: uuid::Uuid) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((household, file_id), Stored::Offline);
    }

    /// Adds a file whose mount is offline.
    #[must_use]
    pub fn offline(&self, household: HouseholdId) -> GlobalId {
        self.add(household, Stored::Offline)
    }

    /// Adds a file on a mount that refuses every part but the first.
    #[must_use]
    pub fn first_part(&self, household: HouseholdId, bytes: &[u8]) -> GlobalId {
        self.add(household, Stored::FirstPart(bytes.to_vec()))
    }

    /// The bytes the source has served, over every read.
    #[must_use]
    pub fn served(&self) -> u64 {
        self.1.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn add(&self, household: HouseholdId, stored: Stored) -> GlobalId {
        let id = GlobalId::from_parts("files", "file", uuid::Uuid::now_v7()).unwrap();
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert((household, id.uuid()), stored);
        id
    }
}

impl Module for Files {
    fn manifest(&self) -> Manifest {
        Manifest::new("files", "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in stube_files::authz::types() {
            contributions.add(def);
        }
        for event_type in stube_files::events::event_types() {
            contributions.add(event_type);
        }
        contributions.add::<Box<dyn ContentSource>>(Box::new(Source(self.clone())));
        contributions.add::<Box<dyn stube_sdk::snapshot::SnapshotSource>>(Box::new(
            stube_files::snapshot::FilesSnapshot,
        ));
        Ok(())
    }
}

struct Source(Files);

impl ContentSource for Source {
    fn object_type(&self) -> &'static str {
        "files/file"
    }

    fn presence<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<Presence>, Problem>> {
        let said = self
            .0
            .2
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let answers = ids
            .iter()
            .map(|id| said.get(&id.uuid()).copied().unwrap_or_default())
            .collect();
        Box::pin(async move { Ok(answers) })
    }

    fn open<'a>(
        &'a self,
        _: &'a ModuleCtx,
        scope: &'a TxScope,
        id: &'a GlobalId,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<ContentRead, Problem>> {
        let stored = self
            .0
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&(scope.household(), id.uuid()))
            .cloned();
        Box::pin(async move {
            let managed = matches!(stored, Some(Stored::Bytes(_)));
            let (bytes, etag) = match stored.ok_or_else(|| Problem::core(CoreProblem::NotFound))? {
                Stored::Bytes(bytes) | Stored::External(bytes) => (bytes, "v1".to_owned()),
                Stored::Versioned(bytes, etag) => (bytes, etag),
                Stored::FirstPart(bytes)
                    if matches!(range, ByteRange::Bounded { first: 0, .. }) =>
                {
                    (bytes, "v1".to_owned())
                }
                Stored::Offline | Stored::FirstPart(_) => {
                    return Err(Problem::module(
                        "files",
                        "mount-unavailable",
                        http::StatusCode::SERVICE_UNAVAILABLE,
                        "The mount is offline",
                    ));
                }
            };
            let size = bytes.len() as u64;
            let selected = range
                .resolve(size)
                .ok_or_else(|| Problem::from(stube_sdk::BlobError::RangeNotSatisfiable { size }))?;
            let body = Bytes::from(bytes).slice(
                usize::try_from(selected.start).unwrap()..usize::try_from(selected.end).unwrap(),
            );
            self.0
                .1
                .fetch_add(body.len() as u64, std::sync::atomic::Ordering::SeqCst);
            let mut meta = ContentMeta::new(
                size,
                Some("audio/flac".to_owned()),
                etag,
                OffsetDateTime::UNIX_EPOCH,
            );
            // Files names a hash only for what it stores itself.
            if managed {
                meta = meta.with_hash(stube_sdk::BlobHash::from_bytes([0; 32]));
            }
            Ok(ContentRead::new(
                meta,
                selected,
                Box::pin(futures_util::stream::iter([Ok(body)])),
            ))
        })
    }
}

/// The core pseudo-module, for the built-in authorization types.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0").contract("^1")
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        for def in stube_authz::builtins::builtins() {
            contributions.add(def);
        }
        Ok(())
    }
}

/// The content service as the server wires it, with Music's handle and a context to call
/// the read helpers through.
#[derive(Debug)]
pub struct World {
    /// Music's module context, holding the bound content service.
    pub music: ModuleCtx,
    /// Jobs recorded by the Music context.
    pub jobs: Arc<RecordedJobs>,
    /// Events published by the Music context.
    pub events: Arc<RecordedEvents>,
    /// Search submissions and removals recorded by the Music context.
    pub search: Arc<RecordedSearch>,
    /// The blobs the Music context stored.
    pub blobs: Arc<MemoryBlobs>,
}

/// Builds the content service over `files` and Music's manifest.
#[must_use]
pub fn world(db: &Db, files: &Files) -> World {
    world_with_file_module(
        db,
        Box::new(files.clone()),
        Arc::new(MemoryBlobs::default()),
        false,
        None,
    )
}

/// Builds the test context with the production Jobs implementation.
#[must_use]
pub fn world_with_jobs(db: &Db, files: &Files, jobs: Arc<dyn Jobs>) -> World {
    world_with_file_module(
        db,
        Box::new(files.clone()),
        Arc::new(MemoryBlobs::default()),
        false,
        Some(jobs),
    )
}

/// Builds the content service with the production Files module and its content source.
#[must_use]
pub fn world_with_production_files(db: &Db, blobs: Arc<dyn stube_sdk::Blobs>) -> World {
    world_with_file_module(
        db,
        Box::new(stube_files::Files::default()),
        blobs,
        true,
        None,
    )
}

/// The capabilities the test server provides.
const WORLD_CAPABILITIES: [Capability; 10] = [
    Capability::Db,
    Capability::Blobs,
    Capability::Authz,
    Capability::Events,
    Capability::Jobs,
    Capability::Mcp,
    Capability::Scratch,
    Capability::Search,
    Capability::Thumbnails,
    Capability::Notify,
];

fn world_validators() -> stube_sdk::contributions::Validators {
    let mut validators = stube_sdk::contributions::Validators::new();
    stube_gateway::register_validators(&mut validators);
    stube_authz::validator::AuthzTypeValidator::register(&mut validators).unwrap();
    stube_web::WebBundleValidator::register(&mut validators).unwrap();
    validators
        .register::<stube_sdk::mcp::ToolSpec>(Box::new(stube_mcp::validate::ToolValidator))
        .unwrap();
    validators
        .register::<stube_sdk::mcp::ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator))
        .unwrap();
    validators
}

fn world_with_file_module(
    db: &Db,
    files: Box<dyn Module>,
    file_blobs: Arc<dyn stube_sdk::Blobs>,
    production_files: bool,
    jobs_service: Option<Arc<dyn Jobs>>,
) -> World {
    let mut registry = Registry::default();
    registry.register_core(Box::new(Core)).unwrap();
    registry.register(files).unwrap();
    registry
        .register(Box::new(stube_music::Music::default()))
        .unwrap();
    for capability in WORLD_CAPABILITIES {
        registry.provide(capability);
    }
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
    let validators = world_validators();
    let collected = stube_sdk::contributions::collect(&order, &validators).unwrap();
    let household_modules = Arc::new(HouseholdModulesStore::new(
        db.clone(),
        [
            ModuleAvailability {
                id: "files".into(),
                default_enabled: true,
                instance_enabled: true,
            },
            ModuleAvailability {
                id: "music".into(),
                default_enabled: true,
                instance_enabled: true,
            },
        ],
    ));
    let content = ContentService::new(
        Arc::new(collected.contributions),
        &registry.manifests(),
        household_modules.clone(),
        Arc::new(engine()),
        db.clone(),
        &SharedMetrics::default(),
    );
    let sealer = sealer();
    let metrics = Arc::new(SharedMetrics::default());
    let files_modules: Arc<dyn HouseholdModules> = household_modules.clone();
    register_world_files_content(
        &content,
        db,
        files_modules,
        &metrics,
        &sealer,
        file_blobs,
        production_files,
    );
    let jobs = Arc::new(RecordedJobs::default());
    let events = Arc::new(RecordedEvents::default());
    let search = Arc::new(RecordedSearch::default());
    let blobs = Arc::new(MemoryBlobs::default());
    let manifest = Manifest::new(stube_music::MODULE_ID, "0.0.0")
        .contract("^1")
        .capabilities(&[
            Capability::Db,
            Capability::Blobs,
            Capability::Authz,
            Capability::Events,
            Capability::Jobs,
            Capability::Search,
        ])
        .content_reads(&["files/file"]);
    let music = ModuleCtxBuilder::new(
        &manifest,
        serde_json::json!({}),
        ModuleMetrics::new(stube_music::MODULE_ID, metrics),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_music::MODULE_ID).unwrap(),
    ))
    .sealer(sealer.clone())
    .household_modules(household_modules)
    .cursors(Arc::new(SealedCursors::new(sealer)))
    .service::<dyn stube_sdk::authz::Authz>(
        Capability::Authz,
        Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(engine()),
            stube_music::MODULE_ID,
        )),
    )
    .service::<dyn Jobs>(
        Capability::Jobs,
        jobs_service.unwrap_or_else(|| jobs.clone()),
    )
    .service::<dyn Events>(Capability::Events, events.clone())
    .service::<dyn stube_sdk::Blobs>(Capability::Blobs, blobs.clone())
    .search(search.clone())
    .content(content.bind(stube_music::MODULE_ID))
    .build()
    .unwrap();
    World {
        music,
        jobs,
        events,
        search,
        blobs,
    }
}

fn register_world_files_content(
    content: &ContentService,
    db: &Db,
    household_modules: Arc<dyn HouseholdModules>,
    metrics: &Arc<SharedMetrics>,
    sealer: &Arc<dyn stube_sdk::sealer::Sealer>,
    blobs: Arc<dyn stube_sdk::Blobs>,
    production_files: bool,
) {
    if production_files {
        register_production_files_content(content, db, household_modules, metrics, sealer, blobs);
    } else {
        register_files_content(content, household_modules, metrics, sealer);
    }
}

fn register_files_content(
    content: &ContentService,
    household_modules: Arc<dyn HouseholdModules>,
    metrics: &Arc<SharedMetrics>,
    sealer: &Arc<dyn stube_sdk::sealer::Sealer>,
) {
    let files = Files::default();
    let manifest = files.manifest();
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new("files", Arc::clone(metrics)),
    )
    .sealer(Arc::clone(sealer))
    .household_modules(household_modules)
    .cursors(Arc::new(SealedCursors::new(Arc::clone(sealer))))
    .build()
    .unwrap();
    content.register(&ctx);
}

/// No music test sends a notice.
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

/// No music test reads a preview.
struct NoThumbnails;

impl stube_sdk::thumbnails::Thumbnails for NoThumbnails {
    fn request<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a stube_sdk::BlobHash,
        _: &'a str,
    ) -> BoxFuture<'a, Result<stube_sdk::thumbnails::Thumbnail, stube_sdk::BlobError>> {
        Box::pin(async { Ok(stube_sdk::thumbnails::Thumbnail::Unavailable) })
    }
}

fn register_production_files_content(
    content: &ContentService,
    db: &Db,
    household_modules: Arc<dyn HouseholdModules>,
    metrics: &Arc<SharedMetrics>,
    sealer: &Arc<dyn stube_sdk::sealer::Sealer>,
    blobs: Arc<dyn stube_sdk::Blobs>,
) {
    let files = stube_files::Files::default();
    let manifest = files.manifest();
    let ctx = ModuleCtxBuilder::new(
        &manifest,
        serde_json::Value::Null,
        ModuleMetrics::new("files", Arc::clone(metrics)),
    )
    .tx_source(Arc::new(
        ModuleTxSource::new(db.clone(), stube_files::MODULE_ID).unwrap(),
    ))
    .service::<dyn stube_sdk::authz::Authz>(
        Capability::Authz,
        Arc::new(stube_authz::ModuleAuthz::new(
            Arc::new(engine()),
            stube_files::MODULE_ID,
        )),
    )
    .service::<dyn Jobs>(Capability::Jobs, Arc::new(RecordedJobs::default()))
    .service::<dyn Events>(Capability::Events, Arc::new(RecordedEvents::default()))
    .service::<dyn stube_sdk::Blobs>(Capability::Blobs, blobs)
    .service::<dyn stube_sdk::thumbnails::Thumbnails>(
        Capability::Thumbnails,
        Arc::new(NoThumbnails),
    )
    .notify(Arc::new(NoNotify))
    .service::<()>(Capability::Mcp, Arc::new(()))
    .service::<dyn stube_sdk::search::Search>(
        Capability::Search,
        Arc::new(RecordedSearch::default()),
    )
    .service::<dyn stube_sdk::scratch::Scratch>(
        Capability::Scratch,
        Arc::new(stube_testkit::fakes::TempScratch::new()),
    )
    .sealer(Arc::clone(sealer))
    .household_modules(household_modules)
    .cursors(Arc::new(SealedCursors::new(Arc::clone(sealer))))
    .content(content.bind(manifest.id))
    .build()
    .unwrap();
    content.register(&ctx);
}

/// An Events fake that records client-visible publications.
#[derive(Debug, Default)]
pub struct RecordedEvents {
    requests: std::sync::Mutex<Vec<NewEvent>>,
}

impl RecordedEvents {
    /// All published events.
    #[must_use]
    pub fn published(&self) -> Vec<NewEvent> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl Events for RecordedEvents {
    fn publish<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        event: NewEvent,
    ) -> BoxFuture<'a, Result<EventId, EventError>> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(event);
        Box::pin(async { Ok(EventId::new()) })
    }

    fn lanes_passed<'a>(
        &'a self,
        _: &'a TxScope,
        _: EventId,
    ) -> BoxFuture<'a, Result<bool, EventError>> {
        Box::pin(async { Ok(true) })
    }
}

/// A Search fake that records submissions and removals.
#[derive(Debug, Default)]
pub struct RecordedSearch {
    documents: std::sync::Mutex<Vec<stube_sdk::search::IndexDocument>>,
    removals: std::sync::Mutex<Vec<(GlobalId, i64)>>,
}

impl RecordedSearch {
    /// Every submitted document, in submission order.
    #[must_use]
    pub fn documents(&self) -> Vec<stube_sdk::search::IndexDocument> {
        self.documents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The last submitted document for `id`.
    #[must_use]
    pub fn document(&self, id: &GlobalId) -> Option<stube_sdk::search::IndexDocument> {
        self.documents()
            .into_iter()
            .rfind(|document| &document.id == id)
    }

    /// Every removed object and its tombstone revision.
    #[must_use]
    pub fn removals(&self) -> Vec<(GlobalId, i64)> {
        self.removals
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

impl stube_sdk::search::Search for RecordedSearch {
    fn index<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        doc: stube_sdk::search::IndexDocument,
    ) -> BoxFuture<'a, Result<(), stube_sdk::search::SearchError>> {
        self.documents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(doc);
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        id: &'a GlobalId,
        revision: i64,
    ) -> BoxFuture<'a, Result<(), stube_sdk::search::SearchError>> {
        self.removals
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((id.clone(), revision));
        Box::pin(async { Ok(()) })
    }

    fn query<'a>(
        &'a self,
        _: &'a Principal,
        _: stube_sdk::search::SearchQuery,
    ) -> BoxFuture<'a, Result<stube_sdk::search::SearchPage, Problem>> {
        Box::pin(async {
            Ok(stube_sdk::search::SearchPage::new(
                Vec::new(),
                None,
                Vec::new(),
                true,
            ))
        })
    }
}

/// A Jobs fake that records requests made by a Music context.
#[derive(Debug, Default)]
pub struct RecordedJobs {
    requests: std::sync::Mutex<Vec<EnqueueRequest>>,
    fail_next_enqueue: std::sync::atomic::AtomicBool,
}

impl RecordedJobs {
    /// All recorded requests.
    #[must_use]
    pub fn enqueued(&self) -> Vec<EnqueueRequest> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Recorded requests for `kind`.
    #[must_use]
    pub fn of_kind(&self, kind: &str) -> Vec<EnqueueRequest> {
        self.enqueued()
            .into_iter()
            .filter(|request| request.kind == kind)
            .collect()
    }

    /// Makes the next enqueue fail before recording a request.
    pub fn fail_next_enqueue(&self) {
        self.fail_next_enqueue
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Jobs for RecordedJobs {
    fn enqueue<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        req: EnqueueRequest,
    ) -> BoxFuture<'a, Result<JobId, JobError>> {
        if self
            .fail_next_enqueue
            .swap(false, std::sync::atomic::Ordering::SeqCst)
        {
            return Box::pin(async { Err(JobError::Internal) });
        }
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(req);
        Box::pin(async { Ok(JobId::new()) })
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

#[derive(Debug)]
struct TestJob;

impl JobHandler for TestJob {
    fn run(&self, _: JobCtx, _: String) -> BoxFuture<'static, JobOutcome> {
        Box::pin(async { JobOutcome::Done })
    }
}

/// A real `ModuleJobs` service whose registered kinds are the Music jobs used by tests.
#[must_use]
pub fn production_music_jobs() -> Arc<dyn Jobs> {
    let mut registry = stube_jobs::KindRegistry::default();
    for kind in [
        stube_music::index::INDEX_JOB,
        stube_music::library::RESCAN_JOB,
        "music.mounted",
    ] {
        registry.register(
            stube_music::MODULE_ID,
            JobKind::new(kind, Arc::new(TestJob)).queue("media"),
        );
    }
    Arc::new(stube_jobs::ModuleJobs::new(
        stube_music::MODULE_ID,
        Arc::new(registry),
    ))
}

/// The bytes a read yields.
pub async fn body(read: ContentRead) -> Vec<u8> {
    read.body
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .flat_map(|chunk| chunk.unwrap())
        .collect()
}

/// A blob store in memory. An owner reads what it refers to, as in the server.
#[derive(Debug, Default)]
pub struct MemoryBlobs {
    content: std::sync::Mutex<std::collections::HashMap<stube_sdk::BlobHash, Bytes>>,
    references: std::sync::Mutex<std::collections::HashSet<(GlobalId, stube_sdk::BlobHash)>>,
    reads: std::sync::atomic::AtomicUsize,
}

impl MemoryBlobs {
    /// How often a content was read.
    pub fn reads(&self) -> usize {
        self.reads.load(std::sync::atomic::Ordering::SeqCst)
    }
}

fn unsupported() -> stube_sdk::BlobError {
    stube_sdk::BlobError::Backend("the test store takes no such write".into())
}

impl stube_sdk::Blobs for MemoryBlobs {
    fn put<'a>(
        &'a self,
        scope: &'a TxScope,
        body: stube_sdk::ByteStream,
        _: Option<stube_sdk::BlobHash>,
        media_type: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(stube_sdk::BlobMeta, stube_sdk::PutReceipt), stube_sdk::BlobError>>
    {
        Box::pin(async move {
            let bytes = body
                .map(|chunk| {
                    chunk.map_err(|error| stube_sdk::BlobError::Backend(error.to_string()))
                })
                .collect::<Vec<_>>()
                .await
                .into_iter()
                .collect::<Result<Vec<_>, _>>()?
                .concat();
            let hash = stube_sdk::BlobHash::from_bytes(*blake3::hash(&bytes).as_bytes());
            let size = u64::try_from(bytes.len()).unwrap();
            let media_type = media_type.map(str::to_owned);
            let meta = stube_sdk::BlobMeta::new(
                hash,
                size,
                [0; 32],
                media_type,
                OffsetDateTime::UNIX_EPOCH,
            );
            self.content.lock().unwrap().insert(hash, bytes.into());
            let module = stube_music::MODULE_ID;
            Ok((
                meta,
                stube_sdk::PutReceipt::mint(hash, scope.household(), module),
            ))
        })
    }

    fn reference_scoped<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a TxScope,
        hash: &'a stube_sdk::BlobHash,
        owner: &'a GlobalId,
        _: &'a stube_sdk::PutReceipt,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), stube_sdk::BlobError>> {
        self.references
            .lock()
            .unwrap()
            .insert((owner.clone(), *hash));
        Box::pin(async { Ok(()) })
    }

    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        owner: &'a GlobalId,
        hash: &'a stube_sdk::BlobHash,
        range: ByteRange,
    ) -> BoxFuture<'a, Result<stube_sdk::BlobRead, stube_sdk::BlobError>> {
        Box::pin(async move {
            let referred = self
                .references
                .lock()
                .unwrap()
                .contains(&(owner.clone(), *hash));
            let bytes = self.content.lock().unwrap().get(hash).cloned();
            let bytes = bytes
                .filter(|_| referred && range == ByteRange::Full)
                .ok_or(stube_sdk::BlobError::NotFound)?;
            self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let size = bytes.len() as u64;
            let meta =
                stube_sdk::BlobMeta::new(*hash, size, [0; 32], None, OffsetDateTime::UNIX_EPOCH);
            let body = Box::pin(futures_util::stream::iter([Ok(bytes)]));
            Ok(stube_sdk::BlobRead::new(meta, 0..size, body))
        })
    }

    fn reference<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        _: &'a Principal,
        _: &'a stube_sdk::BlobHash,
        _: &'a GlobalId,
        _: stube_sdk::Grant<'a>,
        _: Option<&'a str>,
    ) -> BoxFuture<'a, Result<(), stube_sdk::BlobError>> {
        Box::pin(async { Err(unsupported()) })
    }

    fn release<'a>(
        &'a self,
        _: &'a mut HouseholdTx,
        owner: &'a GlobalId,
        hash: Option<&'a stube_sdk::BlobHash>,
    ) -> BoxFuture<'a, Result<u64, stube_sdk::BlobError>> {
        self.references
            .lock()
            .unwrap()
            .retain(|(of, kept)| of != owner || hash.is_some_and(|hash| hash != kept));
        Box::pin(async { Ok(0) })
    }
}
