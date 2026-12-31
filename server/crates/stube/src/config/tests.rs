use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;
use tempfile::TempDir;

use super::*;

/// A temporary working directory, environment and optional `--config` argument.
struct Fixture {
    dir: TempDir,
    env: BTreeMap<String, String>,
}

/// A fixture with `database.url` set, as the server requires.
fn fixture() -> Fixture {
    bare_fixture().env("STUBE_DATABASE__URL", "postgres://stube@localhost/stube")
}

fn bare_fixture() -> Fixture {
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
        CoreConfig::register(&mut sections);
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
        .sections(|s| s.register_module("photo-tags", &[]))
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
    let err = fx.sections(|_| {}).unwrap().check_unknown().unwrap_err();
    assert!(err.to_string().contains("server.cors"), "{err}");

    let config = fx
        .sections(|s| s.register::<Cors>("server.cors", &[]))
        .unwrap();

    let cors: Cors = config.section("server.cors").unwrap();
    assert_eq!(cors.allowed_origins, ["https://a.example"]);
    assert!(CoreConfig::from_config(&config).is_ok());
    config.check_unknown().unwrap();
}

#[test]
fn unknown_search_key_fails_startup() {
    let fx = fixture().file("[search]\nprefilter_limit = 5\nprefilter_limt = 7\n");
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let config = sections.load(&fx.sources()).unwrap();

    let search: stube_search::SearchConfig = config.section("search").unwrap();
    assert_eq!(search.prefilter_limit, 5);
    let err = config.check_unknown().unwrap_err().to_string();
    assert!(err.contains("search.prefilter_limt"), "{err}");
}

#[test]
fn unknown_jobs_key_fails_startup() {
    let fx = fixture().file(
        "[jobs]\nshutdown_grace = \"45s\"\n\
         [jobs.queues.ml]\nconcurrency = 2\nrun_in = \"worker\"\n\
         [jobs.events]\nretention = \"3d\"\n",
    );
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let config = sections.load(&fx.sources()).unwrap();

    let jobs: stube_jobs::config::JobsConfig = config.section("jobs").unwrap();
    assert_eq!(jobs.shutdown_grace, Duration::from_secs(45));
    assert_eq!(jobs.queues["ml"].concurrency, 2);
    assert_eq!(jobs.queues["ml"].run_in, stube_jobs::config::RunIn::Worker);
    assert_eq!(jobs.events.retention, Duration::from_secs(3 * 86_400));
    jobs.validate().unwrap();
    config.check_unknown().unwrap();

    let fx = fixture().file("[jobs]\nshutdown_gracee = \"45s\"\n");
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let err = sections
        .load(&fx.sources())
        .unwrap()
        .check_unknown()
        .unwrap_err()
        .to_string();
    assert!(err.contains("jobs.shutdown_gracee"), "{err}");
}

#[test]
fn a_zero_jobs_concurrency_fails_startup() {
    let fx = fixture().file("[jobs.queues.ml]\nconcurrency = 0\n");
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let config = sections.load(&fx.sources()).unwrap();
    let jobs: stube_jobs::config::JobsConfig = config.section("jobs").unwrap();
    let err = jobs.validate().unwrap_err().to_string();
    assert!(err.contains("jobs.queues.ml.concurrency"), "{err}");
}

#[test]
fn explicit_missing_file_is_an_error() {
    let mut sources = fixture().sources();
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
    assert_eq!(core.database.url.unwrap().expose(), "postgres://db/stube");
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
    let args = |a: &[&str]| parse_args(a.iter().map(|s| Ok(s.to_string())));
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

#[test]
fn secret_from_file_strips_one_newline() {
    let fx = bare_fixture();
    let file = fx.path("db");
    std::fs::write(&file, "postgres://db/stube\n\n").unwrap();
    let fx = fx.env("STUBE_DATABASE__URL_FILE", file.to_str().unwrap());

    let url = fx.core().unwrap().database.url.unwrap();
    assert_eq!(url.expose(), "postgres://db/stube\n");
}

#[test]
fn secret_and_file_variant_together_is_an_error() {
    let fx = fixture()
        .env("STUBE_DATABASE__URL", "postgres://db/stube")
        .env("STUBE_DATABASE__URL_FILE", "/run/secrets/db");

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("STUBE_DATABASE__URL "), "{err}");
    assert!(err.contains("STUBE_DATABASE__URL_FILE"), "{err}");
}

#[test]
fn unreadable_secret_file_names_path() {
    let fx = bare_fixture();
    let missing = fx.path("missing");
    let fx = fx.env("STUBE_DATABASE__URL_FILE", missing.to_str().unwrap());

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("STUBE_DATABASE__URL_FILE"), "{err}");
    assert!(err.contains(missing.to_str().unwrap()), "{err}");
}

#[test]
fn secret_debug_is_redacted() {
    let fx = fixture().env("STUBE_DATABASE__URL", "postgres://stube:hunter2@db/stube");
    let core = fx.core().unwrap();
    assert!(!format!("{core:?}").contains("hunter2"));
    assert_eq!(core.database.url.unwrap().to_string(), "[redacted]");

    // A numeric-looking secret is read as a string, not rejected.
    let fx = fixture().env("STUBE_DATABASE__URL", "123456");
    assert_eq!(fx.core().unwrap().database.url.unwrap().expose(), "123456");
}

#[test]
fn numeric_secret_error_omits_value() {
    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    struct Music {
        api_token: Vec<u8>,
    }
    let fx = fixture().env("STUBE_MODULES__MUSIC__API_TOKEN", "123456");
    let config = fx
        .sections(|s| s.register_module("music", &["api_token"]))
        .unwrap();

    let err = config
        .section::<Music>("modules.music")
        .unwrap_err()
        .to_string();
    assert!(err.contains("modules.music.api_token"), "{err}");
    assert!(!err.contains("123456"), "{err}");
    assert!(err.contains("STUBE_MODULES__MUSIC__API_TOKEN"), "{err}");
}

#[test]
fn typo_names_key_and_file() {
    let fx = fixture().file("[database]\nmax_conections = 5\n");
    let config = fx.sections(|_| {}).unwrap();

    let err = config.check_unknown().unwrap_err().to_string();
    assert!(err.contains("database.max_conections"), "{err}");
    assert!(
        err.contains(fx.path("stube.toml").to_str().unwrap()),
        "{err}"
    );
}

#[test]
fn unknown_env_key_names_variable() {
    let fx = fixture().env("STUBE_SERVER__LISEN", "127.0.0.1:1");
    let config = fx.sections(|_| {}).unwrap();

    let err = config.check_unknown().unwrap_err().to_string();
    assert!(err.contains("server.lisen"), "{err}");
    assert!(err.contains("STUBE_SERVER__LISEN"), "{err}");
}

#[test]
fn top_level_key_points_to_section() {
    let fx = fixture().file("listen = \"0.0.0.0:8080\"\n");
    let config = fx.sections(|_| {}).unwrap();

    let err = config.check_unknown().unwrap_err().to_string();
    assert!(err.contains("`listen`"), "{err}");
    assert!(err.contains("server.listen"), "{err}");
}

#[test]
fn later_registered_section_is_not_unknown() {
    #[derive(Debug, Default, Deserialize)]
    #[serde(default)]
    struct Identity {
        household_creation: String,
    }
    let fx = fixture().file("[identity]\nhousehold_creation = \"admins\"\n");
    assert!(fx.sections(|_| {}).unwrap().check_unknown().is_err());

    let config = fx
        .sections(|s| s.register::<Identity>("identity", &[]))
        .unwrap();
    config.check_unknown().unwrap();
    let identity: Identity = config.section("identity").unwrap();
    assert_eq!(identity.household_creation, "admins");
}

#[test]
fn unknown_module_section_is_an_error() {
    let fx = fixture().file("[modules.music]\nenabled = true\n[modules.files]\nenabled = true\n");
    let config = fx.sections(|s| s.register_module("files", &[])).unwrap();

    let err = config.check_unknown().unwrap_err().to_string();
    assert!(err.contains("modules.music"), "{err}");
    assert!(!err.contains("modules.files"), "{err}");
}

#[test]
fn wrong_type_names_key_and_source() {
    let fx = fixture().env("STUBE_DATABASE__MAX_CONNECTIONS", "many");

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("database.max_connections"), "{err}");
    assert!(err.contains("STUBE_DATABASE__MAX_CONNECTIONS"), "{err}");
}

#[test]
fn public_http_url_rejected() {
    let fx = fixture().file("[server]\npublic_url = \"http://home.example.org\"\n");
    let err = fx.core().unwrap_err().to_string();
    assert!(
        err.contains("server.public_url") && err.contains("https"),
        "{err}"
    );

    for url in [
        "https://home.example.org/stube",
        "https://h.example?a=1",
        "https://h.example#x",
        "ftp://h.example",
        "https://admin:secret@home.example.org",
        "https://admin@home.example.org",
    ] {
        let fx = fixture().env("STUBE_SERVER__PUBLIC_URL", url);
        let err = fx.core().unwrap_err().to_string();
        assert!(err.contains("server.public_url"), "{url}: {err}");
    }
    let fx = fixture().env("STUBE_SERVER__PUBLIC_URL", "http://localhost:8080");
    assert_eq!(
        fx.core().unwrap().public_url.as_str(),
        "http://localhost:8080/"
    );
}

#[test]
fn non_loopback_listen_requires_public_url() {
    let fx = fixture().file("[server]\nlisten = \"0.0.0.0:8080\"\n");

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("server.public_url"), "{err}");
}

#[test]
fn loopback_listen_defaults_public_url() {
    let fx = fixture().file("[server]\nlisten = \"127.0.0.1:8080\"\n");

    let url = fx.core().unwrap().public_url;
    assert_eq!(url.origin().ascii_serialization(), "http://127.0.0.1:8080");
}

#[test]
fn env_secret_is_taken_verbatim() {
    let fx = fixture().env("STUBE_DATABASE__URL", "0123");

    assert_eq!(fx.core().unwrap().database.url.unwrap().expose(), "0123");
}

#[test]
fn section_given_as_scalar_is_an_error() {
    let fx = bare_fixture().file("database = \"postgres://db/stube\"\n");

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("`database`"), "{err}");
    assert!(err.contains("table"), "{err}");
}

#[test]
fn broken_file_is_an_error() {
    let fx = fixture().file("[server\n");

    let err = fx.core().unwrap_err().to_string();
    assert!(
        err.contains(fx.path("stube.toml").to_str().unwrap()),
        "{err}"
    );
}

#[test]
fn invalid_log_filter_is_an_error() {
    let fx = fixture().env("STUBE_OBSERVABILITY__LOG_FILTER", "stube=verbos");

    let err = fx.core().unwrap_err().to_string();
    assert!(err.contains("observability.log_filter"), "{err}");
}

#[test]
fn relative_secret_file_resolves_against_working_directory() {
    let fx = bare_fixture();
    std::fs::write(fx.path("db"), "postgres://db/stube\n").unwrap();
    let fx = fx.env("STUBE_DATABASE__URL_FILE", "db");

    assert_eq!(
        fx.core().unwrap().database.url.unwrap().expose(),
        "postgres://db/stube"
    );
}

#[test]
fn secret_values_lists_configured_secrets_only() {
    let fx = fixture()
        .file("[modules.music]\napi_token = \"tok-12345\"\npin = 1234\nflag = true\nname = \"public\"\n")
        .env("STUBE_DATABASE__URL", "postgres://u:p@db");

    let config = fx
        .sections(|s| s.register_module("music", &["api_token", "pin", "flag"]))
        .unwrap();
    let mut secrets = config.secret_values();
    secrets.sort();

    assert_eq!(secrets, ["postgres://u:p@db", "tok-12345"]);
}

#[test]
fn missing_database_url_is_an_error() {
    let err = bare_fixture().core().unwrap_err().to_string();
    assert!(
        err.contains("database.url") && err.contains("STUBE_DATABASE__URL"),
        "{err}"
    );
}

#[test]
fn unknown_server_cors_key_fails_startup() {
    let load = |toml: &str| {
        let fx = fixture().file(toml);
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        sections.load(&fx.sources()).unwrap()
    };

    let known = load("[server.cors]\nallowed_origins = [\"https://app.example\"]\n");
    known.check_unknown().unwrap();
    let cors: stube_gateway::CorsConfig =
        known.section(stube_gateway::CorsConfig::SECTION).unwrap();
    assert_eq!(cors.allowed_origins, ["https://app.example"]);

    let err = load("[server.cors]\nallowed_origin = [\"https://app.example\"]\n")
        .check_unknown()
        .unwrap_err();
    assert!(matches!(err, ConfigError::UnknownKey { .. }), "{err}");
    assert!(
        err.to_string().contains("server.cors.allowed_origin"),
        "{err}"
    );
}

#[test]
fn trusted_proxies_are_a_json_array_in_the_environment() {
    for (value, proxies) in [("[]", 0), (r#"["172.18.0.0/16", "10.0.0.0/8"]"#, 2)] {
        let fx = fixture().env("STUBE_SERVER__TRUSTED_PROXIES", value);
        let trusted = fx.core().unwrap().server.trusted_proxies;
        assert_eq!(trusted.len(), proxies, "{value}");
    }
}

#[test]
fn outbound_and_identity_deny_accept_empty_or_array_in_environment() {
    for value in ["", "[]"] {
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        let fx = fixture()
            .env("STUBE_HTTP_OUTBOUND__DENY", value)
            .env("STUBE_IDENTITY__EGRESS_DENY", value);
        let config = sections.load(&fx.sources()).unwrap();
        let outbound: stube_egress::HttpOutboundConfig = config
            .section(stube_egress::HttpOutboundConfig::SECTION)
            .unwrap();
        let identity: stube_identity::IdentityConfig = config
            .section(stube_identity::IdentityConfig::SECTION)
            .unwrap();
        assert!(outbound.deny.is_empty(), "{value:?}");
        assert!(identity.egress_deny.is_empty(), "{value:?}");
    }
}

#[test]
fn server_rate_limit_section_is_read() {
    let fx = fixture().file("[server.rate_limit.ip]\nper_minute = 30\nburst = 5\n");
    let mut sections = ConfigSections::default();
    register_sections(&mut sections);
    let loaded = sections.load(&fx.sources()).unwrap();
    loaded.check_unknown().unwrap();
    let limits: stube_gateway::RateLimitConfig = loaded
        .section(stube_gateway::RateLimitConfig::SECTION)
        .unwrap();
    assert_eq!((limits.ip.per_minute.get(), limits.ip.burst.get()), (30, 5));
    assert_eq!(
        limits.client,
        stube_gateway::RateLimitConfig::default().client
    );
}

#[test]
fn unknown_identity_key_fails_startup() {
    let load = |toml: &str| {
        let fx = fixture().file(toml);
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        sections.load(&fx.sources()).unwrap()
    };

    let known = load("[identity]\nhousehold_creation = \"anyone\"\n");
    known.check_unknown().unwrap();
    let identity: stube_identity::IdentityConfig = known
        .section(stube_identity::IdentityConfig::SECTION)
        .unwrap();
    assert_eq!(
        identity.household_creation,
        stube_identity::HouseholdCreation::Anyone
    );

    let err = load("[identity]\nhousehold_creaton = \"anyone\"\n")
        .check_unknown()
        .unwrap_err();
    assert!(matches!(err, ConfigError::UnknownKey { .. }), "{err}");
    assert!(
        err.to_string().contains("identity.household_creaton"),
        "{err}"
    );
}

#[test]
fn identity_app_links_load() {
    let load = |toml: &str| {
        let fx = fixture().file(toml);
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        sections.load(&fx.sources()).unwrap()
    };
    let print = ["AB"; 32].join(":");
    let known = load(&format!(
        "[[identity.app_links.ios]]\nteam_id = \"ABCDE12345\"\nbundle_id = \"dev.stube.app\"\n\
         [[identity.app_links.android]]\npackage = \"dev.stube.app\"\nsha256_fingerprints = [\"{print}\"]\n"
    ));
    known.check_unknown().unwrap();
    let identity: stube_identity::IdentityConfig = known
        .section(stube_identity::IdentityConfig::SECTION)
        .unwrap();
    let links = identity.app_links.unwrap();
    // The single-app tables from before per-app callback paths still parse and
    // claim the bare path.
    assert_eq!(links.apps.len(), 2);
    assert_eq!(links.apps[0].callback_path, "/oauth/app-callback");
    assert_eq!(
        links.apps[0].android.as_ref().unwrap().sha256_fingerprints,
        std::slice::from_ref(&print)
    );
    assert_eq!(links.apps[1].callback_path, "/oauth/app-callback");
    assert_eq!(
        links.apps[1].ios.as_ref().unwrap().app_id(),
        "ABCDE12345.dev.stube.app"
    );

    let per_app = load(&format!(
        "[[identity.app_links.app]]\ncallback_path = \"/oauth/app-callback/photos\"\n\
         [identity.app_links.app.android]\npackage = \"dev.stube.photos\"\n\
         sha256_fingerprints = [\"{print}\"]\n\
         [identity.app_links.app.ios]\nteam_id = \"ABCDE12345\"\n\
         bundle_id = \"dev.stube.photos\"\n"
    ));
    per_app.check_unknown().unwrap();
    let identity: stube_identity::IdentityConfig = per_app
        .section(stube_identity::IdentityConfig::SECTION)
        .unwrap();
    let links = identity.app_links.unwrap();
    assert_eq!(links.apps.len(), 1);
    assert_eq!(links.apps[0].callback_path, "/oauth/app-callback/photos");
    assert_eq!(
        links.apps[0].ios.as_ref().unwrap().bundle_id,
        "dev.stube.photos"
    );
    assert_eq!(
        links.apps[0].android.as_ref().unwrap().package,
        "dev.stube.photos"
    );

    let typo = load(
        "[[identity.app_links.ios]]\nteam_id = \"ABCDE12345\"\nbundle_id = \"dev.stube.app\"\n\
         bundle = \"dev.stube.app\"\n",
    );
    // The nested table refuses unknown keys itself.
    let err = typo
        .section::<stube_identity::IdentityConfig>(stube_identity::IdentityConfig::SECTION)
        .unwrap_err();
    assert!(
        err.to_string().contains("unknown field: found `bundle`"),
        "{err}"
    );
}

#[test]
fn authz_retention_zero_fails_startup() {
    let load = |toml: &str| {
        let fx = fixture().file(toml);
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        sections.load(&fx.sources()).unwrap()
    };

    let err = load("[authz]\naudit_retention_days = 0\n")
        .section::<stube_authz::AuthzConfig>(stube_authz::AuthzConfig::SECTION)
        .unwrap_err();
    assert!(
        err.to_string().contains("authz.audit_retention_days"),
        "{err}"
    );

    let defaults = load("");
    defaults.check_unknown().unwrap();
    let authz: stube_authz::AuthzConfig = defaults.section("authz").unwrap();
    assert_eq!(authz.audit_retention_days.get(), 365);
}

#[test]
fn unknown_key_in_blobs_section_fails_startup() {
    let load = |fx: Fixture| {
        let mut sections = ConfigSections::default();
        register_sections(&mut sections);
        sections.load(&fx.sources()).unwrap()
    };
    let secret = TempDir::new().unwrap();
    let key_file = secret.path().join("secret-key");
    std::fs::write(&key_file, "s3-secret-from-file\n").unwrap();

    let known = load(
        fixture()
            .file("[blobs]\nbackend = \"s3\"\ngc_grace = \"3d\"\n[blobs.s3]\nbucket = \"stube\"\n")
            .env(
                "STUBE_BLOBS__S3__SECRET_ACCESS_KEY_FILE",
                key_file.to_str().unwrap(),
            ),
    );
    known.check_unknown().unwrap();
    let blobs: stube_blobs::BlobsConfig = known.section(stube_blobs::BlobsConfig::SECTION).unwrap();
    let s3 = blobs.s3.unwrap();
    assert_eq!(s3.bucket.as_deref(), Some("stube"));
    assert_eq!(
        s3.secret_access_key.unwrap().expose(),
        "s3-secret-from-file"
    );
    assert!(
        known
            .secret_values()
            .contains(&"s3-secret-from-file".to_owned())
    );

    for (toml, key) in [
        ("[blobs]\ngc_grase = \"3d\"\n", "blobs.gc_grase"),
        ("[blobs.s3]\nbuckit = \"stube\"\n", "blobs.s3.buckit"),
    ] {
        let err = load(fixture().file(toml)).check_unknown().unwrap_err();
        assert!(matches!(err, ConfigError::UnknownKey { .. }), "{err}");
        assert!(err.to_string().contains(key), "{err}");
    }
}
