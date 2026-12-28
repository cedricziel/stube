//! The sections owned by the server: `[server]`, `[database]`, `[observability]`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::Duration;

use ipnet::IpNet;
use serde::Deserialize;
use url::{Host, Url};

use super::{Config, ConfigError, ConfigSections, Secret, Sources};

/// `[server]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ServerConfig {
    /// Address of the public listener.
    pub listen: SocketAddr,
    /// The URL clients reach the server at.
    pub public_url: Option<Url>,
    /// Directory for server-owned files.
    pub data_dir: PathBuf,
    /// The master key file; defaults to `<data_dir>/master.key`.
    pub master_key_file: Option<PathBuf>,
    /// Reverse proxies whose forwarding headers are trusted.
    pub trusted_proxies: Vec<IpNet>,
    /// How long graceful shutdown waits for in-flight requests.
    #[serde(deserialize_with = "super::duration::deserialize")]
    pub shutdown_timeout: Duration,
}

impl ServerConfig {
    /// The master key file: the configured one, else `<data_dir>/master.key`.
    #[must_use]
    pub fn key_file(&self) -> PathBuf {
        self.master_key_file
            .clone()
            .unwrap_or_else(|| self.data_dir.join("master.key"))
    }

    /// Where `stube upgrade` leaves what became of the last update: `update.json` next to the
    /// master key file, which both of them already know, so no setting is needed (an older
    /// server refuses a setting it does not know).
    #[must_use]
    pub fn update_record_file(&self) -> PathBuf {
        self.key_file().with_file_name("update.json")
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 8080)),
            public_url: None,
            data_dir: PathBuf::from("./data"),
            master_key_file: None,
            trusted_proxies: Vec::new(),
            shutdown_timeout: Duration::from_secs(30),
        }
    }
}

/// `[database]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct DatabaseConfig {
    /// The PostgreSQL connection URL.
    pub url: Option<Secret>,
    /// Upper bound of the connection pool.
    pub max_connections: u32,
    /// How long startup waits for the database.
    #[serde(deserialize_with = "super::duration::deserialize")]
    pub connect_timeout: Duration,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            url: None,
            max_connections: 10,
            connect_timeout: Duration::from_secs(30),
        }
    }
}

/// Log line format.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    /// Human-readable text.
    #[default]
    Text,
    /// One JSON object per line.
    Json,
}

/// `[observability]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ObservabilityConfig {
    /// Log filter directives; `RUST_LOG` overrides them. `nom_exif` below `warn` is logged
    /// only when a directive names it.
    pub log_filter: String,
    /// Log line format.
    pub log_format: LogFormat,
    /// OTLP collector endpoint; unset exports nothing.
    pub otlp_endpoint: Option<Url>,
    /// `service.name` of exported telemetry.
    pub service_name: String,
    /// Whether the admin listener runs.
    pub admin_enabled: bool,
    /// Address of the admin listener.
    pub admin_listen: SocketAddr,
}

impl Default for ObservabilityConfig {
    fn default() -> Self {
        Self {
            log_filter: "info".into(),
            log_format: LogFormat::Text,
            otlp_endpoint: None,
            service_name: "stube".into(),
            admin_enabled: true,
            admin_listen: SocketAddr::from((Ipv4Addr::LOCALHOST, 9464)),
        }
    }
}

/// The server's own sections.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct CoreConfig {
    /// `[server]`.
    pub server: ServerConfig,
    /// `[database]`.
    pub database: DatabaseConfig,
    /// `[observability]`.
    pub observability: ObservabilityConfig,
    /// The validated `server.public_url`, defaulted on a loopback listener.
    pub public_url: Url,
    /// The required `database.url`.
    pub database_url: Secret,
}

impl CoreConfig {
    /// Registers `[server]`, `[database]` and `[observability]`.
    pub fn register(sections: &mut ConfigSections) {
        sections.register::<ServerConfig>("server", &[]);
        sections.register::<DatabaseConfig>("database", &["url"]);
        sections.register::<ObservabilityConfig>("observability", &[]);
    }

    /// Loads the configuration with only the server's sections registered.
    ///
    /// # Errors
    ///
    /// Any [`ConfigError`] from loading or extracting.
    pub fn load(sources: &Sources) -> Result<(Config, Self), ConfigError> {
        let mut sections = ConfigSections::default();
        Self::register(&mut sections);
        let config = sections.load(sources)?;
        let core = Self::from_config(&config)?;
        Ok((config, core))
    }

    /// Extracts the server's sections.
    ///
    /// # Errors
    ///
    /// [`ConfigError::Invalid`] naming the first invalid key.
    pub fn from_config(config: &Config) -> Result<Self, ConfigError> {
        let server: ServerConfig = config.section("server")?;
        let public_url = public_url(config, &server)?;
        let observability: ObservabilityConfig = config.section("observability")?;
        if let Err(e) = tracing_subscriber::EnvFilter::try_new(&observability.log_filter) {
            return Err(ConfigError::Invalid {
                key: "observability.log_filter".into(),
                origin: config.origin("observability.log_filter", None),
                reason: e.to_string(),
            });
        }
        let database: DatabaseConfig = config.section("database")?;
        let Some(database_url) = database.url.clone() else {
            return Err(ConfigError::Missing {
                key: "database.url".into(),
                var: "STUBE_DATABASE__URL".into(),
                reason: "the server stores everything in PostgreSQL".into(),
            });
        };
        Ok(Self {
            server,
            database,
            observability,
            public_url,
            database_url,
        })
    }
}

/// Validates `server.public_url`: an absolute `http` or `https` URL without
/// path, query or fragment, `https` unless the host is loopback. Unset, it
/// defaults to `http://<listen>` on a loopback listener.
fn public_url(config: &Config, server: &ServerConfig) -> Result<Url, ConfigError> {
    const KEY: &str = "server.public_url";
    let Some(url) = &server.public_url else {
        if server.listen.ip().is_loopback() {
            return Url::parse(&format!("http://{}", server.listen)).map_err(|e| {
                ConfigError::Invalid {
                    key: KEY.into(),
                    origin: "server.listen".into(),
                    reason: e.to_string(),
                }
            });
        }
        return Err(ConfigError::Missing {
            key: KEY.into(),
            var: "STUBE_SERVER__PUBLIC_URL".into(),
            reason: format!(
                "`server.listen` ({}) is not a loopback address",
                server.listen
            ),
        });
    };
    let invalid = |reason: &str| ConfigError::Invalid {
        key: KEY.into(),
        origin: config.origin(KEY, None),
        reason: reason.into(),
    };
    if !matches!(url.scheme(), "http" | "https") {
        return Err(invalid("must be an http or https URL"));
    }
    if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
        return Err(invalid("must not have a path, query or fragment"));
    }
    // It is published in the anonymous discovery document.
    if !url.username().is_empty() || url.password().is_some() {
        return Err(invalid("must not contain a user name or password"));
    }
    let loopback = match url.host() {
        Some(Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(Host::Ipv4(ip)) => IpAddr::V4(ip).is_loopback(),
        Some(Host::Ipv6(ip)) => IpAddr::V6(ip).is_loopback(),
        None => false,
    };
    if url.scheme() != "https" && !loopback {
        return Err(invalid(
            "https is required unless the host is loopback or localhost",
        ));
    }
    Ok(url.clone())
}
