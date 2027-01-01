//! Stube server entry point.

use std::io::Write as _;
use std::process::ExitCode;

use stube::config::Sources;
use stube::server;
use stube_db::migrate::MigrationSource;
use stube_sdk::Module;

/// Exit status for an invalid configuration (before any listener is bound).
const EXIT_CONFIG: u8 = 2;

/// The modules compiled into this binary.
fn modules() -> Vec<Box<dyn Module>> {
    vec![
        #[cfg(feature = "calendar")]
        Box::new(stube_calendar::Calendar::default()),
        #[cfg(feature = "contacts")]
        Box::new(stube_contacts::Contacts::default()),
        #[cfg(feature = "files")]
        Box::new(stube_files::Files::default()),
        #[cfg(feature = "music")]
        Box::new(stube_music::Music::default()),
        #[cfg(feature = "photos")]
        Box::new(stube_photos::Photos::with_intelligence(
            stube_photos::reading::Reading::build,
        )),
        #[cfg(feature = "tables")]
        Box::new(stube_tables::Tables::default()),
        #[cfg(feature = "tasks")]
        Box::new(stube_tasks::Tasks::default()),
        #[cfg(feature = "workflows")]
        Box::new(stube_workflows::Workflows::default()),
    ]
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    match args.first().and_then(|arg| arg.to_str()) {
        Some("openapi") => return openapi(),
        Some("admin") => return stube::admin::run(args[1..].to_vec(), modules).await,
        Some("backup" | "restore" | "upgrade") => {
            let sources = modules()
                .iter()
                .map(|module| MigrationSource::module(module.manifest().id, module.migrations()))
                .collect();
            return stube_ops::run(&args, &stube::startup::known_migrations(sources)).await;
        }
        Some("worker") => return stube::worker::main(args[1..].to_vec(), modules).await,
        _ => {}
    }
    let sources = match Sources::from_process() {
        Ok(sources) => sources,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let outside = match stube::wasm_modules::find(&sources, modules).await {
        Ok(found) => found,
        Err(error) => {
            report_startup_error(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let (loaded, telemetry) = match server::prepare(&sources, outside.beside(modules())) {
        Ok(prepared) => prepared,
        Err(error) => {
            report_startup_error(&error);
            let exit = if matches!(error, server::PrepareError::Load(_)) {
                ExitCode::from(EXIT_CONFIG)
            } else {
                ExitCode::FAILURE
            };
            return exit;
        }
    };
    stube::install_panic_hook();
    outside.report();
    if let Some(error) = telemetry.export_error() {
        tracing::warn!(%error, "OTLP exporter unavailable; traces are not exported");
    }

    let loaded = if outside.installs() {
        let beside = stube::module_packages::Beside {
            claimed: outside.claimed(),
            modules: Box::new(move || outside.beside(modules())),
        };
        loaded.installing(std::sync::Arc::new(beside))
    } else {
        loaded
    };
    let exit = match server::serve(loaded, axum::Router::new(), stube::shutdown_signal()).await {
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

// The image builds the default features, so a module missing here is missing there.
#[cfg(test)]
#[test]
fn default_build_ships_calendar_and_contacts() {
    let installed: Vec<_> = modules().iter().map(|module| module.manifest()).collect();
    let contributions = server::contributions_for(modules()).unwrap();
    for (id, protocol, target) in [
        ("calendar", "caldav", "/dav/calendar/"),
        ("contacts", "carddav", "/dav/contacts/"),
    ] {
        assert!(
            installed
                .iter()
                .any(|manifest| manifest.id == id && manifest.protocols == [protocol])
        );
        assert!(
            contributions
                .get::<stube_sdk::WellKnownClaim>()
                .any(|(owner, claim)| owner == id
                    && claim.name() == protocol
                    && claim.target() == target)
        );
        // A household export must not leave these out.
        assert!(
            contributions
                .get::<Box<dyn stube_sdk::exports::Exporter>>()
                .any(|(owner, _)| owner == id),
            "{id} has no exporter"
        );
    }
}
