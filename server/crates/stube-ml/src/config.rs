//! The worker's configuration (photo-intelligence design D4): `stube-ml.toml`, with
//! `STUBE_ML_*` environment variables overriding it.

use std::path::PathBuf;
use std::time::Duration;

use stube_ml_proto::catalog::ModelKey;

/// The file the configuration is read from, in the working directory.
pub const FILE: &str = "stube-ml.toml";

/// The environment prefix.
pub const ENV: &str = "STUBE_ML_";

/// The configured models: a profile, or explicit keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Models {
    /// Every model the profile names.
    Profile(String),
    /// Exactly these keys.
    Keys(Vec<ModelKey>),
}

impl Default for Models {
    fn default() -> Self {
        Self::Profile("default".to_owned())
    }
}

/// The worker's settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Where the API listens.
    pub listen: String,
    /// The bearer token file.
    pub token_file: PathBuf,
    /// Where the models are installed.
    pub model_dir: PathBuf,
    /// Which models to serve.
    pub models: Models,
    /// Whether the generated test models may be served.
    pub allow_test_models: bool,
    /// The execution device; only `cpu` in the MVP.
    pub device: String,
    /// Inference threads per session and the preprocessing pool.
    pub threads: usize,
    /// Images per inference call.
    pub max_batch: usize,
    /// How long a batch waits for company after its first image.
    pub batch_wait: Duration,
    /// Images per model before the queue is full.
    pub max_queue: usize,
    /// The memory budget for loaded models.
    pub max_memory_mib: u64,
    /// How long an idle image or face model stays loaded.
    pub idle_unload: Duration,
    /// Whether the active text tower stays loaded.
    pub keep_text_warm: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8091".to_owned(),
            token_file: PathBuf::from("/run/ml/token"),
            model_dir: PathBuf::from("/models"),
            models: Models::default(),
            allow_test_models: false,
            device: "cpu".to_owned(),
            threads: default_threads(available_cores()),
            max_batch: 16,
            batch_wait: Duration::from_millis(20),
            max_queue: 64,
            max_memory_mib: 2048,
            idle_unload: Duration::from_secs(15 * 60),
            keep_text_warm: true,
        }
    }
}

impl Config {
    /// The configuration from [`FILE`] in `dir` and `env`, refusing settings the worker
    /// cannot honour.
    ///
    /// # Errors
    ///
    /// A malformed file, a setting that does not parse, or a device other than `cpu`.
    pub fn load(dir: &std::path::Path, env: &[(String, String)]) -> Result<Self, ConfigError> {
        Self::load_with_core_count(dir, env, available_cores())
    }

    /// [`Config::load`] with the machine's core count passed in, for tests.
    ///
    /// # Errors
    ///
    /// As [`Config::load`].
    pub fn load_with_core_count(
        dir: &std::path::Path,
        env: &[(String, String)],
        cores: usize,
    ) -> Result<Self, ConfigError> {
        let path = dir.join(FILE);
        let mut config = if path.exists() {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| ConfigError::Read(path.clone(), error))?;
            Self::from_toml(&text)?
        } else {
            Self::default()
        };
        config.threads = default_threads(cores);
        config.apply_env(env)?;
        config.validate()?;
        Ok(config)
    }

    /// The configuration `toml` describes, without environment overrides.
    ///
    /// # Errors
    ///
    /// The document does not match the settings' shapes.
    pub fn from_toml(toml: &str) -> Result<Self, ConfigError> {
        /// The file's shape; every key is optional.
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document {
            listen: Option<String>,
            token_file: Option<String>,
            model_dir: Option<String>,
            models: Option<ModelsFile>,
            device: Option<String>,
            threads: Option<usize>,
            max_batch: Option<usize>,
            batch_wait: Option<String>,
            max_queue: Option<usize>,
            max_memory: Option<String>,
            idle_unload: Option<String>,
            keep_text_warm: Option<bool>,
        }
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum ModelsFile {
            Profile(String),
            Keys(Vec<String>),
        }
        let file: Document = toml::from_str(toml).map_err(ConfigError::Parse)?;
        let default = Self::default();
        let models = match file.models {
            Some(ModelsFile::Profile(profile)) => Models::Profile(profile),
            Some(ModelsFile::Keys(keys)) => Models::Keys(
                keys.into_iter()
                    .map(|key| key.parse())
                    .collect::<Result<_, _>>()
                    .map_err(|error: stube_ml_proto::catalog::KeyError| {
                        ConfigError::Setting(error.to_string())
                    })?,
            ),
            None => default.models,
        };
        Ok(Self {
            listen: file.listen.unwrap_or(default.listen),
            token_file: file.token_file.map_or(default.token_file, PathBuf::from),
            model_dir: file.model_dir.map_or(default.model_dir, PathBuf::from),
            models,
            allow_test_models: default.allow_test_models,
            device: file.device.unwrap_or(default.device),
            threads: file.threads.unwrap_or(default.threads),
            max_batch: file.max_batch.unwrap_or(default.max_batch),
            batch_wait: parse_duration(file.batch_wait.as_deref()).unwrap_or(default.batch_wait),
            max_queue: file.max_queue.unwrap_or(default.max_queue),
            max_memory_mib: file
                .max_memory
                .as_deref()
                .map(parse_memory_mib)
                .transpose()?
                .unwrap_or(default.max_memory_mib),
            idle_unload: parse_duration(file.idle_unload.as_deref()).unwrap_or(default.idle_unload),
            keep_text_warm: file.keep_text_warm.unwrap_or(default.keep_text_warm),
        })
    }

    /// Applies the `STUBE_ML_*` variables in `env`.
    fn apply_env(&mut self, env: &[(String, String)]) -> Result<(), ConfigError> {
        for (name, value) in env {
            let Some(key) = name.strip_prefix(ENV) else {
                continue;
            };
            match key {
                "LISTEN" => self.listen.clone_from(value),
                "TOKEN_FILE" => self.token_file = PathBuf::from(value),
                "MODEL_DIR" => self.model_dir = PathBuf::from(value),
                "MODELS" => {
                    self.models = if value.contains('@') {
                        Models::Keys(
                            value
                                .split(',')
                                .map(str::trim)
                                .filter(|key| !key.is_empty())
                                .map(str::parse::<ModelKey>)
                                .collect::<Result<_, _>>()
                                .map_err(|error: stube_ml_proto::catalog::KeyError| {
                                    ConfigError::Setting(error.to_string())
                                })?,
                        )
                    } else {
                        Models::Profile(value.clone())
                    };
                }
                "DEVICE" => self.device.clone_from(value),
                "THREADS" => self.threads = number(key, value)?,
                "MAX_BATCH" => self.max_batch = number(key, value)?,
                "BATCH_WAIT" => {
                    self.batch_wait = parse_duration(Some(value))
                        .ok_or_else(|| ConfigError::Setting(format!("`{key}` is a duration")))?;
                }
                "MAX_QUEUE" => self.max_queue = number(key, value)?,
                "MAX_MEMORY" => self.max_memory_mib = parse_memory_mib(value)?,
                "IDLE_UNLOAD" => {
                    self.idle_unload = parse_duration(Some(value))
                        .ok_or_else(|| ConfigError::Setting(format!("`{key}` is a duration")))?;
                }
                "KEEP_TEXT_WARM" => {
                    self.keep_text_warm = match value.as_str() {
                        "1" | "true" => true,
                        "0" | "false" => false,
                        _ => {
                            return Err(ConfigError::Setting(format!(
                                "`{key}` is `true` or `false`"
                            )));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Refuses settings the worker cannot honour.
    ///
    /// # Errors
    ///
    /// A device other than `cpu` (MVP, reconciliation F4) or a zero limit.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.device != "cpu" {
            return Err(ConfigError::Setting(
                "`device` must be `cpu`: only the CPU execution provider is supported".to_owned(),
            ));
        }
        for (name, value) in [
            ("threads", self.threads),
            ("max_batch", self.max_batch),
            ("max_queue", self.max_queue),
        ] {
            if value == 0 {
                return Err(ConfigError::Setting(format!("`{name}` must be at least 1")));
            }
        }
        Ok(())
    }
}

/// The default inference threads: half the machine, capped at four.
fn default_threads(cores: usize) -> usize {
    (cores / 2).clamp(1, 4)
}

/// The machine's usable cores.
fn available_cores() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// `value` as a number for `key`.
fn number(key: &str, value: &str) -> Result<usize, ConfigError> {
    value
        .parse()
        .map_err(|_| ConfigError::Setting(format!("`{key}` is a number")))
}

/// A duration like `20ms`, `20 ms`, `15min`, `2h` or `30s`.
fn parse_duration(value: Option<&str>) -> Option<Duration> {
    let value = value?.trim().to_lowercase();
    let (number, unit) = value.split_at(
        value
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(value.len()),
    );
    let number: f64 = number.parse().ok()?;
    let seconds = match unit.trim() {
        "ms" => 0.001,
        "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hour" | "hours" => 3600.0,
        _ => return None,
    };
    Some(Duration::from_secs_f64(number * seconds))
}

/// A memory setting such as `2GiB`, `512MiB` or `1024`.
fn parse_memory_mib(value: &str) -> Result<u64, ConfigError> {
    let value = value.trim();
    let lower = value.to_lowercase();
    if let Some(gib) = lower.strip_suffix("gib") {
        return gib
            .trim()
            .parse::<u64>()
            .map(|n| n * 1024)
            .map_err(|_| ConfigError::Setting("`max_memory` is a size".to_owned()));
    }
    if let Some(mib) = lower.strip_suffix("mib") {
        return mib
            .trim()
            .parse()
            .map_err(|_| ConfigError::Setting("`max_memory` is a size".to_owned()));
    }
    lower
        .parse()
        .map_err(|_| ConfigError::Setting("`max_memory` is a size (MiB)".to_owned()))
}

/// Why the configuration is unusable.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("could not read {path}: {error}", path = .0.display(), error = .1)]
    Read(PathBuf, #[source] std::io::Error),
    /// The file is not TOML of the settings' shape.
    #[error("stube-ml.toml does not parse: {0}")]
    Parse(#[from] toml::de::Error),
    /// A setting is invalid.
    #[error("{0}")]
    Setting(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_overrides_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            "listen = \"127.0.0.1:9000\"\nmax_batch = 8\n",
        )
        .unwrap();
        let env = vec![
            ("STUBE_ML_LISTEN".to_owned(), "127.0.0.1:9100".to_owned()),
            ("STUBE_ML_MAX_BATCH".to_owned(), "4".to_owned()),
            ("STUBE_ML_TOKEN_FILE".to_owned(), "/run/ml/token".to_owned()),
        ];

        let config = Config::load_with_core_count(dir.path(), &env, 8).unwrap();

        assert_eq!(config.listen, "127.0.0.1:9100");
        assert_eq!(config.max_batch, 4);
        assert_eq!(config.token_file, PathBuf::from("/run/ml/token"));
        assert_eq!(config.threads, 4);
    }

    #[test]
    fn threads_default_is_half_the_cores_capped_at_four() {
        let dir = tempfile::tempdir().unwrap();
        for (cores, expected) in [(1, 1), (2, 1), (3, 1), (4, 2), (8, 4), (16, 4)] {
            let config = Config::load_with_core_count(dir.path(), &[], cores).unwrap();
            assert_eq!(config.threads, expected, "{cores} cores");
        }
    }

    #[test]
    fn non_cpu_device_refused() {
        let dir = tempfile::tempdir().unwrap();
        let env = vec![("STUBE_ML_DEVICE".to_owned(), "cuda".to_owned())];

        let error = Config::load_with_core_count(dir.path(), &env, 4).unwrap_err();

        assert!(error.to_string().contains("cpu"), "{error}");
    }
}
