use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LineTip {
    pub name: String,
    pub url: String,
    pub hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub token: String,
    pub wallpaper: String,
    pub is_lines: bool,
    pub line_tip: LineTip,
    #[serde(rename = "tvboxFolderName", default = "default_folder_name")]
    pub tvbox_folder_name: String,
}

fn default_folder_name() -> String {
    "tvbox".to_owned()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            token: String::new(),
            wallpaper: String::new(),
            is_lines: false,
            line_tip: LineTip::default(),
            tvbox_folder_name: default_folder_name(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConfigStore {
    path: PathBuf,
}

impl Default for ConfigStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ConfigStore {
    pub fn new() -> Self {
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        Self {
            path: base.join("tvbox_helper").join("config.json"),
        }
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &PathBuf {
        &self.path
    }

    pub fn get(&self) -> Config {
        match std::fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Config::default(),
        }
    }

    pub fn set(&self, config: &Config) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&self.path, serde_json::to_string_pretty(config).unwrap())
    }

    pub fn delete(&self) -> std::io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_original_init_config() {
        let c = Config::default();
        assert_eq!(c.token, "");
        assert_eq!(c.wallpaper, "");
        assert!(!c.is_lines);
        assert_eq!(c.line_tip, LineTip::default());
        assert_eq!(c.tvbox_folder_name, "tvbox");
    }

    #[test]
    fn round_trip_preserves_fields() {
        let dir = std::env::temp_dir().join(format!("tvbox-cfg-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("config.json");
        let store = ConfigStore::with_path(path.clone());
        let mut c = Config::default();
        c.token = "abc".into();
        c.is_lines = true;
        c.line_tip.url = "https://example.test/x.json".into();
        store.set(&c).unwrap();
        assert_eq!(store.get(), c);
        store.delete().unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
