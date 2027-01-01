//! Modules that were built outside Stube, from the folder the operator names (change
//! `wasm-modules`, design D3).

use std::path::{Path, PathBuf};

use serde::Deserialize;
use stube_sdk::Module;
use stube_wasm::{Host, Limits, Package};

use crate::config::{Config, ConfigError, ConfigSections, Sources, register_sections};
use crate::server;

/// `[wasm_modules]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct WasmModulesConfig {
    /// The folder with one folder per module. Unset, no such module is loaded.
    pub folder: Option<PathBuf>,
    /// Whether an instance administrator may install modules from their releases.
    pub install: bool,
}

impl Default for WasmModulesConfig {
    fn default() -> Self {
        Self {
            folder: None,
            install: true,
        }
    }
}

impl WasmModulesConfig {
    /// The section's path.
    pub const SECTION: &str = "wasm_modules";
}

/// The packages of the folder: those that this server can run, and why it left out the others.
#[derive(Debug, Default)]
pub struct Found {
    installs: bool,
    packages: Vec<Package>,
    left_out: Vec<(PathBuf, String)>,
}

impl Found {
    /// `built_in` with the outside modules behind them.
    #[must_use]
    pub fn beside(&self, mut built_in: Vec<Box<dyn Module>>) -> Vec<Box<dyn Module>> {
        for package in &self.packages {
            built_in.push(Box::new(package.clone()));
        }
        built_in
    }

    /// Whether an instance administrator may install more.
    #[must_use]
    pub const fn installs(&self) -> bool {
        self.installs
    }

    /// The folders that were left out, each with the reason.
    #[must_use]
    pub fn left_out(&self) -> &[(PathBuf, String)] {
        &self.left_out
    }

    /// The IDs that the left-out packages give, and the names of their folders, because a
    /// broken package may not tell its ID.
    #[must_use]
    pub fn claimed(&self) -> Vec<String> {
        let folders = self.left_out.iter();
        folders
            .flat_map(|(folder, _)| {
                let name = folder.file_name().and_then(|name| name.to_str());
                [Package::claimed_id(folder), name.map(str::to_owned)]
            })
            .flatten()
            .collect()
    }

    /// Logs what was found. Packages are read before logging is set up, because they can have
    /// a configuration section of their own.
    pub fn report(&self) {
        for package in &self.packages {
            tracing::info!(
                module = package.id(),
                version = package.version(),
                sha256 = package.digest(),
                "loaded a module from the folder"
            );
        }
        for (folder, reason) in &self.left_out {
            tracing::error!(folder = %folder.display(), reason, "left a module out");
        }
    }
}

/// Reads the folder that `sources` name. A package that cannot run beside `built_in` is left
/// out, so a faulty one never keeps a household from its data.
///
/// # Errors
///
/// A configuration that cannot be read.
pub async fn find(
    sources: &Sources,
    built_in: fn() -> Vec<Box<dyn Module>>,
) -> Result<Found, ConfigError> {
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let config: WasmModulesConfig = sections
        .load(sources)?
        .section(WasmModulesConfig::SECTION)?;
    let mut found = Found {
        installs: config.install,
        ..Found::default()
    };
    let Some(folder) = config.folder else {
        return Ok(found);
    };
    let packages = match packages(&folder).await {
        Ok(packages) => packages,
        Err(error) => {
            found.left_out.push((folder, error.to_string()));
            return Ok(found);
        }
    };
    let host = match Host::new(Limits::default()) {
        Ok(host) => host,
        Err(error) => {
            found.left_out.push((folder, format!("{error:#}")));
            return Ok(found);
        }
    };
    for folder in packages {
        let package = match Package::read(&host, &folder).await {
            Ok(package) => package,
            Err(error) => {
                found.left_out.push((folder, error.to_string()));
                continue;
            }
        };
        // Everything that would stop the server later stops this package here.
        let mut modules = found.beside(built_in());
        modules.push(Box::new(package.clone()));
        match server::openapi_document(modules, "0.0.0") {
            Ok(_) => found.packages.push(package),
            Err(error) => found.left_out.push((folder, error.to_string())),
        }
    }
    Ok(found)
}

/// Accepts the configuration sections of packages that were left out, so that they do not stop
/// the server. Nobody can say which those are while the folder cannot be read.
pub(crate) fn tolerate(config: &mut Config) -> Result<(), ConfigError> {
    let section: WasmModulesConfig = config.section(WasmModulesConfig::SECTION)?;
    let Some(folder) = section.folder else {
        return Ok(());
    };
    let named = config.named_modules();
    let entries = folder.read_dir();
    let readable = entries.is_ok();
    // A renamed folder is left out too, and its section has the ID of the module.
    let claimed: Vec<_> = entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|_| !named.is_empty())
        .filter_map(|entry| Package::claimed_id(&entry.path()))
        .collect();
    for id in named {
        if !readable || folder.join(&id).symlink_metadata().is_ok() || claimed.contains(&id) {
            config.tolerate_module(&id);
        }
    }
    Ok(())
}

/// The folders in `folder`, in the order of their names.
async fn packages(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut entries = tokio::fs::read_dir(folder).await?;
    let mut packages = Vec::new();
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        // One that cannot be read is left out by name later, for example a broken link.
        if tokio::fs::metadata(&path)
            .await
            .map_or(true, |about| about.is_dir())
        {
            packages.push(path);
        }
    }
    packages.sort();
    Ok(packages)
}
