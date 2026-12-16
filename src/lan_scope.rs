use crate::Result;
use if_addrs::{IfAddr, Interface};
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub interface: String,
    pub address: Ipv4Addr,
    pub subnet: String,
}

/// Recheck the address in the running QR link, even if the default route changed.
pub fn current(address: Ipv4Addr) -> Result<Scope> {
    let interfaces = if_addrs::get_if_addrs()
        .map_err(|_| "Could not read network interfaces. Check your connection and retry.")?;
    select(address, &interfaces)
}

fn select(address: Ipv4Addr, interfaces: &[Interface]) -> Result<Scope> {
    if !address.is_private() {
        return Err("Use a trusted private Wi-Fi or Ethernet network.".into());
    }
    let mut matches = interfaces.iter().filter_map(|iface| match &iface.addr {
        IfAddr::V4(v4) if v4.ip == address => Some((iface, v4)),
        _ => None,
    });
    let (iface, v4) = matches
        .next()
        .ok_or("The QR address is no longer assigned. Reconnect and restart AnySpeaker.")?;
    if matches.next().is_some() {
        return Err(
            "The QR address has multiple network entries. Check your network settings.".into(),
        );
    }
    let name = &iface.name;
    let lan_name = ["en", "eth", "wl"].iter().any(|prefix| {
        name.strip_prefix(prefix).is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
        })
    });
    if !iface.is_oper_up() || iface.is_p2p() || !lan_name || name.len() >= libc::IFNAMSIZ {
        return Err(
            "Connect to a local Wi-Fi or Ethernet interface and restart AnySpeaker.".into(),
        );
    }

    // Limit automatic scope to a private /16 or smaller LAN with usable hosts.
    // if-addrs counts set bits, so also check their position.
    let prefix = v4.prefixlen;
    let mask = u32::from(v4.netmask);
    if !(16..=30).contains(&prefix) || mask != u32::MAX << (32 - prefix) {
        return Err("Check the LAN subnet mask. A private /16 to /30 network is required.".into());
    }
    let network = Ipv4Addr::from(u32::from(address) & mask);
    let broadcast = Ipv4Addr::from(u32::from(network) | !mask);
    if address == network || address == broadcast || v4.broadcast.is_some_and(|ip| ip != broadcast)
    {
        return Err(
            "Check the LAN host address and broadcast address in your network settings.".into(),
        );
    }
    Ok(Scope {
        interface: name.clone(),
        address,
        subnet: format!("{network}/{prefix}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use if_addrs::{IfOperStatus, Ifv4Addr};

    fn interface(name: &str, ip: Ipv4Addr, prefixlen: u8) -> Interface {
        Interface {
            name: name.into(),
            index: None,
            mac_addr: None,
            addr: IfAddr::V4(Ifv4Addr {
                ip,
                netmask: Ipv4Addr::from(
                    u32::MAX.checked_shl(32 - u32::from(prefixlen)).unwrap_or(0),
                ),
                prefixlen,
                broadcast: None,
            }),
            oper_status: IfOperStatus::Up,
            is_p2p: false,
        }
    }

    #[test]
    fn selects_only_the_bound_host_and_uses_its_actual_mask() {
        for (name, ip, prefix, subnet) in [
            ("wlp2s0", "192.168.3.66", 26, "192.168.3.64/26"),
            ("enp0s31f6", "10.2.4.5", 16, "10.2.0.0/16"),
            ("eth0", "172.31.0.254", 30, "172.31.0.252/30"),
        ] {
            let address = ip.parse().unwrap();
            let other = interface("wlan0", Ipv4Addr::new(10, 0, 0, 1), 24);
            assert_eq!(
                select(address, &[other, interface(name, address, prefix)]).unwrap(),
                Scope {
                    interface: name.into(),
                    address,
                    subnet: subnet.into()
                }
            );
        }
    }

    #[test]
    fn rejects_missing_duplicate_inactive_and_unsupported_interfaces() {
        let ip = Ipv4Addr::new(192, 168, 1, 42);
        let mut wifi = interface("wlan0", ip, 24);
        assert!(select(ip, &[]).is_err());
        assert!(select(ip, &[wifi.clone(), interface("eth0", ip, 25)]).is_err());
        for name in [
            "lo",
            "tun0",
            "docker0",
            "en",
            "wl*",
            "eth0+",
            "eth0:1",
            "wl0 x",
            "wl01234567890123",
        ] {
            assert!(select(ip, &[interface(name, ip, 24)]).is_err(), "{name}");
        }
        wifi.is_p2p = true;
        assert!(select(ip, std::slice::from_ref(&wifi)).is_err());
        wifi.is_p2p = false;
        wifi.oper_status = IfOperStatus::Down;
        assert!(select(ip, &[wifi]).is_err());
    }

    #[test]
    fn rejects_non_lan_hosts_and_unsafe_subnets() {
        for address in [
            "127.0.0.1",
            "169.254.1.2",
            "192.0.2.1",
            "10.1.2.0",
            "10.1.2.255",
        ] {
            let ip = address.parse().unwrap();
            assert!(select(ip, &[interface("eth0", ip, 24)]).is_err());
        }
        let ip = Ipv4Addr::new(10, 1, 2, 42);
        for prefix in [0, 8, 15, 31, 32] {
            assert!(select(ip, &[interface("eth0", ip, prefix)]).is_err());
        }
        for (mask, broadcast) in [
            ("255.255.255.0", "10.1.3.255"), // inconsistent broadcast
            ("255.255.0.255", "10.1.2.255"), // noncontiguous
            ("255.255.254.0", "10.1.2.255"), // prefix mismatch
        ] {
            let mut eth = interface("eth0", ip, 24);
            let IfAddr::V4(v4) = &mut eth.addr else {
                unreachable!()
            };
            v4.broadcast = Some(broadcast.parse().unwrap());
            v4.netmask = mask.parse().unwrap();
            assert!(select(ip, &[eth]).is_err());
        }
    }
}
