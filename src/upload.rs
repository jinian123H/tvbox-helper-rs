use std::path::{Path, PathBuf};

use reqwest::{Client, multipart::{Form, Part}};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActionResult {
    pub status: &'static str,
    pub message: String,
}

pub struct TvBoxUploader {
    base_url: String,
    client: Client,
}

impl TvBoxUploader {
    pub fn new(base_url: impl Into<String>, client: Client) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_owned(),
            client,
        }
    }

    async fn new_folder(&self, path: &str, name: &str) -> Result<(), reqwest::Error> {
        self.client
            .post(format!("{}/newFolder", self.base_url))
            .form(&[("path", path), ("name", name)])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    async fn del_folder(&self, path: &str) -> Result<(), reqwest::Error> {
        self.client
            .post(format!("{}/delFolder", self.base_url))
            .form(&[("path", path)])
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn list_file(&self) -> Result<Vec<Value>, reqwest::Error> {
        let body: Value = self
            .client
            .get(format!("{}/file/", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(body.get("files").and_then(Value::as_array).cloned().unwrap_or_default())
    }

    async fn upload(
        &self,
        path: &str,
        files: &[PathBuf],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let mut form = Form::new().text("path", path.to_owned());
        for (i, file) in files.iter().enumerate() {
            let name = file
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("file-{i}"));
            let stream = tokio::fs::File::open(file).await?;
            form = form.part(format!("files-{i}"), Part::stream(stream).file_name(name));
        }
        self.client
            .post(format!("{}/upload", self.base_url))
            .multipart(form)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn upload_folder(&self, folder: &Path, upload_path: &str) -> Result<(), String> {
        if !upload_path.contains('/') {
            self.new_folder("", upload_path)
                .await
                .map_err(|e| format!("newFolder: {e}"))?;
        }
        let mut entries = tokio::fs::read_dir(folder)
            .await
            .map_err(|e| format!("read_dir: {e}"))?;
        let mut files = Vec::new();
        while let Some(entry) = entries.next_entry().await.map_err(|e| e.to_string())? {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.file_type().await.map_err(|e| e.to_string())?.is_dir() {
                let child = format!("{upload_path}/{name}");
                self.del_folder(&child).await.ok();
                self.new_folder(upload_path, &name).await.ok();
                Box::pin(self.upload_folder(&path, &child)).await?;
            } else {
                files.push(path);
            }
        }
        if !files.is_empty() {
            self.upload(upload_path, &files)
                .await
                .map_err(|e| format!("upload: {e}"))?;
        }
        Ok(())
    }

    pub async fn action(&self, data: &Value) -> Result<(), reqwest::Error> {
        let form: Vec<(String, String)> = data
            .as_object()
            .map(|obj| {
                obj.iter()
                    .map(|(k, v)| {
                        let value = match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        (k.clone(), value)
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.client
            .post(format!("{}/action", self.base_url))
            .form(&form)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }
}

pub async fn push_to_android(base_url: &str, client: &Client, desktop: &Path) -> ActionResult {
    let uploader = TvBoxUploader::new(base_url, client.clone());
    match uploader.list_file().await {
        Ok(files) if files.is_empty() => ActionResult {
            status: "error",
            message: "没有存储权限，请在TVBOX软件开启".to_owned(),
        },
        Ok(_) => {
            let folder = desktop.join("tvbox");
            match uploader.upload_folder(&folder, "tvbox").await {
                Ok(()) => ActionResult {
                    status: "success",
                    message: "上传成功，请查看设备根目录".to_owned(),
                },
                Err(_) => ActionResult {
                    status: "error",
                    message: "上传失败，程序目录没有tvbox文件夹".to_owned(),
                },
            }
        }
        Err(_) => ActionResult {
            status: "error",
            message: "连接失败，请重新刷新IP".to_owned(),
        },
    }
}

pub async fn action_to_android(base_url: &str, client: &Client, data: &Value) -> ActionResult {
    let uploader = TvBoxUploader::new(base_url, client.clone());
    match uploader.action(data).await {
        Ok(()) => ActionResult {
            status: "success",
            message: "推送成功".to_owned(),
        },
        Err(_) => ActionResult {
            status: "error",
            message: "推送失败".to_owned(),
        },
    }
}
