//! Stube server entry point.

use std::process::ExitCode;

use stube::config::Sources;
use stube::server;
use stube::telemetry::{Redactor, Telemetry};
use stube_sdk::Module;

// The fixture modules are for tests against debug builds; a release must never carry them.
#[cfg(all(feature = "e2e", not(debug_assertions)))]
compile_error!("the `e2e` feature adds test-only modules; it is refused in optimised builds");

/// Exit status for an invalid configuration (before any listener is bound).
const EXIT_CONFIG: u8 = 2;

/// The modules compiled into this binary.
fn modules() -> Vec<Box<dyn Module>> {
    let mut modules: Vec<Box<dyn Module>> = Vec::new();
    #[cfg(feature = "e2e")]
    modules.extend(stube_e2e_modules::modules());
    modules
}

#[tokio::main]
async fn main() -> ExitCode {
    let loaded = Sources::from_process()
        .map_err(server::LoadError::from)
        .and_then(|sources| server::load(&sources, modules()));
    let mut loaded = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let telemetry = match Telemetry::install(
        &loaded.core.observability,
        Redactor::new(std::mem::take(&mut loaded.secrets)),
    ) {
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

    let exit = match server::serve(loaded, axum::Router::new(), shutdown_signal()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server failed");
            ExitCode::FAILURE
        }
    };
    telemetry.shutdown();
    exit
}

#[expect(
    clippy::print_stderr,
    reason = "startup errors are reported before logging is configured"
)]
fn report_startup_error(error: &dyn std::fmt::Display) {
    eprintln!("stube: {error}");
}

/// Completes on SIGINT or SIGTERM.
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
