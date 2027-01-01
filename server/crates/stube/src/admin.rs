//! `stube admin`: what a person with a shell on the server host can do when nobody can
//! sign in any more.

use std::ffi::OsString;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use stube_identity::bootstrap::{Bootstrap, BootstrapError};
use stube_sdk::Module;

use crate::config::Sources;
use crate::server;
use crate::startup::{self, Health};

const USAGE: &str = "usage: stube admin recovery-link <username> [--config <path>]";

/// Runs `stube admin …`; `args` are the arguments after `admin`.
///
/// The link goes to standard output only: nothing here logs it.
#[expect(
    clippy::print_stderr,
    reason = "a command answers on the terminal it was typed in"
)]
pub async fn run(args: Vec<OsString>, modules: fn() -> Vec<Box<dyn Module>>) -> ExitCode {
    let Some((username, config)) = parse(args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let sources = Sources::with_config(config);
    // Without the outside modules, their configuration sections would be unknown.
    let loaded = match crate::wasm_modules::find_for_command(&sources, modules).await {
        Ok(found) => server::load_with(&sources, &found, modules()),
        Err(error) => Err(error.into()),
    };
    let loaded = match loaded {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("stube: {error}");
            return ExitCode::from(2);
        }
    };
    let db = match startup::connect(&loaded.core, &Health::default()).await {
        Ok(db) => db,
        Err(error) => {
            eprintln!("stube: {error}");
            return ExitCode::FAILURE;
        }
    };
    let bootstrap = Bootstrap::new(
        db,
        loaded.core.server.data_dir.clone(),
        loaded.core.public_url.clone(),
    );
    let now = time::OffsetDateTime::now_utc();
    match bootstrap.issue_recovery_link(&username, now).await {
        Ok(url) => {
            eprintln!("Open this link within an hour. It works once.");
            match writeln!(std::io::stdout().lock(), "{url}") {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("stube: {error}");
                    ExitCode::FAILURE
                }
            }
        }
        Err(BootstrapError::Unavailable) => {
            eprintln!("stube: no active person has the username {username:?}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("stube: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The username and the `--config` path of `recovery-link <username> [--config <path>]`.
fn parse(args: Vec<OsString>) -> Option<(String, Option<PathBuf>)> {
    let mut args = args.into_iter().map(|arg| arg.into_string().ok());
    if args.next()?? != "recovery-link" {
        return None;
    }
    let username = args.next()??;
    let rest: Vec<String> = args.collect::<Option<_>>()?;
    let config = crate::config::parse_args(rest.into_iter().map(Ok)).ok()?;
    (!username.starts_with('-')).then_some((username, config))
}
