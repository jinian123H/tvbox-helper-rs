use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use reqwest::Client;
use tokio::io::AsyncWriteExt;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::extract::{percent_decode, url_basename};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadStatus {
    Success,
    Error,
}

#[derive(Debug, Clone)]
pub struct DownloadResult {
    pub url: String,
    pub status: DownloadStatus,
}

fn is_local_host(host: &str) -> bool {
    let h = host
        .trim_matches(|c| c == '[' || c == ']')
        .to_ascii_lowercase();
    if h == "localhost" || h == "::1" || h.ends_with(".local") {
        return true;
    }
    match h.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        Ok(std::net::IpAddr::V6(v6)) => v6.is_loopback(),
        Err(_) => false,
    }
}

fn env_proxy_set() -> bool {
    [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ]
    .iter()
    .any(|k| std::env::var_os(k).is_some_and(|v| !v.is_empty()))
}

#[cfg(windows)]
fn system_proxy() -> Option<String> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        .ok()?;
    let enabled: u32 = key.get_value("ProxyEnable").ok()?;
    if enabled == 0 {
        return None;
    }
    let server: String = key.get_value("ProxyServer").ok()?;
    let server = server.trim();
    if server.is_empty() {
        return None;
    }
    let mut chosen = None;
    for part in server.split(';') {
        let part = part.trim();
        if let Some(v) = part
            .strip_prefix("https=")
            .or_else(|| part.strip_prefix("http="))
        {
            chosen = Some(v.to_owned());
            break;
        }
        if !part.contains('=') {
            chosen = Some(part.to_owned());
        }
    }
    let mut addr = chosen?;
    if !addr.contains("://") {
        addr = format!("http://{addr}");
    }
    Some(addr)
}

#[cfg(not(windows))]
fn system_proxy() -> Option<String> {
    None
}

pub fn http_client() -> Client {
    // reqwest only reads environment proxy variables; Windows users usually enable
    // the system proxy (Clash etc.) in the registry. Follow it dynamically, while
    // keeping loopback/LAN device traffic direct.
    let system_proxy_route = reqwest::Proxy::custom(|url| {
        if env_proxy_set() {
            return None;
        }
        let host = url.host_str().unwrap_or("");
        if is_local_host(host) {
            return None;
        }
        system_proxy()
    });
    Client::builder()
        .user_agent("okhttp/3.15")
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .pool_idle_timeout(Duration::from_secs(30))
        .proxy(system_proxy_route)
        .build()
        .expect("reqwest client")
}

/// Sequential retry loop with a streamed body; mirrors `downloadFile`.
pub async fn download_file(
    client: &Client,
    url: &str,
    path: &Path,
    max_retries: u32,
) -> DownloadResult {
    let mut attempt = 0;
    loop {
        match try_download(client, url, path).await {
            Ok(()) => {
                return DownloadResult {
                    url: url.to_owned(),
                    status: DownloadStatus::Success,
                };
            }
            Err(retryable) => {
                attempt += 1;
                if !retryable || attempt >= max_retries {
                    return DownloadResult {
                        url: url.to_owned(),
                        status: DownloadStatus::Error,
                    };
                }
            }
        }
    }
}

/// Returns `false` when the HTTP response was obtained but streaming failed;
/// the original code does not retry pipeline failures.
async fn try_download(client: &Client, url: &str, path: &Path) -> Result<(), bool> {
    let response = client.get(url).send().await.map_err(|_| true)?;
    if !response.status().is_success() {
        return Err(true);
    }
    let mut file = tokio::fs::File::create(path).await.map_err(|_| false)?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| false)?;
        file.write_all(&chunk).await.map_err(|_| false)?;
    }
    file.flush().await.map_err(|_| false)?;
    Ok(())
}

#[derive(Debug, Default)]
pub struct DownloadSummary {
    pub success: Vec<String>,
    pub failed: Vec<String>,
}

/// Concurrent replacement for `Promise.allSettled(urls.map(downloadFile))`.
/// A semaphore bounds live sockets so a 200-URL config cannot exhaust file descriptors.
pub async fn download_files(
    client: &Client,
    urls: &[String],
    folder: &Path,
    max_concurrency: usize,
) -> DownloadSummary {
    let semaphore = Arc::new(Semaphore::new(max_concurrency.max(1)));
    let mut set = JoinSet::new();

    for url in urls.iter().cloned() {
        let client = client.clone();
        let folder = folder.to_path_buf();
        let sem = semaphore.clone();
        set.spawn(async move {
            let _permit = sem.acquire().await.expect("semaphore closed");
            let name = percent_decode(&url_basename(&url));
            let path = PathBuf::from(&folder).join(name);
            download_file(&client, &url, &path, 3).await
        });
    }

    let mut summary = DownloadSummary::default();
    while let Some(joined) = set.join_next().await {
        if let Ok(result) = joined {
            match result.status {
                DownloadStatus::Success => summary.success.push(result.url),
                DownloadStatus::Error => summary.failed.push(result.url),
            }
        }
    }
    summary
}

/// Downloads a file into a fixed directory with an explicit file name.
pub async fn download_named(
    client: &Client,
    url: &str,
    folder: &Path,
    name: &str,
    retries: u32,
) -> DownloadResult {
    let path = folder.join(name);
    download_file(client, url, &path, retries).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_can_be_built() {
        let _client = http_client();
    }
}
