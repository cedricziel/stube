//! `stube admin`: what a person with a shell on the server host can do when nobody can
//! sign in any more.

#![expect(
    clippy::print_stderr,
    reason = "a command answers on the terminal it was typed in"
)]

use std::ffi::OsString;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use stube_db::Db;
use stube_identity::accounts::AccountError;
use stube_identity::bootstrap::{Bootstrap, BootstrapError};
use stube_identity::household::HouseholdStore;
use stube_sdk::{HouseholdId, Module};

use crate::config::Sources;
use crate::server;
use crate::startup::{self, Health};

const USAGE: &str = "\
usage: stube admin recovery-link <username> [--config <path>]
       stube admin deleted-households [--config <path>]
       stube admin restore-household <id> [--config <path>]";

enum Action {
    RecoveryLink(String),
    DeletedHouseholds,
    RestoreHousehold(HouseholdId),
}

/// Runs `stube admin …`; `args` are the arguments after `admin`.
///
/// The link goes to standard output only: nothing here logs it.
pub async fn run(args: Vec<OsString>, modules: fn() -> Vec<Box<dyn Module>>) -> ExitCode {
    let Some((config, action)) = parse(args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let (db, loaded) = match open(config, modules).await {
        Ok(opened) => opened,
        Err(exit) => return exit,
    };
    match action {
        Action::RecoveryLink(username) => recovery_link(db, loaded, &username).await,
        Action::DeletedHouseholds => list(db).await,
        Action::RestoreHousehold(id) => restore(db, id).await,
    }
}

/// Loads the configuration with the compiled-in and installed modules and connects.
async fn open(
    config: Option<PathBuf>,
    modules: fn() -> Vec<Box<dyn Module>>,
) -> Result<(Db, server::Loaded), ExitCode> {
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
            return Err(ExitCode::from(2));
        }
    };
    match startup::connect(&loaded.core, &Health::default()).await {
        Ok(db) => Ok((db, loaded)),
        Err(error) => Err(fail(error)),
    }
}

fn fail(error: impl std::fmt::Display) -> ExitCode {
    eprintln!("stube: {error}");
    ExitCode::FAILURE
}

async fn recovery_link(db: Db, loaded: server::Loaded, username: &str) -> ExitCode {
    let bootstrap = Bootstrap::new(
        db,
        loaded.core.server.data_dir.clone(),
        loaded.core.public_url.clone(),
    );
    let now = time::OffsetDateTime::now_utc();
    match bootstrap.issue_recovery_link(username, now).await {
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

async fn list(db: Db) -> ExitCode {
    let store = HouseholdStore::new(db);
    let deleted = match store.deleted().await {
        Ok(deleted) => deleted,
        Err(error) => return fail(error),
    };
    if deleted.is_empty() {
        eprintln!("No deleted households.");
        return ExitCode::SUCCESS;
    }
    let mut out = std::io::stdout().lock();
    for h in deleted {
        let line = writeln!(
            out,
            "{}  {}  {}  {}",
            h.id.uuid(),
            h.deleted_at.date(),
            h.name,
            h.last_day
        );
        if let Err(error) = line {
            return fail(error);
        }
    }
    ExitCode::SUCCESS
}

async fn restore(db: Db, id: HouseholdId) -> ExitCode {
    let store = HouseholdStore::new(db);
    let restored = store.restore(id, time::OffsetDateTime::now_utc()).await;
    match restored {
        Ok(name) => {
            eprintln!("Household {name:?} is back. Its members sign in again.");
            ExitCode::SUCCESS
        }
        Err(AccountError::NotFound) => {
            fail(format!("no deleted household has the ID {}", id.uuid()))
        }
        Err(error) => fail(error),
    }
}

/// The config path and action of `… [--config <path>]`.
fn parse(args: Vec<OsString>) -> Option<(Option<PathBuf>, Action)> {
    let mut args = args.into_iter().map(|arg| arg.into_string().ok());
    let command = args.next()??;
    let action = match command.as_str() {
        "recovery-link" => Action::RecoveryLink(args.next()??),
        "deleted-households" => Action::DeletedHouseholds,
        "restore-household" => {
            let uuid = uuid::Uuid::parse_str(&args.next()??).ok()?;
            Action::RestoreHousehold(HouseholdId::from_uuid(uuid).ok()?)
        }
        _ => return None,
    };
    if matches!(&action, Action::RecoveryLink(u) if u.starts_with('-')) {
        return None;
    }
    let rest: Vec<String> = args.collect::<Option<_>>()?;
    let config = crate::config::parse_args(rest.into_iter().map(Ok)).ok()?;
    Some((config, action))
}
