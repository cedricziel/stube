//! Server configuration: built-in defaults, overridden by the TOML file,
//! overridden by `STUBE_*` environment variables.
//!
//! Each owner registers its section (or subsection, such as `server.cors`) in
//! [`ConfigSections`] before loading; [`Config::section`] extracts a typed
//! section and [`Config::check_unknown`] reports keys no owner claimed.

mod core;
mod duration;
mod env;
mod secret;

use std::collections::BTreeMap;
use std::path::PathBuf;

use figment::Figment;
use figment::providers::{Format, Toml};
use serde::de::DeserializeOwned;

pub use self::core::{CoreConfig, DatabaseConfig, LogFormat, ObservabilityConfig, ServerConfig};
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
    /// The process environment and working directory, with `--config` as parsed by the
    /// caller (a subcommand parses its own arguments).
    #[must_use]
    pub fn with_config(config_arg: Option<PathBuf>) -> Self {
        Self {
            config_arg,
            env: std::env::vars_os()
                .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
                .collect(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    }

    /// Reads the process arguments, environment and working directory.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Argument`] for an unknown or incomplete argument.
    pub fn from_process() -> Result<Self, ConfigError> {
        Ok(Self::with_config(parse_args(
            std::env::args_os().skip(1).map(|arg| {
                arg.into_string().map_err(|arg| ConfigError::Argument {
                    reason: format!("argument {} is not valid UTF-8", arg.display()),
                })
            }),
        )?))
    }

    /// The configuration file: `--config`, else `STUBE_CONFIG`, else
    /// `./stube.toml` if it exists.
    pub(crate) fn file(&self) -> Result<Option<PathBuf>, ConfigError> {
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
pub fn parse_args(
    args: impl IntoIterator<Item = Result<String, ConfigError>>,
) -> Result<Option<PathBuf>, ConfigError> {
    let mut args = args.into_iter();
    let mut config = None;
    while let Some(arg) = args.next() {
        let arg = arg?;
        if let Some(path) = arg.strip_prefix("--config=") {
            config = Some(PathBuf::from(path));
        } else if arg == "--config" {
            let path = args.next().ok_or(ConfigError::Argument {
                reason: "`--config` needs a path".into(),
            })??;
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
    /// A configuration source cannot be read, such as a TOML syntax error.
    #[error("cannot read the configuration from {origin}: {reason}")]
    Source {
        /// The file path or source name.
        origin: String,
        /// What is wrong.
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
    #[error("configuration key `{key}` (from {origin}) must be inside a section{}", suggestion.as_ref().map_or_default(|s| format!("; did you mean `{s}`?")))]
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
}

/// Registers every section the server binary owns or links in: the core
/// sections, `[server.cors]`, `[server.rate_limit]`, `[identity]`, `[authz]` and
/// `[blobs]`. Module sections are registered separately.
pub fn register_sections(sections: &mut ConfigSections) {
    CoreConfig::register(sections);
    sections.register::<stube_blobs::BlobsConfig>(
        stube_blobs::BlobsConfig::SECTION,
        stube_blobs::BlobsConfig::SECRET_KEYS,
    );
    sections.register::<stube_gateway::CorsConfig>(
        stube_gateway::CorsConfig::SECTION,
        stube_gateway::CorsConfig::SECRET_KEYS,
    );
    sections.register::<stube_egress::HttpOutboundConfig>(
        stube_egress::HttpOutboundConfig::SECTION,
        stube_egress::HttpOutboundConfig::SECRET_KEYS,
    );
    sections.register::<stube_gateway::RateLimitConfig>(
        stube_gateway::RateLimitConfig::SECTION,
        stube_gateway::RateLimitConfig::SECRET_KEYS,
    );
    sections.register::<stube_identity::IdentityConfig>(
        stube_identity::IdentityConfig::SECTION,
        stube_identity::IdentityConfig::SECRET_KEYS,
    );
    sections.register::<stube_mcp::config::McpConfig>(
        stube_mcp::config::McpConfig::SECTION,
        stube_mcp::config::McpConfig::SECRET_KEYS,
    );
    sections.register::<stube_search::SearchConfig>(
        stube_search::SearchConfig::SECTION,
        stube_search::SearchConfig::SECRET_KEYS,
    );
    sections.register::<stube_jobs::config::JobsConfig>(
        stube_jobs::config::JobsConfig::SECTION,
        stube_jobs::config::JobsConfig::SECRET_KEYS,
    );
    sections.register::<stube_authz::AuthzConfig>(
        stube_authz::AuthzConfig::SECTION,
        stube_authz::AuthzConfig::SECRET_KEYS,
    );
    sections.register::<crate::scratch::ScratchConfig>(crate::scratch::ScratchConfig::SECTION, &[]);
    sections.register::<crate::wasm_modules::WasmModulesConfig>(
        crate::wasm_modules::WasmModulesConfig::SECTION,
        &[],
    );
    sections.register::<stube_web::WebConfig>(
        stube_web::WebConfig::SECTION,
        stube_web::WebConfig::SECRET_KEYS,
    );
}

/// The namespace of module sections, `[modules.<id>]`.
const MODULES: &str = "modules";

/// Reports the keys a section's type ignores.
type Probe = fn(&figment::value::Value) -> Vec<String>;

#[derive(Debug)]
struct Section {
    path: String,
    /// `None` accepts any key (module sections validate their own).
    probe: Option<Probe>,
}

/// The registry of configuration sections and their owners.
#[derive(Debug, Default)]
pub struct ConfigSections {
    sections: Vec<Section>,
    /// Full dotted paths of every secret key.
    secrets: Vec<String>,
}

impl ConfigSections {
    /// Registers the section at dotted `path` (a subsection such as
    /// `server.cors` is allowed) deserialized as `T`, with the given keys
    /// marked secret.
    ///
    /// # Panics
    ///
    /// When `path` is already registered: two owners claim one section.
    pub fn register<T: DeserializeOwned>(&mut self, path: &str, secret_keys: &[&str]) {
        self.insert(path, secret_keys, Some(probe::<T>));
    }

    /// Registers the section `[modules.<id>]` of a compiled-in module; the
    /// module validates its own keys.
    ///
    /// # Panics
    ///
    /// When the module is already registered.
    pub fn register_module(&mut self, id: &str, secret_keys: &[&str]) {
        self.insert(&format!("{MODULES}.{id}"), secret_keys, None);
    }

    fn insert(&mut self, path: &str, secret_keys: &[&str], probe: Option<Probe>) {
        assert!(
            self.find(path).is_none(),
            "configuration section `{path}` is registered twice"
        );
        self.secrets
            .extend(secret_keys.iter().map(|k| format!("{path}.{k}")));
        self.sections.push(Section {
            path: path.into(),
            probe,
        });
    }

    fn find(&self, path: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.path == path)
    }

    /// Whether a section is registered at `path` or below it; the module
    /// namespace always is.
    fn covers(&self, path: &str) -> bool {
        path == MODULES || self.sections.iter().any(|s| is_within(&s.path, path))
    }

    /// Whether `key` is a secret key or lies inside one.
    fn is_secret(&self, key: &str) -> bool {
        self.secrets.iter().any(|p| is_within(key, p))
    }

    /// Reads the configuration file and environment.
    ///
    /// # Errors
    ///
    /// Any [`ConfigError`] found while reading the sources.
    pub fn load(self, sources: &Sources) -> Result<Config, ConfigError> {
        let mut figment = Figment::new();
        let file = sources.file()?;
        if let Some(file) = &file {
            figment = figment.merge(Toml::file_exact(file));
        }
        let secret_files = env::secret_files(sources, &self.secrets)?;
        let files = file.into_iter().chain(secret_files.read).collect();
        let figment = figment
            .merge(env::listen_alias(&sources.env))
            .merge(env::variables(
                &sources.env,
                &secret_files.names,
                &self.secrets,
            ))
            .merge(secret_files.vars);
        Ok(Config {
            figment,
            sections: self,
            files,
        })
    }
}

/// Loaded configuration sources, read section by section.
#[derive(Debug)]
pub struct Config {
    figment: Figment,
    sections: ConfigSections,
    files: Vec<PathBuf>,
}

impl Config {
    /// The files the settings were read from: the configuration file and every file a
    /// `STUBE_<KEY>_FILE` variable names.
    pub(crate) fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// Extracts the section at dotted `path`; missing keys take the type's
    /// defaults.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Invalid`] naming the key and its source when a value
    /// has the wrong type.
    pub fn section<T: DeserializeOwned + Default>(&self, path: &str) -> Result<T, ConfigError> {
        match self.figment.find_value(path) {
            Ok(value) => self.expect_table(path, &value)?,
            Err(e) if matches!(e.kind, figment::error::Kind::MissingField(_)) => {
                return Ok(T::default());
            }
            Err(e) => return Err(self.invalid("", &e)),
        }
        self.figment
            .focus(path)
            .extract()
            .map_err(|e| self.invalid(path, &e))
    }

    /// Fails unless the value at a section path is a table.
    fn expect_table(&self, path: &str, value: &figment::value::Value) -> Result<(), ConfigError> {
        if matches!(value, figment::value::Value::Dict(..)) {
            return Ok(());
        }
        Err(ConfigError::Invalid {
            origin: self.origin(path, None),
            reason: "expected a table".into(),
            key: path.into(),
        })
    }

    /// The values of every registered secret key that is set, for log redaction.
    /// Tables under a secret key contribute all their values. Booleans and values shorter
    /// than 8 characters (a PIN, say) are left out: redacting them would garble timestamps,
    /// trace ids and ordinary text in every log line.
    #[must_use]
    pub fn secret_values(&self) -> Vec<String> {
        fn collect(value: &figment::value::Value, out: &mut Vec<String>) {
            use figment::value::Value;
            match value {
                Value::String(_, s) => out.push(s.clone()),
                Value::Char(..) | Value::Bool(..) | Value::Empty(..) => {}
                Value::Num(_, n) => {
                    if let Some(n) = n.to_i128() {
                        out.push(n.to_string());
                    } else if let Some(n) = n.to_f64() {
                        out.push(n.to_string());
                    }
                }
                Value::Dict(_, dict) => dict.values().for_each(|v| collect(v, out)),
                Value::Array(_, items) => items.iter().for_each(|v| collect(v, out)),
            }
        }
        let mut values = Vec::new();
        for path in &self.sections.secrets {
            if let Ok(value) = self.figment.find_value(path) {
                collect(&value, &mut values);
            }
        }
        values.retain(|v| v.chars().count() >= 8);
        values
    }

    /// The IDs that have a `[modules.<id>]` section.
    pub(crate) fn named_modules(&self) -> Vec<String> {
        match self.figment.find_value(MODULES) {
            Ok(figment::value::Value::Dict(_, modules)) => modules.into_keys().collect(),
            _ => Vec::new(),
        }
    }

    /// Accepts any `[modules.<id>]`, for a module that is installed but was left out.
    pub(crate) fn tolerate_module(&mut self, id: &str) {
        let path = format!("{MODULES}.{id}");
        if self.sections.find(&path).is_none() {
            self.sections.insert(&path, &[], None);
        }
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
            if !self.sections.covers(key) {
                return Err(self.top_level(key, value));
            }
            self.check_path(key, value)?;
        }
        Ok(())
    }

    fn check_path(&self, path: &str, value: &figment::value::Value) -> Result<(), ConfigError> {
        if let Some(section) = self.sections.find(path) {
            self.expect_table(path, value)?;
            let Some(probe) = &section.probe else {
                return Ok(());
            };
            for ignored in probe(value) {
                let key = format!("{path}.{ignored}");
                if !self.sections.covers(&key) {
                    return Err(self.unknown(&key));
                }
                if let Some(inner) = value.find_ref(&ignored) {
                    self.check_path(&key, inner)?;
                }
            }
            return Ok(());
        }
        if !self.sections.covers(path) {
            return Err(self.unknown(path));
        }
        self.expect_table(path, value)?;
        let figment::value::Value::Dict(_, children) = value else {
            return Ok(());
        };
        for (child, inner) in children {
            self.check_path(&format!("{path}.{child}"), inner)?;
        }
        Ok(())
    }

    fn unknown(&self, key: &str) -> ConfigError {
        let origin = self.origin(key, None);
        match key
            .strip_prefix(MODULES)
            .and_then(|id| id.strip_prefix('.'))
        {
            Some(id) => ConfigError::UnknownModule {
                id: id.into(),
                origin,
            },
            None => ConfigError::UnknownKey {
                key: key.into(),
                origin,
            },
        }
    }

    /// A key outside any section, pointing to the first section whose type
    /// accepts it.
    fn top_level(&self, key: &str, value: &figment::value::Value) -> ConfigError {
        let mut probe_input = figment::value::Dict::new();
        probe_input.insert(key.into(), value.clone());
        let probe_input = figment::value::Value::from(probe_input);
        let suggestion = self.sections.sections.iter().find_map(|section| {
            let probe = section.probe?;
            (!probe(&probe_input).iter().any(|k| k == key))
                .then(|| format!("{}.{key}", section.path))
        });
        ConfigError::TopLevelKey {
            key: key.into(),
            origin: self.origin(key, None),
            suggestion,
        }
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
        if key.is_empty() {
            let origin = error.metadata.as_ref().map_or_else(
                || "configuration".into(),
                |m| match &m.source {
                    Some(figment::Source::File(path)) => path.display().to_string(),
                    _ => m.name.to_string(),
                },
            );
            return ConfigError::Source { origin, reason };
        }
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

/// Whether dotted `key` is `path` or lies below it.
fn is_within(key: &str, path: &str) -> bool {
    key.strip_prefix(path)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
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
fn probe<T: DeserializeOwned>(value: &figment::value::Value) -> Vec<String> {
    let mut ignored = Vec::new();
    let _ = serde_ignored::deserialize::<_, _, T>(value, |path| {
        ignored.push(path.to_string().replace("?.", ""));
    });
    ignored
}

#[cfg(test)]
mod tests;
