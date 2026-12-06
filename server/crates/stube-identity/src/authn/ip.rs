//! The client IP of a request to identity's pages and protocol endpoints
//! (design.md §7), with the same rule as the gateway's per-IP limiter: the
//! TCP peer, unless the peer is a trusted proxy; then the right-most hop of
//! the one forwarding header the proxies write (`X-Forwarded-For` by
//! default, RFC 7239 `Forwarded: for=` when configured) that is not itself
//! trusted. Only that header is read: a proxy that writes one passes a
//! client's copy of the other through unchanged. Hops further left are
//! written by the client and never used. When every hop is trusted the
//! left-most one is the client; an unparseable or obfuscated hop met on the
//! way falls back to the TCP peer.

use std::net::{IpAddr, Ipv4Addr};

use http::HeaderMap;
use http::header::FORWARDED;
use ipnet::{IpNet, Ipv4Net};
use serde::Deserialize;

/// The forwarding header the trusted proxies write.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ForwardedHeader {
    /// `X-Forwarded-For`, as most proxies and the gateway use.
    #[default]
    XForwardedFor,
    /// RFC 7239 `Forwarded` with `for=` parameters.
    Forwarded,
}

/// Where a request's client address comes from: the proxies trusted to
/// name it (`server.trusted_proxies`) and the one header they write
/// (`identity.forwarded_header`).
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct ClientIpConfig {
    /// `server.trusted_proxies`.
    pub trusted_proxies: Vec<IpNet>,
    /// `identity.forwarded_header`.
    pub forwarded_header: ForwardedHeader,
}

impl ClientIpConfig {
    /// Proxies trusted to name the client, and the header they write.
    #[must_use]
    pub fn new(trusted_proxies: Vec<IpNet>, forwarded_header: ForwardedHeader) -> Self {
        Self {
            trusted_proxies,
            forwarded_header,
        }
    }

    /// The client IP of a request (design.md §7). `None` (logged) when the
    /// listener did not record the TCP peer: without it every client would
    /// share one throttle bucket, so the request must be refused.
    #[must_use]
    pub fn resolve(&self, extensions: &http::Extensions, headers: &HeaderMap) -> Option<IpAddr> {
        let Some(peer) = extensions.get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        else {
            tracing::error!(
                "the listener records no client address (ConnectInfo); refusing a throttled request"
            );
            return None;
        };
        Some(client_ip(
            peer.0.ip(),
            headers,
            &self.trusted_proxies,
            self.forwarded_header,
        ))
    }
}

/// The client IP of a request from `peer` carrying `headers`, reading only
/// `header` from trusted proxies.
#[must_use]
pub fn client_ip(
    peer: IpAddr,
    headers: &HeaderMap,
    trusted_proxies: &[IpNet],
    header: ForwardedHeader,
) -> IpAddr {
    let peer = canonical(peer);
    let trusted_proxies: Vec<IpNet> = trusted_proxies.iter().map(|n| canonical_net(*n)).collect();
    let trusted = |ip: IpAddr| trusted_proxies.iter().any(|net| net.contains(&ip));
    if !trusted(peer) {
        return peer;
    }
    let hops = forwarded_hops(headers, header);
    let mut leftmost = None;
    for hop in hops.iter().rev() {
        let Some(ip) = *hop else {
            return peer;
        };
        if !trusted(ip) {
            return ip;
        }
        leftmost = Some(ip);
    }
    leftmost.unwrap_or(peer)
}

/// IPv4-mapped IPv6 addresses as IPv4, so trust lists and keys match.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        IpAddr::V4(_) => ip,
    }
}

/// An IPv4-mapped network (`::ffff:a.b.c.d/96+n`) as IPv4 (`a.b.c.d/n`), so
/// it matches canonical addresses.
fn canonical_net(net: IpNet) -> IpNet {
    if let IpNet::V6(v6) = net
        && let Some(v4) = v6.network().to_ipv4_mapped()
        && v6.prefix_len() >= 96
        && let Ok(net) = Ipv4Net::new(v4, v6.prefix_len() - 96)
    {
        return IpNet::V4(net);
    }
    net
}

/// The hops of `header`, left to right over all its lines; `None` for a hop
/// that does not name an IP address (also one that is not valid UTF-8, which
/// leaves the other hops readable).
fn forwarded_hops(headers: &HeaderMap, header: ForwardedHeader) -> Vec<Option<IpAddr>> {
    let (name, parse): (&str, fn(&str) -> Option<IpAddr>) = match header {
        ForwardedHeader::XForwardedFor => ("x-forwarded-for", xff_hop),
        ForwardedHeader::Forwarded => (FORWARDED.as_str(), forwarded_for),
    };
    headers
        .get_all(name)
        .iter()
        .flat_map(|value| value.as_bytes().split(|b| *b == b','))
        .map(|hop| std::str::from_utf8(hop).ok().and_then(parse))
        .collect()
}

/// One `X-Forwarded-For` hop: an address, `v4:port`, `[v6]` or `[v6]:port`.
fn xff_hop(hop: &str) -> Option<IpAddr> {
    node(hop.trim())
}

/// The IP of the `for=` parameter of one `Forwarded` element (RFC 7239
/// §4): `for=192.0.2.60`, `for="192.0.2.60:4711"` or
/// `for="[2001:db8::17]:4711"`. `None` for `unknown`, an obfuscated
/// identifier (`_hidden`) or anything else that is no address.
fn forwarded_for(element: &str) -> Option<IpAddr> {
    let value = element.split(';').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("for")
            .then_some(value.trim())
    })?;
    let value = value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value);
    // `Forwarded` requires brackets around IPv6 addresses.
    if value.parse::<std::net::Ipv6Addr>().is_ok() {
        return None;
    }
    node(value)
}

/// A node: a bare address, `v4:port`, `[v6]` or `[v6]:port`.
fn node(value: &str) -> Option<IpAddr> {
    if let Ok(ip) = value.parse::<IpAddr>() {
        return Some(canonical(ip));
    }
    let host = if let Some(rest) = value.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        if !(after.is_empty() || valid_port(after.strip_prefix(':')?)) {
            return None;
        }
        host.parse::<std::net::Ipv6Addr>().ok().map(IpAddr::V6)?
    } else {
        let (host, port) = value.split_once(':')?;
        if !valid_port(port) {
            return None;
        }
        IpAddr::V4(host.parse::<Ipv4Addr>().ok()?)
    };
    Some(canonical(host))
}

fn valid_port(port: &str) -> bool {
    port.parse::<u16>().is_ok()
}

#[cfg(test)]
mod tests {
    use http::HeaderValue;

    use super::*;

    const XFF: ForwardedHeader = ForwardedHeader::XForwardedFor;
    const FWD: ForwardedHeader = ForwardedHeader::Forwarded;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    fn proxies() -> Vec<IpNet> {
        vec!["10.0.0.0/8".parse().unwrap(), "fd00::/8".parse().unwrap()]
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(
                http::HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn forwarded_header_ignored_from_untrusted_peer() {
        let peer = ip("198.51.100.1");
        for (h, header) in [
            (headers(&[("x-forwarded-for", "10.0.0.1")]), XFF),
            (headers(&[("forwarded", "for=10.0.0.1")]), FWD),
        ] {
            assert_eq!(client_ip(peer, &h, &proxies(), header), peer);
        }
        // Without any trusted proxy configured, too.
        let h = headers(&[("x-forwarded-for", "203.0.113.7")]);
        assert_eq!(client_ip(ip("10.0.0.1"), &h, &[], XFF), ip("10.0.0.1"));
    }

    #[test]
    fn rightmost_untrusted_xff_hop_wins() {
        let peer = ip("10.0.0.1");
        let cases = [
            ("203.0.113.7, 198.51.100.20", "198.51.100.20"),
            ("203.0.113.7, 198.51.100.20, 10.0.0.2", "198.51.100.20"),
            ("garbage, 198.51.100.20", "198.51.100.20"),
            ("198.51.100.20", "198.51.100.20"),
            // Every hop trusted: the left-most is the client.
            ("10.1.1.1, 10.0.0.2", "10.1.1.1"),
            ("::ffff:198.51.100.20", "198.51.100.20"),
            ("2001:db8::1, fd00::2", "2001:db8::1"),
        ];
        for (xff, expected) in cases {
            let h = headers(&[("x-forwarded-for", xff)]);
            assert_eq!(client_ip(peer, &h, &proxies(), XFF), ip(expected), "{xff}");
        }
        // Several header lines read as one list, in order.
        let h = headers(&[
            ("x-forwarded-for", "203.0.113.7"),
            ("x-forwarded-for", "198.51.100.20"),
        ]);
        assert_eq!(client_ip(peer, &h, &proxies(), XFF), ip("198.51.100.20"));
        // A trusted peer without forwarding headers is the client.
        assert_eq!(client_ip(peer, &HeaderMap::new(), &proxies(), XFF), peer);
    }

    #[test]
    fn forwarded_header_skips_trusted_hops() {
        let peer = ip("10.0.0.1");
        let cases = [
            (
                "for=203.0.113.7, for=198.51.100.20, for=10.0.0.2",
                "198.51.100.20",
            ),
            (
                "for=203.0.113.7;proto=https, FOR=\"198.51.100.20:4711\"",
                "198.51.100.20",
            ),
            (
                "for=\"[2001:db8:cafe::17]:4711\";by=10.0.0.1",
                "2001:db8:cafe::17",
            ),
            ("for=\"[2001:db8:cafe::17]\"", "2001:db8:cafe::17"),
            ("proto=https;for=10.0.0.3", "10.0.0.3"),
        ];
        for (forwarded, expected) in cases {
            let h = headers(&[("forwarded", forwarded)]);
            assert_eq!(
                client_ip(peer, &h, &proxies(), FWD),
                ip(expected),
                "{forwarded}"
            );
        }
    }

    #[test]
    fn only_the_configured_header_is_read() {
        let peer = ip("10.0.0.1");
        // A client's own copy of the header the proxy does not write passes
        // through unchanged; it must not choose the bucket.
        let h = headers(&[
            ("forwarded", "for=203.0.113.66"),
            ("x-forwarded-for", "198.51.100.20"),
        ]);
        assert_eq!(client_ip(peer, &h, &proxies(), XFF), ip("198.51.100.20"));
        let h = headers(&[
            ("x-forwarded-for", "203.0.113.66"),
            ("forwarded", "for=198.51.100.20"),
        ]);
        assert_eq!(client_ip(peer, &h, &proxies(), FWD), ip("198.51.100.20"));
        // The configured header absent: the trusted peer is the client.
        let h = headers(&[("forwarded", "for=203.0.113.66")]);
        assert_eq!(client_ip(peer, &h, &proxies(), XFF), peer);
    }

    #[test]
    fn xff_hops_with_ports_and_brackets_parse() {
        let peer = ip("10.0.0.1");
        for (xff, expected) in [
            ("198.51.100.20:51234", "198.51.100.20"),
            ("[2001:db8::1]", "2001:db8::1"),
            ("[2001:db8::1]:443", "2001:db8::1"),
        ] {
            let h = headers(&[("x-forwarded-for", xff)]);
            assert_eq!(client_ip(peer, &h, &proxies(), XFF), ip(expected), "{xff}");
        }
        for bad in ["198.51.100.20:99999", "[2001:db8::1]x", "198.51.100.20:"] {
            let h = headers(&[("x-forwarded-for", bad)]);
            assert_eq!(client_ip(peer, &h, &proxies(), XFF), peer, "{bad}");
        }
    }

    #[test]
    fn non_utf8_forged_hop_keeps_later_hops() {
        let peer = ip("10.0.0.1");
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_bytes(b"\xff\xfe, 198.51.100.20").unwrap(),
        );
        assert_eq!(client_ip(peer, &h, &proxies(), XFF), ip("198.51.100.20"));
    }

    #[test]
    fn obfuscated_hop_falls_back_to_peer() {
        let peer = ip("10.0.0.1");
        for forwarded in [
            "for=unknown",
            "for=_hidden, for=10.0.0.2",
            "for=198.51.100.20, for=\"_gazonk\"",
            "for=2001:db8::1",
            "proto=https",
            "for=\"[2001:db8::1]x\"",
        ] {
            let h = headers(&[("forwarded", forwarded)]);
            assert_eq!(client_ip(peer, &h, &proxies(), FWD), peer, "{forwarded}");
        }
        let h = headers(&[("x-forwarded-for", "198.51.100.20, unknown")]);
        assert_eq!(client_ip(peer, &h, &proxies(), XFF), peer);
        // An obfuscated hop left of the client's hop is never reached.
        let h = headers(&[("forwarded", "for=_forged, for=198.51.100.20")]);
        assert_eq!(client_ip(peer, &h, &proxies(), FWD), ip("198.51.100.20"));
    }

    #[test]
    fn mapped_peer_is_matched_as_ipv4() {
        let h = headers(&[("x-forwarded-for", "198.51.100.20")]);
        assert_eq!(
            client_ip(ip("::ffff:10.0.0.1"), &h, &proxies(), XFF),
            ip("198.51.100.20")
        );
        assert_eq!(
            client_ip(ip("::ffff:192.0.2.1"), &h, &proxies(), XFF),
            ip("192.0.2.1")
        );
        // A trusted network written IPv4-mapped matches too.
        let mapped: Vec<IpNet> = vec!["::ffff:172.18.0.0/112".parse().unwrap()];
        assert_eq!(
            client_ip(ip("::ffff:172.18.0.2"), &h, &mapped, XFF),
            ip("198.51.100.20")
        );
        assert_eq!(
            client_ip(ip("172.18.0.2"), &h, &mapped, XFF),
            ip("198.51.100.20")
        );
    }
}
