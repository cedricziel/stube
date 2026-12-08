//! Stube server entry point.

use std::io::Write as _;
use std::process::ExitCode;

use stube::config::Sources;
use stube::server;
use stube::telemetry::{Redactor, Telemetry};
use stube_sdk::Module;

/// Exit status for an invalid configuration (before any listener is bound).
const EXIT_CONFIG: u8 = 2;

/// The modules compiled into this binary.
fn modules() -> Vec<Box<dyn Module>> {
    vec![
        #[cfg(feature = "files")]
        Box::new(stube_files::Files),
        #[cfg(feature = "music")]
        Box::new(stube_music::Music),
        #[cfg(feature = "photos")]
        Box::new(stube_photos::Photos),
    ]
}

#[tokio::main]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        return openapi();
    }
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

/// `stube openapi`: prints the document for every compiled-in module without reading
/// configuration, touching the database or binding a port (design §13, R33).
fn openapi() -> ExitCode {
    let document = match server::openapi_document(modules(), "0.0.0-dev") {
        Ok(document) => document,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::FAILURE;
        }
    };
    let mut stdout = std::io::stdout().lock();
    match stdout
        .write_all(document.as_bytes())
        .and_then(|()| stdout.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report_startup_error(&error);
            ExitCode::FAILURE
        }
    }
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
