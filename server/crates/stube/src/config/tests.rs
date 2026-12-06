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

#[test]
fn explicit_missing_file_is_an_error() {
    let mut sources = fixture().file("[server]\n").sources();
    sources.config_arg = Some(PathBuf::from("/etc/stube/missing.toml"));
    let err = CoreConfig::load(&sources).unwrap_err();
    assert!(err.to_string().contains("/etc/stube/missing.toml"), "{err}");

    let sources = fixture()
        .env("STUBE_CONFIG", "/etc/stube/missing.toml")
        .sources();
    let err = CoreConfig::load(&sources).unwrap_err();
    assert!(err.to_string().contains("/etc/stube/missing.toml"), "{err}");
}

#[test]
fn no_file_uses_defaults_and_env() {
    let fx = fixture().env("STUBE_DATABASE__URL", "postgres://db/stube");

    let (_, core) = CoreConfig::load(&fx.sources()).unwrap();

    assert_eq!(core.server.listen.to_string(), "127.0.0.1:8080");
    assert_eq!(core.database.url.as_deref(), Some("postgres://db/stube"));
}

#[test]
fn config_argument_and_variable_name_the_file() {
    let fx = fixture().file("[server]\nlisten = \"127.0.0.1:1\"\n");
    std::fs::write(fx.path("arg.toml"), "[server]\nlisten = \"127.0.0.1:2\"\n").unwrap();
    std::fs::write(fx.path("var.toml"), "[server]\nlisten = \"127.0.0.1:3\"\n").unwrap();
    let fx = fx.env("STUBE_CONFIG", "var.toml");

    let listen = |sources: &Sources| CoreConfig::load(sources).unwrap().1.server.listen.port();
    let mut sources = fx.sources();
    assert_eq!(listen(&sources), 3);
    sources.config_arg = Some(PathBuf::from("arg.toml"));
    assert_eq!(listen(&sources), 2);
}

#[test]
fn parses_config_argument() {
    let args = |a: &[&str]| parse_args(a.iter().map(ToString::to_string));
    assert_eq!(args(&[]).unwrap(), None);
    assert_eq!(
        args(&["--config", "a.toml"]).unwrap(),
        Some(PathBuf::from("a.toml"))
    );
    assert_eq!(
        args(&["--config=b.toml"]).unwrap(),
        Some(PathBuf::from("b.toml"))
    );
    assert!(args(&["--config"]).is_err());
    assert!(args(&["--bogus"]).is_err());
}
