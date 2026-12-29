//! `STUBE_*` environment variables as configuration providers.

use std::collections::BTreeMap;
use std::path::PathBuf;

use figment::value::{Dict, Map, Value};
use figment::{Error, Metadata, Profile, Provider};

use super::{ConfigError, MODULES, Sources};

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
    if segments[0] == MODULES && segments.len() > 1 {
        segments[1] = segments[1].replace('_', "-");
    }
    Some(segments)
}

/// Values at key paths, with a function naming the variable each came from.
#[derive(Debug)]
pub(super) struct Vars {
    name: &'static str,
    var: fn(&[&str]) -> String,
    values: Vec<(Vec<String>, Value)>,
}

impl Provider for Vars {
    fn metadata(&self) -> Metadata {
        let var = self.var;
        Metadata::named(self.name).interpolater(move |_: &Profile, keys: &[&str]| var(keys))
    }

    fn data(&self) -> Result<Map<Profile, Dict>, Error> {
        let mut dict = Dict::new();
        for (path, value) in &self.values {
            insert(&mut dict, path, value.clone());
        }
        Ok(Profile::Default.collect(dict))
    }
}

/// Inserts `value` at `path` into `dict`, replacing non-tables on the way.
fn insert(dict: &mut Dict, path: &[String], value: Value) {
    let Some((first, rest)) = path.split_first() else {
        return;
    };
    if rest.is_empty() {
        dict.insert(first.clone(), value);
        return;
    }
    let entry = dict
        .entry(first.clone())
        .or_insert_with(|| Dict::new().into());
    if !matches!(entry, Value::Dict(..)) {
        *entry = Dict::new().into();
    }
    if let Value::Dict(_, inner) = entry {
        insert(inner, rest, value);
    }
}

/// The `STUBE_<SECTION>__<KEY>` variables, except the `_FILE` variants of
/// secret keys in `file_vars`. Values are parsed like TOML scalars (`20`,
/// `false`), except secret values, which are taken verbatim.
pub(super) fn variables(
    env: &BTreeMap<String, String>,
    file_vars: &[String],
    secret_paths: &[String],
) -> Vars {
    let values = env
        .iter()
        .filter(|(k, _)| !file_vars.contains(k))
        .filter_map(|(k, raw)| {
            let path = key_path(k)?;
            let value = if secret_paths.contains(&path.join(".")) {
                Value::from(raw.clone())
            } else {
                raw.parse().unwrap_or_else(|never| match never {})
            };
            Some((path, value))
        })
        .collect();
    Vars {
        name: "environment variable",
        var: var_name,
        values,
    }
}

/// `STUBE_LISTEN`, the legacy alias of `server.listen`; merged before
/// [`variables`] so `STUBE_SERVER__LISTEN` wins.
pub(super) fn listen_alias(env: &BTreeMap<String, String>) -> Vars {
    Vars {
        name: "STUBE_LISTEN",
        var: |_| "STUBE_LISTEN".into(),
        values: env
            .get("STUBE_LISTEN")
            .map(|v| (vec!["server".into(), "listen".into()], v.clone().into()))
            .into_iter()
            .collect(),
    }
}

/// What [`secret_files`] found.
pub(super) struct SecretFiles {
    pub(super) vars: Vars,
    /// Every secret's `_FILE` variable name, set or not.
    pub(super) names: Vec<String>,
    /// The files that were read.
    pub(super) read: Vec<PathBuf>,
}

/// Reads the file named by `STUBE_<KEY>_FILE` for every secret key path,
/// dropping one trailing newline.
pub(super) fn secret_files(
    sources: &Sources,
    secret_paths: &[String],
) -> Result<SecretFiles, ConfigError> {
    let env = &sources.env;
    let mut names = Vec::new();
    let mut read = Vec::new();
    let mut values = Vec::new();
    for path in secret_paths {
        let segments: Vec<&str> = path.split('.').collect();
        let var = var_name(&segments);
        let file_var = format!("{var}_FILE");
        if let Some(file) = env.get(&file_var) {
            if env.contains_key(&var) {
                return Err(ConfigError::SecretConflict { var, file_var });
            }
            let path = sources.cwd.join(file);
            let contents = std::fs::read_to_string(&path).map_err(|e| ConfigError::SecretFile {
                var: file_var.clone(),
                path: path.clone(),
                reason: e.kind().to_string(),
            })?;
            let value = contents
                .strip_suffix('\n')
                .map_or(contents.as_str(), |v| v.strip_suffix('\r').unwrap_or(v));
            values.push((
                segments.iter().map(ToString::to_string).collect(),
                value.into(),
            ));
            read.push(path);
        }
        names.push(file_var);
    }
    let vars = Vars {
        name: "secret file",
        var: |keys| format!("{}_FILE", var_name(keys)),
        values,
    };
    Ok(SecretFiles { vars, names, read })
}
