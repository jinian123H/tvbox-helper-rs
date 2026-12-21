use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ScanResult {
    pub found: bool,
    pub message: String,
    pub ips: Vec<String>,
}

/// Whether an address can belong to a real LAN segment worth scanning.
fn is_useful_lan_ip(ip: Ipv4Addr) -> bool {
    if ip.is_unspecified() || ip.is_loopback() || ip.is_broadcast() || ip.is_multicast() {
        return false;
    }
    let o = ip.octets();
    // 169.254/16 is APIPA, assigned when DHCP fails. It is not a routable LAN.
    if o[0] == 169 && o[1] == 254 {
        return false;
    }
    // 240/4 and above are reserved.
    o[0] < 240
}

fn is_private_ipv4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

/// Ask the OS routing table which local address reaches the internet.
/// UDP connect only performs a route lookup; no packet is actually sent.
fn default_route_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(8, 8, 8, 8), 80)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if is_useful_lan_ip(v4) => Some(v4),
        _ => None,
    }
}

/// All usable local IPv4 addresses, preferred (internet-facing) NIC first.
/// With multiple NICs (virtual adapters, MuMu emulator, Docker/WSL), looking only
/// at the first non-loopback address picks the wrong segment and finds no device.
pub fn local_ipv4_candidates() -> Vec<String> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return Vec::new();
    };
    let preferred = default_route_ipv4();
    let mut ips: Vec<Ipv4Addr> = ifaces
        .into_iter()
        .filter_map(|iface| match iface.addr {
            if_addrs::IfAddr::V4(v4) if is_useful_lan_ip(v4.ip) => Some(v4.ip),
            _ => None,
        })
        .collect();

    ips.sort_by_key(|ip| (preferred != Some(*ip), !is_private_ipv4(*ip), *ip));

    let mut seen = HashSet::new();
    ips.into_iter()
        .filter(|ip| seen.insert(*ip))
        .map(|ip| ip.to_string())
        .collect()
}

/// Backwards-compatible accessor: the highest-priority local IPv4 address.
pub fn first_local_ipv4() -> Option<String> {
    local_ipv4_candidates().into_iter().next()
}

/// Deduplicated /24 networks, kept in candidate priority order.
fn local_network_prefixes() -> Vec<Ipv4Addr> {
    let mut prefixes: Vec<Ipv4Addr> = Vec::new();
    for local in local_ipv4_candidates() {
        let Ok(ip) = local.parse::<Ipv4Addr>() else {
            continue;
        };
        let o = ip.octets();
        let network = Ipv4Addr::new(o[0], o[1], o[2], 0);
        if !prefixes.contains(&network) {
            prefixes.push(network);
        }
    }
    prefixes
}

/// Scans every usable local /24 network with a bounded JoinSet.
/// All segments are scanned so emulators such as MuMu on their virtual NIC are covered.
pub async fn scan_local_network(port: u16, max_concurrency: usize) -> Vec<String> {
    let prefixes = local_network_prefixes();
    if prefixes.is_empty() {
        return Vec::new();
    }

    let semaphore = Arc::new(Semaphore::new(max_concurrency.max(1)));
    let mut set = JoinSet::new();
    for network in prefixes {
        let o = network.octets();
        for host in 1..=255u8 {
            let ip = Ipv4Addr::new(o[0], o[1], o[2], host);
            let addr = SocketAddr::new(IpAddr::V4(ip), port);
            let sem = semaphore.clone();
            set.spawn(async move {
                let _permit = sem.acquire().await.expect("semaphore closed");
                match timeout(Duration::from_secs(1), TcpStream::connect(addr)).await {
                    Ok(Ok(_)) => Some(format!("http://{ip}:{port}")),
                    _ => None,
                }
            });
        }
    }

    let mut ips = Vec::new();
    while let Some(joined) = set.join_next().await {
        if let Ok(Some(ip)) = joined {
            ips.push(ip);
        }
    }
    ips
}

pub async fn get_ips(port: u16, max_concurrency: usize) -> ScanResult {
    let ips = scan_local_network(port, max_concurrency).await;
    if ips.is_empty() {
        ScanResult {
            found: false,
            message: "未找到可用设备,请在手机或电视打开TVBOX".to_owned(),
            ips,
        }
    } else {
        ScanResult {
            found: true,
            message: "已找到可用设备".to_owned(),
            ips,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_invalid_lan_addresses() {
        assert!(!is_useful_lan_ip(Ipv4Addr::LOCALHOST));
        assert!(!is_useful_lan_ip(Ipv4Addr::UNSPECIFIED));
        assert!(!is_useful_lan_ip(Ipv4Addr::new(169, 254, 137, 91)));
        assert!(!is_useful_lan_ip(Ipv4Addr::BROADCAST));
        assert!(!is_useful_lan_ip(Ipv4Addr::new(224, 0, 0, 251)));
        assert!(!is_useful_lan_ip(Ipv4Addr::new(240, 0, 0, 1)));
        assert!(is_useful_lan_ip(Ipv4Addr::new(192, 168, 2, 76)));
        assert!(is_useful_lan_ip(Ipv4Addr::new(10, 0, 0, 1)));
        assert!(is_useful_lan_ip(Ipv4Addr::new(172, 30, 176, 1)));
    }

    #[test]
    fn local_ip_is_discovered_or_none() {
        let _ = first_local_ipv4();
        let _ = local_ipv4_candidates();
        let _ = local_network_prefixes();
    }
}
