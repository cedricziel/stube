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
use stube_ml::models;
use stube_ml::state::ModelSet;
use stube_ml::{VERSION, fetch, healthcheck, inference::InferenceSet};
use stube_ml_proto::catalog::{Catalog, CatalogEntry};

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
        Some("fetch-models") => {
            let allow_test_models = args.any(|arg| arg == "--allow-test-models");
            fetch_models(allow_test_models).await
        }
        Some("bench") => benchmark().await,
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

/// `stube-ml bench`.
async fn benchmark() -> ExitCode {
    let config = match config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    let catalog = match catalog() {
        Ok(catalog) => catalog,
        Err(code) => return code,
    };
    match stube_ml::bench::run(&config, &catalog).await {
        Ok(report) => match serde_json::to_string(&report) {
            Ok(json) => {
                println!("{json}");
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("stube-ml: could not serialize benchmark report: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("stube-ml: benchmark failed: {error}");
            ExitCode::FAILURE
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

/// The embedded catalog, or exit code 2.
fn catalog() -> Result<Catalog, ExitCode> {
    Catalog::embedded().map_err(|error| {
        eprintln!("stube-ml: {error}");
        ExitCode::from(2)
    })
}

/// The configured model keys, refusing the generated test models unless allowed.
fn selected_keys(
    catalog: &Catalog,
    config: &Config,
    allow_test_models: bool,
) -> Result<Vec<stube_ml_proto::catalog::ModelKey>, ExitCode> {
    models::resolve(catalog, &config.models, allow_test_models)
        .map(|entries| entries.iter().map(|entry| entry.key.clone()).collect())
        .map_err(|error| {
            eprintln!("stube-ml: {error}");
            ExitCode::from(2)
        })
}

fn load_verified_models(
    config: &Config,
    selected: &[&CatalogEntry],
    states: &ModelSet,
) -> InferenceSet {
    let ready: Vec<_> = selected
        .iter()
        .copied()
        .filter(|entry| states.state(&entry.key) == stube_ml_proto::wire::ModelState::Ready)
        .collect();
    let (inference, load_errors) =
        InferenceSet::load_with_config(&ready, &config.model_dir, config);
    for (key, error) in load_errors {
        tracing::error!(model = %key, %error, "model could not be loaded");
        let state = if error == "memory-limit" {
            stube_ml_proto::wire::ModelState::Unloaded
        } else {
            stube_ml_proto::wire::ModelState::Loading
        };
        states.set_state(&key, state);
    }
    for entry in &ready {
        if inference.is_loaded(&entry.key) {
            states.set_state(&entry.key, stube_ml_proto::wire::ModelState::Ready);
        }
    }
    inference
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
    let catalog = match catalog() {
        Ok(catalog) => catalog,
        Err(code) => return code,
    };
    let keys = match selected_keys(&catalog, &config, allow_test_models) {
        Ok(keys) => keys,
        Err(code) => return code,
    };
    let selected: Vec<&CatalogEntry> = keys.iter().filter_map(|key| catalog.get(key)).collect();
    let models = models::verify(&config.model_dir, &selected);
    let inference = load_verified_models(&config, &selected, &models);
    let metrics = Metrics::new();
    for entry in models.entries() {
        metrics.loaded(
            entry.key.id(),
            models.state(&entry.key) == stube_ml_proto::wire::ModelState::Ready,
        );
    }
    let inference = Arc::new(inference);
    let app = Arc::new(App {
        models,
        inference: Some(inference),
        token,
        metrics,
        version: VERSION.to_owned(),
    });
    let idle_app = Arc::clone(&app);
    let idle_period = config.idle_unload.max(std::time::Duration::from_millis(1));
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(idle_period);
        loop {
            interval.tick().await;
            if let Some(inference) = &idle_app.inference {
                for key in inference.unload_idle(std::time::Instant::now()) {
                    idle_app
                        .models
                        .set_state(&key, stube_ml_proto::wire::ModelState::Unloaded);
                    idle_app.metrics.loaded(key.id(), false);
                }
            }
        }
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

/// `stube-ml fetch-models`.
async fn fetch_models(allow_test_models: bool) -> ExitCode {
    let config = match config() {
        Ok(config) => config,
        Err(code) => return code,
    };
    let catalog = match catalog() {
        Ok(catalog) => catalog,
        Err(code) => return code,
    };
    let keys = match selected_keys(&catalog, &config, allow_test_models) {
        Ok(keys) => keys,
        Err(code) => return code,
    };
    let selected: Vec<&CatalogEntry> = keys.iter().filter_map(|key| catalog.get(key)).collect();
    match fetch::fetch(&selected, &config.model_dir).await {
        Ok(installed) => {
            println!("stube-ml: installed {} model(s)", installed.models.len());
            ExitCode::SUCCESS
        }
        Err(errors) => {
            for error in errors {
                eprintln!("stube-ml: {error}");
            }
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
