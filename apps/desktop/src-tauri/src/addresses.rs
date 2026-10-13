// SPDX-License-Identifier: GPL-3.0-only
//! Numeric addresses only: the IPv4 listener's interface inventory does not
//! establish reachability, perform DNS lookups, or retain network information.
use if_addrs::{IfAddr, Interface};
use std::collections::BTreeSet;

const MAX_ADDRESSES: usize = 32;

pub fn read() -> Result<Vec<String>, String> {
    let interfaces = if_addrs::get_if_addrs()
        .map_err(|_| "Couldn’t read this computer’s network addresses. Try Refresh.".to_owned())?;
    Ok(select(interfaces))
}

fn select(interfaces: impl IntoIterator<Item = Interface>) -> Vec<String> {
    interfaces
        .into_iter()
        .filter(|interface| interface.is_oper_up() && !interface.is_loopback())
        .filter_map(|interface| {
            let IfAddr::V4(address) = interface.addr else {
                return None;
            };
            let ip = address.ip;
            // /31 point-to-point and /32 overlay addresses are valid hosts.
            let directed_broadcast = address.prefixlen < 31
                && u32::from(ip) == (u32::from(ip) | !u32::from(address.netmask));
            (!ip.is_unspecified()
                && !ip.is_multicast()
                && !ip.is_link_local()
                && !ip.is_broadcast()
                // Windows if-addrs computes ip|!netmask even for /31 and /32;
                // that value is a valid host, not a broadcast on these links.
                && (address.prefixlen >= 31 || address.broadcast != Some(ip))
                && !directed_broadcast)
                .then_some(ip)
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .take(MAX_ADDRESSES)
        .map(|ip| ip.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{IfOperStatus, Ifv4Addr, Ifv6Addr};
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn interface(ip: Ipv4Addr, prefixlen: u8) -> Interface {
        let netmask = if prefixlen == 0 {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::from(u32::MAX << (32 - prefixlen))
        };
        Interface {
            name: "fixture".into(),
            addr: IfAddr::V4(Ifv4Addr {
                ip,
                netmask,
                prefixlen,
                broadcast: Some(Ipv4Addr::from(u32::from(ip) | !u32::from(netmask))),
            }),
            index: None,
            oper_status: IfOperStatus::Up,
            #[cfg(windows)]
            adapter_name: "fixture".into(),
        }
    }

    #[test]
    fn selects_only_operational_ipv4_host_addresses() {
        let mut interfaces: Vec<_> = [
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(127, 10, 0, 1),
            Ipv4Addr::new(224, 0, 0, 1),
            Ipv4Addr::new(169, 254, 1, 2),
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(192, 168, 1, 255),
        ]
        .into_iter()
        .map(|ip| interface(ip, 24))
        .collect();
        for status in [
            IfOperStatus::Down,
            IfOperStatus::Testing,
            IfOperStatus::Unknown,
            IfOperStatus::Dormant,
            IfOperStatus::NotPresent,
            IfOperStatus::LowerLayerDown,
        ] {
            let mut inactive = interface(Ipv4Addr::new(192, 168, 1, 2), 24);
            inactive.oper_status = status;
            interfaces.push(inactive);
        }
        let mut ipv6 = interface(Ipv4Addr::new(192, 168, 1, 3), 24);
        ipv6.addr = IfAddr::V6(Ifv6Addr {
            ip: "2001:db8::1".parse().unwrap(),
            netmask: Ipv6Addr::UNSPECIFIED,
            prefixlen: 64,
            broadcast: None,
        });
        interfaces.push(ipv6);
        let mut explicit_broadcast = interface(Ipv4Addr::new(192, 168, 1, 4), 24);
        if let IfAddr::V4(address) = &mut explicit_broadcast.addr {
            address.broadcast = Some(address.ip);
        }
        interfaces.push(explicit_broadcast);
        interfaces.push(interface(Ipv4Addr::new(192, 168, 1, 5), 24));
        assert_eq!(select(interfaces), ["192.168.1.5"]);
    }

    #[test]
    fn retains_overlay_and_point_to_point_hosts_without_guessing_broadcasts() {
        assert_eq!(
            select([
                interface(Ipv4Addr::new(100, 100, 1, 255), 32),
                interface(Ipv4Addr::new(10, 0, 0, 1), 31),
                interface(Ipv4Addr::new(10, 0, 0, 0), 31),
            ]),
            ["10.0.0.0", "10.0.0.1", "100.100.1.255"]
        );
    }

    #[test]
    fn deduplicates_sorts_numerically_and_caps_the_inventory() {
        let mut interfaces: Vec<_> = (1..=40)
            .rev()
            .map(|last| interface(Ipv4Addr::new(10, 0, 0, last), 24))
            .collect();
        interfaces.push(interface(Ipv4Addr::new(10, 0, 0, 1), 24));
        let addresses = select(interfaces);
        assert_eq!(addresses.len(), MAX_ADDRESSES);
        assert_eq!(addresses[0], "10.0.0.1");
        assert_eq!(addresses[1], "10.0.0.2");
        assert_eq!(addresses[31], "10.0.0.32");
    }
}
