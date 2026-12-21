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

pub fn first_local_ipv4() -> Option<String> {
    let ifaces = if_addrs::get_if_addrs().ok()?;
    for iface in ifaces {
        if iface.is_loopback() {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = iface.addr {
            return Some(v4.ip.to_string());
        }
    }
    None
}

/// Replaces 254 unbounded `Promise` socket connects with a bounded JoinSet.
pub async fn scan_local_network(port: u16, max_concurrency: usize) -> Vec<String> {
    let Some(local) = first_local_ipv4() else {
        return Vec::new();
    };
    let prefix = match local.rfind('.') {
        Some(i) => &local[..i],
        None => return Vec::new(),
    };

    let semaphore = Arc::new(Semaphore::new(max_concurrency.max(1)));
    let mut set = JoinSet::new();
    for host in 1..=255 {
        let ip = format!("{prefix}.{host}");
        let sem = semaphore.clone();
        set.spawn(async move {
            let _permit = sem.acquire().await.expect("semaphore closed");
            let addr = format!("{ip}:{port}");
            match timeout(Duration::from_secs(1), TcpStream::connect(addr)).await {
                Ok(Ok(_)) => Some(format!("http://{ip}:{port}")),
                _ => None,
            }
        });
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
    fn local_ip_is_discovered_or_none() {
        let _ = first_local_ipv4();
    }
}
