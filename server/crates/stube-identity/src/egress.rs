//! Outbound HTTP for documents a client names (Client ID Metadata Documents,
//! upstream `OpenID` discovery), guarded against SSRF (design.md, "CIMD fetch
//! as SSRF vector"):
//! - `https` on port 443 only, no proxy, no redirects, 5 s, 5 KB unless the caller sets another limit;
//! - every address a host resolves to must be globally routable and outside
//!   the instance's own networks (each interface address and, for IPv6, its
//!   /64, re-read at every lookup) and `identity.egress_deny`, checked after
//!   DNS by the client's own resolver; an IP literal is checked before any
//!   connection. A home LAN with global IPv6 needs the interface rule, and
//!   other household prefixes (a delegated /56, the router's public IPv4)
//!   belong in `identity.egress_deny`.

use std::error::Error as StdError;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use ipnet::IpNet;
use reqwest::redirect::Policy;
use stube_egress::{AddressPolicy, CheckedResolver, LookupTimeout, NoAllowedAddress, PolicyError};
use url::Url;

/// Longest a fetch may take, connection included.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// Largest accepted response body of [`Egress::get`], in bytes.
pub const MAX_BODY: usize = 5 * 1024;

/// A fetch was refused or failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum EgressError {
    /// The URL is not `https`.
    #[error("only https URLs are fetched")]
    NotHttps,
    /// The URL names a port other than 443.
    #[error("only port 443 is fetched")]
    Port,
    /// The host is, or resolves only to, a non-global address.
    #[error("the host does not resolve to a public address")]
    NotGlobal,
    /// The answer was a redirect or another non-200 status.
    #[error("the server answered {0}")]
    Status(u16),
    /// The body exceeds the fetch's limit.
    #[error("the document is too large")]
    TooLarge,
    /// The fetch took longer than [`TIMEOUT`].
    #[error("the fetch timed out")]
    Timeout,
    /// Connecting, TLS or reading failed.
    #[error("the fetch failed: {0}")]
    Failed(String),
}

/// A fetched document and how long its server allows caching it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Fetched {
    /// The body of the 200 answer.
    pub body: Vec<u8>,
    /// `Cache-Control: max-age` in seconds, when given.
    pub max_age: Option<u64>,
}

impl Fetched {
    /// A document with its cache lifetime.
    #[must_use]
    pub fn new(body: Vec<u8>, max_age: Option<u64>) -> Self {
        Self { body, max_age }
    }
}

/// `Cache-Control: max-age`, if any.
fn max_age(headers: &http::HeaderMap) -> Option<u64> {
    headers
        .get_all(http::header::CACHE_CONTROL)
        .iter()
        .flat_map(|value| value.to_str().unwrap_or("").split(','))
        .find_map(|directive| {
            let directive = directive.trim().to_ascii_lowercase();
            let (name, value) = directive.split_once('=')?;
            (name.trim() == "max-age")
                .then(|| value.trim().trim_matches('"').parse().ok())
                .flatten()
        })
}

/// The guarded HTTP client. Build one and share its clones: building loads
/// the system root certificates, and clones share one connection pool.
#[derive(Debug, Clone)]
pub struct Egress {
    client: reqwest::Client,
    policy: Arc<AddressPolicy>,
}

impl Egress {
    /// A client that trusts the system's root certificates and refuses the
    /// networks in `deny` (`identity.egress_deny`) besides the built-in
    /// rules.
    ///
    /// # Errors
    ///
    /// [`EgressError::Failed`] when no root certificate loads or the client
    /// cannot be built.
    pub fn new(deny: Vec<IpNet>) -> Result<Self, EgressError> {
        let mut roots = rustls::RootCertStore::empty();
        let loaded = rustls_native_certs::load_native_certs();
        for cert in loaded.certs {
            // Unparseable system certificates are skipped, as browsers do.
            let _ = roots.add(cert);
        }
        if roots.is_empty() {
            let causes: Vec<String> = loaded.errors.iter().map(ToString::to_string).collect();
            return Err(EgressError::Failed(format!(
                "no system root certificates: {}",
                causes.join("; ")
            )));
        }
        Self::with_roots(roots, deny)
    }

    fn with_roots(roots: rustls::RootCertStore, deny: Vec<IpNet>) -> Result<Self, EgressError> {
        let policy = Arc::new(AddressPolicy::new(deny));
        #[expect(
            deprecated,
            reason = "ring, as for sqlx: aws-lc-rs needs a C toolchain"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|e| EgressError::Failed(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(Policy::none())
            .timeout(TIMEOUT)
            .dns_resolver(Arc::new(CheckedResolver::new(Arc::clone(&policy))))
            .user_agent(concat!("Stube/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| EgressError::Failed(e.to_string()))?;
        Ok(Self { client, policy })
    }

    /// Fetches `url` (expecting JSON) under the rules in the module docs;
    /// returns the body of a 200 answer and its `max-age`.
    ///
    /// # Errors
    ///
    /// [`EgressError`] naming the rule or failure.
    pub async fn get(&self, url: &Url) -> Result<Fetched, EgressError> {
        self.get_up_to(url, MAX_BODY).await
    }

    /// [`Self::get`] accepting a body of at most `limit` bytes.
    ///
    /// # Errors
    ///
    /// As [`Self::get`].
    pub(crate) async fn get_up_to(&self, url: &Url, limit: usize) -> Result<Fetched, EgressError> {
        self.check(url)?;
        let response = self
            .client
            .get(url.clone())
            .header(http::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| classify(&e))?;
        read_body(response, limit).await
    }

    /// Posts the urlencoded `form` to `url` under the same rules, with the
    /// `Authorization` header `authorization`, if any.
    ///
    /// # Errors
    ///
    /// As [`Self::get`].
    pub(crate) async fn post_form_up_to(
        &self,
        url: &Url,
        form: String,
        authorization: Option<&str>,
        limit: usize,
    ) -> Result<Fetched, EgressError> {
        self.check(url)?;
        let mut request = self
            .client
            .post(url.clone())
            .header(http::header::ACCEPT, "application/json")
            .header(
                http::header::CONTENT_TYPE,
                "application/x-www-form-urlencoded",
            )
            .body(form);
        if let Some(value) = authorization {
            let mut value = http::HeaderValue::from_str(value)
                .map_err(|e| EgressError::Failed(e.to_string()))?;
            value.set_sensitive(true);
            request = request.header(http::header::AUTHORIZATION, value);
        }
        let response = request.send().await.map_err(|e| classify(&e))?;
        read_body(response, limit).await
    }

    /// The rules a URL must meet before any connection.
    fn check(&self, url: &Url) -> Result<(), EgressError> {
        if url.scheme() != "https" {
            return Err(EgressError::NotHttps);
        }
        if url.port_or_known_default() != Some(443) {
            return Err(EgressError::Port);
        }
        // The client skips its resolver for IP literals.
        let literal = match url.host() {
            Some(url::Host::Domain(_)) => None,
            Some(url::Host::Ipv4(ip)) => Some(IpAddr::V4(ip)),
            Some(url::Host::Ipv6(ip)) => Some(IpAddr::V6(ip)),
            None => return Err(EgressError::NotGlobal),
        };
        if let Some(ip) = literal
            && !self
                .policy
                .allows(ip)
                .map_err(|error| EgressError::Failed(error.to_string()))?
        {
            return Err(EgressError::NotGlobal);
        }
        Ok(())
    }
}

/// The body of a 200 answer of at most `limit` bytes. A redirect is an
/// error like any other status, since the client follows none.
async fn read_body(mut response: reqwest::Response, limit: usize) -> Result<Fetched, EgressError> {
    if response.status() != http::StatusCode::OK {
        return Err(EgressError::Status(response.status().as_u16()));
    }
    if response
        .content_length()
        .is_some_and(|len| len > limit as u64)
    {
        return Err(EgressError::TooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| classify(&e))? {
        if body.len() + chunk.len() > limit {
            return Err(EgressError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Fetched::new(body, max_age(response.headers())))
}

fn classify(error: &reqwest::Error) -> EgressError {
    if error.is_timeout() {
        return EgressError::Timeout;
    }
    let mut source: Option<&(dyn StdError + 'static)> = error.source();
    while let Some(cause) = source {
        if cause.is::<NoAllowedAddress>() {
            return EgressError::NotGlobal;
        }
        if cause.is::<LookupTimeout>() {
            return EgressError::Timeout;
        }
        if let Some(policy) = cause.downcast_ref::<PolicyError>() {
            return EgressError::Failed(policy.to_string());
        }
        source = cause.source();
    }
    EgressError::Failed(error.to_string())
}

#[cfg(test)]
mod tests {

    use super::*;

    #[tokio::test]
    async fn private_address_is_refused_before_connect() {
        let egress = Egress::with_roots(rustls::RootCertStore::empty(), Vec::new()).unwrap();
        for url in [
            "https://127.0.0.1/doc",
            "https://10.1.2.3/doc",
            "https://192.168.1.1/doc",
            "https://[::1]/doc",
            "https://[fd00::1]/doc",
            "https://0x7f.1/doc",
            // A name that resolves to loopback is refused by the resolver.
            "https://localhost/doc",
        ] {
            let result = egress.get(&url.parse().unwrap()).await;
            assert_eq!(result.unwrap_err(), EgressError::NotGlobal, "{url}");
        }
        for (url, want) in [
            ("http://example.com/doc", EgressError::NotHttps),
            ("https://example.com:8443/doc", EgressError::Port),
        ] {
            assert_eq!(
                egress.get(&url.parse().unwrap()).await.unwrap_err(),
                want,
                "{url}"
            );
        }
    }

    #[tokio::test]
    async fn interface_list_error_keeps_its_message() {
        struct Broken;

        impl reqwest::dns::Resolve for Broken {
            fn resolve(&self, _: reqwest::dns::Name) -> reqwest::dns::Resolving {
                Box::pin(async {
                    let error = PolicyError::Interfaces(std::io::Error::other("boom"));
                    let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(error);
                    Err(boxed)
                })
            }
        }

        #[expect(
            deprecated,
            reason = "ring, as for sqlx: aws-lc-rs needs a C toolchain"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(rustls::RootCertStore::empty())
            .with_no_client_auth();
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .dns_resolver(Arc::new(Broken))
            .build()
            .unwrap();
        let error = client
            .get("https://example.test/")
            .send()
            .await
            .expect_err("interface list failure");
        assert_eq!(
            classify(&error),
            EgressError::Failed("cannot list network interfaces: boom".into())
        );
    }

    #[test]
    fn max_age_forms() {
        let parse = |values: &[&str]| {
            let mut headers = http::HeaderMap::new();
            for value in values {
                headers.append(http::header::CACHE_CONTROL, value.parse().unwrap());
            }
            max_age(&headers)
        };
        assert_eq!(parse(&["public, max-age=600"]), Some(600));
        assert_eq!(parse(&["max-age = 600"]), Some(600));
        assert_eq!(parse(&["Max-Age=\"60\""]), Some(60));
        assert_eq!(parse(&["public", "max-age=5"]), Some(5));
        assert_eq!(parse(&["max-age"]), None);
        assert_eq!(parse(&["no-store"]), None);
        assert_eq!(parse(&[]), None);
    }

    #[tokio::test]
    async fn redirects_and_large_bodies_are_refused() {
        let answer = |status: u16, body: Vec<u8>| {
            reqwest::Response::from(
                http::Response::builder()
                    .status(status)
                    .header(http::header::LOCATION, "https://10.0.0.1/")
                    .header(http::header::CACHE_CONTROL, "public, max-age=600")
                    .body(body)
                    .unwrap(),
            )
        };
        assert_eq!(
            read_body(answer(302, Vec::new()), MAX_BODY).await,
            Err(EgressError::Status(302))
        );
        assert_eq!(
            read_body(answer(200, vec![b'x'; MAX_BODY + 1]), MAX_BODY).await,
            Err(EgressError::TooLarge)
        );
        assert_eq!(
            read_body(answer(200, b"{}".to_vec()), MAX_BODY).await,
            Ok(Fetched::new(b"{}".to_vec(), Some(600)))
        );
        assert_eq!(
            read_body(answer(200, vec![b'x'; MAX_BODY]), MAX_BODY)
                .await
                .map(|f| f.body.len()),
            Ok(MAX_BODY)
        );
    }
}
