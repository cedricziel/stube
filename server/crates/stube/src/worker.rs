//! `stube worker`: a process that claims only the queues it was started with and serves
//! no public HTTP, just the admin listener (design D11).
//!
//! It builds the same kinds and configuration as the server, but it refuses to start
//! while the schema is behind: migrations belong to the server (Migration Plan).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::future::Future;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use stube_jobs::KindRegistry;
use stube_jobs::runtime::{Role, Runtime};
use stube_sdk::Module;

use crate::config::{ConfigError, Sources};
use crate::metrics::Metrics;
use crate::server::{self, Admin, Loaded, PrepareError};
use crate::startup::{self, Health, Readiness};

/// Exit status for arguments or configuration the process refuses (nothing is bound).
const EXIT_CONFIG: u8 = 2;

/// How a worker stopped with an error.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WorkerError {
    /// The schema is behind or the database is unusable.
    #[error(transparent)]
    Startup(#[from] startup::StartupError),
    /// The admin listener cannot be bound.
    #[error("{0}")]
    Admin(#[from] std::io::Error),
    /// The module registry does not resolve; `load` refused this first.
    #[error("{0}")]
    Registry(#[from] stube_sdk::RegistryError),
    /// A selected module could not receive its worker context.
    #[error(transparent)]
    ModuleContext(#[from] server::WorkerContextError),
    /// `--queues` names a queue no compiled-in module runs a job kind on: the loop would
    /// claim nothing forever.
    #[error("no compiled-in module runs a job kind on `{0}`")]
    UnknownQueue(String),
    /// `--queues` names a queue whose jobs need the server process.
    #[error("a worker cannot run the queue `{queue}`: {reason}")]
    ServerOnlyQueue {
        /// The queue.
        queue: &'static str,
        /// What its jobs need.
        reason: &'static str,
    },
}

/// What `stube worker` was started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    /// The queues to claim.
    pub queues: Vec<String>,
    /// `--concurrency`, overriding every queue's configured one.
    pub concurrency: Option<usize>,
}

/// `stube worker --queues <q,…> [--concurrency N] [--config <path>]`: parses the
/// arguments after the subcommand, loads the configuration, and runs until SIGINT or
/// SIGTERM.
pub async fn main(args: Vec<OsString>, modules: fn() -> Vec<Box<dyn Module>>) -> ExitCode {
    let (sources, worker) = match parse(args.into_iter().map(utf8)) {
        Ok(parsed) => parsed,
        Err(error) => {
            report(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let outside = match crate::wasm_modules::find(&sources, modules).await {
        Ok(found) => found,
        Err(error) => {
            report(&error);
            return ExitCode::from(EXIT_CONFIG);
        }
    };
    let (loaded, telemetry) = match server::prepare(&sources, outside.beside(modules())) {
        Ok(prepared) => prepared,
        Err(error) => {
            report(&error);
            let exit = if matches!(error, PrepareError::Load(_)) {
                EXIT_CONFIG
            } else {
                1
            };
            return ExitCode::from(exit);
        }
    };
    crate::install_panic_hook();
    outside.report();
    if let Some(error) = telemetry.export_error() {
        tracing::warn!(%error, "OTLP exporter unavailable; traces are not exported");
    }

    let exit = match serve(loaded, &worker, crate::shutdown_signal()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "worker failed");
            ExitCode::FAILURE
        }
    };
    telemetry.shutdown();
    exit
}

/// Parses the arguments after `stube worker`; `--queues` is required.
///
/// # Errors
///
/// [`ConfigError::Argument`] naming the missing, empty or unknown argument or value.
pub fn parse(
    args: impl IntoIterator<Item = Result<String, ConfigError>>,
) -> Result<(Sources, Worker), ConfigError> {
    let mut args = args.into_iter();
    let mut queues = None;
    let mut concurrency = None;
    let mut config = None;
    while let Some(arg) = args.next() {
        let arg = arg?;
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name.to_owned(), Some(value.to_owned())),
            None => (arg.clone(), None),
        };
        match name.as_str() {
            "--queues" => queues = Some(value_of(&mut args, &name, inline)?),
            "--concurrency" => concurrency = Some(value_of(&mut args, &name, inline)?),
            "--config" => config = Some(PathBuf::from(value_of(&mut args, &name, inline)?)),
            _ => {
                return Err(ConfigError::Argument {
                    reason: format!(
                        "unknown argument `{arg}`; usage: stube worker --queues <q,…> \
                         [--concurrency N] [--config <path>]"
                    ),
                });
            }
        }
    }
    let queues = queues.ok_or_else(|| ConfigError::Argument {
        reason: "`stube worker` needs `--queues <q,…>`: it claims only the queues it was \
                 started with"
            .into(),
    })?;
    let queues: Vec<String> = queues
        .split(',')
        .map(str::trim)
        .filter(|queue| !queue.is_empty())
        .map(str::to_owned)
        .collect();
    if queues.is_empty() {
        return Err(ConfigError::Argument {
            reason: "`--queues` names no queue".into(),
        });
    }
    let concurrency = concurrency
        .map(|value| {
            value
                .parse::<usize>()
                .ok()
                .filter(|concurrency| *concurrency > 0)
                .ok_or_else(|| ConfigError::Argument {
                    reason: format!("`--concurrency` must be a positive number, not `{value}`"),
                })
        })
        .transpose()?;
    Ok((
        Sources::with_config(config),
        Worker {
            queues,
            concurrency,
        },
    ))
}

/// The value of `name`: inline after `=`, or the next argument.
fn value_of(
    args: &mut impl Iterator<Item = Result<String, ConfigError>>,
    name: &str,
    inline: Option<String>,
) -> Result<String, ConfigError> {
    match inline {
        Some(value) => Ok(value),
        None => args
            .next()
            .transpose()?
            .ok_or_else(|| ConfigError::Argument {
                reason: format!("`{name}` needs a value"),
            }),
    }
}

fn utf8(arg: OsString) -> Result<String, ConfigError> {
    arg.into_string().map_err(|arg| ConfigError::Argument {
        reason: format!("argument {} is not valid UTF-8", arg.display()),
    })
}

#[expect(
    clippy::print_stderr,
    reason = "startup errors are reported before logging is configured"
)]
fn report(error: &dyn std::fmt::Display) {
    eprintln!("stube worker: {error}");
}

/// Runs the admin listener and the worker's loops until `shutdown` completes.
///
/// # Errors
///
/// The database is unusable, its schema is behind, a selected module rejects its
/// context, or the admin listener cannot be bound.
pub async fn serve(
    loaded: Loaded,
    worker: &Worker,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), WorkerError> {
    check_queues(worker, loaded.kinds())?;
    let core = loaded.core.clone();
    let grace = loaded.jobs().shutdown_grace;
    let health = Health::new(Readiness::ready());
    let metrics = Metrics::new();
    let services = loaded
        .initialize_worker_modules(&worker.queues, &health, &metrics)
        .await?;
    let admin = Admin::bind(&core, &metrics, &health).await?;
    let runtime = Runtime::start(
        services.db.clone(),
        &services.kinds,
        Arc::clone(&services.subscriptions),
        &metrics.shared(),
        &services.jobs,
        &Role::Worker {
            queues: worker.queues.clone(),
            concurrency: worker.concurrency,
        },
    );
    tracing::info!(
        queues = %worker.queues.join(","),
        "stube worker claiming; it serves only the admin listener"
    );

    shutdown.await;
    runtime.shutdown(grace).await;
    Admin::shutdown(admin).await;
    services.db.pool().close().await;
    Ok(())
}

/// Fails when a requested queue has no registered kind or belongs to the server.
///
/// # Errors
///
/// [`WorkerError::ServerOnlyQueue`] for a queue only the server may run and
/// [`WorkerError::UnknownQueue`] naming the queues a kind is not registered on.
pub fn check_queues(worker: &Worker, kinds: &KindRegistry) -> Result<(), WorkerError> {
    for (queue, reason) in server::SERVER_ONLY_QUEUES {
        if worker.queues.iter().any(|requested| requested == queue) {
            return Err(WorkerError::ServerOnlyQueue { queue, reason });
        }
    }
    let known: BTreeSet<&str> = kinds.queues().collect();
    let unknown: Vec<&str> = worker
        .queues
        .iter()
        .map(String::as_str)
        .filter(|queue| !known.contains(queue))
        .collect();
    if unknown.is_empty() {
        Ok(())
    } else {
        Err(WorkerError::UnknownQueue(unknown.join("`, `")))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use stube_sdk::BoxFuture;
    use stube_sdk::jobs::{JobCtx, JobHandler, JobKind, JobOutcome};

    use super::*;

    #[derive(Debug)]
    struct Done;

    impl JobHandler for Done {
        fn run(&self, _ctx: JobCtx, _payload: String) -> BoxFuture<'static, JobOutcome> {
            Box::pin(async { JobOutcome::Done })
        }
    }

    #[test]
    fn worker_requires_queues_argument() {
        let error = parse([Ok("--concurrency".to_owned()), Ok("2".to_owned())])
            .unwrap_err()
            .to_string();
        assert!(error.contains("--queues"), "{error}");

        let error = parse([Ok("--queues".to_owned()), Ok(" , ".to_owned())])
            .unwrap_err()
            .to_string();
        assert!(error.contains("names no queue"), "{error}");

        let error = parse([Ok("--queues".to_owned())]).unwrap_err().to_string();
        assert!(error.contains("needs a value"), "{error}");
    }

    #[test]
    fn worker_parses_queues_concurrency_and_config() {
        let (sources, worker) = parse([
            Ok("--queues=ml, media".to_owned()),
            Ok("--concurrency".to_owned()),
            Ok("2".to_owned()),
            Ok("--config".to_owned()),
            Ok("worker.toml".to_owned()),
        ])
        .unwrap();

        assert_eq!(worker.queues, ["ml", "media"]);
        assert_eq!(worker.concurrency, Some(2));
        assert_eq!(sources.config_arg, Some(PathBuf::from("worker.toml")));

        let error = parse([
            Ok("--queues".to_owned()),
            Ok("ml".to_owned()),
            Ok("--concurrency".to_owned()),
            Ok("0".to_owned()),
        ])
        .unwrap_err()
        .to_string();
        assert!(error.contains("positive number"), "{error}");
    }

    #[test]
    fn worker_rejects_a_queue_without_a_kind() {
        let mut kinds = KindRegistry::default();
        kinds.register("ml", JobKind::new("ml.embed", Arc::new(Done)).queue("ml"));
        let ml = Worker {
            queues: vec!["ml".into()],
            concurrency: None,
        };
        check_queues(&ml, &kinds).unwrap();

        let typo = Worker {
            queues: vec!["ml".into(), "mI".into()],
            concurrency: None,
        };
        let error = check_queues(&typo, &kinds).unwrap_err().to_string();
        assert!(error.contains("`mI`"), "{error}");
    }
}
