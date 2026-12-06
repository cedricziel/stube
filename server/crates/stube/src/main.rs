//! Stube server entry point.

use std::future::IntoFuture as _;
use std::process::ExitCode;

use stube::config::{ConfigError, ConfigSections, CoreConfig, Sources};
use stube::core_module::CoreModule;
use stube::discovery::Discovery;
use stube::startup::{self, Health, Readiness, with_readiness_gate};
use stube::telemetry::{Redactor, Telemetry};
use stube_sdk::{ModulesConfig, Registry};

/// Exit status for an invalid configuration (before any listener is bound).
const EXIT_CONFIG: u8 = 2;

#[tokio::main]
async fn main() -> ExitCode {
    let (core, secrets) = match load_config() {
        Ok(loaded) => loaded,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let telemetry = match Telemetry::install(&core.observability, Redactor::new(secrets)) {
        Ok(telemetry) => telemetry,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::FAILURE;
        }
    };
    stube::install_panic_hook();
    if let Some(error) = telemetry.export_error() {
        tracing::warn!(%error, "OTLP exporter unavailable; traces are not exported");
    }

    let exit = match serve(&core).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server failed");
            ExitCode::FAILURE
        }
    };
    telemetry.shutdown();
    exit
}

/// Reads and validates the configuration; nothing is bound before it passes.
/// The core configuration and every configured secret value (for log redaction).
fn load_config() -> Result<(CoreConfig, Vec<String>), ConfigError> {
    let sources = Sources::from_process()?;
    let mut sections = ConfigSections::default();
    CoreConfig::register(&mut sections);
    let config = sections.load(&sources)?;
    // Unknown keys first: a typo is reported as a typo, not as the missing
    // value it was meant to set.
    config.check_unknown()?;
    Ok((CoreConfig::from_config(&config)?, config.secret_values()))
}

#[expect(
    clippy::print_stderr,
    reason = "startup errors are reported before logging is configured"
)]
fn report_startup_error(error: &dyn std::fmt::Display) {
    eprintln!("stube: {error}");
}

/// Binds, then runs the startup sequence while the listener already answers
/// (`not-ready` until startup completes), then serves until SIGINT/SIGTERM.
async fn serve(core: &CoreConfig) -> Result<(), Box<dyn std::error::Error>> {
    let listener = tokio::net::TcpListener::bind(core.server.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "stube listening");

    let mut registry = Registry::default();
    registry.register_core(Box::new(CoreModule::new()))?;
    // Group 12 registers the compiled-in modules and reads their `enabled` keys.
    let order = registry.resolve(&ModulesConfig::default())?;
    let discovery = Discovery::builder(core.public_url.clone(), &order).build()?;

    let readiness = Readiness::new();
    let health = Health::new(readiness.clone());
    let app = with_readiness_gate(stube::app(discovery, health.routes()), readiness.clone());
    let stopping = readiness.clone();
    let server = tokio::spawn(
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                shutdown_signal().await;
                stopping.set_stopping();
            })
            .into_future(),
    );

    let db = match startup::start(core, &health).await {
        Ok(db) => db,
        Err(error) => {
            server.abort();
            return Err(error.into());
        }
    };
    let outcome = server.await;
    db.pool().close().await;
    outcome??;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        else {
            let _ = ctrl_c.await;
            return;
        };
        tokio::select! {
            _ = ctrl_c => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = ctrl_c.await;
    }
}
