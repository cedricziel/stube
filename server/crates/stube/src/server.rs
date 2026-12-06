//! The server's life (design D11): load and validate the configuration of the core and
//! every compiled-in module, then bind, start, serve and stop.

use std::future::{Future, IntoFuture as _};
use std::sync::{Arc, Mutex};

use prometheus_client::registry::Registry as MetricsRegistry;
use serde_json::Value;
use stube_db::ModuleTxSource;
use stube_db::household_modules::{HouseholdModulesStore, ModuleAvailability};
use stube_db::migrate::MigrationSource;
use stube_sdk::contributions::{self, Validators};
use stube_sdk::ctx::{ModuleCtxBuilder, ModuleMetrics};
use stube_sdk::household_modules::HouseholdModules;
use stube_sdk::sealer::Sealer;
use stube_sdk::{Capability, Manifest, Module, ModulesConfig, Registry, TxSource};

use crate::config::{ConfigError, ConfigSections, CoreConfig, Sources};
use crate::core_module::CoreModule;
use crate::discovery::Discovery;
use crate::startup::{self, Health, Readiness, StartupError};

/// The validated configuration, before anything is bound.
#[derive(Debug)]
pub struct Loaded {
    /// The core sections.
    pub core: CoreConfig,
    /// Every configured secret value, for log redaction.
    pub secrets: Vec<String>,
    /// Which modules the instance enables.
    pub modules: ModulesConfig,
    /// Each compiled-in module's `[modules.<id>]` section without `enabled`.
    sections: Vec<(&'static str, Value)>,
}

/// Loads the configuration from `sources` for the core and `modules`, runs every enabled
/// module's `validate_config`, then reports unknown keys. Nothing is bound.
///
/// # Errors
///
/// The first invalid, missing or unknown key, naming it and its source.
pub fn load(sources: &Sources, modules: &[Box<dyn Module>]) -> Result<Loaded, ConfigError> {
    let mut sections = ConfigSections::default();
    CoreConfig::register(&mut sections);
    for module in modules {
        let manifest = module.manifest();
        sections.register_module(manifest.id, manifest.secret_keys);
    }
    let config = sections.load(sources)?;

    let mut enabled = ModulesConfig::default();
    let mut module_sections = Vec::new();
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
                    reason: error.to_string(),
                })?;
        } else {
            enabled.set_enabled(id, false);
        }
        module_sections.push((id, section));
    }
    // After every module validated its section: what is left is a typo.
    config.check_unknown()?;
    Ok(Loaded {
        core: CoreConfig::from_config(&config)?,
        secrets: config.secret_values(),
        modules: enabled,
        sections: module_sections,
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
    /// A contribution was refused.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    Contributions(Vec<stube_sdk::ContributionError>),
    /// The discovery document could not be built.
    #[error("{0}")]
    Discovery(#[from] serde_json::Error),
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
    modules: Vec<Box<dyn Module>>,
    extra_routes: axum::Router,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), ServeError> {
    let Loaded {
        core,
        modules: modules_config,
        sections,
        ..
    } = loaded;
    let listener = tokio::net::TcpListener::bind(core.server.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "stube listening");

    let mut registry = Registry::default();
    registry.provide(Capability::Db);
    registry.register_core(Box::new(CoreModule::new()))?;
    for module in modules {
        registry.register(module)?;
    }
    let order = registry.resolve(&modules_config)?;
    let collected =
        contributions::collect(&order, &Validators::new()).map_err(ServeError::Contributions)?;
    for warning in &collected.warnings {
        tracing::warn!(%warning, "undeclared capability");
    }
    let discovery = Discovery::builder(core.public_url.clone(), &order).build()?;

    let readiness = Readiness::new();
    let health = Health::new(readiness.clone());
    let app = crate::app_with_readiness(
        discovery,
        health.routes().merge(extra_routes),
        readiness.clone(),
    );

    // One shutdown signal for the server and a startup still in progress.
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        shutdown.await;
        let _ = stop.send(true);
    });
    let mut server_stopped = stopped.clone();
    let stopping = readiness.clone();
    let mut server = tokio::spawn(
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = server_stopped.wait_for(|stop| *stop).await;
                stopping.set_stopping();
            })
            .into_future(),
    );

    let module_sources: Vec<MigrationSource> = order
        .iter()
        .filter(|(manifest, _)| manifest.id != stube_sdk::CORE_ID)
        .map(|(manifest, module)| MigrationSource::module(manifest.id, module.migrations()))
        .collect();
    let mut startup_stopped = stopped.clone();
    let (db, sealer) = tokio::select! {
        result = startup::start(&core, &health, module_sources) => match result {
            Ok(started) => started,
            Err(error) => {
                server.abort();
                return Err(error.into());
            }
        },
        () = async { let _ = startup_stopped.wait_for(|stop| *stop).await; } => {
            readiness.set_stopping();
            tracing::info!("shutdown requested during startup");
            let _ = (&mut server).await;
            return Ok(());
        }
    };

    let services = shared_services(db, sealer, &registry, &modules_config);
    let started = match start_modules(&order, &sections, &services).await {
        Ok(started) => started,
        Err(error) => {
            server.abort();
            services.db.pool().close().await;
            return Err(error.into());
        }
    };
    readiness.set_ready();
    tracing::info!("stube ready");

    let mut signalled = stopped;
    let _ = signalled.wait_for(|stop| *stop).await;
    // In-flight requests may finish within the shutdown timeout; then they are dropped.
    let outcome =
        if let Ok(joined) = tokio::time::timeout(core.server.shutdown_timeout, &mut server).await {
            joined
                .map_err(std::io::Error::other)
                .and_then(|served| served)
        } else {
            tracing::warn!(
                timeout = ?core.server.shutdown_timeout,
                "shutdown timeout reached; dropping remaining requests"
            );
            server.abort();
            Ok(())
        };
    stop_modules(&started).await;
    services.db.pool().close().await;
    outcome?;
    Ok(())
}

/// The core services every module context gets.
struct SharedServices {
    db: stube_db::Db,
    sealer: Arc<dyn Sealer>,
    household_modules: Arc<dyn HouseholdModules>,
    metrics: Arc<Mutex<MetricsRegistry>>,
}

/// Builds the services for the modules in `registry`: the household-module store needs
/// every compiled-in module and whether the instance enables it.
fn shared_services(
    db: stube_db::Db,
    sealer: stube_db::sealer::PgSealer,
    registry: &Registry,
    modules_config: &ModulesConfig,
) -> SharedServices {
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
        metrics: Arc::new(Mutex::new(MetricsRegistry::default())),
    }
}

/// Starts the modules of `order` one after another. On a failure, stops the modules
/// started before it in reverse and returns the error.
async fn start_modules<'a>(
    order: &stube_sdk::StartupOrder<'a>,
    sections: &[(&'static str, Value)],
    services: &SharedServices,
) -> Result<Vec<(&'static str, &'a dyn Module)>, StartupError> {
    let mut started: Vec<(&'static str, &'a dyn Module)> = Vec::new();
    for (manifest, module) in order.iter() {
        if let Err(error) = start_module(manifest, module, sections, services).await {
            stop_modules(&started).await;
            return Err(error);
        }
        started.push((manifest.id, module));
    }
    Ok(started)
}

async fn start_module(
    manifest: &Manifest,
    module: &dyn Module,
    sections: &[(&'static str, Value)],
    services: &SharedServices,
) -> Result<(), StartupError> {
    let section = sections
        .iter()
        .find(|(id, _)| *id == manifest.id)
        .map_or(Value::Null, |(_, section)| section.clone());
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
    let ctx = builder.build()?;
    module
        .start(ctx)
        .await
        .map_err(|error| StartupError::ModuleStart(manifest.id, error))?;
    tracing::info!(module = manifest.id, "module started");
    Ok(())
}

/// Stops `started` in reverse start order.
async fn stop_modules(started: &[(&'static str, &dyn Module)]) {
    for (id, module) in started.iter().rev() {
        module.stop().await;
        tracing::info!(module = id, "module stopped");
    }
}
