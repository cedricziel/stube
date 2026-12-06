//! The `[web]` configuration section (client-architecture design D2).

use std::net::SocketAddr;

use serde::Deserialize;
use url::Url;

/// `[web]`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct WebConfig {
    /// Vite dev-server origins (`http://localhost:5173`) the shell document's CSP admits in
    /// `script-src` and `connect-src`, for module development against a running server.
    /// Refused unless both `server.public_url` and `server.listen` are loopback addresses.
    pub dev_origins: Vec<Url>,
}

impl WebConfig {
    /// The section path the server registers this type under.
    pub const SECTION: &'static str = "web";
    /// The keys of the section that hold secrets; none.
    pub const SECRET_KEYS: &'static [&'static str] = &[];

    /// Checks the section against the instance's public URL and listen address.
    ///
    /// # Errors
    ///
    /// A dev origin that is not a bare `http`/`https` origin, or any dev origin while
    /// `public_url` or `listen` is not a loopback address: the widened policy must reach
    /// no other machine.
    pub fn check(&self, public_url: &Url, listen: SocketAddr) -> Result<(), WebConfigError> {
        for origin in &self.dev_origins {
            let bare = matches!(origin.scheme(), "http" | "https")
                && origin.host().is_some()
                && origin.username().is_empty()
                && origin.password().is_none()
                && origin.path() == "/"
                && origin.query().is_none()
                && origin.fragment().is_none();
            if !bare {
                return Err(WebConfigError::NotAnOrigin(origin.to_string()));
            }
        }
        if !self.dev_origins.is_empty() {
            if !is_loopback(public_url) {
                return Err(WebConfigError::DevOriginsNeedLoopback(
                    public_url.to_string(),
                ));
            }
            if !listen.ip().is_loopback() {
                return Err(WebConfigError::DevOriginsNeedLoopback(listen.to_string()));
            }
        }
        Ok(())
    }

    /// The dev origins as CSP sources (`http://localhost:5173`).
    pub(crate) fn dev_sources(&self) -> impl Iterator<Item = String> + '_ {
        self.dev_origins
            .iter()
            .map(|origin| origin.origin().ascii_serialization())
    }
}

/// Whether `url` names this machine: `localhost` or a loopback address.
fn is_loopback(url: &Url) -> bool {
    match url.host() {
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// A refused `[web]` section.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WebConfigError {
    /// A dev origin has a path, query, credentials or a scheme other than http(s).
    #[error("dev origin `{0}` must be a bare http or https origin such as http://localhost:5173")]
    NotAnOrigin(String),
    /// Dev origins on an instance reachable beyond this machine.
    #[error(
        "dev_origins widen the shell's Content-Security-Policy and are allowed only while server.public_url and server.listen are loopback addresses, not `{0}`"
    )]
    DevOriginsNeedLoopback(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOPBACK: SocketAddr =
        SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 8080);
    const ANY: SocketAddr =
        SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 8080);

    fn config(origins: &[&str]) -> WebConfig {
        WebConfig {
            dev_origins: origins.iter().map(|o| o.parse().unwrap()).collect(),
        }
    }

    #[test]
    fn dev_origins_refused_for_non_loopback_public_url() {
        let dev = config(&["http://localhost:5173"]);
        let public: Url = "https://home.example.net".parse().unwrap();
        assert!(matches!(
            dev.check(&public, LOOPBACK),
            Err(WebConfigError::DevOriginsNeedLoopback(_))
        ));
        // A name that merely starts with a loopback-looking label is not loopback.
        let tricky: Url = "http://localhost.example.net:8080".parse().unwrap();
        assert!(dev.check(&tricky, LOOPBACK).is_err());

        for public in [
            "http://localhost:8080",
            "http://127.0.0.1:8080",
            "http://[::1]:8080",
        ] {
            assert_eq!(
                dev.check(&public.parse().unwrap(), LOOPBACK),
                Ok(()),
                "{public}"
            );
        }
        assert_eq!(
            config(&[]).check(&"https://home.example.net".parse().unwrap(), ANY),
            Ok(())
        );
    }

    #[test]
    fn dev_origins_refused_for_non_loopback_listener() {
        // A loopback URL does not help while other machines can connect.
        let dev = config(&["http://localhost:5173"]);
        assert!(matches!(
            dev.check(&"http://localhost:8080".parse().unwrap(), ANY),
            Err(WebConfigError::DevOriginsNeedLoopback(_))
        ));
    }

    #[test]
    fn dev_origins_must_be_bare_origins() {
        let public: Url = "http://localhost:8080".parse().unwrap();
        for origin in [
            "http://localhost:5173/src",
            "http://localhost:5173/?x=1",
            "http://user@localhost:5173",
            "ftp://localhost:5173",
        ] {
            assert!(
                matches!(
                    config(&[origin]).check(&public, LOOPBACK),
                    Err(WebConfigError::NotAnOrigin(_))
                ),
                "{origin}"
            );
        }
    }

    #[test]
    fn unknown_web_key_fails_startup() {
        let error = serde_json::from_value::<WebConfig>(serde_json::json!({
            "dev_origin": ["http://localhost:5173"],
        }))
        .unwrap_err();
        assert!(error.to_string().contains("dev_origin"), "{error}");
        let ok: WebConfig = serde_json::from_value(serde_json::json!({})).unwrap();
        assert_eq!(ok, WebConfig::default());
    }
}
