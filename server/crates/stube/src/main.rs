//! Stube server entry point.

use std::process::ExitCode;

use stube::config::{ConfigError, ConfigSections, CoreConfig, Sources};
use stube_sdk::Registry;
use tracing_subscriber::EnvFilter;

/// Exit status for an invalid configuration (before any listener is bound).
const EXIT_CONFIG: u8 = 2;

#[tokio::main]
async fn main() -> ExitCode {
    let core = match load_config() {
        Ok(core) => core,
        Err(error) => {
            report_config_error(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| core.observability.log_filter.as_str().into()),
        )
        .init();
    stube::install_panic_hook();

    match serve(&core).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server failed");
            ExitCode::FAILURE
        }
    }
}

/// Reads and validates the configuration; nothing is bound before it passes.
fn load_config() -> Result<CoreConfig, ConfigError> {
    let sources = Sources::from_process()?;
    let mut sections = ConfigSections::default();
    CoreConfig::register(&mut sections);
    let config = sections.load(&sources)?;
    // Unknown keys first: a typo is reported as a typo, not as the missing
    // value it was meant to set.
    config.check_unknown()?;
    CoreConfig::from_config(&config)
}

#[expect(
    clippy::print_stderr,
    reason = "configuration errors are reported before logging is configured"
)]
fn report_config_error(error: &ConfigError) {
    eprintln!("stube: {error}");
}

async fn serve(core: &CoreConfig) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(core.server.listen).await?;
    tracing::info!(addr = %listener.local_addr()?, "stube listening");

    axum::serve(listener, stube::app(Registry::default()))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
}
