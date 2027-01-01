//! `POST /api/v1/objects/resolve` semantics (core-foundation task 19.2, design D15),
//! exercised through the service the route calls.

#![expect(clippy::unwrap_used, reason = "tests fail by panicking")]

use std::sync::{Arc, Mutex};

use stube_db::households::Households;
use stube_db::migrate::{MigrationSource, migrate};
use stube_db::sealer::{KeyRing, PgSealer};
use stube_db::testing::TestDb;
use stube_sdk::TxSource;
use stube_sdk::authz::{AuthzTypeDef, ObjectRef, SubjectType, TupleKey, TupleWrite};
use stube_sdk::contributions::{self, Validators};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics, SharedMetrics};
use stube_sdk::sealer::Sealer;
use stube_sdk::time::OffsetDateTime;
use stube_sdk::{
    AccountId, BoxFuture, Capability, Contributions, GlobalId, HouseholdId, Jti, Manifest, Module,
    ModuleCtx, ModuleError, ModulesConfig, ObjectResolver, ObjectSummary, Principal, PrincipalKind,
    Problem, Registry, Role, Scopes, TxScope,
};
use uuid::Uuid;

use stube::objects::{Api, ApiHandle, ResolveRequest, resolve};

/// The title a resolver returns, by UUID; the tests fill it.
static TITLES: Mutex<Vec<(Uuid, &'static str)>> = Mutex::new(Vec::new());

fn has_title(id: Uuid) -> bool {
    TITLES.lock().unwrap().iter().any(|(uuid, _)| *uuid == id)
}

fn summary(object_type: &'static str, id: &GlobalId) -> ObjectSummary {
    ObjectSummary::new(
        id.clone(),
        object_type,
        title_of(id.uuid()),
        "file-text",
        OffsetDateTime::UNIX_EPOCH,
        format!("/{object_type}/{}", id.uuid()),
    )
}

fn title_of(id: Uuid) -> String {
    TITLES
        .lock()
        .unwrap()
        .iter()
        .find(|(uuid, _)| *uuid == id)
        .map_or_else(|| "Untitled".to_owned(), |(_, title)| (*title).to_owned())
}

/// A resolver that answers every id with its recorded title.
struct Resolver(&'static str);

impl ObjectResolver for Resolver {
    fn object_type(&self) -> &'static str {
        self.0
    }

    fn resolve<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            Ok(ids
                .iter()
                .filter(|id| has_title(id.uuid()))
                .map(|id| summary(self.0, id))
                .collect())
        })
    }
}

/// Files declares `jobs` and `events`; resolution never enqueues or publishes.
struct NoJobs;

impl stube_sdk::jobs::Jobs for NoJobs {
    fn enqueue<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::jobs::EnqueueRequest,
    ) -> BoxFuture<'a, Result<stube_sdk::jobs::JobId, stube_sdk::jobs::JobError>> {
        Box::pin(async { Ok(stube_sdk::jobs::JobId::new()) })
    }

    fn cancel<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::jobs::JobId,
    ) -> BoxFuture<'a, Result<(), stube_sdk::jobs::JobError>> {
        Box::pin(async { Ok(()) })
    }

    fn upsert_schedule<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::jobs::ScheduleRequest,
    ) -> BoxFuture<'a, Result<stube_sdk::jobs::ScheduleId, stube_sdk::jobs::JobError>> {
        Box::pin(async { Ok(stube_sdk::jobs::ScheduleId::new()) })
    }

    fn delete_schedule<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: &'a str,
    ) -> BoxFuture<'a, Result<(), stube_sdk::jobs::JobError>> {
        Box::pin(async { Ok(()) })
    }
}

/// Nothing here sends a notice.
struct NoNotify;

impl stube_sdk::notify::Notify for NoNotify {
    fn send<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::notify::NewNotification,
    ) -> BoxFuture<'a, Result<stube_sdk::notify::SendOutcome, stube_sdk::notify::NotifyError>> {
        Box::pin(async { Ok(stube_sdk::notify::SendOutcome::Suppressed) })
    }

    fn mark_subject_read<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::notify::SubjectRead,
    ) -> BoxFuture<'a, Result<u64, stube_sdk::notify::NotifyError>> {
        Box::pin(async { Ok(0) })
    }
}

/// No test here reads a preview.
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

/// A Search service that indexes and finds nothing.
#[derive(Debug)]
struct NoSearch;

impl stube_sdk::search::Search for NoSearch {
    fn index<'a>(
        &'a self,
        _: &'a mut stube_sdk::scope::HouseholdTx,
        _: stube_sdk::search::IndexDocument,
    ) -> BoxFuture<'a, Result<(), stube_sdk::search::SearchError>> {
        Box::pin(async { Ok(()) })
    }

    fn remove<'a>(
        &'a self,
        _: &'a mut stube_sdk::scope::HouseholdTx,
        _: &'a GlobalId,
        _: i64,
    ) -> BoxFuture<'a, Result<(), stube_sdk::search::SearchError>> {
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

/// See [`NoJobs`].
struct NoEvents;

impl stube_sdk::events::Events for NoEvents {
    fn publish<'a>(
        &'a self,
        _: &'a mut stube_sdk::HouseholdTx,
        _: stube_sdk::events::NewEvent,
    ) -> BoxFuture<'a, Result<stube_sdk::events::EventId, stube_sdk::events::EventError>> {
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

/// Files declares `blobs`, so its context needs a content service; resolution never
/// reads content.
struct NoContent;

impl stube_sdk::content::Content for NoContent {
    fn read<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: stube_sdk::ByteRange,
    ) -> BoxFuture<'a, Result<stube_sdk::content::ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::NotFound)) })
    }

    fn read_for<'a>(
        &'a self,
        _: &'a TxScope,
        _: &'a GlobalId,
        _: &'a GlobalId,
        _: stube_sdk::ByteRange,
    ) -> BoxFuture<'a, Result<stube_sdk::content::ContentRead, Problem>> {
        Box::pin(async { Err(Problem::core(stube_sdk::CoreProblem::NotFound)) })
    }
}

/// The core's authorization built-ins.
struct Core;

impl Module for Core {
    fn manifest(&self) -> Manifest {
        Manifest::new(stube_sdk::CORE_ID, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Authz])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        stube_authz::builtins::contribute(contributions)
    }
}

/// A resolver that answers `not-found` for the whole batch when one id is missing; the
/// core must retry the ids one at a time.
struct Sticky;

impl ObjectResolver for Sticky {
    fn object_type(&self) -> &'static str {
        "sticky/thing"
    }

    fn resolve<'a>(
        &'a self,
        _: &'a ModuleCtx,
        _: &'a TxScope,
        ids: &'a [GlobalId],
    ) -> BoxFuture<'a, Result<Vec<ObjectSummary>, Problem>> {
        Box::pin(async move {
            if ids.iter().all(|id| has_title(id.uuid())) {
                Ok(ids
                    .iter()
                    .map(|id| summary(self.object_type(), id))
                    .collect())
            } else {
                Err(Problem::core(stube_sdk::CoreProblem::NotFound))
            }
        })
    }
}

/// One test module with a resolver and an authorization type.
struct TestModule {
    module: &'static str,
    object_type: &'static str,
}

impl Module for TestModule {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.module, "0.1.0")
            .contract("^1")
            .capabilities(&[Capability::Authz])
    }

    fn contribute(&self, contributions: &mut Contributions) -> Result<(), ModuleError> {
        let (_, local) = self.object_type.split_once('/').unwrap();
        contributions.add(
            AuthzTypeDef::new(local)
                .relation("viewer", [SubjectType::ACCOUNT])
                .permission("view", ["viewer"])
                .visibility("view"),
        );
        if self.object_type == "sticky/thing" {
            contributions.add::<Box<dyn ObjectResolver>>(Box::new(Sticky));
        } else {
            contributions.add::<Box<dyn ObjectResolver>>(Box::new(Resolver(self.object_type)));
        }
        Ok(())
    }
}

/// The core and the four test modules.
fn registry() -> Registry {
    let mut registry = Registry::default();
    registry.provide(Capability::Authz);
    registry.provide(Capability::Db);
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
    for (module, object_type) in [
        ("recipes", "recipes/recipe"),
        ("contacts", "contacts/contact"),
        ("music", "music/track"),
        ("sticky", "sticky/thing"),
    ] {
        registry
            .register(Box::new(TestModule {
                module,
                object_type,
            }))
            .unwrap();
    }
    registry
}

struct Fixture {
    db: TestDb,
    api: ApiHandle,
    household: HouseholdId,
    authz: Arc<dyn stube_sdk::authz::Authz>,
    alice: Principal,
    recipes: &'static str,
    contacts: &'static str,
}

/// Recipes and contacts enabled, music compiled in but off by default.
async fn fixture() -> Fixture {
    let test_db = TestDb::new().await.unwrap();
    let db = test_db.db().clone();
    migrate(
        &db,
        &[
            stube_db::core_migrations(),
            stube_identity::migrations(),
            stube_authz::migrations(),
            MigrationSource::module(stube_files::MODULE_ID, stube_files::MIGRATIONS),
        ],
    )
    .await
    .unwrap();
    let household = Households::new(db.clone()).create("A").await.unwrap().id;
    let alice = member(&db, household, "member").await;

    let registry = registry();
    let order = registry.resolve(&ModulesConfig::default()).unwrap();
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
    let collected = contributions::collect(&order, &validators).unwrap();
    let schema = Arc::new(
        stube_authz::schema::compile(collected.contributions.get::<AuthzTypeDef>()).unwrap(),
    );
    let engine = Arc::new(stube_authz::engine::Engine::new(schema));
    let authz: Arc<dyn stube_sdk::authz::Authz> = engine;
    let modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> =
        Arc::new(stube_db::household_modules::HouseholdModulesStore::new(
            db.clone(),
            [
                ("recipes", true),
                ("contacts", true),
                ("music", false),
                ("sticky", true),
                ("files", true),
            ]
            .map(|(id, default_enabled)| {
                stube_db::household_modules::ModuleAvailability {
                    id: id.to_owned(),
                    default_enabled,
                    instance_enabled: true,
                }
            }),
        ));
    let contributions = Arc::new(collected.contributions);
    let api = Api::new(
        Arc::clone(&contributions),
        Arc::clone(&modules),
        Arc::clone(&authz),
        db.clone(),
    );
    let (keys, _) = KeyRing::generate(1).unwrap();
    let sealer: Arc<dyn Sealer> = Arc::new(PgSealer::new(keys));
    let staging = tempfile::tempdir().unwrap();
    let blobs = stube_blobs::store::BlobStore::new(
        db.clone(),
        stube_blobs::Backend::in_memory(staging.path().to_owned()),
        (&stube_blobs::BlobsConfig::default()).into(),
    );
    let cursors: Arc<dyn stube_sdk::Cursors> =
        Arc::new(stube_gateway::SealedCursors::new(Arc::clone(&sealer)));
    register_contexts(
        &order, &api, &db, &modules, &authz, &sealer, &cursors, &blobs,
    );
    let handle = ApiHandle::default();
    handle.set(api);
    Fixture {
        db: test_db,
        api: handle,
        household,
        authz,
        alice,
        recipes: "recipes/recipe",
        contacts: "contacts/contact",
    }
}

/// Builds every module's context and registers it with the resolve service.
#[expect(
    clippy::too_many_arguments,
    reason = "the fixture wires every core service into each module context"
)]
fn register_contexts(
    order: &stube_sdk::StartupOrder<'_>,
    api: &Api,
    db: &stube_db::Db,
    modules: &Arc<dyn stube_sdk::household_modules::HouseholdModules>,
    authz: &Arc<dyn stube_sdk::authz::Authz>,
    sealer: &Arc<dyn Sealer>,
    cursors: &Arc<dyn stube_sdk::Cursors>,
    blobs: &stube_blobs::store::BlobStore,
) {
    for (manifest, _) in order.iter() {
        let builder = ModuleCtxBuilder::new(
            manifest,
            serde_json::Value::Null,
            ModuleMetrics::new(manifest.id, Arc::new(SharedMetrics::default())),
        )
        .sealer(Arc::clone(sealer))
        .household_modules(Arc::clone(modules))
        .cursors(Arc::clone(cursors))
        .content(Arc::new(NoContent))
        .service::<dyn stube_sdk::authz::Authz>(Capability::Authz, Arc::clone(authz))
        .service::<dyn stube_sdk::Blobs>(
            Capability::Blobs,
            Arc::new(blobs.clone().for_module(manifest.id, Arc::clone(authz))),
        )
        .service::<dyn stube_sdk::Jobs>(
            Capability::Jobs,
            Arc::new(stube_jobs::ModuleJobs::new(
                manifest.id,
                Arc::new(stube_jobs::KindRegistry::default()),
            )),
        )
        .service::<dyn stube_sdk::jobs::Jobs>(Capability::Jobs, Arc::new(NoJobs))
        .service::<dyn stube_sdk::events::Events>(Capability::Events, Arc::new(NoEvents))
        .service::<dyn stube_sdk::thumbnails::Thumbnails>(
            Capability::Thumbnails,
            Arc::new(NoThumbnails),
        )
        .notify(Arc::new(NoNotify))
        .service::<()>(Capability::Mcp, Arc::new(()))
        .service::<dyn stube_sdk::search::Search>(Capability::Search, Arc::new(NoSearch))
        .service::<dyn stube_sdk::scratch::Scratch>(
            Capability::Scratch,
            Arc::new(stube_testkit::fakes::TempScratch::new()),
        );
        let builder = if manifest
            .capabilities
            .iter()
            .any(|capability| capability.name() == Capability::Db.name())
        {
            builder.tx_source(Arc::new(
                stube_db::ModuleTxSource::new(db.clone(), manifest.id).unwrap(),
            ))
        } else {
            builder
        };
        api.register(&builder.build().unwrap());
    }
}

/// An account and membership with `role` in `household`.
async fn member(db: &stube_db::Db, household: HouseholdId, role: &str) -> Principal {
    let account = AccountId::new();
    let mut tx = db.instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.accounts (id, kind, username, display_name, created_at) \
         VALUES ($1, 'person', $2, 'Test', now())",
    )
    .bind(account.uuid())
    .bind(format!("u{}", account.uuid().simple()))
    .execute(tx.conn())
    .await
    .unwrap();
    stube_sdk::db::sqlx::query(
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
    Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
        .with_account_id(account)
        .with_household_id(household)
        .with_membership_role(Role::Member)
}

/// A global ID of `type_name` (`<module>/<type>`) and `id`.
fn gid(type_name: &str, id: Uuid) -> GlobalId {
    let (module, ty) = type_name.split_once('/').unwrap();
    GlobalId::from_parts(module, ty, id).unwrap()
}

/// Grants `alice` `view` on `object` through the test module's `viewer` relation.
async fn share(fixture: &Fixture, object: GlobalId) {
    let account = fixture.alice.account_id().unwrap();
    let scope = TxScope::for_job(fixture.household, "test");
    let mut tx = stube_db::ModuleTxSource::new(fixture.db.db().clone(), "core")
        .unwrap()
        .begin(&scope)
        .await
        .unwrap();
    let recipes = AuthzTypeDef::new("recipe")
        .relation("viewer", [SubjectType::ACCOUNT])
        .permission("view", ["viewer"])
        .visibility("view");
    let contacts = AuthzTypeDef::new("contact")
        .relation("viewer", [SubjectType::ACCOUNT])
        .permission("view", ["viewer"])
        .visibility("view");
    let sticky = AuthzTypeDef::new("thing")
        .relation("viewer", [SubjectType::ACCOUNT])
        .permission("view", ["viewer"])
        .visibility("view");
    let music = AuthzTypeDef::new("track")
        .relation("viewer", [SubjectType::ACCOUNT])
        .permission("view", ["viewer"])
        .visibility("view");
    let defs = [
        ("recipes", &recipes),
        ("contacts", &contacts),
        ("sticky", &sticky),
        ("music", &music),
    ];
    let schema = Arc::new(
        stube_authz::schema::compile(
            defs.into_iter().chain(
                stube_authz::builtins::builtins()
                    .iter()
                    .map(|def| (stube_sdk::CORE_ID, def)),
            ),
        )
        .unwrap(),
    );
    let engine = stube_authz::engine::Engine::new(schema);
    engine
        .write(
            &mut tx,
            &fixture.alice,
            &[TupleWrite::permanent(TupleKey::new(
                ObjectRef::from(&object),
                "viewer",
                stube_sdk::authz::SubjectRef::new("core/account", account.uuid()),
            ))],
            &[],
        )
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn request(ids: &[GlobalId]) -> ResolveRequest {
    ResolveRequest {
        ids: ids.iter().map(ToString::to_string).collect(),
    }
}

#[tokio::test]
async fn mixed_modules_in_request_order() {
    let fixture = fixture().await;
    let (recipe, contact) = (Uuid::now_v7(), Uuid::now_v7());
    TITLES
        .lock()
        .unwrap()
        .extend([(recipe, "A recipe"), (contact, "Ada Lovelace")]);
    let (recipe, contact) = (gid(fixture.recipes, recipe), gid(fixture.contacts, contact));
    share(&fixture, recipe.clone()).await;
    share(&fixture, contact.clone()).await;
    let result = resolve(
        &fixture.api,
        &fixture.alice,
        &request(&[contact.clone(), recipe.clone()]),
    )
    .await
    .unwrap();

    assert!(result.not_found.is_empty(), "nothing is missing");
    assert_eq!(result.items.len(), 2);
    assert_eq!(result.items[0].id, contact.to_string());
    assert_eq!(result.items[0].type_name, fixture.contacts);
    assert_eq!(result.items[1].id, recipe.to_string());
    assert_eq!(result.items[1].type_name, fixture.recipes);
}

#[tokio::test]
async fn invisible_and_missing_are_indistinguishable() {
    let fixture = fixture().await;
    let hidden = gid(fixture.recipes, Uuid::now_v7());
    let missing = gid(fixture.recipes, Uuid::now_v7());
    // The missing id is viewable but its row is gone; the hidden id is not shared.
    share(&fixture, missing.clone()).await;

    let result = resolve(
        &fixture.api,
        &fixture.alice,
        &request(&[hidden.clone(), missing.clone()]),
    )
    .await
    .unwrap();

    assert!(result.items.is_empty());
    assert_eq!(
        result.not_found,
        [hidden.to_string(), missing.to_string()],
        "an invisible and a missing id look the same"
    );
}

#[tokio::test]
async fn disabled_module_ids_are_not_found() {
    let fixture = fixture().await;
    let track = gid("music/track", Uuid::now_v7());
    // Visible and resolvable, so only the enablement filter can hide it.
    TITLES.lock().unwrap().push((track.uuid(), "A track"));
    share(&fixture, track.clone()).await;

    let result = resolve(
        &fixture.api,
        &fixture.alice,
        &request(std::slice::from_ref(&track)),
    )
    .await
    .unwrap();

    assert!(result.items.is_empty());
    assert_eq!(result.not_found, [track.to_string()]);
}

#[tokio::test]
async fn too_many_or_malformed_ids_point_at_field() {
    let fixture = fixture().await;
    let too_many: Vec<String> = (0..=100)
        .map(|_| gid(fixture.recipes, Uuid::now_v7()).to_string())
        .collect();
    let error = resolve(
        &fixture.api,
        &fixture.alice,
        &ResolveRequest { ids: too_many },
    )
    .await
    .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:validation");
    let value = serde_json::to_value(&error).unwrap();
    assert_eq!(value["errors"][0]["pointer"], "/ids");

    let mut ids = vec![gid(fixture.recipes, Uuid::now_v7()).to_string(); 4];
    ids[3] = "stube:recipes:recipe:xyz".to_owned();
    let error = resolve(&fixture.api, &fixture.alice, &ResolveRequest { ids })
        .await
        .unwrap_err();
    assert_eq!(error.type_uri(), "urn:stube:problem:validation");
    let value = serde_json::to_value(&error).unwrap();
    assert_eq!(value["errors"][0]["pointer"], "/ids/3");
}

#[tokio::test]
async fn a_resolver_not_found_is_retried_per_id() {
    let fixture = fixture().await;
    let (known, missing) = (Uuid::now_v7(), Uuid::now_v7());
    TITLES.lock().unwrap().push((known, "Sticky note"));
    let (known, missing) = (gid("sticky/thing", known), gid("sticky/thing", missing));
    share(&fixture, known.clone()).await;
    share(&fixture, missing.clone()).await;

    let result = resolve(
        &fixture.api,
        &fixture.alice,
        &request(&[known.clone(), missing.clone()]),
    )
    .await
    .unwrap();

    assert_eq!(result.items.len(), 1, "{:?}", result.not_found);
    assert_eq!(result.items[0].id, known.to_string());
    assert_eq!(result.not_found, [missing.to_string()]);
}

#[tokio::test]
async fn resolve_invisible_file_is_not_found() {
    let fixture = fixture().await;
    // A file in the member's own home that no tuple grants: the core filters it before
    // the Files resolver runs.
    let file = {
        let scope = TxScope::for_job(fixture.household, "test");
        let mut tx = stube_db::ModuleTxSource::new(fixture.db.db().clone(), "files")
            .unwrap()
            .begin(&scope)
            .await
            .unwrap();
        let (space, root, file) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        stube_sdk::db::sqlx::query(
            "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, \
             root_id) VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
        )
        .bind(space)
        .bind(Uuid::now_v7())
        .bind(root)
        .execute(tx.conn())
        .await
        .unwrap();
        for (id, kind, parent, name) in [
            (root, "folder", None, "root"),
            (file, "file", Some(root), "private.txt"),
        ] {
            stube_sdk::db::sqlx::query(
                "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, \
                 name, name_key, origin, blob_hash, size) \
                 VALUES (core.current_household(), $1, $2, $3, $4, $5, $5, 'managed', $6, 1)",
            )
            .bind(id)
            .bind(kind)
            .bind(space)
            .bind(parent)
            .bind(name)
            .bind((kind == "file").then_some([0_u8; 32].to_vec()))
            .execute(tx.conn())
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
        file
    };
    let id = GlobalId::from_parts("files", "file", file).unwrap();

    let result = resolve(
        &fixture.api,
        &fixture.alice,
        &request(std::slice::from_ref(&id)),
    )
    .await
    .unwrap();

    assert!(result.items.is_empty());
    assert_eq!(result.not_found, [id.to_string()]);
}

/// Somebody else's whole space with `Plans/K: 1 › 2/rent.pdf` in it.
struct Space {
    root: GlobalId,
    plans: GlobalId,
    rent: GlobalId,
}

/// The space of `owner`, which `readers` may look at as a whole.
async fn space_of(
    fixture: &Fixture,
    owner: Uuid,
    readers: &[stube_sdk::authz::SubjectRef],
) -> Space {
    let scope = TxScope::for_job(fixture.household, "test");
    let source = stube_db::ModuleTxSource::new(fixture.db.db().clone(), "files").unwrap();
    let mut tx = source.begin(&scope).await.unwrap();
    let [space, root, plans, below, rent] = std::array::from_fn(|_| Uuid::now_v7());
    stube_sdk::db::sqlx::query(
        "INSERT INTO m_files.spaces (household_id, id, kind, account_id, name, name_key, \
         root_id) VALUES (core.current_household(), $1, 'home', $2, '', '', $3)",
    )
    .bind(space)
    .bind(owner)
    .bind(root)
    .execute(tx.conn())
    .await
    .unwrap();
    let object = |kind: &str, id: Uuid| ObjectRef::new(format!("files/{kind}"), id);
    let mut tuples = Vec::new();
    for (id, kind, parent, name) in [
        (root, "folder", None, "Home"),
        (plans, "folder", Some(root), "Plans"),
        (below, "folder", Some(plans), "K: 1 › 2"),
        (rent, "file", Some(below), "rent.pdf"),
    ] {
        stube_sdk::db::sqlx::query(
            "INSERT INTO m_files.nodes (household_id, id, kind, space_id, parent_id, \
             name, name_key, origin, blob_hash, size) \
             VALUES (core.current_household(), $1, $2, $3, $4, $5, $5, 'managed', $6, 1)",
        )
        .bind(id)
        .bind(kind)
        .bind(space)
        .bind(parent)
        .bind(name)
        .bind((kind == "file").then_some([0_u8; 32].to_vec()))
        .execute(tx.conn())
        .await
        .unwrap();
        if let Some(parent) = parent {
            let above = stube_sdk::authz::SubjectRef::new("files/folder", parent);
            tuples.push(TupleWrite::permanent(TupleKey::new(
                object(kind, id),
                "parent",
                above,
            )));
        }
    }
    for reader in readers {
        tuples.push(TupleWrite::permanent(TupleKey::new(
            object("folder", root),
            "viewer",
            reader.clone(),
        )));
    }
    fixture
        .authz
        .write(&mut tx, &fixture.alice, &tuples, &[])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Space {
        root: gid("files/folder", root),
        plans: gid("files/folder", plans),
        rent: gid("files/file", rent),
    }
}

async fn rename(fixture: &Fixture, account: &Principal, name: &str) {
    let mut tx = fixture.db.db().instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query("UPDATE core.accounts SET display_name = $2 WHERE id = $1")
        .bind(account.account_id().unwrap().uuid())
        .bind(name)
        .execute(tx.conn())
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

fn reader(principal: &Principal) -> stube_sdk::authz::SubjectRef {
    let account = principal.account_id().unwrap();
    stube_sdk::authz::SubjectRef::new("core/account", account.uuid())
}

/// What `who` reads for `ids`, as the client gets it.
async fn read(fixture: &Fixture, who: &Principal, ids: &[GlobalId]) -> Vec<serde_json::Value> {
    let found = resolve(&fixture.api, who, &request(ids)).await.unwrap();
    found
        .items
        .iter()
        .map(|item| serde_json::to_value(item).unwrap())
        .collect()
}

#[tokio::test]
async fn somebody_elses_space_carries_the_name_of_its_owner() {
    let fixture = fixture().await;
    let robin = member(fixture.db.db(), fixture.household, "member").await;
    let guest = member(fixture.db.db(), fixture.household, "guest").await;
    // A name is never taken apart, whatever it holds.
    rename(&fixture, &robin, "Robin › K/S").await;
    let owner = robin.account_id().unwrap().uuid();
    let space = space_of(
        &fixture,
        owner,
        &[reader(&fixture.alice), reader(&guest), reader(&robin)],
    )
    .await;
    let ids = [space.root, space.plans, space.rent];

    for who in [&fixture.alice, &guest] {
        let seen = read(&fixture, who, &ids).await;
        assert_eq!(seen[0]["title"], "Robin › K/S's files");
        assert_eq!(seen[0].get("subtitle"), None);
        assert_eq!(
            seen[0]["shared_space"],
            serde_json::json!({"owner_name": "Robin › K/S", "folders": [], "itself": true})
        );
        assert_eq!(seen[1]["title"], "Plans");
        assert_eq!(seen[1]["subtitle"], "Robin › K/S's files");
        assert_eq!(seen[2]["subtitle"], "Robin › K/S › Plans › K: 1 › 2");
        assert_eq!(
            seen[2]["shared_space"],
            serde_json::json!({"owner_name": "Robin › K/S", "folders": ["Plans", "K: 1 › 2"]})
        );
        assert!(
            !serde_json::to_string(&seen)
                .unwrap()
                .contains(&owner.to_string())
        );
    }
    for own in read(&fixture, &robin, &ids).await {
        assert_eq!(own.get("shared_space"), None);
        assert_eq!(own["in_own_space"], true);
    }
}

#[tokio::test]
async fn an_owner_who_is_no_member_stays_unnamed() {
    let fixture = fixture().await;
    let other = Households::new(fixture.db.db().clone())
        .create("B")
        .await
        .unwrap()
        .id;
    let elsewhere = member(fixture.db.db(), other, "member").await;
    rename(&fixture, &elsewhere, "Robin").await;
    // An account of another household, and one that is gone.
    for owner in [elsewhere.account_id().unwrap().uuid(), Uuid::now_v7()] {
        let space = space_of(&fixture, owner, &[reader(&fixture.alice)]).await;
        let seen = read(&fixture, &fixture.alice, &[space.root.clone(), space.rent]).await;
        assert_eq!(seen[0]["title"], "Shared files");
        assert_eq!(
            seen[0]["shared_space"],
            serde_json::json!({"folders": [], "itself": true})
        );
        assert_eq!(seen[1]["subtitle"], "Shared files › Plans › K: 1 › 2");
        assert!(
            !serde_json::to_string(&seen)
                .unwrap()
                .contains(&owner.to_string())
        );

        assert_eq!(
            read(&fixture, &elsewhere, &[space.root]).await,
            [] as [serde_json::Value; 0]
        );
    }
}

#[tokio::test]
async fn a_links_guest_never_reads_the_owners_name() {
    let fixture = fixture().await;
    let robin = member(fixture.db.db(), fixture.household, "member").await;
    rename(&fixture, &robin, "Robin").await;
    let link = gid("core/link", Uuid::now_v7());
    let visitor = Principal::mint_link(
        link.clone(),
        fixture.household,
        Jti::new("link"),
        Scopes::default(),
    );
    let owner = robin.account_id().unwrap().uuid();
    let space = space_of(&fixture, owner, &[(&link).into()]).await;
    let mut tx = fixture.db.db().instance_tx().await.unwrap();
    stube_sdk::db::sqlx::query(
        "INSERT INTO core.share_links (id, household_id, object_type, object_id, relation, \
         token_hash, expires_at, created_by) \
         VALUES ($1, $2, 'files/folder', $3, 'viewer', $4, now() + interval '1 day', $5)",
    )
    .bind(link.uuid())
    .bind(fixture.household)
    .bind(space.root.uuid())
    .bind([7_u8; 32].to_vec())
    .bind(owner)
    .execute(tx.conn())
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let seen = read(&fixture, &visitor, &[space.root, space.rent]).await;
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[0]["title"], "Shared files");
    assert_eq!(seen[1]["subtitle"], "Shared files › Plans › K: 1 › 2");
    let seen = serde_json::to_string(&seen).unwrap();
    assert!(
        !seen.contains("Robin") && !seen.contains(&owner.to_string()),
        "{seen}"
    );
}
