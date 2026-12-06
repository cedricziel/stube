//! The server's life (design D11): load and validate the configuration of the core and
//! every compiled-in module, then bind, start, serve and stop.

use std::collections::BTreeMap;
use std::fmt;
use std::future::{Future, IntoFuture as _};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::migrate::MigrationSource;
use stube_jobs::{JobRuntime, KindRegistry, ModuleJobs};
use stube_sdk::contributions::{self, Validators};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::jobs::{Jobs, RecurringJob};
use stube_sdk::sealer::Sealer;
use stube_sdk::{
    Capability, Manifest, Module, ModuleCtx, ModulesConfig, Registry, SharedMetrics, TxSource,
};

use crate::config::{ConfigError, ConfigSections, CoreConfig, Sources, register_sections};
use crate::core_module::CoreModule;
use crate::discovery::Discovery;
use crate::metrics::Metrics;
use crate::startup::{self, Health, Readiness, StartupError};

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
    /// Each compiled-in module's `[modules.<id>]` section without `enabled`.
    sections: BTreeMap<&'static str, Value>,
    /// The `[identity]` section.
    identity: stube_identity::IdentityConfig,
    /// The `[server.cors]` section.
    cors: stube_gateway::CorsConfig,
    /// The `[jobs]` section.
    jobs: stube_jobs::JobsConfig,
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

/// Why the configuration or the set of modules cannot be served; reported before
/// anything is bound.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LoadError {
    /// A configuration key is invalid, missing or unknown.
    #[error("{0}")]
    Config(#[from] ConfigError),
    /// The modules do not fit together (ids, contract, requirements, capabilities).
    #[error("{0}")]
    Registry(#[from] stube_sdk::RegistryError),
    /// A contribution was refused.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Contributions(Vec<stube_sdk::ContributionError>),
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
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    for module in &modules {
        let manifest = module.manifest();
        sections.register_module(manifest.id, manifest.secret_keys);
    }
    let config = sections.load(sources)?;
    let secrets = config.secret_values();

    let mut modules_config = ModulesConfig::default();
    let mut module_sections = BTreeMap::new();
    for module in &modules {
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
                }
                .into());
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
                    reason: without_secrets(&error.to_string(), &secrets),
                })?;
            module_sections.insert(id, section);
        } else {
            modules_config.set_enabled(id, false);
        }
    }
    // After every module validated its section: what is left is a typo.
    config.check_unknown()?;
    let core = CoreConfig::from_config(&config)?;
    let identity: stube_identity::IdentityConfig =
        config.section(stube_identity::IdentityConfig::SECTION)?;
    let cors_policy: stube_gateway::CorsConfig =
        config.section(stube_gateway::CorsConfig::SECTION)?;
    let jobs: stube_jobs::JobsConfig = config.section(stube_jobs::JobsConfig::SECTION)?;
    // Read by the audit prune (authorization group 14); validated now.
    config.section::<stube_authz::AuthzConfig>(stube_authz::AuthzConfig::SECTION)?;

    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.provide(Capability::Jobs);
    registry.register_core(Box::new(core_module()))?;
    for module in modules {
        registry.register(module)?;
    }
    let order = registry.resolve(&modules_config)?;
    let collected =
        contributions::collect(&order, &validators()).map_err(LoadError::Contributions)?;
    // The table's own checks across kinds: a well-known claim needs a protocol route.
    stube_gateway::RouteTable::build(&collected.contributions).map_err(LoadError::Contributions)?;
    Ok(Loaded {
        core,
        secrets,
        modules_config,
        registry,
        sections: module_sections,
        identity,
        cors: cors_policy,
        jobs,
    })
}

/// The core pseudo-module with every core crate's contributions.
fn core_module() -> CoreModule {
    CoreModule::new().with_part("authz", stube_authz::builtins::contribute)
}

/// The SDK's validators plus those of the kinds core crates own.
fn validators() -> Validators {
    let mut validators = Validators::new();
    stube_gateway::register_validators(&mut validators);
    if let Err(error) = stube_authz::AuthzTypeValidator::register(&mut validators) {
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
}

/// Binds, starts the core and the enabled `modules` in startup order (the listener
/// answers `not-ready` meanwhile), serves until `shutdown` completes, then stops the
/// modules in reverse within `server.shutdown_timeout`.
///
/// # Errors
///
/// Anything that prevents serving; modules started so far are stopped first.
pub async fn serve(
    loaded: Loaded,
    extra_routes: axum::Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let Loaded {
        core,
        modules_config,
        registry,
        sections,
        identity: identity_config,
        cors: cors_policy,
        jobs: jobs_config,
        ..
    } = loaded;
    let order = registry.resolve(&modules_config)?;
    let collected = collect(&order);
    let table = route_table(&collected);
    let discovery = discovery(&core, &order)?;
    let listener = tokio::net::TcpListener::bind(core.server.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "stube listening");

    let readiness = Readiness::new();
    let health = Health::new(readiness.clone());
    let metrics = Metrics::new();
    // Requests still running when the shutdown timeout ends are dropped through this.
    let (abort, aborted) = tokio::sync::watch::channel(false);
    let (identity_pages, identity_routes) = identity_routes();
    let routes = health.routes().merge(identity_routes).merge(extra_routes);
    let (gateway, routes) = with_gateway_routes(routes);
    let app = abortable(
        crate::app_with_readiness(discovery, routes, readiness.clone(), &metrics, &cors_policy),
        aborted,
    );

    // Bound before anything runs, so a busy admin port fails cleanly.
    let admin = Admin::bind(&core, &metrics, &health).await?;

    // One shutdown signal for the server, a startup and module starts in progress.
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown.await;
        let _ = stop.send(true);
    });
    let server = spawn_server(listener, app, stopped.clone(), readiness.clone());
    let signalled = stopped;
    let until_stopped = || {
        let mut signalled = signalled.clone();
        async move {
            let _ = signalled.wait_for(|stop| *stop).await;
        }
    };

    let (db, sealer) = tokio::select! {
        result = startup::start(&core, &health, module_migrations(&order)) => match result {
            Ok(started) => started,
            Err(error) => {
                server.abort();
                Admin::abort(admin);
                health.close_database().await;
                return Err(error.into());
            }
        },
        () = until_stopped() => {
            tracing::info!("shutdown requested during startup");
            let outcome = finish(server, &abort, core.server.shutdown_timeout).await;
            health.close_database().await;
            Admin::shutdown(admin).await;
            return outcome;
        }
    };

    let services = shared_services(
        (db, sealer),
        (&registry, &collected),
        &modules_config,
        metrics.shared(),
    );
    let mut started = Vec::new();
    let identity = (&core, &identity_config, &identity_pages);
    let gateway = (&table, &gateway);
    let starting = start_identity_and_modules(
        &order,
        &sections,
        &services,
        identity,
        gateway,
        &mut started,
    );
    let start_result = tokio::select! {
        result = starting => result,
        () = until_stopped() => {
            tracing::info!("shutdown requested while modules were starting");
            Ok(None)
        }
    };
    let identity = match start_result {
        Ok(identity) => identity,
        Err(error) => {
            services.stop(None, &started, None).await;
            server.abort();
            Admin::abort(admin);
            return Err(error.into());
        }
    };
    let job_runtime = (!*signalled.borrow()).then(|| services.go_live(&jobs_config, &readiness));

    until_stopped().await;
    let outcome = finish(server, &abort, core.server.shutdown_timeout).await;
    services.stop(job_runtime, &started, identity).await;
    // Last: probes and scrapes keep working while the public listener drains.
    Admin::shutdown(admin).await;
    outcome
}

/// Runs a worker process (`stube worker --queues …`, D11): claims only `queues`,
/// whatever their `run_in`, with `concurrency` overriding the configured one, and
/// serves no public HTTP, only the admin listener. It starts the enabled modules, so
/// their handlers run as in the server, and refuses to start while migrations are
/// pending: the server applies them.
///
/// # Errors
///
/// Anything that prevents working; modules started so far are stopped first.
pub async fn work(
    loaded: Loaded,
    queues: Vec<String>,
    concurrency: Option<usize>,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let Loaded {
        core,
        modules_config,
        registry,
        sections,
        jobs: jobs_config,
        ..
    } = loaded;
    let order = registry.resolve(&modules_config)?;
    let collected = collect(&order);
    let readiness = Readiness::new();
    let health = Health::new(readiness.clone());
    let metrics = Metrics::new();
    let admin = Admin::bind(&core, &metrics, &health).await?;
    let migrations = module_migrations(&order);
    let started = startup::start_as(&core, &health, migrations, startup::Migrations::Require);
    let (db, sealer) = match started.await {
        Ok(started) => started,
        Err(error) => {
            Admin::abort(admin);
            health.close_database().await;
            return Err(error.into());
        }
    };
    let services = shared_services(
        (db, sealer),
        (&registry, &collected),
        &modules_config,
        metrics.shared(),
    );
    let mut started = Vec::new();
    let result = start_modules(&order, &sections, &services, &mut started).await;
    if let Err(error) = result.and_then(|_| metric_names_unique(&services.metrics)) {
        services.stop(None, &started, None).await;
        Admin::abort(admin);
        return Err(error.into());
    }
    let plan = jobs_config.worker_queues(&queues, concurrency);
    let job_runtime = JobRuntime::start(
        &services.db,
        &services.job_kinds,
        &services.job_metrics,
        &plan,
        jobs_config.shutdown_grace,
    );
    readiness.set_ready();
    tracing::info!(?queues, "stube worker ready");

    shutdown.await;
    readiness.set_stopping();
    services.stop(Some(job_runtime), &started, None).await;
    Admin::shutdown(admin).await;
    Ok(())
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

/// Starts identity, then the modules of `order` (recording each in
/// `started`), and checks that module metric names are unique; `Some`
/// identity, which the caller keeps until shutdown (dropping it stops
/// identity's background work).
async fn start_identity_and_modules<'a>(
    order: &stube_sdk::StartupOrder<'a>,
    sections: &BTreeMap<&'static str, Value>,
    services: &SharedServices,
    (core, identity_config, identity_pages): (
        &CoreConfig,
        &stube_identity::IdentityConfig,
        &LateRouter,
    ),
    (table, gateway): (&stube_gateway::RouteTable, &LateRouter),
    started: &mut Vec<(&'static str, &'a dyn Module)>,
) -> Result<Option<stube_identity::Identity>, StartupError> {
    let identity = start_identity(services, core, identity_config, identity_pages).await?;
    // A Vec, not a lazy map: a closure here makes this future not `Send` for all
    // lifetimes.
    let mut declared: Vec<(&str, &RecurringJob)> = Vec::new();
    for (module, job) in &services.schedules {
        declared.push((module, job));
    }
    stube_jobs::schedule::upsert_declared(&services.db, &services.job_kinds, declared).await?;
    let contexts = start_modules(order, sections, services, started).await?;
    metric_names_unique(&services.metrics)?;
    // Every route's owner was started: the table holds only enabled modules' routes.
    gateway.set(table.router(&|owner| contexts[owner].clone()));
    Ok(Some(identity))
}

/// `order`'s contributions, validated by `load`; logs undeclared capabilities.
fn collect(order: &stube_sdk::StartupOrder<'_>) -> contributions::Collected {
    let collected = contributions::collect(order, &validators())
        .unwrap_or_else(|_| unreachable!("`load` validated the same modules and configuration"));
    for warning in &collected.warnings {
        tracing::warn!(%warning, "undeclared capability");
    }
    collected
}

/// The route table of the contributions.
fn route_table(collected: &contributions::Collected) -> stube_gateway::RouteTable {
    stube_gateway::RouteTable::build(&collected.contributions)
        .unwrap_or_else(|_| unreachable!("`load` built the same route table"))
}

/// The job kinds of the enabled modules and the core's own.
fn job_kinds(
    collected: &contributions::Collected,
    registry: &Registry,
    db: &stube_db::Db,
) -> Arc<KindRegistry> {
    let manifests = registry.manifests();
    let mut kinds = KindRegistry::from_contributions(&collected.contributions, |module| {
        manifests
            .iter()
            .find(|manifest| manifest.id == module)
            .is_none_or(|manifest| manifest.default_enabled)
    });
    kinds.register(stube_sdk::CORE_ID, stube_jobs::prune::kind(db.clone()));
    Arc::new(kinds)
}

/// Every enabled module's declared recurring jobs and the core's own.
fn declared_schedules(collected: &contributions::Collected) -> Vec<(&'static str, RecurringJob)> {
    let mut schedules: Vec<_> = collected
        .contributions
        .get::<RecurringJob>()
        .map(|(module, job)| (module, job.clone()))
        .collect();
    schedules.extend(
        stube_jobs::runtime::core_schedules()
            .into_iter()
            .map(|job| (stube_sdk::CORE_ID, job)),
    );
    schedules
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
) -> Result<Discovery, ServeError> {
    let mut builder = Discovery::builder(core.public_url.clone(), order);
    for (name, url) in stube_identity::oauth::metadata::discovery_links(&core.public_url) {
        builder = builder.link(name, &url)?;
    }
    Ok(builder.build()?)
}

/// Identity's page routes, mounted before startup (the pages need the
/// database) and filled in by [`start_identity`].
fn identity_routes() -> (LateRouter, axum::Router) {
    let pages = LateRouter::default();
    let mut routes = axum::Router::new();
    for path in stube_identity::PAGE_PATHS {
        routes = routes.route_service(path, pages.clone());
    }
    (pages, routes)
}

/// Starts identity on the migrated database and fills its page routes.
async fn start_identity(
    services: &SharedServices,
    core: &CoreConfig,
    config: &stube_identity::IdentityConfig,
    pages: &LateRouter,
) -> Result<stube_identity::Identity, StartupError> {
    let mut server =
        stube_identity::ServerSettings::new(core.public_url.clone(), core.server.data_dir.clone());
    server
        .trusted_proxies
        .clone_from(&core.server.trusted_proxies);
    let identity = stube_identity::Identity::start(
        services.db.clone(),
        Arc::clone(&services.sealer),
        config,
        server,
        Arc::new(stube_identity::clock::SystemClock),
    )
    .await?;
    pages.set(identity.protocol_router());
    Ok(identity)
}

/// A router mounted before startup and filled in once its services exist;
/// answers `unset` until then (503 by default; the readiness gate normally answers
/// first).
#[derive(Clone)]
struct LateRouter {
    router: Arc<std::sync::OnceLock<axum::Router>>,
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
struct Admin {
    stop: tokio::sync::watch::Sender<bool>,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}

impl Admin {
    /// Binds and serves it, unless `observability.admin_enabled` is off.
    async fn bind(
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
    async fn shutdown(admin: Option<Self>) {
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

/// The core services every module context gets.
struct SharedServices {
    db: stube_db::Db,
    sealer: Arc<dyn Sealer>,
    household_modules: Arc<dyn HouseholdModules>,
    metrics: Arc<SharedMetrics>,
    job_kinds: Arc<KindRegistry>,
    job_metrics: stube_jobs::metrics::JobMetrics,
    /// Every enabled module's declared recurring jobs and the core's own.
    schedules: Vec<(&'static str, RecurringJob)>,
}

impl SharedServices {
    /// Claims every queue not moved to worker processes (D11).
    /// Stops the job runtime, while the modules its handlers use still run, then the
    /// modules in reverse start order and identity, and closes the database.
    async fn stop(
        &self,
        job_runtime: Option<JobRuntime>,
        started: &[(&'static str, &dyn Module)],
        identity: Option<stube_identity::Identity>,
    ) {
        if let Some(job_runtime) = job_runtime {
            job_runtime.stop().await;
        }
        stop_modules(started).await;
        drop(identity);
        self.db.pool().close().await;
    }

    /// Starts the job runtime, then marks the server ready.
    fn go_live(&self, config: &stube_jobs::JobsConfig, readiness: &Readiness) -> JobRuntime {
        let job_runtime = self.start_jobs(config);
        readiness.set_ready();
        tracing::info!("stube ready");
        job_runtime
    }

    fn start_jobs(&self, config: &stube_jobs::JobsConfig) -> JobRuntime {
        JobRuntime::start(
            &self.db,
            &self.job_kinds,
            &self.job_metrics,
            &config.serve_queues(&self.job_kinds),
            config.shutdown_grace,
        )
    }
}

/// Builds the services for the modules in `registry`: the household-module store needs
/// every compiled-in module and whether the instance enables it.
fn shared_services(
    (db, sealer): (stube_db::Db, stube_db::sealer::PgSealer),
    (registry, collected): (&Registry, &contributions::Collected),
    modules_config: &ModulesConfig,
    metrics: Arc<SharedMetrics>,
) -> SharedServices {
    let job_kinds = job_kinds(collected, registry, &db);
    let job_metrics = stube_jobs::metrics::JobMetrics::default();
    job_metrics.register(&metrics);
    let availability = registry
        .manifests()
        .into_iter()
        .filter(|manifest| manifest.id != stube_sdk::CORE_ID)
        .map(|manifest| ModuleAvailability {
            id: manifest.id.to_owned(),
            default_enabled: manifest.default_enabled,
            instance_enabled: modules_config.is_enabled(manifest.id),
        });
    SharedServices {
        household_modules: Arc::new(HouseholdModulesStore::new(db.clone(), availability)),
        db,
        sealer: Arc::new(sealer),
        metrics,
        job_kinds,
        job_metrics,
        schedules: declared_schedules(collected),
    }
}

/// Starts the modules of `order` one after another, recording each started one in
/// `started` (so a caller that gives up can still stop them).
async fn start_modules<'a>(
    order: &stube_sdk::StartupOrder<'a>,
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
    let mut builder = ModuleCtxBuilder::new(
        manifest,
        section,
        ModuleMetrics::new(manifest.id, Arc::clone(&services.metrics)),
    )
    .sealer(Arc::clone(&services.sealer))
    .household_modules(Arc::clone(&services.household_modules));
    if manifest
        .capabilities
        .iter()
        .any(|c| c.name() == Capability::Db.name())
    {
        let source: Arc<dyn TxSource> =
            Arc::new(ModuleTxSource::new(services.db.clone(), manifest.id)?);
        builder = builder.tx_source(source);
    }
    let jobs: Arc<dyn Jobs> = Arc::new(ModuleJobs::new(
        manifest.id,
        Arc::clone(&services.job_kinds),
    ));
    // Dropped unless the manifest declares `jobs`.
    builder = builder.service::<dyn Jobs>(Capability::Jobs, jobs);
    let ctx = builder.build()?;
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
