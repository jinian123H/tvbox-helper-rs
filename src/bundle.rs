use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::Client;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::config::{Config, ConfigStore};
use crate::crypto::decode_content;
use crate::download::{download_file, download_files, download_named, http_client};
use crate::extract::{
    apply_wallpaper, extract_jar_url, fix_json_errors, force_token_ext, pinyin_name,
    percent_decode, plan_links, replace_jar, rewrite_drpy_imports, strip_comments, url_basename,
    url_dirname,
};

const TOKEN_URL: &str = "https://auth.aliyundrive.com/v2/account/token";
const API_SET: [&str; 10] = [
    "csp_Paper", "csp_YiSo", "csp_PanSou", "csp_UpYun", "csp_Push", "csp_Zhaozy", "csp_Dovx",
    "csp_WoGG", "csp_PanSearch", "csp_TuGou",
];

const UA_ATTEMPTS: u32 = 3;

fn friendly_reqwest_error(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "请求超时（网络较慢，请重试）".to_owned()
    } else if err.is_connect() {
        format!("连接失败：{err}")
    } else {
        err.to_string()
    }
}

async fn fetch_text(client: &Client, url: &str) -> Result<String, (String, bool)> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| (friendly_reqwest_error(&e), !e.is_status()))?;
    let response = response
        .error_for_status()
        .map_err(|e| (friendly_reqwest_error(&e), false))?;
    response
        .text()
        .await
        .map_err(|e| (friendly_reqwest_error(&e), true))
}

/// Mirrors the original `ua` flow, with bounded retries on transient transport errors
/// (slow cold connections to mirrors time out before the first byte arrives).
pub async fn ua(client: &Client, url: &str) -> Result<String, String> {
    let mut last_err = String::new();
    for attempt in 1..=UA_ATTEMPTS {
        match fetch_text(client, url).await {
            Ok(text) => return decode_content(&text).map_err(|e| e.to_string()),
            Err((err, retryable)) => {
                last_err = err;
                if !retryable || attempt >= UA_ATTEMPTS {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(400 * u64::from(attempt))).await;
            }
        }
    }
    Err(last_err)
}

pub fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hex::encode(hasher.finalize())
}

pub async fn get_hash_to_web(client: &Client, url: &str) -> Result<String, String> {
    let content = ua(client, url).await?;
    Ok(sha256_hex(&strip_comments(&content)))
}

pub async fn refresh_token(client: &Client, token: &str) -> Result<String, String> {
    let body: Value = client
        .post(TOKEN_URL)
        .json(&json!({"refresh_token": token, "grant_type": "refresh_token"}))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    body.get("refresh_token")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| "no refresh_token in response".to_owned())
}

async fn drpy_dependencies(
    client: &Client,
    urls: &[String],
    lib_folder: &Path,
    max_concurrency: usize,
) -> (usize, usize) {
    let Some(drpy_link) = urls
        .iter()
        .find(|u| (u.contains("drpy") && u.contains("min.js")) || u.contains("douban"))
    else {
        return (0, 0);
    };
    let file_name = url_basename(drpy_link);
    let path = lib_folder.join(&file_name);
    let Ok(content) = tokio::fs::read_to_string(&path).await else {
        return (0, 0);
    };
    let (rewritten, names, dirs) = rewrite_drpy_imports(&content);
    if names.is_empty() {
        return (0, 0);
    }
    let _ = tokio::fs::write(&path, rewritten).await;

    let parent_dir = url_dirname(drpy_link);
    let mut deps = Vec::new();
    for (name, captured_dir) in names.iter().zip(dirs.iter()) {
        let base = if captured_dir.starts_with("http") {
            format!("{captured_dir}{name}")
        } else {
            format!("{parent_dir}/{name}")
        };
        let mut result = download_file(client, &base, &lib_folder.join(percent_decode(name)), 3).await;
        if result.status == crate::download::DownloadStatus::Error {
            for fallback in ["https://tv.lige.fit/FTY/lib", "https://jihulab.com/duomv/duo/-/raw/main/js"] {
                result = download_file(
                    client,
                    &format!("{fallback}/{name}"),
                    &lib_folder.join(percent_decode(name)),
                    3,
                )
                .await;
                if result.status == crate::download::DownloadStatus::Success {
                    break;
                }
            }
        }
        deps.push(result);
    }
    let _ = max_concurrency;
    let ok = deps
        .iter()
        .filter(|r| r.status == crate::download::DownloadStatus::Success)
        .count();
    (ok, deps.len() - ok)
}

fn set_token_for_sites(value: &mut Value, tok_ext: &str) {
    let Some(Value::Array(sites)) = value.get_mut("sites") else {
        return;
    };
    for site in sites.iter_mut() {
        let is_target = site
            .get("api")
            .and_then(Value::as_str)
            .is_some_and(|api| API_SET.contains(&api));
        if is_target {
            if let Value::Object(map) = site {
                map.insert("ext".to_owned(), Value::String(tok_ext.to_owned()));
            }
        }
    }
}

fn special_fty(value: &mut Value) {
    let Some(Value::Array(sites)) = value.get_mut("sites") else {
        return;
    };
    if sites.len() >= 2 {
        sites.truncate(sites.len() - 2);
    }
    for site in sites.iter_mut() {
        let key = site.get("key").and_then(Value::as_str).unwrap_or("");
        if key == "js豆瓣" || key == "js豆豆" {
            if let Value::Object(map) = site {
                map.insert(
                    "name".to_owned(),
                    Value::String("🅱豆瓣┃推荐".to_owned()),
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn update_files(
    client: &Client,
    store: &ConfigStore,
    url: &str,
    name: &str,
    config: &Config,
    base_dir: &Path,
    max_concurrency: usize,
) -> Result<String, String> {
    let content = ua(client, url).await?;
    let check_hash = strip_comments(&content);
    let jar_url = extract_jar_url(&check_hash, url).unwrap_or_default();
    let plan = plan_links(&check_hash, url);
    let mut links = Vec::new();
    for candidate in plan.urls() {
        if !links.contains(&candidate) {
            links.push(candidate);
        }
    }

    let tvbox_folder = base_dir.join(&config.tvbox_folder_name);
    let mut json_name = if name.is_empty() {
        Path::new(url)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "config".to_owned())
    } else {
        pinyin_name(name)
    };
    let mut jar_name = url_basename(&jar_url);
    if url.contains("饭太硬") {
        json_name = "fty".to_owned();
        jar_name = "fty.jar".to_owned();
    }
    if jar_name.is_empty() {
        jar_name = "spider.jar".to_owned();
    }

    // Same-name packages are never overwritten: official, official_2, official_3...
    let base_name = json_name.clone();
    let mut unique_name = base_name.clone();
    let mut line_folder = tvbox_folder.join(&unique_name);
    let mut seq = 1u32;
    while tokio::fs::try_exists(&line_folder).await.unwrap_or(false) {
        seq += 1;
        unique_name = format!("{base_name}_{seq}");
        line_folder = tvbox_folder.join(&unique_name);
    }
    let json_name = unique_name;
    let lib_folder = line_folder.join("lib");
    tokio::fs::create_dir_all(&lib_folder)
        .await
        .map_err(|e| e.to_string())?;

    let jar_result = if jar_url.is_empty() {
        crate::download::DownloadResult {
            url: jar_url.clone(),
            status: crate::download::DownloadStatus::Error,
        }
    } else {
        download_named(client, &jar_url, &line_folder, &jar_name, 2).await
    };
    let download = download_files(client, &links, &lib_folder, max_concurrency).await;
    let (_dep_ok, _dep_bad) =
        drpy_dependencies(client, &links, &lib_folder, max_concurrency).await;

    let mut replaced = if jar_result.status == crate::download::DownloadStatus::Success {
        replace_jar(&check_hash, &jar_name)
    } else {
        check_hash.clone()
    };
    replaced = plan.replace(&replaced, &download.failed);
    replaced = apply_wallpaper(&replaced, &config.wallpaper);

    let default_tok = format!(
        "http://127.0.0.1:9978/file/{}/token.txt",
        config.tvbox_folder_name
    );
    let tok_ext = if config.token.is_empty() {
        default_tok.clone()
    } else if config.token.contains("http")
        || config.token.contains("clan")
        || config.token.contains("tok")
    {
        config.token.clone()
    } else {
        tokio::fs::write(tvbox_folder.join("token.txt"), &config.token)
            .await
            .map_err(|e| e.to_string())?;
        default_tok
    };

    let serialized = match json5::from_str::<Value>(&replaced) {
        Ok(mut parsed) => {
            if !config.token.is_empty() {
                set_token_for_sites(&mut parsed, &tok_ext);
            }
            if url.contains("饭太硬") {
                special_fty(&mut parsed);
            }
            serde_json::to_string_pretty(&parsed).map_err(|e| e.to_string())?
        }
        Err(_) => {
            let fixed = fix_json_errors(&replaced);
            if config.token.is_empty() {
                fixed
            } else {
                force_token_ext(&fixed, &tok_ext)
            }
        }
    };

    let clan_path = format!(
        "clan://localhost/{}/{}/{}.json",
        config.tvbox_folder_name, json_name, json_name
    );
    tokio::fs::write(line_folder.join(format!("{json_name}.json")), serialized)
        .await
        .map_err(|e| e.to_string())?;
    tokio::fs::write(line_folder.join("配置地址.txt"), &clan_path)
        .await
        .map_err(|e| e.to_string())?;
    if !download.failed.is_empty() {
        tokio::fs::write(
            line_folder.join("失败资源列表.txt"),
            download.failed.join("\n"),
        )
        .await
        .map_err(|e| e.to_string())?;
    }

    if config.line_tip.url == url && !config.line_tip.url.is_empty() {
        let mut next = config.clone();
        next.line_tip.hash = sha256_hex(&check_hash);
        store.set(&next).map_err(|e| e.to_string())?;
    }

    if config.is_lines {
        let l_path = tvbox_folder.join("L.json");
        let mut urls: Vec<Value> = Vec::new();
        if let Ok(text) = tokio::fs::read_to_string(&l_path).await {
            if let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&text) {
                if let Some(Value::Array(items)) = root.get("urls") {
                    urls = items.clone();
                }
            }
        } else {
            let mut entries = tokio::fs::read_dir(&tvbox_folder)
                .await
                .map_err(|e| e.to_string())?;
            while let Some(entry) = entries.next_entry().await.map_err(|e| e.to_string())? {
                if entry.file_type().await.map_err(|e| e.to_string())?.is_dir() {
                    let folder = entry.file_name().to_string_lossy().into_owned();
                    urls.push(json!({
                        "url": format!("clan://localhost/{}/{}/{}.json", config.tvbox_folder_name, folder, folder),
                        "name": folder,
                    }));
                }
            }
        }
        urls.push(json!({
            "url": clan_path,
            "name": if name.is_empty() { format!("🚀{json_name}") } else { name.to_owned() },
        }));
        let mut seen = HashSet::new();
        urls.retain(|item| {
            let key = item.get("url").and_then(Value::as_str).unwrap_or("");
            seen.insert(key.to_owned())
        });
        let mut root = Map::new();
        root.insert("urls".to_owned(), Value::Array(urls));
        tokio::fs::write(&l_path, serde_json::to_string_pretty(&Value::Object(root)).unwrap())
            .await
            .map_err(|e| e.to_string())?;
        let clan_l = format!("clan://localhost/{}/L.json", config.tvbox_folder_name);
        tokio::fs::write(tvbox_folder.join("多线路配置地址.txt"), &clan_l)
            .await
            .map_err(|e| e.to_string())?;
        Ok(clan_l)
    } else {
        Ok(clan_path)
    }
}

pub async fn download_jar(client: &Client, url: &str, desktop: &Path) -> Result<String, String> {
    let text = ua(client, url).await?;
    let jar_url = extract_jar_url(&text, url).ok_or_else(|| "no jar url".to_owned())?;
    let mut file_name = url_basename(&jar_url);
    if Path::new(&file_name).extension().is_none() {
        file_name.push_str(".jar");
    }
    let outcome = download_file(client, &jar_url, &desktop.join(&file_name), 3).await;
    Ok(match outcome.status {
        crate::download::DownloadStatus::Success => "success".to_owned(),
        _ => "error".to_owned(),
    })
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".tvbox_write_test_{}", std::process::id()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// Output root for local packages: the executable's directory when writable
/// (portable mode), otherwise the current user's Desktop.
pub fn output_base_dir() -> PathBuf {
    let exe = exe_dir();
    if dir_writable(&exe) {
        exe
    } else {
        dirs::desktop_dir().unwrap_or_else(|| PathBuf::from("."))
    }
}

pub fn default_client() -> Client {
    http_client()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vector() {
        assert_eq!(
            sha256_hex("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn token_is_applied_only_to_matching_sites() {
        let mut value = json!({"sites": [
            {"api": "csp_Paper", "name": "a"},
            {"api": "other", "name": "b"}
        ]});
        set_token_for_sites(&mut value, "http://token");
        assert_eq!(value["sites"][0]["ext"], "http://token");
        assert!(value["sites"][1].get("ext").is_none());
    }
}
