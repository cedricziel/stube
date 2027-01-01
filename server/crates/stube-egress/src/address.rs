//! Which addresses an outbound request may reach.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use ipnet::{IpNet, Ipv4Net, Ipv6Net};

/// The address an outbound request must never reach.
#[derive(Debug, thiserror::Error)]
pub enum PolicyError {
    /// The process could not list its own network interfaces.
    #[error("cannot list network interfaces: {0}")]
    Interfaces(#[source] std::io::Error),
}

#[derive(Debug, Clone)]
enum InterfaceSource {
    System,
    #[cfg(any(test, feature = "testing"))]
    Fixed(std::sync::Arc<[IpAddr]>),
}

/// The address rules shared by Identity and the outbound HTTP service.
///
/// A global unicast address is allowed unless it is one of the process's own
/// interface addresses (or, for IPv6, in the /64 around one) or in the
/// operator's deny list.
#[derive(Debug, Clone)]
pub struct AddressPolicy {
    deny: Vec<IpNet>,
    interfaces: InterfaceSource,
    #[cfg(any(test, feature = "testing"))]
    pub(crate) allow_loopback: bool,
}

impl AddressPolicy {
    /// A policy that refuses `deny` besides the non-global ranges and the
    /// server's own networks.
    #[must_use]
    pub fn new(deny: Vec<IpNet>) -> Self {
        Self {
            deny,
            interfaces: InterfaceSource::System,
            #[cfg(any(test, feature = "testing"))]
            allow_loopback: false,
        }
    }

    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn for_test(deny: Vec<IpNet>, interfaces: &[IpAddr], allow_loopback: bool) -> Self {
        Self {
            deny,
            interfaces: InterfaceSource::Fixed(std::sync::Arc::from(interfaces)),
            allow_loopback,
        }
    }

    /// Whether `ip` may be connected to. Fails closed when the interfaces
    /// cannot be listed.
    ///
    /// # Errors
    ///
    /// [`PolicyError::Interfaces`] when the process cannot list its own
    /// network interfaces.
    pub fn allows(&self, ip: IpAddr) -> Result<bool, PolicyError> {
        if self.deny.iter().any(|net| net.contains(&ip)) {
            return Ok(false);
        }
        #[cfg(any(test, feature = "testing"))]
        if self.allow_loopback && ip.is_loopback() {
            return Ok(true);
        }
        if !is_global(ip) {
            return Ok(false);
        }
        let local: Vec<IpAddr> = match &self.interfaces {
            InterfaceSource::System => if_addrs::get_if_addrs()
                .map_err(PolicyError::Interfaces)?
                .into_iter()
                .map(|interface| interface.ip())
                .collect(),
            #[cfg(any(test, feature = "testing"))]
            InterfaceSource::Fixed(addresses) => addresses.iter().copied().collect(),
        };
        Ok(!own_networks(local.into_iter()).any(|net| net.contains(&ip)))
    }
}

/// The networks of the instance's own addresses: each address itself and,
/// for IPv6, its /64 (the LAN a global IPv6 address sits on).
pub fn own_networks(addresses: impl Iterator<Item = IpAddr>) -> impl Iterator<Item = IpNet> {
    addresses.map(|ip| match ip {
        IpAddr::V4(v4) => IpNet::V4(Ipv4Net::from(v4)),
        IpAddr::V6(v6) => IpNet::V6(Ipv6Net::new_assert(v6, 64).trunc()),
    })
}

/// Whether `ip` is a globally routable unicast address. IPv6 must be in
/// `2000::/3` outside `2001::/23`, the documentation prefixes and 6to4, which
/// rules out every form that embeds an IPv4 address (mapped, compatible,
/// NAT64, 6to4, Teredo). IPv4 excludes the private, shared, loopback,
/// link-local, documentation, benchmarking, multicast and reserved ranges
/// and 192.0.0.0/24; a few small special-purpose blocks that are routed
/// globally (AS112, AMT) are allowed.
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
    fn own_global_ipv6_64_neighbour_is_refused() {
        let interface: IpAddr = "2a02:810d:1:2:aaaa:bbbb:cccc:dddd".parse().unwrap();
        let neighbour: IpAddr = "2a02:810d:1:2::5".parse().unwrap();
        let policy = AddressPolicy::for_test(Vec::new(), &[interface], false);
        assert!(!policy.allows(interface).unwrap());
        assert!(!policy.allows(neighbour).unwrap());
        assert!(
            policy
                .allows("2606:4700:4700::1111".parse().unwrap())
                .unwrap()
        );
    }

    #[test]
    fn configured_networks_are_refused() {
        let policy = AddressPolicy::for_test(
            vec![
                "8.8.8.0/24".parse().unwrap(),
                "2a02:810d::/32".parse().unwrap(),
            ],
            &[],
            false,
        );
        assert!(!policy.allows("8.8.8.8".parse().unwrap()).unwrap());
        assert!(!policy.allows("2a02:810d:9::1".parse().unwrap()).unwrap());
        assert!(!policy.allows("10.0.0.1".parse().unwrap()).unwrap());
        assert!(policy.allows("9.9.9.9".parse().unwrap()).unwrap());
    }
}
