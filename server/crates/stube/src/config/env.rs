//! `STUBE_*` environment variables as a configuration provider.

use std::collections::BTreeMap;
use std::path::PathBuf;

use figment::value::{Dict, Map, Value};
use figment::{Error, Metadata, Profile, Provider};

use super::ConfigError;

const PREFIX: &str = "STUBE_";

/// The environment variable that overrides the key at dotted `path`:
/// `STUBE_` plus the uppercased segments joined by `__`, with `-` as `_`.
pub(super) fn var_name(path: &[&str]) -> String {
    let segments: Vec<String> = path
        .iter()
        .map(|s| s.replace('-', "_").to_uppercase())
        .collect();
    format!("{PREFIX}{}", segments.join("__"))
}

/// Maps `STUBE_A__B__C` to the key path `a.b.c`; in the module id segment of
/// `STUBE_MODULES__<ID>__…` a single underscore stands for a hyphen.
///
/// Variables without `__` are not configuration keys and are ignored.
fn key_path(var: &str) -> Option<Vec<String>> {
    let rest = var.strip_prefix(PREFIX)?;
    if !rest.contains("__") {
        return None;
    }
    let mut segments: Vec<String> = rest.split("__").map(str::to_lowercase).collect();
    if segments.iter().any(String::is_empty) {
        return None;
    }
    if segments[0] == "modules" && segments.len() > 1 {
        segments[1] = segments[1].replace('_', "-");
    }
    Some(segments)
}

/// Inserts `value` at `path` into `dict`, creating intermediate tables.
pub(super) fn insert(dict: &mut Dict, path: &[String], value: Value) {
    let Some((last, parents)) = path.split_last() else {
        return;
    };
    let mut current = dict;
    for segment in parents {
        let entry = current
            .entry(segment.clone())
            .or_insert_with(|| Dict::new().into());
        if !matches!(entry, Value::Dict(..)) {
            *entry = Dict::new().into();
        }
        let Value::Dict(_, next) = entry else {
            return;
        };
        current = next;
    }
    current.insert(last.clone(), value);
}

/// The `STUBE_<SECTION>__<KEY>` variables.
#[derive(Debug)]
pub(super) struct EnvProvider {
    vars: Vec<(Vec<String>, String)>,
}

impl EnvProvider {
    /// Reads every configuration variable except the `_FILE` variants of
    /// secret keys, which [`SecretFiles`] resolves.
    pub(super) fn new(env: &BTreeMap<String, String>, secret_files: &SecretFiles) -> Self {
        Self {
            vars: env
                .iter()
                .filter(|(k, _)| !secret_files.file_vars.contains(k))
                .filter_map(|(k, v)| Some((key_path(k)?, v.clone())))
                .collect(),
        }
    }
}

impl Provider for EnvProvider {
    fn metadata(&self) -> Metadata {
        Metadata::named("environment variable")
            .interpolater(|_: &Profile, keys: &[&str]| var_name(keys))
    }

    fn data(&self) -> Result<Map<Profile, Dict>, Error> {
        let mut dict = Dict::new();
        for (path, value) in &self.vars {
            let value = value.parse().unwrap_or_else(|never| match never {});
            insert(&mut dict, path, value);
        }
        Ok(Profile::Default.collect(dict))
    }
}

/// `STUBE_LISTEN`, the legacy alias of `server.listen`; merged before
/// [`EnvProvider`] so `STUBE_SERVER__LISTEN` wins.
#[derive(Debug)]
pub(super) struct ListenAlias(Option<String>);

impl ListenAlias {
    pub(super) fn new(env: &BTreeMap<String, String>) -> Self {
        Self(env.get("STUBE_LISTEN").cloned())
    }
}

impl Provider for ListenAlias {
    fn metadata(&self) -> Metadata {
        Metadata::named("STUBE_LISTEN")
            .interpolater(|_: &Profile, _: &[&str]| "STUBE_LISTEN".into())
    }

    fn data(&self) -> Result<Map<Profile, Dict>, Error> {
        let mut dict = Dict::new();
        if let Some(listen) = &self.0 {
            insert(
                &mut dict,
                &["server".into(), "listen".into()],
                listen.clone().into(),
            );
        }
        Ok(Profile::Default.collect(dict))
    }
}

/// Secret values read from the files named by `STUBE_<KEY>_FILE`.
#[derive(Debug)]
pub(super) struct SecretFiles {
    /// The `_FILE` variable of every registered secret key.
    file_vars: Vec<String>,
    values: Vec<(Vec<String>, String)>,
}

impl SecretFiles {
    /// Reads the file of every secret key whose `_FILE` variable is set,
    /// dropping one trailing newline.
    pub(super) fn read(
        env: &BTreeMap<String, String>,
        secret_paths: &[String],
    ) -> Result<Self, ConfigError> {
        let mut file_vars = Vec::new();
        let mut values = Vec::new();
        for path in secret_paths {
            let segments: Vec<&str> = path.split('.').collect();
            let var = var_name(&segments);
            let file_var = format!("{var}_FILE");
            if let Some(file) = env.get(&file_var) {
                if env.contains_key(&var) {
                    return Err(ConfigError::SecretConflict { var, file_var });
                }
                let contents =
                    std::fs::read_to_string(file).map_err(|e| ConfigError::SecretFile {
                        var: file_var.clone(),
                        path: PathBuf::from(file),
                        reason: e.kind().to_string(),
                    })?;
                let value = contents
                    .strip_suffix('\n')
                    .map_or(contents.as_str(), |v| v.strip_suffix('\r').unwrap_or(v));
                values.push((
                    segments.iter().map(ToString::to_string).collect(),
                    value.to_owned(),
                ));
            }
            file_vars.push(file_var);
        }
        Ok(Self { file_vars, values })
    }
}

impl Provider for SecretFiles {
    fn metadata(&self) -> Metadata {
        Metadata::named("secret file")
            .interpolater(|_: &Profile, keys: &[&str]| format!("{}_FILE", var_name(keys)))
    }

    fn data(&self) -> Result<Map<Profile, Dict>, Error> {
        let mut dict = Dict::new();
        for (path, value) in &self.values {
            insert(&mut dict, path, value.clone().into());
        }
        Ok(Profile::Default.collect(dict))
    }
}
