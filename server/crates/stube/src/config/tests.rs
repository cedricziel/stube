use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::Deserialize;
use tempfile::TempDir;

use super::*;

/// A temporary working directory, environment and optional `--config` argument.
struct Fixture {
    dir: TempDir,
    env: BTreeMap<String, String>,
}

fn fixture() -> Fixture {
    Fixture {
        dir: TempDir::new().unwrap(),
        env: BTreeMap::new(),
    }
}

impl Fixture {
    /// Writes `./stube.toml` in the working directory.
    fn file(self, toml: &str) -> Self {
        std::fs::write(self.path("stube.toml"), toml).unwrap();
        self
    }

    fn env(mut self, key: &str, value: &str) -> Self {
        self.env.insert(key.into(), value.into());
        self
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn sources(&self) -> Sources {
        Sources {
            config_arg: None,
            env: self.env.clone(),
            cwd: self.dir.path().to_path_buf(),
        }
    }

    fn sections(&self, register: impl FnOnce(&mut ConfigSections)) -> Result<Config, ConfigError> {
        let mut sections = ConfigSections::default();
        CoreConfig::register(&mut sections).unwrap();
        register(&mut sections);
        sections.load(&self.sources())
    }

    fn core(&self) -> Result<CoreConfig, ConfigError> {
        CoreConfig::from_config(&self.sections(|_| {})?)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Toggle {
    enabled: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Cors {
    allowed_origins: Vec<String>,
}

#[test]
fn env_overrides_file() {
    let fx = fixture()
        .file("[server]\nlisten = \"0.0.0.0:8080\"\npublic_url = \"https://home.example.org\"\n")
        .env("STUBE_SERVER__LISTEN", "127.0.0.1:9000");

    assert_eq!(
        fx.core().unwrap().server.listen.to_string(),
        "127.0.0.1:9000"
    );
}

#[test]
fn nested_env_key() {
    let fx = fixture().env("STUBE_DATABASE__MAX_CONNECTIONS", "20");

    assert_eq!(fx.core().unwrap().database.max_connections, 20);
}

#[test]
fn hyphenated_module_id_from_env() {
    let fx = fixture().env("STUBE_MODULES__PHOTO_TAGS__ENABLED", "false");
    let config = fx
        .sections(|s| s.register_module("photo-tags", &[]).unwrap())
        .unwrap();

    let toggle: Toggle = config.section("modules.photo-tags").unwrap();
    assert_eq!(toggle.enabled, Some(false));
}

#[test]
fn stube_listen_aliases_server_listen() {
    let fx = fixture().env("STUBE_LISTEN", "127.0.0.1:9000");

    assert_eq!(
        fx.core().unwrap().server.listen.to_string(),
        "127.0.0.1:9000"
    );
}

#[test]
fn canonical_listen_variable_beats_alias() {
    let fx = fixture()
        .env("STUBE_LISTEN", "127.0.0.1:9000")
        .env("STUBE_SERVER__LISTEN", "127.0.0.1:9100");

    assert_eq!(
        fx.core().unwrap().server.listen.to_string(),
        "127.0.0.1:9100"
    );
}

#[test]
fn subsection_registered_by_other_crate_is_accepted() {
    let fx = fixture().file("[server]\nlisten = \"127.0.0.1:8080\"\n[server.cors]\nallowed_origins = [\"https://a.example\"]\n");
    let config = fx
        .sections(|s| s.register::<Cors>("server.cors", &[]).unwrap())
        .unwrap();

    let cors: Cors = config.section("server.cors").unwrap();
    assert_eq!(cors.allowed_origins, ["https://a.example"]);
    assert!(CoreConfig::from_config(&config).is_ok());
}
