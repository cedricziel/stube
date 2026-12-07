//! `stube-ml`: the worker's commands (photo-intelligence design D1 and D4).

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a command-line tool's output is its interface"
)]

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use stube_ml::auth::Token;
use stube_ml::config::Config;
use stube_ml::http::{self, App};
use stube_ml::metrics::Metrics;
use stube_ml::state::{ModelSet, SelectionError};
use stube_ml::{VERSION, healthcheck};
use stube_ml_proto::catalog::Catalog;

const USAGE: &str =
    "usage: stube-ml <serve [--allow-test-models] | healthcheck | fetch-models | bench>";

#[tokio::main]
async fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("serve") => {
            let allow_test_models = args.any(|arg| arg == "--allow-test-models");
            serve(allow_test_models).await
        }
        Some("healthcheck") => healthcheck_command().await,
        Some("fetch-models" | "bench") => {
            // Their tasks (3.2 and 9.x) implement them; the commands exist now.
            eprintln!("stube-ml: this command lands with its model task");
            ExitCode::from(2)
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some(other) => {
            eprintln!("stube-ml: unknown command `{other}`\n{USAGE}");
            ExitCode::from(2)
        }
        None => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// Loads the configuration from the working directory and the environment.
fn config() -> Result<Config, ExitCode> {
    let env: Vec<(String, String)> = std::env::vars().collect();
    Config::load(Path::new("."), &env).map_err(|error| {
        eprintln!("stube-ml: {error}");
        ExitCode::from(2)
    })
}

/// The configured models, refusing the generated test models unless allowed.
fn models(config: &Config, allow_test_models: bool) -> Result<ModelSet, ExitCode> {
    let catalog = Catalog::embedded().map_err(|error| {
        eprintln!("stube-ml: {error}");
        ExitCode::from(2)
    })?;
    let selected = ModelSet::select(&catalog, &config.models).map_err(selection)?;
    if !allow_test_models
        && selected
            .iter()
            .any(|entry| entry.key.id().starts_with("test-"))
    {
        eprintln!("stube-ml: the test models are refused without `--allow-test-models`");
        return Err(ExitCode::from(2));
    }
    Ok(ModelSet::new(&selected, &config.model_dir))
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "`map_err` hands the error over by value"
)]
fn selection(error: SelectionError) -> ExitCode {
    eprintln!("stube-ml: {error}");
    ExitCode::from(2)
}

/// `stube-ml serve`.
async fn serve(allow_test_models: bool) -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();
    let config = match config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    let token = match Token::read(&config.token_file) {
        Ok(token) => token,
        Err(error) => {
            eprintln!("stube-ml: {error}");
            return ExitCode::from(2);
        }
    };
    let models = match models(&config, allow_test_models) {
        Ok(models) => models,
        Err(code) => return code,
    };
    // Loading a model is group 4's task; a model whose files exist counts as loaded for
    // now so the server can reach readiness.
    for entry in models.entries() {
        if models.state(&entry.key) == stube_ml_proto::wire::ModelState::Loading {
            models.set_state(&entry.key, stube_ml_proto::wire::ModelState::Ready);
        }
    }
    let metrics = Metrics::new();
    for entry in models.entries() {
        metrics.loaded(entry.key.id(), true);
    }
    let app = Arc::new(App {
        models,
        token,
        metrics,
        version: VERSION.to_owned(),
    });
    let listener = match tokio::net::TcpListener::bind(&config.listen).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("stube-ml: cannot listen on {}: {error}", config.listen);
            return ExitCode::FAILURE;
        }
    };
    tracing::info!(listen = %config.listen, "stube-ml listening");
    let served = axum::serve(listener, http::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await;
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("stube-ml: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `stube-ml healthcheck`.
async fn healthcheck_command() -> ExitCode {
    let config = match config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    match healthcheck::probe(&config.listen).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("stube-ml: {error}");
            ExitCode::FAILURE
        }
    }
}
