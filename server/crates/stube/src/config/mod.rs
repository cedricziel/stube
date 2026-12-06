//! Server configuration: built-in defaults, overridden by the TOML file,
//! overridden by `STUBE_*` environment variables.
//!
//! Each owner registers its section (or subsection, such as `server.cors`) in
//! [`ConfigSections`] before loading; [`Config::section`] extracts a typed
//! section and [`Config::check_unknown`] reports keys no owner claimed.

mod core;
mod env;
mod secret;

use std::collections::BTreeMap;
use std::path::PathBuf;

use figment::Figment;
use figment::providers::{Format, Toml};
use serde::de::DeserializeOwned;

pub use self::core::{CoreConfig, DatabaseConfig, LogFormat, ObservabilityConfig, ServerConfig};
use self::env::{EnvProvider, ListenAlias, SecretFiles};
pub use self::secret::Secret;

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

impl Sources {
    /// Reads the process arguments, environment and working directory.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Argument`] for an unknown or incomplete argument.
    pub fn from_process() -> Result<Self, ConfigError> {
        Ok(Self {
            config_arg: parse_args(std::env::args().skip(1))?,
            env: std::env::vars_os()
                .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                .collect(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        })
    }

    /// The configuration file: `--config`, else `STUBE_CONFIG`, else
    /// `./stube.toml` if it exists.
    fn file(&self) -> Result<Option<PathBuf>, ConfigError> {
        let named = self
            .config_arg
            .clone()
            .or_else(|| self.env.get("STUBE_CONFIG").map(PathBuf::from));
        let Some(named) = named else {
            let conventional = self.cwd.join("stube.toml");
            return Ok(conventional.is_file().then_some(conventional));
        };
        let path = self.cwd.join(named);
        if path.is_file() {
            Ok(Some(path))
        } else {
            Err(ConfigError::MissingFile { path })
        }
    }
}

/// Parses the server's arguments: `--config <path>` or `--config=<path>`.
///
/// # Errors
///
/// [`ConfigError::Argument`] for an unknown argument or a missing path.
pub fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Option<PathBuf>, ConfigError> {
    let mut args = args.into_iter();
    let mut config = None;
    while let Some(arg) = args.next() {
        if let Some(path) = arg.strip_prefix("--config=") {
            config = Some(PathBuf::from(path));
        } else if arg == "--config" {
            let path = args.next().ok_or(ConfigError::Argument {
                reason: "`--config` needs a path".into(),
            })?;
            config = Some(PathBuf::from(path));
        } else {
            return Err(ConfigError::Argument {
                reason: format!("unknown argument `{arg}`; usage: stube [--config <path>]"),
            });
        }
    }
    Ok(config)
}

/// A configuration error, naming the key and where its value came from.
///
/// Messages never contain the value of a secret key.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    /// A command-line argument is unknown or incomplete.
    #[error("{reason}")]
    Argument {
        /// What is wrong.
        reason: String,
    },
    /// The configuration file named by `--config` or `STUBE_CONFIG` does not
    /// exist.
    #[error("configuration file {} does not exist", path.display())]
    MissingFile {
        /// The file path.
        path: PathBuf,
    },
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
    /// Both a secret variable and its `_FILE` variant are set.
    #[error("both {var} and {file_var} are set; set only one")]
    SecretConflict {
        /// The variable holding the value.
        var: String,
        /// The variable naming a file holding the value.
        file_var: String,
    },
    /// The file named by a `_FILE` variable cannot be read.
    #[error("cannot read the file {} named by {var}: {reason}", path.display())]
    SecretFile {
        /// The `_FILE` variable.
        var: String,
        /// The file path.
        path: PathBuf,
        /// Why reading failed.
        reason: String,
    },
    /// A required value is not set.
    #[error("`{key}` is required: {reason}; set it in the configuration file or with {var}")]
    Missing {
        /// The dotted key path.
        key: String,
        /// The environment variable that sets it.
        var: String,
        /// Why it is required.
        reason: String,
    },
    /// A key no registered section accepts.
    #[error("unknown configuration key `{key}` (from {origin})")]
    UnknownKey {
        /// The dotted key path.
        key: String,
        /// The file path or environment variable that set it.
        origin: String,
    },
    /// A key outside any section.
    #[error("configuration key `{key}` (from {origin}) must be inside a section{}", suggestion.as_ref().map(|s| format!("; did you mean `{s}`?")).unwrap_or_default())]
    TopLevelKey {
        /// The key.
        key: String,
        /// The file path or environment variable that set it.
        origin: String,
        /// The section key it probably belongs to.
        suggestion: Option<String>,
    },
    /// A `[modules.<id>]` section for a module that is not compiled in.
    #[error(
        "configuration section `modules.{id}` (from {origin}) names a module that is not compiled in"
    )]
    UnknownModule {
        /// The module id.
        id: String,
        /// The file path or environment variable that set it.
        origin: String,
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

    /// The full dotted paths of every registered secret key.
    fn secret_paths(&self) -> Vec<String> {
        self.sections
            .iter()
            .flat_map(|s| s.secret_keys.iter().map(|k| format!("{}.{k}", s.path)))
            .collect()
    }

    fn find(&self, path: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.path == path)
    }

    /// Whether a section is registered at `path` or below it.
    fn covers(&self, path: &str) -> bool {
        let prefix = format!("{path}.");
        self.sections
            .iter()
            .any(|s| s.path == path || s.path.starts_with(&prefix))
    }

    /// Whether `key` is a secret key or lies inside one.
    fn is_secret(&self, key: &str) -> bool {
        self.secret_paths()
            .iter()
            .any(|p| key == p || key.starts_with(&format!("{p}.")))
    }

    /// Reads the configuration file and environment.
    ///
    /// # Errors
    ///
    /// Any [`ConfigError`] found while reading the sources.
    pub fn load(self, sources: &Sources) -> Result<Config, ConfigError> {
        let mut figment = Figment::new();
        if let Some(file) = sources.file()? {
            figment = figment.merge(Toml::file_exact(file));
        }
        let secret_files = SecretFiles::read(&sources.env, &self.secret_paths())?;
        let figment = figment
            .merge(ListenAlias::new(&sources.env))
            .merge(EnvProvider::new(&sources.env, &secret_files))
            .merge(secret_files);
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
            .focus(path)
            .extract()
            .map_err(|e| self.invalid(path, &e))
    }

    /// Reports the first key no registered section accepts. Call it after
    /// every owner registered and every module validated its section.
    ///
    /// # Errors
    ///
    /// [`ConfigError::UnknownKey`], [`ConfigError::TopLevelKey`] or
    /// [`ConfigError::UnknownModule`] naming the key and its source.
    pub fn check_unknown(&self) -> Result<(), ConfigError> {
        let root: figment::value::Dict =
            self.figment.extract().map_err(|e| self.invalid("", &e))?;
        for (key, value) in &root {
            self.check_path(key, value)?;
        }
        Ok(())
    }

    fn check_path(&self, path: &str, value: &figment::value::Value) -> Result<(), ConfigError> {
        if let Some(section) = self.sections.find(path) {
            let Some(probe) = &section.probe else {
                return Ok(());
            };
            for ignored in probe(value) {
                let key = format!("{path}.{ignored}");
                if !self.sections.covers(&key) {
                    return Err(self.unknown(&key));
                }
                if let Ok(inner) = self.figment.find_value(&key) {
                    self.check_path(&key, &inner)?;
                }
            }
            return Ok(());
        }
        if path != "modules" && !self.sections.covers(path) {
            return Err(self.unknown(path));
        }
        let figment::value::Value::Dict(_, children) = value else {
            return Err(ConfigError::Invalid {
                origin: self.origin(path, None),
                reason: "expected a table".into(),
                key: path.into(),
            });
        };
        for (child, inner) in children {
            self.check_path(&format!("{path}.{child}"), inner)?;
        }
        Ok(())
    }

    fn unknown(&self, key: &str) -> ConfigError {
        let origin = self.origin(key, None);
        if let Some(id) = key.strip_prefix("modules.") {
            return ConfigError::UnknownModule {
                id: id.into(),
                origin,
            };
        }
        if key.contains('.') {
            return ConfigError::UnknownKey {
                key: key.into(),
                origin,
            };
        }
        ConfigError::TopLevelKey {
            key: key.into(),
            suggestion: self.suggest(key),
            origin,
        }
    }

    /// The section key a misplaced top-level `key` probably belongs to: the
    /// first section whose type accepts it.
    fn suggest(&self, key: &str) -> Option<String> {
        let value = self.figment.find_value(key).ok()?;
        let mut probe_input = figment::value::Dict::new();
        probe_input.insert(key.into(), value);
        let probe_input = figment::value::Value::from(probe_input);
        self.sections.sections.iter().find_map(|section| {
            let probe = section.probe.as_ref()?;
            (!probe(&probe_input).contains(&key.to_owned()))
                .then(|| format!("{}.{key}", section.path))
        })
    }

    /// Rebuilds a figment error for the section at `section`, naming the
    /// full key and its source.
    fn invalid(&self, section: &str, error: &figment::Error) -> ConfigError {
        let key = std::iter::once(section)
            .filter(|s| !s.is_empty())
            .chain(error.path.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(".");
        let reason = if self.sections.is_secret(&key) {
            redacted_reason(&error.kind)
        } else {
            error.kind.to_string()
        };
        ConfigError::Invalid {
            origin: self.origin(&key, error.metadata.as_ref()),
            reason,
            key,
        }
    }

    /// Names where the value at `key` came from: the file path or the
    /// environment variable.
    pub(crate) fn origin(&self, key: &str, metadata: Option<&figment::Metadata>) -> String {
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

/// Describes what is wrong with a secret value without the value.
fn redacted_reason(kind: &figment::error::Kind) -> String {
    use figment::error::Kind;
    match kind {
        Kind::InvalidType(_, expected) => format!("invalid type: expected {expected}"),
        Kind::InvalidValue(_, expected) => format!("invalid value: expected {expected}"),
        Kind::InvalidLength(_, expected) => format!("invalid length: expected {expected}"),
        _ => "invalid value".into(),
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
