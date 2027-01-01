//! Modules that were built outside Stube: from the folder the operator names (change
//! `wasm-modules`, design D3), and the versions that an instance administrator approved
//! (change `module-installation`, design D1).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use stube_db::DbError;
use stube_db::module_packages::{self, Approved, Installed};
use stube_sdk::Module;
use stube_sdk::db::sqlx;
use stube_wasm::{Host, Limits, Package};
use uuid::Uuid;

use crate::config::{
    Config, ConfigError, ConfigSections, DatabaseConfig, Sources, register_sections,
};
use crate::module_packages::Beside;
use crate::server::{self, Loaded};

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

/// How long a start waits for a connection to read what is installed. `/healthz` answers only
/// after it.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long it waits for everything, which can be several large files.
const READING: Duration = Duration::from_secs(30);

/// Why an approved version does not run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeftOut {
    /// Its files are not the ones that were approved.
    Damaged,
    /// The operator's folder has a module with this ID.
    Folder,
    /// The operator's folder cannot be read, and may have one.
    FolderUnread,
    /// The configuration switches the module off.
    Disabled,
    /// It does not fit this server any more.
    Unfit,
}

/// What a process did with the approved versions when it started.
#[derive(Debug, Clone, Default)]
pub struct AtStart {
    /// The versions that run, with the IDs of their modules.
    pub(crate) running: BTreeMap<Uuid, &'static str>,
    /// The versions that do not.
    pub(crate) left_out: BTreeMap<Uuid, LeftOut>,
    /// The database did not answer, so there may be others.
    pub(crate) unread: bool,
}

impl AtStart {
    /// Takes out the versions of modules that the configuration switches off.
    pub(crate) fn disable(&mut self, enabled: impl Fn(&str) -> bool) {
        let off = self.running.extract_if(.., |_, module| !enabled(module));
        self.left_out
            .extend(off.map(|(id, _)| (id, LeftOut::Disabled)));
    }
}

/// The modules from outside: those that this server can run, and why it left out the others.
#[derive(Debug, Default)]
pub struct Found {
    installs: bool,
    packages: Vec<Package>,
    left_out: Vec<(PathBuf, String)>,
    /// Nobody can say which modules the folder has.
    folder_unread: bool,
    installed: Vec<Package>,
    known: Vec<String>,
    at_start: AtStart,
    /// What to log about the approved versions.
    troubles: Vec<(String, String)>,
    /// Why they were not read.
    unread: Option<String>,
}

impl Found {
    /// `built_in` with the outside modules behind them.
    #[must_use]
    pub fn beside(&self, mut built_in: Vec<Box<dyn Module>>) -> Vec<Box<dyn Module>> {
        for package in self.packages.iter().chain(&self.installed) {
            built_in.push(Box::new(package.clone()));
        }
        built_in
    }

    /// `built_in` with the operator's modules behind them: what a new version has to fit
    /// beside. A module that is installed already may get a new version.
    fn beside_the_folder(&self, mut built_in: Vec<Box<dyn Module>>) -> Vec<Box<dyn Module>> {
        for package in &self.packages {
            built_in.push(Box::new(package.clone()));
        }
        built_in
    }

    /// Lets an instance administrator install more into the server `loaded`, unless the
    /// operator switched that off.
    #[must_use]
    pub fn equip(self, loaded: Loaded, built_in: fn() -> Vec<Box<dyn Module>>) -> Loaded {
        if !self.installs {
            return loaded;
        }
        loaded.installing(Arc::new(Beside {
            claimed: self.claimed(),
            modules: Box::new(move || self.beside_the_folder(built_in())),
        }))
    }

    /// Why the approved versions could not be read.
    pub(crate) fn unread(&self) -> Option<&str> {
        self.unread.as_deref()
    }

    /// The IDs of the modules that ever had an approved version.
    pub(crate) fn known(&self) -> &[String] {
        &self.known
    }

    /// What became of the approved versions.
    pub(crate) const fn at_start(&self) -> &AtStart {
        &self.at_start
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
        for package in &self.installed {
            tracing::info!(
                module = package.id(),
                version = package.version(),
                "loaded an installed module"
            );
        }
        for (module, reason) in &self.troubles {
            tracing::error!(module, reason, "left an installed module out");
        }
        if let Some(error) = &self.unread {
            tracing::warn!(error, "the installed modules could not be read");
        }
        for (folder, reason) in &self.left_out {
            tracing::error!(folder = %folder.display(), reason, "left a module out");
        }
    }
}

/// Reads the folder that `sources` name and the approved versions. A package that cannot run
/// beside `built_in` is left out, so a faulty one never keeps a household from its data.
///
/// # Errors
///
/// A configuration that cannot be read.
pub async fn find(
    sources: &Sources,
    built_in: fn() -> Vec<Box<dyn Module>>,
) -> Result<Found, ConfigError> {
    let (config, database) = configured(sources)?;
    let mut found = in_folder(&config, built_in).await;
    let installed = match installed(&database, config.install, READING).await {
        Ok(installed) => installed,
        Err(error) => {
            // With installing off, the next start would not load any either.
            found.at_start.unread = config.install;
            found.unread = Some(error.to_string());
            return Ok(found);
        }
    };
    found.known = installed.known;
    found.install(installed.approved, built_in).await;
    Ok(found)
}

/// [`find`] for a command that serves nobody: it loads no approved version and only knows
/// their IDs, so none can stand in its way.
///
/// # Errors
///
/// A configuration that cannot be read.
pub(crate) async fn find_for_command(
    sources: &Sources,
    built_in: fn() -> Vec<Box<dyn Module>>,
) -> Result<Found, ConfigError> {
    let (config, database) = configured(sources)?;
    let mut found = in_folder(&config, built_in).await;
    match installed(&database, false, READING).await {
        Ok(installed) => found.known = installed.known,
        Err(error) => found.unread = Some(error.to_string()),
    }
    Ok(found)
}

fn configured(sources: &Sources) -> Result<(WasmModulesConfig, DatabaseConfig), ConfigError> {
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let config = sections.load(sources)?;
    Ok((
        config.section(WasmModulesConfig::SECTION)?,
        config.section("database")?,
    ))
}

/// What the database has, unless reading it takes longer than `limit`.
async fn installed(
    database: &DatabaseConfig,
    files: bool,
    limit: Duration,
) -> Result<Installed, DbError> {
    // Without an address the start ends soon, with a better message.
    let url = database.url.as_ref().map_or("", |url| url.expose());
    let patience = PATIENCE.min(database.connect_timeout);
    let reading = module_packages::installed(url, patience, files);
    tokio::time::timeout(limit, reading)
        .await
        .unwrap_or_else(|_| Err(sqlx::Error::PoolTimedOut.into()))
}

impl Found {
    /// Loads the `approved` versions behind the operator's modules.
    async fn install(&mut self, approved: Vec<Approved>, built_in: fn() -> Vec<Box<dyn Module>>) {
        if approved.is_empty() {
            return;
        }
        let host = Host::new(Limits::default());
        let claimed = self.claimed();
        for version in approved {
            let id = version.id;
            let module = version.module_id.clone();
            let in_folder = self.packages.iter().any(|package| package.id() == module);
            let loaded = if self.folder_unread {
                let reason = "the folder cannot be read, and may have a module with its ID";
                Err((LeftOut::FolderUnread, reason.into()))
            } else if in_folder || claimed.contains(&module) {
                Err((
                    LeftOut::Folder,
                    "the folder has a module with its ID".into(),
                ))
            } else {
                match &host {
                    Ok(host) => self.load(host, version, built_in).await,
                    Err(error) => Err((LeftOut::Unfit, format!("{error:#}"))),
                }
            };
            match loaded {
                Ok(package) => {
                    self.at_start.running.insert(id, package.id());
                    self.installed.push(package);
                }
                Err((why, reason)) => {
                    self.at_start.left_out.insert(id, why);
                    self.troubles.push((module, reason));
                }
            }
        }
    }

    async fn load(
        &self,
        host: &Host,
        version: Approved,
        built_in: fn() -> Vec<Box<dyn Module>>,
    ) -> Result<Package, (LeftOut, String)> {
        let unfit = |error: &dyn std::fmt::Display| (LeftOut::Unfit, error.to_string());
        let (intact, version) = tokio::task::spawn_blocking(move || {
            let digest = module_packages::digest(&version.manifest, &version.component);
            (version.sha256 == digest, version)
        })
        .await
        .map_err(|error| unfit(&error))?;
        if !intact {
            let reason = "its files are not the ones that were approved";
            return Err((LeftOut::Damaged, reason.into()));
        }
        let package = Package::from_files(host, &version.manifest, &version.component)
            .await
            .map_err(|error| unfit(&error))?;
        let mut modules = self.beside(built_in());
        modules.push(Box::new(package.clone()));
        server::openapi_document(modules, "0.0.0").map_err(|error| unfit(&error))?;
        Ok(package)
    }
}

/// The packages of the folder that `config` names.
async fn in_folder(config: &WasmModulesConfig, built_in: fn() -> Vec<Box<dyn Module>>) -> Found {
    let mut found = Found {
        installs: config.install,
        ..Found::default()
    };
    let Some(folder) = config.folder.clone() else {
        return found;
    };
    let packages = match packages(&folder).await {
        Ok(packages) => packages,
        Err(error) => {
            found.folder_unread = true;
            found.left_out.push((folder, error.to_string()));
            return found;
        }
    };
    let host = match Host::new(Limits::default()) {
        Ok(host) => host,
        Err(error) => {
            found.left_out.push((folder, format!("{error:#}")));
            return found;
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
    found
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

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use super::*;

    /// The server's own `statement_timeout` cannot end this: the database is silent.
    #[tokio::test]
    async fn database_that_stops_answering_does_not_hold_up_the_start() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let silent = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut read = [0; 1024];
            assert_ne!(stream.read(&mut read).await.unwrap(), 0);
            // Signed in, and ready for a query.
            let ready = b"R\0\0\0\x08\0\0\0\0Z\0\0\0\x05I";
            stream.write_all(ready).await.unwrap();
            let asked = stream.read(&mut read).await.unwrap();
            (asked, stream)
        });
        let url = format!("postgres://stube@{address}/stube?sslmode=disable");
        let database = serde_json::from_value(serde_json::json!({ "url": url })).unwrap();
        let reading = installed(&database, true, Duration::from_secs(3));
        let read = tokio::time::timeout(Duration::from_secs(20), reading).await;
        assert!(read.expect("the limit ends it").is_err());
        let (asked, _stream) = silent.await.unwrap();
        assert_ne!(asked, 0, "it got as far as a query");
    }
}
