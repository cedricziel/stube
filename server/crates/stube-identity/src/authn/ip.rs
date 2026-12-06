//! The client IP of a request to identity's pages and protocol endpoints
//! (design.md §7), with the same rule as the gateway's per-IP limiter: the
//! TCP peer, unless the peer is a trusted proxy; then the right-most
//! forwarded hop (RFC 7239 `Forwarded: for=`, else `X-Forwarded-For`) that is
//! not itself trusted. Hops further left are written by the client and never
//! used. When every hop is trusted the left-most one is the client; an
//! unparseable or obfuscated hop met on the way falls back to the TCP peer.

use std::net::IpAddr;

use http::HeaderMap;
use http::header::FORWARDED;
use ipnet::IpNet;

const X_FORWARDED_FOR: &str = "x-forwarded-for";

/// The client IP of a request from `peer` carrying `headers`.
#[must_use]
pub fn client_ip(peer: IpAddr, headers: &HeaderMap, trusted_proxies: &[IpNet]) -> IpAddr {
    let peer = canonical(peer);
    let trusted = |ip: IpAddr| trusted_proxies.iter().any(|net| net.contains(&ip));
    if !trusted(peer) {
        return peer;
    }
    let Some(hops) = forwarded_hops(headers) else {
        return peer;
    };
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

/// The forwarded hops, left to right, from `Forwarded` when present, else
/// `X-Forwarded-For`; `None` for a hop that does not name an IP address.
/// `None` overall when neither header is present or a header is not text.
fn forwarded_hops(headers: &HeaderMap) -> Option<Vec<Option<IpAddr>>> {
    if headers.contains_key(FORWARDED) {
        let mut hops = Vec::new();
        for value in headers.get_all(FORWARDED) {
            for element in value.to_str().ok()?.split(',') {
                hops.push(forwarded_for(element));
            }
        }
        return Some(hops);
    }
    if headers.contains_key(X_FORWARDED_FOR) {
        let mut hops = Vec::new();
        for value in headers.get_all(X_FORWARDED_FOR) {
            for hop in value.to_str().ok()?.split(',') {
                hops.push(hop.trim().parse().ok().map(canonical));
            }
        }
        return Some(hops);
    }
    None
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
    let host = if let Some(rest) = value.strip_prefix('[') {
        // `[v6]` or `[v6]:port`.
        let (host, after) = rest.split_once(']')?;
        if !(after.is_empty() || after.starts_with(':')) {
            return None;
        }
        host
    } else {
        // `v4` or `v4:port`; a bare IPv6 address is not valid here.
        match value.split_once(':') {
            Some((host, _port)) => host,
            None => value,
        }
    };
    host.parse().ok().map(canonical)
}

#[cfg(test)]
mod tests {
    use http::HeaderValue;

    use super::*;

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
        for h in [
            headers(&[("x-forwarded-for", "10.0.0.1")]),
            headers(&[("forwarded", "for=10.0.0.1")]),
        ] {
            assert_eq!(client_ip(peer, &h, &proxies()), peer);
        }
        // Without any trusted proxy configured, too.
        let h = headers(&[("x-forwarded-for", "203.0.113.7")]);
        assert_eq!(client_ip(ip("10.0.0.1"), &h, &[]), ip("10.0.0.1"));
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
            assert_eq!(client_ip(peer, &h, &proxies()), ip(expected), "{xff}");
        }
        // Several header lines read as one list, in order.
        let h = headers(&[
            ("x-forwarded-for", "203.0.113.7"),
            ("x-forwarded-for", "198.51.100.20"),
        ]);
        assert_eq!(client_ip(peer, &h, &proxies()), ip("198.51.100.20"));
        // A trusted peer without forwarding headers is the client.
        assert_eq!(client_ip(peer, &HeaderMap::new(), &proxies()), peer);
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
            assert_eq!(client_ip(peer, &h, &proxies()), ip(expected), "{forwarded}");
        }
        // `Forwarded` wins over `X-Forwarded-For`.
        let h = headers(&[
            ("forwarded", "for=198.51.100.20"),
            ("x-forwarded-for", "203.0.113.7"),
        ]);
        assert_eq!(client_ip(peer, &h, &proxies()), ip("198.51.100.20"));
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
            assert_eq!(client_ip(peer, &h, &proxies()), peer, "{forwarded}");
        }
        let h = headers(&[("x-forwarded-for", "198.51.100.20, unknown")]);
        assert_eq!(client_ip(peer, &h, &proxies()), peer);
        // An obfuscated hop left of the client's hop is never reached.
        let h = headers(&[("forwarded", "for=_forged, for=198.51.100.20")]);
        assert_eq!(client_ip(peer, &h, &proxies()), ip("198.51.100.20"));
    }

    #[test]
    fn mapped_peer_is_matched_as_ipv4() {
        let h = headers(&[("x-forwarded-for", "198.51.100.20")]);
        assert_eq!(
            client_ip(ip("::ffff:10.0.0.1"), &h, &proxies()),
            ip("198.51.100.20")
        );
        assert_eq!(
            client_ip(ip("::ffff:192.0.2.1"), &h, &proxies()),
            ip("192.0.2.1")
        );
    }
}
