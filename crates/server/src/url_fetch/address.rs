//! Which addresses a URL import may connect to. `IpAddr::is_global` is unstable, so the
//! special-purpose ranges are matched by prefix here. IPv4 lists every non-public block; IPv6
//! allows only global unicast (2000::/3) minus its documentation, transition and benchmarking
//! blocks, which also rejects IPv4-mapped (::ffff:0:0/96) and NAT64 (64:ff9b::/96) addresses.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// IPv4 blocks (network, prefix length) a URL import never connects to.
const BLOCKED_V4: [(Ipv4Addr, u32); 15] = [
    (Ipv4Addr::new(0, 0, 0, 0), 8),
    (Ipv4Addr::new(10, 0, 0, 0), 8),
    (Ipv4Addr::new(100, 64, 0, 0), 10),
    (Ipv4Addr::new(127, 0, 0, 0), 8),
    (Ipv4Addr::new(169, 254, 0, 0), 16),
    (Ipv4Addr::new(172, 16, 0, 0), 12),
    (Ipv4Addr::new(192, 0, 0, 0), 24),
    (Ipv4Addr::new(192, 0, 2, 0), 24),
    (Ipv4Addr::new(192, 88, 99, 0), 24),
    (Ipv4Addr::new(192, 168, 0, 0), 16),
    (Ipv4Addr::new(198, 18, 0, 0), 15),
    (Ipv4Addr::new(198, 51, 100, 0), 24),
    (Ipv4Addr::new(203, 0, 113, 0), 24),
    (Ipv4Addr::new(224, 0, 0, 0), 4),
    (Ipv4Addr::new(240, 0, 0, 0), 4),
];

/// Blocks inside 2000::/3 that are not ordinary public hosts.
const BLOCKED_V6: [(Ipv6Addr, u32); 4] = [
    (Ipv6Addr::new(0x2001, 0, 0, 0, 0, 0, 0, 0), 23),
    (Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 0), 32),
    (Ipv6Addr::new(0x2002, 0, 0, 0, 0, 0, 0, 0), 16),
    (Ipv6Addr::new(0x3fff, 0, 0, 0, 0, 0, 0, 0), 20),
];

fn in_v4(ip: Ipv4Addr, (net, len): (Ipv4Addr, u32)) -> bool {
    u32::from(ip) >> (32 - len) == u32::from(net) >> (32 - len)
}

fn in_v6(ip: Ipv6Addr, (net, len): (Ipv6Addr, u32)) -> bool {
    u128::from(ip) >> (128 - len) == u128::from(net) >> (128 - len)
}

fn public_v4(ip: Ipv4Addr) -> bool {
    !BLOCKED_V4.iter().any(|&block| in_v4(ip, block))
}

fn public_v6(ip: Ipv6Addr) -> bool {
    in_v6(ip, (Ipv6Addr::new(0x2000, 0, 0, 0, 0, 0, 0, 0), 3))
        && !BLOCKED_V6.iter().any(|&block| in_v6(ip, block))
}

/// Whether a URL import may connect to `ip`. `allow_loopback` (tests only) adds 127/8 and ::1.
pub(crate) fn is_public(ip: IpAddr, allow_loopback: bool) -> bool {
    match ip {
        IpAddr::V4(v4) => (allow_loopback && v4.is_loopback()) || public_v4(v4),
        IpAddr::V6(v6) => (allow_loopback && v6 == Ipv6Addr::LOCALHOST) || public_v6(v6),
    }
}

#[cfg(test)]
mod tests {
    use super::is_public;
    use std::net::IpAddr;

    fn public(ip: &str) -> bool {
        is_public(ip.parse::<IpAddr>().unwrap(), false)
    }

    #[test]
    fn every_blocked_ipv4_range_has_edges_checked() {
        // (first, last) address of each blocked range.
        for (first, last) in [
            ("0.0.0.0", "0.255.255.255"),
            ("10.0.0.0", "10.255.255.255"),
            ("100.64.0.0", "100.127.255.255"),
            ("127.0.0.0", "127.255.255.255"),
            ("169.254.0.0", "169.254.255.255"),
            ("172.16.0.0", "172.31.255.255"),
            ("192.0.0.0", "192.0.0.255"),
            ("192.0.2.0", "192.0.2.255"),
            ("192.88.99.0", "192.88.99.255"),
            ("192.168.0.0", "192.168.255.255"),
            ("198.18.0.0", "198.19.255.255"),
            ("198.51.100.0", "198.51.100.255"),
            ("203.0.113.0", "203.0.113.255"),
            ("224.0.0.0", "239.255.255.255"),
            ("240.0.0.0", "255.255.255.255"),
        ] {
            assert!(!public(first), "{first}");
            assert!(!public(last), "{last}");
        }
    }

    #[test]
    fn public_ipv4_neighbours_of_blocked_ranges_are_allowed() {
        for ip in [
            "1.0.0.0",
            "8.8.8.8",
            "9.255.255.255",
            "11.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "126.255.255.255",
            "128.0.0.0",
            "169.253.255.255",
            "172.15.255.255",
            "172.32.0.0",
            "192.0.1.0",
            "192.0.3.0",
            "192.88.98.255",
            "192.169.0.0",
            "198.17.255.255",
            "198.20.0.0",
            "198.51.99.255",
            "203.0.112.255",
            "223.255.255.255",
        ] {
            assert!(public(ip), "{ip}");
        }
    }

    #[test]
    fn ipv6_allows_only_global_unicast() {
        for blocked in [
            "::",
            "::1",
            "::a00:1",
            "::ffff:127.0.0.1",
            "::ffff:8.8.8.8",
            "64:ff9b::a00:1",
            "100::1",
            "fc00::1",
            "fd00::1",
            "fe80::1",
            "ff02::1",
            "2001::1",
            "2001:1ff:ffff::1",
            "2001:db8::1",
            "2002::1",
            "3fff::1",
            "3fff:fff::1",
            "4000::1",
        ] {
            assert!(!public(blocked), "{blocked}");
        }
        for allowed in [
            "2606:4700::1",
            "2001:200::1",
            "2a00:1450::1",
            "3fff:1000::1",
        ] {
            assert!(public(allowed), "{allowed}");
        }
    }

    #[test]
    fn loopback_switch_admits_only_loopback() {
        for ip in ["127.0.0.1", "127.255.0.9", "::1"] {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(!is_public(ip, false) && is_public(ip, true), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.0.0.1",
            "169.254.169.254",
            "::",
            "::ffff:127.0.0.1",
            "fe80::1",
        ] {
            assert!(!is_public(ip.parse().unwrap(), true), "{ip}");
        }
    }
}
