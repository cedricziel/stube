//! The context each module starts with: the core services every module gets, and
//! those its manifest's capabilities unlock (`db`, `authz`, `blobs`, `events`).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;
use stube_authz::engine::Engine;
use stube_blobs::ContentService;
use stube_db::ModuleTxSource;
use stube_db::household_modules::HouseholdModulesStore;
use stube_db::instance_settings::InstanceSettingsStore;
use stube_db::settings::SettingsStore;
use stube_gateway::{AuthzEpoch, PgChanges, SealedCursors};
use stube_jobs::events::{EventTypes, ModuleEvents};
use stube_jobs::{KindRegistry, ModuleJobs};
use stube_sdk::Activity;
use stube_sdk::Thumbnails;
use stube_sdk::authz::Authz;
use stube_sdk::blobs::Blobs;
use stube_sdk::contributions::{AllContributions, ContributionError};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::events::Events;
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::http_outbound::HttpOutbound;
use stube_sdk::jobs::Jobs;
use stube_sdk::scratch::Scratch;
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    Capability, Changes, CompiledInstanceSettings, CompiledSettings, Cursors, Manifest, ModuleCtx,
    ModulesConfig, Registry, SharedMetrics, TxSource,
};

use crate::startup::StartupError;

/// The core services every module context gets.
pub(crate) struct SharedServices {
    pub(crate) db: stube_db::Db,
    pub(crate) sealer: Arc<dyn Sealer>,
    pub(crate) household_modules: Arc<dyn HouseholdModules>,
    /// The same store, concrete: the module routes record choices through it.
    pub(crate) household_modules_store: Arc<HouseholdModulesStore>,
    /// Stored module settings behind the settings routes and `ctx.settings`.
    pub(crate) settings: Arc<SettingsStore>,
    /// Stored instance settings behind `ctx.instance_settings`.
    pub(crate) instance_settings: Arc<InstanceSettingsStore>,
    /// The server's own folders behind `ctx.overlaps_server_folders`.
    pub(crate) server_folders: Arc<dyn stube_sdk::ServerFolders>,
    /// The compiled-in, instance-enabled modules, as the household list shows them.
    pub(crate) modules: Vec<crate::household_modules::ModuleEntry>,
    pub(crate) metrics: Arc<SharedMetrics>,
    /// The authorization engine, for modules declaring `authz`.
    pub(crate) authz: Arc<dyn Authz>,
    /// The same engine, for the handle bound to each module (files design D24).
    pub(crate) authz_engine: Arc<Engine>,
    /// The sealed pagination cursors, for every module and the authorization engine.
    pub(crate) cursors: Arc<dyn Cursors>,
    /// The blob store; each module declaring `blobs` gets a handle bound to its id.
    pub(crate) blobs: stube_blobs::store::BlobStore,
    /// The change log behind `/changes`, for modules declaring `db`.
    pub(crate) changes: Arc<dyn Changes>,
    /// Every declared event type, for the `events` service of modules declaring `events`.
    pub(crate) event_types: Arc<EventTypes>,
    /// The object content service, for modules declaring `blobs`.
    pub(crate) content: ContentService,
    /// The dates service, for modules declaring `dates`.
    pub(crate) dates: crate::dates::DatesService,
    /// The object resolver service behind `POST /objects/resolve`.
    pub(crate) objects: crate::objects::Api,
    /// The search index service behind `ctx.search()` and the drain job.
    pub(crate) search: Arc<stube_search::SearchService>,
    /// The inbox behind `ctx.notify()`.
    pub(crate) notify: Arc<stube_notify::NotifyService>,
    /// The shared guarded outbound HTTP client.
    pub(crate) egress: Arc<dyn HttpOutbound>,
    /// Every job kind, for modules declaring `jobs` and the export jobs.
    pub(crate) kind_registry: Arc<KindRegistry>,
    /// The export service behind `/exports` and its jobs, once the core built it.
    pub(crate) exports: Option<crate::exports::Api>,
    /// Every module's context for its exporter, filled as modules start.
    pub(crate) export_contexts: crate::exports::Contexts,
    /// The per-module scratch directories, for modules declaring `scratch`.
    pub(crate) scratch: Arc<crate::scratch::ScratchRoot>,
    /// Every module's contributions, for the comparison service.
    pub(crate) contributions: Arc<AllContributions>,
    /// Comparison-capable Records stores of started modules, by module id.
    pub(crate) comparison_stores: crate::comparisons::ComparisonStores,
}

/// The schemas every module contributed, compiled once at startup.
pub(crate) struct CompiledSchemas {
    /// Household and account settings, by module id.
    pub(crate) settings: BTreeMap<String, CompiledSettings>,
    /// Instance settings, by module id.
    pub(crate) instance: BTreeMap<String, CompiledInstanceSettings>,
}

/// What the host derives from every module's contributions and hands to [`shared_services`].
pub(crate) struct Engines {
    /// The authorization engine over the `authz-type` declarations.
    pub(crate) authz: Engine,
    /// Every declared event type, for the `events` service of modules declaring `events`.
    pub(crate) event_types: EventTypes,
    /// Every module's contributions, which the content service reads its sources and
    /// subscribers from.
    pub(crate) contributions: Arc<AllContributions>,
}

/// Builds the services for the modules in `registry` from what core startup built: the
/// household-module store needs every compiled-in module and whether the instance enables
/// it, and the content service needs the `contributions`.
#[expect(
    clippy::too_many_lines,
    reason = "building every core service in one sequence keeps their order visible"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "the server's start-up sequence hands over its validated sections one by one"
)]
pub(crate) fn shared_services(
    started: crate::startup::Started,
    registry: &Registry,
    modules_config: &ModulesConfig,
    metrics: &crate::metrics::Metrics,
    engines: Engines,
    kind_registry: Arc<KindRegistry>,
    scratch: Arc<crate::scratch::ScratchRoot>,
    schemas: CompiledSchemas,
    search_config: &stube_search::SearchConfig,
    server_folders: crate::server_folders::ServerFolders,
    egress: Arc<dyn HttpOutbound>,
) -> SharedServices {
    let crate::startup::Started { db, sealer, blobs } = started;
    let Engines {
        authz,
        event_types,
        contributions,
    } = engines;
    let metrics = metrics.shared();
    let sealer: Arc<dyn Sealer> = Arc::new(sealer);
    let cursors: Arc<dyn Cursors> = Arc::new(SealedCursors::new(Arc::clone(&sealer)));
    let authz = authz.with_cursors(Arc::clone(&cursors));
    authz.register_metrics(&metrics);
    let availability = crate::household_modules::availability(registry.manifests(), |id| {
        modules_config.is_enabled(id)
    });
    let store = Arc::new(HouseholdModulesStore::new(db.clone(), availability));
    let household_modules: Arc<dyn HouseholdModules> = store.clone();
    let settings = Arc::new(SettingsStore::new(schemas.settings));
    let instance_settings = Arc::new(InstanceSettingsStore::new(schemas.instance));
    let surfaces: BTreeMap<&'static str, stube_sdk::surface::ClientSurface> = contributions
        .get::<stube_sdk::surface::ClientSurface>()
        .map(|(module, surface)| (module, surface.clone()))
        .collect();
    let modules: Vec<crate::household_modules::ModuleEntry> = registry
        .manifests()
        .iter()
        .filter(|manifest| manifest.id != stube_sdk::CORE_ID)
        .map(|manifest| {
            crate::household_modules::ModuleEntry::new(
                manifest,
                surfaces.get(manifest.id).cloned(),
                modules_config.is_enabled(manifest.id),
            )
        })
        .collect();
    let authz_engine = Arc::new(authz);
    let authz: Arc<dyn Authz> = authz_engine.clone();
    let event_types = Arc::new(event_types);
    // A blob read publishes `blob.corrupted` in its own transaction.
    blobs.set_events(Arc::new(ModuleEvents::new(
        stube_sdk::CORE_ID,
        Arc::clone(&event_types),
    )));
    let changes = Arc::new(PgChanges::new(
        Arc::clone(&sealer),
        Arc::new(AuthzEpoch::new(Arc::clone(&authz))),
    ));
    let objects = crate::objects::Api::new(
        Arc::clone(&contributions),
        Arc::clone(&household_modules),
        Arc::clone(&authz),
        db.clone(),
    );
    blobs.register_metrics(&metrics);
    let dates =
        crate::dates::DatesService::new(Arc::clone(&contributions), Arc::clone(&household_modules));
    let content = ContentService::new(
        Arc::clone(&contributions),
        &registry.manifests(),
        Arc::clone(&household_modules),
        Arc::clone(&authz),
        db.clone(),
        &metrics,
    );
    let jobs: Arc<dyn Jobs> = Arc::new(ModuleJobs::new(
        stube_sdk::CORE_ID,
        Arc::clone(&kind_registry),
    ));
    let notify = Arc::new(stube_notify::NotifyService::new(
        stube_notify::Catalog::from_contributions(&contributions),
        Arc::clone(&household_modules),
    ));
    let search = Arc::new(
        stube_search::SearchService::new(
            db.clone(),
            Arc::clone(&kind_registry),
            &contributions,
            &metrics,
            search_config,
            Arc::clone(&authz),
            Arc::clone(&household_modules),
        )
        .with_events(Arc::new(ModuleEvents::new(
            stube_sdk::CORE_ID,
            Arc::clone(&event_types),
        )))
        .with_query_services(Arc::clone(&contributions), Arc::clone(&cursors)),
    );
    let export_modules = modules
        .iter()
        .map(|module| crate::exports::ExportModule {
            id: module.id,
            version: module.version,
            instance_enabled: module.instance_enabled,
            records: module.records,
        })
        .collect();
    let export_contexts = crate::exports::Contexts::default();
    let exports = crate::exports::Api::new(
        db.clone(),
        Arc::new(blobs.for_module(stube_sdk::CORE_ID, Arc::clone(&authz))),
        jobs,
        Arc::clone(&authz),
        Arc::clone(&contributions),
        export_modules,
        env!("CARGO_PKG_VERSION").to_owned(),
        export_contexts.clone(),
    );
    SharedServices {
        db,
        sealer,
        modules,
        household_modules,
        household_modules_store: store,
        settings,
        instance_settings,
        server_folders: Arc::new(server_folders),
        metrics,
        authz,
        authz_engine,
        cursors,
        blobs,
        changes,
        event_types,
        content,
        dates,
        objects,
        search,
        notify,
        egress,
        kind_registry,
        exports: Some(exports),
        export_contexts,
        scratch,
        contributions,
        comparison_stores: Arc::new(std::sync::RwLock::new(BTreeMap::new())),
    }
}

/// The authorization engine over every enabled module's `authz-type` declarations and
/// the core's built-ins; [`shared_services`] gives it the sealed cursors.
///
/// # Errors
///
/// The schema errors, one per invalid declaration (startup validation reports them
/// first).
pub(crate) fn authz_engine(
    contributions: &AllContributions,
) -> Result<Engine, Vec<ContributionError>> {
    let schema = stube_authz::validator::compile(contributions)?;
    Ok(Engine::new(Arc::new(schema)))
}

/// The context of the module `manifest` describes, with `section` as its configuration.
///
/// # Errors
///
/// The module's transaction source cannot be built, or a declared capability has no
/// service.
pub(crate) fn module_ctx(
    manifest: &Manifest,
    section: Value,
    services: &SharedServices,
) -> Result<ModuleCtx, StartupError> {
    let concrete: Arc<stube_search::SearchService> = Arc::clone(&services.search);
    let search: Arc<dyn stube_sdk::Search> = concrete;
    let concrete: Arc<stube_search::SearchService> = Arc::clone(&services.search);
    let activity: Arc<dyn Activity> = concrete;
    let concrete: Arc<stube_notify::NotifyService> = Arc::clone(&services.notify);
    let notify: Arc<dyn stube_sdk::notify::Notify> = concrete;
    let egress: Arc<dyn HttpOutbound> = Arc::clone(&services.egress);
    let builder = ModuleCtxBuilder::new(
        manifest,
        section,
        ModuleMetrics::new(manifest.id, Arc::clone(&services.metrics)),
    )
    .sealer(Arc::clone(&services.sealer))
    .household_modules(Arc::clone(&services.household_modules))
    .settings(Arc::new(crate::settings::ModuleSettings::new(
        manifest.id,
        services.db.clone(),
        Arc::clone(&services.settings),
    )))
    .instance_settings(Arc::new(
        crate::instance_settings::ModuleInstanceSettings::new(
            manifest.id,
            services.db.clone(),
            Arc::clone(&services.instance_settings),
        ),
    ))
    .languages(Arc::new(services.db.clone()))
    .server_folders(Arc::clone(&services.server_folders))
    .cursors(Arc::clone(&services.cursors))
    // Kept only when the manifest declares `search`.
    .search(search)
    // Kept only when the manifest declares `activity`.
    .activity(activity)
    // Kept only when the manifest declares `notify`.
    .notify(notify)
    // Registered only when the manifest declares `http_outbound`.
    .service::<dyn HttpOutbound>(Capability::HttpOutbound(stube_sdk::Hosts::Any), egress)
    // Kept only when the manifest declares `db`.
    .changes(Arc::clone(&services.changes))
    // Kept only when the manifest declares `blobs`.
    .content(services.content.bind(manifest.id))
    // Registered only when the manifest declares `authz`; bound to this module, so a
    // job or event scope writes only its own object types (files design D24).
    .service::<dyn Authz>(
        Capability::Authz,
        Arc::new(stube_authz::ModuleAuthz::new(
            Arc::clone(&services.authz_engine),
            manifest.id,
        )),
    )
    // Registered only when the manifest declares `blobs`: a handle bound to this module,
    // which is what makes foreign owners and other modules' receipts fail.
    .service::<dyn Blobs>(
        Capability::Blobs,
        Arc::new(
            services
                .blobs
                .for_module(manifest.id, Arc::clone(&services.authz)),
        ),
    )
    // Registered only when the manifest declares `thumbnails`; bound to this module.
    .service::<dyn Thumbnails>(
        Capability::Thumbnails,
        Arc::new(stube_thumbnails::ModuleThumbnails::new(
            services.blobs.clone(),
            manifest.id,
            Arc::clone(&services.authz),
        )),
    )
    // Registered only when the manifest declares `dates`.
    .service::<dyn stube_sdk::Dates>(Capability::Dates, Arc::new(services.dates.clone()))
    // The catalog's own service; `mcp` names no trait the context hands out.
    .service::<()>(Capability::Mcp, Arc::new(()))
    // Actions are dispatched through contributions; `actions` names no ctx accessor.
    .service::<()>(Capability::Actions, Arc::new(()))
    // Registered only when the manifest declares `events`.
    .service::<dyn Events>(
        Capability::Events,
        Arc::new(ModuleEvents::new(
            manifest.id,
            Arc::clone(&services.event_types),
        )),
    )
    // Registered only when the manifest declares `jobs`; bound to this module, so it
    // enqueues only its own kinds.
    .service::<dyn Jobs>(
        Capability::Jobs,
        Arc::new(ModuleJobs::new(
            manifest.id,
            Arc::clone(&services.kind_registry),
        )),
    );
    let mut builder = records_services(builder, manifest, services)?;
    if let Some(scratch) = services.scratch.for_module(manifest.id) {
        builder = builder.service::<dyn Scratch>(Capability::Scratch, scratch);
    }
    if manifest
        .capabilities
        .iter()
        .any(|c| c.name() == Capability::Db.name())
    {
        let source: Arc<dyn TxSource> =
            Arc::new(ModuleTxSource::new(services.db.clone(), manifest.id)?);
        builder = builder.tx_source(source);
    }
    let ctx = builder.build()?;
    // Its content and date sources run in this context.
    services.content.register(&ctx);
    services.dates.register(&ctx);
    Ok(ctx)
}

fn records_services(
    builder: ModuleCtxBuilder,
    manifest: &Manifest,
    services: &SharedServices,
) -> Result<ModuleCtxBuilder, StartupError> {
    let declares = |name: &str| {
        manifest
            .capabilities
            .iter()
            .any(|capability| capability.name() == name)
    };
    let both =
        declares(Capability::Records.name()) && declares(Capability::RecordComparisons.name());
    let records = stube_db::records::RecordStore::new(
        services.db.clone(),
        manifest.id,
        Arc::clone(&services.authz),
        Arc::clone(&services.changes),
        Arc::new(ModuleEvents::records()),
        Arc::clone(&services.cursors),
    )?;
    let records = if both {
        records.with_comparisons()
    } else {
        records
    };
    let records = Arc::new(records);
    if both {
        services
            .comparison_stores
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(manifest.id, Arc::clone(&records));
    }
    let records_service: Arc<dyn stube_sdk::records::Records> = records;
    let builder =
        builder.service::<dyn stube_sdk::records::Records>(Capability::Records, records_service);
    let comparisons = crate::comparisons::Service::new(
        manifest.id,
        Arc::clone(&services.comparison_stores),
        Arc::clone(&services.contributions),
        Arc::clone(&services.household_modules),
        Arc::clone(&services.authz),
        services.objects.clone(),
    );
    Ok(
        builder.service::<dyn stube_sdk::records::ComparisonApprovals>(
            Capability::RecordComparisons,
            Arc::new(comparisons),
        ),
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use stube_db::household_modules::HouseholdModulesStore;
    use stube_db::households::Households;
    use stube_db::instance_settings::InstanceSettingsStore;
    use stube_db::migrate::migrate;
    use stube_db::settings::SettingsStore;
    use stube_db::testing::TestDb;
    use stube_sdk::authz::{ObjectRef, SubjectRef, TupleKey, TupleWrite};
    use stube_sdk::contributions::{self, Validators};
    use stube_sdk::principal::{Jti, PrincipalKind, Role, Scopes};
    use stube_sdk::sealer::{DerivedKey, KeyOps, SealError, Sealer};
    use stube_sdk::{
        AccountId, Capability, Manifest, Module, ModulesConfig, Principal, Registry, SharedMetrics,
        TxScope,
    };

    pub(crate) struct NoSealer;

    impl KeyOps for NoSealer {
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

    impl Sealer for NoSealer {
        fn seal(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
            Err(SealError::Failed)
        }
        fn open(&self, _: &str, _: &[u8], _: &[u8]) -> Result<Vec<u8>, SealError> {
            Err(SealError::Invalid)
        }
        fn derive(&self, _: &str, _: &[u8]) -> DerivedKey {
            DerivedKey::new(Arc::new(Self))
        }
    }

    struct Notes;

    impl Module for Notes {
        fn manifest(&self) -> Manifest {
            Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(&[
                    Capability::Db,
                    Capability::Authz,
                    Capability::Activity,
                    Capability::Notify,
                ])
        }
    }

    fn user(household: stube_sdk::HouseholdId, role: Role) -> Principal {
        Principal::mint(PrincipalKind::User, Jti::new("test"), Scopes::default())
            .with_account_id(AccountId::new())
            .with_household_id(household)
            .with_membership_role(role)
    }

    fn register_test_core(registry: &mut Registry) {
        registry
            .register_core(Box::new(crate::server::core_module(
                &stube_identity::api::ApiHandle::default(),
                &stube_web::manifest::ManifestHandle::default(),
                &stube_blobs::api::BlobsApiHandle::default(),
                &stube_thumbnails::ThumbnailsHandle::default(),
                &crate::household_modules::ApiHandle::default(),
                &crate::household_jobs::InstanceApiHandle::default(),
                &crate::module_packages::ApiHandle::default(),
                &crate::module_purge::ApiHandle::default(),
                &crate::household_purge_job::ApiHandle::default(),
                &crate::settings::ApiHandle::default(),
                &crate::exports::ApiHandle::default(),
                &stube_authz::http::ApiHandle::default(),
                &crate::objects::ApiHandle::default(),
                &stube_search::ApiHandle::default(),
                &stube_notify::http::ApiHandle::default(),
                &stube_tags::ApiHandle::default(),
                stube_blobs::BlobsConfig::default().max_upload_size.0,
                None,
            )))
            .unwrap();
    }

    fn provide_notes_capabilities(registry: &mut Registry) {
        for capability in [
            Capability::Db,
            Capability::Authz,
            Capability::Activity,
            Capability::Events,
            Capability::Jobs,
            Capability::Mcp,
            Capability::Search,
            Capability::Scratch,
            Capability::Notify,
        ] {
            registry.provide(capability);
        }
    }

    /// Services over a migrated database with household `H`.
    async fn notes_services() -> (TestDb, stube_sdk::HouseholdId, super::SharedServices) {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db().clone();
        migrate(
            &db,
            &[
                stube_db::core_migrations(),
                stube_identity::migrations(),
                stube_authz::migrations(),
                stube_gateway::migrations(),
            ],
        )
        .await
        .unwrap();
        let h = Households::new(db.clone()).create("H").await.unwrap().id;
        let staging = tempfile::tempdir().unwrap();
        let mut registry = Registry::default();
        provide_notes_capabilities(&mut registry);
        register_test_core(&mut registry);
        registry.register(Box::new(Notes)).unwrap();
        let config = ModulesConfig::default();
        let order = registry.resolve(&config).unwrap();
        let collected = contributions::collect(&order, &crate::server::validators()).unwrap();
        let authz_engine = Arc::new(super::authz_engine(&collected.contributions).unwrap());
        let authz: Arc<dyn stube_sdk::authz::Authz> = authz_engine.clone();
        let event_types =
            stube_jobs::events::EventTypes::from_contributions(&collected.contributions);
        let dead_lettered = event_types
            .get(stube_jobs::events::DEAD_LETTERED)
            .expect("the core declares `job.dead-lettered`");
        assert_eq!(dead_lettered.module, stube_sdk::CORE_ID);
        let store = Arc::new(HouseholdModulesStore::new(db.clone(), []));
        let household_modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> =
            store.clone();
        let shared_metrics = SharedMetrics::default();
        let contributions = Arc::new(collected.contributions);
        let search = test_search(
            &db,
            &contributions,
            &shared_metrics,
            Arc::clone(&household_modules),
        );
        let objects = crate::objects::Api::new(
            Arc::clone(&contributions),
            Arc::clone(&household_modules),
            Arc::clone(&authz),
            db.clone(),
        );
        let dates = crate::dates::DatesService::new(
            Arc::clone(&contributions),
            Arc::clone(&household_modules),
        );
        let content = stube_blobs::ContentService::new(
            Arc::clone(&contributions),
            &registry.manifests(),
            Arc::clone(&household_modules),
            Arc::clone(&authz),
            db.clone(),
            &shared_metrics,
        );
        let services = super::SharedServices {
            household_modules: Arc::clone(&household_modules),
            household_modules_store: store,
            contributions,
            comparison_stores: Arc::new(std::sync::RwLock::new(std::collections::BTreeMap::new())),
            settings: Arc::new(SettingsStore::new(std::iter::empty())),
            instance_settings: Arc::new(InstanceSettingsStore::new(std::iter::empty())),
            server_folders: Arc::new(
                crate::server_folders::ServerFolders::new([staging.path().to_owned()]).unwrap(),
            ),
            modules: Vec::new(),
            db: db.clone(),
            sealer: Arc::new(NoSealer),
            metrics: Arc::new(SharedMetrics::default()),
            authz: Arc::clone(&authz),
            authz_engine,
            cursors: cursors(),
            blobs: blob_store(&db, &staging),
            changes: changes(Arc::clone(&authz)),
            event_types: Arc::new(event_types),
            content,
            dates,
            objects,
            search,
            notify: Arc::new(stube_notify::NotifyService::new(
                stube_notify::Catalog::default(),
                Arc::clone(&household_modules),
            )),
            egress: Arc::new(stube_egress::Egress::new(Vec::new()).unwrap()),
            kind_registry: Arc::new(stube_jobs::KindRegistry::default()),
            exports: None,
            export_contexts: crate::exports::Contexts::default(),
            scratch: Arc::new(crate::scratch::ScratchRoot::empty()),
        };

        (test_db, h, services)
    }

    /// The `notes` module's context, over a migrated database with household `H`.
    async fn notes_ctx() -> (TestDb, stube_sdk::HouseholdId, stube_sdk::ModuleCtx) {
        let (test_db, h, services) = notes_services().await;
        let ctx = super::module_ctx(&Notes.manifest(), serde_json::Value::Null, &services).unwrap();
        (test_db, h, ctx)
    }

    #[tokio::test]
    async fn module_ctx_retains_opted_in_comparison_store() {
        const RECORDS: &[Capability] = &[Capability::Records];
        const COMPARISONS: &[Capability] = &[Capability::RecordComparisons];
        const BOTH: &[Capability] = &[Capability::Records, Capability::RecordComparisons];

        for (capabilities, keeps_comparison_store, has_comparisons, exposes_records) in [
            (BOTH, true, true, true),
            (RECORDS, false, false, true),
            (COMPARISONS, false, true, false),
        ] {
            let (_db, _household, services) = notes_services().await;
            let manifest = Manifest::new("notes", "0.1.0")
                .contract("^1")
                .capabilities(capabilities);
            let ctx = super::module_ctx(&manifest, serde_json::Value::Null, &services).unwrap();

            assert_eq!(
                services
                    .comparison_stores
                    .read()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .contains_key("notes"),
                keeps_comparison_store,
                "comparison store for {capabilities:?}"
            );
            assert_eq!(
                ctx.comparison_approvals().is_ok(),
                has_comparisons,
                "comparison service for {capabilities:?}"
            );
            assert_eq!(
                ctx.records().is_ok(),
                exposes_records,
                "records accessor for {capabilities:?}"
            );
        }
    }

    #[tokio::test]
    async fn module_ctx_exposes_authz_that_checks_builtin_types() {
        let (_db, h, ctx) = notes_ctx().await;
        let engine = ctx.authz().unwrap();
        let scope = TxScope::for_job(h, "test");
        let mut tx = ctx.begin(&scope).await.unwrap();
        let household = ObjectRef::new("core/household", h.uuid());

        assert!(
            engine
                .check(&mut tx, &user(h, Role::Admin), "manage", &household)
                .await
                .unwrap()
        );
        assert!(
            !engine
                .check(&mut tx, &user(h, Role::Member), "manage", &household)
                .await
                .unwrap()
        );
        assert!(
            engine
                .check(&mut tx, &user(h, Role::Guest), "teleport", &household)
                .await
                .is_err(),
            "undeclared permissions fail closed"
        );

        // Every module pages with the sealed cursors.
        let alice = user(h, Role::Member);
        let keyset = serde_json::json!({"id": 7});
        let cursors = ctx.cursors();
        let cursor = cursors
            .seal(&alice, "notes.list", [0; 32], &keyset)
            .unwrap();
        assert_eq!(
            cursors
                .open(&alice, "notes.list", [0; 32], &cursor)
                .unwrap(),
            keyset
        );
    }

    #[tokio::test]
    async fn module_ctx_authz_is_bound_to_the_calling_module() {
        let (_db, h, ctx) = notes_ctx().await;
        let scope = TxScope::for_job(h, "notes.index");
        let mut tx = ctx.begin(&scope).await.unwrap();
        let key = TupleKey::new(
            ObjectRef::new("files/folder", uuid::Uuid::now_v7()),
            "owner",
            SubjectRef::new("core/account", AccountId::new().uuid()),
        );

        let error = ctx
            .authz()
            .unwrap()
            .write_scoped(&mut tx, &scope, &[TupleWrite::permanent(key)], &[])
            .await
            .unwrap_err();

        assert!(
            matches!(error, stube_sdk::AuthzError::Forbidden),
            "a notes job cannot write a files tuple: {error:?}"
        );
    }

    #[tokio::test]
    async fn declared_notify_has_a_provider() {
        let (_db, _household, ctx) = notes_ctx().await;
        assert!(ctx.notify().is_ok());
    }

    #[tokio::test]
    async fn module_context_exposes_declared_activity_service() {
        let (_db, _household, ctx) = notes_ctx().await;
        assert!(ctx.activity().is_ok());
    }

    fn test_search(
        db: &stube_db::Db,
        contributions: &stube_sdk::AllContributions,
        metrics: &SharedMetrics,
        household_modules: Arc<dyn stube_sdk::household_modules::HouseholdModules>,
    ) -> Arc<stube_search::SearchService> {
        Arc::new(stube_search::SearchService::new(
            db.clone(),
            Arc::new(stube_jobs::KindRegistry::default()),
            contributions,
            metrics,
            &stube_search::SearchConfig::default(),
            Arc::new(NoAuthz),
            household_modules,
        ))
    }

    /// An engine that grants nothing: these tests never query the index.
    #[derive(Debug)]
    struct NoAuthz;

    impl stube_sdk::authz::Authz for NoAuthz {
        fn check<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a ObjectRef,
        ) -> stube_sdk::BoxFuture<'a, Result<bool, stube_sdk::authz::AuthzError>> {
            Box::pin(async { Ok(false) })
        }

        fn check_batch<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            objects: &'a [ObjectRef],
        ) -> stube_sdk::BoxFuture<'a, Result<Vec<bool>, stube_sdk::authz::AuthzError>> {
            // Every object is denied, positionally, as `check` would answer.
            Box::pin(async move { Ok(vec![false; objects.len()]) })
        }

        fn access<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a ObjectRef,
        ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::authz::Access, stube_sdk::authz::AuthzError>>
        {
            unsupported()
        }

        fn list_objects<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a str,
            _: &'a str,
            _: Option<&'a str>,
            _: u16,
        ) -> stube_sdk::BoxFuture<
            'a,
            Result<stube_sdk::authz::ListedObjects, stube_sdk::authz::AuthzError>,
        > {
            unsupported()
        }

        fn list_subjects<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a ObjectRef,
            _: &'a str,
        ) -> stube_sdk::BoxFuture<'a, Result<Vec<SubjectRef>, stube_sdk::authz::AuthzError>>
        {
            unsupported()
        }

        fn write<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a [TupleWrite],
            _: &'a [TupleKey],
        ) -> stube_sdk::BoxFuture<'a, Result<(), stube_sdk::authz::AuthzError>> {
            unsupported()
        }

        fn remove_object<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
            _: &'a Principal,
            _: &'a ObjectRef,
        ) -> stube_sdk::BoxFuture<'a, Result<(), stube_sdk::authz::AuthzError>> {
            unsupported()
        }

        fn acl_epoch<'a>(
            &'a self,
            _: &'a mut stube_sdk::HouseholdTx,
        ) -> stube_sdk::BoxFuture<'a, Result<u64, stube_sdk::authz::AuthzError>> {
            unsupported()
        }
    }

    fn unsupported<'a, T: Send + 'a>()
    -> stube_sdk::BoxFuture<'a, Result<T, stube_sdk::authz::AuthzError>> {
        Box::pin(async { Err(stube_sdk::authz::AuthzError::Invalid(Vec::new())) })
    }

    pub(crate) fn cursors() -> Arc<dyn stube_sdk::Cursors> {
        Arc::new(stube_gateway::SealedCursors::new(Arc::new(
            stube_db::sealer::PgSealer::new(stube_db::sealer::KeyRing::generate(1).unwrap().0),
        )))
    }

    fn blob_store(db: &stube_db::Db, staging: &tempfile::TempDir) -> stube_blobs::store::BlobStore {
        let config = stube_blobs::BlobsConfig::default();
        stube_blobs::store::BlobStore::new(
            db.clone(),
            stube_blobs::Backend::in_memory(staging.path().to_owned()),
            (&config).into(),
        )
    }

    fn changes(authz: Arc<dyn stube_sdk::authz::Authz>) -> Arc<dyn stube_sdk::Changes> {
        let sealer: Arc<dyn Sealer> = Arc::new(stube_db::sealer::PgSealer::new(
            stube_db::sealer::KeyRing::generate(1).unwrap().0,
        ));
        Arc::new(stube_gateway::PgChanges::new(
            sealer,
            Arc::new(stube_gateway::AuthzEpoch::new(authz)),
        ))
    }

    struct WithBlobs(&'static str);

    impl Module for WithBlobs {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, "0.1.0")
                .contract("^1")
                .capabilities(&[Capability::Blobs])
        }
    }

    /// Lets the caller see every object.
    struct Everything;

    impl stube_sdk::ChangeFilter for Everything {
        fn visible<'a>(
            &'a self,
            _: &'a mut stube_sdk::scope::HouseholdTx,
            _: &'a Principal,
            ids: &'a [stube_sdk::GlobalId],
        ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::GlobalId>, stube_sdk::Problem>>
        {
            Box::pin(async { Ok(ids.to_vec()) })
        }

        fn was_visible<'a>(
            &'a self,
            _: &'a mut stube_sdk::scope::HouseholdTx,
            _: &'a Principal,
            ids: &'a [stube_sdk::GlobalId],
        ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::GlobalId>, stube_sdk::Problem>>
        {
            Box::pin(async { Ok(ids.to_vec()) })
        }
    }

    #[tokio::test]
    async fn server_binds_blobs_handle_per_module_id() {
        let test_db = TestDb::new().await.unwrap();
        let db = test_db.db().clone();
        migrate(
            &db,
            &[stube_db::core_migrations(), stube_blobs::migrations()],
        )
        .await
        .unwrap();
        let h = Households::new(db.clone()).create("H").await.unwrap().id;
        let staging = tempfile::tempdir().unwrap();
        let registry = Registry::default();
        let order = registry.resolve(&ModulesConfig::default()).unwrap();
        let collected = contributions::collect(&order, &Validators::new()).unwrap();
        let authz_engine = Arc::new(super::authz_engine(&collected.contributions).unwrap());
        let authz: Arc<dyn stube_sdk::authz::Authz> = authz_engine.clone();
        let store = Arc::new(HouseholdModulesStore::new(db.clone(), []));
        let household_modules: Arc<dyn stube_sdk::household_modules::HouseholdModules> =
            store.clone();
        let shared_metrics = SharedMetrics::default();
        let contributions = Arc::new(collected.contributions);
        let search = test_search(
            &db,
            &contributions,
            &shared_metrics,
            Arc::clone(&household_modules),
        );
        let objects = crate::objects::Api::new(
            Arc::clone(&contributions),
            Arc::clone(&household_modules),
            Arc::clone(&authz),
            db.clone(),
        );
        let dates = crate::dates::DatesService::new(
            Arc::clone(&contributions),
            Arc::clone(&household_modules),
        );
        let content = stube_blobs::ContentService::new(
            Arc::clone(&contributions),
            &registry.manifests(),
            Arc::clone(&household_modules),
            Arc::clone(&authz),
            db.clone(),
            &shared_metrics,
        );
        let services = super::SharedServices {
            household_modules: Arc::clone(&household_modules),
            household_modules_store: store,
            contributions,
            comparison_stores: Arc::new(std::sync::RwLock::new(std::collections::BTreeMap::new())),
            settings: Arc::new(SettingsStore::new(std::iter::empty())),
            instance_settings: Arc::new(InstanceSettingsStore::new(std::iter::empty())),
            server_folders: Arc::new(
                crate::server_folders::ServerFolders::new([staging.path().to_owned()]).unwrap(),
            ),
            modules: Vec::new(),
            db: db.clone(),
            sealer: Arc::new(NoSealer),
            metrics: Arc::new(SharedMetrics::default()),
            authz: Arc::clone(&authz),
            authz_engine,
            cursors: cursors(),
            blobs: blob_store(&db, &staging),
            changes: changes(Arc::clone(&authz)),
            // This test declares no event types.
            event_types: Arc::new(stube_jobs::events::EventTypes::default()),
            content,
            dates,
            objects,
            search,
            notify: Arc::new(stube_notify::NotifyService::new(
                stube_notify::Catalog::default(),
                Arc::clone(&household_modules),
            )),
            egress: Arc::new(stube_egress::Egress::new(Vec::new()).unwrap()),
            kind_registry: Arc::new(stube_jobs::KindRegistry::default()),
            exports: None,
            export_contexts: crate::exports::Contexts::default(),
            scratch: Arc::new(crate::scratch::ScratchRoot::empty()),
        };
        let scope = TxScope::for_job(h, "test");

        for id in ["files", "photos"] {
            let manifest = WithBlobs(id).manifest();
            let ctx = super::module_ctx(&manifest, serde_json::Value::Null, &services).unwrap();
            let body: stube_sdk::ByteStream = Box::pin(futures_util::stream::iter([Ok(
                bytes::Bytes::from_static(b"bound"),
            )]));

            let (_, receipt) = ctx
                .blobs()
                .unwrap()
                .put(&scope, body, None, None)
                .await
                .unwrap();

            assert_eq!(receipt.module(), id);
            assert_eq!(receipt.household(), h);
        }
        // Without the capability there is no handle.
        let ctx = super::module_ctx(&Notes.manifest(), serde_json::Value::Null, &services).unwrap();
        assert!(ctx.blobs().is_err());
    }

    #[tokio::test]
    async fn module_ctx_records_and_reads_its_own_changes() {
        let (_db, h, ctx) = notes_ctx().await;
        let mut tx = ctx.begin(&TxScope::for_job(h, "test")).await.unwrap();
        let alice = user(h, Role::Member);

        // A module declaring `db` records and reads its own collections' changes.
        let changes = ctx.changes().unwrap();
        let state = changes.state(&mut tx, &alice, "notes/items").await.unwrap();
        let note = stube_sdk::GlobalId::from_parts("notes", "note", uuid::Uuid::now_v7()).unwrap();
        changes
            .record(
                &mut tx,
                "notes/items",
                &[(note.clone(), stube_sdk::ChangeKind::Created)],
            )
            .await
            .unwrap();
        let set = changes
            .since(&mut tx, &alice, "notes/items", &state, 10, &Everything)
            .await
            .unwrap();
        assert_eq!(set.created, std::slice::from_ref(&note));
        assert!(
            changes
                .record(
                    &mut tx,
                    "files/folders",
                    &[(note, stube_sdk::ChangeKind::Created)]
                )
                .await
                .is_err(),
            "another module's collection"
        );
    }
}
