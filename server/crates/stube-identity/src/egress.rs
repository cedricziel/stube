//! Outbound HTTP for documents a client names (Client ID Metadata Documents,
//! upstream `OpenID` discovery), guarded against SSRF (design.md, "CIMD fetch
//! as SSRF vector"):
//! - `https` on port 443 only, no proxy, no redirects, 5 s, 5 KB;
//! - every address a host resolves to must be globally routable, checked
//!   after DNS by the client's own resolver, so a name cannot point at the
//!   instance's network; an IP literal is checked before any connection.

use std::error::Error as StdError;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use webauthn_rs::prelude::Url;

/// Longest a fetch may take, connection included.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// Largest accepted response body, in bytes.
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
    /// The body exceeds [`MAX_BODY`].
    #[error("the document exceeds {MAX_BODY} bytes")]
    TooLarge,
    /// The fetch took longer than [`TIMEOUT`].
    #[error("the fetch timed out")]
    Timeout,
    /// Connecting, TLS or reading failed.
    #[error("the fetch failed: {0}")]
    Failed(String),
}

/// The guarded HTTP client.
#[derive(Debug, Clone)]
pub struct Egress {
    client: reqwest::Client,
}

impl Egress {
    /// A client that trusts the system's root certificates.
    ///
    /// # Errors
    ///
    /// [`EgressError::Failed`] when no root certificate loads or the client
    /// cannot be built.
    pub fn new() -> Result<Self, EgressError> {
        let mut roots = rustls::RootCertStore::empty();
        let loaded = rustls_native_certs::load_native_certs();
        for cert in loaded.certs {
            // Unparseable system certificates are skipped, as browsers do.
            let _ = roots.add(cert);
        }
        if roots.is_empty() {
            return Err(EgressError::Failed("no system root certificates".into()));
        }
        #[expect(
            deprecated,
            reason = "ring, as for sqlx: aws-lc-rs needs a C toolchain; these fetches carry public documents only"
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
            .connect_timeout(TIMEOUT)
            .dns_resolver(Arc::new(GlobalOnly))
            .user_agent(concat!("Stube/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| EgressError::Failed(e.to_string()))?;
        Ok(Self { client })
    }

    /// Fetches `url` (expecting JSON) under the rules in the module docs;
    /// returns the body of a 200 answer.
    ///
    /// # Errors
    ///
    /// [`EgressError`] naming the rule or failure.
    pub async fn get(&self, url: &Url) -> Result<Vec<u8>, EgressError> {
        if url.scheme() != "https" {
            return Err(EgressError::NotHttps);
        }
        if url.port_or_known_default() != Some(443) {
            return Err(EgressError::Port);
        }
        // The client skips its resolver for IP literals.
        let literal = match url.host() {
            Some(url::Host::Ipv4(ip)) => Some(IpAddr::V4(ip)),
            Some(url::Host::Ipv6(ip)) => Some(IpAddr::V6(ip)),
            Some(url::Host::Domain(_)) => None,
            None => return Err(EgressError::NotGlobal),
        };
        if literal.is_some_and(|ip| !is_global(ip)) {
            return Err(EgressError::NotGlobal);
        }
        let mut response = self
            .client
            .get(url.as_str())
            .header(http::header::ACCEPT, "application/json")
            .send()
            .await
            .map_err(|e| classify(&e))?;
        if response.status() != http::StatusCode::OK {
            return Err(EgressError::Status(response.status().as_u16()));
        }
        if response
            .content_length()
            .is_some_and(|len| len > MAX_BODY as u64)
        {
            return Err(EgressError::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| classify(&e))? {
            if body.len() + chunk.len() > MAX_BODY {
                return Err(EgressError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

fn classify(error: &reqwest::Error) -> EgressError {
    if error.is_timeout() {
        return EgressError::Timeout;
    }
    let mut source: Option<&(dyn StdError + 'static)> = error.source();
    while let Some(cause) = source {
        if cause.is::<NonGlobal>() {
            return EgressError::NotGlobal;
        }
        source = cause.source();
    }
    EgressError::Failed(error.to_string())
}

/// The resolver error for a name with no global address.
#[derive(Debug, thiserror::Error)]
#[error("the name resolves to no public address")]
struct NonGlobal;

/// Resolves with the system resolver and keeps only global addresses; a
/// name with none fails, so the client never connects inward.
#[derive(Debug)]
struct GlobalOnly;

impl Resolve for GlobalOnly {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 443)).await?;
            let global: Vec<SocketAddr> = found.filter(|addr| is_global(addr.ip())).collect();
            if global.is_empty() {
                let error: Box<dyn StdError + Send + Sync> = Box::new(NonGlobal);
                return Err(error);
            }
            let addrs: Addrs = Box::new(global.into_iter());
            Ok(addrs)
        })
    }
}

/// Whether `ip` is a globally routable unicast address. Every special-use
/// range of the IANA registries is refused, including forms that embed an
/// IPv4 address (IPv4-mapped and -compatible, NAT64, 6to4, Teredo), since
/// those could reach a private IPv4 network through a translator.
#[must_use]
pub fn is_global(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_global_v4(v4),
        IpAddr::V6(v6) => is_global_v6(v6),
    }
}

fn is_global_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(a == 0                                   // "this network" 0/8
        || a == 10                             // private
        || a == 127                            // loopback
        || (a == 100 && (64..128).contains(&b)) // CGNAT 100.64/10
        || (a == 169 && b == 254)              // link-local
        || (a == 172 && (16..32).contains(&b)) // private
        || (a == 192 && b == 0 && c == 0)      // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2)      // TEST-NET-1
        || (a == 192 && b == 88 && c == 99)    // 6to4 relay anycast
        || (a == 192 && b == 168)              // private
        || (a == 198 && (18..20).contains(&b)) // benchmarking
        || (a == 198 && b == 51 && c == 100)   // TEST-NET-2
        || (a == 203 && b == 0 && c == 113)    // TEST-NET-3
        || a >= 224) // multicast, reserved, broadcast
}

fn is_global_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // Only global unicast (2000::/3) can be public.
    if s[0] & 0xe000 != 0x2000 {
        return false;
    }
    // 2001::/23 holds IETF assignments (Teredo, ORCHID, benchmarking);
    // 2001:db8::/32 and 3fff::/20 are documentation; 2002::/16 is 6to4.
    !((s[0] == 0x2001 && (s[1] < 0x0200 || s[1] == 0x0db8))
        || (s[0] == 0x3fff && s[1] < 0x1000)
        || s[0] == 0x2002)
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    use super::*;

    #[tokio::test]
    async fn private_address_is_refused_before_connect() {
        let egress = Egress::new().unwrap();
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

    #[test]
    fn ipv4_mapped_and_cgnat_refused() {
        for ip in [
            IpAddr::V4(Ipv4Addr::new(0, 1, 2, 3)),
            IpAddr::V4(Ipv4Addr::new(100, 64, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(100, 127, 255, 254)),
            IpAddr::V4(Ipv4Addr::new(169, 254, 169, 254)),
            IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(192, 0, 0, 8)),
            IpAddr::V4(Ipv4Addr::new(198, 18, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(224, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::new(240, 0, 0, 1)),
            IpAddr::V4(Ipv4Addr::BROADCAST),
            // IPv4-mapped, IPv4-compatible, NAT64 (well-known and local-use),
            // 6to4 and Teredo forms embed an IPv4 address.
            IpAddr::V6("::ffff:127.0.0.1".parse().unwrap()),
            IpAddr::V6("::ffff:8.8.8.8".parse().unwrap()),
            IpAddr::V6("::127.0.0.1".parse().unwrap()),
            IpAddr::V6("64:ff9b::a00:1".parse().unwrap()),
            IpAddr::V6("64:ff9b:1::a00:1".parse().unwrap()),
            IpAddr::V6("2002:a00:1::1".parse().unwrap()),
            IpAddr::V6("2001:0:a00:1::1".parse().unwrap()),
            IpAddr::V6(Ipv6Addr::UNSPECIFIED),
            IpAddr::V6("fe80::1".parse().unwrap()),
            IpAddr::V6("fec0::1".parse().unwrap()),
            IpAddr::V6("ff02::1".parse().unwrap()),
            IpAddr::V6("2001:db8::1".parse().unwrap()),
            IpAddr::V6("100::1".parse().unwrap()),
        ] {
            assert!(!is_global(ip), "{ip}");
        }
        for ip in [
            IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
            IpAddr::V4(Ipv4Addr::new(100, 63, 255, 255)),
            IpAddr::V4(Ipv4Addr::new(100, 128, 0, 0)),
            IpAddr::V6("2606:4700:4700::1111".parse().unwrap()),
        ] {
            assert!(is_global(ip), "{ip}");
        }
    }
}
