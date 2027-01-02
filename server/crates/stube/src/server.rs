//! The server's life (design D11): load and validate the configuration of the core and
//! every compiled-in module, then bind, start, serve and stop.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::future::{Future, IntoFuture as _};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde_json::Value;
use stube_db::migrate::MigrationSource;
use stube_jobs::events::ModuleEvents;
use stube_sdk::contributions::{self, AllContributions, Validators};
use stube_sdk::{
    Capability, CompiledInstanceSettings, CompiledSettings, Contribution, ContributionError,
    HttpOutbound, InstanceSettingsSchema, Manifest, Module, ModuleCtx, ModuleError, ModulesConfig,
    Registry, SettingsSchema, SharedMetrics,
};

use crate::config::{Config, ConfigError, ConfigSections, CoreConfig, Sources, register_sections};
use crate::core_module::CoreModule;
use crate::ctx::{Engines, SharedServices, shared_services};
use crate::discovery::Discovery;
use crate::metrics::Metrics;
use crate::scratch::{ScratchConfig, ScratchRoot, ScratchStartupError};
use crate::startup::{self, Health, Readiness, StartupError};
use crate::wasm_modules::{AtStart, Found};

/// Every contributed MCP tool, by its full name.
pub type McpCatalog = Arc<stube_mcp::catalog::Catalog>;

/// The validated configuration and modules, before anything is bound.
pub struct Loaded {
    /// The core sections.
    pub core: CoreConfig,
    /// Every configured secret value, for log redaction.
    pub secrets: Vec<String>,
    /// Which modules the instance enables.
    modules_config: ModulesConfig,
    /// The core and every compiled-in module, checked to fit together.
    registry: Registry,
    /// Validated module contributions used by started modules and snapshot sources.
    contributions: Arc<AllContributions>,
    /// Each compiled-in module's `[modules.<id>]` section without `enabled`.
    sections: BTreeMap<&'static str, Value>,
    /// The folders and files the server keeps its own data in.
    pub(crate) server_folders: crate::server_folders::ServerFolders,
    /// The `[identity]` section.
    identity: stube_identity::IdentityConfig,
    /// Filled with identity's services once it started; its `/api/v1`
    /// routes answer `not-ready` until then.
    identity_api: stube_identity::api::ApiHandle,
    /// Filled with the UI manifest's services once the core started; the
    /// manifest answers `not-ready` until then.
    manifest: stube_web::manifest::ManifestHandle,
    /// Filled with the blob store once the core started; the blob routes
    /// answer `not-ready` until then.
    blobs_api: stube_blobs::api::BlobsApiHandle,
    thumbnails: stube_thumbnails::ThumbnailsHandle,
    /// Filled with the household-module services once the core started; the
    /// module routes answer `not-ready` until then.
    household_modules: crate::household_modules::ApiHandle,
    /// Filled with the settings store once the core started; the settings routes
    /// answer `not-ready` until then.
    settings: crate::settings::ApiHandle,
    /// Filled with the core database once startup has migrated it; instance job
    /// administration is unavailable until then.
    household_jobs: crate::household_jobs::InstanceApiHandle,
    /// Filled once the core started; the routes for installing modules answer `not-ready`
    /// until then.
    module_packages: crate::module_packages::ApiHandle,
    /// Filled with the module purge service once the core started; the purge route
    /// answers `not-ready` until then.
    module_purge: crate::module_purge::ApiHandle,
    /// Filled once the core started; the household purge job answers `not-ready` until then.
    household_purge: crate::household_purge_job::ApiHandle,
    /// Filled with the export service once the core started; the export routes answer
    /// `not-ready` until then.
    exports: crate::exports::ApiHandle,
    /// Filled with the authorization engine once the core started; the
    /// authorization routes answer `not-ready` until then.
    authz_http: stube_authz::http::ApiHandle,
    /// Filled with the object resolvers once the core started; the resolve route
    /// answers `not-ready` until then.
    objects: crate::objects::ApiHandle,
    /// The `[server.cors]` section.
    cors: stube_gateway::CorsConfig,
    /// The gateway's rate limits, from `[server.rate_limit]`.
    limits: stube_gateway::RateLimits,
    /// The web shell, with the `[web]` section checked against `server.public_url`.
    web: stube_web::Web,
    /// The `[blobs]` section.
    blobs: stube_blobs::BlobsConfig,
    /// The `[scratch]` section, checked against the modules that declare it.
    scratch: ScratchConfig,
    /// The `[mcp]` section.
    mcp: stube_mcp::config::McpConfig,
    /// The `[search]` section.
    search_config: stube_search::SearchConfig,
    /// The `[jobs]` section.
    jobs: stube_jobs::config::JobsConfig,
    /// Every declared event subscriber, with its module's default.
    subscriptions: Arc<stube_jobs::subscriptions::Subscriptions>,
    /// Every job kind, for the server and worker process loops (D3, D11).
    kinds: Arc<stube_jobs::KindRegistry>,
    /// The embedding spaces every enabled module and query embedder declares.
    search_spaces: stube_search::Spaces,
    /// The spaces with an actual query embedder, as discovery advertises.
    query_spaces: Vec<stube_sdk::search::EmbeddingSpace>,
    /// The search source kinds of the instance-enabled modules, as discovery advertises.
    source_types: Vec<String>,
    /// The search service's handle, filled once the core started.
    search: stube_search::ApiHandle,
    /// The notification inbox's handle, filled once the core started.
    notify: stube_notify::http::ApiHandle,
    tags: stube_tags::ApiHandle,
    /// The shared guarded outbound HTTP client.
    egress: Arc<dyn HttpOutbound>,
    /// The client that fetches modules, and reaches nothing else.
    module_egress: Arc<dyn HttpOutbound>,
    /// What a new module has to fit beside. Unset, none can be installed.
    beside: Option<Arc<crate::module_packages::Beside>>,
    /// What became of the approved versions.
    at_start: AtStart,
    /// Every contributed MCP tool, by its full name.
    mcp_catalog: McpCatalog,
    /// The `OpenAPI` document the instance serves, for its enabled modules.
    openapi: String,
    /// Every enabled module's settings schemas, compiled at startup.
    schemas: crate::ctx::CompiledSchemas,
}

impl fmt::Debug for Loaded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Secrets and module sections (with `_FILE` secrets resolved) stay out.
        f.debug_struct("Loaded")
            .field("core", &self.core)
            .field("modules", &self.registry)
            .finish_non_exhaustive()
    }
}

/// What a process needs from a resolved configuration when it starts no modules of its
/// own, such as `stube worker` (D11).
impl Loaded {
    /// Lets this process install modules that fit beside `beside`.
    #[must_use]
    pub fn installing(mut self, beside: Arc<crate::module_packages::Beside>) -> Self {
        self.beside = Some(beside);
        self
    }

    /// Replaces the guarded outbound client, for tests that script its answers.
    #[doc(hidden)]
    #[must_use]
    pub fn with_egress(mut self, egress: Arc<dyn HttpOutbound>) -> Self {
        self.egress = egress;
        self
    }

    /// Replaces the client that fetches modules, for tests that script its answers.
    #[doc(hidden)]
    #[must_use]
    pub fn with_module_egress(mut self, egress: Arc<dyn HttpOutbound>) -> Self {
        self.module_egress = egress;
        self
    }

    /// The `[jobs]` section.
    #[must_use]
    pub fn jobs(&self) -> &stube_jobs::config::JobsConfig {
        &self.jobs
    }

    /// Every job kind the compiled-in modules declare.
    #[must_use]
    pub fn kinds(&self) -> &Arc<stube_jobs::KindRegistry> {
        &self.kinds
    }

    /// Every declared event subscriber.
    #[must_use]
    pub fn subscriptions(&self) -> Arc<stube_jobs::subscriptions::Subscriptions> {
        Arc::clone(&self.subscriptions)
    }

    /// The migrations of every enabled module, in startup order.
    ///
    /// # Errors
    ///
    /// Modules that do not fit together; [`load`] refused those first.
    pub fn module_migrations(&self) -> Result<Vec<MigrationSource>, stube_sdk::RegistryError> {
        let order = self.registry.resolve(&self.modules_config)?;
        Ok(module_migrations(&order))
    }

    /// Builds service contexts for owners of the worker's queues without starting module
    /// lifecycle services or migrating the database.
    #[expect(
        clippy::too_many_lines,
        reason = "the worker's start-up sequence reads as one story"
    )]
    pub(crate) async fn initialize_worker_modules(
        self,
        queues: &[String],
        health: &Health,
        metrics: &Metrics,
    ) -> Result<WorkerServices, WorkerContextError> {
        let Loaded {
            core,
            at_start,
            server_folders,
            modules_config,
            registry,
            sections,
            web,
            blobs,
            blobs_api,
            thumbnails,
            scratch: scratch_config,
            search_config,
            jobs,
            subscriptions,
            kinds,
            schemas,
            authz_http,
            contributions,
            household_jobs,
            module_purge,
            household_purge,
            egress,
            ..
        } = self;
        let order = registry.resolve(&modules_config)?;
        let selected = kinds.modules_on_queues(queues.iter().map(String::as_str));
        let (_, engines, _, _) = route_table_and_authz(&order, web.shell());
        let reads: BTreeSet<_> = order
            .iter()
            .filter(|(manifest, _)| selected.contains(manifest.id))
            .flat_map(|(manifest, _)| manifest.content_reads.iter().copied())
            .collect();
        let mut context_modules = selected.clone();
        context_modules.extend(action_modules(&order, &selected, &engines.contributions));
        context_modules.extend(
            engines
                .contributions
                .get::<Box<dyn stube_sdk::ContentSource>>()
                .filter(|(_, source)| reads.contains(source.object_type()))
                .map(|(owner, _)| owner),
        );
        let scratch_modules = order
            .iter()
            .filter(|(manifest, _)| {
                context_modules.contains(manifest.id)
                    && manifest
                        .capabilities
                        .iter()
                        .any(|capability| capability.name() == Capability::Scratch.name())
            })
            .map(|(manifest, _)| manifest.id)
            .collect::<Vec<_>>();
        let scratch = Arc::new(
            ScratchRoot::prepare_worker(&scratch_config, &core.server.data_dir, scratch_modules)
                .await?,
        );
        let started =
            startup::start_current(&core, health, module_migrations(&order), &blobs).await?;
        startup::refuse_unread(&started.db, &at_start).await?;
        let services = shared_services(
            started,
            &registry,
            &modules_config,
            metrics,
            engines,
            Arc::clone(&kinds),
            Arc::clone(&scratch),
            schemas,
            &search_config,
            server_folders,
            egress,
        );
        // The default queue carries the hourly prune.
        household_jobs.set(services.db.clone());
        // Core jobs release blobs here too, such as the module purge's.
        blobs_api.set(services.blobs.clone());
        crate::thumbnails::start(&thumbnails, &services, &sections).await;

        let mut handlers = Vec::new();
        let mut contexts = BTreeMap::new();
        for (manifest, module) in order.iter().filter(|(m, _)| context_modules.contains(m.id)) {
            let section = sections.get(manifest.id).cloned().unwrap_or(Value::Null);
            let context = crate::ctx::module_ctx(manifest, section, &services)?;
            services.export_contexts.register(&context);
            contexts.insert(manifest.id, context.clone());
            if selected.contains(manifest.id) {
                handlers.push((manifest.id, module, context));
            }
        }
        // The module purge's cleanup on the default queue removes tuples through this.
        authz_http.set(
            stube_authz::http::Api::new(Arc::clone(&services.authz_engine))
                .with_db(services.db.clone()),
        );
        for (id, module, context) in handlers {
            module
                .worker_context_ready(context)
                .map_err(|source| WorkerContextError::Module { module: id, source })?;
        }
        // The default queue carries the module purge and the household purge.
        set_module_purge_api(
            &module_purge,
            &household_purge,
            &services,
            &registry,
            &modules_config,
            &contributions,
        );

        let mut runtime_kinds = (*kinds).clone();
        runtime_kinds.run_actions(Arc::new(crate::actions::Actions {
            db: services.db.clone(),
            kinds,
            contributions,
            contexts,
            comparison_stores: Arc::clone(&services.comparison_stores),
        }));
        Ok(WorkerServices {
            db: services.db.clone(),
            kinds: Arc::new(runtime_kinds),
            subscriptions,
            jobs,
            _scratch: scratch,
        })
    }
}

/// The modules a worker needs beside `selected` so that their jobs can run approved
/// actions: every owner of an action and of a comparison source.
fn action_modules(
    order: &stube_sdk::StartupOrder<'_>,
    selected: &BTreeSet<&'static str>,
    contributions: &AllContributions,
) -> BTreeSet<&'static str> {
    let compares = |manifest: &Manifest| {
        manifest
            .capabilities
            .iter()
            .any(|capability| capability.name() == Capability::RecordComparisons.name())
    };
    let comparing: BTreeSet<_> = order
        .iter()
        .filter(|(manifest, _)| compares(manifest))
        .map(|(manifest, _)| manifest.id)
        .collect();
    if comparing.is_disjoint(selected) {
        return BTreeSet::new();
    }
    contributions
        .get::<Box<dyn stube_sdk::actions::ActionHandler>>()
        .map(|(owner, _)| owner)
        .chain(comparing)
        .collect()
}

pub(crate) struct WorkerServices {
    pub(crate) db: stube_db::Db,
    pub(crate) kinds: Arc<stube_jobs::KindRegistry>,
    pub(crate) subscriptions: Arc<stube_jobs::subscriptions::Subscriptions>,
    pub(crate) jobs: stube_jobs::config::JobsConfig,
    _scratch: Arc<ScratchRoot>,
}

#[derive(Debug, thiserror::Error)]
/// Why a worker could not initialize its selected modules.
#[non_exhaustive]
pub enum WorkerContextError {
    /// The database or its schema failed startup checks.
    #[error(transparent)]
    Startup(#[from] StartupError),
    /// Enabled modules do not fit the public SDK contract.
    #[error(transparent)]
    Registry(#[from] stube_sdk::RegistryError),
    /// The worker-only scratch root could not be prepared.
    #[error(transparent)]
    Scratch(#[from] ScratchStartupError),
    /// A module rejected its capability-bound worker context.
    #[error("module `{module}` worker context: {source}")]
    Module {
        /// Module identifier from the loaded registry.
        module: &'static str,
        #[source]
        /// Error returned by the module's worker-context hook.
        source: ModuleError,
    },
}

/// Loads the configuration and starts telemetry: what the server and `stube worker` do
/// before serving, so their logs, traces and metrics look alike.
///
/// # Errors
///
/// An invalid configuration or modules that do not fit together, or a tracing subscriber
/// that is already installed.
pub fn prepare(
    sources: &Sources,
    outside: &Found,
    modules: Vec<Box<dyn Module>>,
) -> Result<(Loaded, crate::telemetry::Telemetry), PrepareError> {
    let mut loaded = load_with(sources, outside, modules)?;
    let telemetry = crate::telemetry::Telemetry::install(
        &loaded.core.observability,
        crate::telemetry::Redactor::new(std::mem::take(&mut loaded.secrets)),
    )?;
    Ok((loaded, telemetry))
}

/// Why a process stopped before it bound a listener.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PrepareError {
    /// The configuration or the modules are invalid.
    #[error(transparent)]
    Load(#[from] LoadError),
    /// A tracing subscriber is already installed.
    #[error("{0}")]
    Telemetry(#[from] tracing_subscriber::util::TryInitError),
}

/// Why the configuration or the set of modules cannot be served; reported before
/// anything is bound.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// A configuration key is invalid, missing or unknown.
    #[error("{0}")]
    Config(#[from] ConfigError),
    /// The section of an unknown module, while nobody could say which ones are installed.
    #[error("{error}\nIt may be an installed module, which could not be read: {unread}")]
    Unread {
        /// What is wrong with the configuration.
        error: ConfigError,
        /// Why they could not be read.
        unread: String,
    },
    /// The modules do not fit together (ids, contract, requirements, capabilities).
    #[error("{0}")]
    Registry(#[from] stube_sdk::RegistryError),
    /// A contribution was refused.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Contributions(Vec<ContributionError>),
    /// A snapshot backfill subscriber has no source for a matched event type.
    #[error("{0}")]
    Backfill(#[from] stube_jobs::subscriptions::SubscriptionError),
    /// The embedded web shell is unusable.
    #[error("{0}")]
    Shell(#[from] stube_web::ShellError),
    /// The guarded outbound HTTP client could not be built.
    #[error("{0}")]
    Egress(#[from] stube_egress::BuildError),
    /// The declared embedding spaces cannot be indexed.
    #[error("search: {0}")]
    Search(#[from] stube_search::SpacesError),
}

/// The queues only the server runs, never `stube worker`, and what their jobs need.
pub(crate) const SERVER_ONLY_QUEUES: [(&str, &str); 3] = [
    (
        crate::module_packages::QUEUE,
        "checking a module needs the modules that the server loaded and must run in the server",
    ),
    (
        stube_jobs::backfill::QUEUE,
        "snapshot backfill needs server module contexts and must run in the server",
    ),
    (
        stube_blobs::expiry::QUEUE,
        "upload expiry needs the locks of running uploads and must run in the server",
    ),
];

/// The folders and files the server keeps its own data in, which modules may not offer.
fn server_folders(
    config: &Config,
    core: &CoreConfig,
    blobs: &stube_blobs::BlobsConfig,
    scratch: &ScratchConfig,
) -> Result<crate::server_folders::ServerFolders, ConfigError> {
    let data_dir = &core.server.data_dir;
    let own = [
        data_dir.clone(),
        blobs.path(data_dir),
        blobs.staging_dir(data_dir),
        scratch.dir(data_dir),
        core.server.key_file(),
        core.server.update_record_file(),
    ];
    let read = config.files().iter().cloned();
    crate::server_folders::ServerFolders::new(own.into_iter().chain(read)).map_err(|error| {
        ConfigError::Invalid {
            key: "server.data_dir".into(),
            origin: "the working directory".into(),
            reason: error.to_string(),
        }
    })
}

/// Loads the configuration from `sources` for the core and `modules`, runs every enabled
/// module's `validate_config`, reports unknown keys, then resolves the startup order and
/// validates every contribution. Nothing is bound.
///
/// # Errors
///
/// The first invalid, missing or unknown key (naming it and its source), modules that do
/// not fit together, or a refused contribution.
pub fn load(sources: &Sources, modules: Vec<Box<dyn Module>>) -> Result<Loaded, LoadError> {
    load_all(sources, modules, &[])
}

/// [`load`] with the modules from `outside` behind `built_in`.
///
/// # Errors
///
/// As [`load`].
pub fn load_with(
    sources: &Sources,
    outside: &Found,
    built_in: Vec<Box<dyn Module>>,
) -> Result<Loaded, LoadError> {
    let loaded = load_all(sources, outside.beside(built_in), outside.known());
    let mut loaded = loaded.map_err(|error| match (error, outside.unread()) {
        (LoadError::Config(error @ ConfigError::UnknownModule { .. }), Some(unread)) => {
            LoadError::Unread {
                error,
                unread: unread.to_owned(),
            }
        }
        (error, _) => error,
    })?;
    loaded.at_start = outside.at_start().clone();
    let enabled = |id: &str| loaded.modules_config.is_enabled(id);
    loaded.at_start.disable(enabled);
    Ok(loaded)
}

/// `known` are the IDs of installed modules, which may have a section although they do not run.
#[expect(
    clippy::too_many_lines,
    reason = "loading, validating and compiling the configuration reads as one story"
)]
fn load_all(
    sources: &Sources,
    modules: Vec<Box<dyn Module>>,
    known: &[String],
) -> Result<Loaded, LoadError> {
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    for module in &modules {
        let manifest = module.manifest();
        sections.register_module(manifest.id, manifest.secret_keys);
    }
    let mut config = sections.load(sources)?;
    // A module that was left out must not stop the server through its own section.
    crate::wasm_modules::tolerate(&mut config)?;
    for id in known {
        config.tolerate_module(id);
    }
    let secrets = config.secret_values();

    let (modules_config, module_sections) = module_configs(&config, &modules, &secrets)?;
    // After every module validated its section: what is left is a typo.
    config.check_unknown()?;
    let core = CoreConfig::from_config(&config)?;
    let identity: stube_identity::IdentityConfig =
        config.section(stube_identity::IdentityConfig::SECTION)?;
    let http_outbound: stube_egress::HttpOutboundConfig =
        config.section(stube_egress::HttpOutboundConfig::SECTION)?;
    let mut deny = http_outbound.deny;
    deny.extend(identity.egress_deny.iter().copied());
    let egress: Arc<dyn HttpOutbound> = Arc::new(stube_egress::Egress::new(deny.clone())?);
    let module_egress = Arc::new(stube_egress::Egress::for_hosts(
        deny,
        crate::module_packages::HOSTS,
    )?);
    let cors_policy: stube_gateway::CorsConfig =
        config.section(stube_gateway::CorsConfig::SECTION)?;
    let limits = rate_limits(
        &config.section(stube_gateway::RateLimitConfig::SECTION)?,
        &core,
        &identity,
    );
    let web: stube_web::WebConfig = config.section(stube_web::WebConfig::SECTION)?;
    web.check(&core.public_url, core.server.listen)
        .map_err(|error| ConfigError::Invalid {
            key: "web.dev_origins".into(),
            origin: config.origin("web.dev_origins", None),
            reason: error.to_string(),
        })?;
    let web = stube_web::Web::new(&web)?;
    let blobs = blobs_config(&config)?;
    let scratch: ScratchConfig = config.section(ScratchConfig::SECTION)?;
    let mcp: stube_mcp::config::McpConfig =
        config.section(stube_mcp::config::McpConfig::SECTION)?;
    let search_config = search_config(&config)?;
    let jobs = jobs_config(&config)?;
    // Read by the audit prune (authorization group 14); validated now.
    config.section::<stube_authz::AuthzConfig>(stube_authz::AuthzConfig::SECTION)?;

    let (registry, handles) =
        registry_with_core(modules, blobs.max_upload_size.0, Some(&core.public_url))?;
    let (
        identity_api,
        manifest,
        blobs_api,
        thumbnails,
        household_modules,
        household_jobs,
        module_packages,
        module_purge,
        household_purge,
        settings,
        exports,
        authz_http,
        objects,
        search,
        notify,
        tags,
    ) = handles;
    let scratch_modules: Vec<&'static str> = registry
        .manifests()
        .iter()
        .filter(|manifest| {
            manifest.id != stube_sdk::CORE_ID
                && manifest
                    .capabilities
                    .iter()
                    .any(|capability| capability.name() == Capability::Scratch.name())
        })
        .map(|manifest| manifest.id)
        .collect();
    scratch
        .validate(&scratch_modules, &core.server.data_dir)
        .map_err(|error| ConfigError::Invalid {
            origin: config.origin(&error.key, None),
            key: error.key,
            reason: error.reason,
        })?;
    let order = registry.resolve(&modules_config)?;
    let collected =
        contributions::collect(&order, &validators()).map_err(LoadError::Contributions)?;
    let schemas = crate::ctx::CompiledSchemas {
        settings: compiled_settings(&collected.contributions)?,
        instance: compiled_instance_settings(&collected.contributions)?,
    };
    let subscriptions = subscriptions(&collected.contributions, &registry)?;
    let kinds = Arc::new(kind_registry(&collected.contributions, &registry));
    let has_backfill = subscriptions.iter().any(|info| info.subscriber.backfill);
    jobs.validate_queues(
        kinds
            .queues()
            .chain(has_backfill.then_some(stube_jobs::backfill::QUEUE)),
    )
    .map_err(|error| ConfigError::Invalid {
        origin: config.origin(&error.key, None),
        key: error.key,
        reason: error.reason.to_owned(),
    })?;
    for (queue, reason) in SERVER_ONLY_QUEUES {
        if jobs.queue(queue).run_in != stube_jobs::config::RunIn::Serve {
            let key = format!("jobs.queues.{queue}.run_in");
            return Err(ConfigError::Invalid {
                origin: config.origin(&key, None),
                key,
                reason: reason.into(),
            }
            .into());
        }
    }
    // The table's own checks across kinds: a well-known claim needs a protocol route.
    let table = stube_gateway::RouteTable::build(&collected.contributions)
        .map_err(LoadError::Contributions)?;
    let openapi = stube_gateway::compose(&table, |_| true, env!("CARGO_PKG_VERSION"))
        .map_err(LoadError::Contributions)?;
    let mcp_catalog = Arc::new(
        stube_mcp::catalog::Catalog::new(
            collected
                .contributions
                .get::<stube_sdk::mcp::ToolSpec>()
                .map(|(module, tool)| (format!("{module}_{}", tool.action), tool.clone())),
        )
        .with_resources(
            collected
                .contributions
                .get::<stube_sdk::mcp::ResourceSpec>(),
        ),
    );
    let search_spaces = stube_search::Spaces::from_contributions(&collected.contributions)
        .map_err(LoadError::Search)?;
    let query_spaces = collected
        .contributions
        .get::<Box<dyn stube_sdk::search::QueryEmbedder>>()
        .map(|(_, embedder)| embedder.space())
        .collect();
    let mut source_types: Vec<String> = collected
        .contributions
        .get::<stube_sdk::search::SearchSource>()
        .map(|(_, source)| source.type_name.clone())
        .collect();
    source_types.sort();
    let server_folders = server_folders(&config, &core, &blobs, &scratch)?;
    Ok(Loaded {
        server_folders,
        core,
        secrets,
        modules_config,
        registry,
        contributions: Arc::new(collected.contributions),
        sections: module_sections,
        identity,
        identity_api,
        manifest,
        blobs_api,
        thumbnails,
        household_modules,
        household_jobs,
        module_packages,
        module_purge,
        household_purge,
        settings,
        exports,
        authz_http,
        objects,
        cors: cors_policy,
        limits,
        web,
        blobs,
        scratch,
        mcp,
        search_config,
        jobs,
        subscriptions,
        kinds,
        search_spaces,
        query_spaces,
        source_types,
        search,
        notify,
        tags,
        egress,
        module_egress,
        beside: None,
        at_start: AtStart::default(),
        mcp_catalog,
        openapi,
        schemas,
    })
}

/// Compiles every contributed settings schema, reporting the first failure as a
/// contribution error (startup validation already refused invalid ones).
fn compiled_settings(
    contributions: &AllContributions,
) -> Result<BTreeMap<String, CompiledSettings>, LoadError> {
    let mut schemas = BTreeMap::new();
    for (module, schema) in contributions.get::<SettingsSchema>() {
        let compiled = CompiledSettings::compile(module, schema).map_err(|error| {
            LoadError::Contributions(vec![ContributionError {
                modules: vec![module],
                kind: SettingsSchema::KIND,
                item: module.to_owned(),
                reason: error.reason,
            }])
        })?;
        schemas.insert(module.to_owned(), compiled);
    }
    Ok(schemas)
}

/// Compiles every contributed instance settings schema, reporting the first failure as a
/// contribution error (startup validation already refused invalid ones).
fn compiled_instance_settings(
    contributions: &AllContributions,
) -> Result<BTreeMap<String, CompiledInstanceSettings>, LoadError> {
    let mut schemas = BTreeMap::new();
    for (module, schema) in contributions.get::<InstanceSettingsSchema>() {
        let compiled = CompiledInstanceSettings::compile(module, schema).map_err(|error| {
            LoadError::Contributions(vec![ContributionError {
                modules: vec![module],
                kind: InstanceSettingsSchema::KIND,
                item: module.to_owned(),
                reason: error.reason,
            }])
        })?;
        schemas.insert(module.to_owned(), compiled);
    }
    Ok(schemas)
}

/// The blob store's configuration, validated: a configured backend names its credentials.
fn blobs_config(config: &Config) -> Result<stube_blobs::BlobsConfig, ConfigError> {
    let blobs: stube_blobs::BlobsConfig = config.section(stube_blobs::BlobsConfig::SECTION)?;
    blobs
        .validate()
        .map_err(
            |stube_blobs::BlobsConfigError { key, var, reason }| ConfigError::Missing {
                key: key.into(),
                var: var.into(),
                reason: reason.into(),
            },
        )?;
    Ok(blobs)
}

/// The `[search]` section, validated: every range the design fixes, so an unusable value
/// stops startup naming its key.
fn search_config(config: &Config) -> Result<stube_search::SearchConfig, ConfigError> {
    let search: stube_search::SearchConfig = config.section(stube_search::SearchConfig::SECTION)?;
    search.validate().map_err(|error| ConfigError::Invalid {
        key: error.key.to_owned(),
        origin: config.origin(error.key, None),
        reason: error.reason,
    })?;
    Ok(search)
}

/// The `[jobs]` section, validated: a zero concurrency would claim nothing and a hard
/// retention limit below the soft one would delete what retention protects.
fn jobs_config(config: &Config) -> Result<stube_jobs::config::JobsConfig, ConfigError> {
    let jobs: stube_jobs::config::JobsConfig =
        config.section(stube_jobs::config::JobsConfig::SECTION)?;
    jobs.validate().map_err(|error| ConfigError::Invalid {
        origin: config.origin(&error.key, None),
        key: error.key,
        reason: error.reason.to_owned(),
    })?;
    Ok(jobs)
}

/// Every job kind the compiled-in modules declare (D3), with each module's
/// `default_enabled`, so a household that made no choice sees the module's own default
/// (R51).
fn kind_registry(all: &AllContributions, registry: &Registry) -> stube_jobs::KindRegistry {
    stube_jobs::KindRegistry::from_contributions(all, |id| {
        registry
            .manifests()
            .iter()
            .find(|manifest| manifest.id == id)
            .is_some_and(|manifest| manifest.default_enabled)
    })
}

/// The declared event subscribers, with each module's `default_enabled` applied, so a
/// household that made no choice sees the module's own default (R51).
fn subscriptions(
    all: &AllContributions,
    registry: &Registry,
) -> Result<Arc<stube_jobs::subscriptions::Subscriptions>, LoadError> {
    let mut subscriptions = stube_jobs::subscriptions::Subscriptions::from_contributions(all)?;
    for manifest in registry
        .manifests()
        .iter()
        .filter(|manifest| !manifest.default_enabled)
    {
        subscriptions.default_off(manifest.id);
    }
    Ok(Arc::new(subscriptions))
}

/// The `[modules.<id>]` sections of the enabled `modules`, and which the instance
/// disabled; a section its module refuses aborts the load, without secrets in the
/// message.
fn module_configs(
    config: &Config,
    modules: &[Box<dyn Module>],
    secrets: &[String],
) -> Result<(ModulesConfig, BTreeMap<&'static str, Value>), ConfigError> {
    let mut modules_config = ModulesConfig::default();
    let mut module_sections = BTreeMap::new();
    for module in modules {
        let id = module.manifest().id;
        let path = format!("modules.{id}");
        let mut section: Value = config.section(&path)?;
        let on = match section.as_object_mut().and_then(|t| t.remove("enabled")) {
            None => true,
            Some(Value::Bool(on)) => on,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    key: format!("{path}.enabled"),
                    origin: config.origin(&format!("{path}.enabled"), None),
                    reason: "must be true or false".into(),
                });
            }
        };
        if section.is_null() {
            section = Value::Object(serde_json::Map::new());
        }
        if on {
            module
                .validate_config(&section)
                .map_err(|error| ConfigError::Invalid {
                    key: path.clone(),
                    origin: config.origin(&path, None),
                    // Printed before log redaction is set up: never echo a secret.
                    reason: without_secrets(&error.to_string(), secrets),
                })?;
            module_sections.insert(id, section);
        } else {
            modules_config.set_enabled(id, false);
        }
    }
    Ok((modules_config, module_sections))
}

/// The handles the core's routes answer from.
type CoreHandles = (
    stube_identity::api::ApiHandle,
    stube_web::manifest::ManifestHandle,
    stube_blobs::api::BlobsApiHandle,
    stube_thumbnails::ThumbnailsHandle,
    crate::household_modules::ApiHandle,
    crate::household_jobs::InstanceApiHandle,
    crate::module_packages::ApiHandle,
    crate::module_purge::ApiHandle,
    crate::household_purge_job::ApiHandle,
    crate::settings::ApiHandle,
    crate::exports::ApiHandle,
    stube_authz::http::ApiHandle,
    crate::objects::ApiHandle,
    stube_search::ApiHandle,
    stube_notify::http::ApiHandle,
    stube_tags::ApiHandle,
);

/// A registry with the core's capabilities provided and its pseudo-module registered,
/// plus the handles the core's routes answer from, ready for `modules`.
pub(crate) fn registry_with_core(
    modules: Vec<Box<dyn Module>>,
    blobs_max: u64,
    public_url: Option<&url::Url>,
) -> Result<(Registry, CoreHandles), stube_sdk::RegistryError> {
    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Authz);
    registry.provide(Capability::Blobs);
    registry.provide(Capability::Thumbnails);
    registry.provide(Capability::Dates);
    registry.provide(Capability::Records);
    registry.provide(Capability::RecordComparisons);
    registry.provide(Capability::Actions);
    registry.provide(Capability::Events);
    registry.provide(Capability::Jobs);
    registry.provide(Capability::Mcp);
    registry.provide(Capability::Notify);
    registry.provide(Capability::HttpOutbound(stube_sdk::Hosts::Any));
    registry.provide(Capability::Search);
    registry.provide(Capability::Activity);
    registry.provide(Capability::Scratch);
    let identity_api = stube_identity::api::ApiHandle::default();
    let manifest = stube_web::manifest::ManifestHandle::default();
    let blobs_api = stube_blobs::api::BlobsApiHandle::default();
    let thumbnails = stube_thumbnails::ThumbnailsHandle::default();
    let household_modules = crate::household_modules::ApiHandle::default();
    let household_jobs = crate::household_jobs::InstanceApiHandle::default();
    let module_packages = crate::module_packages::ApiHandle::default();
    let module_purge = crate::module_purge::ApiHandle::default();
    let household_purge = crate::household_purge_job::ApiHandle::default();
    let settings = crate::settings::ApiHandle::default();
    let exports = crate::exports::ApiHandle::default();
    let authz_http = stube_authz::http::ApiHandle::default();
    let objects = crate::objects::ApiHandle::default();
    let search = stube_search::ApiHandle::default();
    let notify = stube_notify::http::ApiHandle::default();
    let tags = stube_tags::ApiHandle::default();
    registry.register_core(Box::new(core_module(
        &identity_api,
        &manifest,
        &blobs_api,
        &thumbnails,
        &household_modules,
        &household_jobs,
        &module_packages,
        &module_purge,
        &household_purge,
        &settings,
        &exports,
        &authz_http,
        &objects,
        &search,
        &notify,
        &tags,
        blobs_max,
        public_url,
    )))?;
    for module in modules {
        registry.register(module)?;
    }
    Ok((
        registry,
        (
            identity_api,
            manifest,
            blobs_api,
            thumbnails,
            household_modules,
            household_jobs,
            module_packages,
            module_purge,
            household_purge,
            settings,
            exports,
            authz_http,
            objects,
            search,
            notify,
            tags,
        ),
    ))
}

/// The `/mcp` endpoint when `[mcp].enabled` is set: it carries its own authentication and
/// does not go through the route table.
fn with_mcp(
    routes: axum::Router,
    mcp: &stube_mcp::config::McpConfig,
    core: &CoreConfig,
    modules: &[&'static str],
    late: &stube_mcp::auth::LateRouter,
) -> axum::Router {
    if mcp.enabled {
        let origin = core.public_url.origin().ascii_serialization();
        // The authenticated router is filled once identity provides its verifier.
        routes
            .nest_service("/mcp", late.clone())
            .merge(stube_mcp::auth::router(&origin, modules))
    } else {
        routes
    }
}

/// The contributions of `modules` and the core, for tests that check tool and route
/// parity.
///
/// # Errors
///
/// Modules that do not fit together or refused contributions.
#[doc(hidden)]
pub fn contributions_for(modules: Vec<Box<dyn Module>>) -> Result<AllContributions, LoadError> {
    let (registry, _) = registry_with_core(
        modules,
        stube_blobs::BlobsConfig::default().max_upload_size.0,
        None,
    )?;
    let order = registry.resolve(&ModulesConfig::default())?;
    Ok(contributions::collect(&order, &validators())
        .map_err(LoadError::Contributions)?
        .contributions)
}

/// The `OpenAPI` document for `modules` (the core included) at `version`, built without
/// configuration, a database or a listener, so `stube openapi` can run anywhere
/// (design §13).
///
/// # Errors
///
/// Modules that do not fit together or refused contributions, including a component
/// two owners define with different content.
pub fn openapi_document(modules: Vec<Box<dyn Module>>, version: &str) -> Result<String, LoadError> {
    // The body limit a route declares never shapes the document.
    let (registry, _) = registry_with_core(
        modules,
        stube_blobs::BlobsConfig::default().max_upload_size.0,
        None,
    )?;
    let order = registry.resolve(&ModulesConfig::default())?;
    let collected =
        contributions::collect(&order, &validators()).map_err(LoadError::Contributions)?;
    let table = stube_gateway::RouteTable::build(&collected.contributions)
        .map_err(LoadError::Contributions)?;
    stube_gateway::compose(&table, |_| true, version).map_err(LoadError::Contributions)
}

/// The core pseudo-module with every core crate's contributions.
#[expect(
    clippy::too_many_arguments,
    reason = "one handle per core crate's routes, grouped by their callers"
)]
pub(crate) fn core_module(
    identity_api: &stube_identity::api::ApiHandle,
    manifest: &stube_web::manifest::ManifestHandle,
    blobs_api: &stube_blobs::api::BlobsApiHandle,
    thumbnails: &stube_thumbnails::ThumbnailsHandle,
    household_modules: &crate::household_modules::ApiHandle,
    household_jobs: &crate::household_jobs::InstanceApiHandle,
    module_packages: &crate::module_packages::ApiHandle,
    module_purge: &crate::module_purge::ApiHandle,
    household_purge: &crate::household_purge_job::ApiHandle,
    settings: &crate::settings::ApiHandle,
    exports: &crate::exports::ApiHandle,
    authz_http: &stube_authz::http::ApiHandle,
    objects: &crate::objects::ApiHandle,
    search: &stube_search::ApiHandle,
    notify: &stube_notify::http::ApiHandle,
    tags: &stube_tags::ApiHandle,
    blobs_max: u64,
    public_url: Option<&url::Url>,
) -> CoreModule {
    let activity_public_url =
        public_url.map_or_else(|| "http://localhost:8080".to_owned(), ToString::to_string);
    CoreModule::new()
        .with_part("identity", stube_identity::api::contribute(identity_api))
        .with_part("web", stube_web::manifest::contribute(manifest))
        .with_part("authz", stube_authz::builtins::contribute)
        .with_part("authz-http", stube_authz::http::contribute(authz_http))
        .with_part("authz-purge", crate::authz_purge::contribute(authz_http))
        .with_part("blobs", stube_blobs::contribute(blobs_api, blobs_max))
        .with_part("blob-purge", crate::blob_purge::contribute(blobs_api))
        .with_part("thumbnails", stube_thumbnails::contribute(thumbnails))
        .with_part("jobs", stube_jobs::events::contribute)
        .with_part("jobs-purge", stube_jobs::module_purge::contribute)
        .with_part(
            "jobs-prune",
            stube_jobs::prune::contribute(household_jobs.db_cell()),
        )
        .with_part(
            "household-modules",
            crate::household_modules::contribute(household_modules),
        )
        .with_part("household-jobs", {
            let handle = household_jobs.clone();
            move |contributions: &mut stube_sdk::Contributions| {
                crate::household_jobs::contribute(contributions, &handle)
            }
        })
        .with_part("system", crate::system::contribute(household_jobs))
        .with_part(
            "module-packages",
            crate::module_packages::contribute(module_packages),
        )
        .with_part(
            "module-purge",
            crate::module_purge::contribute(module_purge),
        )
        .with_part(
            "household-purge",
            crate::household_purge_job::contribute(household_purge),
        )
        .with_part("settings", crate::settings::contribute(settings))
        .with_part("exports", crate::exports::contribute(exports))
        .with_part("objects", crate::objects::contribute(objects))
        .with_part("search", stube_search::contribute(search))
        .with_part("search-rest", crate::search::contribute(search, objects))
        .with_part(
            "activity-rest",
            crate::activity::contribute(search, activity_public_url.clone()),
        )
        .with_part(
            "comparison-account-purge",
            crate::comparisons::contribute_account_purge,
        )
        .with_part("mcp", stube_mcp::contribute)
        .with_part("notify", stube_notify::http::contribute(notify))
        .with_part("tags", stube_tags::contribute(tags))
        .with_tools(crate::core_module::CoreTools::new(
            authz_http.clone(),
            identity_api.clone(),
            objects.clone(),
            search.clone(),
            household_jobs.clone(),
            notify.clone(),
            tags.clone(),
            settings.clone(),
            activity_public_url,
        ))
}

/// The SDK's validators plus those of the kinds core crates own.
pub(crate) fn validators() -> Validators {
    use stube_sdk::mcp::{ParityExemption, PromptSpec, ResourceSpec, ToolSpec};

    let mut validators = Validators::new();
    for (kind, result) in [
        (
            "mcp-tool",
            validators.register::<ToolSpec>(Box::new(stube_mcp::validate::ToolValidator)),
        ),
        (
            "mcp-resource",
            validators.register::<ResourceSpec>(Box::new(stube_mcp::validate::ResourceValidator)),
        ),
        (
            "mcp-prompt",
            validators.register::<PromptSpec>(Box::new(stube_mcp::validate::PromptValidator)),
        ),
        (
            "mcp-parity-exemption",
            validators
                .register::<ParityExemption>(Box::new(stube_mcp::validate::ExemptionValidator)),
        ),
    ] {
        if let Err(error) = result {
            unreachable!("one validator per kind, `{kind}`: {error}");
        }
    }
    stube_gateway::register_validators(&mut validators);
    if let Err(error) = stube_authz::AuthzTypeValidator::register(&mut validators) {
        unreachable!("one validator per kind: {error}");
    }
    if let Err(error) = stube_web::WebBundleValidator::register(&mut validators) {
        unreachable!("one validator per kind: {error}");
    }
    if let Err(error) = validators.register::<Box<dyn stube_sdk::QueryEmbedder>>(Box::new(
        stube_search::QueryEmbedderValidator,
    )) {
        unreachable!("one validator per kind: {error}");
    }
    validators
}

fn without_secrets(text: &str, secrets: &[String]) -> String {
    secrets.iter().fold(text.to_owned(), |text, secret| {
        text.replace(secret.as_str(), "[redacted]")
    })
}

/// Why the server stopped with an error.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ServeError {
    /// Binding or serving failed.
    #[error("{0}")]
    Io(#[from] std::io::Error),
    /// The modules do not fit together.
    #[error("{0}")]
    Registry(#[from] stube_sdk::RegistryError),
    /// The discovery document could not be built.
    #[error("{0}")]
    Discovery(#[from] serde_json::Error),
    /// A discovery link was refused.
    #[error("{0}")]
    DiscoveryLink(#[from] crate::discovery::DiscoveryError),
    /// Startup failed.
    #[error("{0}")]
    Startup(#[from] StartupError),
    /// The scratch directories could not be prepared.
    #[error("{0}")]
    Scratch(#[from] ScratchStartupError),
}

/// Binds, starts the core and the enabled `modules` in startup order (the listener
/// answers `not-ready` meanwhile), serves until `shutdown` completes, then stops the
/// modules in reverse within `server.shutdown_timeout`.
///
/// # Errors
///
/// Anything that prevents serving; modules started so far are stopped first.
#[expect(
    clippy::too_many_lines,
    reason = "the server's start-up sequence reads as one story"
)]
pub async fn serve(
    loaded: Loaded,
    extra_routes: axum::Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let Loaded {
        core,
        server_folders,
        modules_config,
        registry,
        contributions,
        sections,
        identity: identity_config,
        identity_api,
        manifest,
        blobs_api,
        thumbnails,
        household_modules,
        household_jobs,
        module_packages,
        module_purge,
        household_purge,
        settings,
        exports,
        authz_http,
        objects,
        cors: cors_policy,
        limits,
        web,
        blobs: blobs_config,
        scratch: scratch_config,
        openapi,
        mcp,
        search_config,
        jobs: jobs_config,
        subscriptions,
        kinds,
        search_spaces,
        query_spaces,
        source_types,
        search,
        notify,
        tags,
        egress,
        module_egress,
        beside,
        at_start,
        mcp_catalog,
        schemas,
        ..
    } = loaded;
    if identity_config.legacy_purge_setting {
        tracing::warn!("[identity] household_purge_after_days has no effect and can be removed");
    }
    let order = registry.resolve(&modules_config)?;
    let (table, engines, bundles, manifest_build) = route_table_and_authz(&order, web.shell());
    let discovery = discovery(&core, &order, &mcp, &query_spaces, &source_types)?;
    let listener = tokio::net::TcpListener::bind(core.server.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "stube listening");
    let readiness = Readiness::new();
    let health = Health::new(readiness.clone());
    let metrics = Metrics::new();
    // Requests still running when the shutdown timeout ends are dropped through this.
    let (abort, aborted) = tokio::sync::watch::channel(false);
    let (identity_pages, identity_routes) = page_routes(&web, bundles, manifest_build.id());
    let modules: Vec<&'static str> = order.ids().filter(|id| *id != stube_sdk::CORE_ID).collect();
    let mcp_late = stube_mcp::auth::LateRouter::default();
    let routes = with_mcp(
        app_routes(&health, identity_routes, &openapi, extra_routes),
        &mcp,
        &core,
        &modules,
        &mcp_late,
    );
    let (gateway, routes) = with_gateway_routes(routes);
    // Origin-form requests behind the TLS terminator carry no URI scheme.
    let scheme = if core.public_url.scheme() == "https" {
        axum::http::uri::Scheme::HTTPS
    } else {
        axum::http::uri::Scheme::HTTP
    };
    let routes = routes.layer(axum::Extension(scheme));
    let app = abortable(
        crate::app_with_readiness(discovery, routes, readiness.clone(), &metrics, &cors_policy),
        aborted,
    );
    // Bound before anything runs, so a busy admin port fails cleanly.
    let admin = Admin::bind(&core, &metrics, &health).await?;

    // One shutdown signal for the server, a startup and module starts in progress.
    let signalled = stop_signal(shutdown);
    let server = spawn_server(listener, app, signalled.clone(), readiness.clone());
    let stopped = || stop_waiter(signalled.clone());

    let started = tokio::select! {
        result = startup::start(&core, &health, module_migrations(&order), &blobs_config) => match result {
            Ok(started) => started,
            Err(error) => {
                server.abort();
                Admin::abort(admin);
                health.close_database().await;
                return Err(error.into());
            }
        },
        () = stopped() => {
            tracing::info!("shutdown requested during startup");
            let outcome = finish(server, &abort, core.server.shutdown_timeout).await;
            health.close_database().await;
            Admin::shutdown(admin).await;
            return outcome;
        }
    };

    if let Err(error) = startup::refuse_unread(&started.db, &at_start).await {
        server.abort();
        Admin::abort(admin);
        health.close_database().await;
        return Err(error.into());
    }
    if let Err(error) = stube_search::spaces::ensure_indexes(&started.db, &search_spaces).await {
        server.abort();
        Admin::abort(admin);
        health.close_database().await;
        return Err(StartupError::from(error).into());
    }
    // Before modules start and requests are served: a new subscriber starts at the newest
    // event, so it would never see one that the sequencer reaches first (#2379).
    if let Err(error) = register_subscribers(&started.db, &subscriptions).await {
        server.abort();
        Admin::abort(admin);
        health.close_database().await;
        return Err(StartupError::from(error).into());
    }

    let scratch_modules: Vec<&'static str> = order
        .iter()
        .filter(|(manifest, _)| {
            manifest
                .capabilities
                .iter()
                .any(|capability| capability.name() == Capability::Scratch.name())
        })
        .map(|(manifest, _)| manifest.id)
        .collect();
    let scratch =
        match ScratchRoot::prepare(&scratch_config, &core.server.data_dir, scratch_modules).await {
            Ok(scratch) => scratch,
            Err(error) => {
                server.abort();
                Admin::abort(admin);
                health.close_database().await;
                return Err(error.into());
            }
        };
    let services = shared_services(
        started,
        &registry,
        &modules_config,
        &metrics,
        engines,
        kinds,
        Arc::new(scratch),
        schemas,
        &search_config,
        server_folders,
        egress,
    );
    blobs_api.set(services.blobs.clone());
    crate::thumbnails::start(&thumbnails, &services, &sections).await;
    household_jobs.set(services.db.clone());
    let installer = beside.map(|beside| crate::module_packages::Installer {
        outbound: module_egress,
        beside,
    });
    module_packages.set(services.db.clone(), installer, at_start);
    household_jobs.show_kinds(services.kind_registry.household_visible());
    household_jobs.set_update_record(core.server.update_record_file());
    set_household_modules_api(&household_modules, &services);
    set_module_purge_api(
        &module_purge,
        &household_purge,
        &services,
        &registry,
        &modules_config,
        &contributions,
    );
    settings.set(crate::settings::Api::new(Arc::clone(&services.settings)));
    if let Some(api) = &services.exports {
        exports.set(api.clone());
    }
    objects.set(services.objects.clone());
    search.set(Arc::clone(&services.search));
    tags.set(Arc::new(Taggable {
        objects: services.objects.clone(),
        search: search.clone(),
    }));
    notify.set(
        Arc::new(ObjectCatalog(services.objects.clone())),
        services.db.clone(),
        stube_notify::Catalog::from_contributions(&contributions),
    );
    manifest.start(services.db.clone(), manifest_build);
    let mut started = Vec::new();
    let snapshot_contexts = Arc::new(OnceLock::new());
    let identity = (&core, &identity_config, (&identity_pages, &identity_api));
    let mcp_late_ref = mcp
        .enabled
        .then_some((&mcp, &mcp_late, modules.as_slice(), &mcp_catalog));
    let starting = start_identity_and_modules(
        &order,
        &sections,
        &services,
        identity,
        (&table, &gateway, &limits),
        mcp_late_ref,
        ModuleStartupState {
            contributions: &contributions,
            snapshot_contexts: Arc::clone(&snapshot_contexts),
            started: &mut started,
        },
    );
    let start_result = tokio::select! {
        result = starting => result,
        () = stopped() => {
            tracing::info!("shutdown requested while modules were starting");
            Ok(None)
        }
    };
    let identity = match start_result {
        Ok(identity) => identity,
        Err(error) => {
            stop_modules(&started).await;
            server.abort();
            Admin::abort(admin);
            services.db.pool().close().await;
            return Err(error.into());
        }
    };
    if let Some((identity, _)) = &identity {
        authz_http.set(
            stube_authz::http::Api::new(Arc::clone(&services.authz_engine))
                .with_objects(Arc::new(ObjectCatalog(services.objects.clone())))
                .with_events(Arc::new(ModuleEvents::new(
                    stube_sdk::CORE_ID,
                    Arc::clone(&services.event_types),
                )))
                .with_public_url(core.public_url.as_str().trim_end_matches('/').to_owned())
                .with_db(services.db.clone())
                .with_link_issuer(identity.link_token_issuer()),
        );
    }
    let sweepers = stube_gateway::Sweepers::spawn(&services.db);
    let actions = crate::actions::Actions {
        db: services.db.clone(),
        kinds: Arc::clone(&services.kind_registry),
        contributions: Arc::clone(&contributions),
        contexts: snapshot_contexts.get().cloned().unwrap_or_default(),
        comparison_stores: Arc::clone(&services.comparison_stores),
    };
    let snapshot_pager = Arc::new(ContributionSnapshotPager {
        contributions: Arc::clone(&contributions),
        contexts: snapshot_contexts,
    });
    let backfill = stube_jobs::backfill::BackfillWorker::new(
        services.db.clone(),
        subscriptions.iter().cloned(),
        contributions
            .get::<Box<dyn stube_sdk::SnapshotSource>>()
            .map(|(module, source)| (module.to_owned(), source.event_type_prefix().to_owned())),
        subscriptions.default_off_modules().map(str::to_owned),
        snapshot_pager,
    );
    let mut runtime_kinds = (*services.kind_registry).clone();
    runtime_kinds.register(stube_sdk::CORE_ID, backfill.kind());
    runtime_kinds.run_actions(Arc::new(actions));
    let runtime_kinds = Arc::new(runtime_kinds);
    // The job and event loops (D5, D11): every queue configured `run_in = "serve"`.
    let jobs = stube_jobs::runtime::Runtime::start(
        services.db.clone(),
        &runtime_kinds,
        subscriptions,
        &services.metrics,
        &jobs_config,
        &stube_jobs::runtime::Role::Server,
    );
    if !*signalled.borrow() {
        readiness.set_ready();
        tracing::info!("stube ready");
    }

    stopped().await;
    // Before the pool closes: stop claiming, cancel the handlers, and hand what is still
    // running back to `pending` within the configured grace (D5).
    jobs.shutdown(jobs_config.shutdown_grace).await;
    let outcome = finish(server, &abort, core.server.shutdown_timeout).await;
    stop_modules(&started).await;
    drop((identity, sweepers));
    services.db.pool().close().await;
    // Last: probes and scrapes keep working while the public listener drains.
    Admin::shutdown(admin).await;
    outcome
}

async fn register_subscribers(
    db: &stube_db::Db,
    subscriptions: &stube_jobs::subscriptions::Subscriptions,
) -> Result<(), stube_db::DbError> {
    let mut tx = db.instance_tx().await?;
    stube_jobs::subscriptions::register_subscriptions(&mut tx, subscriptions).await?;
    tx.commit().await
}

/// The object resolver service for the share routes.
struct ObjectCatalog(crate::objects::Api);

/// What people can put tags on.
struct Taggable {
    objects: crate::objects::Api,
    search: stube_search::ApiHandle,
}

impl stube_tags::Objects for Taggable {
    fn openable<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        ids: &'a [stube_sdk::GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<(stube_sdk::GlobalId, Value)>, stube_sdk::Problem>>
    {
        Box::pin(async move {
            let open = self.objects.openable(&self.search, principal, ids).await?;
            summaries_as_json(open)
        })
    }

    fn original_type(&self, type_name: &str) -> Option<&'static str> {
        self.objects.original_type(type_name)
    }

    fn originals<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        ids: &'a [stube_sdk::GlobalId],
    ) -> stube_tags::Pairs<'a> {
        Box::pin(self.objects.originals(principal, ids))
    }

    fn made_from<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        originals: &'a [stube_sdk::GlobalId],
    ) -> stube_tags::Pairs<'a> {
        Box::pin(self.objects.made_from(principal, originals))
    }
}

/// Each summary as `SummaryDto` JSON, with the ID of its object.
fn summaries_as_json(
    summaries: Vec<stube_sdk::ObjectSummary>,
) -> Result<Vec<(stube_sdk::GlobalId, Value)>, stube_sdk::Problem> {
    let json = |summary: stube_sdk::ObjectSummary| {
        let id = summary.id.clone();
        serde_json::to_value(crate::objects::SummaryDto::from(summary))
            .map(|summary| (id, summary))
            .map_err(|error| stube_sdk::Problem::internal(&error))
    };
    summaries.into_iter().map(json).collect()
}

/// The names in the questions of the MCP host.
struct QuestionNames {
    objects: ObjectCatalog,
    households: stube_identity::household::HouseholdStore,
    accounts: stube_identity::accounts::Accounts,
}

impl stube_mcp::confirm::Names for QuestionNames {
    fn resolve<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        ids: &'a [stube_sdk::GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::ObjectSummary>, stube_sdk::Problem>> {
        stube_authz::shares::ShareObjects::resolve(&self.objects, principal, ids)
    }

    /// Every member may read the household's list of members, also a guest.
    fn member<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        account: stube_sdk::AccountId,
    ) -> stube_sdk::BoxFuture<'a, Option<stube_mcp::confirm::Member>> {
        Box::pin(async move {
            let member = self.households.member(principal.household_id()?, account);
            match member.await {
                Ok(member) => member.map(|member| stube_mcp::confirm::Member {
                    name: member.display_name,
                    guest: member.role == stube_sdk::Role::Guest,
                }),
                Err(error) => {
                    tracing::warn!(%error, "an MCP confirmation shows an ID instead of a name");
                    None
                }
            }
        })
    }

    fn language<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
    ) -> stube_sdk::BoxFuture<'a, Option<String>> {
        Box::pin(async move {
            match self.accounts.get(principal.account_id()?).await {
                Ok(account) => account?.language.tag().map(str::to_owned),
                Err(error) => {
                    tracing::warn!(%error, "an MCP refusal names its choice in both languages");
                    None
                }
            }
        })
    }
}

impl stube_authz::shares::ShareObjects for ObjectCatalog {
    fn resolve<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        ids: &'a [stube_sdk::GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<stube_sdk::ObjectSummary>, stube_sdk::Problem>> {
        Box::pin(async move {
            let (summaries, _) = self.0.resolve_summaries(principal, ids).await?;
            Ok(summaries)
        })
    }
}

impl stube_notify::http::Subjects for ObjectCatalog {
    fn summaries<'a>(
        &'a self,
        principal: &'a stube_sdk::Principal,
        ids: &'a [stube_sdk::GlobalId],
    ) -> stube_sdk::BoxFuture<'a, Result<Vec<(stube_sdk::GlobalId, Value)>, stube_sdk::Problem>>
    {
        Box::pin(async move {
            let (summaries, _) = self.0.resolve_summaries(principal, ids).await?;
            summaries_as_json(summaries)
        })
    }
}

struct ContributionSnapshotPager {
    contributions: Arc<AllContributions>,
    contexts: Arc<OnceLock<BTreeMap<&'static str, ModuleCtx>>>,
}

impl stube_jobs::backfill::SnapshotPager for ContributionSnapshotPager {
    fn page<'a>(
        &'a self,
        module: &'a str,
        prefix: &'a str,
        tx: &'a mut stube_sdk::HouseholdTx,
        after: Option<&'a str>,
        limit: u32,
    ) -> stube_sdk::BoxFuture<'a, Result<stube_sdk::SnapshotPage, stube_sdk::Problem>> {
        Box::pin(async move {
            let source = self
                .contributions
                .get::<Box<dyn stube_sdk::SnapshotSource>>()
                .find(|(owner, source)| *owner == module && source.event_type_prefix() == prefix)
                .map(|(_, source)| source)
                .ok_or_else(|| stube_sdk::Problem::core(stube_sdk::CoreProblem::NotReady))?;
            let context = self
                .contexts
                .get()
                .and_then(|contexts| contexts.get(module))
                .ok_or_else(|| stube_sdk::Problem::core(stube_sdk::CoreProblem::NotReady))?;
            source.page(context, tx, after, limit).await
        })
    }
}

/// Fills the household-module routes' handle with the store, the module list and the core's
/// event service.
fn set_household_modules_api(
    handle: &crate::household_modules::ApiHandle,
    services: &SharedServices,
) {
    handle.set(crate::household_modules::Api::new(
        Arc::clone(&services.household_modules_store),
        services.modules.clone(),
        Arc::new(ModuleEvents::new(
            stube_sdk::CORE_ID,
            Arc::clone(&services.event_types),
        )),
    ));
}

/// Fills the module purge route's and job's handle, and the household purge job's.
fn set_module_purge_api(
    handle: &crate::module_purge::ApiHandle,
    household_purge: &crate::household_purge_job::ApiHandle,
    services: &SharedServices,
    registry: &Registry,
    modules_config: &ModulesConfig,
    contributions: &Arc<AllContributions>,
) {
    let _ = household_purge.set(crate::household_purge_job::Api::new(
        services.db.clone(),
        services.blobs.clone(),
        Arc::clone(contributions),
        services.export_contexts.clone(),
    ));
    // A module the instance disables is not started, so a purge hook of it cannot run.
    let hooks_out_of_reach = registry
        .manifests()
        .iter()
        .map(|manifest| manifest.id)
        .filter(|id| {
            !modules_config.is_enabled(id)
                && registry.contributes::<Box<dyn stube_sdk::PurgeHook>>(id)
        })
        .collect();
    handle.set(crate::module_purge::Api::new(
        services.db.clone(),
        Arc::clone(&services.household_modules_store),
        Arc::new(stube_jobs::ModuleJobs::new(
            stube_sdk::CORE_ID,
            Arc::clone(&services.kind_registry),
        )),
        Arc::new(ModuleEvents::new(
            stube_sdk::CORE_ID,
            Arc::clone(&services.event_types),
        )),
        Arc::clone(contributions),
        services.export_contexts.clone(),
        hooks_out_of_reach,
    ));
}

/// Resolves once the shutdown signal turns true.
async fn stop_waiter(mut signalled: tokio::sync::watch::Receiver<bool>) {
    let _ = signalled.wait_for(|stop| *stop).await;
}

/// A receiver that turns true once `shutdown` completes.
fn stop_signal(
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> tokio::sync::watch::Receiver<bool> {
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown.await;
        let _ = stop.send(true);
    });
    stopped
}

/// Serves `app` on `listener` until `stopped` turns true, recording each
/// client's address (the pages throttle by it).
fn spawn_server(
    listener: tokio::net::TcpListener,
    app: axum::Router,
    mut stopped: tokio::sync::watch::Receiver<bool>,
    readiness: Readiness,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    tokio::spawn(
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = stopped.wait_for(|stop| *stop).await;
            readiness.set_stopping();
        })
        .into_future(),
    )
}

struct ModuleStartupState<'module, 'run> {
    contributions: &'run AllContributions,
    snapshot_contexts: Arc<OnceLock<BTreeMap<&'static str, ModuleCtx>>>,
    started: &'run mut Vec<(&'static str, &'module dyn Module)>,
}

/// Stores the recurring jobs the core and the enabled modules declare, so the schedule
/// loop finds them due.
async fn register_recurring_jobs(
    services: &SharedServices,
    contributions: &AllContributions,
) -> Result<(), StartupError> {
    // Collected first: a lazy iterator held across the await makes this future not `Send`.
    let declared: Vec<_> = contributions
        .get::<stube_sdk::jobs::RecurringJob>()
        .collect();
    stube_jobs::schedule::upsert_declared(&services.db, &services.kind_registry, declared).await?;
    Ok(())
}

/// The audit of tool calls, with its background flusher running.
fn tool_audit(services: &SharedServices) -> Arc<stube_mcp::audit::Audit> {
    let audit = Arc::new(stube_mcp::audit::Audit::new(
        Arc::new(stube_mcp::audit::PgAuditStore::new(services.db.clone())),
        services.sealer.as_ref(),
    ));
    // Throttled and scope-denied calls become rows once their minute closes.
    stube_mcp::audit::Audit::spawn_flusher(&audit);
    audit
}

/// Asks the person before a destructive tool runs, and cleans up used answers.
fn tool_confirmation(services: &SharedServices) -> Arc<stube_mcp::confirm::Confirm> {
    let confirm = Arc::new(stube_mcp::confirm::Confirm::new(
        Arc::clone(&services.sealer),
        Arc::new(stube_mcp::confirm::PgNonces::new(services.db.clone())),
        Arc::new(stube_mcp::approvals::PgApprovals::new(services.db.clone())),
        Arc::new(QuestionNames {
            objects: ObjectCatalog(services.objects.clone()),
            households: stube_identity::household::HouseholdStore::new(services.db.clone()),
            accounts: stube_identity::accounts::Accounts::new(services.db.clone()),
        }),
    ));
    stube_mcp::confirm::Confirm::spawn_sweeper(&confirm, services.db.clone());
    confirm
}

/// The scopes the MCP challenge names: read scopes only, as its authorization spec asks.
fn challenge_scopes(modules: &[&str]) -> Vec<String> {
    let mut scopes = vec!["core:read".to_owned()];
    scopes.extend(
        modules
            .iter()
            .filter(|module| **module != stube_sdk::CORE_ID)
            .map(|module| format!("{module}:read")),
    );
    scopes
}

/// Starts identity, then the modules of `order` (recording each in
/// `started`), registers the declared recurring jobs, and checks that module metric names are unique; `Some`
/// identity and the web session sweeper, which the caller keeps until
/// shutdown (dropping them stops their background work).
async fn start_identity_and_modules<'a>(
    order: &'a stube_sdk::StartupOrder<'a>,
    sections: &BTreeMap<&'static str, Value>,
    services: &SharedServices,
    (core, identity_config, (identity_pages, identity_api)): (
        &CoreConfig,
        &stube_identity::IdentityConfig,
        (&LateRouter, &stube_identity::api::ApiHandle),
    ),
    (table, gateway, limits): (
        &stube_gateway::RouteTable,
        &LateRouter,
        &stube_gateway::RateLimits,
    ),
    mcp: Option<(
        &stube_mcp::config::McpConfig,
        &stube_mcp::auth::LateRouter,
        &[&'static str],
        &McpCatalog,
    )>,
    startup_state: ModuleStartupState<'a, '_>,
) -> Result<Option<(stube_identity::Identity, stube_web::WebSessionSweeper)>, StartupError> {
    let (identity, bff) = start_identity(
        services,
        core,
        identity_config,
        identity_pages,
        order,
        startup_state.contributions,
    )
    .await?;
    identity_api.set(identity.api_services());
    let approvals = Arc::new(stube_mcp::approvals::Cache::new(Arc::new(
        stube_mcp::approvals::PgApprovals::new(services.db.clone()),
    )));
    if let Some((_, _, _, catalog)) = mcp {
        // Without it no consent grant records an approval, and `/mcp` answers every
        // token with 401. Approvals are read live, never through the request path's cache,
        // which only learns that one changed.
        identity.set_consent_extensions(vec![Arc::new(
            stube_mcp::consent::Consent::for_catalog(
                catalog,
                Arc::new(stube_mcp::approvals::PgApprovals::new(services.db.clone())),
            )
            .with_area_names(module_names(startup_state.contributions))
            .with_events(Arc::new(ModuleEvents::new(
                stube_sdk::CORE_ID,
                Arc::clone(&services.event_types),
            )))
            .with_cache(Arc::clone(&approvals)),
        )]);
    }
    let sweeper = stube_web::WebSessionSweeper::spawn(&bff);
    let contexts = start_modules(order, sections, services, startup_state.started).await?;
    register_recurring_jobs(services, startup_state.contributions).await?;
    startup_state
        .snapshot_contexts
        .get_or_init(|| contexts.clone());
    metric_names_unique(&services.metrics)?;
    // Every route's owner was started: the table holds only enabled modules' routes.
    let verifiers = crate::verifiers::verifiers(
        identity.token_verifier(stube_identity::tokens::verify::Resource::Api),
        identity.app_password_verifier(),
    )?
    .with_web_session(
        Arc::new(stube_web::WebSessions::new(bff)),
        core.public_url.origin().ascii_serialization(),
    )?;
    let binding = stube_gateway::HouseholdBinding::new(
        services.db.clone(),
        Arc::clone(&services.household_modules),
    );
    let idempotency: Arc<dyn stube_sdk::Idempotency> = Arc::new(stube_gateway::PgIdempotency::new(
        services.db.clone(),
        Arc::clone(&services.sealer),
    )?);
    gateway.set(table.router(
        &|owner| contexts[owner].clone(),
        &verifiers,
        &binding,
        limits,
        &idempotency,
    ));
    if let Some((config, late, modules, catalog)) = mcp {
        let origin = core.public_url.origin().ascii_serialization();
        let verifier = identity.token_verifier(stube_identity::tokens::verify::Resource::Mcp);
        let state = stube_mcp::auth::AuthState::new(
            Arc::clone(&verifier),
            Arc::new(binding),
            &challenge_scopes(modules),
            &origin,
            Arc::new(stube_mcp::limits::KeyedLimit::new(
                config.rate_limit.requests_per_minute,
                config.rate_limit.tool_call_burst,
            )),
            approvals,
        );
        let audit = tool_audit(services);
        let dispatch = crate::mcp_dispatch::McpDispatch::new(order.handles(), services);
        // The gateway's per-IP limits first: they must run before any credential work.
        late.set(stube_gateway::ip_limited(
            stube_mcp::auth::with_auth(
                stube_mcp::endpoint::router(
                    config,
                    &origin,
                    Arc::clone(catalog),
                    Arc::new(stube_mcp::catalog::Enablement::new(Arc::clone(
                        &services.household_modules,
                    ))),
                    Arc::new(dispatch),
                    Arc::clone(&audit),
                )
                .layer(axum::Extension(idempotency))
                .layer(axum::Extension(tool_confirmation(services))),
                state,
            ),
            limits.clone(),
            verifier,
        ));
    }
    Ok(Some((identity, sweeper)))
}

/// The gateway's rate limits of `config`, telling client IPs by identity's rule over
/// `[server] trusted_proxies` and `identity.forwarded_header`, so the gateway and
/// identity's throttles count a client the same way.
fn rate_limits(
    config: &stube_gateway::RateLimitConfig,
    core: &CoreConfig,
    identity: &stube_identity::IdentityConfig,
) -> stube_gateway::RateLimits {
    let client_ip = stube_identity::authn::ip::ClientIpConfig::new(
        core.server.trusted_proxies.clone(),
        identity.forwarded_header,
    );
    stube_gateway::RateLimits::new(
        config,
        Arc::new(move |extensions, headers| client_ip.resolve(extensions, headers)),
    )
}

/// The route table, the engines (authorization over the declarations, the declared
/// event types and the contributions the content service reads), the web bundles and
/// the UI manifest (with `shell`) of `order`'s contributions; logs undeclared
/// capabilities and bundle warnings.
fn route_table_and_authz(
    order: &stube_sdk::StartupOrder<'_>,
    shell: &stube_web::Shell,
) -> (
    stube_gateway::RouteTable,
    Engines,
    stube_web::Bundles,
    stube_web::manifest::ManifestBuild,
) {
    let collected = contributions::collect(order, &validators())
        .unwrap_or_else(|_| unreachable!("`load` validated the same modules and configuration"));
    for warning in &collected.warnings {
        tracing::warn!(%warning, "undeclared capability");
    }
    for refused in &collected.refused {
        tracing::warn!(
            module = refused.module,
            reason = refused.reason,
            "background activity provider left out"
        );
    }
    for warning in stube_web::bundle_warnings(&collected.contributions) {
        tracing::warn!(%warning, "web bundle");
    }
    let bundles = stube_web::Bundles::from_contributions(&collected.contributions);
    let table = stube_gateway::RouteTable::build(&collected.contributions)
        .unwrap_or_else(|_| unreachable!("`load` built the same route table"));
    let authz = crate::ctx::authz_engine(&collected.contributions)
        .unwrap_or_else(|_| unreachable!("`load` compiled the same authorization schema"));
    let versions = order
        .iter()
        .map(|(manifest, _)| (manifest.id, manifest.version))
        .filter(|(id, _)| *id != stube_sdk::CORE_ID)
        .collect();
    let manifest_modules = stube_web::manifest::ManifestModule::from_contributions(
        &collected.contributions,
        &versions,
    );
    // The core provides `notify`. No Web Push or semantic search exists yet.
    let mut features = stube_web::manifest::Features::default();
    features.notifications = true;
    let manifest = stube_web::manifest::ManifestBuild::new(shell, manifest_modules, features);
    let event_types = stube_jobs::events::EventTypes::from_contributions(&collected.contributions);
    let contributions = Arc::new(collected.contributions);
    (
        table,
        Engines {
            authz,
            event_types,
            contributions,
        },
        bundles,
        manifest,
    )
}

/// The routes around the gateway's: health and readiness, identity's pages, the served
/// `OpenAPI` document and the caller's extra routes.
fn app_routes(
    health: &Arc<Health>,
    identity: axum::Router,
    openapi: &str,
    extra: axum::Router,
) -> axum::Router {
    health
        .routes()
        .merge(identity)
        .merge(crate::openapi_route(openapi.to_owned()))
        .merge(extra)
}

/// `routes` with the gateway behind them, mounted before startup (handlers need their
/// module's context) and filled in by [`start_identity_and_modules`]. As a fallback, so
/// the gateway's router alone matches its paths (an outer match would capture each
/// path parameter twice); its responses carry the matched template for the outer
/// layers. Before startup completes, the paths the readiness gate lets through
/// (`/metrics`) are `404 not-found`.
fn with_gateway_routes(routes: axum::Router) -> (LateRouter, axum::Router) {
    let gateway = LateRouter::answering(stube_sdk::problem::CoreProblem::NotFound);
    let routes = routes.fallback_service(gateway.clone());
    (gateway, routes)
}

/// The discovery document, with the links identity contributes.
fn discovery(
    core: &CoreConfig,
    order: &stube_sdk::StartupOrder<'_>,
    mcp: &stube_mcp::config::McpConfig,
    query_spaces: &[stube_sdk::search::EmbeddingSpace],
    source_types: &[String],
) -> Result<Discovery, ServeError> {
    let mut builder = Discovery::builder(core.public_url.clone(), order);
    for (name, url) in stube_identity::oauth::metadata::discovery_links(&core.public_url) {
        builder = builder.link(name, &url)?;
    }
    if mcp.enabled {
        builder = builder.capability("mcp", serde_json::json!({"endpoint": "/mcp"}))?;
    }
    builder = builder.capability(
        "search",
        crate::discovery::search_capability(
            &stube_search::language::LANGUAGES,
            query_spaces,
            source_types,
        ),
    )?;
    builder = builder.capability(
        "notifications",
        serde_json::json!({"href": "/api/v1/notifications"}),
    )?;
    Ok(builder.build()?)
}

/// The page routes outside the `/api` route table: identity's pages and the web
/// desktop's backend-for-frontend, mounted before startup (they need the database)
/// and filled in by [`start_identity`], and the web
/// shell and the modules' web bundles, which serve code, not data, and need nothing.
fn page_routes(
    web: &stube_web::Web,
    bundles: stube_web::Bundles,
    build: &str,
) -> (LateRouter, axum::Router) {
    let pages = LateRouter::default();
    let link_entry = stube_web::Web::link_entry_router(bundles.clone(), build);
    let mut routes = web.router(bundles).merge(link_entry);
    for path in stube_identity::PAGE_PATHS
        .iter()
        .chain(&stube_web::BFF_PATHS)
    {
        routes = routes.route_service(path, pages.clone());
    }
    (pages, routes)
}

/// What each module is called in the languages other than English that it names.
fn module_names(contributions: &AllContributions) -> stube_identity::pages::ModuleNames {
    contributions
        .get::<stube_sdk::surface::ClientSurface>()
        .filter_map(|(module, surface)| {
            let names = &surface.nav.as_ref()?.names;
            let names = names
                .iter()
                .map(|(language, name)| ((*language).to_owned(), (*name).to_owned()))
                .collect();
            Some((module.to_owned(), names))
        })
        .collect()
}

/// The modules of `order` that a device's own apps can use, by their protocols.
fn device_apps(
    order: &stube_sdk::StartupOrder<'_>,
    contributions: &AllContributions,
    module_names: &stube_identity::pages::ModuleNames,
) -> Vec<stube_identity::device_setup::DeviceApp> {
    use stube_identity::device_setup::{DeviceApp, Protocol};

    order
        .iter()
        .filter_map(|(manifest, _)| {
            let protocol = manifest.protocols.iter().find_map(|p| Protocol::named(p))?;
            let name = contributions
                .get::<stube_sdk::surface::ClientSurface>()
                .find(|(module, _)| *module == manifest.id)
                .and_then(|(_, surface)| surface.nav.as_ref())
                .map_or(manifest.id, |nav| nav.name);
            let mut app = DeviceApp::new(manifest.id, name, protocol);
            app.names = module_names.get(manifest.id).cloned().unwrap_or_default();
            let found = contributions
                .get::<stube_sdk::WellKnownClaim>()
                .any(|(module, claim)| {
                    module == manifest.id && manifest.protocols.contains(&claim.name())
                });
            Some(if found { app } else { app.at_its_own_address() })
        })
        .collect()
}

/// Starts identity on the migrated database and fills its page routes and the
/// backend-for-frontend's; returns identity and the BFF's services, whose web
/// sessions the gateway authenticates with.
async fn start_identity(
    services: &SharedServices,
    core: &CoreConfig,
    config: &stube_identity::IdentityConfig,
    pages: &LateRouter,
    order: &stube_sdk::StartupOrder<'_>,
    contributions: &AllContributions,
) -> Result<(stube_identity::Identity, stube_web::BffServices), StartupError> {
    let mut server =
        stube_identity::ServerSettings::new(core.public_url.clone(), core.server.data_dir.clone());
    server
        .trusted_proxies
        .clone_from(&core.server.trusted_proxies);
    server.modules = order
        .ids()
        .filter(|id| *id != "core")
        .map(str::to_owned)
        .collect();
    let modules = server.modules.iter().cloned().collect();
    server.household_modules = Some(Arc::clone(&services.household_modules));
    server.module_names = module_names(contributions);
    server.device_apps = device_apps(order, contributions, &server.module_names);
    let clock = Arc::new(stube_identity::clock::SystemClock);
    let identity = stube_identity::Identity::start(
        services.db.clone(),
        Arc::clone(&services.sealer),
        config,
        server,
        clock.clone(),
    )
    .await?;
    identity.attach_link_lookup(Arc::new(stube_authz::links::LinkStore::new(
        services.db.clone(),
        services.authz_engine.schema_arc(),
    )));
    let bff = stube_web::BffServices::new(
        services.db.clone(),
        Arc::clone(&services.sealer),
        identity.web_token_service(),
        core.public_url.clone(),
        modules,
        clock,
        identity.token_verifier(stube_identity::tokens::verify::Resource::Api),
    );
    pages.set(
        identity
            .protocol_router()
            .merge(stube_web::bff_router(bff.clone())),
    );
    Ok((identity, bff))
}

/// A router mounted before startup and filled in once its services exist;
/// answers `unset` until then (503 by default; the readiness gate normally answers
/// first).
#[derive(Clone)]
struct LateRouter {
    router: Arc<OnceLock<axum::Router>>,
    unset: stube_sdk::problem::CoreProblem,
}

impl Default for LateRouter {
    fn default() -> Self {
        Self::answering(stube_sdk::problem::CoreProblem::NotReady)
    }
}

impl LateRouter {
    fn answering(unset: stube_sdk::problem::CoreProblem) -> Self {
        Self {
            router: Arc::default(),
            unset,
        }
    }

    fn set(&self, router: axum::Router) {
        let _ = self.router.set(router);
    }
}

impl tower::Service<axum::extract::Request> for LateRouter {
    type Response = axum::response::Response;
    type Error = std::convert::Infallible;
    type Future = stube_sdk::BoxFuture<'static, Result<Self::Response, Self::Error>>;

    fn poll_ready(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: axum::extract::Request) -> Self::Future {
        let (router, unset) = (self.router.get().cloned(), self.unset);
        // The outer router matched its own template; the inner one matches again and
        // would append its template to a `MatchedPath` already there.
        let mut request = request;
        request
            .extensions_mut()
            .remove::<axum::extract::MatchedPath>();
        Box::pin(async move {
            match router {
                Some(router) => tower::ServiceExt::oneshot(router, request).await,
                None => Ok(axum::response::IntoResponse::into_response(
                    stube_sdk::problem::Problem::core(unset),
                )),
            }
        })
    }
}

/// The admin listener: `/metrics`, `/healthz` and `/readyz` from the start, without the
/// readiness gate.
pub(crate) struct Admin {
    stop: tokio::sync::watch::Sender<bool>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Admin {
    /// Binds and serves it, unless `observability.admin_enabled` is off.
    pub(crate) async fn bind(
        core: &CoreConfig,
        metrics: &Arc<Metrics>,
        health: &Arc<Health>,
    ) -> std::io::Result<Option<Self>> {
        if !core.observability.admin_enabled {
            return Ok(None);
        }
        let listener = tokio::net::TcpListener::bind(core.observability.admin_listen).await?;
        tracing::info!(addr = %listener.local_addr()?, "admin listening");
        let router = crate::with_problem_handling(metrics.admin_routes(health));
        let (stop, mut stopped) = tokio::sync::watch::channel(false);
        let task = tokio::spawn(
            axum::serve(listener, router)
                .with_graceful_shutdown(async move {
                    let _ = stopped.wait_for(|stop| *stop).await;
                })
                .into_future(),
        );
        Ok(Some(Self { stop, task }))
    }

    /// Stops it gracefully and waits for it.
    pub(crate) async fn shutdown(admin: Option<Self>) {
        if let Some(admin) = admin {
            let _ = admin.stop.send(true);
            let _ = admin.task.await;
        }
    }

    /// Stops it at once.
    fn abort(admin: Option<Self>) {
        if let Some(admin) = admin {
            admin.task.abort();
        }
    }
}

/// The migrations of every enabled module, in startup order.
fn module_migrations(order: &stube_sdk::StartupOrder<'_>) -> Vec<MigrationSource> {
    order
        .iter()
        .filter(|(manifest, _)| manifest.id != stube_sdk::CORE_ID)
        .map(|(manifest, module)| MigrationSource::module(manifest.id, module.migrations()))
        .collect()
}

/// Fails when two registrations expose the same metric name.
fn metric_names_unique(metrics: &SharedMetrics) -> Result<(), StartupError> {
    let collisions = metrics.collisions();
    if collisions.is_empty() {
        Ok(())
    } else {
        Err(StartupError::MetricCollision(collisions))
    }
}

/// Drops a request's handler (cancelling it) and answers `not-ready` once `aborted`
/// turns true: axum runs connections in their own tasks, which aborting the accept loop
/// does not cancel.
fn abortable(app: axum::Router, aborted: tokio::sync::watch::Receiver<bool>) -> axum::Router {
    app.layer(axum::middleware::from_fn(
        move |request, next: axum::middleware::Next| {
            let mut aborted = aborted.clone();
            async move {
                tokio::select! {
                    response = next.run(request) => response,
                    () = async { let _ = aborted.wait_for(|abort| *abort).await; } => {
                        axum::response::IntoResponse::into_response(
                            stube_sdk::Problem::core(stube_sdk::CoreProblem::NotReady),
                        )
                    }
                }
            }
        },
    ))
}

/// Waits for the server to finish its in-flight requests, for at most `timeout`; then
/// drops the requests still running.
async fn finish(
    mut server: tokio::task::JoinHandle<std::io::Result<()>>,
    abort: &tokio::sync::watch::Sender<bool>,
    timeout: Duration,
) -> Result<(), ServeError> {
    let joined = if let Ok(joined) = tokio::time::timeout(timeout, &mut server).await {
        joined
    } else {
        tracing::warn!(
            ?timeout,
            "shutdown timeout reached; dropping remaining requests"
        );
        let _ = abort.send(true);
        // Dropped handlers answer at once; the accept loop then ends.
        server.await
    };
    joined.map_err(std::io::Error::other)??;
    Ok(())
}

/// Starts the modules of `order` one after another, recording each started one in
/// `started` (so a caller that gives up can still stop them).
async fn start_modules<'a>(
    order: &'a stube_sdk::StartupOrder<'a>,
    sections: &BTreeMap<&'static str, Value>,
    services: &SharedServices,
    started: &mut Vec<(&'static str, &'a dyn Module)>,
) -> Result<BTreeMap<&'static str, ModuleCtx>, StartupError> {
    let mut contexts = BTreeMap::new();
    for (manifest, module) in order.iter() {
        let ctx = start_module(manifest, module, sections, services).await?;
        contexts.insert(manifest.id, ctx);
        started.push((manifest.id, module));
    }
    Ok(contexts)
}

async fn start_module(
    manifest: &Manifest,
    module: &dyn Module,
    sections: &BTreeMap<&'static str, Value>,
    services: &SharedServices,
) -> Result<ModuleCtx, StartupError> {
    let section = sections.get(manifest.id).cloned().unwrap_or(Value::Null);
    let ctx = crate::ctx::module_ctx(manifest, section, services)?;
    services.objects.register(&ctx);
    services.search.register_context(&ctx);
    services.export_contexts.register(&ctx);
    module
        .start(ctx.clone())
        .await
        .map_err(|error| StartupError::ModuleStart(manifest.id, error))?;
    tracing::info!(module = manifest.id, "module started");
    Ok(ctx)
}

/// Stops `started` in reverse start order.
async fn stop_modules(started: &[(&'static str, &dyn Module)]) {
    for (id, module) in started.iter().rev() {
        module.stop().await;
        tracing::info!(module = id, "module stopped");
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use tempfile::TempDir;

    use super::*;

    fn sources(dir: &TempDir, toml: &str) -> Sources {
        std::fs::write(dir.path().join("stube.toml"), toml).unwrap();
        Sources {
            config_arg: None,
            env: BTreeMap::from([(
                "STUBE_DATABASE__URL".into(),
                "postgres://stube@localhost/stube".into(),
            )]),
            cwd: dir.path().to_path_buf(),
        }
    }

    #[test]
    fn malformed_deny_range_stops_the_start() {
        let dir = TempDir::new().unwrap();
        let error = load(
            &sources(&dir, "[http_outbound]\ndeny = [\"not-a-network\"]\n"),
            Vec::new(),
        )
        .unwrap_err();
        let text = error.to_string();
        assert!(text.contains("http_outbound.deny"), "{text}");
    }

    #[test]
    fn malformed_deny_range_in_environment_stops_the_start() {
        let value = "do-not-repeat-this-network";
        for (key, field) in [
            ("STUBE_HTTP_OUTBOUND__DENY", "http_outbound.deny"),
            ("STUBE_IDENTITY__EGRESS_DENY", "identity.egress_deny"),
        ] {
            let dir = TempDir::new().unwrap();
            let mut env = BTreeMap::from([(
                "STUBE_DATABASE__URL".into(),
                "postgres://stube@localhost/stube".into(),
            )]);
            env.insert(key.into(), value.into());
            let sources = Sources {
                config_arg: None,
                env,
                cwd: dir.path().to_path_buf(),
            };
            let text = load(&sources, Vec::new()).unwrap_err().to_string();
            assert!(text.contains(field), "{key}: {text}");
            assert!(
                text.contains("expected a JSON array of networks"),
                "{key}: {text}"
            );
            assert!(!text.contains(value), "{key}: {text}");
        }
    }

    #[test]
    fn no_deny_variables_still_refuse_builtin_ranges() {
        let dir = TempDir::new().unwrap();
        let loaded = load(&sources(&dir, ""), Vec::new()).unwrap();
        let urls = [
            "https://10.0.0.1/",
            "https://127.0.0.1/",
            "https://169.254.169.254/",
            "https://100.64.0.1/",
            "https://192.168.1.1/",
            "https://[::1]/",
            "https://[fe80::1]/",
        ];
        for url in urls {
            assert_eq!(
                loaded.egress.check(url),
                Err(stube_sdk::EgressError::DestinationNotAllowed(
                    stube_sdk::Reason::Address
                )),
                "{url}"
            );
        }
        // The own-interface rule is proved with fixed addresses in
        // `stube_egress::address::tests::own_global_ipv6_64_neighbour_is_refused`.
    }

    #[test]
    fn identity_deny_list_counts_too() {
        let dir = TempDir::new().unwrap();
        let loaded = load(
            &sources(&dir, "[identity]\negress_deny = [\"8.8.8.0/24\"]\n"),
            Vec::new(),
        )
        .unwrap();
        assert_eq!(
            loaded.egress.check("https://8.8.8.8/"),
            Err(stube_sdk::EgressError::DestinationNotAllowed(
                stube_sdk::Reason::Address
            ))
        );
        assert!(loaded.egress.check("https://9.9.9.9/").is_ok());
    }
}
