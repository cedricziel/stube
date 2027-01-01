//! `stube module check <folder>`: whether a server of this build would take a module. Authors
//! run it before they publish, over the action in `actions/module`. It reads no configuration
//! and no database.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use bytes::Bytes;
use stube_sdk::Module;
use stube_wasm::{Limits, MANIFEST, Rights};
use tokio::io::AsyncReadExt as _;

use super::{Beside, Failure, check, exact};

/// Exit status for arguments that say nothing to check.
const EXIT_USAGE: u8 = 2;

/// Runs the command with the arguments after `module`.
pub async fn run(args: &[OsString], modules: fn() -> Vec<Box<dyn Module>>) -> ExitCode {
    let [command, folder] = args else {
        return end("Usage: stube module check <folder>", EXIT_USAGE);
    };
    if command != "check" {
        return end("Usage: stube module check <folder>", EXIT_USAGE);
    }
    match report(Path::new(folder), modules).await {
        Ok(report) => match std::io::stdout().write_all(report.as_bytes()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => end(&error.to_string(), 1),
        },
        Err(reason) => end(&format!("A server cannot run this module: {reason}"), 1),
    }
}

#[expect(
    clippy::print_stderr,
    reason = "a command answers the person who typed it"
)]
fn end(reason: &str, status: u8) -> ExitCode {
    eprintln!("{reason}");
    ExitCode::from(status)
}

/// What the page of the administrator shows of the module in `folder`, or why it cannot run.
async fn report(folder: &Path, modules: fn() -> Vec<Box<dyn Module>>) -> Result<String, String> {
    let manifest = read(folder, "module.toml", MANIFEST).await?;
    let component = read(folder, "module.wasm", Limits::default().component).await?;
    let beside = Arc::new(Beside {
        modules: Box::new(modules),
        claimed: Vec::new(),
    });
    let (package, sha256) = check(manifest, component, beside)
        .await
        .map_err(|failure| match failure {
            Failure::Id => "its id in module.toml is not valid".to_owned(),
            Failure::Taken => "Stube itself has a module with its id".to_owned(),
            Failure::Unfit(reason) => reason,
            other => other.code().to_owned(),
        })?;
    if !exact(package.version()) {
        return Err("its version in module.toml is not exact, such as 1.2.0".to_owned());
    }
    let mut report = format!(
        "{} {} ({}) can run.\n\nSHA-256 of its files: {}\n\n",
        package.name(),
        package.version(),
        package.id(),
        hex(&sha256),
    );
    for offer in package.offers() {
        let effect = match offer.effect {
            Rights::Read => "reads records",
            Rights::Write => "creates and changes records",
            Rights::Delete => "can delete records",
        };
        let asks = if offer.asks {
            ", and an assistant asks every time"
        } else {
            ""
        };
        let _ = writeln!(report, "- {}: {effect}{asks}", offer.title);
    }
    Ok(report)
}

/// `bytes` in hexadecimal, as the page shows them.
fn hex(bytes: &[u8]) -> String {
    let mut hex = String::new();
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

async fn read(folder: &Path, name: &str, limit: usize) -> Result<Bytes, String> {
    let unread = |error: std::io::Error| format!("{name} cannot be read: {error}");
    let file = tokio::fs::File::open(folder.join(name))
        .await
        .map_err(unread)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(unread)?;
    if bytes.len() > limit {
        return Err(format!("{name} is larger than {limit} bytes"));
    }
    Ok(bytes.into())
}
