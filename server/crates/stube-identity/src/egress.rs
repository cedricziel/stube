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
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use ipnet::{IpNet, Ipv4Net, Ipv6Net};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Semaphore;

use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::redirect::Policy;
use url::Url;

/// Longest a fetch may take, connection included.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// Largest accepted response body of [`Egress::get`], in bytes.
pub const MAX_BODY: usize = 5 * 1024;
/// Most DNS lookups in flight; the system resolver cannot be cancelled, so a
/// slow name server must not tie up the blocking pool.
const MAX_LOOKUPS: usize = 8;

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

/// Which addresses may be connected to.
#[derive(Debug)]
struct AddressPolicy {
    /// `identity.egress_deny`.
    deny: Vec<IpNet>,
}

impl AddressPolicy {
    /// Whether `ip` may be connected to; fails closed when the interfaces
    /// cannot be listed.
    fn allows(&self, ip: IpAddr) -> Result<bool, EgressError> {
        if !is_global(ip) || self.deny.iter().any(|net| net.contains(&ip)) {
            return Ok(false);
        }
        let local = if_addrs::get_if_addrs()
            .map_err(|e| EgressError::Failed(format!("cannot list network interfaces: {e}")))?;
        Ok(!own_networks(local.iter().map(if_addrs::Interface::ip)).any(|net| net.contains(&ip)))
    }
}

/// The networks of the instance's own addresses: each address itself and,
/// for IPv6, its /64 (the LAN a global IPv6 address sits on).
fn own_networks(addresses: impl Iterator<Item = IpAddr>) -> impl Iterator<Item = IpNet> {
    addresses.map(|ip| match ip {
        IpAddr::V4(v4) => IpNet::V4(Ipv4Net::from(v4)),
        IpAddr::V6(v6) => IpNet::V6(Ipv6Net::new_assert(v6, 64).trunc()),
    })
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
        let policy = Arc::new(AddressPolicy { deny });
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
            .dns_resolver(Arc::new(GlobalOnly {
                policy: policy.clone(),
                lookups: Arc::new(Semaphore::new(MAX_LOOKUPS)),
            }))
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
            && !self.policy.allows(ip)?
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
        if cause.is::<NonGlobal>() {
            return EgressError::NotGlobal;
        }
        if let Some(refusal) = cause.downcast_ref::<EgressError>() {
            return refusal.clone();
        }
        source = cause.source();
    }
    EgressError::Failed(error.to_string())
}

/// The resolver error for a name with no global address.
#[derive(Debug, thiserror::Error)]
#[error("the name resolves to no public address")]
struct NonGlobal;

/// Resolves with the system resolver and keeps only the addresses the
/// policy allows; a name with none fails, so the client never connects
/// inward.
#[derive(Debug)]
struct GlobalOnly {
    policy: Arc<AddressPolicy>,
    lookups: Arc<Semaphore>,
}

impl Resolve for GlobalOnly {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy.clone();
        let lookups = self.lookups.clone();
        Box::pin(async move {
            let _permit = tokio::time::timeout(TIMEOUT, lookups.acquire_owned())
                .await
                .map_err(|_| EgressError::Timeout)?
                .map_err(|e| EgressError::Failed(e.to_string()))?;
            let found = tokio::net::lookup_host((name.as_str(), 443)).await?;
            let mut global: Vec<SocketAddr> = Vec::new();
            for addr in found {
                if policy.allows(addr.ip())? {
                    global.push(addr);
                }
            }
            if global.is_empty() {
                let error: Box<dyn StdError + Send + Sync> = Box::new(NonGlobal);
                return Err(error);
            }
            let addrs: Addrs = Box::new(global.into_iter());
            Ok(addrs)
        })
    }
}

/// Whether `ip` is a globally routable unicast address. IPv6 must be in
/// `2000::/3` outside `2001::/23`, the documentation prefixes and 6to4, which
/// rules out every form that embeds an IPv4 address (mapped, compatible,
/// NAT64, 6to4, Teredo). IPv4 excludes the private, shared, loopback,
/// link-local, documentation, benchmarking, multicast and reserved ranges
/// and 192.0.0.0/24; a few small special-purpose blocks that are routed
/// globally (AS112, AMT) are allowed.
#[must_use]
pub(crate) fn is_global(ip: IpAddr) -> bool {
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

    #[test]
    fn own_networks_cover_the_lan() {
        let nets: Vec<IpNet> = own_networks(
            [
                IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7)),
                IpAddr::V6("2a02:810d:1:2:aaaa:bbbb:cccc:dddd".parse().unwrap()),
            ]
            .into_iter(),
        )
        .collect();
        assert_eq!(nets[0], "203.0.113.7/32".parse::<IpNet>().unwrap());
        assert_eq!(nets[1], "2a02:810d:1:2::/64".parse::<IpNet>().unwrap());
        // The NAS next to the server on the same /64.
        assert!(nets[1].contains(&"2a02:810d:1:2::5".parse::<IpAddr>().unwrap()));
    }

    #[test]
    fn configured_networks_are_refused() {
        let policy = AddressPolicy {
            deny: vec![
                "8.8.8.0/24".parse().unwrap(),
                "2a02:810d::/32".parse().unwrap(),
            ],
        };
        assert!(!policy.allows("8.8.8.8".parse().unwrap()).unwrap());
        assert!(!policy.allows("2a02:810d:9::1".parse().unwrap()).unwrap());
        assert!(!policy.allows("10.0.0.1".parse().unwrap()).unwrap());
        assert!(policy.allows("9.9.9.9".parse().unwrap()).unwrap());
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
