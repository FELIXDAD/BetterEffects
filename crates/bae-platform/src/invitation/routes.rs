//! Use the same read-only interface snapshot BAE gathers for its system
//! information. Never start, sign in to or configure a VPN.
use crate::system::Address;
use std::net::IpAddr;

pub fn tailscale(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(a) => a.octets()[0] == 100 && (64..128).contains(&a.octets()[1]),
        IpAddr::V6(a) => a.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0],
    }
}

/// A carrier NAT address alone does not identify a Tailscale interface.
/// Windows supplies the adapter's name, macOS a utun with a matching ULA.
pub fn interfaces(all: &[Address]) -> (Vec<IpAddr>, Vec<IpAddr>) {
    let mut lan = Vec::new();
    let mut vpn = Vec::new();
    for a in all {
        let ip = a.address.to_canonical();
        if a.internal || !super::usable_ip(ip) {
            continue;
        }
        let tunnel = a.connection.to_ascii_lowercase().contains("tailscale")
            || all.iter().any(|other| {
                !other.internal
                    && other.connection == a.connection
                    && other.address.is_ipv6()
                    && tailscale(other.address)
            });
        if tunnel && tailscale(ip) {
            if !vpn.contains(&ip) {
                vpn.push(ip)
            }
        } else if !tunnel
            && !a.connection.starts_with("utun")
            && match ip {
                IpAddr::V4(v) => v.is_private(),
                IpAddr::V6(v) => v.is_unique_local() && !tailscale(ip),
            }
            && !lan.contains(&ip)
        {
            lan.push(ip)
        }
    }
    for addresses in [&mut lan, &mut vpn] {
        addresses.sort_by_key(IpAddr::is_ipv6);
    }
    (lan, vpn)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn adapter(connection: &str, address: &str) -> Address {
        Address {
            connection: connection.into(),
            address: address.parse().unwrap(),
            prefix: 24,
            hardware: [0; 6],
            internal: false,
            scope: 0,
        }
    }

    #[test]
    fn only_listen_on_private_interfaces_not_public_addresses_or_generic_carrier_nat() {
        let mut all = vec![
            adapter("ethernet", "192.168.10.2"),
            adapter("mobile", "100.73.1.1"),
            adapter("public", "203.0.113.1"),
            adapter("public", "2001:db8::1"),
            adapter("loopback", "127.0.0.1"),
            adapter("utun2", "10.21.1.1"),
        ];
        let (lan, vpn) = interfaces(&all);
        assert!(lan == [all[0].address] && vpn.is_empty());
        all.push(adapter("Tailscale", "100.80.1.2"));
        let (_, vpn) = interfaces(&all);
        assert!(vpn == [all[6].address]);
        all[6].connection = "utun5".into();
        all.push(adapter("utun5", "fd7a:115c:a1e0::44"));
        let (lan, vpn) = interfaces(&all);
        assert!(lan == [all[0].address] && vpn == [all[6].address, all[7].address]);
    }

    #[test]
    fn tied_families_keep_adapter_order_on_both_routes() {
        let all = [
            adapter("ethernet", "fd00::7"),
            adapter("Tailscale", "fd7a:115c:a1e0::17"),
            adapter("ethernet", "192.168.3.8"),
            adapter("Tailscale", "100.72.1.8"),
            adapter("ethernet", "192.168.3.4"),
            adapter("Tailscale", "100.72.1.4"),
        ];
        let (lan, vpn) = interfaces(&all);
        assert!(lan == [all[2].address, all[4].address, all[0].address]);
        assert!(vpn == [all[3].address, all[5].address, all[1].address]);
    }
}
