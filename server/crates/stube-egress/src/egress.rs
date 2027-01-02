//! The guarded GET client.

use std::borrow::Cow;
use std::error::Error as _;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use reqwest::redirect::Policy as RedirectPolicy;
use stube_sdk::http_outbound::{HttpOutbound, OutboundRequest, OutboundResponse};
use stube_sdk::{EgressError, Reason};
use url::{Host, Url};

use crate::address::{AddressPolicy, PolicyError};
use crate::resolver::{CheckedResolver, Lookup, LookupTimeout, NoAllowedAddress, SystemLookup};

/// Longest a call may take.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// Largest accepted response body, in bytes.
pub const MAX_RESPONSE_BYTES: u64 = 5 * 1024 * 1024;
/// Longest a call of a [`Egress::for_hosts`] client may take.
pub const HOSTS_TIMEOUT: Duration = Duration::from_secs(60);
/// Largest response body a [`Egress::for_hosts`] client accepts, in bytes.
pub const HOSTS_MAX_RESPONSE_BYTES: u64 = 20 * 1024 * 1024;
/// Most redirects a call follows.
pub const MAX_REDIRECTS: u8 = 3;
/// Most bytes a module-supplied `Accept` value may have.
pub const MAX_ACCEPT_BYTES: usize = 1024;

/// The client could not be built.
#[derive(Debug, thiserror::Error)]
pub enum BuildError {
    /// No usable system root certificate was found.
    #[error("no system root certificates: {0}")]
    NoRoots(String),
    /// The TLS configuration is invalid.
    #[error("cannot build the TLS configuration: {0}")]
    Tls(String),
    /// The HTTP client could not be built.
    #[error("cannot build the HTTP client: {0}")]
    Client(String),
}

/// The guarded GET client shared by core crates and modules.
#[derive(Debug, Clone)]
pub struct Egress {
    client: reqwest::Client,
    policy: Arc<AddressPolicy>,
    timeout: Duration,
    max_response_bytes: u64,
    max_redirects: u8,
    hosts: Option<&'static [&'static str]>,
}

/// One complete bounded answer, with the server that sent it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) body: Bytes,
    pub(crate) host: String,
}

impl Egress {
    /// A client that trusts the system's root certificates and refuses the
    /// non-global ranges, the server's own networks and `deny`.
    ///
    /// # Errors
    ///
    /// [`BuildError`] when no root certificate loads or the client cannot be
    /// built.
    pub fn new(deny: Vec<ipnet::IpNet>) -> Result<Self, BuildError> {
        Self::with_policy(
            system_roots()?,
            Arc::new(AddressPolicy::new(deny)),
            Arc::new(SystemLookup),
            TIMEOUT,
            MAX_RESPONSE_BYTES,
            MAX_REDIRECTS,
        )
    }

    /// A client for the core that reaches only `hosts`, also after a redirect,
    /// and may take longer and read more than the one modules share. `hosts`
    /// are lower-case names; the address rules of [`Egress::new`] still apply.
    ///
    /// # Errors
    ///
    /// As [`Egress::new`].
    pub fn for_hosts(
        deny: Vec<ipnet::IpNet>,
        hosts: &'static [&'static str],
    ) -> Result<Self, BuildError> {
        Self::for_hosts_with(
            system_roots()?,
            Arc::new(AddressPolicy::new(deny)),
            Arc::new(SystemLookup),
            hosts,
        )
    }

    fn for_hosts_with(
        roots: rustls::RootCertStore,
        policy: Arc<AddressPolicy>,
        lookup: Arc<dyn Lookup>,
        hosts: &'static [&'static str],
    ) -> Result<Self, BuildError> {
        let egress = Self::with_policy(
            roots,
            policy,
            lookup,
            HOSTS_TIMEOUT,
            HOSTS_MAX_RESPONSE_BYTES,
            MAX_REDIRECTS,
        )?;
        Ok(Self {
            hosts: Some(hosts),
            ..egress
        })
    }

    pub(crate) fn with_policy(
        roots: rustls::RootCertStore,
        policy: Arc<AddressPolicy>,
        lookup: Arc<dyn Lookup>,
        timeout: Duration,
        max_response_bytes: u64,
        max_redirects: u8,
    ) -> Result<Self, BuildError> {
        #[expect(
            deprecated,
            reason = "ring, as for sqlx: aws-lc-rs needs a C toolchain"
        )]
        let provider = rustls::crypto::ring::default_provider();
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|error| BuildError::Tls(error.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let resolver = CheckedResolver::with_lookup(
            Arc::clone(&policy),
            lookup,
            crate::resolver::lookup_timeout(),
        );
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(RedirectPolicy::none())
            .pool_max_idle_per_host(0)
            .timeout(timeout)
            .dns_resolver(Arc::new(resolver))
            .user_agent(concat!("Stube/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| BuildError::Client(error.to_string()))?;
        Ok(Self {
            client,
            policy,
            timeout,
            max_response_bytes,
            max_redirects,
            hosts: None,
        })
    }

    /// Fetches one document, returning the complete answer's host.
    pub(crate) async fn fetch(&self, req: OutboundRequest) -> Result<Answer, EgressError> {
        validate_accept(&req.accept)?;
        let timeout = req
            .timeout
            .map_or(self.timeout, |asked| asked.min(self.timeout));
        let max_bytes = req
            .max_response_bytes
            .map_or(self.max_response_bytes, |asked| {
                asked.min(self.max_response_bytes)
            });
        let accept = req.accept;
        tokio::time::timeout(timeout, self.fetch_loop(req.url, accept, max_bytes))
            .await
            .map_err(|_| EgressError::UpstreamTimeout)?
    }

    fn check_hop(&self, url: &Url, redirect: bool) -> Result<(), EgressError> {
        check_url(&self.policy, url, redirect)?;
        match self.hosts {
            Some(hosts) if !url.host_str().is_some_and(|host| hosts.contains(&host)) => {
                Err(EgressError::DestinationNotAllowed(Reason::Host))
            }
            _ => Ok(()),
        }
    }

    async fn fetch_loop(
        &self,
        url: String,
        accept: Cow<'static, str>,
        max_bytes: u64,
    ) -> Result<Answer, EgressError> {
        tracing::trace!("http_outbound");
        let mut current = parse_initial(&url)?;
        let mut redirects: u8 = 0;
        loop {
            self.check_hop(&current, redirects > 0)?;
            let response = self
                .client
                .get(current.clone())
                .header(reqwest::header::ACCEPT, accept.as_ref())
                .header(reqwest::header::ACCEPT_ENCODING, "identity")
                .send()
                .await
                .map_err(|error| classify(&error))?;
            let status = response.status().as_u16();
            let host = host_of(&current);
            if is_redirect(status) {
                if redirects >= self.max_redirects {
                    return Err(EgressError::TooManyRedirects);
                }
                let location = response
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .ok_or(EgressError::DestinationNotAllowed(Reason::Redirect))?
                    .to_str()
                    .map_err(|_| EgressError::DestinationNotAllowed(Reason::Redirect))?;
                if location.trim().is_empty() {
                    return Err(EgressError::DestinationNotAllowed(Reason::Redirect));
                }
                let mut next = current
                    .join(location)
                    .map_err(|_| EgressError::DestinationNotAllowed(Reason::Redirect))?;
                next.set_fragment(None);
                current = next;
                redirects += 1;
                continue;
            }
            let body = read_body(response, max_bytes).await?;
            return Ok(Answer { status, body, host });
        }
    }
}

impl HttpOutbound for Egress {
    fn check(&self, url: &str) -> Result<(), EgressError> {
        self.check_hop(&parse_initial(url)?, false)
    }

    fn send(
        &self,
        req: OutboundRequest,
    ) -> stube_sdk::BoxFuture<'_, Result<OutboundResponse, EgressError>> {
        Box::pin(async move {
            let answer = self.fetch(req).await?;
            Ok(OutboundResponse::new(
                answer.status,
                answer.body,
                answer.host,
            ))
        })
    }
}

fn system_roots() -> Result<rustls::RootCertStore, BuildError> {
    let mut roots = rustls::RootCertStore::empty();
    let loaded = rustls_native_certs::load_native_certs();
    for cert in loaded.certs {
        // Unparseable system certificates are skipped, as browsers do.
        let _ = roots.add(cert);
    }
    if roots.is_empty() {
        let causes: Vec<String> = loaded.errors.iter().map(ToString::to_string).collect();
        return Err(BuildError::NoRoots(causes.join("; ")));
    }
    Ok(roots)
}

fn validate_accept(accept: &str) -> Result<(), EgressError> {
    if accept.len() > MAX_ACCEPT_BYTES || accept.bytes().any(|byte| !(0x20..=0x7e).contains(&byte))
    {
        return Err(EgressError::DestinationNotAllowed(Reason::Header));
    }
    Ok(())
}

fn parse_initial(url: &str) -> Result<Url, EgressError> {
    let parsed =
        Url::parse(url).map_err(|_| EgressError::DestinationNotAllowed(Reason::Invalid))?;
    if parsed.host_str().is_none() {
        return Err(EgressError::DestinationNotAllowed(Reason::Invalid));
    }
    Ok(parsed)
}

fn check_url(policy: &AddressPolicy, url: &Url, redirect: bool) -> Result<(), EgressError> {
    let refused = |reason: Reason| EgressError::DestinationNotAllowed(reason);
    if url.host().is_none() {
        return Err(refused(if redirect {
            Reason::Redirect
        } else {
            Reason::Invalid
        }));
    }
    if url.scheme() != "https" {
        return Err(refused(Reason::Scheme));
    }
    if url.port_or_known_default() != Some(443) {
        return Err(refused(Reason::Port));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(refused(Reason::UserInfo));
    }
    let literal = match url.host() {
        Some(Host::Domain(_)) => None,
        Some(Host::Ipv4(ip)) => Some(std::net::IpAddr::V4(ip)),
        Some(Host::Ipv6(ip)) => Some(std::net::IpAddr::V6(ip)),
        None => unreachable!("host checked above"),
    };
    if let Some(ip) = literal {
        let allowed = policy.allows(ip).map_err(policy_failure)?;
        if !allowed {
            return Err(refused(Reason::Address));
        }
    }
    Ok(())
}

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

fn host_of(url: &Url) -> String {
    match url.host() {
        Some(Host::Domain(domain)) => domain.to_owned(),
        Some(Host::Ipv4(ip)) => ip.to_string(),
        Some(Host::Ipv6(ip)) => ip.to_string(),
        None => String::new(),
    }
}

fn policy_failure(_: PolicyError) -> EgressError {
    EgressError::UpstreamFailed
}

async fn read_body(mut response: reqwest::Response, max_bytes: u64) -> Result<Bytes, EgressError> {
    if response.content_length().is_some_and(|len| len > max_bytes) {
        return Err(EgressError::ResponseTooLarge);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| classify(&error))? {
        if u64::try_from(body.len())
            .ok()
            .and_then(|len| len.checked_add(u64::try_from(chunk.len()).ok()?))
            .is_none_or(|total| total > max_bytes)
        {
            return Err(EgressError::ResponseTooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(body))
}

fn classify(error: &reqwest::Error) -> EgressError {
    if error.is_timeout() {
        return EgressError::UpstreamTimeout;
    }
    let mut source: Option<&(dyn std::error::Error + 'static)> = error.source();
    while let Some(cause) = source {
        if cause.is::<NoAllowedAddress>() {
            return EgressError::DestinationNotAllowed(Reason::Address);
        }
        if cause.is::<LookupTimeout>() {
            return EgressError::UpstreamTimeout;
        }
        source = cause.source();
    }
    EgressError::UpstreamFailed
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex, PoisonError};

    use super::*;
    use crate::address::AddressPolicy;
    use crate::test_server::{Body, Reply, TestLookup, TestServer, loopback_ip, roots};

    fn check_initial(policy: &AddressPolicy, url: &str) -> Result<(), EgressError> {
        check_url(policy, &parse_initial(url)?, false)
    }

    fn policy(allow_loopback: bool, deny: Vec<ipnet::IpNet>) -> Arc<AddressPolicy> {
        Arc::new(AddressPolicy::for_test(deny, &[], allow_loopback))
    }

    fn make_egress(lookup: Arc<TestLookup>, policy: Arc<AddressPolicy>) -> Egress {
        make_egress_with(lookup, policy, TIMEOUT, MAX_RESPONSE_BYTES)
    }

    fn make_egress_with(
        lookup: Arc<TestLookup>,
        policy: Arc<AddressPolicy>,
        timeout: Duration,
        max_response_bytes: u64,
    ) -> Egress {
        Egress::with_policy(
            roots(),
            policy,
            lookup,
            timeout,
            max_response_bytes,
            MAX_REDIRECTS,
        )
        .expect("test egress")
    }

    const HOSTS: &[&str] = &["api.example.org", "files.example.org"];

    #[tokio::test]
    async fn core_client_reaches_only_its_hosts_also_after_a_redirect() {
        let api = TestServer::start(loopback_ip(41), |request| match request.target.as_str() {
            "/inside" => Reply::redirect("https://files.example.org/module"),
            "/outside" => Reply::redirect("https://other.example.org/module"),
            "/suffix" => Reply::redirect("https://files.example.org.other.example/module"),
            _ => Reply::ok("api"),
        });
        let files = TestServer::start(loopback_ip(42), |_| Reply::ok("module"));
        let other = TestServer::start(loopback_ip(43), |_| Reply::ok("other"));
        let lookup = TestLookup::new()
            .answer("api.example.org", [api.addr().to_string()])
            .answer("files.example.org", [files.addr().to_string()])
            .answer("other.example.org", [other.addr().to_string()])
            .answer(
                "files.example.org.other.example",
                [other.addr().to_string()],
            );
        let egress =
            Egress::for_hosts_with(roots(), policy(true, Vec::new()), lookup.clone(), HOSTS)
                .expect("test egress");
        let get = |url: &str| egress.send(OutboundRequest::get(url.to_owned(), "*/*"));
        let refused = Err(EgressError::DestinationNotAllowed(Reason::Host));

        let answer = get("https://API.example.org/inside")
            .await
            .expect("own hosts");
        assert_eq!(answer.body, Bytes::from_static(b"module"));
        assert_eq!(answer.host, "files.example.org");

        for url in [
            "https://other.example.org/",
            "https://api.example.org/outside",
            "https://api.example.org/suffix",
            "https://127.0.1.43/",
        ] {
            assert_eq!(get(url).await, refused, "{url}");
        }
        assert_eq!(
            egress.check("https://other.example.org/"),
            refused.map(drop)
        );
        assert_eq!(egress.check("https://files.example.org/module"), Ok(()));
        assert_eq!(lookup.calls("other.example.org"), 0);
        assert_eq!(lookup.calls("files.example.org.other.example"), 0);
        assert_eq!(other.connections(), 0);
    }

    #[tokio::test]
    async fn core_client_still_refuses_private_addresses() {
        let lookup = TestLookup::new().answer("api.example.org", ["10.0.0.5:443"]);
        let egress = Egress::for_hosts_with(roots(), policy(false, Vec::new()), lookup, HOSTS)
            .expect("test egress");
        assert_eq!(
            egress
                .send(OutboundRequest::get("https://api.example.org/", "*/*"))
                .await,
            Err(EgressError::DestinationNotAllowed(Reason::Address))
        );
    }

    #[tokio::test]
    async fn core_client_allows_a_full_component() {
        const FULL: usize = 20 * 1024 * 1024;
        let server = TestServer::start(loopback_ip(44), |request| match request.target.as_str() {
            "/full" => Reply::ok(vec![0; FULL]),
            _ => Reply::status(200, Vec::new()).body(Body::Declared(FULL + 1)),
        });
        let lookup = TestLookup::new().answer("api.example.org", [server.addr().to_string()]);
        let egress = Egress::for_hosts_with(roots(), policy(true, Vec::new()), lookup, HOSTS)
            .expect("test egress");
        let get = |url: &'static str| egress.send(OutboundRequest::get(url, "*/*"));
        let answer = get("https://api.example.org/full").await.expect("20 MiB");
        assert_eq!(answer.body.len(), FULL);
        assert_eq!(
            get("https://api.example.org/over").await,
            Err(EgressError::ResponseTooLarge)
        );
        assert_eq!(egress.timeout, Duration::from_secs(60));
    }

    #[test]
    fn only_https_on_443_without_user_name() {
        let policy = policy(false, Vec::new());
        assert!(check_initial(&policy, "https://example.org/feed.ics").is_ok());
        for (url, reason) in [
            ("http://example.org/feed.ics", Reason::Scheme),
            ("https://example.org:8443/feed.ics", Reason::Port),
            ("https://user:pass@example.org/feed.ics", Reason::UserInfo),
            ("not a url", Reason::Invalid),
            ("file:///tmp/feed.ics", Reason::Invalid),
        ] {
            assert_eq!(
                check_initial(&policy, url),
                Err(EgressError::DestinationNotAllowed(reason)),
                "{url}"
            );
        }
    }

    #[test]
    fn encoded_loopback_is_refused() {
        let policy = policy(false, Vec::new());
        for url in [
            "https://2130706433/",
            "https://0x7f.1/",
            "https://0177.0.0.1/",
            "https://127.1/",
            "https://[::ffff:127.0.0.1]/",
            "https://[::1]/",
        ] {
            assert_eq!(
                check_initial(&policy, url),
                Err(EgressError::DestinationNotAllowed(Reason::Address)),
                "{url}"
            );
        }
    }

    #[test]
    fn accept_is_printable_ascii_and_bounded() {
        let boundary = "a".repeat(MAX_ACCEPT_BYTES);
        assert!(validate_accept("text/calendar").is_ok());
        assert!(validate_accept(&boundary).is_ok());
        let overlong = format!("{}a", "a".repeat(MAX_ACCEPT_BYTES));
        for accept in [
            overlong,
            "text/calendar\t".to_owned(),
            "text/calendar\r\nX-Injected: 1".to_owned(),
            "text/cal\u{1}endar".to_owned(),
            "text/cal\u{7f}endar".to_owned(),
            "text/cal\u{80}endar".to_owned(),
            "text/cal\u{9f}endar".to_owned(),
            "text/cálendar".to_owned(),
        ] {
            assert_eq!(
                validate_accept(&accept),
                Err(EgressError::DestinationNotAllowed(Reason::Header)),
                "{accept:?}"
            );
        }
    }

    #[tokio::test]
    async fn accept_control_and_overlong_are_refused_before_lookup() {
        let lookup = TestLookup::new().answer("lookup.example", ["127.0.1.21:443"]);
        let egress = make_egress(lookup.clone(), policy(true, Vec::new()));
        for accept in [
            "text/calendar\t".to_owned(),
            "text/calendar\r\nX-Injected: 1".to_owned(),
            "text/cal\u{80}endar".to_owned(),
            "text/cal\u{9f}endar".to_owned(),
            "text/cal\u{7f}endar".to_owned(),
            format!("text/{}", "a".repeat(MAX_ACCEPT_BYTES)),
        ] {
            let error = egress
                .send(OutboundRequest::get("https://lookup.example/feed", accept))
                .await
                .expect_err("invalid accept");
            assert_eq!(error, EgressError::DestinationNotAllowed(Reason::Header));
        }
        assert_eq!(lookup.calls("lookup.example"), 0);
    }

    #[tokio::test]
    async fn name_in_the_home_network_is_refused_before_connect() {
        let interface: std::net::IpAddr = "2a02:810d:1:2:aaaa:bbbb:cccc:dddd".parse().unwrap();
        let neighbour: std::net::IpAddr = "2a02:810d:1:2::5".parse().unwrap();
        let policy = Arc::new(AddressPolicy::for_test(
            vec!["8.8.8.0/24".parse().expect("deny network")],
            &[interface],
            false,
        ));
        assert!(!policy.allows(neighbour).unwrap());
        let lookup = TestLookup::new()
            .answer("private.example", ["10.0.0.5:443"])
            .answer("v6.example", [format!("[{neighbour}]:443")])
            .answer("denied.example", ["8.8.8.8:443"]);
        let egress = make_egress(lookup.clone(), policy);
        for (url, host) in [
            ("https://private.example/feed", "private.example"),
            ("https://v6.example/feed", "v6.example"),
            ("https://denied.example/feed", "denied.example"),
        ] {
            let error = egress
                .send(OutboundRequest::get(url, "text/calendar"))
                .await
                .expect_err("private destination");
            assert_eq!(
                error,
                EgressError::DestinationNotAllowed(Reason::Address),
                "{url}"
            );
            assert_eq!(lookup.calls(host), 1, "{host}");
        }
    }

    #[tokio::test]
    async fn only_a_checked_address_is_dialled() {
        let first = TestServer::start(loopback_ip(1), |_| Reply::ok("first"));
        let lookup = TestLookup::new()
            .answer("rebind.example", [first.addr().to_string()])
            .answer("rebind.example", ["10.0.0.5:443"]);
        let egress = make_egress(lookup.clone(), policy(true, Vec::new()));
        let answer = egress
            .send(OutboundRequest::get(
                "https://rebind.example/feed",
                "text/calendar",
            ))
            .await
            .expect("first checked answer");
        assert_eq!(answer.body, Bytes::from_static(b"first"));
        assert_eq!(answer.host, "rebind.example");
        assert_eq!(first.requests().len(), 1);
        assert_eq!(lookup.calls("rebind.example"), 1);
    }

    #[tokio::test]
    async fn single_get_returns_status_body_and_host() {
        let server = TestServer::start(loopback_ip(20), |_| Reply::status(404, "missing"));
        let lookup = TestLookup::new().answer("first.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let answer = egress
            .send(OutboundRequest::get(
                "https://FIRST.example/feed",
                "text/calendar",
            ))
            .await
            .expect("complete error answer");
        assert_eq!(answer.status, 404);
        assert_eq!(answer.body, Bytes::from_static(b"missing"));
        assert_eq!(answer.host, "first.example");
        let requests = server.requests();
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].target, "/feed");
        assert_eq!(requests[0].headers["accept"], "text/calendar");
        assert_eq!(requests[0].headers["accept-encoding"], "identity");
        assert!(requests[0].headers["user-agent"].starts_with("Stube/"));
    }

    #[tokio::test]
    async fn mixed_answers_never_fall_back_to_unchecked() {
        let server = TestServer::start(loopback_ip(21), |_| Reply::ok("public"));
        let lookup = TestLookup::new().answer(
            "public.example",
            ["10.0.0.5:443".to_owned(), server.addr().to_string()],
        );
        let egress = make_egress(lookup.clone(), policy(true, Vec::new()));
        let answer = egress
            .send(OutboundRequest::get(
                "https://public.example/feed",
                "text/calendar",
            ))
            .await
            .expect("checked public answer");
        assert_eq!(answer.body, Bytes::from_static(b"public"));
        assert_eq!(lookup.calls("public.example"), 1);
        assert_eq!(server.requests().len(), 1);

        let denied = TestServer::start(loopback_ip(24), |_| Reply::ok("unchecked"));
        let lookup = TestLookup::new().answer(
            "blocked.example",
            ["127.0.0.1:443".to_owned(), denied.addr().to_string()],
        );
        let egress = make_egress(
            lookup.clone(),
            policy(
                true,
                vec!["127.0.1.24/32".parse().expect("denied test address")],
            ),
        );
        let error = egress
            .send(OutboundRequest::get(
                "https://blocked.example/feed",
                "text/calendar",
            ))
            .await
            .expect_err("closed checked address");
        assert_eq!(error, EgressError::UpstreamFailed);
        assert_eq!(lookup.calls("blocked.example"), 1);
        assert_eq!(denied.connections(), 0);
    }

    #[tokio::test]
    async fn proxy_variables_are_ignored() {
        const CHILD: &str = "STUBE_EGRESS_PROXY_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let output = std::process::Command::new(std::env::current_exe().expect("test exe"))
                .args([
                    "egress::tests::proxy_variables_are_ignored",
                    "--exact",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("HTTPS_PROXY", "http://127.0.0.1:9")
                .env("HTTP_PROXY", "http://127.0.0.1:9")
                .env("ALL_PROXY", "http://127.0.0.1:9")
                .output()
                .expect("child test");
            assert!(
                output.status.success(),
                "child failed: {}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            return;
        }
        let server = TestServer::start(loopback_ip(17), |_| Reply::ok("direct"));
        let lookup = TestLookup::new().answer("direct.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let answer = egress
            .send(OutboundRequest::get(
                "https://direct.example/",
                "text/calendar",
            ))
            .await
            .expect("direct request");
        assert_eq!(answer.body, Bytes::from_static(b"direct"));
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn announced_and_unannounced_size_end_at_the_limit() {
        let server = TestServer::start(loopback_ip(12), |request| match request.target.as_str() {
            "/declared-exact" => Reply::ok(vec![b'a'; 32]),
            "/declared-over" => Reply::status(200, Vec::new()).body(Body::Declared(33)),
            "/chunked-exact" => Reply::status(200, Vec::new())
                .body(Body::Chunked(vec![vec![b'b'; 16], vec![b'c'; 16]])),
            "/chunked-over" => Reply::status(200, Vec::new())
                .body(Body::Chunked(vec![vec![b'd'; 16], vec![b'e'; 17]])),
            _ => Reply::status(404, "no route"),
        });
        let lookup = TestLookup::new().answer("first.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let request = |path: &str| {
            let mut request =
                OutboundRequest::get(format!("https://first.example{path}"), "text/calendar");
            request.max_response_bytes = Some(32);
            request
        };
        for path in ["/declared-exact", "/chunked-exact"] {
            let answer = egress.send(request(path)).await.expect("at the limit");
            assert_eq!(answer.body.len(), 32, "{path}");
        }
        for path in ["/declared-over", "/chunked-over"] {
            let error = egress
                .send(request(path))
                .await
                .expect_err("over the limit");
            assert_eq!(error, EgressError::ResponseTooLarge, "{path}");
        }
        assert_eq!(server.requests().len(), 4);
    }

    #[tokio::test]
    async fn slow_answer_ends_in_time() {
        let server = TestServer::start(loopback_ip(13), |_| {
            Reply::ok("late").delay(Duration::from_millis(400))
        });
        let lookup = TestLookup::new().answer("slow.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let mut request = OutboundRequest::get("https://slow.example/", "text/calendar");
        request.timeout = Some(Duration::from_millis(100));
        let error = egress.send(request).await.expect_err("timed out");
        assert_eq!(error, EgressError::UpstreamTimeout);
    }

    #[tokio::test]
    async fn a_request_only_lowers_limits() {
        let server = TestServer::start(loopback_ip(15), |_| {
            Reply::ok("late").delay(Duration::from_millis(400))
        });
        let lookup = TestLookup::new().answer("slow.example", [server.addr().to_string()]);
        let short = make_egress_with(
            lookup.clone(),
            policy(true, Vec::new()),
            Duration::from_millis(100),
            MAX_RESPONSE_BYTES,
        );
        let mut request = OutboundRequest::get("https://slow.example/", "text/calendar");
        request.timeout = Some(Duration::from_secs(120));
        let error = short.send(request).await.expect_err("instance timeout");
        assert_eq!(error, EgressError::UpstreamTimeout);

        let long = make_egress(lookup, policy(true, Vec::new()));
        let mut request = OutboundRequest::get("https://slow.example/", "text/calendar");
        request.timeout = Some(Duration::from_millis(100));
        let error = long.send(request).await.expect_err("lowered timeout");
        assert_eq!(error, EgressError::UpstreamTimeout);
    }

    #[tokio::test]
    async fn a_request_only_lowers_size_limit() {
        let server = TestServer::start(loopback_ip(16), |_| Reply::ok(vec![b'x'; 17]));
        let lookup = TestLookup::new().answer("big.example", [server.addr().to_string()]);
        let small = make_egress_with(lookup.clone(), policy(true, Vec::new()), TIMEOUT, 16);
        let mut request = OutboundRequest::get("https://big.example/", "text/calendar");
        request.max_response_bytes = Some(10 * 1024 * 1024);
        let error = small.send(request).await.expect_err("instance size");
        assert_eq!(error, EgressError::ResponseTooLarge);

        let large = make_egress_with(lookup, policy(true, Vec::new()), TIMEOUT, 1024);
        let mut request = OutboundRequest::get("https://big.example/", "text/calendar");
        request.max_response_bytes = Some(8);
        let error = large.send(request).await.expect_err("lowered size");
        assert_eq!(error, EgressError::ResponseTooLarge);
    }

    #[tokio::test]
    async fn each_redirect_is_checked() {
        let first = TestServer::start(loopback_ip(3), |request| match request.target.as_str() {
            "/ok" => Reply::redirect("https://second.example/ok"),
            "/private" => Reply::redirect("https://10.0.0.5/admin"),
            "/http" => Reply::redirect("http://second.example/ok"),
            "/inward" => Reply::redirect("https://inward.example/feed"),
            "/malformed" => Reply::redirect("https://[::1"),
            "/missing" => Reply {
                status: 302,
                headers: Vec::new(),
                body: Body::Fixed(Vec::new()),
                delay: Duration::ZERO,
            },
            _ => Reply::status(404, "no route"),
        });
        let second = TestServer::start(loopback_ip(4), |_| Reply::ok("second"));
        let lookup = TestLookup::new()
            .answer("first.example", [first.addr().to_string()])
            .answer("second.example", [second.addr().to_string()])
            .answer("inward.example", ["10.0.0.5:443"]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let ok = egress
            .fetch(OutboundRequest::get(
                "https://first.example/ok",
                "text/calendar",
            ))
            .await
            .expect("public redirect");
        assert_eq!(ok.body, Bytes::from_static(b"second"));
        assert_eq!(second.requests().len(), 1);
        for (path, reason) in [
            ("/private", Reason::Address),
            ("/http", Reason::Scheme),
            ("/inward", Reason::Address),
            ("/malformed", Reason::Redirect),
            ("/missing", Reason::Redirect),
        ] {
            let url = format!("https://first.example{path}");
            let error = egress
                .fetch(OutboundRequest::get(url, "text/calendar"))
                .await
                .expect_err("redirect refused");
            assert_eq!(error, EgressError::DestinationNotAllowed(reason), "{path}");
        }
        assert_eq!(first.requests().len(), 6);
    }

    #[tokio::test]
    async fn fourth_redirect_is_refused() {
        let server = TestServer::start(loopback_ip(5), |request| {
            let number: u32 = request
                .target
                .trim_start_matches('/')
                .parse()
                .expect("step");
            if number == 4 {
                Reply::ok("end")
            } else {
                Reply::redirect(&format!("/{}", number + 1))
            }
        });
        let lookup = TestLookup::new().answer("first.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let error = egress
            .fetch(OutboundRequest::get(
                "https://first.example/0",
                "text/calendar",
            ))
            .await
            .expect_err("fourth redirect");
        assert_eq!(error, EgressError::TooManyRedirects);
        let three = egress
            .fetch(OutboundRequest::get(
                "https://first.example/1",
                "text/calendar",
            ))
            .await
            .expect("three redirects");
        assert_eq!(three.body, Bytes::from_static(b"end"));
        assert_eq!(server.requests().len(), 8);
    }

    #[tokio::test]
    async fn redirect_to_a_private_address_reaches_nobody() {
        let target = TestServer::start(loopback_ip(6), |_| Reply::ok("private target"));
        let first = TestServer::start(loopback_ip(7), |_| {
            Reply::redirect("https://denied.example/secret")
        });
        let lookup = TestLookup::new()
            .answer("first.example", [first.addr().to_string()])
            .answer("denied.example", [target.addr().to_string()]);
        let egress = make_egress(
            lookup.clone(),
            policy(true, vec!["127.0.1.6/32".parse().expect("private target")]),
        );
        let error = egress
            .fetch(OutboundRequest::get(
                "https://first.example/",
                "text/calendar",
            ))
            .await
            .expect_err("private redirect");
        assert_eq!(error, EgressError::DestinationNotAllowed(Reason::Address));
        assert_eq!(first.requests().len(), 1);
        assert_eq!(lookup.calls("denied.example"), 1);
        assert_eq!(target.connections(), 0);
    }

    #[tokio::test]
    async fn mixed_answers_are_rechecked_on_every_hop() {
        let first = TestServer::start(loopback_ip(21), |_| {
            Reply::redirect("https://second.example/landing")
        });
        let second = TestServer::start(loopback_ip(22), |_| Reply::ok("public"));
        let lookup = TestLookup::new()
            .answer(
                "first.example",
                ["10.0.0.5:443".to_owned(), first.addr().to_string()],
            )
            .answer(
                "second.example",
                [second.addr().to_string(), "10.0.0.6:443".to_owned()],
            );
        let egress = make_egress(lookup.clone(), policy(true, Vec::new()));
        let answer = egress
            .fetch(OutboundRequest::get(
                "https://first.example/start",
                "text/calendar",
            ))
            .await
            .expect("mixed answers");
        assert_eq!(answer.body, Bytes::from_static(b"public"));
        assert_eq!(lookup.calls("first.example"), 1);
        assert_eq!(lookup.calls("second.example"), 1);
        assert_eq!(first.requests().len(), 1);
        assert_eq!(second.requests().len(), 1);
    }

    #[tokio::test]
    async fn redirect_carries_nothing_of_the_first_address() {
        let first = TestServer::start(loopback_ip(8), |request| match request.target.as_str() {
            "/secret/path?token=first-secret" => {
                Reply::redirect("https://second.example/landing?x=1#frag")
            }
            "/relative" => Reply::redirect("/moved?token=two#frag"),
            "/fragment" => Reply::redirect("https://second.example/frag?z=9#secret-frag"),
            "/moved?token=two" => Reply::ok("done"),
            _ => Reply::redirect("https://second.example/landing?x=2"),
        });
        let second = TestServer::start(loopback_ip(9), |_| Reply::ok("done"));
        let lookup = TestLookup::new()
            .answer("first.example", [first.addr().to_string()])
            .answer("second.example", [second.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));

        let absolute = egress
            .fetch(OutboundRequest::get(
                "https://first.example/secret/path?token=first-secret",
                "text/calendar",
            ))
            .await
            .expect("absolute redirect");
        assert_eq!(absolute.body, Bytes::from_static(b"done"));
        let relative = egress
            .fetch(OutboundRequest::get(
                "https://first.example/relative",
                "text/calendar",
            ))
            .await
            .expect("relative redirect");
        assert_eq!(relative.body, Bytes::from_static(b"done"));
        let fragment = egress
            .fetch(OutboundRequest::get(
                "https://first.example/fragment",
                "text/calendar",
            ))
            .await
            .expect("fragment redirect");
        assert_eq!(fragment.body, Bytes::from_static(b"done"));

        let second_requests = second.requests();
        let targets: Vec<&str> = second_requests.iter().map(|r| r.target.as_str()).collect();
        assert_eq!(targets, ["/landing?x=1", "/frag?z=9"]);
        let first_requests = first.requests();
        assert_eq!(first_requests[2].target, "/moved?token=two");
        for request in second_requests
            .iter()
            .chain(std::iter::once(&first_requests[2]))
        {
            let mut keys: Vec<&str> = request.headers.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(keys, ["accept", "accept-encoding", "host", "user-agent"]);
            assert_eq!(request.headers["accept"], "text/calendar");
            assert_eq!(request.headers["accept-encoding"], "identity");
            assert!(request.headers["user-agent"].starts_with("Stube/"));
            assert_eq!(request.method, "GET");
            let rendered = format!("{request:?}");
            assert!(!rendered.contains("first-secret"), "{rendered}");
            assert!(!rendered.contains("secret/path"), "{rendered}");
            assert!(!request.target.contains('#'), "{rendered}");
        }
        assert_eq!(first_requests[0].target, "/secret/path?token=first-secret");
    }

    #[tokio::test]
    async fn answer_names_the_last_server() {
        let first = TestServer::start(loopback_ip(10), |request| match request.target.as_str() {
            "/direct" => Reply::ok("direct"),
            "/ok" => Reply::redirect("https://SECOND.example/answer"),
            "/404" => Reply::redirect("https://second.example/not-found"),
            "/500" => Reply::redirect("https://second.example/error"),
            "/truncated" => Reply::redirect("https://second.example/truncated"),
            "/slow" => Reply::redirect("https://second.example/slow"),
            "/large" => Reply::redirect("https://second.example/large"),
            _ => Reply::status(404, "no route"),
        });
        let second = TestServer::start(loopback_ip(11), |request| match request.target.as_str() {
            "/answer" => Reply::ok("ok")
                .header("X-Forwarded-Host", "evil.example")
                .header("Content-Location", "https://evil.example/answer")
                .header("Location", "https://evil.example/answer"),
            "/not-found" => Reply::status(404, "missing"),
            "/error" => Reply::status(500, "broken"),
            "/truncated" => Reply::status(200, "x").body(Body::Truncated {
                declared: 100,
                bytes: vec![b'x'; 10],
            }),
            "/slow" => Reply::ok("slow").delay(Duration::from_secs(3)),
            "/large" => Reply::ok(vec![b'x'; 100]),
            _ => Reply::status(404, "no route"),
        });
        let lookup = TestLookup::new()
            .answer("first.example", [first.addr().to_string()])
            .answer("second.example", [second.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let direct = egress
            .send(OutboundRequest::get(
                "https://first.example/direct",
                "text/calendar",
            ))
            .await
            .expect("direct");
        assert_eq!(direct.host, "first.example");

        let ok = egress
            .send(OutboundRequest::get(
                "https://first.example/ok",
                "text/calendar",
            ))
            .await
            .expect("redirected");
        assert_eq!(
            (ok.status, ok.body.as_ref(), ok.host.as_str()),
            (200, b"ok".as_slice(), "second.example")
        );
        assert_eq!(
            host_of(&Url::parse("https://BÜCHER.example/Path").unwrap()),
            "xn--bcher-kva.example"
        );
        for (path, status, body) in [("/404", 404, "missing"), ("/500", 500, "broken")] {
            let answer = egress
                .send(OutboundRequest::get(
                    format!("https://first.example{path}"),
                    "text/calendar",
                ))
                .await
                .expect("complete error answer");
            assert_eq!(
                (answer.status, answer.body.as_ref(), answer.host.as_str()),
                (status, body.as_bytes(), "second.example")
            );
        }
        let truncated = egress
            .send(OutboundRequest::get(
                "https://first.example/truncated",
                "text/calendar",
            ))
            .await;
        assert!(truncated.is_err(), "{truncated:?}");
        let mut large_request =
            OutboundRequest::get("https://first.example/large", "text/calendar");
        large_request.max_response_bytes = Some(16);
        let large = egress.send(large_request).await;
        assert_eq!(large, Err(EgressError::ResponseTooLarge));
        // The slow reply is left out of the exact request count: it times out while the
        // local server sleeps, so whether its request was recorded is timing-dependent.
        assert_eq!(first.requests().len(), 6);
        assert_eq!(second.requests().len(), 5);
        let mut slow_request = OutboundRequest::get("https://first.example/slow", "text/calendar");
        slow_request.timeout = Some(Duration::from_secs(1));
        let slow = egress.send(slow_request).await;
        assert_eq!(slow, Err(EgressError::UpstreamTimeout));
    }

    #[tokio::test]
    async fn slow_answer_ends_in_time_over_all_redirects() {
        let first = TestServer::start(loopback_ip(13), |_| {
            Reply::redirect("https://second.example/end").delay(Duration::from_millis(500))
        });
        let second = TestServer::start(loopback_ip(14), |_| {
            Reply::ok("late").delay(Duration::from_millis(500))
        });
        let lookup = TestLookup::new()
            .answer("first.example", [first.addr().to_string()])
            .answer("second.example", [second.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let mut request = OutboundRequest::get("https://first.example/start", "text/calendar");
        request.timeout = Some(Duration::from_millis(750));
        let error = egress.send(request).await.expect_err("timed out");
        assert_eq!(error, EgressError::UpstreamTimeout);
    }

    #[tokio::test]
    async fn no_record_has_path_or_query() {
        use tracing_subscriber::fmt::format::FmtSpan;

        #[derive(Clone, Default)]
        struct Captured(Arc<Mutex<Vec<u8>>>);

        impl std::io::Write for Captured {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }

        impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Captured {
            type Writer = Self;
            fn make_writer(&'a self) -> Self::Writer {
                self.clone()
            }
        }

        let first = TestServer::start(loopback_ip(19), |request| match request.target.as_str() {
            "/private/good?token=secret-good-9f3a" => Reply::ok("secret-body"),
            "/redirect?token=secret-redirect-8e2b" => {
                Reply::redirect("https://second.example/private/after?token=secret-after-7d1c")
            }
            _ => Reply::status(404, "no route"),
        });
        let second = TestServer::start(loopback_ip(20), |_| Reply::ok("redirect-body"));
        let lookup = TestLookup::new()
            .answer("good.example", [first.addr().to_string()])
            .answer("second.example", [second.addr().to_string()])
            .answer("wrong.example", [first.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let log = Captured::default();
        // With a single subscriber, `tracing` asks only the thread that reaches a line first,
        // so a test without one could switch the line off for the whole process.
        let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::new());
        let subscriber = tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("stube_egress=trace"))
            .with_ansi(false)
            .with_writer(log.clone())
            .with_span_events(FmtSpan::NEW | FmtSpan::CLOSE)
            .finish();
        let guard = tracing::subscriber::set_default(subscriber);

        let good = egress
            .send(OutboundRequest::get(
                "https://good.example/private/good?token=secret-good-9f3a",
                "text/calendar",
            ))
            .await
            .expect("good");
        assert_eq!(good.host, "good.example");
        let redirected = egress
            .send(OutboundRequest::get(
                "https://good.example/redirect?token=secret-redirect-8e2b",
                "text/calendar",
            ))
            .await
            .expect("redirected");
        assert_eq!(redirected.host, "second.example");
        let failed = egress
            .send(OutboundRequest::get(
                "https://wrong.example/private/fail?token=secret-fail-6c0d",
                "text/calendar",
            ))
            .await;
        assert!(failed.is_err());
        drop(guard);

        let text = String::from_utf8(log.0.lock().unwrap_or_else(PoisonError::into_inner).clone())
            .expect("utf8 log");
        assert!(
            text.contains("http_outbound"),
            "no records captured: {text}"
        );
        for value in [
            "secret-good",
            "secret-redirect",
            "secret-after",
            "secret-fail",
            "secret-body",
            "redirect-body",
            "/private",
            "good.example",
            "second.example",
            "wrong.example",
            "token=",
        ] {
            assert!(!text.to_lowercase().contains(value), "{value}: {text}");
        }
        assert_eq!(first.requests().len(), 2);
        assert_eq!(second.requests().len(), 1);
    }

    #[tokio::test]
    async fn wrong_certificate_fails() {
        let server = TestServer::start(loopback_ip(18), |_| Reply::ok("wrong name"));
        let lookup = TestLookup::new().answer("wrong.example", [server.addr().to_string()]);
        let egress = make_egress(lookup, policy(true, Vec::new()));
        let error = egress
            .send(OutboundRequest::get(
                "https://wrong.example/",
                "text/calendar",
            ))
            .await
            .expect_err("wrong certificate");
        assert_eq!(error, EgressError::UpstreamFailed);
        assert_eq!(server.connections(), 1);
        assert!(server.requests().is_empty());
    }
}
