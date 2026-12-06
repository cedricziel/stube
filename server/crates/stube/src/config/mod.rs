//! Server configuration: built-in defaults, overridden by the TOML file,
//! overridden by `STUBE_*` environment variables.
//!
//! Each owner registers its section (or subsection, such as `server.cors`) in
//! [`ConfigSections`] before loading; [`Config::section`] extracts a typed
//! section and [`Config::check_unknown`] reports keys no owner claimed.

mod core;
mod env;

use std::collections::BTreeMap;
use std::path::PathBuf;

use figment::Figment;
use figment::providers::{Format, Toml};
use serde::de::DeserializeOwned;

pub use self::core::{CoreConfig, DatabaseConfig, LogFormat, ObservabilityConfig, ServerConfig};
use self::env::{EnvProvider, ListenAlias};

/// Where the configuration comes from: the process arguments, environment and
/// working directory, injectable for tests.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    /// The path given with `--config`.
    pub config_arg: Option<PathBuf>,
    /// The environment variables.
    pub env: BTreeMap<String, String>,
    /// The directory relative paths resolve against.
    pub cwd: PathBuf,
}

/// A configuration error, naming the key and where its value came from.
///
/// Messages never contain the value of a secret key.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    /// A value has the wrong type or fails validation.
    #[error("invalid configuration value `{key}` (from {origin}): {reason}")]
    Invalid {
        /// The dotted key path.
        key: String,
        /// The file path or environment variable that set the value.
        origin: String,
        /// What is wrong, without the value of a secret.
        reason: String,
    },
    /// The same section path was registered twice.
    #[error("configuration section `{path}` is registered twice")]
    DuplicateSection {
        /// The dotted section path.
        path: String,
    },
}

type Probe = Box<dyn Fn(&figment::value::Value) -> Vec<String> + Send + Sync>;

struct Section {
    path: String,
    secret_keys: Vec<String>,
    /// Reports the keys the section's type ignores; `None` accepts any key.
    #[expect(dead_code, reason = "read by the unknown-key check (task 3.4)")]
    probe: Option<Probe>,
}

impl std::fmt::Debug for Section {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Section")
            .field("path", &self.path)
            .field("secret_keys", &self.secret_keys)
            .finish_non_exhaustive()
    }
}

/// The registry of configuration sections and their owners.
#[derive(Debug, Default)]
pub struct ConfigSections {
    sections: Vec<Section>,
}

impl ConfigSections {
    /// Registers the section at dotted `path` (a subsection such as
    /// `server.cors` is allowed) deserialized as `T`, with the given keys
    /// marked secret.
    ///
    /// # Errors
    ///
    /// [`ConfigError::DuplicateSection`] when `path` is already registered.
    pub fn register<T: DeserializeOwned + 'static>(
        &mut self,
        path: &str,
        secret_keys: &[&str],
    ) -> Result<(), ConfigError> {
        self.insert(path, secret_keys, Some(Box::new(probe::<T>)))
    }

    /// Registers the section `[modules.<id>]` of a compiled-in module; the
    /// module validates its own keys.
    ///
    /// # Errors
    ///
    /// [`ConfigError::DuplicateSection`] when the module is already registered.
    pub fn register_module(&mut self, id: &str, secret_keys: &[&str]) -> Result<(), ConfigError> {
        self.insert(&format!("modules.{id}"), secret_keys, None)
    }

    fn insert(
        &mut self,
        path: &str,
        secret_keys: &[&str],
        probe: Option<Probe>,
    ) -> Result<(), ConfigError> {
        if self.sections.iter().any(|s| s.path == path) {
            return Err(ConfigError::DuplicateSection { path: path.into() });
        }
        self.sections.push(Section {
            path: path.into(),
            secret_keys: secret_keys.iter().map(|k| (*k).into()).collect(),
            probe,
        });
        Ok(())
    }

    /// Reads the configuration file and environment.
    ///
    /// # Errors
    ///
    /// Any [`ConfigError`] found while reading the sources.
    pub fn load(self, sources: &Sources) -> Result<Config, ConfigError> {
        let file = sources.cwd.join("stube.toml");
        let mut figment = Figment::new();
        if file.is_file() {
            figment = figment.merge(Toml::file_exact(file));
        }
        let figment = figment
            .merge(ListenAlias::new(&sources.env))
            .merge(EnvProvider::new(&sources.env));
        Ok(Config {
            figment,
            sections: self,
        })
    }
}

/// Loaded configuration sources, read section by section.
#[derive(Debug)]
pub struct Config {
    figment: Figment,
    #[expect(dead_code, reason = "read by the unknown-key check (task 3.4)")]
    sections: ConfigSections,
}

impl Config {
    /// Extracts the section at dotted `path`; missing keys take the type's
    /// defaults.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Invalid`] naming the key and its source when a value
    /// has the wrong type.
    pub fn section<T: DeserializeOwned + Default>(&self, path: &str) -> Result<T, ConfigError> {
        if !self.figment.contains(path) {
            return Ok(T::default());
        }
        self.figment
            .extract_inner(path)
            .map_err(|e| self.invalid(&e))
    }

    fn invalid(&self, error: &figment::Error) -> ConfigError {
        let key = error.path.join(".");
        ConfigError::Invalid {
            origin: self.origin(&key, error.metadata.as_ref()),
            reason: error.kind.to_string(),
            key,
        }
    }

    /// Names where the value at `key` came from: the file path or the
    /// environment variable.
    fn origin(&self, key: &str, metadata: Option<&figment::Metadata>) -> String {
        let Some(metadata) = metadata.or_else(|| self.figment.find_metadata(key)) else {
            return "defaults".into();
        };
        if let Some(figment::Source::File(path)) = &metadata.source {
            return path.display().to_string();
        }
        let keys: Vec<&str> = key.split('.').collect();
        metadata.interpolate(&figment::Profile::Default, &keys)
    }
}

/// Deserializes `value` as `T` and returns the keys `T` ignored. Type errors
/// are left to [`Config::section`].
fn probe<T: DeserializeOwned + 'static>(value: &figment::value::Value) -> Vec<String> {
    let mut ignored = Vec::new();
    let _ = serde_ignored::deserialize::<_, _, T>(value, |path| {
        ignored.push(path.to_string().replace("?.", ""));
    });
    ignored
}

#[cfg(test)]
mod tests;
